//! Windows Media Foundation playback. Frames stay in the native video surface.

use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    time::{Duration, Instant},
};

use anilib_native::{auth::now_ms, catalog, library::WatchEntry};
use gpui::{
    Animation, AnimationExt as _, AnyElement, Bounds, Context, Div, KeyDownEvent, MouseButton,
    Pixels, Stateful, Task, Window, canvas, div, img, prelude::*, px, rgb, rgba,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND},
        Graphics::Gdi::{
            CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
        },
        Media::MediaFoundation::{
            IMFPMediaPlayer, IMFPMediaPlayerCallback, IMFPMediaPlayerCallback_Impl,
            MFP_EVENT_HEADER, MFP_EVENT_TYPE_MEDIAITEM_SET, MFP_EVENT_TYPE_PLAYBACK_ENDED,
            MFP_MEDIAPLAYER_STATE_PLAYING, MFP_OPTION_FREE_THREADED_CALLBACK,
            MFP_POSITIONTYPE_100NS, MFPCreateMediaPlayer,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_TOP, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
            SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD, WS_CLIPSIBLINGS,
            WS_DISABLED, WS_VISIBLE,
        },
    },
    core::{HSTRING, PCWSTR, PROPVARIANT, implement, w},
};

use super::{Content, WatchPage, WindowState, resume_position};
use crate::ui::{
    Palette, Route,
    chrome::{icon, tooltip},
    personal::time_label,
};

#[derive(Default)]
struct Events {
    ready: AtomicBool,
    ended: AtomicBool,
    error: AtomicI32,
}

#[implement(IMFPMediaPlayerCallback)]
struct Callback(Arc<Events>);

