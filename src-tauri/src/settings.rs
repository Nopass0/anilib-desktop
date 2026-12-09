//! User settings persisted as JSON in the app config directory.
//!
//! Every field has a default, so old/partial files keep working after updates.

use std::path::{Path, PathBuf};

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::media::MediaTuning;
use crate::ocr::OcrLang;
use crate::translate::TranslatorConfig;

/// Colour theme id (see the frontend theme registry). Unknown ids fall back to `dark` in the UI.
pub type Theme = String;

/// OCR preferences.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct OcrSettings {
    /// Recognisers to run.
    pub langs: Vec<OcrLang>,
    /// Interval between frames in ms.
    pub interval_ms: u32,
    /// Fraction of the frame bottom to ignore (burned-in subtitles).
    pub ignore_bottom: f32,
    /// Translate recognised text automatically.
    pub auto_translate: bool,
    /// Max frame width sent to OCR (larger → more accurate, slower).
    pub max_width: u32,
}

impl Default for OcrSettings {
    /// Japanese + English, every 900 ms, ignore bottom 15 %, translate, 1600 px.
    fn default() -> Self {
        Self { langs: vec![OcrLang::Ja, OcrLang::En], interval_ms: 900, ignore_bottom: 0.15, auto_translate: true, max_width: 1600 }
    }
}

/// Video picture filter (rendered on the GPU in the player).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VideoFilter {
    /// Master switch.
    pub enabled: bool,
    /// Preset id (off, night, cinema, vivid, soft, custom).
    pub preset: String,
    /// -1..1.
    pub brightness: f32,
    /// -1..1.
    pub contrast: f32,
    /// -1..1.
    pub saturation: f32,
    /// 0.5..2 (1 = neutral).
    pub gamma: f32,
    /// -1..1 colour temperature (negative = cooler, positive = warmer).
    pub warmth: f32,
    /// -1..1 tint (negative = green, positive = magenta).
    pub tint: f32,
    /// -1..1 hue rotation (±180°).
    pub hue: f32,
    /// -1..1 shadows (lift / deepen dark areas).
    pub shadows: f32,
    /// 0..1 black-and-white mix.
    pub mono: f32,
    /// 0..1 sepia toning.
    pub sepia: f32,
    /// 0..1 faded "matte" blacks.
    pub fade: f32,
    /// 0..1 vignette (darker corners).
    pub vignette: f32,
    /// 0..1 animated film grain.
    pub grain: f32,
    /// 0..1 soft compression of bright/white areas.
    pub highlights: f32,
    /// 0..1 adaptive tone: extra highlight/blue reduction on bright frames.
    pub adaptive: f32,
    /// 0..1 sharpening.
    pub sharpness: f32,
    /// Switch to the night preset automatically from 21:00 to 7:00.
    pub auto_night: bool,
}

impl Default for VideoFilter {
    /// Neutral picture, auto night on.
    fn default() -> Self {
        Self { enabled: false, preset: "off".into(), brightness: 0.0, contrast: 0.0, saturation: 0.0, gamma: 1.0, warmth: 0.0, tint: 0.0, hue: 0.0, shadows: 0.0, mono: 0.0, sepia: 0.0, fade: 0.0, vignette: 0.0, grain: 0.0, highlights: 0.0, adaptive: 0.0, sharpness: 0.0, auto_night: true }
    }
}

/// Audio processing in the player.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioSettings {
    /// Master switch for the processing chain.
    pub enabled: bool,
    /// EQ preset id.
    pub preset: String,
    /// 10 band gains in dB (31 Hz … 16 kHz).
    pub gains: Vec<f32>,
    /// Stereo width 0 (mono) … 1 (original) … 2 (very wide).
    pub stereo_width: f32,
    /// Loudness normalisation (compressor + make-up gain).
    pub normalize: bool,
    /// Extra gain in dB (0..12).
    pub boost: f32,
}

impl Default for AudioSettings {
    /// Flat EQ, original stereo, normalisation off.
    fn default() -> Self {
        Self { enabled: false, preset: "flat".into(), gains: vec![0.0; 10], stereo_width: 1.0, normalize: false, boost: 0.0 }
    }
}

