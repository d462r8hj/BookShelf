//! BookShelf desktop service, shared by the Linux (GTK) and Windows (WinUI) apps.
//!
//! Holds the state the mobile apps keep in their own layers: the server list,
//! secrets, the library, downloads and cover cache. All calls block; the apps
//! call them from worker threads. The Windows app reaches it through [`ffi`].

pub mod ffi;
pub mod i18n;

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bookshelf_core::native::NativeTransport;
use bookshelf_core::*;
use serde::{Deserialize, Serialize};

/// Shelves (or the error) of one server.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerShelves {
    pub server: ServerConfig,
    pub shelves: Vec<Shelf>,
    pub error: Option<CoreError>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerBooks {
    pub server: ServerConfig,
    pub books: Vec<Book>,
    pub error: Option<CoreError>,
}

#[derive(Default, Serialize, Deserialize)]
struct SecretFile {
    secrets: HashMap<String, String>,
    kosync: HashMap<String, String>,
}

/// Bytes done, total (0 if unknown) and the cancel flag of a running download.
type Running = (u64, u64, Arc<AtomicBool>);

pub struct Desktop {
    data_dir: PathBuf,
    cache_dir: PathBuf,
    servers: Arc<ServerStore>,
    library: Arc<BookLibrary>,
    secrets: Mutex<SecretFile>,
    clients: Mutex<HashMap<String, Arc<ServerClient>>>,
    transport: Arc<NativeTransport>,
    device: DeviceInfo,
    /// Running downloads: book id → (bytes done, total or 0, cancel flag).
    downloads: Mutex<HashMap<String, Running>>,
}

impl Desktop {
    /// Opens the state in `data_dir` (servers, library, downloads) with covers cached in `cache_dir`.
    pub fn new(
        data_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        device_name: &str,
    ) -> Result<Self, CoreError> {
        let data_dir = data_dir.into();
        let cache_dir = cache_dir.into();
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(&cache_dir)?;
        let data = data_dir.to_string_lossy().into_owned();
        let secrets = fs::read(data_dir.join("secrets.json"))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default();
        let id_file = data_dir.join("device-id");
        let device_id = match fs::read_to_string(&id_file) {
            Ok(id) if !id.trim().is_empty() => id.trim().to_string(),
            _ => {
                let id = new_server_id();
                fs::write(&id_file, &id)?;
                id
            }
        };
        Ok(Desktop {
            servers: ServerStore::new(data.clone())?,
            library: BookLibrary::new(data)?,
            data_dir,
            cache_dir,
            secrets: Mutex::new(secrets),
            clients: Mutex::new(HashMap::new()),
            transport: Arc::new(NativeTransport::new()),
            device: DeviceInfo {
                id: device_id,
                name: format!("BookShelf ({device_name})"),
            },
            downloads: Mutex::new(HashMap::new()),
        })
    }

    pub fn library(&self) -> &BookLibrary {
        &self.library
    }

