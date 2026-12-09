//! Saved clips (vertical shorts/reels rendered by the clip editor) and their metadata index.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::media::downloads::sanitize_file_name;

/// Metadata sent by the editor together with the rendered file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClipMeta {
    /// Title id.
    pub anime_id: i64,
    /// Title slug.
    pub slug_url: String,
    /// Title name.
    pub title: String,
    /// Cover URL.
    pub cover: Option<String>,
    /// Episode id.
    pub episode_id: i64,
    /// Episode number.
    pub episode_number: String,
    /// Voice-over / subtitle team.
    pub team: String,
    /// Source quality (height).
    pub quality: i64,
    /// Start in the episode, seconds.
    pub start: f64,
    /// End in the episode, seconds.
    pub end: f64,
    /// Output width.
    pub width: u32,
    /// Output height.
    pub height: u32,
    /// Container extension (`mp4` or `webm`).
    pub ext: String,
    /// Optional user caption.
    pub caption: String,
}

/// Saved clip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClipRecord {
    /// Unique id.
    pub id: String,
    /// Metadata.
    #[serde(flatten)]
    pub meta: ClipMeta,
    /// File location.
    pub path: String,
    /// File size in bytes.
    pub size: u64,
    /// Unix ms.
    pub created_at: i64,
}

/// Persistent clip index (`clips.json`).
#[derive(Debug)]
pub struct ClipStore {
    index: PathBuf,
    items: Mutex<Vec<ClipRecord>>,
}

/// File name of a clip: `<Title> - E<n> <mm-ss>-<mm-ss> [<team>].<ext>`.
///
/// # Arguments
/// * `m` - metadata.
pub fn clip_file_name(m: &ClipMeta) -> String {
    let t = |s: f64| format!("{:02}-{:02}", (s / 60.0) as u64, (s % 60.0) as u64);
    let ext = if m.ext == "webm" { "webm" } else { "mp4" };
    format!("{}.{ext}", sanitize_file_name(&format!("{} - E{} {}–{} [{}]", m.title, m.episode_number, t(m.start), t(m.end), m.team)))
}

impl ClipStore {
    /// Loads the index; entries whose files disappeared are dropped.
    ///
    /// # Arguments
    /// * `index` - `clips.json` path.
    pub fn load(index: &Path) -> Self {
        let mut items: Vec<ClipRecord> = std::fs::read(index).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        items.retain(|c| Path::new(&c.path).exists());
        Self { index: index.to_owned(), items: Mutex::new(items) }
    }

    /// Writes a rendered clip and registers it.
    ///
    /// # Arguments
    /// * `root` - clips root folder.
    /// * `meta` - metadata.
    /// * `bytes` - encoded video.
    ///
    /// # Errors
    /// [`AppError::Other`] for empty input, I/O errors.
    pub fn save(&self, root: &Path, meta: ClipMeta, bytes: &[u8]) -> AppResult<ClipRecord> {
        if bytes.len() < 1024 {
            return Err(AppError::Other("клип пустой — запись не удалась".into()));
        }
        let dir = root.join(sanitize_file_name(&meta.title));
        std::fs::create_dir_all(&dir)?;
        let mut path = dir.join(clip_file_name(&meta));
        // Never overwrite: add a counter if the name exists.
        let mut n = 2;
        while path.exists() {
            let stem = clip_file_name(&meta);
            let (base, ext) = stem.rsplit_once('.').unwrap_or((&stem, "mp4"));
            path = dir.join(format!("{base} ({n}).{ext}"));
            n += 1;
        }
        std::fs::write(&path, bytes)?;
        let created_at = crate::auth::now_ms();
        let rec = ClipRecord { id: format!("c{created_at}-{}", meta.episode_id), size: bytes.len() as u64, path: path.to_string_lossy().into_owned(), meta, created_at };
        self.items.lock().push(rec.clone());
        self.persist()?;
        Ok(rec)
    }