/// Subtitle appearance in the player and in clips.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleStyle {
    /// Show subtitles when the episode has them.
    pub enabled: bool,
    /// Size as a fraction of the picture height (0.03..0.09).
    pub size: f32,
    /// `bottom` or `top`.
    pub position: String,
    /// Distance from the edge, fraction of the height.
    pub margin: f32,
    /// Background: `none`, `shadow`, `box`, `glass`.
    pub background: String,
    /// Text colour.
    pub color: String,
    /// Colour of the currently spoken word (karaoke).
    pub highlight: String,
    /// Appearance animation: `none`, `fade`, `pop`, `slide`, `blur`.
    pub animation: String,
    /// Highlight the current word.
    pub karaoke: bool,
    /// YouTube-style progressive reveal: words appear as they are spoken (with the current one highlighted).
    pub reveal: bool,
    /// Font weight 400..900.
    pub weight: u32,
    /// Timing correction in seconds (+ later, − earlier).
    pub offset: f32,
}

impl Default for SubtitleStyle {
    /// Clean bold white subtitles with a soft shadow, fade-in, karaoke highlight.
    fn default() -> Self {
        Self {
            enabled: true,
            size: 0.052,
            position: "bottom".into(),
            margin: 0.07,
            background: "shadow".into(),
            color: "#ffffff".into(),
            highlight: "#ffd35a".into(),
            animation: "fade".into(),
            karaoke: false,
            reveal: false,
            weight: 700,
            offset: 0.0,
        }
    }
}

/// Clip export preferences.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipSettings {
    /// Clips folder (default: `<Videos>/AniLib/Клипы`).
    pub dir: Option<String>,
    /// Output height (width = height × 9/16): 1280, 1920, 2560.
    pub height: u32,
    /// Frames per second (30 or 60).
    pub fps: u32,
    /// Video bitrate in Mbit/s.
    pub bitrate: u32,
    /// Title/episode/team caption on the clip.
    pub watermark: bool,
    /// Burn subtitles into clips.
    pub subtitles: bool,
    /// Transition at start/end: `none`, `fade`, `zoom`, `blur`.
    pub transition: String,
    /// Blurred background fill behind the crop (for letterboxing).
    pub blur_fill: bool,
}

impl Default for ClipSettings {
    /// 1080×1920 at 60 fps, 14 Mbit/s, captions and subtitles on, fade transitions.
    fn default() -> Self {
        Self { dir: None, height: 1920, fps: 60, bitrate: 14, watermark: true, subtitles: true, transition: "fade".into(), blur_fill: true }
    }
}

/// All user settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Colour theme.
    pub theme: Theme,
    /// Animated waves in the background.
    pub waves: bool,
    /// Wave intensity 0..1.
    pub wave_intensity: f32,
    /// Reduce UI animations.
    pub reduce_motion: bool,
    /// Warm "night" filter on the video in eye-care theme.
    pub video_night_filter: bool,
    /// Preferred quality (1080/720/480/360).
    pub preferred_quality: i64,
    /// Preferred team name (remembered from the last choice).
    pub preferred_team: Option<String>,
    /// Preferred translation type id (1 subtitles, 2 voice-over).
    pub preferred_translation: Option<i64>,
    /// Autoplay the next episode.
    pub autoplay_next: bool,
    /// How many next episodes to prefetch (0–3).
    pub prefetch_count: u8,
    /// Prefetch always in max quality.
    pub prefetch_max_quality: bool,
    /// Parallel connections per video.
    pub connections: u8,
    /// Cache limit in GiB.
    pub cache_limit_gb: u32,
    /// Downloads folder (default: `<Videos>/AniLib`).
    pub downloads_dir: Option<String>,
    /// Seconds skipped by the "skip opening" button.
    pub skip_seconds: u32,
    /// OCR.
    pub ocr: OcrSettings,
    /// Translator.
    pub translator: TranslatorConfig,
    /// Player picture filter.
    pub video_filter: VideoFilter,
    /// Player audio processing.
    pub audio: AudioSettings,
    /// Interface scale (0 = automatic by window width, otherwise 0.8..2).
    pub ui_scale: f32,
    /// Poster size in grids: `s`, `m`, `l`, `xl`.
    pub card_size: String,
    /// Page opened at start: `home`, `catalog`, `lists`.
    pub start_page: String,
    /// Animation level: `full`, `reduced`, `none`.
    pub animations: String,
    /// Seek step for arrows/J/L in seconds.
    pub seek_step: u32,
    /// Skip the opening automatically (once per episode, after 5 s).
    pub auto_skip_opening: bool,
    /// Show frame previews while hovering / dragging the seek bar.
    pub seek_preview: bool,
    /// Delete cached videos not watched for this many days (0 = never).
    pub cache_max_age_days: u32,
    /// Image cache limit in MiB.
    pub image_cache_mb: u32,
    /// System notifications when downloads finish.
    pub notify_downloads: bool,
    /// "Lights off": dim the app around the player.
    pub dim_opacity: f32,
    /// Also dim other monitors in lights-off mode.
    pub dim_other_screens: bool,
    /// Subtitle style.
    pub subtitles: SubtitleStyle,
    /// Clip export.
    pub clips: ClipSettings,
    /// Background effect: `auto` (by theme), `none`, `waves`, `particles`, `aurora`.
    pub effect: String,
    /// Surface opacity of panels 0.6..1 (higher = more solid).
    pub surface_opacity: f32,
}

