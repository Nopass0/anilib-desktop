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
    pub langs: Vec<OcrLang>,
    pub interval_ms: u32,
    pub ignore_bottom: f32,
    pub auto_translate: bool,
    pub max_width: u32,
}

impl Default for OcrSettings {
    fn default() -> Self {
        Self { langs: vec![OcrLang::Ja, OcrLang::En], interval_ms: 900, ignore_bottom: 0.15, auto_translate: true, max_width: 1600 }
    }
}

/// Video picture filter (rendered on the GPU in the player).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VideoFilter {
    pub enabled: bool,
    pub preset: String,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub gamma: f32,
    pub warmth: f32,
    pub tint: f32,
    pub hue: f32,
    pub shadows: f32,
    pub mono: f32,
    pub sepia: f32,
    pub fade: f32,
    pub vignette: f32,
    pub grain: f32,
    pub highlights: f32,
    pub adaptive: f32,
    pub sharpness: f32,
    pub auto_night: bool,
}

impl Default for VideoFilter {
    fn default() -> Self {
        Self { enabled: false, preset: "off".into(), brightness: 0.0, contrast: 0.0, saturation: 0.0, gamma: 1.0, warmth: 0.0, tint: 0.0, hue: 0.0, shadows: 0.0, mono: 0.0, sepia: 0.0, fade: 0.0, vignette: 0.0, grain: 0.0, highlights: 0.0, adaptive: 0.0, sharpness: 0.0, auto_night: true }
    }
}

/// Audio processing in the player.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioSettings {
    pub enabled: bool,
    pub preset: String,
    pub gains: Vec<f32>,
    pub stereo_width: f32,
    pub normalize: bool,
    pub boost: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self { enabled: false, preset: "flat".into(), gains: vec![0.0; 10], stereo_width: 1.0, normalize: false, boost: 0.0 }
    }
}

/// Subtitle appearance in the player and in clips.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleStyle {
    pub enabled: bool,
    pub size: f32,
    pub position: String,
    pub margin: f32,
    pub background: String,
    pub color: String,
    pub highlight: String,
    pub animation: String,
    pub karaoke: bool,
    pub reveal: bool,
    pub weight: u32,
    pub offset: f32,
}

impl Default for SubtitleStyle {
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
    pub dir: Option<String>,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    pub watermark: bool,
    pub subtitles: bool,
    pub transition: String,
    pub blur_fill: bool,
}

impl Default for ClipSettings {
    fn default() -> Self {
        Self { dir: None, height: 1920, fps: 60, bitrate: 14, watermark: true, subtitles: true, transition: "fade".into(), blur_fill: true }
    }
}

/// 3D parallax effect on covers, episode previews and paused video frames.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ParallaxSettings {
    /// Enable 3D parallax on covers.
    pub enabled: bool,
    /// Multiplier 0..1 for the shift amplitude (0 = off, 1 = full).
    pub intensity: f32,
    /// Base shift in CSS pixels at intensity 1.
    pub shift: f32,
    /// Use neural depth + anime disocclusion background inpainting (true) or lightweight studio relief (false).
    pub use_depth: bool,
    /// Enable 3D parallax on episode preview thumbnails (`TitlePage` & `WatchPage`).
    pub episode_thumbs: bool,
    /// Enable live 3D parallax on the current frame when an episode is paused.
    pub paused_video: bool,
    /// Upscale low-res anime covers & previews (`Real-ESRGAN AnimeVideo-v3` + GPU bicubic/CAS).
    pub upscale: bool,
    /// Prefer GPU execution first, falling back automatically to multi-threaded CPU.
    pub prefer_gpu: bool,
    /// 3D rendering mode: `"moge3d"` (1: MoGe-2 metric 3D point cloud), `"gsplat3d"` (2: Flash3D multi-layer 3DGS),
    /// `"figure3d"` (3: TripoSR anime 3D character figure), `"combo3d"` (4: MoGe-2 + 3DGS + anime normal rim-light),
    /// or `"parallax2d"` (classic 2.5D multi-layer ray-march).
    pub render_mode: String,
    /// Spring tension / elasticity (`0.0` = soft plush float, `1.0` = taut snappy elastic response).
    pub tension: f32,
    /// Let the AI Scene Decision Engine automatically tailor per-image visual effects & spring tension.
    pub auto_effects: bool,
    /// Smooth ambient 3D breathing & gentle orbital drift even when the mouse is idle/absent.
    pub auto_motion: bool,
}

impl Default for ParallaxSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 0.6,
            shift: 18.0,
            use_depth: true,
            episode_thumbs: true,
            paused_video: true,
            upscale: true,
            prefer_gpu: true,
            render_mode: "moge3d".into(),
            tension: 0.55,
            auto_effects: true,
            auto_motion: true,
        }
    }
}

/// D3-Omni smart adaptive viewer features powered by real-time scene analysis.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct D3SmartSettings {
    /// Boost anime line crispness & color punch dynamically during high-motion sakuga cuts.
    pub action_boost: bool,
    /// Soften harsh white-screen/strobe flashes automatically for viewing comfort.
    pub flash_guard: bool,
    /// Synchronize subtle ambient backdrop glow around the player with dominant scene colors.
    pub ambilight: bool,
}

