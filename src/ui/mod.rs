//! Native shell, page data loading and focused keyboard dispatch.

// Preserve the original element/layout/hitbox. In a debug fixture the
// existing Element wrapper forwards every phase and records paint bounds;
// outside that fixture conversion is the ordinary original into_any().
#[cfg(all(windows, debug_assertions))]
mod settings_layout_geometry;
#[cfg(not(all(windows, debug_assertions)))]
mod settings_layout_geometry { pub(super) type Session = (); }

macro_rules! layout_measured {
    ($session:expr, $key:expr, $element:expr) => {{
        #[cfg(all(windows, debug_assertions))]
        { settings_layout_geometry::measure($session, $key, $element) }
        #[cfg(not(all(windows, debug_assertions)))]
        { $element }
    }};
}

mod ambient;
mod chrome;
mod catalog_filters;
mod downloads_page;
mod feed_filter;
mod icons;
mod pages;
mod posters;
mod routing;
mod settings_tuning;
mod tuning_steps;
mod prefs;
mod theme_presets;
mod themes;
mod title_context_menu;
mod title_page;
mod watch_page;
mod personal;
mod discussion;
mod episode_thumbs;

use std::{
    borrow::Cow,
    sync::{Arc, atomic::{AtomicU64, Ordering}},
};

use anilib_native::{
    api::{AnimeApi, models::{AnimeSummary, Constants, Page}},
    catalog::{self, CatalogOptions, CatalogRequest, Feed, Title},
    error::{AppError, AppResult},
};
use gpui::{
    Animation, AnimationExt as _, App, AppContext as _, AssetSource, Bounds, Context, Entity, FocusHandle, KeyDownEvent, Render,
    TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, div, prelude::*, px,
    rgb, size,
};
use routing::{History, Route, Section};
use prefs::Preferences;
use themes::{Palette, Theme};
use ambient::{AmbientLayer, Scene};

pub const LOGO_PATH: &str = "anilib.png";
const HALO_PATH: &str = "soft-halo.svg";
const HALO: &[u8] = include_bytes!("../../assets/soft-halo.svg");
const LOGO: &[u8] = include_bytes!("../../assets/anilib.png");

/// Compile the canonical app logo and monochrome controls into the native app.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(if path == LOGO_PATH {
            Some(Cow::Borrowed(LOGO))
        } else if path == HALO_PATH {
            Some(Cow::Borrowed(HALO))
        } else {
            icons::asset(path).map(|text| Cow::Owned(text.into_bytes()))
        })
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(if path.is_empty() {
            [LOGO_PATH, HALO_PATH].into_iter().chain(icons::NAMES.iter().copied()).map(Into::into).collect()
        } else {
            vec![]
        })
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SettingsTab {
    #[default]
    Appearance,
    Keys,
}

