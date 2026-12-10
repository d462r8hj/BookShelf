//! The data model shared by all apps. Field names follow the Swift app.

use serde::{Deserialize, Serialize};

// MARK: Servers

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "camelCase")]
pub enum ServerKind {
    Komga,
    CalibreWeb,
    Opds,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub id: String,
    pub kind: ServerKind,
    pub name: String,
    pub base_url: String,
    pub username: String,
    /// Komga only: the secret is an API key instead of a password.
    #[serde(default)]
    pub uses_api_key: bool,
    /// Optional KOReader sync server for reading progress.
    #[serde(default)]
    pub kosync_url: Option<String>,
    #[serde(default)]
    pub kosync_user: Option<String>,
}

#[uniffi::export]
pub fn new_server_id() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

/// The name to show: the server's name, or its host and port.
#[uniffi::export]
pub fn server_display_name(server: &ServerConfig) -> String {
    if !server.name.trim().is_empty() {
        return server.name.trim().to_string();
    }
    match url::Url::parse(&server.base_url) {
        Ok(url) => {
            let mut host = url.host_str().unwrap_or(&server.base_url).to_string();
            if let Some(port) = url.port() {
                host.push_str(&format!(":{port}"));
            }
            host
        }
        Err(_) => server.base_url.clone(),
    }
}

// MARK: Formats

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum BookFormat {
    Epub,
    Kepub,
    Azw3,
    Mobi,
    Azw,
    Pdf,
    Cbz,
    Cbr,
    Cb7,
    Fb2,
    Txt,
    Unknown,
}

#[uniffi::export]
pub fn format_from_extension(extension: &str) -> BookFormat {
    use BookFormat::*;
    match extension.to_lowercase().as_str() {
        "epub" => Epub,
        "kepub" => Kepub,
        "azw3" | "kf8" => Azw3,
        "mobi" | "prc" => Mobi,
        "azw" => Azw,
        "pdf" => Pdf,
        "cbz" | "zip" => Cbz,
        "cbr" | "rar" => Cbr,
        "cb7" | "7z" => Cb7,
        "fb2" => Fb2,
        "txt" => Txt,
        _ => Unknown,
    }
}

/// The format for a MIME type; `title` (a file name or extension) is the fallback.
#[uniffi::export]
pub fn format_from_mime(mime: &str, title: Option<String>) -> BookFormat {
    use BookFormat::*;
    let mime = mime.split(';').next().unwrap_or("").trim().to_lowercase();
    match mime.as_str() {
        "application/epub+zip" => Epub,
        "application/kepub+zip" => Kepub,
        "application/x-mobi8-ebook" | "application/vnd.amazon.mobi8-ebook" => Azw3,
        "application/x-mobipocket-ebook" | "application/x-mobi" => Mobi,
        "application/vnd.amazon.ebook" => Azw,
        "application/pdf" => Pdf,
        "application/x-cbz" | "application/vnd.comicbook+zip" | "application/zip" => Cbz,
        "application/x-cbr"
        | "application/vnd.comicbook-rar"
        | "application/x-rar-compressed"
        | "application/x-rar" => Cbr,
        "application/x-cb7" | "application/x-7z-compressed" => Cb7,
        "application/x-fictionbook+xml" | "application/fb2+zip" => Fb2,
        "text/plain" => Txt,
        _ => {
            let title = title.unwrap_or_default();
            let ext = title.rsplit('.').next().unwrap_or(&title);
            format_from_extension(ext)
        }
    }
}

#[uniffi::export]
pub fn format_extension(format: BookFormat) -> String {
    match format {
        BookFormat::Unknown => "bin".into(),
        other => serde_json::to_value(other)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default(),
    }
}

#[uniffi::export]
pub fn format_display_name(format: BookFormat) -> String {
    match format {
        BookFormat::Kepub => "KEPUB".into(),
        BookFormat::Unknown => String::new(),
        other => format_extension(other).to_uppercase(),
    }
}

#[uniffi::export]
pub fn format_is_comic(format: BookFormat) -> bool {
    matches!(format, BookFormat::Cbz | BookFormat::Cbr | BookFormat::Cb7)
}

#[uniffi::export]
pub fn format_needs_conversion(format: BookFormat) -> bool {
    matches!(
        format,
        BookFormat::Mobi | BookFormat::Azw3 | BookFormat::Azw
    )
}