impl IMFPMediaPlayerCallback_Impl for Callback_Impl {
    fn OnMediaPlayerEvent(&self, event: *const MFP_EVENT_HEADER) {
        // The header is borrowed from Media Foundation only for this call.
        let Some(event) = (unsafe { event.as_ref() }) else {
            return;
        };
        if event.hrEvent.is_err() {
            self.0.error.store(event.hrEvent.0, Ordering::Release);
        } else if event.eEventType == MFP_EVENT_TYPE_MEDIAITEM_SET {
            self.0.ready.store(true, Ordering::Release);
        } else if event.eEventType == MFP_EVENT_TYPE_PLAYBACK_ENDED {
            self.0.ended.store(true, Ordering::Release);
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Playback {
    position: f64,
    duration: f64,
    playing: bool,
    volume: f32,
    muted: bool,
    rate: f32,
    balance: f32,
}

#[derive(Clone, Copy)]
pub(super) struct SourcePresentation {
    position: f64,
    volume: f32,
    muted: bool,
    playing: bool,
    rate: f32,
    balance: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayerMenu {
    Quality,
    Speed,
    Audio,
}

#[derive(Clone, Default)]
pub(super) struct OverlayGeometry(Rc<Cell<[Option<Bounds<Pixels>>; 2]>>);

impl OverlayGeometry {
    fn record(&self, index: usize) -> impl IntoElement {
        let geometry = self.clone();
        canvas(
            move |bounds, _, _| {
                let mut rects = geometry.0.get();
                rects[index] = Some(bounds);
                geometry.0.set(rects);
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct VideoRegion {
    clip: Option<[i32; 4]>,
    overlay: [Option<[i32; 4]>; 2],
}

pub(in crate::ui) struct Movie {
    window: HWND,
    player: IMFPMediaPlayer,
    bounds: [i32; 4],
    region: VideoRegion,
    events: Arc<Events>,
    created: Instant,
    started: bool,
    state: Playback,
    last_saved: Option<f64>,
    scrub: Option<f32>,
    poll: Option<Task<()>>,
}

impl Drop for Movie {
    fn drop(&mut self) {
        // Player, video surface and GPUI window are owned by the UI thread.
        unsafe {
            let _ = self.player.Shutdown();
            let _ = DestroyWindow(self.window);
        }
    }
}

impl Movie {
    fn set_region(&mut self, region: VideoRegion) {
        if self.region != region && apply_video_region(self.window, self.bounds, region) {
            self.region = region;
        }
    }

    fn seek(&self, time: f64) {
        let ticks = (time.clamp(0.0, self.state.duration) * 10_000_000.0).round() as i64;
        let _ = unsafe {
            self.player
                .SetPosition(&MFP_POSITIONTYPE_100NS, &PROPVARIANT::from(ticks))
        };
    }

    fn start(&mut self, source: Option<SourcePresentation>, history: Option<u32>, autoplay: bool) {
        self.started = true;
        if let Some(position) = resume_position::for_ready_source(
            source.map(|state| state.position),
            history,
            self.state.duration,
        ) {
            self.seek(position);
        }
        // Media Foundation defaults to paused; only restore playing when the
        // source snapshot (or a fresh route's preference) requests it.
        unsafe {
            let _ = self.player.UpdateVideo();
            if let Some(state) = source {
                let _ = self.player.SetVolume(state.volume);
                let _ = self.player.SetMute(state.muted);
                let _ = self.player.SetBalance(state.balance);
                let _ = self.player.SetRate(state.rate);
            }
            if source.map_or(autoplay, |state| state.playing) {
                let _ = self.player.Play();
            }
        }
    }

    fn presentation(&self) -> Option<SourcePresentation> {
        // A second switch while the newly opened source is not started yet
        // must retain the previous ready source's snapshot, not zero.
        (self.started && self.state.duration > 0.0).then_some(SourcePresentation {
            position: self.state.position,
            volume: self.state.volume,
            muted: self.state.muted,
            playing: self.state.playing,
            rate: self.state.rate,
            balance: self.state.balance,
        })
    }

    fn refresh(&mut self) {
        let duration = unsafe { self.player.GetDuration(&MFP_POSITIONTYPE_100NS) };
        let position = unsafe { self.player.GetPosition(&MFP_POSITIONTYPE_100NS) };
        let seconds = |value: windows::core::Result<PROPVARIANT>| {
            value
                .ok()
                .and_then(|value| i64::try_from(&value).ok())
                .map(|ticks| ticks.max(0) as f64 / 10_000_000.0)
        };
        let previous = self.state;
        self.state.duration = seconds(duration).unwrap_or(previous.duration);
        self.state.position = seconds(position)
            .unwrap_or(previous.position)
            .min(self.state.duration);
        self.state.playing = unsafe { self.player.GetState() }
            .is_ok_and(|state| state == MFP_MEDIAPLAYER_STATE_PLAYING);
        self.state.volume = unsafe { self.player.GetVolume() }.unwrap_or(previous.volume);
        self.state.muted = unsafe { self.player.GetMute() }
            .map(|mute| mute.as_bool())
            .unwrap_or(previous.muted);
        self.state.rate = unsafe { self.player.GetRate() }.unwrap_or(1.0);
        self.state.balance = unsafe { self.player.GetBalance() }.unwrap_or(previous.balance);
    }
}

fn apply_video_region(target: HWND, bounds: [i32; 4], region: VideoRegion) -> bool {
    // Ownership of a successfully applied region passes to the window.
    unsafe {
        let mask = if region.clip.is_none() && region.overlay.iter().all(Option::is_none) {
            Default::default()
        } else {
            let [left, top, right, bottom] = region.clip.unwrap_or([0, 0, bounds[2], bounds[3]]);
            let mask = CreateRectRgn(left, top, right, bottom);
            if mask.is_invalid() {
                return false;
            }
            for [left, top, right, bottom] in region.overlay.into_iter().flatten() {
                let cutout = CreateRoundRectRgn(left, top, right, bottom, 14, 14);
                if !cutout.is_invalid() {
                    CombineRgn(mask, mask, cutout, RGN_DIFF);
                    let _ = DeleteObject(cutout);
                }
            }
            mask
        };
        let applied = SetWindowRgn(target, mask, true) != 0;
        if !applied && !mask.is_invalid() {
            let _ = DeleteObject(mask);
        }
        applied
    }
}

fn parent_handle(window: &Window) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as _))
}

fn open_video(
    parent: HWND,
    bounds: [i32; 4],
    stream: &str,
) -> windows::core::Result<(HWND, IMFPMediaPlayer, Arc<Events>)> {
    let [x, y, width, height] = bounds;
    // The black static child is a noninteractive target for the EVR video presenter.
    let target = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_DISABLED | WS_CLIPSIBLINGS | WINDOW_STYLE(4),
            x,
            y,
            width,
            height,
            parent,
            None,
            HINSTANCE::default(),
            None,
        )?
    };
    let events = Arc::new(Events::default());
    let callback: IMFPMediaPlayerCallback = Callback(events.clone()).into();
    let mut player = None;
    let status = unsafe {
        MFPCreateMediaPlayer(
            &HSTRING::from(stream),
            false,
            MFP_OPTION_FREE_THREADED_CALLBACK,
            &callback,
            target,
            Some(&mut player),
        )
    };
    match (status, player) {
        (Ok(()), Some(player)) => Ok((target, player, events)),
        (status, _) => {
            let _ = unsafe { DestroyWindow(target) };
            Err(status
                .err()
                .unwrap_or_else(windows::core::Error::from_win32))
        }
    }
}

impl WindowState {
    pub(in crate::ui) fn set_video_visibility(&self, visible: bool) {
        if let Some(movie) = &self.movie {
            let _ = unsafe {
                ShowWindow(
                    movie.window,
                    if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
                )
            };
            if visible {
                let _ = unsafe { movie.player.UpdateVideo() };
            }
        }
    }

    pub(super) fn video_surface(
        &self,
        overlay: &OverlayGeometry,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let generation = self.generation;
        let overlay = overlay.clone();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let mask = window.content_mask().bounds;
                let obstacles = overlay.0.get();
                // HWND creation and resizing can dispatch native messages.
                window.defer(cx, move |window, cx| {
                    let _ = weak.update(cx, |state, cx| {
                        if state.generation == generation {
                            state.position_video(bounds, mask, obstacles, window, cx);
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn position_video(
        &mut self,
        bounds: Bounds<Pixels>,
        mask: Bounds<Pixels>,
        obstacles: [Option<Bounds<Pixels>>; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scale = window.scale_factor();
        let physical = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let visible = bounds.intersect(&mask);
        let overlay = obstacles.map(|rect| {
            rect.map(|rect| {
                [
                    physical(rect.left() - bounds.left()),
                    physical(rect.top() - bounds.top()),
                    physical(rect.right() - bounds.left()),
                    physical(rect.bottom() - bounds.top()),
                ]
            })
        });
        let clip = if visible == bounds {
            None
        } else {
            let left = physical(visible.origin.x - bounds.origin.x).max(0);
            let top = physical(visible.origin.y - bounds.origin.y).max(0);
            Some([
                left,
                top,
                left + physical(visible.size.width).max(0),
                top + physical(visible.size.height).max(0),
            ])
        };
        let region = VideoRegion { clip, overlay };
        let bounds = [
            physical(bounds.origin.x),
            physical(bounds.origin.y),
            physical(bounds.size.width),
            physical(bounds.size.height),
        ];
        if let Some(movie) = &mut self.movie {
            if movie.bounds != bounds {
                let [x, y, width, height] = bounds;
                if unsafe {
                    SetWindowPos(movie.window, HWND_TOP, x, y, width, height, SWP_NOACTIVATE)
                }
                .is_ok()
                {
                    movie.bounds = bounds;
                    movie.region = VideoRegion::default();
                    let _ = unsafe { movie.player.UpdateVideo() };
                }
            }
            movie.set_region(region);
            return;
        }
        let Content::Watch(page) = &mut self.content else {
            return;
        };
        let (Some(stream), Some(parent)) = (&page.stream, parent_handle(window)) else {
            return;
        };
        match open_video(parent, bounds, stream) {
            Ok((target, player, events)) => {
                let executor = cx.background_executor().clone();
                let generation = self.generation;
                let poll = cx.spawn_in(window, async move |weak, cx| {
                    loop {
                        executor.timer(Duration::from_millis(350)).await;
                        let keep = weak
                            .update_in(cx, |state, window, cx| {
                                if state.generation != generation {
                                    return false;
                                }
                                state.poll_video(window, cx)
                            })
                            .unwrap_or(false);
                        if !keep {
                            break;
                        }
                    }
                });
                self.movie = Some(Movie {
                    window: target,
                    player,
                    bounds,
                    region: VideoRegion::default(),
                    events,
                    created: Instant::now(),
                    started: false,
                    state: Playback::default(),
                    last_saved: None,
                    scrub: None,
                    poll: Some(poll),
                });
                if let Some(movie) = &mut self.movie {
                    movie.set_region(region);
                }
                if self.quick_themes {
                    self.set_video_visibility(false);
                }
            }
            Err(error) => {
                log::warn!("Could not create Media Foundation playback: {error}");
                page.error = Some("Не удалось запустить Media Foundation.");
                cx.notify();
            }
        }
    }

    fn poll_video(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Content::Watch(page) = &mut self.content else {
            return false;
        };
        let Some(movie) = &mut self.movie else {
            return false;
        };
        let ready = movie.events.ready.load(Ordering::Acquire);
        if movie.events.error.load(Ordering::Acquire) != 0
            || (!ready && movie.created.elapsed() > Duration::from_secs(30))
        {
            page.error = Some("Не удалось воспроизвести видео. Попробуйте другой источник.");
            if let Some(task) = movie.poll.take() {
                task.detach();
            }
            self.movie = None;
            cx.notify();
            return false;
        }
        if !ready {
            return true;
        }
        let previous = movie.state;
        movie.refresh();
        let starting = !movie.started;
        if starting {
            movie.start(page.presentation, page.start, self.playback.autoplay);
        }
        if movie.state.position.floor() != previous.position.floor()
            || movie.state.duration != previous.duration
            || movie.state.playing != previous.playing
            || movie.state.volume != previous.volume
            || movie.state.muted != previous.muted
            || movie.state.rate != previous.rate
        {
            cx.notify();
        }
        let playback = movie.state;
        if movie.events.ended.swap(false, Ordering::AcqRel)
            && self.playback.autoplay_next
            && let Some(next) = page
                .episodes
                .iter()
                .position(|episode| episode.id == page.episode.id)
                .and_then(|index| page.episodes.get(index + 1))
        {
            let route = Route::Watch {
                title: Box::new(page.title.clone()),
                episode_id: next.id,
                start: None,
            };
            if let Some(task) = movie.poll.take() {
                task.detach();
            }
            self.navigate(route, window, cx);
            return false;
        }
        if playback.position > 0.0
            && (movie
                .last_saved
                .is_none_or(|last| (last - playback.position).abs() >= 5.0)
                || (previous.playing && !playback.playing))
        {
            movie.last_saved = Some(playback.position);
            self.save_playback(playback, false);
        }
        if starting {
            self.capture_glass(playback.position, cx);
        }
        true
    }

    pub(in crate::ui) fn flush_video(&mut self) {
        if let Some(movie) = &mut self.movie {
            movie.refresh();
            let playback = movie.state;
            if playback.position > 0.0 {
                self.save_playback(playback, false);
            }
        }
    }

    pub(super) fn video_presentation(&mut self) -> Option<SourcePresentation> {
        let movie = self.movie.as_mut()?;
        movie.refresh();
        movie.presentation()
    }

    fn save_playback(&self, playback: Playback, mark: bool) {
        if playback.duration <= 0.0 {
            return;
        }
        let Content::Watch(page) = &self.content else {
            return;
        };
        let entry = WatchEntry {
            anime_id: page.title.id,
            slug_url: page.title.slug_url.clone(),
            title: catalog::localized(&page.title).into(),
            cover: crate::ui::posters::title_url(&page.title).map(str::to_owned),
            episode_id: page.episode.id,
            episode_number: page.episode.number.clone(),
            position: playback.position,
            duration: playback.duration,
            updated_at: now_ms(),
        };
        self.media.save(entry, mark, &self.runtime);
    }

    fn toggle_video(&self) {
        let Some(movie) = &self.movie else {
            return;
        };
        let _ = if movie.state.playing {
            unsafe { movie.player.Pause() }
        } else {
            unsafe { movie.player.Play() }
        };
    }

    pub(in crate::ui) fn video_key(&mut self, key: &str, window: &mut Window) -> bool {
        let Some(movie) = &self.movie else {
            return false;
        };
        let step = f64::from(self.playback.seek_step);
        match key {
            "space" => self.toggle_video(),
            "left" => movie.seek(movie.state.position - step),
            "right" => movie.seek(movie.state.position + step),
            "m" => self.toggle_mute(),
            "up" => self.adjust_volume(movie.state.volume + 0.05),
            "down" => self.adjust_volume(movie.state.volume - 0.05),
            "f" => window.toggle_fullscreen(),
            _ => return false,
        }
        true
    }

    fn toggle_mute(&self) {
        let Some(movie) = &self.movie else {
            return;
        };
        if let Ok(muted) = unsafe { movie.player.GetMute() } {
            let _ = unsafe { movie.player.SetMute(!muted.as_bool()) };
        }
    }

    fn adjust_volume(&self, level: f32) {
        let Some(movie) = &self.movie else {
            return;
        };
        unsafe {
            let _ = movie.player.SetVolume(level.clamp(0.0, 1.0));
            let _ = movie.player.SetMute(false);
        }
    }

    fn toggle_player_menu(&mut self, menu: PlayerMenu, cx: &mut Context<Self>) {
        let Content::Watch(page) = &mut self.content else {
            return;
        };
        if page.menu == Some(menu) {
            page.menu = None;
        } else {
            page.menu = Some(menu);
            page.menu_sequence = page.menu_sequence.wrapping_add(1);
            if let Some(movie) = &self.movie {
                self.capture_glass(movie.state.position, cx);
            }
        }
        cx.notify();
    }

    pub(in crate::ui) fn dismiss_player_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let Content::Watch(page) = &mut self.content else {
            return false;
        };
        if page.menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    fn capture_glass(&mut self, time: f64, cx: &mut Context<Self>) {
        let Content::Watch(page) = &self.content else {
            return;
        };
        let Some(stream) = page.stream.clone() else {
            return;
        };
        let generation = self.generation;
        let revision = page.revision;
        let slot = self.thumbnail_gate.clone();
        let Ok(permit) = slot.try_acquire_owned() else {
            return;
        };
        let task = self.runtime.spawn_blocking(move || {
            let _permit = permit;
            let frame = crate::ui::episode_thumbs::decode::screenshot(&stream, time).ok()?;
            let blur = frame.thumbnail(192, 108).blur(7.0);
            Some(crate::ui::posters::render_image(blur))
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Some(image)) = task.await else {
                return;
            };
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation {
                    return;
                }
                if let Content::Watch(page) = &mut state.content
                    && page.revision == revision
                {
                    page.glass = Some(image);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn player_overlay(
        &self,
        page: &WatchPage,
        p: Palette,
        fullscreen: bool,
        width: f32,
        geometry: &OverlayGeometry,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let controls = self.playback_controls(page, p, fullscreen, width, cx);
        let glass = page.glass.clone();
        let menu = page
            .menu
            .map(|kind| self.player_menu(page, kind, p, geometry, window, cx));
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("video-picture-toggle")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|s, _, _, cx| {
                        if !s.dismiss_player_menu(cx) {
                            s.toggle_video();
                        }
                    })),
            )
            .child(
                glass_panel(glass, 0x101018dc).occlude()
                    .absolute()
                    .bottom(px(12.0))
                    .left(px(14.0))
                    .right(px(14.0))
                    .child(geometry.record(0))
                    .child(controls),
            )
            .when_some(menu, |view, menu| view.child(menu))
    }

    fn player_menu(
        &self,
        page: &WatchPage,
        menu: PlayerMenu,
        p: Palette,
        geometry: &OverlayGeometry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let playback = self
            .movie
            .as_ref()
            .map_or_else(Playback::default, |movie| movie.state);
        let content = match menu {
            PlayerMenu::Quality => {
                let mut options = page
                    .sources
                    .iter()
                    .enumerate()
                    .filter(|(_, source)| {
                        page.sources.get(page.selected).is_some_and(|selected| {
                            source.player_id == selected.player_id && source.team == selected.team
                        })
                    })
                    .collect::<Vec<_>>();
                options.sort_by_key(|(_, source)| std::cmp::Reverse(source.quality.quality));
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(menu_label("Качество", p))
                    .children(options.into_iter().map(|(index, source)| {
                        let row = menu_option(
                            ("choose-quality", index),
                            format!("{}p", source.quality.quality),
                            index == page.selected,
                            p,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.dismiss_player_menu(cx);
                            s.choose_source(index, cx);
                        }));
                        #[cfg(test)]
                        let row = row.when(source.quality.quality == 90, |row| {
                            row.relative().child(quality_window_smoke::record_hitbox(1))
                        });
                        row
                    }))
            }
            PlayerMenu::Speed => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(menu_label("Скорость воспроизведения", p))
                .children(
                    [0.5_f32, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0]
                        .into_iter()
                        .enumerate()
                        .map(|(index, speed)| {
                            let row = menu_option(
                                ("choose-speed", index),
                                format!("{speed}×"),
                                (playback.rate - speed).abs() < 0.01,
                                p,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    if let Some(movie) = &mut s.movie
                                        && unsafe { movie.player.SetRate(speed) }.is_ok()
                                    {
                                        movie.state.rate = speed;
                                        s.dismiss_player_menu(cx);
                                    }
                                },
                            ));
                            #[cfg(test)]
                            let row = row.when(speed == quality_window_smoke::TEST_RATE, |row| {
                                row.relative().child(quality_window_smoke::record_hitbox(8))
                            });
                            row
                        }),
                ),
            PlayerMenu::Audio => {
                let volume = (playback.volume.clamp(0.0, 1.0) * 100.0).round() as u32;
                let balance = playback.balance;
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(menu_label("Звук", p))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child("Громкость")
                            .child(format!("{volume}%")),
                    )
                    .child({
                        let level = slider(playback.volume, p, cx, false);
                        #[cfg(test)]
                        let level = level.relative().child(quality_window_smoke::record_hitbox(3));
                        level
                    })
                    .child({
                        let mute = menu_option(
                            "mute-in-menu",
                            if playback.muted {
                                "Включить звук"
                            } else {
                                "Выключить звук"
                            }
                            .into(),
                            playback.muted,
                            p,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.toggle_mute();
                            cx.notify();
                        }));
                        #[cfg(test)]
                        let mute = mute.relative().child(quality_window_smoke::record_hitbox(5));
                        mute
                    })
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(p.muted))
                            .child("Баланс каналов"),
                    )
                    .child(
                        div().flex().gap_1().children(
                            [(-1.0_f32, "Левый"), (0.0, "Центр"), (1.0, "Правый")]
                                .into_iter()
                                .enumerate()
                                .map(|(index, (pan, label))| {
                                    let row = menu_option(
                                        ("video-balance", index),
                                        label.into(),
                                        (balance - pan).abs() < 0.01,
                                        p,
                                    )
                                    .on_click(cx.listener(
                                        move |s, _, _, cx| {
                                            if let Some(movie) = &mut s.movie
                                                && unsafe { movie.player.SetBalance(pan) }.is_ok()
                                            {
                                                movie.state.balance = pan;
                                                cx.notify();
                                            }
                                        },
                                    ));
                                    #[cfg(test)]
                                    let row = if index == 2 {
                                        row.relative().child(quality_window_smoke::record_hitbox(4))
                                    } else {
                                        row
                                    };
                                    row
                                }),
                        ),
                    )
            }
        };
        let popup = glass_panel(page.glass.clone(), 0x171722ed).occlude()
            .absolute()
            .right(px(14.0))
            .bottom(px(76.0))
            .w(px(if menu == PlayerMenu::Audio {
                258.0
            } else {
                209.0
            }))
            .child(geometry.record(1))
            .child(
                div()
                    .id("player-menu-scroll")
                    .max_h(px(245.0))
                    .overflow_y_scroll()
                    .p_3()
                    .child(content),
            );
        if self.reduce_motion || !window.is_window_active() {
            popup.into_any_element()
        } else {
            popup
                .with_animation(
                    ("player-menu", page.menu_sequence),
                    Animation::new(Duration::from_millis(190)).with_easing(gpui::ease_in_out),
                    |panel, progress| {
                        panel
                            .bottom(px(68.0 + 8.0 * progress))
                            .opacity(0.55 + 0.45 * progress)
                    },
                )
                .into_any_element()
        }
    }

    fn playback_controls(
        &self,
        page: &WatchPage,
        p: Palette,
        fullscreen: bool,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let state = self
            .movie
            .as_ref()
            .map_or_else(Playback::default, |movie| movie.state);
        let portion = (state.position / state.duration).clamp(0.0, 1.0);
        let portion = if portion.is_finite() {
            portion as f32
        } else {
            0.0
        };
        let timeline = slider(
            self.movie
                .as_ref()
                .and_then(|movie| movie.scrub)
                .unwrap_or(portion),
            p,
            cx,
            true,
        );
        let volume = slider(if state.muted { 0.0 } else { state.volume }, p, cx, false);
        let current = page
            .episodes
            .iter()
            .position(|episode| episode.id == page.episode.id);
        let adjacent = |offset: isize| {
            current
                .and_then(|index| index.checked_add_signed(offset))
                .and_then(|index| page.episodes.get(index))
                .map(|episode| episode.id)
        };
        let episode_button = |id, glyph, label, episode_id: Option<i64>| {
            control(
                id,
                glyph,
                label,
                p,
                episode_id.is_some(),
                cx,
                move |s, w, cx| {
                    if let (Some(episode_id), Content::Watch(page)) = (episode_id, &s.content) {
                        s.navigate(
                            Route::Watch {
                                title: Box::new(page.title.clone()),
                                episode_id,
                                start: None,
                            },
                            w,
                            cx,
                        );
                    }
                },
            )
        };
        let (play_glyph, play_label) = if state.playing {
            ("pause", "Пауза")
        } else {
            ("play-filled", "Воспроизвести")
        };
        let (volume_glyph, volume_label) = if state.muted {
            ("volume-muted", "Включить звук")
        } else {
            ("volume", "Выключить звук")
        };
        let (fullscreen_glyph, fullscreen_label) = if fullscreen {
            ("exit-fullscreen", "Выйти из полноэкранного режима")
        } else {
            ("enter-fullscreen", "На весь экран")
        };
        let ready = state.duration > 0.0;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .pb_1()
            .child(timeline)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pb_1()
                    .child(episode_button(
                        "video-prev",
                        "skip-back",
                        "Предыдущая серия",
                        adjacent(-1),
                    ))
                    .child(control(
                        "video-play",
                        play_glyph,
                        play_label,
                        p,
                        ready,
                        cx,
                        |s, _, _| s.toggle_video(),
                    ))
                    .child(episode_button(
                        "video-next",
                        "skip-forward",
                        "Следующая серия",
                        adjacent(1),
                    ))
                    .child({
                        let button = control(
                            "video-mute",
                            volume_glyph,
                            volume_label,
                            p,
                            ready,
                            cx,
                            |s, _, _| s.toggle_mute(),
                        );
                        #[cfg(test)]
                        let button = button.relative().child(quality_window_smoke::record_hitbox(6));
                        button
                    })
                    .when(width >= 500.0, |row| {
                        row.child(volume.w(px(60.0)).flex_none())
                    })
                    .child(div().text_size(px(12.5)).px_2().flex_none().child(format!(
                        "{} / {}",
                        time_label(state.position),
                        time_label(state.duration)
                    )))
                    .child(div().flex_1())
                    .when_some(page.selected_quality(), |controls, quality| {
                        let button = div()
                                .id("video-quality")
                                .tab_stop(true)
                                .cursor_pointer()
                                .px_2()
                                .h(px(32.0))
                                .flex()
                                .items_center()
                                .rounded_md()
                                .hover(|b| b.bg(rgb(0x303035)))
                                .active(|b| b.opacity(0.75))
                                .child(format!("{quality}p"))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.toggle_player_menu(PlayerMenu::Quality, cx);
                                }));
                        #[cfg(test)]
                        let button = button.relative().child(quality_window_smoke::record_hitbox(0));
                        controls.child(button)
                    })
                    .when(ready, |controls| {
                        let button = div()
                            .id("video-speed")
                            .tab_stop(true)
                            .cursor_pointer()
                            .px_2()
                            .h(px(32.0))
                            .flex()
                            .items_center()
                            .rounded_md()
                            .hover(|b| b.bg(rgb(0x303035)))
                            .tooltip(tooltip("Скорость воспроизведения", p))
                            .child(format!("{}×", state.rate))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.toggle_player_menu(PlayerMenu::Speed, cx)
                            }));
                        #[cfg(test)]
                        let button = button.relative().child(quality_window_smoke::record_hitbox(7));
                        controls.child(button)
                    })
                    .child({
                        let button = control(
                            "video-audio",
                            "audio",
                            "Настройки звука",
                            p,
                            ready,
                            cx,
                            |s, _, cx| s.toggle_player_menu(PlayerMenu::Audio, cx),
                        );
                        #[cfg(test)]
                        let button = button.relative().child(quality_window_smoke::record_hitbox(2));
                        button
                    })
                    .when(width >= 550.0, |row| {
                        row.child(control(
                            "video-theater",
                            "theater",
                            "Режим кинотеатра",
                            p,
                            !fullscreen,
                            cx,
                            |s, _, cx| {
                                if let Content::Watch(page) = &mut s.content {
                                    page.theater = !page.theater;
                                    cx.notify();
                                }
                            },
                        ))
                    })
                    .child(control(
                        "video-mark",
                        "moments",
                        "Сохранить момент",
                        p,
                        ready,
                        cx,
                        |s, _, _| {
                            if let Some(movie) = &s.movie {
                                s.save_playback(movie.state, true);
                            }
                        },
                    ))
                    .child(control(
                        "video-capture",
                        "camera",
                        "Сохранить кадр",
                        p,
                        ready,
                        cx,
                        |s, _, cx| {
                            let seconds = s
                                .movie
                                .as_ref()
                                .map(|movie| movie.state.position)
                                .unwrap_or(0.0);
                            s.capture_watch_frame(seconds, cx);
                        },
                    ))
                    .when(page.selected_quality().is_some(), |row| {
                        row.child(control(
                            "video-download",
                            "downloads",
                            "Скачать серию",
                            p,
                            true,
                            cx,
                            |s, _, cx| s.download_watch_source(cx),
                        ))
                    })
                    .child(control(
                        "video-fullscreen",
                        fullscreen_glyph,
                        fullscreen_label,
                        p,
                        true,
                        cx,
                        |_, w, _| w.toggle_fullscreen(),
                    )),
            )
    }
}