impl Default for Settings {
    /// Sensible defaults for a first start.
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            waves: true,
            wave_intensity: 0.7,
            reduce_motion: false,
            video_night_filter: false,
            preferred_quality: 1080,
            preferred_team: None,
            preferred_translation: None,
            autoplay_next: true,
            prefetch_count: 1,
            prefetch_max_quality: true,
            connections: 8,
            cache_limit_gb: 10,
            downloads_dir: None,
            skip_seconds: 85,
            ocr: OcrSettings::default(),
            translator: TranslatorConfig::default(),
            video_filter: VideoFilter::default(),
            audio: AudioSettings::default(),
            ui_scale: 0.0,
            card_size: "m".into(),
            start_page: "home".into(),
            animations: "full".into(),
            seek_step: 10,
            auto_skip_opening: false,
            seek_preview: true,
            cache_max_age_days: 30,
            image_cache_mb: 1024,
            notify_downloads: true,
            dim_opacity: 0.85,
            dim_other_screens: true,
            subtitles: SubtitleStyle::default(),
            clips: ClipSettings::default(),
            effect: "auto".into(),
            surface_opacity: 0.86,
        }
    }
}

impl Settings {
    /// Clamps values to safe ranges (the UI may send anything).
    pub fn sanitized(mut self) -> Self {
        self.wave_intensity = self.wave_intensity.clamp(0.0, 1.0);
        self.prefetch_count = self.prefetch_count.min(3);
        self.connections = self.connections.clamp(1, 16);
        self.cache_limit_gb = self.cache_limit_gb.clamp(1, 500);
        self.skip_seconds = self.skip_seconds.clamp(5, 300);
        self.ocr.interval_ms = self.ocr.interval_ms.clamp(250, 5000);
        self.ocr.ignore_bottom = self.ocr.ignore_bottom.clamp(0.0, 0.5);
        self.ocr.max_width = self.ocr.max_width.clamp(640, 2560);
        let f = &mut self.video_filter;
        f.brightness = f.brightness.clamp(-1.0, 1.0);
        f.contrast = f.contrast.clamp(-1.0, 1.0);
        f.saturation = f.saturation.clamp(-1.0, 1.0);
        f.gamma = f.gamma.clamp(0.5, 2.0);
        f.warmth = f.warmth.clamp(-1.0, 1.0);
        f.tint = f.tint.clamp(-1.0, 1.0);
        f.hue = f.hue.clamp(-1.0, 1.0);
        f.shadows = f.shadows.clamp(-1.0, 1.0);
        for v in [&mut f.mono, &mut f.sepia, &mut f.fade, &mut f.vignette, &mut f.grain] {
            *v = v.clamp(0.0, 1.0);
        }
        f.highlights = f.highlights.clamp(0.0, 1.0);
        f.adaptive = f.adaptive.clamp(0.0, 1.0);
        f.sharpness = f.sharpness.clamp(0.0, 1.0);
        let a = &mut self.audio;
        a.gains.resize(10, 0.0);
        a.gains.iter_mut().for_each(|g| *g = g.clamp(-12.0, 12.0));
        a.stereo_width = a.stereo_width.clamp(0.0, 2.0);
        a.boost = a.boost.clamp(0.0, 12.0);
        if self.ui_scale != 0.0 {
            self.ui_scale = self.ui_scale.clamp(0.8, 2.0);
        }
        self.seek_step = self.seek_step.clamp(2, 60);
        self.cache_max_age_days = self.cache_max_age_days.min(365);
        self.image_cache_mb = self.image_cache_mb.clamp(64, 16 * 1024);
        self.dim_opacity = self.dim_opacity.clamp(0.3, 1.0);
        self.surface_opacity = self.surface_opacity.clamp(0.5, 1.0);
        let st = &mut self.subtitles;
        st.size = st.size.clamp(0.02, 0.12);
        st.margin = st.margin.clamp(0.0, 0.4);
        st.weight = st.weight.clamp(300, 900);
        st.offset = st.offset.clamp(-10.0, 10.0);
        let c = &mut self.clips;
        c.height = c.height.clamp(720, 3840);
        c.fps = if c.fps >= 45 { 60 } else { 30 };
        c.bitrate = c.bitrate.clamp(2, 80);
        self
    }