/// Formats the readers can open from a file.
#[uniffi::export]
pub fn format_can_open_locally(format: BookFormat) -> bool {
    use BookFormat::*;
    matches!(format, Epub | Kepub | Azw3 | Mobi | Azw | Pdf | Cbz | Txt)
}

/// Order of preference when a server offers several formats.
#[uniffi::export]
pub fn format_rank(format: BookFormat) -> u32 {
    use BookFormat::*;
    match format {
        Epub => 0,
        Kepub => 1,
        Azw3 => 2,
        Mobi => 3,
        Azw => 4,
        Pdf => 5,
        Cbz => 6,
        Txt => 7,
        Cbr => 8,
        Cb7 => 9,
        Fb2 => 10,
        Unknown => 11,
    }
}

// MARK: Books

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct BookLink {
    pub format: BookFormat,
    pub url: String,
    pub size: Option<i64>,
}

/// Komga-specific details of a book.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct KomgaInfo {
    /// EPUB, PDF or DIVINA.
    pub profile: String,
    pub page_count: u32,
    pub media_type: String,
    pub series_id: Option<String>,
    #[serde(default)]
    pub right_to_left: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    /// "serverID|remoteID"
    pub id: String,
    pub server_id: String,
    pub remote_id: String,
    pub title: String,
    #[serde(default)]
    pub authors: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub summary: Option<String>,
    pub cover_url: Option<String>,
    #[serde(default)]
    pub links: Vec<BookLink>,
    pub komga: Option<KomgaInfo>,
    pub published: Option<String>,
    pub publisher: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Progress as last reported by the server, 0...1.
    pub server_progress: Option<f64>,
    pub server_finished: Option<bool>,
}

#[uniffi::export]
pub fn make_book_id(server_id: &str, remote_id: &str) -> String {
    format!("{server_id}|{remote_id}")
}

impl Book {
    pub fn new(server_id: &str, remote_id: &str, title: &str) -> Self {
        Book {
            id: make_book_id(server_id, remote_id),
            server_id: server_id.into(),
            remote_id: remote_id.into(),
            title: title.into(),
            authors: vec![],
            series: None,
            series_index: None,
            summary: None,
            cover_url: None,
            links: vec![],
            komga: None,
            published: None,
            publisher: None,
            tags: vec![],
            server_progress: None,
            server_finished: None,
        }
    }

    pub fn is_divina(&self) -> bool {
        self.komga.as_ref().is_some_and(|k| k.profile == "DIVINA")
    }
}

/// The link the app opens: the best format the readers support.
#[uniffi::export]
pub fn book_preferred_link(book: &Book) -> Option<BookLink> {
    let divina = book.is_divina();
    book.links
        .iter()
        .filter(|l| format_can_open_locally(l.format) || divina)
        .min_by_key(|l| format_rank(l.format))
        .or_else(|| book.links.iter().min_by_key(|l| format_rank(l.format)))
        .cloned()
}

#[uniffi::export]
pub fn book_format(book: &Book) -> BookFormat {
    book_preferred_link(book)
        .map(|l| l.format)
        .unwrap_or(BookFormat::Unknown)
}

#[uniffi::export]
pub fn book_is_comic(book: &Book) -> bool {
    book.is_divina() || format_is_comic(book_format(book))
}

/// Whether the app has a way to show this book.
#[uniffi::export]
pub fn book_is_readable(book: &Book) -> bool {
    book.is_divina() || book_preferred_link(book).is_some_and(|l| format_can_open_locally(l.format))
}

// MARK: Catalog

/// Localizable names the core uses for shelves and folders. The apps translate them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
pub enum Label {
    ContinueReading,
    OnDeck,
    RecentlyAdded,
    Discover,
    Series,
    Books,
    /// "<title>: All Books"
    AllBooksIn,
    Collections,
    ReadingLists,
}

/// A place in a server's catalog. `path` is interpreted by the server's client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRef {
    pub server_id: String,
    pub title: String,
    /// When set, the app shows this label (with `title` filled in) instead of `title`.
    pub label: Option<Label>,
    pub path: String,
    pub page: u32,
}

