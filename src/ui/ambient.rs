//! A native, non-interactive wallpaper layer. No browser or continuously rebuilt page tree.

use std::{sync::Arc, time::{Duration, Instant}};

use gpui::{
    AnyView, Context, Entity, PathBuilder, Render, RenderImage, Subscription, Window, canvas, div, fill, img,
    linear_color_stop, linear_gradient, point, prelude::*, px, rgba, rgb, size, Bounds, Pixels,
};

use super::{WindowState, themes::Theme};

const MAX_STEP: Duration = Duration::from_millis(80);
const FADE: Duration = Duration::from_millis(240);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MotionKind {
    None, Waves, Aurora, Snow, Petals, Sparks, Stars, Rain,
}

#[derive(Clone, Copy)]
struct PaintStyle {
    background: u32,
    chrome: u32,
    tint: [u32; 3],
    wave_colors: [[u32; 2]; 3],
    kind: MotionKind,
}

impl From<&Theme> for PaintStyle {
    fn from(theme: &Theme) -> Self {
        let palette = theme.palette();
        Self { background: palette.background, chrome: palette.chrome, tint: theme.ambient, wave_colors: theme.waves, kind: theme.motion }
    }
}

#[derive(Default)]
struct Clock {
    previous: Option<Instant>,
    elapsed: Duration,
}

impl Clock {
    fn resume(&mut self, now: Instant) { self.previous = Some(now); }
    fn pause(&mut self) { self.previous = None; }

    fn tick(&mut self, now: Instant) -> Duration {
        let Some(previous) = self.previous else { return Duration::ZERO; };
        let step = now.saturating_duration_since(previous).min(MAX_STEP);
        self.previous = Some(now);
        self.elapsed += step;
        step
    }
}

struct Fade {
    from: PaintStyle,
    elapsed: Duration,
    halos: [Arc<RenderImage>; 3],
}

impl Fade {
    fn factor(&self) -> f32 {
        ease((self.elapsed.as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0))
    }
}

pub(super) struct AmbientLayer {
    style: PaintStyle,
    clock: Clock,
    fade: Option<Fade>,
    halos: [Arc<RenderImage>; 3],
    enabled: bool,
    active: bool,
    _activation: Subscription,
}

impl AmbientLayer {
    pub fn new(theme: &Theme, reduced: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |layer, window, cx| {
            layer.active = window.is_window_active();
            layer.sync_clock();
            cx.notify();
        });
        let mut layer = Self {
            style: theme.into(), clock: Clock::default(), fade: None, enabled: !reduced,
            halos: halo_textures(theme.ambient),
            active: window.is_window_active(), _activation: activation,
        };
        layer.sync_clock();
        layer
    }

    pub fn configure(&mut self, theme: &Theme, reduced: bool, cx: &mut Context<Self>) {
        let next = PaintStyle::from(theme);
        let previous = self.render_style();
        let changed = self.style.background != next.background
            || self.style.chrome != next.chrome || self.style.tint != next.tint
            || self.style.wave_colors != next.wave_colors || self.style.kind != next.kind;
        let previous_halos = self.halos.clone();
        if self.style.tint != next.tint { self.halos = halo_textures(next.tint); }
        self.enabled = !reduced;
        self.style = next;
        if reduced || !self.active { self.fade = None; }
        else if changed { self.fade = Some(Fade { from: previous, elapsed: Duration::ZERO, halos: previous_halos }); }
        self.sync_clock();
        cx.notify();
    }

    fn should_animate(&self) -> bool {
        should_run(self.enabled, self.active, self.style.kind, self.fade.is_some())
    }

    fn sync_clock(&mut self) {
        if !self.should_animate() {
            self.clock.pause();
        } else if self.clock.previous.is_none() {
            self.clock.resume(Instant::now());
        }
    }

    fn tick(&mut self) {
        let elapsed = self.clock.tick(Instant::now());
        if let Some(fade) = &mut self.fade {
            fade.elapsed += elapsed;
            if fade.elapsed >= FADE { self.fade = None; }
        }
        self.sync_clock();
    }

    fn render_style(&self) -> PaintStyle {
        let Some(fade) = &self.fade else { return self.style; };
        let t = fade.factor();
        PaintStyle {
            background: mix(fade.from.background, self.style.background, t),
            chrome: mix(fade.from.chrome, self.style.chrome, t),
            tint: std::array::from_fn(|i| mix(fade.from.tint[i], self.style.tint[i], t)),
            wave_colors: std::array::from_fn(|i| std::array::from_fn(|j|
                mix(fade.from.wave_colors[i][j], self.style.wave_colors[i][j], t))),
            kind: self.style.kind,
        }
    }
}

