//! Persistent download list (records + file naming). The download *work* is done by
//! [`super::manager::MediaManager`]; this module only owns the data.

use std::{fs, io::{self, Read}, path::{Path, PathBuf}};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// What the UI asks to download.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    /// Direct video URL (resolved by `media_resolve`).
    pub url: String,
    /// Title id.
    pub anime_id: i64,
    /// Title slug (to open the title page from the downloads list).
    pub slug_url: String,
    /// Title name for display / folder name.
    pub title: String,
    /// Cover URL.
    pub cover: Option<String>,
    /// Episode id.
    pub episode_id: i64,
    /// Episode number for display / file name.
    pub episode_number: String,
    /// Team name.
    pub team: String,
    /// Vertical resolution.
    pub quality: i64,
}

/// Lifecycle of a download.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    /// Waiting for a free slot.
    Queued,
    /// Chunks are being fetched.
    Downloading,
    /// File is complete and copied to the downloads folder.
    Done,
    /// Failed (see `error`).
    Error,
    /// Cancelled by the user.
    Cancelled,
}

/// A download entry shown in the UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    /// Id (= asset id of the URL).
    pub id: String,
    /// Original request.
    #[serde(flatten)]
    pub request: DownloadRequest,
    /// State.
    pub status: DownloadStatus,
    /// Bytes on disk.
    pub received: u64,
    /// File size (0 until known).
    pub total: u64,
    /// Final file location when done.
    pub file_path: Option<String>,
    /// Error description.
    pub error: Option<String>,
    /// Unix ms of creation.
    pub created_at: i64,
}

/// Maximum encoded size of the index accepted by a read-only view.
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;

/// A newest-first window over the local download records.
pub struct DownloadSnapshot {
    /// Total records in the index, including any omitted by the caller's display limit.
    pub count: usize,
    /// The newest records, up to the caller's display limit.
    pub records: Vec<DownloadRecord>,
}

/// Read the persisted download index without changing statuses or touching referenced files.
///
/// A missing index is an empty snapshot. Returns an I/O error for an invalid, oversized, or
/// inaccessible index (including a non-regular index entry), rather than reporting it as empty.
/// `limit` affects only the returned records, not the full count.
pub fn read_index(path: &Path, limit: usize) -> io::Result<DownloadSnapshot> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(DownloadSnapshot { count: 0, records: Vec::new() });
        }
        Err(error) => return Err(error),
    };
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid download index");
    if !meta.is_file() || meta.len() > MAX_INDEX_BYTES {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_INDEX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err(invalid());
    }
    let mut records: Vec<DownloadRecord> = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let count = records.len();
    records.sort_by_key(|record| std::cmp::Reverse(record.created_at));
    records.truncate(limit);
    Ok(DownloadSnapshot { count, records })
}

/// Thread-safe list persisted to `downloads.json`.
#[derive(Debug)]
pub struct DownloadStore {
    path: PathBuf,
    items: Mutex<Vec<DownloadRecord>>,
}

impl DownloadStore {
    /// Loads the list; unfinished entries from a previous run become `Queued` (they resume).
    ///
    /// # Arguments
    /// * `path` – index file.
    pub fn load(path: &Path) -> Self {
        let mut items: Vec<DownloadRecord> = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for r in &mut items {
            if r.status == DownloadStatus::Downloading {
                r.status = DownloadStatus::Queued;
            }
            if r.status == DownloadStatus::Done && r.file_path.as_deref().is_some_and(|p| !Path::new(p).exists()) {
                r.status = DownloadStatus::Error;
                r.error = Some("файл удалён с диска".into());
            }
        }
        Self { path: path.to_owned(), items: Mutex::new(items) }
    }

    /// Snapshot of all records, newest first.
    pub fn list(&self) -> Vec<DownloadRecord> {
        let mut v = self.items.lock().clone();
        v.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        v
    }

    /// Finds a record.
    pub fn get(&self, id: &str) -> Option<DownloadRecord> {
        self.items.lock().iter().find(|r| r.id == id).cloned()
    }

    /// Inserts or replaces a record and persists the list.
    pub fn upsert(&self, rec: DownloadRecord) -> AppResult<()> {
        {
            let mut items = self.items.lock();
            match items.iter_mut().find(|r| r.id == rec.id) {
                Some(slot) => *slot = rec,
                None => items.push(rec),
            }
        }
        self.save()
    }

    /// Mutates a record in place (no-op if missing) and persists.
    ///
    /// # Arguments
    /// * `id` – record id.
    /// * `f` – mutation.
    pub fn update(&self, id: &str, f: impl FnOnce(&mut DownloadRecord)) -> AppResult<()> {
        {
            let mut items = self.items.lock();
            if let Some(r) = items.iter_mut().find(|r| r.id == id) {
                f(r);
            }
        }
        self.save()
    }