impl CatalogRef {
    pub fn next(&self) -> CatalogRef {
        CatalogRef {
            page: self.page + 1,
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct CatalogFolder {
    pub reference: CatalogRef,
    pub subtitle: Option<String>,
    pub subtitle_label: Option<Label>,
    /// Number of books, where the server says (Komga series).
    pub book_count: Option<u32>,
    pub cover_url: Option<String>,
    /// A generic icon name: book, sparkles, series, collection, list, author, tag, star, folder …
    pub icon: Option<String>,
}

impl CatalogFolder {
    pub fn new(reference: CatalogRef) -> Self {
        CatalogFolder {
            reference,
            subtitle: None,
            subtitle_label: None,
            book_count: None,
            cover_url: None,
            icon: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPage {
    pub title: String,
    pub label: Option<Label>,
    pub folders: Vec<CatalogFolder>,
    pub books: Vec<Book>,
    pub next: Option<CatalogRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    pub id: String,
    pub label: Label,
    pub books: Vec<Book>,
    pub more: Option<CatalogRef>,
}

// MARK: Reading progress

/// A position inside a book as the reader reports it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct ReadingPosition {
    /// 0...1 across the whole book.
    pub progress: f64,
    /// Readium locator JSON (EPUB).
    #[serde(rename = "locatorJSON", default)]
    pub locator_json: Option<String>,
    /// 1-based page (PDF, comics).
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_count: Option<u32>,
    /// EPUB: href and progression inside the resource, and index of the resource.
    #[serde(default)]
    pub href: Option<String>,
    #[serde(default)]
    pub progression: Option<f64>,
    #[serde(default)]
    pub resource_index: Option<u32>,
    #[serde(default)]
    pub finished: bool,
}

impl ReadingPosition {
    pub fn at(progress: f64) -> Self {
        ReadingPosition {
            progress,
            ..Default::default()
        }
    }
}

/// Progress stored on a server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProgress {
    pub position: ReadingPosition,
    /// Unix milliseconds.
    pub modified: i64,
}

/// Who is reading: sent with progress so a device can skip its own updates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
}

// MARK: Library

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
    pub book: Book,
    /// Unix milliseconds.
    pub added_at: i64,
    pub last_opened: Option<i64>,
    pub position: Option<ReadingPosition>,
    /// When the position last changed on this device.
    pub position_updated_at: Option<i64>,
    /// The position has not reached the server yet.
    #[serde(default)]
    pub needs_sync: bool,
    pub finished_synced: Option<bool>,
}

#[uniffi::export]
pub fn entry_progress(entry: &LibraryEntry) -> f64 {
    if let Some(position) = &entry.position {
        return if position.finished {
            1.0
        } else {
            position.progress
        };
    }
    if entry.book.server_finished == Some(true) {
        return 1.0;
    }
    entry.book.server_progress.unwrap_or(0.0)
}

#[uniffi::export]
pub fn entry_is_finished(entry: &LibraryEntry) -> bool {
    entry
        .position
        .as_ref()
        .map(|p| p.finished)
        .or(entry.book.server_finished)
        .unwrap_or(false)
}

#[uniffi::export]
pub fn entry_is_started(entry: &LibraryEntry) -> bool {
    entry_progress(entry) > 0.001 && !entry_is_finished(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(
            format_from_mime("application/epub+zip; charset=x", None),
            BookFormat::Epub
        );
        assert_eq!(
            format_from_mime("application/octet-stream", Some("book.AZW3".into())),
            BookFormat::Azw3
        );
        assert_eq!(format_extension(BookFormat::Cb7), "cb7");
        assert_eq!(format_display_name(BookFormat::Epub), "EPUB");
    }

    #[test]
    fn preferred_link() {
        let mut book = Book::new("S", "1", "T");
        book.links = vec![
            BookLink {
                format: BookFormat::Pdf,
                url: "p".into(),
                size: None,
            },
            BookLink {
                format: BookFormat::Cbr,
                url: "c".into(),
                size: None,
            },
            BookLink {
                format: BookFormat::Mobi,
                url: "m".into(),
                size: None,
            },
        ];
        assert_eq!(book_format(&book), BookFormat::Mobi);
        book.links.retain(|l| l.format == BookFormat::Cbr);
        assert_eq!(book_format(&book), BookFormat::Cbr);
        assert!(!book_is_readable(&book));
    }

    #[test]
    fn display_name() {
        let server = ServerConfig {
            id: new_server_id(),
            kind: ServerKind::Komga,
            name: " ".into(),
            base_url: "http://nas.local:25600/komga".into(),
            username: String::new(),
            uses_api_key: false,
            kosync_url: None,
            kosync_user: None,
        };
        assert_eq!(server_display_name(&server), "nas.local:25600");
    }
}
