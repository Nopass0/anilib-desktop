//! Small versioned settings file for the native client only.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
};

use serde::{Deserialize, Serialize};

use super::themes::{self, Theme};

const SCHEMA: u8 = 1;
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Deserialize, Serialize)]
struct DiskPreferences {
    version: u8,
    theme: String,
}

/// Use the native application's own config root, never a stable AniLib settings file.
fn settings_path() -> Option<PathBuf> {
    fn absolute_var(key: &str) -> Option<PathBuf> {
        std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute())
    }

    let root = if cfg!(target_os = "windows") {
        absolute_var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        absolute_var("HOME").map(|p| p.join("Library").join("Application Support"))
    } else {
        absolute_var("XDG_CONFIG_HOME").or_else(|| absolute_var("HOME").map(|p| p.join(".config")))
    }?;
    Some(root.join("AniLibNative").join("preferences.json"))
}

#[derive(Clone)]
pub(super) struct Preferences {
    path: Option<PathBuf>,
    latest: Arc<AtomicU64>,
    lock: Arc<Mutex<()>>,
}

impl Preferences {
    pub fn for_current_user() -> Self { Self::new(settings_path()) }

    fn new(path: Option<PathBuf>) -> Self {
        Self { path, latest: Arc::new(AtomicU64::new(0)), lock: Arc::new(Mutex::new(())) }
    }

    pub fn available(&self) -> bool { self.path.is_some() }

    /// Invalid, missing and unrecognised versions fall back without rewriting the file.
    pub fn load(&self) -> &'static Theme {
        let stored = || -> Option<DiskPreferences> {
            let path = self.path.as_ref()?;
            let mut bytes = Vec::new();
            File::open(path).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() as u64 > MAX_BYTES { return None; }
            let prefs: DiskPreferences = serde_json::from_slice(&bytes).ok()?;
            (prefs.version == SCHEMA).then_some(prefs)
        };
        stored().and_then(|prefs| themes::by_id(&prefs.theme)).unwrap_or_else(themes::default)
    }

    /// Give each requested write a monotonically increasing ticket before it enters the worker.
    pub fn new_write(&self) -> u64 { self.latest.fetch_add(1, Ordering::AcqRel) + 1 }

    pub fn is_current(&self, ticket: u64) -> bool { self.latest.load(Ordering::Acquire) == ticket }

    /// Run on a blocking worker. Multiple queued writes cannot commit out of order.
    pub fn save_if_current(&self, ticket: u64, theme: &'static Theme) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()); };
        let _guard = self.lock.lock().map_err(|_| io::Error::other("preferences lock poisoned"))?;
        if !self.is_current(ticket) { return Ok(()); }
        let saved = DiskPreferences { version: SCHEMA, theme: theme.id.to_owned() };
        atomic_write(path, &serde_json::to_vec(&saved)?)
    }
}

fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no preferences directory"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".preferences-{:016x}.tmp", rand::random::<u64>()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let write = file.write_all(data).and_then(|()| file.sync_all());
    drop(file); // Windows cannot replace a destination while this temporary handle is open.
    let result = write.and_then(|()| fs::rename(&tmp, path));
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_selected_theme_across_instances_without_touching_other_app() {
        let dir = tempfile::tempdir().unwrap();
        let native = dir.path().join("AniLibNative").join("preferences.json");
        let stable = dir.path().join("org.anilib.desktop");
        fs::create_dir(&stable).unwrap();
        let stable_file = stable.join("settings.json");
        fs::write(&stable_file, b"{\"theme\":\"warm\"}").unwrap();

        let prefs = Preferences::new(Some(native.clone()));
        assert_eq!(prefs.load().id, "dark");
        prefs.save_if_current(prefs.new_write(), themes::by_id("kyoto").unwrap()).unwrap();
        prefs.save_if_current(prefs.new_write(), themes::by_id("sakura").unwrap()).unwrap();
        assert_eq!(Preferences::new(Some(native)).load().id, "sakura");
        assert_eq!(fs::read(stable_file).unwrap(), b"{\"theme\":\"warm\"}");
    }

    #[test]
    fn malformed_unrecognised_and_oversized_data_fall_back_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("preferences.json");
        let prefs = Preferences::new(Some(file.clone()));
        for data in [
            b"{".to_vec(),
            b"{\"version\":2,\"theme\":\"warm\"}".to_vec(),
            b"{\"version\":1,\"theme\":\"unknown\"}".to_vec(),
            vec![b'x'; MAX_BYTES as usize + 1],
        ] {
            fs::write(&file, &data).unwrap();
            assert_eq!(prefs.load().id, "dark");
            assert_eq!(fs::read(&file).unwrap(), data);
        }
    }

    #[test]
    fn rapid_switch_does_not_allow_an_old_worker_to_replace_the_new_theme() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let prefs = Preferences::new(Some(path.clone()));
        let first = prefs.new_write();
        let last = prefs.new_write();
        prefs.save_if_current(last, themes::by_id("oled").unwrap()).unwrap();
        prefs.save_if_current(first, themes::by_id("forest").unwrap()).unwrap();
        assert_eq!(Preferences::new(Some(path)).load().id, "oled");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