enum Content {
    Loading,
    Feed(Page<AnimeSummary>),
    Title(Box<Title>),
    Watch(Box<watch_page::WatchPage>),
    Personal(personal::Personal),
    Error(&'static str),
    Downloads(anilib_native::media::downloads::DownloadSnapshot),
    Static,
}

enum FilterDictionaries {
    Idle,
    Loading,
    Ready(Box<Constants>),
    Failed,
}

pub(crate) struct WindowState {
    runtime: Arc<tokio::runtime::Runtime>,
    api: AnimeApi,
    posters: posters::Posters,
    page_focus: FocusHandle,
    search_focus: FocusHandle,
    title_menu_focus: FocusHandle,
    title_menu: Option<title_context_menu::TitleContextMenu>,
    title_lists: title_page::TitleLists,
    title_download_status: Option<String>,
    title_queueing: bool,
    account: Entity<crate::signin::SignIn>,
    _account_observation: gpui::Subscription,
    history: History,
    search: String,
    theme: &'static Theme,
    reduce_motion: bool,
    playback: prefs::PlaybackPreferences,
    ambient: Entity<AmbientLayer>,
    theme_search: String,
    theme_search_focus: FocusHandle,
    quick_themes: bool,
    preferences: Preferences,
    theme_write_failed: bool,
    #[cfg(all(windows, debug_assertions))]
    settings_pair_attestation: Option<bool>,
    settings_scroll: gpui::ScrollHandle,
    page_scroll: gpui::ScrollHandle,
    wheel_target: Option<f32>,
    wheel_frame: std::time::Instant,
    catalog_sort_open: bool,
    catalog_genre_query: String,
    catalog_genre_focus: FocusHandle,
    catalog_from_focus: FocusHandle,
    catalog_to_focus: FocusHandle,
    catalog_year_draft: Option<(bool, String)>,
    generation: u64,
    home_slide: usize,
    home_hovered: bool,
    home_changed_at: std::time::Instant,
    home_details: std::collections::HashMap<i64, Option<(String, String)>>,
    home_filter: feed_filter::FeedFilter,
    recent: Vec<anilib_native::library::WatchEntry>,
    recent_covers: std::collections::HashMap<i64, Arc<gpui::RenderImage>>,
    episode_thumbs: std::collections::HashMap<i64, Arc<gpui::RenderImage>>,
    #[cfg(windows)]
    thumbnail_gate: Arc<tokio::sync::Semaphore>,
    discussion: discussion::Discussion,
    latest: Arc<AtomicU64>,
    slots: Arc<tokio::sync::Semaphore>,
    content: Content,
    filter_dictionaries: FilterDictionaries,
    media: watch_page::Media,
    #[cfg(windows)]
    movie: Option<watch_page::Movie>,
}

#[cfg(any(test, all(windows, debug_assertions)))]
#[derive(Clone, Copy)]
struct SettingsPairState<'a> {
    theme: &'a str,
    reduced: bool,
    connections: u8,
    cache: u32,
    seek: u32,
    guest: bool,
    top: bool,
    route: bool,
    clean_ui: bool,
}

#[cfg(any(test, all(windows, debug_assertions)))]
impl SettingsPairState<'_> {
    fn matches(self) -> bool {
        self.theme == "warm" && self.reduced && self.connections == 3
            && self.cache == 17 && self.seek == 13 && self.guest && self.top
            && self.route && self.clean_ui
    }
}

#[cfg(test)]
#[test]
fn settings_pair_requires_actual_loaded_render_state() {
    let ready = SettingsPairState { theme: "warm", reduced: true, connections: 3,
        cache: 17, seek: 13, guest: true, top: true, route: true, clean_ui: true };
    assert!(ready.matches());
    for wrong in [
        SettingsPairState { theme: "aurora", ..ready },
        SettingsPairState { reduced: false, ..ready },
        SettingsPairState { connections: 8, ..ready },
        SettingsPairState { cache: 10, ..ready },
        SettingsPairState { seek: 10, ..ready },
        SettingsPairState { guest: false, ..ready },
        SettingsPairState { top: false, ..ready },
        SettingsPairState { route: false, ..ready },
        SettingsPairState { clean_ui: false, ..ready },
    ] {
        assert!(!wrong.matches());
    }
}

/// Fit the Tauri-sized default to a small display before the platform centers it.
/// A reserved margin leaves the title bar and system panel reachable after decorations.
fn fit_window_size(display: Option<(f32, f32)>) -> (f32, f32) {
    let Some((width, height)) = display else {
        return (1360.0, 860.0);
    };
    ((width - 48.0).clamp(320.0, 1360.0), (height - 64.0).clamp(240.0, 860.0))
}

#[cfg(test)]
#[test]
fn opening_size_keeps_all_window_buttons_on_small_displays() {
    assert_eq!(fit_window_size(None), (1360.0, 860.0));
    assert_eq!(fit_window_size(Some((1920.0, 1080.0))), (1360.0, 860.0));
    assert_eq!(fit_window_size(Some((1024.0, 768.0))), (976.0, 704.0));
    assert_eq!(fit_window_size(Some((800.0, 600.0))), (752.0, 536.0));
}

