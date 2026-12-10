//! One client per configured server. Calls block; apps call them off the main thread.

use std::sync::Arc;

use crate::calibre::OpdsClient;
use crate::error::Result;
use crate::http::{HttpHeader, HttpRequest, HttpTransport, api_url};
use crate::komga::Komga;
use crate::kosync::KoSync;
use crate::model::*;

enum Backend {
    Komga(Komga),
    Opds(OpdsClient),
}

#[derive(uniffi::Object)]
pub struct ServerClient {
    server: ServerConfig,
    backend: Backend,
}

#[uniffi::export]
impl ServerClient {
    /// `secret` is the password or API key; `kosync_password` the KOReader sync password.
    #[uniffi::constructor]
    pub fn new(
        server: ServerConfig,
        secret: String,
        kosync_password: Option<String>,
        device: DeviceInfo,
        transport: Arc<dyn HttpTransport>,
    ) -> Arc<Self> {
        let kosync = match (&server.kosync_url, kosync_password) {
            (Some(url), Some(password)) if !url.trim().is_empty() => Some(KoSync {
                base_url: url.trim().to_string(),
                user: server.kosync_user.clone().unwrap_or_default(),
                password,
            }),
            _ => None,
        };
        let backend = match server.kind {
            ServerKind::Komga => Backend::Komga(Komga {
                server: server.clone(),
                secret,
                device,
                transport,
            }),
            ServerKind::CalibreWeb | ServerKind::Opds => Backend::Opds(OpdsClient::new(
                server.clone(),
                secret,
                kosync,
                device,
                transport,
            )),
        };
        Arc::new(ServerClient { server, backend })
    }

    pub fn server(&self) -> ServerConfig {
        self.server.clone()
    }

    /// Headers needed for any request to this server (covers, files, pages).
    pub fn auth_headers(&self) -> Vec<HttpHeader> {
        match &self.backend {
            Backend::Komga(c) => c.auth_headers(),
            Backend::Opds(c) => c.auth_headers(),
        }
    }

