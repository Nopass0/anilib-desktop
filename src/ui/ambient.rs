//! A native, non-interactive wallpaper layer. No browser or continuously rebuilt page tree.

use std::time::{Duration, Instant};

use gpui::{
    AnyView, Context, Entity, PathBuilder, Render, Subscription, Task, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, point, prelude::*, px, rgba, rgb, size, Bounds, Pixels,
};

use super::{WindowState, themes::Theme};

const FRAME: Duration = Duration::from_millis(40);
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
    kind: MotionKind,
}

impl From<&Theme> for PaintStyle {
    fn from(theme: &Theme) -> Self {
        let palette = theme.palette();
        Self { background: palette.background, chrome: palette.chrome, tint: theme.ambient, kind: theme.motion }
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

#[derive(Clone, Copy)]
struct Fade {
    from: PaintStyle,
    elapsed: Duration,
}

impl Fade {
    fn factor(self) -> f32 {
        ease((self.elapsed.as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0))
    }
}

pub(super) struct AmbientLayer {
    style: PaintStyle,
    clock: Clock,
    fade: Option<Fade>,
    enabled: bool,
    active: bool,
    driver: Option<Task<()>>,
    _activation: Subscription,
}

impl AmbientLayer {
    pub fn new(theme: &Theme, reduced: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |layer, window, cx| {
            layer.active = window.is_window_active();
            layer.sync_driver(cx);
        });
        let mut layer = Self {
            style: theme.into(), clock: Clock::default(), fade: None, enabled: !reduced,
            active: window.is_window_active(), driver: None, _activation: activation,
        };
        layer.sync_driver(cx);
        layer
    }

    pub fn configure(&mut self, theme: &Theme, reduced: bool, cx: &mut Context<Self>) {
        let next = PaintStyle::from(theme);
        let previous = self.render_style();
        let changed = self.style.background != next.background
            || self.style.chrome != next.chrome || self.style.tint != next.tint
            || self.style.kind != next.kind;
        self.enabled = !reduced;
        self.style = next;
        if reduced || !self.active { self.fade = None; }
        else if changed { self.fade = Some(Fade { from: previous, elapsed: Duration::ZERO }); }
        self.sync_driver(cx);
        cx.notify();
    }

    fn should_animate(&self) -> bool {
        should_run(self.enabled, self.active, self.style.kind, self.fade.is_some())
    }

    fn sync_driver(&mut self, cx: &mut Context<Self>) {
        if !self.should_animate() {
            self.driver.take();
            self.clock.pause();
            return;
        }
        if self.driver.is_some() { return; }
        self.clock.resume(Instant::now());
        let executor = cx.background_executor().clone();
        self.driver = Some(cx.spawn(async move |weak, cx| {
            loop {
                // One scheduled timer per frame, never queue catch-up frames after a stall.
                executor.timer(FRAME).await;
                let keep = weak.update(cx, |layer, cx| layer.tick(cx)).unwrap_or(false);
                if !keep { break; }
            }
        }));
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let elapsed = self.clock.tick(Instant::now());
        if let Some(fade) = &mut self.fade {
            fade.elapsed += elapsed;
            if fade.elapsed >= FADE { self.fade = None; }
        }
        cx.notify();
        let keep = self.should_animate();
        if !keep {
            self.clock.pause();
            // Release this driver handle without cancelling the future while it is being polled.
            if let Some(driver) = self.driver.take() { driver.detach(); }
        }
        keep
    }

    fn render_style(&self) -> PaintStyle {
        let Some(fade) = self.fade else { return self.style; };
        let t = fade.factor();
        PaintStyle {
            background: mix(fade.from.background, self.style.background, t),
            chrome: mix(fade.from.chrome, self.style.chrome, t),
            tint: std::array::from_fn(|i| mix(fade.from.tint[i], self.style.tint[i], t)),
            kind: self.style.kind,
        }
    }
}

impl Render for AmbientLayer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = self.render_style();
        let strength = if self.enabled { self.fade.map(Fade::factor).unwrap_or(1.0) } else { 0.0 };
        let t = self.clock.elapsed.as_secs_f32();
        canvas(|_, _, _| (), move |bounds, (), window, _| paint(bounds, style, t, strength, window))
            .size_full()
    }
}