fn glass_panel(art: Option<Arc<gpui::RenderImage>>, tint: u32) -> Div {
    div()
        .relative()
        .rounded(px(9.0))
        .overflow_hidden()
        .bg(rgb(0x111119))
        .when_some(art, |panel, image| {
            panel.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(9.0))
                    .object_fit(gpui::ObjectFit::Fill),
            )
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(9.0))
                .bg(rgba(tint))
                .border_1()
                .border_color(rgba(0xffffff2c)),
        )
        .text_color(rgb(0xffffff))
}

fn menu_label(label: &'static str, _p: Palette) -> Div {
    div()
        .text_xs()
        .px_2()
        .pb_1()
        .text_color(rgba(0xffffff99))
        .child(label)
}

fn menu_option(
    id: impl Into<gpui::ElementId>,
    label: String,
    selected: bool,
    p: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .tab_stop(true)
        .cursor_pointer()
        .px_2()
        .py_1()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .text_sm()
        .when(selected, |option| {
            option.bg(rgba(0xffffff15)).text_color(rgb(p.accent))
        })
        .hover(|option| option.bg(rgba(0xffffff29)))
        .active(|option| option.bg(rgba(0xffffff36)))
        .child(label)
        .when(selected, |option| {
            option.child(icon("check", p.accent, 13.0))
        })
}

