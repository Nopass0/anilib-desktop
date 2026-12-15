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
    #[serde(default)]
    reduce_motion: bool,
    #[serde(default)]
    playback: PlaybackPreferences,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct PlaybackPreferences {
    pub quality: i64,
    pub autoplay_next: bool,
    pub seek_step: u32,
    pub autoplay: bool,
    pub home_carousel: bool,
    pub smooth_scroll: bool,
    pub generate_previews: bool,
    pub stream_connections: u8,
    pub video_cache_gb: u32,
}

impl Default for PlaybackPreferences {
    fn default() -> Self {
        Self {
            quality: 1080, autoplay_next: true, seek_step: 10, autoplay: true,
            home_carousel: true, smooth_scroll: true, generate_previews: true,
            stream_connections: 8, video_cache_gb: 10,
        }
    }
}

pub(super) struct SavedAppearance {
    pub theme: &'static Theme,
    pub reduce_motion: bool,
    pub playback: PlaybackPreferences,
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
    pub fn load(&self) -> SavedAppearance {
        let stored = || -> Option<DiskPreferences> {
            let path = self.path.as_ref()?;
            let mut bytes = Vec::new();
            File::open(path).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() as u64 > MAX_BYTES { return None; }
            let prefs: DiskPreferences = serde_json::from_slice(&bytes).ok()?;
            (prefs.version == SCHEMA).then_some(prefs)
        };
        let value = stored();
        SavedAppearance {
            theme: value.as_ref().and_then(|prefs| themes::by_id(&prefs.theme)).unwrap_or_else(themes::default),
            reduce_motion: value.as_ref().is_some_and(|prefs| prefs.reduce_motion),
            playback: value.map(|prefs| PlaybackPreferences {
                quality: prefs.playback.quality.clamp(360, 2160),
                seek_step: super::tuning_steps::SEEK_SECONDS.restore(prefs.playback.seek_step),
                stream_connections: super::tuning_steps::CONNECTIONS.restore(u32::from(prefs.playback.stream_connections)) as u8,
                video_cache_gb: super::tuning_steps::CACHE_GIB.restore(prefs.playback.video_cache_gb),
                ..prefs.playback
            }).unwrap_or_default(),
        }
    }

    /// Give each requested write a monotonically increasing ticket before it enters the worker.
    pub fn new_write(&self) -> u64 { self.latest.fetch_add(1, Ordering::AcqRel) + 1 }

    pub fn is_current(&self, ticket: u64) -> bool { self.latest.load(Ordering::Acquire) == ticket }

    /// Run on a blocking worker. Multiple queued writes cannot commit out of order.
    pub fn save_if_current(
        &self, ticket: u64, theme: &'static Theme, reduce_motion: bool, playback: PlaybackPreferences,
    ) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()); };
        let _guard = self.lock.lock().map_err(|_| io::Error::other("preferences lock poisoned"))?;
        if !self.is_current(ticket) { return Ok(()); }
        let saved = DiskPreferences { version: SCHEMA, theme: theme.id.to_owned(), reduce_motion, playback };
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
        assert_eq!(prefs.load().theme.id, "dark");
        prefs.save_if_current(prefs.new_write(), themes::by_id("kyoto").unwrap(), false, PlaybackPreferences::default()).unwrap();
        prefs.save_if_current(prefs.new_write(), themes::by_id("sakura").unwrap(), false, PlaybackPreferences::default()).unwrap();
        assert_eq!(Preferences::new(Some(native)).load().theme.id, "sakura");
        assert_eq!(fs::read(stable_file).unwrap(), b"{\"theme\":\"warm\"}");
    }

    #[test]
    fn older_theme_files_default_to_full_motion_then_preserve_new_opt_out() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("preferences.json");
        fs::write(&file, br#"{"version":1,"theme":"kyoto"}"#).unwrap();
        let prefs = Preferences::new(Some(file.clone()));
        let old = prefs.load();
        assert_eq!(old.theme.id, "kyoto");
        assert!(!old.reduce_motion);
        prefs.save_if_current(prefs.new_write(), old.theme, true, old.playback).unwrap();
        let new = Preferences::new(Some(file)).load();
        assert_eq!(new.theme.id, "kyoto");
        assert!(new.reduce_motion);
    }

    #[test]
    fn legacy_tuning_survives_an_unrelated_save_and_new_steps_reload() {
        use super::super::tuning_steps::{CACHE_GIB, CONNECTIONS, Step};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let old_bytes = br#"{"version":1,"theme":"dark","playback":{"stream_connections":16,"video_cache_gb":1}}"#;
        fs::write(&path, old_bytes).unwrap();
        let preferences = Preferences::new(Some(path.clone()));
        let loaded = preferences.load();
        assert_eq!(fs::read(&path).unwrap(), old_bytes);
        assert_eq!((loaded.playback.stream_connections, loaded.playback.video_cache_gb), (16, 1));

        preferences.save_if_current(preferences.new_write(), themes::by_id("kyoto").unwrap(),
                                    true, loaded.playback).unwrap();
        let mut restored = Preferences::new(Some(path.clone())).load().playback;
        assert_eq!((restored.stream_connections, restored.video_cache_gb), (16, 1));
        restored.stream_connections = CONNECTIONS.edit(16, Step::Lower).unwrap() as u8;
        restored.video_cache_gb = CACHE_GIB.edit(1, Step::Raise).unwrap();
        assert_eq!((restored.stream_connections, restored.video_cache_gb), (12, 2));
        restored.stream_connections = 1;
        restored.video_cache_gb = 11;
        preferences.save_if_current(preferences.new_write(), loaded.theme, true, restored).unwrap();
        let restored = Preferences::new(Some(path)).load().playback;
        assert_eq!((restored.stream_connections, restored.video_cache_gb), (1, 11));
    }

    #[test]
    fn seek_step_accepts_tauri_bounds_across_native_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let prefs = Preferences::new(Some(path.clone()));
        let defaults = prefs.load();
        assert_eq!(defaults.playback.seek_step, 10);
        for requested in [2, 3, 60, 1, 90] {
            let changed = PlaybackPreferences { seek_step: requested, ..defaults.playback };
            prefs.save_if_current(prefs.new_write(), defaults.theme, false, changed).unwrap();
            let restored = Preferences::new(Some(path.clone())).load().playback;
            assert_eq!(restored.seek_step, requested.clamp(2, 60));
            assert_eq!(restored.stream_connections, defaults.playback.stream_connections);
            assert_eq!(restored.video_cache_gb, defaults.playback.video_cache_gb);
        }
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
            assert_eq!(prefs.load().theme.id, "dark");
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
        prefs.save_if_current(last, themes::by_id("oled").unwrap(), true, PlaybackPreferences::default()).unwrap();
        prefs.save_if_current(first, themes::by_id("forest").unwrap(), false, PlaybackPreferences::default()).unwrap();
        let restored = Preferences::new(Some(path)).load();
        assert_eq!(restored.theme.id, "oled");
        assert!(restored.reduce_motion);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