    /// Whether the server can store a "read" flag.
    pub fn supports_read_state(&self) -> bool {
        match &self.backend {
            Backend::Komga(_) => true,
            Backend::Opds(c) => c.supports_read_state(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        match &self.backend {
            Backend::Komga(c) => c.validate(),
            Backend::Opds(c) => c.validate(),
        }
    }

    pub fn home_shelves(&self) -> Result<Vec<Shelf>> {
        match &self.backend {
            Backend::Komga(c) => c.home_shelves(),
            Backend::Opds(c) => c.home_shelves(),
        }
    }

    /// The catalog's root (`None`) or a place in it.
    pub fn catalog(&self, reference: Option<CatalogRef>) -> Result<CatalogPage> {
        match &self.backend {
            Backend::Komga(c) => c.catalog(reference.as_ref()),
            Backend::Opds(c) => c.catalog(reference.as_ref()),
        }
    }

    pub fn search(&self, query: String) -> Result<Vec<Book>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        match &self.backend {
            Backend::Komga(c) => c.search(query.trim()),
            Backend::Opds(c) => c.search(query.trim()),
        }
    }

    /// Fresh details of a book (read flag, reading direction).
    pub fn reload(&self, book: Book) -> Result<Book> {
        match &self.backend {
            Backend::Komga(c) => c.reload(&book),
            Backend::Opds(c) => c.reload(&book),
        }
    }

    /// The position stored on the server. OPDS servers need the downloaded file
    /// for the KOReader fingerprint.
    pub fn remote_progress(
        &self,
        book: Book,
        local_file: Option<String>,
    ) -> Result<Option<RemoteProgress>> {
        match &self.backend {
            Backend::Komga(c) => c.remote_progress(&book),
            Backend::Opds(c) => c.remote_progress(&book, local_file.as_deref()),
        }
    }

    pub fn push_progress(
        &self,
        position: ReadingPosition,
        book: Book,
        local_file: Option<String>,
    ) -> Result<()> {
        match &self.backend {
            Backend::Komga(c) => c.push_progress(&position, &book),
            Backend::Opds(c) => c.push_progress(&position, &book, local_file.as_deref()),
        }
    }

    pub fn set_finished(&self, finished: bool, book: Book) -> Result<()> {
        match &self.backend {
            Backend::Komga(c) => c.set_finished(finished, &book),
            Backend::Opds(c) => c.set_finished(finished, &book),
        }
    }

    /// Page image addresses for books the server streams page by page (Komga DIVINA).
    pub fn page_urls(&self, book: Book) -> Option<Vec<String>> {
        match &self.backend {
            Backend::Komga(c) => c.page_urls(&book),
            Backend::Opds(_) => None,
        }
    }

    /// The request that downloads the book's preferred file.
    pub fn file_request(&self, book: Book) -> Option<HttpRequest> {
        let link = book_preferred_link(&book)?;
        Some(HttpRequest::get(link.url).headers(&self.auth_headers()))
    }

    /// A request with this server's credentials, for covers and other resources.
    pub fn authorized_request(&self, url: String) -> HttpRequest {
        HttpRequest::get(url).headers(&self.auth_headers())
    }
}

/// Checks and normalizes an address the user typed ("nas:8083" → "http://nas:8083").
#[uniffi::export]
pub fn normalize_server_url(input: String) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let url = url::Url::parse(&with_scheme).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    api_url(url.as_str(), "", &[])
        .ok()
        .map(|s| s.trim_end_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CoreError;
    use crate::http::HttpResponse;
    use std::sync::Mutex;

    /// Answers requests from a table and records them.
    #[allow(clippy::type_complexity)]
    struct Fake {
        routes: Vec<(
            &'static str,
            u16,
            Vec<(&'static str, &'static str)>,
            &'static str,
        )>,
        log: Mutex<Vec<HttpRequest>>,
    }

    impl HttpTransport for Fake {
        fn send(&self, request: HttpRequest) -> std::result::Result<HttpResponse, CoreError> {
            self.log.lock().unwrap().push(request.clone());
            let route = self
                .routes
                .iter()
                .find(|(pattern, ..)| {
                    let key = format!("{} {}", request.method, request.url);
                    match pattern.strip_prefix('=') {
                        Some(exact) => key == exact,
                        None => key.contains(pattern),
                    }
                })
                .ok_or(CoreError::Network {
                    detail: format!("no route: {}", request.url),
                })?;
            Ok(HttpResponse {
                status: route.1,
                url: request.url.clone(),
                headers: route
                    .2
                    .iter()
                    .map(|(n, v)| HttpHeader {
                        name: n.to_string(),
                        value: v.to_string(),
                    })
                    .collect(),
                body: route.3.as_bytes().to_vec(),
            })
        }
    }

    fn server(kind: ServerKind, url: &str) -> ServerConfig {
        ServerConfig {
            id: "SRV".into(),
            kind,
            name: "Test".into(),
            base_url: url.into(),
            username: "test".into(),
            uses_api_key: false,
            kosync_url: None,
            kosync_user: None,
        }
    }

    fn device() -> DeviceInfo {
        DeviceInfo {
            id: "dev".into(),
            name: "BookShelf (Test)".into(),
        }
    }

    const BOOK: &str = r#"{"id":"k1","seriesId":"s1","seriesTitle":"Reihe","name":"abend.epub","sizeBytes":100,
        "media":{"status":"READY","mediaType":"application/epub+zip","mediaProfile":"EPUB","pagesCount":6},
        "metadata":{"title":"Ein stiller Abend","number":"1","authors":[{"name":"Lena","role":"writer"},{"name":"Max","role":"editor"}],"tags":["Test"]},
        "readProgress":{"page":3,"completed":false}}"#;