impl Default for D3SmartSettings {
    fn default() -> Self {
        Self { action_boost: true, flash_guard: true, ambilight: true }
    }
}

/// Experimental GPU Sakuga Engine: real-time motion-compensated frame interpolation + Anime4K/FSR upscaling.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SakugaSettings {
    /// Master opt-in switch (off by default as an experimental GPU video pipeline).
    pub enabled: bool,
    /// Motion-compensated intermediate frame synthesis strength (`0.0` = off, `1.0` = full display-rate smoothing).
    pub interpolation: f32,
    /// Anime4K neural line-reconstruction + FSR EASU/RCAS spatial upscaling strength (`0.0..=1.0`).
    pub upscale: f32,
}

impl Default for SakugaSettings {
    fn default() -> Self {
        Self { enabled: false, interpolation: 0.65, upscale: 0.70 }
    }
}

/// All user settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub waves: bool,
    pub wave_intensity: f32,
    pub reduce_motion: bool,
    pub video_night_filter: bool,
    pub preferred_quality: i64,
    pub preferred_team: Option<String>,
    pub preferred_translation: Option<i64>,
    pub autoplay_next: bool,
    pub prefetch_count: u8,
    pub prefetch_max_quality: bool,
    pub connections: u8,
    pub cache_limit_gb: u32,
    pub downloads_dir: Option<String>,
    pub skip_seconds: u32,
    pub ocr: OcrSettings,
    pub translator: TranslatorConfig,
    pub video_filter: VideoFilter,
    pub audio: AudioSettings,
    pub ui_scale: f32,
    pub card_size: String,
    pub start_page: String,
    pub animations: String,
    pub seek_step: u32,
    pub auto_skip_opening: bool,
    pub seek_preview: bool,
    pub cache_max_age_days: u32,
    pub image_cache_mb: u32,
    pub notify_downloads: bool,
    pub dim_opacity: f32,
    pub dim_other_screens: bool,
    pub subtitles: SubtitleStyle,
    pub clips: ClipSettings,
    pub effect: String,
    pub surface_opacity: f32,
    /// Parallax on the title cover.
    pub parallax: ParallaxSettings,
    /// Experimental GPU Sakuga Engine (frame interpolation + Anime4K/FSR video upscaling).
    pub sakuga: SakugaSettings,
    /// D3-Omni smart adaptive player enhancements (Action Boost, Flash Guard, Ambilight).
    pub d3_smart: D3SmartSettings,
    /// Whether the first-run onboarding wizard has been completed or skipped.
    pub onboarding_completed: bool,
}

impl Default for Settings {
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
            parallax: ParallaxSettings::default(),
            sakuga: SakugaSettings::default(),
            d3_smart: D3SmartSettings::default(),
            onboarding_completed: false,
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
        let p = &mut self.parallax;
        p.intensity = p.intensity.clamp(0.0, 1.0);
        p.shift = p.shift.clamp(0.0, 80.0);
        p.tension = p.tension.clamp(0.0, 1.0);
        let sk = &mut self.sakuga;
        sk.interpolation = sk.interpolation.clamp(0.0, 1.0);
        sk.upscale = sk.upscale.clamp(0.0, 1.0);
        self
    }

    /// Media tunables derived from the settings.
    pub fn media_tuning(&self) -> MediaTuning {
        MediaTuning {
            max_age_days: u64::from(self.cache_max_age_days),
            image_limit: u64::from(self.image_cache_mb) * (1 << 20),
            notify: self.notify_downloads,
            ..MediaTuning::default()
        }.with_playback_limits(self.connections, self.cache_limit_gb)
    }
}

/// Settings holder with persistence.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    value: RwLock<Settings>,
}

impl SettingsStore {
    pub fn load(path: &Path) -> Self {
        let value = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Settings>(&b).ok()).unwrap_or_default().sanitized();
        Self { path: path.to_owned(), value: RwLock::new(value) }
    }

    pub fn get(&self) -> Settings {
        self.value.read().clone()
    }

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
        assert!(s.parallax.enabled);
        assert_eq!(s.parallax.intensity, 0.6);
    }

    #[test]
    fn playback_tuning_matches_the_tauri_formulas_across_the_saved_range() {
        for connections in 1u8..=16 {
            for cache_limit_gb in [1, 10, 500] {
                let settings = Settings {
                    connections, cache_limit_gb, cache_max_age_days: 17,
                    image_cache_mb: 64, notify_downloads: false, ..Settings::default()
                }.sanitized();
                let tuning = settings.media_tuning();
                assert_eq!(tuning.connections, usize::from(connections));
                assert_eq!(tuning.readahead_chunks, (u64::from(connections) * 2).max(4));
                assert_eq!(tuning.prefetch_connections, (usize::from(connections) / 3).max(1));
                assert_eq!(tuning.cache_limit, u64::from(cache_limit_gb) * (1 << 30));
                assert_eq!((tuning.max_age_days, tuning.image_limit, tuning.notify),
                           (17, 64 << 20, false));
            }
        }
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

    #[test]
    fn parallax_is_clamped() {
        let s = Settings { parallax: ParallaxSettings { intensity: 5.0, shift: 999.0, ..ParallaxSettings::default() }, ..Settings::default() }.sanitized();
        assert_eq!(s.parallax.intensity, 1.0);
        assert_eq!(s.parallax.shift, 80.0);
    }
}