    /// Media tunables derived from the settings.
    pub fn media_tuning(&self) -> MediaTuning {
        let c = usize::from(self.connections);
        MediaTuning {
            connections: c,
            readahead_chunks: (c as u64 * 2).max(4),
            cache_limit: u64::from(self.cache_limit_gb) * 1024 * 1024 * 1024,
            prefetch_connections: (c / 3).max(1),
            max_age_days: u64::from(self.cache_max_age_days),
            image_limit: u64::from(self.image_cache_mb) * 1024 * 1024,
            notify: self.notify_downloads,
        }
    }
}

/// Settings holder with persistence.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    value: RwLock<Settings>,
}

impl SettingsStore {
    /// Loads settings (defaults when the file is missing or broken).
    ///
    /// # Arguments
    /// * `path` – `settings.json`.
    pub fn load(path: &Path) -> Self {
        let value = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Settings>(&b).ok()).unwrap_or_default().sanitized();
        Self { path: path.to_owned(), value: RwLock::new(value) }
    }

    /// Current settings.
    pub fn get(&self) -> Settings {
        self.value.read().clone()
    }

    /// Saves new settings.
    ///
    /// # Arguments
    /// * `s` – settings from the UI (sanitised before storing).
    ///
    /// # Returns
    /// The stored (sanitised) value.
    pub fn set(&self, s: Settings) -> AppResult<Settings> {
        let s = s.sanitized();
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.path, serde_json::to_vec_pretty(&s)?)?;
        *self.value.write() = s.clone();
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_uses_defaults_and_sanitizes() {
        let s: Settings = serde_json::from_str(r#"{"theme":"warm","connections":99,"ocr":{"intervalMs":10}}"#).expect("parse");
        let s = s.sanitized();
        assert_eq!(s.theme, "warm");
        assert_eq!(s.connections, 16);
        assert_eq!(s.ocr.interval_ms, 250);
        assert_eq!(s.ocr.langs, vec![OcrLang::Ja, OcrLang::En]);
        assert_eq!(s.translator.target_lang, "Russian");
    }

    #[test]
    fn store_roundtrip_and_tuning() {
        let dir = tempfile::tempdir().expect("tmp");
        let p = dir.path().join("settings.json");
        let store = SettingsStore::load(&p);
        assert_eq!(store.get(), Settings::default());
        let saved = store.set(Settings { theme: "eyecare".into(), connections: 3, ..Settings::default() }).expect("set");
        assert_eq!(SettingsStore::load(&p).get(), saved);
        let t = saved.media_tuning();
        assert_eq!((t.connections, t.readahead_chunks, t.prefetch_connections), (3, 6, 1));
        assert_eq!(t.max_age_days, 30);
    }
}