/// Keep the shell in a cached sibling view, not inside the animated canvas's invalidation scope.
pub(super) struct Scene {
    pub background: Entity<AmbientLayer>,
    pub shell: Entity<WindowState>,
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shell = AnyView::from(self.shell.clone());
        // GPUI 0.2.2 replays standard hitboxes, but not window_control_hitboxes
        // when reusing a cached view. Keep the Windows caption present every frame.
        let shell = if cfg!(target_os = "windows") {
            shell
        } else {
            shell.cached(div().size_full().style().clone())
        };
        div().relative().size_full()
            .child(div().absolute().top_0().left_0().size_full().overflow_hidden().child(self.background.clone()))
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
    window.paint_quad(fill(bounds, linear_gradient(156.0, linear_color_stop(rgb(style.background), 0.0),
        linear_color_stop(rgb(style.chrome), 1.0))));
    if strength <= 0.001 { return; }

    match style.kind {
        MotionKind::None => {}
        MotionKind::Waves | MotionKind::Aurora => ribbons(bounds, style, seconds, strength, window),
        _ => particles(bounds, style, seconds, strength, window),
    }
}

/// Three broad ribbons and their delicate edges, capped at a small fixed path budget.
fn ribbons(bounds: Bounds<Pixels>, style: PaintStyle, t: f32, strength: f32, window: &mut Window) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let aurora = style.kind == MotionKind::Aurora;
    let begin = if aurora { 0.15 } else { 0.43 };
    let swell = if aurora { 0.15 } else { 0.10 };
    for band in 0..3 {
        let phase = t * (0.20 + band as f32 * 0.06) + band as f32 * 1.35;
        let color = style.tint[band];
        for detail in 0..4 {
            let origin = begin + band as f32 * 0.16 + detail as f32 * 0.008;
            let stroke = if detail == 0 { if aurora { 72.0 } else { 47.0 } } else { 1.05 };
            let alpha = if detail == 0 { 0.07 } else { 0.15 - detail as f32 * 0.024 };
            let mut path = PathBuilder::stroke(px(stroke));
            for step in 0..=28 {
                let x = step as f32 / 28.0;
                let y = origin + (x * 5.0 + phase).sin() * swell
                    + (x * 8.0 - phase * 0.7).sin() * 0.030;
                let pt = bounds.origin + point(px(x * w), px(y * h));
                if step == 0 { path.move_to(pt); } else { path.line_to(pt); }
            }
            if let Ok(path) = path.build() {
                let grad = linear_gradient(92.0, linear_color_stop(ink(color, alpha * strength), 0.0),
                    linear_color_stop(ink(style.tint[(band + 1) % 3], alpha * strength * 0.16), 1.0));
                window.paint_path(path, grad);
            }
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
        let mut clock = Clock::default();
        assert_eq!(clock.tick(start), Duration::ZERO);
        clock.resume(start);
        assert_eq!(clock.tick(start + FRAME), FRAME);
        clock.pause();
        assert_eq!(clock.tick(start + Duration::from_secs(10)), Duration::ZERO);
        clock.resume(start + Duration::from_secs(10));
        assert_eq!(clock.tick(start + Duration::from_secs(12)), MAX_STEP);
        assert_eq!(clock.elapsed, FRAME + MAX_STEP);
        assert!(FRAME >= Duration::from_millis(33));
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
    fn colour_fade_has_exact_endpoints_and_particle_seeds_are_stable() {
        assert_eq!(mix(0x111222, 0x8192a3, ease(0.0)), 0x111222);
        assert_eq!(mix(0x111222, 0x8192a3, ease(1.0)), 0x8192a3);
        assert_eq!(ease(0.5), 0.5);
        assert_eq!(noise(123), noise(123));
        assert!((0.0..1.0).contains(&noise(u32::MAX)));
    }
}