    /// Updates byte counters in memory only (called often; persisted with the next status change).
    pub fn set_progress(&self, id: &str, received: u64, total: u64) {
        if let Some(r) = self.items.lock().iter_mut().find(|r| r.id == id) {
            r.received = received;
            r.total = total;
        }
    }

    /// Removes a record.
    pub fn remove(&self, id: &str) -> AppResult<Option<DownloadRecord>> {
        let removed = {
            let mut items = self.items.lock();
            let pos = items.iter().position(|r| r.id == id);
            pos.map(|p| items.remove(p))
        };
        self.save()?;
        Ok(removed)
    }

    /// Writes the list to disk.
    fn save(&self) -> AppResult<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_vec_pretty(&*self.items.lock())?;
        std::fs::write(&self.path, data)?;
        Ok(())
    }
}

/// Makes a string safe as a Windows/Unix file name component.
///
/// # Arguments
/// * `s` – arbitrary text.
///
/// # Returns
/// Text without reserved characters, trimmed of dots/spaces, at most 120 chars, never empty.
pub fn sanitize_file_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { '_' } else { c })
        .collect();
    let trimmed: String = cleaned.trim().trim_matches('.').trim().chars().take(120).collect();
    if trimmed.is_empty() {
        "untitled".into()
    } else {
        trimmed
    }
}

/// Final path of a finished download: `<root>/<Title>/<Title> - E<n> [<team>] <q>p.mp4`.
///
/// # Arguments
/// * `root` – downloads root folder.
/// * `r` – request.
pub fn target_path(root: &Path, r: &DownloadRequest) -> PathBuf {
    let title = sanitize_file_name(&r.title);
    let file = sanitize_file_name(&format!("{} - E{} [{}] {}p.mp4", r.title, r.episode_number, r.team, r.quality));
    root.join(title).join(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> DownloadRequest {
        DownloadRequest {
            url: "u".into(),
            anime_id: 1,
            slug_url: "1--x".into(),
            title: "Re:Zero / Начало?".into(),
            cover: None,
            episode_id: 2,
            episode_number: "3".into(),
            team: "AniLibria".into(),
            quality: 1080,
        }
    }

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize_file_name("a:b/c*?"), "a_b_c__");
        assert_eq!(sanitize_file_name("  ..  "), "untitled");
        assert_eq!(sanitize_file_name(&"x".repeat(300)).len(), 120);
        let p = target_path(Path::new("/root"), &req());
        assert!(p.ends_with("Re_Zero _ Начало_/Re_Zero _ Начало_ - E3 [AniLibria] 1080p.mp4"));
    }

    #[test]
    fn store_roundtrip_and_resume_state() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("downloads.json");
        let s = DownloadStore::load(&path);
        let rec = DownloadRecord {
            id: "a".into(),
            request: req(),
            status: DownloadStatus::Downloading,
            received: 0,
            total: 0,
            file_path: None,
            error: None,
            created_at: 1,
        };
        s.upsert(rec).expect("upsert");
        s.set_progress("a", 5, 10);
        s.update("a", |r| r.error = Some("x".into())).expect("update");
        let reloaded = DownloadStore::load(&path);
        let r = reloaded.get("a").expect("rec");
        assert_eq!(r.status, DownloadStatus::Queued, "interrupted downloads resume");
        assert_eq!((r.received, r.total), (5, 10));
        assert!(reloaded.remove("a").expect("rm").is_some());
        assert!(reloaded.list().is_empty());
    }
    #[test]
    fn readonly_index_preserves_progress_and_reports_error_instead_of_empty() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("downloads.json");
        assert_eq!(read_index(&path, 5).unwrap().count, 0);
        let store = DownloadStore::load(&path);
        for (id, created_at, received) in [("old", 1, 5), ("new", 2, 30)] {
            store.upsert(DownloadRecord {
                id: id.into(),
                request: req(),
                status: DownloadStatus::Downloading,
                received,
                total: 50,
                file_path: Some(temp.path().join("absent.mp4").to_string_lossy().into_owned()),
                error: None,
                created_at,
            }).unwrap();
        }
        let original = fs::read(&path).unwrap();
        let snapshot = read_index(&path, 1).unwrap();
        assert_eq!(snapshot.count, 2);
        assert_eq!(snapshot.records[0].id, "new");
        assert_eq!(snapshot.records[0].status, DownloadStatus::Downloading);
        assert_eq!((snapshot.records[0].received, snapshot.records[0].total), (30, 50));
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::write(&path, b"this is not a download index").unwrap();
        assert!(matches!(read_index(&path, 5), Err(e) if e.kind() == io::ErrorKind::InvalidData));
        fs::File::create(&path).unwrap().set_len(MAX_INDEX_BYTES + 1).unwrap();
        assert!(matches!(read_index(&path, 5), Err(e) if e.kind() == io::ErrorKind::InvalidData));
    }

}
