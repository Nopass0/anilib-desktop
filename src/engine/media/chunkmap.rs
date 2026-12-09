//! Bitmap of downloaded chunks with JSON persistence (sidecar `.json` next to the data file).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Which chunks of a file are present on disk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkMap {
    /// Source URL (to detect stale sidecars).
    pub url: String,
    /// File size.
    pub total: u64,
    /// Chunk size used for this file.
    pub chunk_size: u64,
    /// Bitset words (bit `i` = chunk `i` present).
    words: Vec<u64>,
}

impl ChunkMap {
    /// Creates an empty map.
    ///
    /// # Arguments
    /// * `url` – source URL.
    /// * `total` – file size.
    /// * `chunk_size` – chunk size (> 0).
    pub fn new(url: &str, total: u64, chunk_size: u64) -> Self {
        let chunks = total.div_ceil(chunk_size);
        Self { url: url.to_owned(), total, chunk_size, words: vec![0; chunks.div_ceil(64) as usize] }
    }

    /// Number of chunks.
    pub fn chunks(&self) -> u64 {
        self.total.div_ceil(self.chunk_size)
    }

    /// Whether chunk `idx` is present.
    pub fn has(&self, idx: u64) -> bool {
        self.words.get((idx / 64) as usize).is_some_and(|w| w & (1 << (idx % 64)) != 0)
    }

    /// Marks chunk `idx` as present (out-of-range indices are ignored).
    pub fn set(&mut self, idx: u64) {
        if let Some(w) = self.words.get_mut((idx / 64) as usize) {
            *w |= 1 << (idx % 64);
        }
    }

    /// Number of present chunks.
    pub fn present(&self) -> u64 {
        self.words.iter().map(|w| u64::from(w.count_ones())).sum::<u64>().min(self.chunks())
    }

    /// Bytes present on disk (the last chunk may be shorter).
    pub fn present_bytes(&self) -> u64 {
        (0..self.chunks())
            .filter(|i| self.has(*i))
            .map(|i| ((i + 1) * self.chunk_size).min(self.total) - i * self.chunk_size)
            .sum()
    }

    /// Whether every chunk is present.
    pub fn complete(&self) -> bool {
        self.present() == self.chunks()
    }

    /// Indices of missing chunks in `[from, to]` (inclusive, clamped).
    pub fn missing_in(&self, from: u64, to: u64) -> Vec<u64> {
        let last = self.chunks().saturating_sub(1);
        (from.min(last)..=to.min(last)).filter(|i| !self.has(*i)).collect()
    }

    /// Compact list of present spans as fractions `[start, end]` of the file (for the seek bar).
    ///
    /// # Returns
    /// Sorted, merged spans with values in `0.0..=1.0`.
    pub fn spans(&self) -> Vec<[f64; 2]> {
        let n = self.chunks();
        let mut out: Vec<[f64; 2]> = Vec::new();
        let mut i = 0;
        while i < n {
            if self.has(i) {
                let s = i;
                while i < n && self.has(i) {
                    i += 1;
                }
                out.push([s as f64 / n as f64, i as f64 / n as f64]);
            } else {
                i += 1;
            }
        }
        out
    }

    /// Loads a sidecar if it matches `url`, `total` and `chunk_size`.
    ///
    /// # Arguments
    /// * `path` – sidecar path.
    /// * `url`, `total`, `chunk_size` – expected identity.
    pub fn load_matching(path: &Path, url: &str, total: Option<u64>, chunk_size: u64) -> Option<Self> {
        let m: ChunkMap = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let ok = m.url == url && m.chunk_size == chunk_size && total.is_none_or(|t| t == m.total) && m.words.len() as u64 == m.chunks().div_ceil(64);
        ok.then_some(m)
    }

    /// Writes the sidecar atomically (temp file + rename).
    ///
    /// # Arguments
    /// * `path` – sidecar path.
    pub fn save(&self, path: &Path) -> AppResult<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_presence_spans_and_bytes() {
        let mut m = ChunkMap::new("u", 10, 4); // chunks: [0-3],[4-7],[8-9]
        assert_eq!(m.chunks(), 3);
        assert!(!m.complete());
        m.set(0);
        m.set(2);
        m.set(99);
        assert!(m.has(0) && !m.has(1) && m.has(2));
        assert_eq!(m.present_bytes(), 6);
        assert_eq!(m.missing_in(0, 10), vec![1]);
        assert_eq!(m.spans().len(), 2);
        m.set(1);
        assert!(m.complete());
        assert_eq!(m.spans(), vec![[0.0, 1.0]]);
    }

    #[test]
    fn persists_and_validates_identity() {
        let dir = tempfile::tempdir().expect("tmp");
        let p = dir.path().join("x.json");
        let mut m = ChunkMap::new("u", 200, 2);
        m.set(70);
        m.save(&p).expect("save");
        assert_eq!(ChunkMap::load_matching(&p, "u", Some(200), 2), Some(m));
        assert!(ChunkMap::load_matching(&p, "other", Some(200), 2).is_none());
        assert!(ChunkMap::load_matching(&p, "u", Some(201), 2).is_none());
        assert!(ChunkMap::load_matching(&p, "u", None, 2).is_some());
    }
}