impl Render for AmbientLayer {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.tick();
        if self.should_animate() { window.request_animation_frame(); }
        let style = self.render_style();
        let fade_factor = self.fade.as_ref().map(Fade::factor).unwrap_or(1.0);
        let strength = if self.enabled { fade_factor } else { 0.0 };
        let t = self.clock.elapsed.as_secs_f32();
        let viewport = window.viewport_size();
        let positions = halo_positions(viewport.width.into(), viewport.height.into(), t);
        let glows = |images: &[Arc<RenderImage>; 3], opacity| {
            div().absolute().inset_0().opacity(opacity).children(
                positions.into_iter().zip(images).map(|((x, y, r), image)| {
                    // Keep the last texel outside the clip. At large scales the
                    // Windows sprite sampler can interpolate into a neighboring tile.
                    let inset = (2.0 * r / 128.0).max(1.0);
                    div().absolute().left(px(x - r + inset)).top(px(y - r + inset))
                        .size(px(2.0 * (r - inset).max(0.0))).overflow_hidden()
                        .child(img(image.clone()).absolute().left(px(-inset)).top(px(-inset))
                            .size(px(2.0 * r)).object_fit(gpui::ObjectFit::Fill))
                })
            )
        };
        div().relative().size_full().bg(rgb(style.background))
            .when_some(self.fade.as_ref(), |scene, fade| scene.child(glows(&fade.halos, 1.0 - fade_factor)))
            .child(glows(&self.halos, fade_factor))
            .child(canvas(|_, _, _| (), move |bounds, (), window, _| paint(bounds, style, t, strength, window))
                .absolute().inset_0())
    }
}

/// Keep the shell in a cached sibling view, not inside the animated canvas's invalidation scope.
pub(super) struct Scene {
    pub background: Entity<AmbientLayer>,
    pub shell: Entity<WindowState>,
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Windows caption bounds live with the HWND and survive cached draws.
        let shell = AnyView::from(self.shell.clone()).cached(div().size_full().style().clone());
        div().relative().size_full()
            .child(div().absolute().top_0().left_0().size_full().overflow_hidden()
                .child(AnyView::from(self.background.clone()).cached(div().size_full().style().clone())))
            .child(div().relative().size_full().child(shell))
    }
}

fn should_run(enabled: bool, active: bool, kind: MotionKind, fading: bool) -> bool {
    enabled && active && (kind != MotionKind::None || fading)
}

fn ease(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }

fn mix(a: u32, b: u32, t: f32) -> u32 {
    [0, 8, 16].into_iter().fold(0, |result, shift| {
        let first = ((a >> shift) & 255) as f32;
        let second = ((b >> shift) & 255) as f32;
        result | (((first + (second - first) * t).round() as u32) << shift)
    })
}

fn ink(color: u32, opacity: f32) -> gpui::Rgba {
    rgba((color << 8) | ((opacity.clamp(0.0, 1.0) * 255.0).round() as u32))
}

fn paint(bounds: Bounds<Pixels>, style: PaintStyle, seconds: f32, strength: f32, window: &mut Window) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if w < 1.0 || h < 1.0 { return; }
    if strength <= 0.001 { return; }

    match style.kind {
        MotionKind::None => {}
        MotionKind::Waves | MotionKind::Aurora => ribbons(bounds, style, seconds, strength, window),
        _ => particles(bounds, style, seconds, strength, window),
    }
}

/// Upload each theme's soft radial glows once and animate GPU sprites.
fn halo_textures(colors: [u32; 3]) -> [Arc<RenderImage>; 3] {
    std::array::from_fn(|index| {
        const SIDE: u32 = 128;
        let color = colors[index];
        let strength = [0.152, 0.103, 0.076][index];
        let pixels = image::RgbaImage::from_fn(SIDE, SIDE, |x, y| {
            let center = (SIDE - 1) as f32 / 2.0;
            let radius = ((x as f32 - center).hypot(y as f32 - center) / center).min(1.0);
            let alpha = (1.0 - radius * radius) * strength;
            image::Rgba([color as u8, (color >> 8) as u8, (color >> 16) as u8, (alpha * 255.0).round() as u8])
        });
        Arc::new(RenderImage::new([image::Frame::new(pixels)]))
    })
}