    fn save_secrets(&self, secrets: &SecretFile) -> Result<(), CoreError> {
        let path = self.data_dir.join("secrets.json");
        fs::write(&path, serde_json::to_vec(secrets)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    // MARK: Servers

    pub fn servers(&self) -> Vec<ServerConfig> {
        self.servers.servers()
    }

    pub fn secret(&self, server_id: &str) -> Option<String> {
        self.secrets.lock().unwrap().secrets.get(server_id).cloned()
    }

    pub fn kosync_secret(&self, server_id: &str) -> Option<String> {
        self.secrets.lock().unwrap().kosync.get(server_id).cloned()
    }

    fn make_client(
        &self,
        server: ServerConfig,
        secret: String,
        kosync: Option<String>,
    ) -> Arc<ServerClient> {
        ServerClient::new(
            server,
            secret,
            kosync,
            self.device.clone(),
            self.transport.clone(),
        )
    }

    pub fn client(&self, server_id: &str) -> Option<Arc<ServerClient>> {
        if let Some(client) = self.clients.lock().unwrap().get(server_id) {
            return Some(client.clone());
        }
        let server = self.servers.server(server_id.to_string())?;
        let client = self.make_client(
            server,
            self.secret(server_id).unwrap_or_default(),
            self.kosync_secret(server_id),
        );
        self.clients
            .lock()
            .unwrap()
            .insert(server_id.to_string(), client.clone());
        Some(client)
    }

    /// Checks the connection, then stores the server and its secrets.
    pub fn save_server(
        &self,
        server: ServerConfig,
        secret: String,
        kosync: Option<String>,
    ) -> Result<(), CoreError> {
        self.make_client(server.clone(), secret.clone(), kosync.clone())
            .validate()?;
        {
            let mut secrets = self.secrets.lock().unwrap();
            secrets.secrets.insert(server.id.clone(), secret);
            match kosync.filter(|k| !k.is_empty()) {
                Some(k) => secrets.kosync.insert(server.id.clone(), k),
                None => secrets.kosync.remove(&server.id),
            };
            self.save_secrets(&secrets)?;
        }
        self.clients.lock().unwrap().remove(&server.id);
        self.servers.save(server)
    }

    pub fn remove_server(&self, server_id: &str) -> Result<(), CoreError> {
        self.servers.remove(server_id.to_string())?;
        self.library.remove_server(server_id.to_string())?;
        self.clients.lock().unwrap().remove(server_id);
        let mut secrets = self.secrets.lock().unwrap();
        secrets.secrets.remove(server_id);
        secrets.kosync.remove(server_id);
        self.save_secrets(&secrets)
    }

    // MARK: Browsing

    pub fn home(&self) -> Vec<ServerShelves> {
        self.servers()
            .into_iter()
            .map(
                |server| match self.client(&server.id).map(|c| c.home_shelves()) {
                    Some(Ok(shelves)) => ServerShelves {
                        server,
                        shelves,
                        error: None,
                    },
                    Some(Err(error)) => ServerShelves {
                        server,
                        shelves: vec![],
                        error: Some(error),
                    },
                    None => ServerShelves {
                        server,
                        shelves: vec![],
                        error: None,
                    },
                },
            )
            .collect()
    }

    pub fn catalog(
        &self,
        server_id: &str,
        reference: Option<CatalogRef>,
    ) -> Result<CatalogPage, CoreError> {
        let client = self.client(server_id).ok_or(CoreError::Invalid {
            detail: server_id.into(),
        })?;
        client.catalog(reference)
    }

    pub fn search(&self, query: &str) -> Vec<ServerBooks> {
        self.servers()
            .into_iter()
            .map(
                |server| match self.client(&server.id).map(|c| c.search(query.to_string())) {
                    Some(Ok(books)) => ServerBooks {
                        server,
                        books,
                        error: None,
                    },
                    Some(Err(error)) => ServerBooks {
                        server,
                        books: vec![],
                        error: Some(error),
                    },
                    None => ServerBooks {
                        server,
                        books: vec![],
                        error: None,
                    },
                },
            )
            .collect()
    }

    pub fn search_library(&self, query: &str) -> Vec<LibraryEntry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return vec![];
        }
        self.library
            .entries()
            .into_iter()
            .filter(|e| {
                e.book.title.to_lowercase().contains(&q)
                    || e.book.authors.iter().any(|a| a.to_lowercase().contains(&q))
                    || e.book
                        .series
                        .as_deref()
                        .is_some_and(|s| s.to_lowercase().contains(&q))
            })
            .collect()
    }

    /// Fresh details plus the server's reading position.
    pub fn refresh(&self, book: Book) -> Book {
        let Some(client) = self.client(&book.server_id) else {
            return book;
        };
        let fresh = client.reload(book.clone()).unwrap_or(book);
        let _ = self.library.refresh(fresh.clone());
        if self.library.contains(fresh.id.clone())
            && let Ok(Some(remote)) =
                client.remote_progress(fresh.clone(), self.library.local_file(fresh.clone()))
        {
            let _ = self.library.start_position(fresh.clone(), Some(remote));
        }
        fresh
    }

