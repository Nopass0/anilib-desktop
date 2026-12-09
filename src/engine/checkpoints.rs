//! User checkpoints ("метки"): named moments inside episodes to jump back to quickly.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// A saved moment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    /// Unique id (unix ms of creation + episode id).
    pub id: String,
    /// Title id.
    pub anime_id: i64,
    /// Title slug.
    pub slug_url: String,
    /// Title name.
    pub title: String,
    /// Episode id.
    pub episode_id: i64,
    /// Episode number.
    pub episode_number: String,
    /// Position in seconds.
    pub time: f64,
    /// Optional note.
    pub note: String,
    /// Unix ms.
    pub created_at: i64,
}

/// Persistent checkpoint list.
#[derive(Debug)]
pub struct CheckpointStore {
    path: PathBuf,
    items: Mutex<Vec<Checkpoint>>,
}

impl CheckpointStore {
    /// Loads the store.
    ///
    /// # Arguments
    /// * `path` – `checkpoints.json`.
    pub fn load(path: &Path) -> Self {
        let items = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path: path.to_owned(), items: Mutex::new(items) }
    }

    /// Adds a checkpoint and returns it with its id.
    ///
    /// # Arguments
    /// * `c` – checkpoint (its `id` and `created_at` are filled in).
    pub fn add(&self, mut c: Checkpoint) -> AppResult<Checkpoint> {
        c.created_at = crate::auth::now_ms();
        c.id = format!("{}-{}", c.created_at, c.episode_id);
        self.items.lock().push(c.clone());
        self.save()?;
        Ok(c)
    }

    /// Removes a checkpoint by id.
    pub fn remove(&self, id: &str) -> AppResult<()> {
        self.items.lock().retain(|c| c.id != id);
        self.save()
    }

    /// Checkpoints filtered by title (or all), newest first.
    ///
    /// # Arguments
    /// * `anime_id` – optional title filter.
    pub fn list(&self, anime_id: Option<i64>) -> Vec<Checkpoint> {
        let mut v: Vec<Checkpoint> = self.items.lock().iter().filter(|c| anime_id.is_none_or(|a| c.anime_id == a)).cloned().collect();
        v.sort_by_key(|c| std::cmp::Reverse(c.created_at));
        v
    }

    /// Writes to disk.
    fn save(&self) -> AppResult<()> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&self.path, serde_json::to_vec(&*self.items.lock())?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cp(anime: i64, ep: i64, t: f64) -> Checkpoint {
        Checkpoint { id: String::new(), anime_id: anime, slug_url: "s".into(), title: "t".into(), episode_id: ep, episode_number: "1".into(), time: t, note: "".into(), created_at: 0 }
    }

    #[test]
    fn add_list_remove_persist() {
        let dir = tempfile::tempdir().expect("tmp");
        let p = dir.path().join("c.json");
        let s = CheckpointStore::load(&p);
        let a = s.add(cp(1, 10, 61.5)).expect("add");
        s.add(cp(2, 20, 5.0)).expect("add");
        assert!(!a.id.is_empty());
        assert_eq!(CheckpointStore::load(&p).list(Some(1)).len(), 1);
        assert_eq!(s.list(None).len(), 2);
        s.remove(&a.id).expect("rm");
        assert!(s.list(Some(1)).is_empty());
    }
}
