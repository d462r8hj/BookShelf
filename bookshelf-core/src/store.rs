//! Local state: the library (books, positions, sync flags), downloaded files and
//! the server list. Each is one JSON file in the app's data folder.
//! Secrets are not stored here: each app keeps them in its keystore.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::error::{CoreError, Result};
use crate::http::now_millis;
use crate::model::*;

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn folder_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => folder_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// A file-system safe folder name for a book id.
fn safe_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

// MARK: Library

#[derive(uniffi::Object)]
pub struct BookLibrary {
    data_dir: PathBuf,
    entries: Mutex<HashMap<String, LibraryEntry>>,
}

impl BookLibrary {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, LibraryEntry>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn file(&self) -> PathBuf {
        self.data_dir.join("library.json")
    }

    fn save(&self, entries: &HashMap<String, LibraryEntry>) -> Result<()> {
        write_atomic(&self.file(), &serde_json::to_vec(entries)?)
    }

    fn downloads_dir(&self) -> PathBuf {
        self.data_dir.join("Downloads")
    }

    fn sorted(entries: impl Iterator<Item = LibraryEntry>) -> Vec<LibraryEntry> {
        let mut list: Vec<LibraryEntry> = entries.collect();
        list.sort_by_key(|e| std::cmp::Reverse(e.last_opened.unwrap_or(e.added_at)));
        list
    }

    /// Keeps details only the older copy has (Komga info, reading direction, read flag).
    fn merged(old: &Book, new: &Book) -> Book {
        let mut book = new.clone();
        if book.komga.is_none() {
            book.komga = old.komga.clone();
        }
        if old.komga.as_ref().is_some_and(|k| k.right_to_left)
            && let Some(info) = &mut book.komga
        {
            info.right_to_left = true;
        }
        if book.server_finished.is_none() {
            book.server_finished = old.server_finished;
        }
        book
    }

    fn upsert<'a>(
        entries: &'a mut HashMap<String, LibraryEntry>,
        book: &Book,
    ) -> &'a mut LibraryEntry {
        let entry = entries
            .entry(book.id.clone())
            .or_insert_with(|| LibraryEntry {
                book: book.clone(),
                added_at: now_millis(),
                last_opened: None,
                position: None,
                position_updated_at: None,
                needs_sync: false,
                finished_synced: None,
            });
        entry.book = Self::merged(&entry.book, book);
        entry
    }

    fn change(&self, f: impl FnOnce(&mut HashMap<String, LibraryEntry>)) -> Result<()> {
        let mut entries = self.lock();
        f(&mut entries);
        self.save(&entries)
    }
}