    pub fn set_finished(&self, book: Book, finished: bool) -> Result<(), CoreError> {
        self.library.set_finished(book.clone(), finished)?;
        if let Some(client) = self
            .client(&book.server_id)
            .filter(|c| c.supports_read_state())
        {
            client.set_finished(finished, book.clone())?;
            self.library.mark_synced(book.id, finished)?;
        }
        Ok(())
    }

    /// Currently reading books of configured servers.
    pub fn reading_now(&self) -> Vec<LibraryEntry> {
        self.library
            .currently_reading(self.servers().into_iter().map(|s| s.id).collect())
    }

    // MARK: Covers

    /// Path of the cached cover image, fetched from the server if needed.
    pub fn cover_path(&self, book: &Book) -> Option<String> {
        let url = book.cover_url.clone()?;
        let path = self
            .cache_dir
            .join("covers")
            .join(format!("{:x}.img", fnv(&url)));
        if path.exists() {
            return Some(path.to_string_lossy().into_owned());
        }
        let client = self.client(&book.server_id)?;
        let response = self.transport.send(client.authorized_request(url)).ok()?;
        if !(200..300).contains(&response.status) || response.body.is_empty() {
            return None;
        }
        fs::create_dir_all(path.parent()?).ok()?;
        fs::write(&path, &response.body).ok()?;
        Some(path.to_string_lossy().into_owned())
    }

    // MARK: Downloads

    /// Downloads the book's file; blocks until done. `progress` gets bytes done and total (0 if unknown).
    pub fn download(&self, book: &Book) -> Result<String, CoreError> {
        let cancel = Arc::new(AtomicBool::new(false));
        self.downloads
            .lock()
            .unwrap()
            .insert(book.id.clone(), (0, 0, cancel.clone()));
        let result = self.download_inner(book, &cancel);
        self.downloads.lock().unwrap().remove(&book.id);
        result
    }

