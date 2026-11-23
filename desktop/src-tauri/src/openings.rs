//! Per-title opening markers for automatic opening skip.
//!
//! The user marks the start and end of the opening once, in any episode. The webview samples a few
//! frames right after the start as tiny grayscale fingerprints (16×9 = 144 bytes each) and stores
//! them here together with the opening length. In other episodes every decoded frame is compared to
//! these fingerprints; on a match the player jumps over the opening.

use std::collections::HashMap;
use std::path::PathBuf;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Size of one fingerprint in bytes (16×9 grayscale).
pub const SIG_LEN: usize = 144;
/// Maximum number of fingerprints per opening.
pub const MAX_SIGS: usize = 8;

/// One reference frame: grayscale thumbnail and its offset from the opening start.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OpeningFrame {
    /// Seconds after the opening start.
    pub dt: f64,
    /// 144 grayscale bytes (row-major 16×9).
    pub sig: Vec<u8>,
}

/// Opening of a title.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OpeningMark {
    /// Opening length in seconds (end − start in the reference episode).
    pub length: f64,
    /// Start time in the reference episode (informational).
    pub start: f64,
    /// Reference frames.
    pub frames: Vec<OpeningFrame>,
    /// Episode id where it was marked.
    #[serde(default)]
    pub episode_id: i64,
}

/// Validates a mark from the webview.
///
/// # Arguments
/// * `m` - mark to check.
///
/// # Returns
/// `Ok(())` when the length is 5..=300 s, there are 1..=8 frames, each exactly 144 bytes, with
/// offsets 0..=length.
pub fn validate(m: &OpeningMark) -> AppResult<()> {
    if !(5.0..=300.0).contains(&m.length) {
        return Err(AppError::Other("длина опенинга должна быть от 5 секунд до 5 минут".into()));
    }
    if m.frames.is_empty() || m.frames.len() > MAX_SIGS {
        return Err(AppError::Other("нет опорных кадров опенинга".into()));
    }
    if m.frames.iter().any(|f| f.sig.len() != SIG_LEN || !(0.0..=m.length).contains(&f.dt)) {
        return Err(AppError::Other("некорректный кадр опенинга".into()));
    }
    Ok(())
}

/// Persistent store (`openings.json`), keyed by title id.
#[derive(Debug)]
pub struct OpeningStore {
    path: PathBuf,
    items: Mutex<HashMap<i64, OpeningMark>>,
}

impl OpeningStore {
    /// Loads the store; a missing or broken file gives an empty store.
    ///
    /// # Arguments
    /// * `path` - JSON file location.
    pub fn load(path: PathBuf) -> Self {
        let items = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, items: Mutex::new(items) }
    }

    /// Opening of a title, if marked.
    ///
    /// # Arguments
    /// * `anime_id` - title id.
    pub fn get(&self, anime_id: i64) -> Option<OpeningMark> {
        self.items.lock().get(&anime_id).cloned()
    }

    /// Saves (or replaces) the opening of a title and writes the file.
    ///
    /// # Arguments
    /// * `anime_id` - title id.
    /// * `mark` - validated mark.
    pub fn set(&self, anime_id: i64, mark: OpeningMark) -> AppResult<()> {
        validate(&mark)?;
        let mut items = self.items.lock();
        items.insert(anime_id, mark);
        self.save(&items)
    }

    /// Removes the opening of a title.
    ///
    /// # Arguments
    /// * `anime_id` - title id.
    pub fn remove(&self, anime_id: i64) -> AppResult<()> {
        let mut items = self.items.lock();
        items.remove(&anime_id);
        self.save(&items)
    }

    /// Writes the map atomically (temp file + rename).
    fn save(&self, items: &HashMap<i64, OpeningMark>) -> AppResult<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(items).map_err(|e| AppError::Other(e.to_string()))?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark() -> OpeningMark {
        OpeningMark { length: 89.5, start: 30.0, frames: vec![OpeningFrame { dt: 1.0, sig: vec![7; SIG_LEN] }], episode_id: 5 }
    }

    #[test]
    fn validates_marks() {
        assert!(validate(&mark()).is_ok());
        assert!(validate(&OpeningMark { length: 2.0, ..mark() }).is_err());
        assert!(validate(&OpeningMark { frames: vec![], ..mark() }).is_err());
        assert!(validate(&OpeningMark { frames: vec![OpeningFrame { dt: 1.0, sig: vec![0; 10] }], ..mark() }).is_err());
        assert!(validate(&OpeningMark { frames: vec![OpeningFrame { dt: 120.0, sig: vec![0; SIG_LEN] }], ..mark() }).is_err());
    }

    #[test]
    fn persists_and_removes() {
        let dir = std::env::temp_dir().join(format!("anilib-op-{}", std::process::id()));
        let path = dir.join("openings.json");
        let s = OpeningStore::load(path.clone());
        s.set(42, mark()).unwrap();
        assert_eq!(OpeningStore::load(path.clone()).get(42), Some(mark()));
        s.remove(42).unwrap();
        assert_eq!(OpeningStore::load(path).get(42), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