#[uniffi::export]
impl BookLibrary {
    /// Opens (or creates) the library in `data_dir`.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>> {
        let data_dir = PathBuf::from(data_dir);
        fs::create_dir_all(&data_dir)?;
        let entries = match fs::read(data_dir.join("library.json")) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_default(),
            Err(_) => HashMap::new(),
        };
        Ok(Arc::new(BookLibrary {
            data_dir,
            entries: Mutex::new(entries),
        }))
    }

    /// Books in the library, most recently used first.
    pub fn entries(&self) -> Vec<LibraryEntry> {
        Self::sorted(self.lock().values().cloned())
    }

    pub fn entry(&self, id: String) -> Option<LibraryEntry> {
        self.lock().get(&id).cloned()
    }

    pub fn contains(&self, id: String) -> bool {
        self.lock().contains_key(&id)
    }

    /// Opened, unfinished books of the given servers, most recent first.
    pub fn currently_reading(&self, server_ids: Vec<String>) -> Vec<LibraryEntry> {
        Self::sorted(
            self.lock()
                .values()
                .filter(|e| {
                    !entry_is_finished(e)
                        && e.last_opened.is_some()
                        && server_ids.contains(&e.book.server_id)
                })
                .cloned(),
        )
    }

    pub fn add(&self, book: Book) -> Result<()> {
        self.change(|entries| {
            Self::upsert(entries, &book);
        })
    }

    /// Refreshes the stored copy of a book that is already in the library.
    pub fn refresh(&self, book: Book) -> Result<()> {
        self.change(|entries| {
            if let Some(entry) = entries.get_mut(&book.id) {
                entry.book = Self::merged(&entry.book, &book);
            }
        })
    }

    pub fn remove(&self, id: String) -> Result<()> {
        self.change(|entries| {
            entries.remove(&id);
        })
    }

    /// Forgets a server's books and deletes their files.
    pub fn remove_server(&self, server_id: String) -> Result<()> {
        let ids: Vec<String> = self
            .lock()
            .values()
            .filter(|e| e.book.server_id == server_id)
            .map(|e| e.book.id.clone())
            .collect();
        for id in &ids {
            self.remove_download(id.clone())?;
        }
        self.change(|entries| entries.retain(|_, e| e.book.server_id != server_id))
    }

    pub fn mark_opened(&self, book: Book) -> Result<()> {
        self.change(|entries| {
            Self::upsert(entries, &book).last_opened = Some(now_millis());
        })
    }

    /// Stores a position from the reader and marks it for upload.
    pub fn update_position(&self, book: Book, position: ReadingPosition) -> Result<()> {
        self.change(|entries| {
            let entry = Self::upsert(entries, &book);
            entry.position = Some(position);
            entry.position_updated_at = Some(now_millis());
            entry.needs_sync = true;
        })
    }

    /// Takes over a position from the server without marking it for upload.
    pub fn apply_remote(&self, book: Book, remote: RemoteProgress) -> Result<()> {
        self.change(|entries| {
            let entry = Self::upsert(entries, &book);
            entry.position = Some(remote.position);
            entry.position_updated_at = Some(remote.modified);
            entry.needs_sync = false;
        })
    }

    /// Where the reader opens. Takes the server's position when it is newer than
    /// the local one and the local one has been uploaded. A finished book opens at
    /// the beginning again ("Read Again").
    pub fn start_position(
        &self,
        book: Book,
        remote: Option<RemoteProgress>,
    ) -> Result<Option<ReadingPosition>> {
        let local = self.entry(book.id.clone());
        let mut position = local.as_ref().and_then(|e| e.position.clone());
        if let Some(remote) = remote {
            let local_date = local
                .as_ref()
                .and_then(|e| e.position_updated_at)
                .unwrap_or(i64::MIN);
            let needs_sync = local.as_ref().is_some_and(|e| e.needs_sync);
            if position.is_none()
                || (remote.modified > local_date.saturating_add(1000) && !needs_sync)
            {
                position = Some(remote.position.clone());
                self.apply_remote(book, remote)?;
            }
        }
        Ok(position.filter(|p| !p.finished && p.progress < 0.999))
    }

    /// The position to upload for a book, or `None` when nothing is pending.
    /// "Finished" is reported only once.
    pub fn pending_position(&self, id: String) -> Option<ReadingPosition> {
        let entry = self.entry(id)?;
        if !entry.needs_sync {
            return None;
        }
        let mut position = entry.position?;
        if position.finished && entry.finished_synced == Some(true) {
            position.finished = false;
        }
        Some(position)
    }

    /// Books whose position has not reached the server yet.
    pub fn pending_sync(&self) -> Vec<LibraryEntry> {
        self.lock()
            .values()
            .filter(|e| e.needs_sync)
            .cloned()
            .collect()
    }

    pub fn mark_synced(&self, id: String, finished: bool) -> Result<()> {
        self.change(|entries| {
            if let Some(entry) = entries.get_mut(&id) {
                entry.needs_sync = false;
                entry.finished_synced = Some(finished);
            }
        })
    }

    pub fn set_finished(&self, book: Book, finished: bool) -> Result<()> {
        self.change(|entries| {
            let entry = Self::upsert(entries, &book);
            let mut position = entry.position.clone().unwrap_or_default();
            position.finished = finished;
            if finished {
                position.progress = 1.0;
            } else if position.progress >= 0.999 {
                position = ReadingPosition::default();
            }
            entry.position = Some(position);
            entry.position_updated_at = Some(now_millis());
            entry.book.server_finished = Some(finished);
        })
    }

    // MARK: Downloads

    /// Where the book's file lives once downloaded.
    pub fn download_path(&self, book: Book) -> String {
        let ext = format_extension(book_format(&book));
        self.downloads_dir()
            .join(safe_name(&book.id))
            .join(format!("book.{ext}"))
            .to_string_lossy()
            .into_owned()
    }

    /// The downloaded file, if there is one.
    pub fn local_file(&self, book: Book) -> Option<String> {
        let path = self.download_path(book);
        Path::new(&path).is_file().then_some(path)
    }

    /// A folder for files made from the book (converted EPUB, unpacked pages).
    pub fn work_dir(&self, book: Book) -> String {
        self.downloads_dir()
            .join(safe_name(&book.id))
            .join("work")
            .to_string_lossy()
            .into_owned()
    }

    pub fn remove_download(&self, id: String) -> Result<()> {
        let folder = self.downloads_dir().join(safe_name(&id));
        if folder.exists() {
            fs::remove_dir_all(folder)?;
        }
        Ok(())
    }

    /// Bytes used by downloaded books.
    pub fn downloads_size(&self) -> u64 {
        folder_size(&self.downloads_dir())
    }

    /// Ids of books with a downloaded file.
    pub fn downloaded_ids(&self) -> Vec<String> {
        self.lock()
            .values()
            .filter(|e| self.local_file(e.book.clone()).is_some())
            .map(|e| e.book.id.clone())
            .collect()
    }

    /// Deletes every downloaded book and the given cache folder. Library and
    /// reading progress stay. Returns the bytes freed.
    pub fn delete_all_local_files(&self, cache_dir: Option<String>) -> Result<u64> {
        let mut freed = folder_size(&self.downloads_dir());
        if self.downloads_dir().exists() {
            fs::remove_dir_all(self.downloads_dir())?;
        }
        if let Some(cache) = cache_dir.map(PathBuf::from) {
            if cache == self.data_dir || self.data_dir.starts_with(&cache) {
                return Err(CoreError::Invalid {
                    detail: "cache folder contains the library".into(),
                });
            }
            freed += folder_size(&cache);
            if let Ok(items) = fs::read_dir(&cache) {
                for item in items.flatten() {
                    let path = item.path();
                    if path.is_dir() {
                        fs::remove_dir_all(path)?
                    } else {
                        fs::remove_file(path)?
                    }
                }
            }
        }
        Ok(freed)
    }
}