pub(crate) fn open(
    cx: &mut App,
    runtime: Arc<tokio::runtime::Runtime>,
    api: AnimeApi,
) {
    let display = cx.primary_display().map(|display| {
        let size = display.bounds().size;
        (f32::from(size.width), f32::from(size.height))
    });
    let (width, height) = fit_window_size(display);
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    let preferences = Preferences::for_current_user();
    let appearance = preferences.load();
    let account = cx.new(|_| crate::signin::SignIn::new(api.clone(), runtime.clone()));
    if let Err(error) = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("AniLib · GPUI".into()),
                appears_transparent: cfg!(target_os = "windows"),
                ..Default::default()
            }),
            window_decorations: Some(WindowDecorations::Client),
            window_min_size: Some(size(px(width.min(960.0)), px(height.min(600.0)))),
            app_id: Some("ru.anilib.native".into()),
            ..Default::default()
        },
        move |window, cx| {
            let background = cx.new(|cx| AmbientLayer::new(appearance.theme, appearance.reduce_motion, window, cx));
            let shell = cx.new(|cx| {
                let page_focus = cx.focus_handle();
                page_focus.focus(window);
                let account_observation = cx.observe(&account, |_: &mut WindowState, _, cx| cx.notify());
                let mut state = WindowState {
                    runtime, api, posters: posters::Posters::new(), page_focus, account,
                    _account_observation: account_observation,
                    search_focus: cx.focus_handle().tab_stop(true),
                    title_menu_focus: cx.focus_handle(),
                    title_menu: None,
                    title_lists: title_page::TitleLists::Closed,
                    title_download_status: None,
                    title_queueing: false,
                    history: History::default(),
                    search: String::new(),
                    theme: appearance.theme,
                    reduce_motion: appearance.reduce_motion,
                    playback: appearance.playback,
                    ambient: background.clone(),
                    theme_search: String::new(),
                    theme_search_focus: cx.focus_handle().tab_stop(true),
                    quick_themes: false,
                    preferences,
                    theme_write_failed: false,
                    #[cfg(all(windows, debug_assertions))]
                    settings_pair_attestation: None,
                    settings_scroll: gpui::ScrollHandle::new(),
                    page_scroll: gpui::ScrollHandle::new(),
                    wheel_target: None,
                    wheel_frame: std::time::Instant::now(),
                    catalog_sort_open: false,
                    catalog_genre_query: String::new(),
                    catalog_genre_focus: cx.focus_handle().tab_stop(true),
                    catalog_from_focus: cx.focus_handle().tab_stop(true),
                    catalog_to_focus: cx.focus_handle().tab_stop(true),
                    catalog_year_draft: None,
                    generation: 0, home_slide: 0, home_hovered: false, home_changed_at: std::time::Instant::now(),
                    home_details: Default::default(),
                    home_filter: feed_filter::FeedFilter::All,
                    recent: Vec::new(),
                    recent_covers: Default::default(),
                    episode_thumbs: Default::default(),
                    #[cfg(windows)]
                    thumbnail_gate: Arc::new(tokio::sync::Semaphore::new(1)),
                    discussion: Default::default(),
                    latest: Arc::new(AtomicU64::new(0)),
                    slots: Arc::new(tokio::sync::Semaphore::new(2)),
                    content: Content::Loading,
                    filter_dictionaries: FilterDictionaries::Idle,
                    media: watch_page::Media::new(appearance.playback),
                    #[cfg(windows)]
                    movie: None,
                };
                state.load_route(cx);
                state.start_home_carousel(window, cx);
                state
            });
            cx.new(|_| Scene { background, shell })
        },
    ) {
        eprintln!("Could not open AniLib: {error}");
        cx.quit();
    } else {
        cx.activate(true);
    }
}

impl WindowState {
    // Debug Windows fixture receives fixed assertions only, never account
    // names, URLs, credentials or arbitrary preferences. Observe actual
    // loaded state at Settings render; do not alter it or request redraws.
    #[cfg(all(windows, debug_assertions))]
    fn trace_settings_pair(&mut self, cx: &Context<Self>) {
        if std::env::var_os("ANILIB_SETTINGS_PAIR_CAPTURE").as_deref()
            != Some(std::ffi::OsStr::new("1")) {
            return;
        }
        let offset = self.settings_scroll.offset();
        let ready = SettingsPairState {
            theme: self.theme.id,
            reduced: self.reduce_motion,
            connections: self.playback.stream_connections,
            cache: self.playback.video_cache_gb,
            seek: self.playback.seek_step,
            guest: self.account.read(cx).capture_is_guest(),
            top: f32::from(offset.x) == 0.0 && f32::from(offset.y) == 0.0,
            route: matches!(self.history.current(), Route::Static(Section::Settings))
                && matches!(self.content, Content::Static),
            clean_ui: !self.quick_themes && self.title_menu.is_none()
                && self.theme_search.is_empty() && !self.theme_write_failed,
        }.matches();
        match (self.settings_pair_attestation, ready) {
            (None, true) => {
                self.settings_pair_attestation = Some(true);
                eprintln!("AniLib settings pair: loaded guest settings ready");
            }
            (Some(true), false) => {
                self.settings_pair_attestation = Some(false);
                eprintln!("AniLib settings pair: invalidated");
            }
            _ => {}
        }
    }

