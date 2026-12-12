//! Native GPUI quality selection fixture. No account, CDN, installer or release.

#[path = "quality_session_meter.rs"]
mod quality_session_meter;

use super::*;
use crate::ui::{Route, open_scene, prefs::Preferences, watch_page::quality_fixture};
use anilib_native::{
    api::{
        AnimeApi,
        models::{AnimeSummary, Episode},
    },
    auth::TokenStore,
    net::{ApiClient, ApiConfig},
};
use gpui::{App, AppContext as _, Application};
use std::sync::atomic::AtomicBool;
use windows::Win32::Foundation::{POINT, SIZE};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, mouse_event},
    WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetForegroundWindow, SetCursorPos, WindowFromPoint,
    },
};

pub(super) const TEST_RATE: f32 = 1.5;

thread_local! {
    static HITBOXES: Cell<[Option<Bounds<Pixels>>; 9]> = const { Cell::new([None; 9]) };
}

/// Record exactly the rendered GPUI hitbox without changing pointer handling.
pub(super) fn record_hitbox(index: usize) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            HITBOXES.with(|boxes| {
                let mut array = boxes.get();
                array[index] = Some(bounds);
                boxes.set(array);
            })
        },
        |_, (), _, _| (),
    )
    .absolute()
    .inset_0()
}

fn native_click(window: &Window, index: usize) -> bool {
    native_click_fraction(window, index, 0.5)
}

fn native_click_fraction(window: &Window, index: usize, x_fraction: f32) -> bool {
    let Some(bounds) = HITBOXES.with(|boxes| boxes.get()[index]) else {
        return false;
    };
    let Some(parent) = parent_handle(window) else {
        return false;
    };
    let scale = window.scale_factor();
    let target = |origin: Pixels, size: Pixels, fraction: f32| {
        ((f32::from(origin) + f32::from(size) * fraction) * scale).round() as i32
    };
    let mut point = POINT {
        x: target(bounds.origin.x, bounds.size.width, x_fraction),
        y: target(bounds.origin.y, bounds.size.height, 0.5),
    };
    // Click only while the validated coordinates resolve to this fixture HWND.
    // The app must handle the native mouse event; do not call on_click or choose_source.
    unsafe {
        if GetForegroundWindow() != parent.0
            || !ClientToScreen(parent, &mut point).as_bool()
            || SetCursorPos(point.x, point.y) == 0
        {
            return false;
        }
        let hit = WindowFromPoint(windows_sys::Win32::Foundation::POINT {
            x: point.x,
            y: point.y,
        });
        if hit.is_null() || GetAncestor(hit, GA_ROOT) != parent.0 {
            return false;
        }
        mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    }
    true
}

/// Sample the actually visible client pixels, not the decoder's native size.
fn visible_fixture_color(window: &Window, movie: &Movie, cyan: bool) -> bool {
    let Some(parent) = parent_handle(window) else { return false };
    let [_, _, width, height] = movie.bounds;
    if width <= 0 || height <= 0 {
        return false;
    }
    unsafe {
        if GetForegroundWindow() != parent.0 {
            return false;
        }
        let screen = GetDC(HWND::default());
        if screen.0.is_null() {
            return false;
        }
        let mut hits = 0;
        for (x, y) in [(2, 2), (3, 2), (2, 3), (3, 3)] {
            let mut point = POINT { x: width * x / 5, y: height * y / 5 };
            if !ClientToScreen(movie.window, &mut point).as_bool() {
                continue;
            }
            let screen_point = windows_sys::Win32::Foundation::POINT { x: point.x, y: point.y };
            let hit = WindowFromPoint(screen_point);
            if hit.is_null() || GetAncestor(hit, GA_ROOT) != parent.0 {
                continue;
            }
            let color = GetPixel(screen, point.x, point.y).0;
            let (r, g, b) = (color & 255, (color >> 8) & 255, (color >> 16) & 255);
            let green_ok = if cyan { g >= 170 } else { g <= 55 };
            if color != u32::MAX && r <= 55 && b >= 170 && green_ok {
                hits += 1;
            }
        }
        let _ = ReleaseDC(HWND::default(), screen);
        hits >= 2
    }
}