fn control(
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    p: Palette,
    enabled: bool,
    cx: &Context<WindowState>,
    action: impl Fn(&mut WindowState, &mut Window, &mut Context<WindowState>) + Copy + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .tab_stop(enabled)
        .when(!enabled, |button| button.opacity(0.35))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .tooltip(tooltip(label, p))
                .hover(|button| button.bg(rgb(0x303035)))
                .active(|button| button.bg(rgb(0x3b3b42)).opacity(0.85))
                .focus(|button| button.bg(rgb(0x303035)))
                .on_click(cx.listener(move |s, _, w, cx| action(s, w, cx)))
                .on_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                    if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        action(s, w, cx);
                    }
                }))
        })
        .child(icon(glyph, 0xffffff, 18.0))
}

fn slider(portion: f32, p: Palette, cx: &Context<WindowState>, seek: bool) -> Div {
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let painted = bounds.clone();
    let fraction = move |position: gpui::Point<Pixels>| {
        let bounds = bounds.get();
        let width: f32 = bounds.size.width.into();
        let x: f32 = (position.x - bounds.origin.x).into();
        (width > 0.0).then(|| (x / width).clamp(0.0, 1.0))
    };
    let position = fraction.clone();
    let drag = fraction.clone();
    let release = fraction.clone();
    let finish = move |s: &mut WindowState,
                       event: &gpui::MouseUpEvent,
                       _: &mut Window,
                       cx: &mut Context<WindowState>| {
        if seek
            && let Some(movie) = &mut s.movie
            && let Some(previous) = movie.scrub.take()
        {
            let target = release(event.position).unwrap_or(previous);
            movie.seek(f64::from(target) * movie.state.duration);
            cx.notify();
        }
    };
    let release_outside = finish.clone();
    div()
        .relative()
        .w_full()
        .h(px(15.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, event: &gpui::MouseDownEvent, _, cx| {
                if let Some(value) = position(event.position) {
                    if seek {
                        if let Some(movie) = &mut s.movie
                            && movie.state.duration > 0.0
                        {
                            movie.scrub = Some(value);
                            cx.notify();
                        }
                    } else {
                        s.adjust_volume(value);
                    }
                }
            }),
        )
        .on_mouse_move(cx.listener(move |s, event: &gpui::MouseMoveEvent, _, cx| {
            if seek
                && event.dragging()
                && let Some(movie) = &mut s.movie
                && movie.scrub.is_some()
                && let Some(value) = drag(event.position)
            {
                movie.scrub = Some(value);
                cx.notify();
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(finish))
        .on_mouse_up_out(MouseButton::Left, cx.listener(release_outside))
        .child(
            div().absolute().inset_0().child(
                canvas(move |bounds, _, _| painted.set(bounds), |_, (), _, _| {}).size_full(),
            ),
        )
        .child(
            div()
                .w_full()
                .h(px(4.0))
                .rounded_full()
                .bg(rgb(0x303035))
                .child(
                    div()
                        .w(gpui::relative(portion))
                        .h_full()
                        .rounded_full()
                        .bg(rgb(p.accent)),
                ),
        )
}

#[cfg(test)]
mod quality_window_smoke;

#[cfg(test)]
mod tests {
    use super::*;
    use anilib_native::{
        events::NullSink,
        media::{MediaManager, MediaTuning, server},
    };
    use windows::Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WS_POPUP,
        },
    };

    fn wait_for(mut predicate: impl FnMut() -> bool) {
        let start = Instant::now();
        while !predicate() {
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "Media Foundation operation timed out"
            );
            let mut message = MSG::default();
            unsafe {
                while PeekMessageW(&mut message, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop and a colorful ANILIB_SMOKE_MP4"]
    fn gpui_window_presents_video_pixels() {
        use gpui::{App, AppContext as _, Application, WindowOptions};
        use std::sync::atomic::AtomicBool;
        use windows::Win32::{
            Foundation::POINT,
            Graphics::Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC},
            UI::WindowsAndMessaging::{HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE},
        };
        assert!(
            std::env::var("GPUI_DISABLE_DIRECT_COMPOSITION").is_ok_and(|v| v == "1" || v == "true")
        );
        let file =
            std::path::PathBuf::from(std::env::var_os("ANILIB_SMOKE_MP4").expect("test MP4"));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let media = MediaManager::new(
            temp.path().join("cache"),
            temp.path().join("downloads"),
            &temp.path().join("index.json"),
            MediaTuning::default(),
            Arc::new(NullSink),
        );
        runtime.block_on(server::start(media.clone())).unwrap();
        let url = media.register_file("visible-frame", file).unwrap();

        struct Fixture;
        impl gpui::Render for Fixture {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().relative().size_full().bg(rgb(0x121212)).child(
                    div()
                        .absolute()
                        .left(px(78.0))
                        .top(px(149.0))
                        .w(px(350.0))
                        .h(px(70.0))
                        .bg(rgb(0xe23bd1)),
                )
            }
        }

        let seen = Arc::new(AtomicBool::new(false));
        let result = seen.clone();
        let frame_color = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let panel_color = frame_color.clone();
        let seen_video = Arc::new(AtomicBool::new(false));
        let has_video = seen_video.clone();
        Application::new().run(move |cx: &mut App| {
            let bounds = gpui::Bounds::centered(None, gpui::size(px(520.0), px(340.0)), cx);
            let handle = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| Fixture),
                )
                .unwrap();
            cx.activate(true);
            handle
                .update(cx, |_, window, cx| {
                    let parent = parent_handle(window).unwrap();
                    let scale = window.scale_factor();
                    let physical = move |[a, b, c, d]: [i32; 4]| {
                        [a, b, c, d].map(|part| (part as f32 * scale).round() as i32)
                    };
                    unsafe {
                        SetWindowPos(parent, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)
                            .unwrap();
                    }
                    let timer = cx.background_executor().clone();
                    window
                        .spawn(cx, async move |cx| {
                            timer.timer(Duration::from_millis(300)).await;
                            let bounds = physical([24, 24, 448, 252]);
                            let (target, player, events) =
                                open_video(parent, bounds, &url).unwrap();
                            assert!(apply_video_region(
                                target,
                                bounds,
                                VideoRegion {
                                    clip: None,
                                    overlay: [Some(physical([54, 125, 404, 195])), None],
                                }
                            ));
                            let mut started = false;
                            for _ in 0..50 {
                                timer.timer(Duration::from_millis(100)).await;
                                if events.error.load(Ordering::Acquire) != 0 {
                                    break;
                                }
                                if !started && events.ready.load(Ordering::Acquire) {
                                    unsafe {
                                        player.Play().unwrap();
                                    }
                                    started = true;
                                }
                                if !started {
                                    continue;
                                }
                                let visible = unsafe {
                                    let dc = GetDC(HWND::default());
                                    let outside = [(70, 65), (150, 80), (250, 85), (360, 100)]
                                        .into_iter()
                                        .any(|(x, y)| {
                                            let [x, y, _, _] = physical([x, y, 0, 0]);
                                            let mut pixel = POINT { x, y };
                                            if !ClientToScreen(target, &mut pixel).as_bool() {
                                                return false;
                                            }
                                            let rgb = GetPixel(dc, pixel.x, pixel.y).0;
                                            if rgb == u32::MAX {
                                                return false;
                                            }
                                            let channels =
                                                [rgb & 255, (rgb >> 8) & 255, (rgb >> 16) & 255];
                                            channels.iter().max().unwrap()
                                                - channels.iter().min().unwrap()
                                                > 45
                                        });
                                    let [x, y, _, _] = physical([160, 165, 0, 0]);
                                    let mut pixel = POINT { x, y };
                                    let overlay_color = if ClientToScreen(target, &mut pixel).as_bool() {
                                        GetPixel(dc, pixel.x, pixel.y).0
                                    } else { u32::MAX };
                                    panel_color.store(overlay_color, Ordering::Relaxed);
                                    has_video.store(outside, Ordering::Relaxed);
                                    let overlay = overlay_color == 0xd13be2;
                                    ReleaseDC(HWND::default(), dc);
                                    outside && overlay
                                };
                                if visible {
                                    seen.store(true, Ordering::Release);
                                    break;
                                }
                            }
                            unsafe {
                                let _ = player.Shutdown();
                                let _ = DestroyWindow(target);
                            }
                            let _ = cx.update(|_, cx| cx.quit());
                        })
                        .detach();
                })
                .unwrap();
        });
        assert!(
            result.load(Ordering::Acquire),
            "video pixels and the GPUI control overlay must both be visible (video={}, panel={:#08x})",
            seen_video.load(Ordering::Relaxed), frame_color.load(Ordering::Relaxed)
        );
    }

    #[test]
    fn quality_swap_keeps_fractional_position_and_paused_state() {
        use super::super::{open_source, quality_fixture};
        use anilib_native::{auth::TokenStore, net::{ApiClient, ApiConfig}};

        let temp = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (media, [low_source, high_source]) = runtime.block_on(quality_fixture::media(temp.path())).unwrap();
        // Even an accidental remote resolution cannot use a production endpoint.
        let api = anilib_native::api::AnimeApi::new(Arc::new(ApiClient::new(
            ApiConfig { base_url: "http://127.0.0.1:0".into(), retries: 0, ..Default::default() },
            Arc::new(TokenStore::memory(None)),
        ).unwrap()));
        let low = runtime.block_on(open_source(&api, &media, low_source.clone())).unwrap();
        let high = runtime.block_on(open_source(&api, &media, high_source)).unwrap();
        let mut different_player = low_source.clone();
        different_player.player_id += 1;
        assert!(runtime.block_on(open_source(&api, &media, different_player)).is_err());
        let mut different_team = low_source;
        different_team.team = String::from("other fixture team");
        assert!(runtime.block_on(open_source(&api, &media, different_team)).is_err());

        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
        let parent = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("STATIC"), PCWSTR::null(), WS_POPUP,
                0, 0, 320, 180, None, None, HINSTANCE::default(), None,
            ).unwrap()
        };
        let open = |url: &str, width: i32, height: i32| {
            let bounds = [0, 0, 320, 180];
            let (window, player, events) = open_video(parent, bounds, url).unwrap();
            let mut movie = Movie {
                window, player, bounds, region: VideoRegion::default(), events,
                created: Instant::now(), started: false, state: Playback::default(),
                last_saved: None, scrub: None, poll: None,
            };
            let mut size = windows::Win32::Foundation::SIZE::default();
            wait_for(|| {
                assert_eq!(movie.events.error.load(Ordering::Acquire), 0);
                if !movie.events.ready.load(Ordering::Acquire) { return false; }
                movie.refresh();
                movie.state.duration > 8.0
                    && unsafe { movie.player.GetNativeVideoSize(Some(&mut size), None) }.is_ok()
            });
            assert_eq!((size.cx, size.cy), (width, height));
            movie
        };
        let mut first = open(&low, 96, 54);
        first.start(None, None, false);
        first.seek(4.375);
        wait_for(|| {
            first.refresh();
            (4.30..4.45).contains(&first.state.position)
        });
        let snapshot = first.presentation().unwrap();
        assert!(!snapshot.playing);
        drop(first);

        let mut second = open(&high, 160, 90);
        assert!(second.presentation().is_none());
        second.start(Some(snapshot), Some(1), true);
        wait_for(|| {
            second.refresh();
            (second.state.position - snapshot.position).abs() < 0.08
        });
        std::thread::sleep(Duration::from_millis(250));
        second.refresh();
        assert!(!second.state.playing);
        assert!((second.state.position - snapshot.position).abs() < 0.08);
        drop(second);
        unsafe { DestroyWindow(parent).unwrap(); CoUninitialize(); }
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop and ANILIB_SMOKE_MP4 pointing to a local MP4 of at least 8 seconds"]
    fn media_foundation_plays_and_seeks_over_rust_http_media_server() {
        let file =
            std::path::PathBuf::from(std::env::var_os("ANILIB_SMOKE_MP4").expect("test MP4"));
        let temp = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let manager = MediaManager::new(
            temp.path().join("cache"),
            temp.path().join("downloads"),
            &temp.path().join("index.json"),
            MediaTuning::default(),
            Arc::new(NullSink),
        );
        runtime.block_on(server::start(manager.clone())).unwrap();
        let url = manager.register_file("playback-smoke", file).unwrap();
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        let parent = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                640,
                360,
                None,
                None,
                HINSTANCE::default(),
                None,
            )
            .unwrap()
        };
        let (target, player, events) = open_video(parent, [0, 0, 640, 360], &url).unwrap();
        let healthy = || {
            assert_eq!(
                events.error.load(Ordering::Acquire),
                0,
                "Media Foundation reported an HRESULT"
            )
        };
        wait_for(|| {
            healthy();
            events.ready.load(Ordering::Acquire)
        });
        assert_eq!(unsafe { player.GetVideoWindow().unwrap() }, target);
        let position = || {
            unsafe { player.GetPosition(&MFP_POSITIONTYPE_100NS) }
                .ok()
                .and_then(|position| i64::try_from(&position).ok())
                .unwrap_or(0)
        };
        unsafe {
            player.Play().unwrap();
        }
        wait_for(|| {
            healthy();
            position() > 5_000_000
        });
        let mut native_size = windows::Win32::Foundation::SIZE::default();
        unsafe {
            player
                .GetNativeVideoSize(Some(&mut native_size), None)
                .unwrap();
        }
        assert!(native_size.cx > 0 && native_size.cy > 0);
        unsafe {
            player.Pause().unwrap();
        }
        wait_for(|| unsafe {
            player
                .GetState()
                .is_ok_and(|state| state != MFP_MEDIAPLAYER_STATE_PLAYING)
        });
        unsafe {
            player
                .SetPosition(&MFP_POSITIONTYPE_100NS, &PROPVARIANT::from(50_000_000_i64))
                .unwrap();
        }
        wait_for(|| {
            healthy();
            (49_000_000..=51_000_000).contains(&position())
        });
        unsafe {
            player.Shutdown().unwrap();
            DestroyWindow(target).unwrap();
            DestroyWindow(parent).unwrap();
            CoUninitialize();
        }
    }
}