    fn palette(&self) -> Palette {
        self.theme.palette()
    }

    fn select_theme(&mut self, theme: &'static Theme, cx: &mut Context<Self>) {
        if self.theme.id == theme.id && !self.theme_write_failed { return; }
        self.theme = theme;
        self.apply_appearance(cx);
    }

    fn select_random_theme(&mut self, cx: &mut Context<Self>) {
        self.select_theme(themes::random_other(self.theme.id), cx);
    }

    fn toggle_reduce_motion(&mut self, cx: &mut Context<Self>) {
        self.reduce_motion = !self.reduce_motion;
        self.apply_appearance(cx);
    }

    fn apply_appearance(&mut self, cx: &mut Context<Self>) {
        let (theme, reduce_motion) = (self.theme, self.reduce_motion);
        self.ambient.update(cx, |layer, cx| layer.configure(theme, reduce_motion, cx));
        self.save_preferences(cx);
    }

    fn save_preferences(&mut self, cx: &mut Context<Self>) {
        self.theme_write_failed = false;
        cx.notify();

        let (theme, reduce_motion, playback) = (self.theme, self.reduce_motion, self.playback);
        self.media.apply_preferences(playback);
        if !self.preferences.available() { return; }
        let preferences = self.preferences.clone();
        let ticket = preferences.new_write();
        let worker = self.runtime.spawn_blocking(move || preferences.save_if_current(ticket, theme, reduce_motion, playback));
        cx.spawn(async move |weak, cx| {
            let failed = !matches!(worker.await, Ok(Ok(())));
            let _ = weak.update(cx, |state, cx| {
                if state.preferences.is_current(ticket) {
                    state.theme_write_failed = failed;
                    cx.notify();
                }
            });
        }).detach();
    }