    fn download_inner(&self, book: &Book, cancel: &AtomicBool) -> Result<String, CoreError> {
        self.library.add(book.clone())?;
        let client = self.client(&book.server_id).ok_or(CoreError::Invalid {
            detail: book.server_id.clone(),
        })?;
        let request = client
            .file_request(book.clone())
            .ok_or(CoreError::Invalid {
                detail: "no file".into(),
            })?;
        let mut response = self.transport.open(&request)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(CoreError::UnexpectedStatus { status });
        }
        let total = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let target = PathBuf::from(self.library.download_path(book.clone()));
        fs::create_dir_all(target.parent().unwrap_or(Path::new(".")))?;
        let partial = target.with_extension("part");
        let mut file = fs::File::create(&partial)?;
        let mut reader = response.body_mut().as_reader();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                drop(file);
                let _ = fs::remove_file(&partial);
                return Err(CoreError::Io {
                    detail: "cancelled".into(),
                });
            }
            let n = reader.read(&mut buffer).map_err(|e| CoreError::Network {
                detail: e.to_string(),
            })?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n])?;
            done += n as u64;
            if let Some(entry) = self.downloads.lock().unwrap().get_mut(&book.id) {
                entry.0 = done;
                entry.1 = total;
            }
        }
        file.flush()?;
        fs::rename(&partial, &target)?;
        Ok(target.to_string_lossy().into_owned())
    }

    /// Progress of running downloads: book id → 0…1, or -1 while the size is unknown.
    pub fn download_progress(&self) -> HashMap<String, f64> {
        self.downloads
            .lock()
            .unwrap()
            .iter()
            .map(|(id, (done, total, _))| {
                (
                    id.clone(),
                    if *total > 0 {
                        *done as f64 / *total as f64
                    } else {
                        -1.0
                    },
                )
            })
            .collect()
    }

    pub fn cancel_download(&self, book_id: &str) {
        if let Some((_, _, cancel)) = self.downloads.lock().unwrap().get(book_id) {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn delete_all_local_files(&self) -> Result<u64, CoreError> {
        for (_, _, cancel) in self.downloads.lock().unwrap().values() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.library
            .delete_all_local_files(Some(self.cache_dir.to_string_lossy().into_owned()))
    }

    /// Marks the book opened, pulls the server's position and opens the file in the system's reader app.
    pub fn open(&self, book: &Book) -> Result<(), CoreError> {
        let path = self.library.local_file(book.clone()).ok_or(CoreError::Io {
            detail: "not downloaded".into(),
        })?;
        self.library.mark_opened(book.clone())?;
        if let Some(client) = self.client(&book.server_id)
            && let Ok(Some(remote)) = client.remote_progress(book.clone(), Some(path.clone()))
        {
            let _ = self.library.start_position(book.clone(), Some(remote));
        }
        open_with_system(&path)
    }
}

/// Display text of a core label.
pub fn label_text(label: Label, title: Option<&str>) -> String {
    let key = match label {
        Label::ContinueReading => "label_continue_reading",
        Label::OnDeck => "label_on_deck",
        Label::RecentlyAdded => "label_recently_added",
        Label::Discover => "label_discover",
        Label::Series => "label_series",
        Label::Books => "label_books",
        Label::AllBooksIn => "label_all_books_in",
        Label::Collections => "label_collections",
        Label::ReadingLists => "label_reading_lists",
    };
    i18n::tr(key, &[title.unwrap_or("")])
}

/// A user-facing message for a core error.
pub fn error_text(error: &CoreError) -> String {
    use i18n::tr;
    match error {
        CoreError::Network { detail } => tr("error_network", &[detail]),
        CoreError::Unauthorized => tr("error_unauthorized", &[]),
        CoreError::Forbidden => tr("error_forbidden", &[]),
        CoreError::NotFound { path } => tr("error_not_found", &[path]),
        CoreError::Server { status } => tr("error_server", &[&status.to_string()]),
        CoreError::UnexpectedStatus { status } => tr("error_status", &[&status.to_string()]),
        CoreError::Parse { .. } => tr("error_parse", &[]),
        CoreError::CalibreLogin => tr("error_calibre_login", &[]),
        CoreError::ReadState => tr("error_read_state", &[]),
        CoreError::Invalid { detail } => tr("error_invalid", &[detail]),
        CoreError::Io { detail } => tr("error_io", &[detail]),
    }
}

/// A library entry with its derived reading state, for list views.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    #[serde(flatten)]
    pub entry: LibraryEntry,
    pub progress: f64,
    pub finished: bool,
    pub started: bool,
}

impl From<LibraryEntry> for EntryView {
    fn from(entry: LibraryEntry) -> Self {
        EntryView {
            progress: entry_progress(&entry),
            finished: entry_is_finished(&entry),
            started: entry_is_started(&entry),
            entry,
        }
    }
}

pub fn views(entries: Vec<LibraryEntry>) -> Vec<EntryView> {
    entries.into_iter().map(EntryView::from).collect()
}

pub fn ref_title(reference: &CatalogRef) -> String {
    match reference.label {
        Some(label) => label_text(label, Some(&reference.title)),
        None => reference.title.clone(),
    }
}

/// Opens a file with the program the system associates with it.
pub fn open_with_system(path: &str) -> Result<(), CoreError> {
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(path).spawn();
    result.map(|_| ()).map_err(CoreError::from)
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let desktop =
            Desktop::new(dir.path().join("data"), dir.path().join("cache"), "test").unwrap();
        let id = desktop.device.id.clone();
        let mut book = Book::new("S", "1", "Titel");
        book.authors = vec!["Anna".into()];
        desktop.library().add(book).unwrap();
        assert_eq!(desktop.search_library("ann").len(), 1);
        let again =
            Desktop::new(dir.path().join("data"), dir.path().join("cache"), "test").unwrap();
        assert_eq!(again.device.id, id);
        assert_eq!(again.library().entries().len(), 1);
    }
}