fn capture(window: &Window, name: &str) {
    let parent = parent_handle(window).expect("capture requires the fixture HWND");
    let dir = std::path::PathBuf::from(
        std::env::var_os("ANILIB_NATIVE_QUALITY_CAPTURE").expect("fixture capture directory"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("platform/windows/capture-quality-window.ps1"),
        )
        .args([
            "-WindowHandle",
            &(parent.0 as usize).to_string(),
            "-OwnerPid",
            &std::process::id().to_string(),
            "-Output",
        ])
        .arg(dir.join(name))
        .status()
        .expect("start Windows fixture capture");
    assert!(
        status.success(),
        "capture of controlled native window failed"
    );
}

fn native_size(movie: &Movie) -> Option<(i32, i32)> {
    let mut size = SIZE::default();
    unsafe { movie.player.GetNativeVideoSize(Some(&mut size), None) }.ok()?;
    Some((size.cx, size.cy))
}

/// Require successful getters; never treat Movie::refresh's cached fallback as evidence.
fn native_audio(movie: &Movie) -> Option<(f32, f32, bool)> {
    unsafe {
        Some((movie.player.GetVolume().ok()?, movie.player.GetBalance().ok()?, movie.player.GetMute().ok()?.as_bool()))
    }
}

fn native_rate(movie: &Movie) -> Option<f32> {
    unsafe { movie.player.GetRate() }.ok()
}

fn fixture_rate_matches(rate: Option<f32>) -> bool {
    rate.is_some_and(|actual| (actual - TEST_RATE).abs() < 0.01)
}

fn same_audio(reading: Option<(f32, f32, bool)>, before: Option<(f32, f32, bool)>, muted: bool) -> bool {
    if let (Some((volume, balance, actual_mute)), Some((old_volume, old_balance, _))) = (reading, before) {
        (volume - old_volume).abs() < 0.015 && (balance - old_balance).abs() < 0.01 && actual_mute == muted
    } else {
        false
    }
}

#[test]
#[ignore = "requires an interactive Windows desktop and no active user session"]
fn click_quality_in_native_gpui_window() {
    assert!(std::env::var("GPUI_DISABLE_DIRECT_COMPOSITION").is_ok_and(|v| v == "1"));
    let scratch = tempfile::tempdir().unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    let (media, sources) = runtime
        .block_on(quality_fixture::media(scratch.path()))
        .unwrap();
    let api = AnimeApi::new(Arc::new(
        ApiClient::new(
            ApiConfig {
                base_url: "http://127.0.0.1:0".into(),
                retries: 0,
                ..Default::default()
            },
            Arc::new(TokenStore::memory(None)),
        )
        .unwrap(),
    ));
    let completed = Arc::new(AtomicBool::new(false));
    let result = completed.clone();

    Application::new()
        .with_assets(crate::ui::Assets)
        .run(move |cx: &mut App| {
            HITBOXES.with(|boxes| boxes.set([None; 9]));
            crate::native_fonts::register(cx);
            let window = open_scene(
                cx,
                runtime,
                api,
                Preferences::ephemeral(),
                move |state, cx| {
                    let title = AnimeSummary {
                        id: 90,
                        slug_url: "local-quality".into(),
                        rus_name: Some("Локальный тест качества".into()),
                        ..Default::default()
                    };
                    let episode = Episode {
                        id: 90,
                        anime_id: title.id,
                        ..Default::default()
                    };
                    state.history.push(Route::Watch {
                        title: Box::new(title.clone()),
                        episode_id: episode.id,
                        start: None,
                    });
                    state.playback.autoplay = false;
                    state.playback.autoplay_next = false;
                    state.playback.generate_previews = false;
                    state.media = media;
                    state.content = Content::Watch(Box::new(WatchPage {
                        title,
                        episode,
                        episodes: vec![],
                        sources: sources.into(),
                        start: None,
                        selected: 0,
                        revision: 0,
                        stream: None,
                        error: None,
                        guest: false,
                        show_teams: false,
                        menu: None,
                        menu_sequence: 0,
                        glass: None,
                        presentation: None,
                        theater: false,
                        status: None,
                    }));
                    state.choose_source(0, cx);
                },
            )
            .unwrap();
            cx.activate(true);
            window
                .update(cx, |_, window, _| {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
                    };
                    let parent = parent_handle(window).expect("fixture HWND");
                    unsafe {
                        SetWindowPos(parent, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)
                            .unwrap();
                    }
                    window.activate_window();
                })
                .unwrap();
            let timer = cx.background_executor().clone();
            cx.spawn(async move |cx| {
                let mut phase = 0;
                let mut position = 0.0;
                let mut expected_audio = None;
                let mut diag = String::new();
                let mut settled = None::<Instant>;
                let measure_audio = std::env::var("ANILIB_NATIVE_AUDIO_METER").ok().as_deref() == Some("1");
                let mut meter_started = None::<Instant>;
                let mut meter_samples = 0;
                let mut meter_reason = "right-only signal not established";
                let mut audible = [0.0; 2];
                for _ in 0..200 {
                    timer.timer(Duration::from_millis(100)).await;
                    let passed = window
                        .update(cx, |scene, window, cx| {
                            scene.shell.update(cx, |state, _| {
                                let Content::Watch(page) = &state.content else {
                                    return false;
                                };
                                diag = format!(
                                    "phase={} quality={:?} menu={:?} error={:?}",
                                    phase,
                                    page.selected_quality(),
                                    page.menu.is_some(),
                                    page.error
                                );
                                let Some(movie) = state.movie.as_mut() else {
                                    return false;
                                };
                                movie.refresh();
                                let size = native_size(movie);
                                let audio = native_audio(movie);
                                let rate = native_rate(movie);
                                diag.push_str(&format!(
                                    " movie={size:?} at={:.3} play={} audio={audio:?} rate={rate:?}",
                                    movie.state.position, movie.state.playing
                                ));
                                match phase {
                                    0 if movie.started && size == Some((96, 54)) => {
                                        unsafe { movie.player.Play() }.expect("start cyan fixture");
                                        phase = 10;
                                    }
                                    10 if movie.state.playing
                                        && visible_fixture_color(window, movie, true) =>
                                    {
                                        capture(window, "playing-low.png");
                                        unsafe { movie.player.Pause() }.expect("pause cyan fixture");
                                        movie.seek(4.375);
                                        phase = 1;
                                    }
                                    1 if !movie.state.playing
                                        && (4.30..4.45).contains(&movie.state.position)
                                        && native_click(window, 2) =>
                                    {
                                        phase = 11;
                                    }
                                    11 if page.menu == Some(PlayerMenu::Audio)
                                        && native_click_fraction(window, 3, 0.35) =>
                                    {
                                        phase = 12;
                                    }
                                    12 if audio.is_some_and(|(volume, _, muted)| (0.30..0.40).contains(&volume) && !muted)
                                        && native_click(window, 4) =>
                                    {
                                        phase = 13;
                                    }
                                    13 if audio.is_some_and(|(_, balance, _)| balance > 0.95)
                                        && native_click(window, 5) =>
                                    {
                                        phase = 14;
                                    }
                                    14 if audio.is_some_and(|(volume, balance, muted)|
                                        (0.30..0.40).contains(&volume) && balance > 0.95 && muted)
                                        && native_click(window, 2) =>
                                    {
                                        expected_audio = audio;
                                        phase = 15;
                                    }
                                    15 if page.menu.is_none() && native_click(window, 7) => {
                                        phase = 17;
                                    }
                                    17 if page.menu == Some(PlayerMenu::Speed)
                                        && HITBOXES.with(|boxes| boxes.get()[8].is_some()) =>
                                    {
                                        capture(window, "speed-menu.png");
                                        assert!(native_click(window, 8), "native 1.5x row was not clicked");
                                        phase = 18;
                                    }
                                    18 if page.menu.is_none() && fixture_rate_matches(rate)
                                        && !movie.state.playing && native_click(window, 0) => {
                                        position = movie.state.position;
                                        phase = 2;
                                    }
                                    2 if page.menu == Some(PlayerMenu::Quality)
                                        && HITBOXES.with(|boxes| boxes.get()[1].is_some()) =>
                                    {
                                        capture(window, "menu.png");
                                        assert!(
                                            native_click(window, 1),
                                            "quality row did not receive native input"
                                        );
                                        phase = 3;
                                    }
                                    3 if page.selected_quality() == Some(90)
                                        && page.menu.is_none()
                                        && movie.started
                                        && size == Some((160, 90))
                                        && !movie.state.playing
                                        && (movie.state.position - position).abs() < 0.08 =>
                                    {
                                        settled = Some(Instant::now());
                                        phase = 4;
                                    }
                                    4 if settled.is_some_and(|start| {
                                        start.elapsed() >= Duration::from_millis(250)
                                    }) =>
                                    {
                                        assert_eq!(size, Some((160, 90)), "{diag}");
                                        assert!(
                                            !movie.state.playing
                                                && (movie.state.position - position).abs() < 0.08,
                                            "{diag}"
                                        );
                                        assert!(same_audio(audio, expected_audio, true), "{diag}");
                                        assert!(fixture_rate_matches(rate), "{diag}");
                                        capture(window, "switched.png");
                                        assert!(native_click(window, 6), "native mute button was not clicked");
                                        phase = 16;
                                    }
                                    16 if same_audio(audio, expected_audio, false) => {
                                        unsafe { movie.player.Play() }.expect("start blue fixture");
                                        phase = 5;
                                    }
                                    5 if movie.state.playing && fixture_rate_matches(rate)
                                        && movie.state.position > position + 0.08
                                        && visible_fixture_color(window, movie, false) =>
                                    {
                                        capture(window, "playing-high.png");
                                        if !measure_audio {
                                            return true;
                                        }
                                        meter_started = Some(Instant::now());
                                        phase = 19;
                                    }
                                    19 | 20 => {
                                        let elapsed = meter_started.expect("meter phase started").elapsed();
                                        let muted = phase == 20;
                                        if elapsed >= Duration::from_secs(2) {
                                            println!("ANILIB_AUDIO_SESSION_UNVERIFIED stage={} reason={meter_reason}",
                                                if muted { "muted" } else { "right-channel" });
                                            return true;
                                        }
                                        // Discard mixer data around the transition, and validate
                                        // multiple observations, not a single peak or missing data.
                                        if elapsed < Duration::from_millis(300) {
                                            return false;
                                        }
                                        match quality_session_meter::own_stereo_peaks() {
                                            Ok([left, right]) if !muted && right >= 0.003 && left <= right * 0.15 => {
                                                meter_samples += 1;
                                                audible = [left, right];
                                            }
                                            Ok([left, right]) if muted && left.max(right) <= 0.001
                                                && same_audio(audio, expected_audio, true) =>
                                            {
                                                meter_samples += 1;
                                                if meter_samples >= 3 {
                                                    println!("ANILIB_AUDIO_SESSION_PATTERN_PASS before={audible:?} muted={:?}", [left, right]);
                                                    return true;
                                                }
                                            }
                                            Ok(_) => {
                                                meter_samples = 0;
                                                meter_reason = if muted { "muted signal not established" } else { "right-only signal not established" };
                                            }
                                            Err(reason) => {
                                                meter_samples = 0;
                                                meter_reason = reason;
                                            }
                                        }
                                        if !muted && meter_samples >= 3 && native_click(window, 6) {
                                            meter_samples = 0;
                                            meter_reason = "muted signal not established";
                                            meter_started = Some(Instant::now());
                                            phase = 20;
                                        }
                                    }
                                    _ => {}
                                }
                                false
                            })
                        })
                        .unwrap();
                    if passed {
                        completed.store(true, Ordering::Release);
                        println!("ANILIB_NATIVE_QUALITY_CLICK_PASS native_colors=cyan,blue before={position:.3} {diag}");
                        break;
                    }
                }
                if !completed.load(Ordering::Acquire) {
                    eprintln!("Native quality test: {diag}");
                }
                cx.update(|app| app.quit()).unwrap();
            })
            .detach();
        });
    assert!(
        result.load(Ordering::Acquire),
        "native quality menu input did not complete"
    );
}
