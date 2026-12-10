//! Komga REST API (https://komga.org/docs/openapi).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::http::{
    HttpHeader, HttpRequest, HttpTransport, api_url, basic_auth, iso_date, now_millis, parse_date,
    send, send_json,
};
use crate::model::*;

pub struct Komga {
    pub server: ServerConfig,
    pub secret: String,
    pub device: DeviceInfo,
    pub transport: Arc<dyn HttpTransport>,
}

const PAGE_SIZE: &str = "40";

#[derive(Deserialize)]
struct Page<T> {
    content: Vec<T>,
    last: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    status: String,
    media_type: String,
    media_profile: Option<String>,
    pages_count: u32,
}

#[derive(Deserialize)]
struct Author {
    name: String,
    role: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    title: String,
    summary: Option<String>,
    number: Option<String>,
    authors: Option<Vec<Author>>,
    release_date: Option<String>,
    tags: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ReadProgress {
    page: u32,
    completed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookDto {
    id: String,
    series_id: Option<String>,
    series_title: Option<String>,
    name: String,
    size_bytes: Option<i64>,
    oneshot: Option<bool>,
    media: Media,
    metadata: Metadata,
    read_progress: Option<ReadProgress>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeriesMetadata {
    title: String,
    reading_direction: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeriesDto {
    id: String,
    books_count: u32,
    metadata: SeriesMetadata,
}

#[derive(Deserialize)]
struct NamedDto {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct Locations {
    #[serde(skip_serializing_if = "Option::is_none")]
    progression: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_progression: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fragments: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Locator {
    href: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    locations: Option<Locations>,
}

#[derive(Serialize, Deserialize)]
struct Device {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize)]
struct Progression {
    device: Device,
    locator: Locator,
    modified: String,
}

impl Komga {
    pub fn auth_headers(&self) -> Vec<HttpHeader> {
        if self.server.uses_api_key {
            vec![HttpHeader {
                name: "X-API-Key".into(),
                value: self.secret.clone(),
            }]
        } else {
            vec![HttpHeader {
                name: "Authorization".into(),
                value: basic_auth(&self.server.username, &self.secret),
            }]
        }
    }

    fn url(&self, path: &str, query: &[(&str, &str)]) -> Result<String> {
        api_url(&self.server.base_url, path, query)
    }

    fn request(&self, method: &str, path: &str, query: &[(&str, &str)]) -> Result<HttpRequest> {
        Ok(HttpRequest::new(method, self.url(path, query)?).headers(&self.auth_headers()))
    }

    fn get<T: serde::de::DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T> {
        send_json(&self.transport, self.request("GET", path, query)?)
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

    fn book(&self, dto: BookDto) -> Book {
        let format = match dto.media.media_profile.as_deref() {
            Some("EPUB") => BookFormat::Epub,
            Some("PDF") => BookFormat::Pdf,
            _ => format_from_mime(&dto.media.media_type, Some(dto.name.clone())),
        };
        let all = dto.metadata.authors.unwrap_or_default();
        let mut names: Vec<String> = all
            .iter()
            .filter(|a| matches!(a.role.to_lowercase().as_str(), "writer" | "author"))
            .map(|a| a.name.clone())
            .collect();
        if names.is_empty() {
            names = all.iter().map(|a| a.name.clone()).collect();
        }
        let mut authors: Vec<String> = Vec::new();
        for name in names {
            if !authors.contains(&name) {
                authors.push(name);
            }
        }
        let pages = dto.media.pages_count;
        let progress = dto.read_progress.as_ref().map(|r| {
            if r.completed {
                1.0
            } else if pages > 0 {
                r.page as f64 / pages as f64
            } else {
                0.0
            }
        });
        let oneshot = dto.oneshot == Some(true);
        let mut book = Book::new(&self.server.id, &dto.id, &dto.metadata.title);
        book.authors = authors;
        book.series = if oneshot { None } else { dto.series_title };
        book.series_index = if oneshot { None } else { dto.metadata.number };
        book.summary = dto.metadata.summary.filter(|s| !s.trim().is_empty());
        book.cover_url = self
            .url(&format!("/api/v1/books/{}/thumbnail", dto.id), &[])
            .ok();
        if let Ok(url) = self.url(&format!("/api/v1/books/{}/file", dto.id), &[]) {
            book.links = vec![BookLink {
                format,
                url,
                size: dto.size_bytes,
            }];
        }
        book.komga = Some(KomgaInfo {
            profile: dto.media.media_profile.unwrap_or_else(|| "DIVINA".into()),
            page_count: pages,
            media_type: dto.media.media_type,
            series_id: dto.series_id,
            right_to_left: false,
        });
        book.published = dto.metadata.release_date;
        book.tags = dto.metadata.tags.unwrap_or_default();
        book.server_progress = progress;
        book.server_finished = dto.read_progress.map(|r| r.completed);
        book
    }

    fn books(&self, path: &str, query: &[(&str, &str)]) -> Result<(Vec<Book>, bool)> {
        let page: Page<BookDto> = self.get(path, query)?;
        let books = page
            .content
            .into_iter()
            .filter(|b| b.media.status == "READY")
            .map(|b| self.book(b))
            .collect();
        Ok((books, page.last.unwrap_or(true)))
    }

    pub fn validate(&self) -> Result<()> {
        send(
            &self.transport,
            self.request("GET", "/api/v2/users/me", &[])?,
        )?;
        Ok(())
    }

    pub fn home_shelves(&self) -> Result<Vec<Shelf>> {
        let progress = self.books(
            "/api/v1/books",
            &[
                ("read_status", "IN_PROGRESS"),
                ("sort", "readProgress.readDate,desc"),
                ("size", "20"),
            ],
        )?;
        let deck = self.books("/api/v1/books/ondeck", &[("size", "20")])?;
        let latest = self.books("/api/v1/books/latest", &[("size", "20")])?;
        let id = &self.server.id;
        Ok([
            (
                format!("{id}-progress"),
                Label::ContinueReading,
                progress.0,
                "inprogress",
            ),
            (format!("{id}-deck"), Label::OnDeck, deck.0, "ondeck"),
            (
                format!("{id}-latest"),
                Label::RecentlyAdded,
                latest.0,
                "latest",
            ),
        ]
        .into_iter()
        .filter(|(_, _, books, _)| !books.is_empty())
        .map(|(id, label, books, path)| Shelf {
            id,
            label,
            books,
            more: Some(self.reference("", Some(label), path)),
        })
        .collect())
    }

    pub fn catalog(&self, reference: Option<&CatalogRef>) -> Result<CatalogPage> {
        let Some(reference) = reference else {
            return self.root();
        };
        let page = reference.page.to_string();
        let (kind, id) = reference
            .path
            .split_once('/')
            .unwrap_or((reference.path.as_str(), ""));
        let page_of = |folders: Vec<CatalogFolder>, books: Vec<Book>, last: bool| CatalogPage {
            title: reference.title.clone(),
            label: reference.label,
            folders,
            books,
            next: if last { None } else { Some(reference.next()) },
        };
        let book_page = |path: &str, query: &[(&str, &str)]| -> Result<CatalogPage> {
            let mut query = query.to_vec();
            query.push(("page", &page));
            query.push(("size", PAGE_SIZE));
            let (books, last) = self.books(path, &query)?;
            Ok(page_of(vec![], books, last))
        };
        let series_page = |path: &str, query: &[(&str, &str)]| -> Result<CatalogPage> {
            let mut query = query.to_vec();
            query.push(("page", &page));
            query.push(("size", PAGE_SIZE));
            let result: Page<SeriesDto> = self.get(path, &query)?;
            let folders = result
                .content
                .into_iter()
                .map(|s| CatalogFolder {
                    book_count: Some(s.books_count),
                    cover_url: self
                        .url(&format!("/api/v1/series/{}/thumbnail", s.id), &[])
                        .ok(),
                    ..CatalogFolder::new(self.reference(
                        &s.metadata.title,
                        None,
                        &format!("series/{}", s.id),
                    ))
                })
                .collect();
            Ok(page_of(folders, vec![], result.last.unwrap_or(true)))
        };
        let named = |path: &str, child: &str, thumb: &str| -> Result<CatalogPage> {
            let result: Page<NamedDto> = self.get(path, &[("unpaged", "true")])?;
            let folders = result
                .content
                .into_iter()
                .map(|c| CatalogFolder {
                    cover_url: self.url(&format!("{thumb}/{}/thumbnail", c.id), &[]).ok(),
                    ..CatalogFolder::new(self.reference(
                        &c.name,
                        None,
                        &format!("{child}/{}", c.id),
                    ))
                })
                .collect();
            Ok(page_of(folders, vec![], true))
        };
        match kind {
            "inprogress" => book_page(
                "/api/v1/books",
                &[
                    ("read_status", "IN_PROGRESS"),
                    ("sort", "readProgress.readDate,desc"),
                ],
            ),
            "ondeck" => book_page("/api/v1/books/ondeck", &[]),
            "latest" => book_page("/api/v1/books/latest", &[]),
            "library" => series_page(
                "/api/v1/series",
                &[("library_id", id), ("sort", "metadata.titleSort,asc")],
            ),
            "librarybooks" => book_page(
                "/api/v1/books",
                &[("library_id", id), ("sort", "metadata.title,asc")],
            ),
            "series" => book_page(
                &format!("/api/v1/series/{id}/books"),
                &[("sort", "metadata.numberSort,asc")],
            ),
            "collections" => named("/api/v1/collections", "collection", "/api/v1/collections"),
            "collection" => series_page(&format!("/api/v1/collections/{id}/series"), &[]),
            "readlists" => named("/api/v1/readlists", "readlist", "/api/v1/readlists"),
            "readlist" => book_page(&format!("/api/v1/readlists/{id}/books"), &[]),
            other => Err(CoreError::Invalid {
                detail: format!("unknown catalog path: {other}"),
            }),
        }
    }

    fn root(&self) -> Result<CatalogPage> {
        let libraries: Vec<NamedDto> = self.get("/api/v1/libraries", &[])?;
        let fixed = |label: Label, path: &str, icon: &str| CatalogFolder {
            icon: Some(icon.into()),
            ..CatalogFolder::new(self.reference("", Some(label), path))
        };
        let mut folders = vec![
            fixed(Label::ContinueReading, "inprogress", "book"),
            fixed(Label::OnDeck, "ondeck", "next"),
            fixed(Label::RecentlyAdded, "latest", "sparkles"),
        ];
        for library in libraries {
            folders.push(CatalogFolder {
                subtitle_label: Some(Label::Series),
                icon: Some("series".into()),
                ..CatalogFolder::new(self.reference(
                    &library.name,
                    None,
                    &format!("library/{}", library.id),
                ))
            });
            folders.push(CatalogFolder {
                subtitle_label: Some(Label::Books),
                icon: Some("books".into()),
                ..CatalogFolder::new(self.reference(
                    &library.name,
                    Some(Label::AllBooksIn),
                    &format!("librarybooks/{}", library.id),
                ))
            });
        }
        folders.push(fixed(Label::Collections, "collections", "collection"));
        folders.push(fixed(Label::ReadingLists, "readlists", "list"));
        Ok(CatalogPage {
            title: server_display_name(&self.server),
            label: None,
            folders,
            books: vec![],
            next: None,
        })
    }

    pub fn search(&self, query: &str) -> Result<Vec<Book>> {
        Ok(self
            .books("/api/v1/books", &[("search", query), ("size", PAGE_SIZE)])?
            .0)
    }

    pub fn reload(&self, book: &Book) -> Result<Book> {
        let mut result = self.book(self.get(&format!("/api/v1/books/{}", book.remote_id), &[])?);
        let series_id = result.komga.as_ref().and_then(|k| k.series_id.clone());
        if let Some(series_id) = series_id
            && let Ok(series) = self.get::<SeriesDto>(&format!("/api/v1/series/{series_id}"), &[])
            && let Some(info) = &mut result.komga
        {
            info.right_to_left =
                series.metadata.reading_direction.as_deref() == Some("RIGHT_TO_LEFT");
        }
        Ok(result)
    }

    pub fn remote_progress(&self, book: &Book) -> Result<Option<RemoteProgress>> {
        let request = self
            .request(
                "GET",
                &format!("/api/v1/books/{}/progression", book.remote_id),
                &[],
            )?
            .header("Accept", "application/json");
        let response = send(&self.transport, request)?;
        if response.status != 200 || response.body.is_empty() {
            return Ok(None);
        }
        let progression: Progression = serde_json::from_slice(&response.body)?;
        let Some(modified) = parse_date(&progression.modified) else {
            return Ok(None);
        };
        let locations = progression.locator.locations.clone().unwrap_or_default();
        let mut position = ReadingPosition::at(locations.total_progression.unwrap_or(0.0));
        let info = book.komga.as_ref();
        if info.is_some_and(|k| k.profile == "EPUB") {
            position.href = Some(progression.locator.href.clone());
            position.progression = locations.progression;
            position.locator_json = serde_json::to_string(&progression.locator).ok();
        } else {
            position.page = locations.position;
            position.page_count = info.map(|k| k.page_count);
            if let (Some(page), Some(count)) = (locations.position, info.map(|k| k.page_count))
                && count > 0
            {
                position.progress = page as f64 / count as f64;
            }
        }
        if let Ok(dto) = self.get::<BookDto>(&format!("/api/v1/books/{}", book.remote_id), &[])
            && dto.read_progress.is_some_and(|r| r.completed)
        {
            position.finished = true;
            position.progress = 1.0;
        }
        Ok(Some(RemoteProgress { position, modified }))
    }

    pub fn push_progress(&self, position: &ReadingPosition, book: &Book) -> Result<()> {
        let is_epub = book.komga.as_ref().is_some_and(|k| k.profile == "EPUB");
        let mut locator = if is_epub {
            let Some(href) = &position.href else {
                return Ok(());
            };
            Locator {
                href: href.clone(),
                kind: "application/xhtml+xml".into(),
                title: None,
                locations: Some(Locations {
                    progression: Some(position.progression.unwrap_or(0.0)),
                    total_progression: Some(position.progress),
                    ..Default::default()
                }),
            }
        } else {
            let Some(page) = position.page else {
                return Ok(());
            };
            Locator {
                href: String::new(),
                kind: String::new(),
                title: None,
                locations: Some(Locations {
                    total_progression: Some(position.progress),
                    position: Some(page),
                    ..Default::default()
                }),
            }
        };
        if is_epub
            && let Some(decoded) = position
                .locator_json
                .as_deref()
                .and_then(|j| serde_json::from_str::<Locator>(j).ok())
        {
            locator.kind = decoded.kind;
            locator.title = decoded.title;
        }
        let body = Progression {
            device: Device {
                id: self.device.id.clone(),
                name: self.device.name.clone(),
            },
            locator,
            modified: iso_date(now_millis()),
        };
        let request = self
            .request(
                "PUT",
                &format!("/api/v1/books/{}/progression", book.remote_id),
                &[],
            )?
            .json(&serde_json::to_value(body)?);
        send(&self.transport, request)?;
        if position.finished {
            self.set_finished(true, book)?;
        }
        Ok(())
    }

    pub fn set_finished(&self, finished: bool, book: &Book) -> Result<()> {
        let path = format!("/api/v1/books/{}/read-progress", book.remote_id);
        let request = if finished {
            self.request("PATCH", &path, &[])?
                .json(&serde_json::json!({ "completed": true }))
        } else {
            self.request("DELETE", &path, &[])?
        };
        send(&self.transport, request)?;
        Ok(())
    }

    /// Page image addresses for books Komga streams page by page (1-based).
    pub fn page_urls(&self, book: &Book) -> Option<Vec<String>> {
        let info = book
            .komga
            .as_ref()
            .filter(|k| k.profile == "DIVINA" && k.page_count > 0)?;
        (1..=info.page_count)
            .map(|n| {
                self.url(&format!("/api/v1/books/{}/pages/{n}", book.remote_id), &[])
                    .ok()
            })
            .collect()
    }
}