    /// Clips, newest first (optionally of one title).
    pub fn list(&self, anime_id: Option<i64>) -> Vec<ClipRecord> {
        let mut v: Vec<ClipRecord> = self.items.lock().iter().filter(|c| anime_id.is_none_or(|a| c.meta.anime_id == a)).cloned().collect();
        v.sort_by_key(|c| std::cmp::Reverse(c.created_at));
        v
    }

    /// Finds a clip.
    pub fn get(&self, id: &str) -> Option<ClipRecord> {
        self.items.lock().iter().find(|c| c.id == id).cloned()
    }

    /// Removes a clip (optionally deleting the file).
    pub fn remove(&self, id: &str, delete_file: bool) -> AppResult<()> {
        let removed = {
            let mut items = self.items.lock();
            let pos = items.iter().position(|c| c.id == id);
            pos.map(|p| items.remove(p))
        };
        if let (Some(c), true) = (removed, delete_file) {
            let _ = std::fs::remove_file(c.path);
        }
        self.persist()
    }

    /// Writes the index.
    fn persist(&self) -> AppResult<()> {
        if let Some(d) = self.index.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&self.index, serde_json::to_vec_pretty(&*self.items.lock())?)?;
        Ok(())
    }
}

/// Hosts subtitle files may be downloaded from.
const SUB_HOSTS: [&str; 3] = ["cdnlibs.org", "imglib.info", "lib.social"];

/// Validates a subtitle URL (https on an AniLib host).
///
/// # Errors
/// [`AppError::Other`] for foreign hosts.
pub fn validate_subtitle_url(raw: &str) -> AppResult<url::Url> {
    let u = url::Url::parse(raw).map_err(|e| AppError::Other(e.to_string()))?;
    let host = u.host_str().unwrap_or_default();
    if u.scheme() != "https" || !SUB_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}"))) {
        return Err(AppError::Other(format!("хост субтитров не разрешён: {host}")));
    }
    Ok(u)
}

/// Checks a user image kind/name (no path traversal).
///
/// # Arguments
/// * `kind` - folder (`moments` or `clips`).
/// * `name` - file stem (letters, digits, `-`, `_`).
pub fn validate_user_image(kind: &str, name: &str) -> AppResult<()> {
    let ok_kind = matches!(kind, "moments" | "clips");
    let ok_name = !name.is_empty() && name.len() < 80 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok_kind && ok_name {
        Ok(())
    } else {
        Err(AppError::Other("недопустимое имя картинки".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> ClipMeta {
        ClipMeta {
            anime_id: 1,
            slug_url: "1--a".into(),
            title: "Фрирен: путь".into(),
            cover: None,
            episode_id: 9,
            episode_number: "3".into(),
            team: "AniLibria".into(),
            quality: 1080,
            start: 61.0,
            end: 95.5,
            width: 1080,
            height: 1920,
            ext: "mp4".into(),
            caption: String::new(),
        }
    }

    #[test]
    fn names_and_store_roundtrip() {
        assert_eq!(clip_file_name(&meta()), "Фрирен_ путь - E3 01-01–01-35 [AniLibria].mp4");
        let dir = tempfile::tempdir().expect("tmp");
        let s = ClipStore::load(&dir.path().join("clips.json"));
        assert!(s.save(dir.path(), meta(), b"tiny").is_err());
        let a = s.save(dir.path(), meta(), &vec![1u8; 4096]).expect("save");
        let b = s.save(dir.path(), meta(), &vec![1u8; 4096]).expect("save 2");
        assert_ne!(a.path, b.path, "no overwrite");
        assert_eq!(ClipStore::load(&dir.path().join("clips.json")).list(Some(1)).len(), 2);
        s.remove(&a.id, true).expect("rm");
        assert!(!Path::new(&a.path).exists());
        assert_eq!(s.list(None).len(), 1);
    }

    #[test]
    fn validates_inputs() {
        assert!(validate_subtitle_url("https://api.cdnlibs.org/uploads/subtitles/1/a.vtt").is_ok());
        assert!(validate_subtitle_url("https://evil.org/a.vtt").is_err());
        assert!(validate_user_image("moments", "m-123_x").is_ok());
        assert!(validate_user_image("moments", "../x").is_err());
        assert!(validate_user_image("other", "x").is_err());
    }
}