// MARK: Servers

#[derive(uniffi::Object)]
pub struct ServerStore {
    file: PathBuf,
    servers: Mutex<Vec<ServerConfig>>,
}

impl ServerStore {
    fn change(&self, f: impl FnOnce(&mut Vec<ServerConfig>)) -> Result<()> {
        let mut servers = self.servers.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut servers);
        write_atomic(&self.file, &serde_json::to_vec_pretty(&*servers)?)
    }
}

#[uniffi::export]
impl ServerStore {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>> {
        let file = PathBuf::from(data_dir).join("servers.json");
        let servers = match fs::read(&file) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        Ok(Arc::new(ServerStore {
            file,
            servers: Mutex::new(servers),
        }))
    }

    pub fn servers(&self) -> Vec<ServerConfig> {
        self.servers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn server(&self, id: String) -> Option<ServerConfig> {
        self.servers().into_iter().find(|s| s.id == id)
    }

    /// Adds a server or replaces the one with the same id.
    pub fn save(&self, server: ServerConfig) -> Result<()> {
        self.change(
            |servers| match servers.iter_mut().find(|s| s.id == server.id) {
                Some(existing) => *existing = server,
                None => servers.push(server),
            },
        )
    }

    pub fn remove(&self, id: String) -> Result<()> {
        self.change(|servers| servers.retain(|s| s.id != id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(id: &str) -> Book {
        let mut book = Book::new("SRV", id, "Titel");
        book.links = vec![BookLink {
            format: BookFormat::Epub,
            url: "http://h/f".into(),
            size: None,
        }];
        book
    }

    #[test]
    fn positions_and_sync_rule() {
        let dir = tempfile::tempdir().unwrap();
        let library = BookLibrary::new(dir.path().to_string_lossy().into()).unwrap();
        let b = book("1");
        library.mark_opened(b.clone()).unwrap();
        library
            .update_position(b.clone(), ReadingPosition::at(0.4))
            .unwrap();
        assert_eq!(
            library.pending_position(b.id.clone()).unwrap().progress,
            0.4
        );

        // An unsynced local position wins over a newer server position.
        let remote = RemoteProgress {
            position: ReadingPosition::at(0.7),
            modified: now_millis() + 60_000,
        };
        assert_eq!(
            library
                .start_position(b.clone(), Some(remote.clone()))
                .unwrap()
                .unwrap()
                .progress,
            0.4
        );

        // Once synced, the newer server position wins.
        library.mark_synced(b.id.clone(), false).unwrap();
        assert_eq!(
            library
                .start_position(b.clone(), Some(remote))
                .unwrap()
                .unwrap()
                .progress,
            0.7
        );
        assert!(library.pending_position(b.id.clone()).is_none());

        // A finished book opens at the beginning.
        library.set_finished(b.clone(), true).unwrap();
        assert_eq!(library.start_position(b.clone(), None).unwrap(), None);
        assert!(library.currently_reading(vec!["SRV".into()]).is_empty());

        // Everything survives a restart.
        let reopened = BookLibrary::new(dir.path().to_string_lossy().into()).unwrap();
        assert!(entry_is_finished(&reopened.entry(b.id.clone()).unwrap()));
    }

    #[test]
    fn finished_is_reported_once() {
        let dir = tempfile::tempdir().unwrap();
        let library = BookLibrary::new(dir.path().to_string_lossy().into()).unwrap();
        let b = book("2");
        let mut done = ReadingPosition::at(1.0);
        done.finished = true;
        library.update_position(b.clone(), done.clone()).unwrap();
        assert!(library.pending_position(b.id.clone()).unwrap().finished);
        library.mark_synced(b.id.clone(), true).unwrap();
        library.update_position(b.clone(), done).unwrap();
        assert!(!library.pending_position(b.id.clone()).unwrap().finished);
    }

    #[test]
    fn downloads_and_delete_all() {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let library = BookLibrary::new(dir.path().join("data").to_string_lossy().into()).unwrap();
        let b = book("urn:uuid:3");
        library.add(b.clone()).unwrap();
        let path = library.download_path(b.clone());
        assert!(path.ends_with("SRV_urn_uuid_3/book.epub"), "{path}");
        fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
        fs::write(&path, vec![0u8; 1000]).unwrap();
        fs::write(cache.path().join("cover.jpg"), vec![0u8; 500]).unwrap();
        assert_eq!(library.downloaded_ids(), vec![b.id.clone()]);
        assert_eq!(library.downloads_size(), 1000);

        let freed = library
            .delete_all_local_files(Some(cache.path().to_string_lossy().into()))
            .unwrap();
        assert_eq!(freed, 1500);
        assert!(library.local_file(b.clone()).is_none());
        assert!(cache.path().exists() && fs::read_dir(cache.path()).unwrap().next().is_none());
        assert!(library.contains(b.id.clone()), "library entries stay");
    }

    #[test]
    fn server_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = ServerStore::new(dir.path().to_string_lossy().into()).unwrap();
        let mut server = ServerConfig {
            id: new_server_id(),
            kind: ServerKind::Opds,
            name: "A".into(),
            base_url: "http://h/opds".into(),
            username: String::new(),
            uses_api_key: false,
            kosync_url: None,
            kosync_user: None,
        };
        store.save(server.clone()).unwrap();
        server.name = "B".into();
        store.save(server.clone()).unwrap();
        let again = ServerStore::new(dir.path().to_string_lossy().into()).unwrap();
        assert_eq!(again.servers(), vec![server.clone()]);
        again.remove(server.id).unwrap();
        assert!(again.servers().is_empty());
    }
}
