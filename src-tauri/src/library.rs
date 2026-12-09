//! Local watch history ("continue watching" and per-episode progress).

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Progress of one episode.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchEntry {
    /// Title id.
    pub anime_id: i64,
    /// Title slug.
    pub slug_url: String,
    /// Title name for display.
    pub title: String,
    /// Cover URL.
    pub cover: Option<String>,
    /// Episode id.
    pub episode_id: i64,
    /// Episode number.
    pub episode_number: String,
    /// Position in seconds.
    pub position: f64,
    /// Duration in seconds.
    pub duration: f64,
    /// Unix ms of the last update.
    pub updated_at: i64,
}

impl WatchEntry {
    /// Whether the episode counts as watched (≥ 90 % or less than 2 minutes left).
    pub fn finished(&self) -> bool {
        self.duration > 0.0 && (self.position / self.duration >= 0.9 || self.duration - self.position < 120.0)
    }
}

/// History store (one entry per episode, capped).
#[derive(Debug)]
pub struct History {
    path: PathBuf,
    entries: Mutex<Vec<WatchEntry>>,
}

/// Maximum stored episodes.
const MAX_ENTRIES: usize = 3000;

impl History {
    /// Loads history from `path`.
    pub fn load(path: &Path) -> Self {
        let entries = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path: path.to_owned(), entries: Mutex::new(entries) }
    }

    /// Inserts or updates the entry for `e.episode_id` and persists.
    ///
    /// # Arguments
    /// * `e` – new progress.
    pub fn save(&self, e: WatchEntry) -> AppResult<()> {
        let snapshot = {
            let mut entries = self.entries.lock();
            entries.retain(|x| x.episode_id != e.episode_id);
            entries.push(e);
            if entries.len() > MAX_ENTRIES {
                entries.sort_by_key(|x| std::cmp::Reverse(x.updated_at));
                entries.truncate(MAX_ENTRIES);
            }
            entries.clone()
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.path, serde_json::to_vec(&snapshot)?)?;
        Ok(())
    }

    /// Latest entry per title, newest first ("continue watching").
    ///
    /// # Arguments
    /// * `limit` – maximum titles.
    pub fn recent_titles(&self, limit: usize) -> Vec<WatchEntry> {
        let mut entries = self.entries.lock().clone();
        entries.sort_by_key(|x| std::cmp::Reverse(x.updated_at));
        let mut seen = std::collections::HashSet::new();
        entries.into_iter().filter(|e| seen.insert(e.anime_id)).take(limit).collect()
    }

    /// Every stored episode entry, newest first (watch statistics).
    pub fn all(&self) -> Vec<WatchEntry> {
        let mut entries = self.entries.lock().clone();
        entries.sort_by_key(|x| std::cmp::Reverse(x.updated_at));
        entries
    }

    /// All entries of one title (for episode progress bars).
    pub fn for_title(&self, anime_id: i64) -> Vec<WatchEntry> {
        self.entries.lock().iter().filter(|e| e.anime_id == anime_id).cloned().collect()
    }

    /// Removes a title from history.
    pub fn forget_title(&self, anime_id: i64) -> AppResult<()> {
        let snapshot = {
            let mut entries = self.entries.lock();
            entries.retain(|e| e.anime_id != anime_id);
            entries.clone()
        };
        std::fs::write(&self.path, serde_json::to_vec(&snapshot)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(anime: i64, ep: i64, at: i64) -> WatchEntry {
        WatchEntry {
            anime_id: anime,
            slug_url: format!("{anime}--x"),
            title: "t".into(),
            cover: None,
            episode_id: ep,
            episode_number: ep.to_string(),
            position: 10.0,
            duration: 1400.0,
            updated_at: at,
        }
    }

    #[test]
    fn keeps_latest_per_title_and_persists() {
        let dir = tempfile::tempdir().expect("tmp");
        let p = dir.path().join("h.json");
        let h = History::load(&p);
        h.save(e(1, 10, 1)).expect("save");
        h.save(e(1, 11, 3)).expect("save");
        h.save(e(2, 20, 2)).expect("save");
        h.save(e(1, 10, 4)).expect("update");
        let r = History::load(&p).recent_titles(10);
        assert_eq!(r.iter().map(|x| (x.anime_id, x.episode_id)).collect::<Vec<_>>(), vec![(1, 10), (2, 20)]);
        assert_eq!(h.for_title(1).len(), 2);
        h.forget_title(1).expect("forget");
        assert!(h.for_title(1).is_empty());
    }

    #[test]
    fn finished_threshold() {
        let mut x = e(1, 1, 1);
        assert!(!x.finished());
        x.position = 1300.0;
        assert!(x.finished());
    }
}