    #[test]
    fn komga_shelves_and_progress() {
        let page = format!(r#"{{"content":[{BOOK}],"last":true}}"#);
        let page: &'static str = Box::leak(page.into_boxed_str());
        let fake = Arc::new(Fake {
            routes: vec![
                (
                    "/progression",
                    200,
                    vec![],
                    r#"{"device":{"id":"x","name":"y"},"locator":{"href":"OEBPS/ch3.xhtml","type":"application/xhtml+xml","locations":{"progression":0.25,"totalProgression":0.5}},"modified":"2026-01-02T03:04:05Z"}"#,
                ),
                ("/api/v1/books/k1", 200, vec![], BOOK),
                ("/api/v1/books", 200, vec![], page),
            ],
            log: Mutex::new(vec![]),
        });
        let client = ServerClient::new(
            server(ServerKind::Komga, "http://h/komga"),
            "test".into(),
            None,
            device(),
            fake.clone(),
        );
        let shelves = client.home_shelves().unwrap();
        assert_eq!(shelves.len(), 3);
        let book = &shelves[0].books[0];
        assert_eq!(book.id, "SRV|k1");
        assert_eq!(book.authors, vec!["Lena"]);
        assert_eq!(book.server_progress, Some(0.5));
        assert_eq!(
            book.cover_url.as_deref(),
            Some("http://h/komga/api/v1/books/k1/thumbnail")
        );
        let first = fake.log.lock().unwrap()[0].clone();
        assert_eq!(
            first.url,
            "http://h/komga/api/v1/books?read_status=IN_PROGRESS&size=20&sort=readProgress.readDate%2Cdesc"
        );
        assert!(
            first
                .headers
                .iter()
                .any(|h| h.name == "Authorization" && h.value == "Basic dGVzdDp0ZXN0")
        );

        let remote = client.remote_progress(book.clone(), None).unwrap().unwrap();
        assert_eq!(remote.position.href.as_deref(), Some("OEBPS/ch3.xhtml"));
        assert_eq!(remote.position.progress, 0.5);
        assert_eq!(remote.modified, 1767323045000);

        client
            .push_progress(remote.position.clone(), book.clone(), None)
            .unwrap();
        let log = fake.log.lock().unwrap();
        let put = log.iter().rev().find(|r| r.method == "PUT").unwrap();
        let body: serde_json::Value = serde_json::from_slice(put.body.as_ref().unwrap()).unwrap();
        assert_eq!(body["locator"]["href"], "OEBPS/ch3.xhtml");
        assert_eq!(body["locator"]["locations"]["totalProgression"], 0.5);
        assert_eq!(body["device"]["name"], "BookShelf (Test)");
    }

    #[test]
    fn calibre_catalog_ids_and_login() {
        let feed = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Calibre</title>
          <entry><title>Faust</title><id>urn:uuid:x</id>
            <link rel="http://opds-spec.org/acquisition" href="/opds/download/7/mobi/" type="application/x-mobipocket-ebook"/>
          </entry></feed>"#;
        let fake = Arc::new(Fake {
            routes: vec![
                (
                    "POST http://h:8083/login",
                    302,
                    vec![("Location", "/"), ("Set-Cookie", "remember=1; Path=/")],
                    "",
                ),
                (
                    "/login",
                    200,
                    vec![("Set-Cookie", "session=abc; HttpOnly")],
                    r#"<input name="csrf_token" value="tok">"#,
                ),
                (
                    "=GET http://h:8083/",
                    200,
                    vec![],
                    "<html>Bibliothek</html>",
                ),
                (
                    "/book/7",
                    200,
                    vec![],
                    r#"<input name="csrf_token" value="tok2"><input id="have_read_cb" type="checkbox">"#,
                ),
                ("/ajax/toggleread/7", 200, vec![], "{}"),
                ("/opds", 200, vec![], feed),
            ],
            log: Mutex::new(vec![]),
        });
        let client = ServerClient::new(
            server(ServerKind::CalibreWeb, "http://h:8083"),
            "pw".into(),
            None,
            device(),
            fake.clone(),
        );
        let page = client.catalog(None).unwrap();
        let book = page.books[0].clone();
        assert_eq!(book.remote_id, "7");
        assert_eq!(book_format(&book), BookFormat::Mobi);
        client.set_finished(true, book).unwrap();
        let log = fake.log.lock().unwrap();
        let toggle = log
            .iter()
            .find(|r| r.url.ends_with("/ajax/toggleread/7"))
            .unwrap();
        assert!(
            toggle
                .headers
                .iter()
                .any(|h| h.name == "Cookie" && h.value == "remember=1; session=abc")
        );
        assert!(
            toggle
                .headers
                .iter()
                .any(|h| h.name == "X-CSRFToken" && h.value == "tok2")
        );
    }

    #[test]
    fn urls() {
        assert_eq!(
            normalize_server_url(" nas:8083/ ".into()).as_deref(),
            Some("http://nas:8083")
        );
        assert_eq!(
            normalize_server_url("https://h/komga/".into()).as_deref(),
            Some("https://h/komga")
        );
        assert_eq!(normalize_server_url("ftp://h".into()), None);
        assert_eq!(normalize_server_url("".into()), None);
    }
}