    fn edit_theme_search(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.theme_search_focus.is_focused(window) { return; }
        let key = &event.keystroke;
        // X11 may deliver Tab as text; allow the shell to move keyboard focus.
        if key.key == "tab" { return; }
        if (key.modifiers.control || key.modifiers.platform) && key.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.append_theme_search(&text);
            }
        } else if key.modifiers.alt || key.modifiers.control || key.modifiers.platform {
            return;
        } else {
            match key.key.as_str() {
                "backspace" => { self.theme_search.pop(); }
                "escape" if self.quick_themes => {
                    self.toggle_theme_picker(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "escape" => { self.theme_search.clear(); self.page_focus.focus(window); }
                _ => {
                    let Some(text) = key.key_char.as_deref() else { return; };
                    self.append_theme_search(text);
                }
            }
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn append_theme_search(&mut self, text: &str) {
        let remaining = 80usize.saturating_sub(self.theme_search.chars().count());
        self.theme_search.extend(text.chars().filter(|c| !c.is_control()).take(remaining));
    }

    fn open_settings(&mut self, tab: SettingsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Route::section(Section::Settings), window, cx);
        match tab {
            SettingsTab::Appearance => self.settings_scroll.set_offset(gpui::point(px(0.0), px(0.0))),
            SettingsTab::Keys => self.settings_scroll.scroll_to_top_of_item(8),
        }
        cx.notify();
    }

    fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(route, Route::Catalog(_)) {
            self.catalog_sort_open = false;
            self.catalog_genre_query.clear();
            self.catalog_year_draft = None;
        }
        if self.history.push(route) {
            self.page_focus.focus(window);
            self.load_route(cx);
        }
    }

    fn history_go(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let changed = if forward { self.history.forward() } else { self.history.back() };
        if changed {
            self.page_focus.focus(window);
            self.load_route(cx);
        }
    }

    fn load_filter_dictionaries(&mut self, cx: &mut Context<Self>) {
        if matches!(self.filter_dictionaries, FilterDictionaries::Loading | FilterDictionaries::Ready(_)) { return; }
        self.filter_dictionaries = FilterDictionaries::Loading;
        let api = self.api.clone();
        let task = self.runtime.spawn(async move { api.constants().await });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |state, cx| {
                state.filter_dictionaries = match result {
                    Ok(Ok(values)) => FilterDictionaries::Ready(Box::new(values)),
                    _ => FilterDictionaries::Failed,
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn update_catalog_options(
        &mut self, update: impl FnOnce(&mut CatalogOptions), _window: &mut Window, cx: &mut Context<Self>,
    ) {
        let Route::Catalog(request) = self.history.current().clone() else { return; };
        let mut options = request.options.clone();
        update(&mut options);
        if self.history.push(Route::Catalog(request.with_options(options))) {
            self.load_route(cx);
        }
    }

    fn load_route(&mut self, cx: &mut Context<Self>) {
        self.wheel_target = None;
        if !matches!(self.history.current(), Route::Catalog(_)) {
            self.page_scroll = gpui::ScrollHandle::new();
        }
        self.home_hovered = false;
        self.home_changed_at = std::time::Instant::now();
        self.title_menu = None;
        self.title_lists = title_page::TitleLists::Closed;
        self.discussion = Default::default();
        self.episode_thumbs.clear();
        self.title_download_status = None;
        self.title_queueing = false;
        self.quick_themes = false;
        #[cfg(windows)]
        { self.flush_video(); self.movie = None; }
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.latest.store(generation, Ordering::Relaxed);
        let route = self.history.current().clone();
        if route.active() == Some(Section::Latest) { self.load_recent(generation, cx); }
        self.search = match &route {
            Route::Feed { query, .. } => query.clone(),
            Route::Catalog(request) => request.query.clone(),
            _ => String::new(),
        };
        if matches!(route, Route::Catalog(_)) && matches!(self.filter_dictionaries, FilterDictionaries::Idle) {
            self.load_filter_dictionaries(cx);
        }
        if matches!(route, Route::Static(Section::Downloads)) {
            self.load_downloads(generation, cx);
            return;
        }
        if let Route::Static(section @ (Section::Lists | Section::Stats | Section::Moments | Section::Clips)) = route {
            self.load_personal(section, generation, cx);
            return;
        }
        if matches!(route, Route::Static(_)) {
            self.content = Content::Static;
            #[cfg(all(windows, debug_assertions))]
            if matches!(route, Route::Static(Section::Settings))
                && std::env::var_os("ANILIB_SETTINGS_CAPTURE_ROUTE").as_deref()
                    == Some(std::ffi::OsStr::new("1"))
            {
                eprintln!("AniLib capture route: settings");
                eprintln!("AniLib capture theme: {}", self.theme.id);
            }
            cx.notify();
            return;
        }
        self.content = Content::Loading;
        cx.notify();

        let (slots, latest, api) = (self.slots.clone(), self.latest.clone(), self.api.clone());
        let playback_api = self.account.read(cx).api().cloned();
        let preferred_quality = self.playback.quality;
        let media = self.media.clone();
        let task = self.runtime.spawn(async move {
            let _permit = slots.acquire().await.map_err(|_| AppError::Cancelled)?;
            if latest.load(Ordering::Relaxed) != generation {
                return Err(AppError::Cancelled);
            }
            // Do not abort an already active request, so its cache guard settles normally.
            match route {
                Route::Feed { section, page, query } => {
                    let feed = if section == Section::Latest { Feed::Latest } else { Feed::Catalog };
                    catalog::load(&api, feed, page, &query).await.map(Content::Feed)
                }
                Route::Catalog(request) => catalog::load_catalog(&api, &request).await.map(Content::Feed),
                Route::Details(summary) => catalog::title(&api, &summary).await
                    .map(|title| Content::Title(Box::new(title))),
                Route::Watch { title, episode_id, start } => watch_page::WatchPage::load(&api, playback_api.as_ref(), &media, *title, episode_id, start, preferred_quality)
                    .await.map(|page| Content::Watch(Box::new(page))),
                Route::Offline { id, request } => watch_page::WatchPage::offline(&media, &id, *request)
                    .await.map(|page| Content::Watch(Box::new(page))),
                Route::Static(_) => Ok(Content::Static),
            }
        });
        cx.spawn(async move |weak, cx| {
            let result: Result<AppResult<Content>, _> = task.await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation {
                    return;
                }
                state.content = match result {
                    Ok(Ok(Content::Feed(page))) => {
                        state.history.remember_catalog_seed(page.seed.as_deref());
                        state.home_slide = 0;
                        state.schedule_posters(&page.items, None, generation, cx);
                        Content::Feed(page)
                    }
                    Ok(Ok(Content::Title(mut title))) => {
                        if let Ok(episodes) = &mut title.episodes {
                            title_page::sort_episodes(episodes);
                            state.load_episode_thumbs(episodes.iter().map(|episode| episode.id), cx);
                        }
                        state.schedule_posters(std::slice::from_ref(&title.detail.base),
                            title.detail.background.as_ref().map(|background| background.url.as_str()),
                            generation, cx);
                        Content::Title(title)
                    }
                    Ok(Ok(content)) => content,
                    Ok(Err(error)) => Content::Error(match error.kind() {
                        "blocked" => "Сервис отказал в запросе. Попробуйте позднее.",
                        "auth" => "Запись недоступна в гостевом режиме.",
                        "parse" => "Ответ сервиса имеет неожиданный формат.",
                        _ => "Не удалось загрузить данные. Проверьте подключение.",
                    }),
                    Err(_) => Content::Error("Не удалось завершить загрузку."),
                };
                if matches!(state.content, Content::Watch(_)) {
                    if let Content::Watch(page) = &state.content {
                        let ids = page.episode_ids();
                        state.load_episode_thumbs(ids.into_iter(), cx);
                    }
                    state.choose_source(0, cx);
                }
                if state.history.current().active() == Some(Section::Latest) {
                    state.load_home_slide_details(cx);
                }
                cx.notify();
            });
        }).detach();
    }

    fn turn_page(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        match self.history.current().clone() {
            Route::Feed { section, page, query } => self.navigate(Route::Feed {
                section, page: page.saturating_add_signed(delta).max(1), query,
            }, window, cx),
            Route::Catalog(mut request) => {
                request.page = request.page.saturating_add_signed(delta).max(1);
                self.navigate(Route::Catalog(request), window, cx);
            }
            _ => {}
        }
    }

    fn submit_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = match self.history.current() {
            Route::Catalog(active) => active.clone(),
            _ => CatalogRequest::default(),
        };
        let route = Route::Catalog(request.with_query(&self.search));
        if *self.history.current() == route {
            self.page_focus.focus(window);
            self.load_route(cx);
        } else {
            self.navigate(route, window, cx);
        }
    }

    fn edit_search(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search_focus.is_focused(window) { return; }
        let key = &event.keystroke;
        // X11 may deliver Tab as text; allow the shell to move keyboard focus.
        if key.key == "tab" { return; }
        if (key.modifiers.control || key.modifiers.platform) && key.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.insert_search(&text);
                cx.notify();
            }
            cx.stop_propagation();
        } else if !key.modifiers.alt && !key.modifiers.control && !key.modifiers.platform {
            match key.key.as_str() {
                "enter" => self.submit_search(window, cx),
                "escape" => { self.page_focus.focus(window); cx.notify(); }
                "backspace" => { self.search.pop(); cx.notify(); }
                _ => {
                    let Some(text) = key.key_char.as_deref() else { return; };
                    self.insert_search(text);
                    cx.notify();
                }
            }
            cx.stop_propagation();
        }
    }

    fn insert_search(&mut self, text: &str) {
        let remaining = 128usize.saturating_sub(self.search.chars().count());
        self.search.extend(text.chars().filter(|c| !c.is_control()).take(remaining));
    }

    fn keyboard(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        #[cfg(windows)]
        if key.key == "escape" && self.dismiss_player_menu(cx) {
            cx.stop_propagation();
            return;
        }
        if key.key == "escape" && self.quick_themes {
            self.toggle_theme_picker(window, cx);
            cx.stop_propagation();
            return;
        }
        if key.key == "escape" && window.is_fullscreen() && matches!(self.history.current(), Route::Watch { .. } | Route::Offline { .. }) {
            window.toggle_fullscreen();
            cx.stop_propagation();
            return;
        }
        if key.key == "tab" && !key.modifiers.alt && !key.modifiers.control && !key.modifiers.platform {
            if key.modifiers.shift { window.focus_prev(); } else { window.focus_next(); }
            cx.stop_propagation();
            return;
        }
        match themes::random_theme_key(&key.key, key.modifiers.control, key.modifiers.shift,
            key.modifiers.alt, key.modifiers.platform, event.is_held) {
            themes::RandomThemeKey::Select => {
                self.select_random_theme(cx);
                cx.stop_propagation();
                return;
            }
            themes::RandomThemeKey::Consume => { cx.stop_propagation(); return; }
            themes::RandomThemeKey::Ignore => {}
        }
        if self.history.current().active() == Some(Section::Account) { return; }
        if key.key == "f1" {
            self.open_settings(SettingsTab::Keys, window, cx);
        } else if matches!(key.key.as_str(), "k" | "l") && (key.modifiers.control || key.modifiers.platform) {
            self.search_focus.focus(window);
        } else if self.search_focus.is_focused(window) {
            return;
        } else if key.modifiers.alt && matches!(key.key.as_str(), "left" | "right") {
            self.history_go(key.key == "right", window, cx);
        } else if cfg!(windows) && !key.modifiers.alt && !key.modifiers.control && !key.modifiers.platform {
            #[cfg(windows)]
            if self.video_key(&key.key, window) {
                cx.stop_propagation();
            }
            return;
        } else {
            return;
        }
        cx.stop_propagation();
    }
}

