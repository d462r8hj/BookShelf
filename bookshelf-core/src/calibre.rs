//! Any OPDS 1.x catalog, and Calibre-Web on top of it: browsing and downloads
//! through OPDS, the read flag through the web interface (session login with CSRF token).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use regex::Regex;
use url::Url;

use crate::error::{CoreError, Result};
use crate::http::{
    HttpHeader, HttpRequest, HttpResponse, HttpTransport, api_url, basic_auth, check, resolve, send,
};
use crate::kosync::KoSync;
use crate::model::*;
use crate::opds::{self, Entry, Feed};

pub struct OpdsClient {
    pub server: ServerConfig,
    pub secret: String,
    pub kosync: Option<KoSync>,
    pub device: DeviceInfo,
    pub transport: Arc<dyn HttpTransport>,
    search_template: Mutex<Option<String>>,
    /// Calibre-Web's web session (cookies), when the server is Calibre-Web.
    web: Option<Mutex<WebSession>>,
}

#[derive(Default)]
struct WebSession {
    cookies: BTreeMap<String, String>,
    logged_in: bool,
}

/// Characters a search term keeps unescaped (URL path characters minus / ? & = +).
const SEARCH: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'!')
    .remove(b'$')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b',')
    .remove(b';')
    .remove(b':')
    .remove(b'@');

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

impl OpdsClient {
    pub fn new(
        server: ServerConfig,
        secret: String,
        kosync: Option<KoSync>,
        device: DeviceInfo,
        transport: Arc<dyn HttpTransport>,
    ) -> Self {
        let web =
            (server.kind == ServerKind::CalibreWeb).then(|| Mutex::new(WebSession::default()));
        OpdsClient {
            server,
            secret,
            kosync,
            device,
            transport,
            search_template: Mutex::new(None),
            web,
        }
    }

    fn is_calibre(&self) -> bool {
        self.web.is_some()
    }

    pub fn auth_headers(&self) -> Vec<HttpHeader> {
        if self.server.username.is_empty() {
            vec![]
        } else {
            vec![HttpHeader {
                name: "Authorization".into(),
                value: basic_auth(&self.server.username, &self.secret),
            }]
        }
    }

    pub fn supports_read_state(&self) -> bool {
        self.is_calibre()
    }

    fn root_url(&self) -> Result<String> {
        if self.is_calibre() {
            self.opds("")
        } else {
            Ok(self.server.base_url.trim().to_string())
        }
    }

    fn opds(&self, path: &str) -> Result<String> {
        api_url(&self.server.base_url, &format!("/opds{path}"), &[])
    }

    fn reference(&self, title: &str, label: Option<Label>, path: &str) -> CatalogRef {
        CatalogRef {
            server_id: self.server.id.clone(),
            title: title.into(),
            label,
            path: path.into(),
            page: 0,
        }
    }

    fn feed(&self, url: &str) -> Result<Feed> {
        let request = HttpRequest::get(url).headers(&self.auth_headers()).header(
            "Accept",
            "application/atom+xml, application/xml;q=0.9, */*;q=0.5",
        );
        let response = send(&self.transport, request)?;
        let base = if response.url.is_empty() {
            url.to_string()
        } else {
            response.url.clone()
        };
        opds::parse(&response.body, &base)
    }

    fn page(&self, feed: &Feed, title: &str, label: Option<Label>) -> CatalogPage {
        let mut page = CatalogPage {
            title: if feed.title.trim().is_empty() {
                title.to_string()
            } else {
                feed.title.clone()
            },
            label: if feed.title.trim().is_empty() {
                label
            } else {
                None
            },
            folders: vec![],
            books: vec![],
            next: None,
        };
        for entry in &feed.entries {
            if !entry.acquisition_links().is_empty() {
                page.books.push(self.book(entry));
            } else if let Some(link) = entry.navigation_link() {
                let subtitle = entry
                    .summary
                    .clone()
                    .or_else(|| entry.content.as_deref().map(opds::plain_text))
                    .filter(|s| !s.trim().is_empty());
                page.folders.push(CatalogFolder {
                    subtitle,
                    cover_url: entry.image_link().map(|l| l.href.clone()),
                    ..CatalogFolder::new(self.reference(&entry.title, None, &link.href))
                });
            }
        }
        if let Some(next) = feed.next_url() {
            page.next = Some(self.reference(title, label, next));
        }
        page
    }