fn halo_positions(w: f32, h: f32, seconds: f32) -> [(f32, f32, f32); 3] {
    let drift = |period: f32| ease(1.0 - ((seconds / period).rem_euclid(2.0) - 1.0).abs());
    let a = drift(34.0);
    let b = drift(41.0);
    let c = drift(47.0);
    [
        (w * (0.14 + 0.10 * a), 0.04 * w + 0.08 * h * a, w * (0.30 + 0.045 * a)),
        (w * (0.91 - 0.12 * b), 0.04 * h + 0.23 * w + 0.14 * h * b, w * (0.28 - 0.028 * b)),
        (w * (0.52 - 0.08 * c), h + 0.08 * w - 0.10 * h * c, w * (0.35 + 0.035 * c)),
    ]
}

/// Tauri's fixed-size default silk schedule (src/lib/waves.ts), in logical pixels.
#[derive(Clone, Copy)]
struct Silk {
    i: f32,
    elapsed: f32,
    progress: f32,
}

impl Silk {
    fn new(band: usize, seconds: f32) -> Self {
        let i = band as f32;
        let elapsed = 14.0 + seconds;
        Self { i, elapsed, progress: (elapsed / (38.0 + i * 9.0) + i / 3.0).rem_euclid(1.0) }
    }

    fn envelope(self) -> f32 {
        (self.progress / 0.12).min((1.0 - self.progress) / 0.55).clamp(0.0, 1.0)
    }

    fn y(self, strand: usize, x: f32, height: f32) -> f32 {
        let eased = 1.0 - (1.0 - self.progress).powf(2.2);
        let center = 44.0 + eased * ((0.78 + self.i * 0.06) * height - 44.0);
        let offset = strand as f32 / 17.0 - 0.5;
        let frequency = (0.9 + self.i * 0.25) * std::f32::consts::TAU / 1000.0;
        let phase = self.i * 2.1;
        let speed = (0.22 + self.i * 0.05) * if self.i == 1.0 { -1.0 } else { 1.0 };
        let wave = (x * frequency + self.elapsed * speed + phase + offset * 1.6).sin();
        let ripple = (x * frequency * 2.4 - self.elapsed * speed * 1.3 + phase * 0.7 + offset * 2.4).sin();
        center + offset * (70.0 + self.i * 26.0) * (0.15 + 0.85 * eased)
            + (34.0 + self.i * 10.0) * 0.85 * (0.35 + 0.65 * eased) * (wave + ripple * 0.28)
    }

    fn alpha(self, strand: usize) -> f32 {
        let offset = (strand as f32 / 17.0 - 0.5).abs();
        (0.34 - self.i * 0.04) * 0.79 * self.envelope() * (1.0 - offset * 1.5).powf(1.4)
    }
}

fn ribbons(bounds: Bounds<Pixels>, style: PaintStyle, t: f32, strength: f32, window: &mut Window) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let samples = (w / 20.0).ceil().clamp(2.0, 128.0) as usize;
    let aurora = style.kind == MotionKind::Aurora;
    for (band, [first, last]) in style.wave_colors.into_iter().enumerate() {
        let silk = Silk::new(band, t);
        if silk.envelope() <= 0.01 { continue; }
        let mut stroke = |strand, width: f32, alpha: f32| {
            if alpha <= 0.004 { return; }
            let mut p = PathBuilder::stroke(px(width));
            for i in 0..=samples {
                let x = i as f32 * w / samples as f32;
                let mut y = silk.y(strand, x, h);
                if aurora { y = y * 0.7 - h * 0.07; }
                let at = bounds.origin + point(px(x), px(y));
                if i == 0 { p.move_to(at); } else { p.line_to(at); }
            }
            if let Ok(path) = p.build() {
                window.paint_path(path, linear_gradient(90.0, linear_color_stop(ink(first, alpha), 0.0),
                    linear_color_stop(ink(last, alpha), 1.0)));
            }
        };
        for blur in [1.35, 1.0, 0.65] {
            stroke(9, (70.0 + band as f32 * 26.0) * 0.55 * blur, silk.alpha(9) * strength * 0.08);
        }
        for strand in 0..18 {
            stroke(strand, 1.1, silk.alpha(strand) * strength);
        }
    }
}