impl Render for WindowState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ease_page_scroll(window);
        let p = self.palette();
        let fullscreen = window.is_fullscreen() && matches!(self.history.current(), Route::Watch { .. } | Route::Offline { .. });
        #[cfg(all(windows, debug_assertions))]
        self.trace_settings_pair(cx);
        #[cfg(all(windows, debug_assertions))]
        let layout = settings_layout_geometry::begin(
            self.settings_pair_attestation == Some(true),
            (matches!(self.history.current(), Route::Static(Section::Settings))
                && matches!(self.content, Content::Static)
                && !self.quick_themes && self.title_menu.is_none())
                .then(|| self.theme_search.eq_ignore_ascii_case("aurora")),
            &self.settings_scroll);
        #[cfg(not(all(windows, debug_assertions)))]
        let layout = ();
        let page = self.page(window, cx, &layout);
        let page = if !self.reduce_motion && window.is_window_active() && !matches!(self.content, Content::Loading) {
            page.with_animation(("page-arrival", self.generation as usize),
                Animation::new(std::time::Duration::from_millis(160)).with_easing(gpui::ease_in_out),
                |view, progress| view.opacity(0.86 + 0.14 * progress)).into_any_element()
        } else {
            layout_measured!(&layout, Some("page"), page).into_any_element()
        };
        div().relative().size_full().flex().flex_col()
            .text_color(rgb(p.text)).text_size(px(14.0))
            .font_family(crate::native_fonts::family(cx))
            .track_focus(&self.page_focus)
            .on_key_down(cx.listener(Self::keyboard))
            .when(!fullscreen, |root| root.children(std::iter::once(self.titlebar(window, cx))))
            .children(std::iter::once(layout_measured!(&layout, Some("complete"),
                div().flex().flex_1().min_h_0()
                    .when(!fullscreen, |root| root.children(std::iter::once(
                        layout_measured!(&layout, Some("rail"), self.rail(cx, &layout)))))
                    .child(page))))
            .when(self.quick_themes, |root| root.child(self.quick_theme_picker(window, cx)))
            .when_some(self.title_menu_overlay(window, cx), |d, menu| d.child(menu))
    }
}