    fn book(&self, entry: &Entry) -> Book {
        let mut book = Book::new(&self.server.id, &self.remote_id(entry), &entry.title);
        book.authors = entry.authors.clone();
        book.series = entry.series_name.clone();
        book.series_index = entry.series_index.clone();
        book.summary = entry
            .summary
            .clone()
            .or_else(|| entry.content.as_deref().map(opds::plain_text))
            .filter(|s| !s.trim().is_empty());
        book.cover_url = entry.image_link().map(|l| l.href.clone());
        book.links = entry
            .acquisition_links()
            .into_iter()
            .map(|l| {
                let fallback = l.title.clone().or_else(|| {
                    Url::parse(&l.href).ok().and_then(|u| {
                        u.path_segments()
                            .and_then(|mut s| s.next_back().map(String::from))
                    })
                });
                BookLink {
                    format: format_from_mime(&l.kind, fallback),
                    url: l.href.clone(),
                    size: l.length,
                }
            })
            .collect();
        book.published = entry.published.clone();
        book.publisher = entry.publisher.clone();
        book.tags = entry.categories.clone();
        if self.is_calibre() {
            apply_calibre_content(&mut book, entry);
        }
        book
    }

    fn remote_id(&self, entry: &Entry) -> String {
        if self.is_calibre() {
            // Calibre-Web's numeric book id, taken from the download or cover link.
            for link in entry
                .acquisition_links()
                .into_iter()
                .chain(entry.links.iter())
            {
                if let Ok(url) = Url::parse(&link.href) {
                    let parts: Vec<&str> =
                        url.path().split('/').filter(|p| !p.is_empty()).collect();
                    if let Some(i) = parts.iter().position(|p| *p == "download" || *p == "cover")
                        && let Some(id) = parts.get(i + 1).filter(|id| id.parse::<u64>().is_ok())
                    {
                        return id.to_string();
                    }
                }
            }
        }
        if !entry.id.trim().is_empty() {
            return entry.id.trim().to_string();
        }
        entry
            .acquisition_links()
            .first()
            .map(|l| l.href.clone())
            .unwrap_or_else(|| entry.title.clone())
    }

    // MARK: Library client

    pub fn validate(&self) -> Result<()> {
        self.feed(&self.root_url()?)?;
        if let Some(kosync) = &self.kosync {
            kosync.validate(&self.transport)?;
        }
        Ok(())
    }

    pub fn home_shelves(&self) -> Result<Vec<Shelf>> {
        if self.is_calibre() {
            let new_url = self.opds("/new")?;
            let discover_url = self.opds("/discover")?;
            let new = self
                .page(&self.feed(&new_url)?, "", Some(Label::RecentlyAdded))
                .books;
            let discover = self
                .feed(&discover_url)
                .map(|f| self.page(&f, "", Some(Label::Discover)).books)
                .unwrap_or_default();
            let id = &self.server.id;
            return Ok([
                (format!("{id}-new"), Label::RecentlyAdded, new, new_url),
                (
                    format!("{id}-discover"),
                    Label::Discover,
                    discover,
                    discover_url,
                ),
            ]
            .into_iter()
            .filter(|(_, _, books, _)| !books.is_empty())
            .map(|(id, label, books, url)| Shelf {
                id,
                label,
                books: books.into_iter().take(20).collect(),
                more: Some(self.reference("", Some(label), &url)),
            })
            .collect());
        }
        let root = self.feed(&self.root_url()?)?;
        let keywords = ["neu", "new", "recent", "latest", "aktuell"];
        let Some((entry, link)) = root.entries.iter().find_map(|e| {
            let title = e.title.to_lowercase();
            if keywords.iter().any(|k| title.contains(k)) {
                e.navigation_link().map(|l| (e, l))
            } else {
                None
            }
        }) else {
            return Ok(vec![]);
        };
        let books = self.page(&self.feed(&link.href)?, &entry.title, None).books;
        if books.is_empty() {
            return Ok(vec![]);
        }
        Ok(vec![Shelf {
            id: format!("{}-new", self.server.id),
            label: Label::RecentlyAdded,
            books: books.into_iter().take(20).collect(),
            more: Some(self.reference(&entry.title, None, &link.href)),
        }])
    }