/// Stable particle origins and rates; no heap allocation or random generator on each frame.
fn noise(index: u32) -> f32 {
    let mut n = index.wrapping_mul(0x9e37_79b9).wrapping_add(0xa341_316c);
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb_352d);
    n ^= n >> 15;
    (n & 0xff_ffff) as f32 / 16_777_216.0
}

fn particles(bounds: Bounds<Pixels>, style: PaintStyle, time: f32, strength: f32, window: &mut Window) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let base = match style.kind {
        MotionKind::Snow => 39, MotionKind::Petals => 22, MotionKind::Rain => 39,
        MotionKind::Sparks => 27, MotionKind::Stars => 46, _ => 0,
    };
    let count = (base as f32 * (w * h / 900_000.0).clamp(0.35, 1.45)).round() as u32;
    for i in 0..count {
        let a = noise(i * 7);
        let b = noise(i * 7 + 1);
        let c = noise(i * 7 + 2);
        let speed = 0.012 + c * 0.028;
        let wave = (time * (0.55 + c * 0.35) + i as f32).sin();
        let (x, y, width, height, opacity) = match style.kind {
            MotionKind::Snow => ((a + wave * 0.013).rem_euclid(1.0), (b + time * speed).fract(),
                1.4 + c * 2.1, 1.4 + c * 2.1, 0.16 + c * 0.20),
            MotionKind::Petals => ((a + time * 0.01 + wave * 0.022).rem_euclid(1.0), (b + time * speed).fract(),
                3.0 + c * 5.0, 1.4 + (wave.abs() + c) * 2.0, 0.15 + c * 0.17),
            MotionKind::Rain => ((a - time * 0.022).rem_euclid(1.0), (b + time * speed * 5.0).fract(),
                1.0, 8.0 + c * 12.0, 0.10 + c * 0.23),
            MotionKind::Sparks => ((a + wave * 0.009).rem_euclid(1.0), (b - time * speed).rem_euclid(1.0),
                1.1 + c * 2.7, 1.1 + c * 2.7, 0.12 + c * 0.22),
            MotionKind::Stars => (a, b, 1.0 + c * 1.9, 1.0 + c * 1.9, 0.13 + wave.abs() * 0.26),
            _ => continue,
        };
        let at = bounds.origin + point(px(x * w), px(y * h));
        window.paint_quad(fill(Bounds::new(at, size(px(width), px(height))),
            ink(style.tint[i as usize % 3], opacity * strength)).corner_radii(px(width * 0.5)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_freezes_while_inactive_and_caps_resume_steps() {
        let start = Instant::now();
        let frame = Duration::from_millis(16);
        let mut clock = Clock::default();
        assert_eq!(clock.tick(start), Duration::ZERO);
        clock.resume(start);
        assert_eq!(clock.tick(start + frame), frame);
        clock.pause();
        assert_eq!(clock.tick(start + Duration::from_secs(10)), Duration::ZERO);
        clock.resume(start + Duration::from_secs(10));
        assert_eq!(clock.tick(start + Duration::from_secs(12)), MAX_STEP);
        assert_eq!(clock.elapsed, frame + MAX_STEP);
    }

    #[test]
    fn only_active_motion_or_a_short_fade_needs_a_driver() {
        assert!(should_run(true, true, MotionKind::Rain, false));
        assert!(!should_run(false, true, MotionKind::Waves, true));
        assert!(!should_run(true, false, MotionKind::Aurora, true));
        assert!(!should_run(true, true, MotionKind::None, false));
        assert!(should_run(true, true, MotionKind::None, true));
    }

    #[test]
    fn silk_matches_reference_geometry_and_envelope_at_fixed_phase() {
        let band = Silk::new(0, 0.0);
        assert!((band.progress - 14.0 / 38.0).abs() < 0.00001);
        assert!(band.alpha(9) > 5.0 * band.alpha(0));
        assert!(band.y(9, 500.0, 860.0).is_finite());
        assert_ne!(band.y(9, 0.0, 860.0), band.y(9, 1360.0, 860.0));
    }

    #[test]
    fn colour_fade_has_exact_endpoints_and_particle_seeds_are_stable() {
        assert_eq!(mix(0x111222, 0x8192a3, ease(0.0)), 0x111222);
        assert_eq!(mix(0x111222, 0x8192a3, ease(1.0)), 0x8192a3);
        assert_eq!(ease(0.5), 0.5);
        assert_eq!(noise(123), noise(123));
        assert!((0.0..1.0).contains(&noise(u32::MAX)));
    }
}