    pub fn catalog(&self, reference: Option<&CatalogRef>) -> Result<CatalogPage> {
        let Some(reference) = reference else {
            let mut page = self.page(
                &self.feed(&self.root_url()?)?,
                &server_display_name(&self.server),
                None,
            );
            if self.is_calibre() {
                page.title = server_display_name(&self.server);
                for folder in &mut page.folders {
                    folder.icon = Some(calibre_icon(&folder.reference.path).into());
                    folder.subtitle = None;
                }
            }
            return Ok(page);
        };
        if Url::parse(&reference.path).is_err() {
            return Err(CoreError::Invalid {
                detail: reference.path.clone(),
            });
        }
        Ok(self.page(
            &self.feed(&reference.path)?,
            &reference.title,
            reference.label,
        ))
    }

    fn search_url(&self, query: &str) -> Result<Option<String>> {
        let encoded = utf8_percent_encode(query, SEARCH).to_string();
        if self.is_calibre() {
            return Ok(Some(format!("{}/search/{encoded}", self.root_url()?)));
        }
        let mut cached = self
            .search_template
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if cached.is_none() {
            let root = self.feed(&self.root_url()?)?;
            let decode = |s: &str| percent_decode_str(s).decode_utf8_lossy().into_owned();
            if let Some(link) = root
                .links
                .iter()
                .find(|l| l.rel == "search" && decode(&l.href).contains("{searchTerms}"))
            {
                *cached = Some(decode(&link.href));
            } else if let Some(link) = root.search_link() {
                let response = send(
                    &self.transport,
                    HttpRequest::get(link.href.clone()).headers(&self.auth_headers()),
                )?;
                if let Some(template) = opds::open_search_template(&response.body) {
                    let absolute = resolve(&link.href, &template)
                        .map(|t| decode(&t))
                        .unwrap_or(template);
                    *cached = Some(absolute);
                }
            }
        }
        let Some(template) = cached.clone() else {
            return Ok(None);
        };
        let filled = template.replace("{searchTerms}", &encoded);
        static OPTIONAL: OnceLock<Regex> = OnceLock::new();
        Ok(Some(
            regex(&OPTIONAL, r"\{[^}]*\?\}")
                .replace_all(&filled, "")
                .into_owned(),
        ))
    }

    pub fn search(&self, query: &str) -> Result<Vec<Book>> {
        let Some(url) = self.search_url(query)? else {
            return Ok(vec![]);
        };
        Ok(self.page(&self.feed(&url)?, query, None).books)
    }

    pub fn reload(&self, book: &Book) -> Result<Book> {
        let mut book = book.clone();
        if self.is_calibre()
            && let Ok(html) = self.detail_page(&book)
            && let Some(read) = is_read(&html)
        {
            book.server_finished = Some(read);
        }
        Ok(book)
    }

    fn is_paged(book: &Book) -> bool {
        let format = book_format(book);
        !(format == BookFormat::Epub
            || format == BookFormat::Kepub
            || format_needs_conversion(format))
    }

    pub fn remote_progress(
        &self,
        book: &Book,
        local_file: Option<&str>,
    ) -> Result<Option<RemoteProgress>> {
        let (Some(kosync), Some(file)) = (&self.kosync, local_file) else {
            return Ok(None);
        };
        let Some(digest) = crate::kosync::koreader_digest(file) else {
            return Ok(None);
        };
        kosync.progress(&self.transport, &digest, Self::is_paged(book), &self.device)
    }

    pub fn push_progress(
        &self,
        position: &ReadingPosition,
        book: &Book,
        local_file: Option<&str>,
    ) -> Result<()> {
        if let (Some(kosync), Some(file)) = (&self.kosync, local_file)
            && let Some(digest) = crate::kosync::koreader_digest(file)
        {
            kosync.push(&self.transport, &digest, position, &self.device)?;
        }
        if self.is_calibre() && position.finished {
            self.set_finished(true, book)?;
        }
        Ok(())
    }

    // MARK: Calibre-Web read flag

    fn web(&self) -> &Mutex<WebSession> {
        self.web.as_ref().expect("Calibre-Web only")
    }

    /// Sends a request with the session's cookies and follows redirects itself,
    /// so cookies set along the way are kept.
    fn web_send(&self, mut request: HttpRequest) -> Result<HttpResponse> {
        for _ in 0..10 {
            request.follow_redirects = false;
            let cookie = {
                let session = self.web().lock().unwrap_or_else(|e| e.into_inner());
                session
                    .cookies
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            if !cookie.is_empty() {
                request = request.header("Cookie", cookie);
            }
            let mut response = self.transport.send(request.clone())?;
            {
                let mut session = self.web().lock().unwrap_or_else(|e| e.into_inner());
                for header in response
                    .headers
                    .iter()
                    .filter(|h| h.name.eq_ignore_ascii_case("set-cookie"))
                {
                    if let Some((name, value)) = header
                        .value
                        .split(';')
                        .next()
                        .and_then(|c| c.split_once('='))
                    {
                        session
                            .cookies
                            .insert(name.trim().into(), value.trim().into());
                    }
                }
            }
            if response.url.is_empty() {
                response.url = request.url.clone();
            }
            let location = response.header("Location").map(String::from);
            match (response.status, location) {
                (301 | 302 | 303 | 307 | 308, Some(location)) => {
                    let next =
                        resolve(&request.url, &location).ok_or_else(|| CoreError::Invalid {
                            detail: location.clone(),
                        })?;
                    if response.status == 303
                        || (request.method == "POST" && response.status <= 302)
                    {
                        request.method = "GET".into();
                        request.body = None;
                        request
                            .headers
                            .retain(|h| !h.name.eq_ignore_ascii_case("content-type"));
                    }
                    request.url = next;
                }
                _ => return check(response),
            }
        }
        Err(CoreError::UnexpectedStatus { status: 310 })
    }

    fn web_get(&self, path: &str) -> Result<HttpResponse> {
        self.web_send(HttpRequest::get(api_url(&self.server.base_url, path, &[])?))
    }

    fn login(&self) -> Result<()> {
        let page = self.web_get("/login")?;
        let token = csrf_token(&page.text()).ok_or(CoreError::CalibreLogin)?;
        let request = HttpRequest::new("POST", api_url(&self.server.base_url, "/login", &[])?)
            .form(&[
                ("username", &self.server.username),
                ("password", &self.secret),
                ("csrf_token", &token),
                ("remember_me", "on"),
                ("next", "/"),
            ]);
        let response = self.web_send(request)?;
        let path = Url::parse(&response.url)
            .map(|u| u.path().to_string())
            .unwrap_or_default();
        if path.ends_with("/login") || response.text().contains("id=\"password\"") {
            return Err(CoreError::CalibreLogin);
        }
        self.web()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .logged_in = true;
        Ok(())
    }

    /// Loads the book's web page; logs in first if needed.
    fn detail_page(&self, book: &Book) -> Result<String> {
        let logged_in = self
            .web()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .logged_in;
        if !logged_in {
            self.login()?;
        }
        let path = format!("/book/{}", book.remote_id);
        let mut response = self.web_get(&path)?;
        if response.url.contains("/login") {
            self.login()?;
            response = self.web_get(&path)?;
        }
        Ok(response.text())
    }

    pub fn set_finished(&self, finished: bool, book: &Book) -> Result<()> {
        if !self.is_calibre() {
            return Ok(());
        }
        let html = self.detail_page(book)?;
        let (Some(read), Some(token)) = (is_read(&html), csrf_token(&html)) else {
            return Err(CoreError::ReadState);
        };
        if read == finished {
            return Ok(());
        }
        let request = HttpRequest::new(
            "POST",
            api_url(
                &self.server.base_url,
                &format!("/ajax/toggleread/{}", book.remote_id),
                &[],
            )?,
        )
        .header("X-CSRFToken", token.clone())
        .form(&[("csrf_token", &token)]);
        self.web_send(request)?;
        Ok(())
    }
}

fn csrf_token(html: &str) -> Option<String> {
    static CSRF: OnceLock<Regex> = OnceLock::new();
    regex(&CSRF, r#"name="csrf_token" value="([^"]+)""#)
        .captures(html)
        .map(|c| c[1].to_string())
}

fn is_read(html: &str) -> Option<bool> {
    static INPUT: OnceLock<Regex> = OnceLock::new();
    static CHECKED: OnceLock<Regex> = OnceLock::new();
    let input = regex(&INPUT, r#"<input id="have_read_cb"[^>]*>"#)
        .find(html)?
        .as_str();
    Some(input.contains("checked>") || regex(&CHECKED, r"\schecked[\s>/]").is_match(input))
}

/// Calibre-Web puts series and tags into the description: "SERIES: Name [2.0]".
fn apply_calibre_content(book: &mut Book, entry: &Entry) {
    let Some(content) = entry.content.as_deref().map(opds::plain_text) else {
        return;
    };
    let mut summary = Vec::new();
    for line in content.split('\n') {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("SERIES:") {
            let value = value.trim();
            match (value.rfind('['), value.ends_with(']')) {
                (Some(open), true) => {
                    book.series = Some(value[..open].trim().to_string());
                    if let Ok(number) = value[open + 1..value.len() - 1].trim().parse::<f64>() {
                        book.series_index = Some(if number.fract() == 0.0 {
                            format!("{}", number as i64)
                        } else {
                            format!("{number}")
                        });
                    }
                }
                _ => book.series = Some(value.to_string()),
            }
        } else if trimmed.starts_with("TAGS:") || trimmed.starts_with("RATING:") {
            continue;
        } else {
            summary.push(line);
        }
    }
    let text = summary.join("\n").trim().to_string();
    book.summary = (!text.is_empty()).then_some(text);
}

fn calibre_icon(path: &str) -> &'static str {
    const RULES: [(&str, &str); 15] = [
        ("/opds/books", "alphabet"),
        ("/opds/hot", "flame"),
        ("/opds/new", "sparkles"),
        ("/opds/discover", "shuffle"),
        ("/opds/rated", "star"),
        ("/opds/readbooks", "check"),
        ("/opds/unreadbooks", "circle"),
        ("/opds/author", "author"),
        ("/opds/publisher", "publisher"),
        ("/opds/category", "tag"),
        ("/opds/series", "series"),
        ("/opds/language", "language"),
        ("/opds/ratings", "star"),
        ("/opds/formats", "file"),
        ("/opds/shelfindex", "bookmark"),
    ];
    RULES
        .iter()
        .find(|(p, _)| path.contains(p))
        .map(|(_, icon)| *icon)
        .unwrap_or("folder")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibre_markup() {
        let html = r#"<form><input type="hidden" name="csrf_token" value="abc123"/>
            <input id="have_read_cb" data-checked="Gelesen" type="checkbox" checked></form>"#;
        assert_eq!(csrf_token(html).as_deref(), Some("abc123"));
        assert_eq!(is_read(html), Some(true));
        assert_eq!(
            is_read(r#"<input id="have_read_cb" type="checkbox">"#),
            Some(false)
        );
        assert_eq!(is_read("<p>nothing</p>"), None);
    }

    #[test]
    fn series_from_content() {
        let mut book = Book::new("S", "1", "T");
        let entry = Entry {
            content: Some("TAGS: x\nSERIES: Klassiker [2.50]\nText.".into()),
            ..Default::default()
        };
        apply_calibre_content(&mut book, &entry);
        assert_eq!(book.series.as_deref(), Some("Klassiker"));
        assert_eq!(book.series_index.as_deref(), Some("2.5"));
        assert_eq!(book.summary.as_deref(), Some("Text."));
    }
}
