//! Native page views. Unsupported product sections are explicitly labeled.

use anilib_native::catalog;
use gpui::{Animation, AnimationExt as _, AnyElement, Context, Div, Stateful, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb};

use super::{
    Content, Palette, WindowState, settings_layout_geometry,
    themes::{self, Theme},
    feed_filter::FeedFilter,
    chrome::{icon, text_button},
    routing::{Route, Section},
    title_context_menu::{card_activation, right_click, title_card},
};

fn heading(title: &'static str, subtitle: &'static str, p: Palette) -> Div {
    div().flex().flex_col().gap_1().mb(px(16.0))
        .child(div().text_size(px(21.0)).font_weight(gpui::FontWeight::BOLD).child(title))
        .child(div().text_sm().text_color(rgb(p.muted)).child(subtitle))
}

fn preference_switch(
    id: &'static str, enabled: bool, p: Palette, cx: &Context<WindowState>,
    change: impl Fn(&mut WindowState) + Copy + 'static,
) -> AnyElement {
    let update = move |s: &mut WindowState, cx: &mut Context<WindowState>| {
        change(s);
        s.save_preferences(cx);
    };
    div().id(id).tab_stop(true).cursor_pointer().w(px(42.0)).h(px(24.0)).rounded_full()
        .flex().items_center().px_1().bg(rgb(if enabled { p.accent } else { p.control }))
        .when(enabled, |track| track.justify_end())
        .hover(|track| track.opacity(0.86)).active(|track| track.opacity(0.72))
        .child(div().size(px(16.0)).rounded_full().bg(rgb(if enabled { p.background } else { p.muted })))
        .on_click(cx.listener(move |s, _, _, cx| update(s, cx)))
        .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, _, cx| {
            if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
                update(s, cx);
            }
        })).into_any_element()
}

fn panel(_p: Palette) -> Div {
    div().flex().flex_col().gap_3().rounded(px(14.0)).p_4()
        .bg(gpui::rgba(0xffffff09)).border_1().border_color(gpui::rgba(0xffffff14))
}

fn message(title: &'static str, description: &'static str, p: Palette) -> Div {
    panel(p)
        .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
        .child(div().text_sm().text_color(rgb(p.muted)).child(description))
}

/// Match the Tauri grid's 142px minimum card track and 14px column gap.
fn poster_width(available: f32) -> f32 {
    let columns = ((available + 14.0) / 156.0).floor().max(1.0);
    ((available + 14.0) / columns - 14.0).floor().max(142.0)
}

// Tauri's WebView page reserves a 10px scrollbar in addition to the 8/24px
// insets, even where we keep GPUI's independent scroll viewport. The Settings
// grid uses minmax(150px, 1fr), 10px gaps and 16px panel padding + 1px border.
const SETTINGS_SCROLLBAR_GUTTER: f32 = 10.0;
const SETTINGS_LEFT_INSET: f32 = 8.0;
const SETTINGS_RIGHT_INSET: f32 = 24.0;
const SETTINGS_MAX_WIDTH: f32 = 1100.0;
const SETTINGS_GRID_MIN_TRACK: f32 = 150.0;
const SETTINGS_GRID_GAP: f32 = 10.0;
// Native Tauri's default text input measured 194 logical pixels at 96 DPI.
// This is Settings-only; the quick theme picker still fills its wider panel.
const SETTINGS_THEME_FILTER_WIDTH: f32 = 194.0;

fn settings_theme_tile_width(viewport: f32) -> f32 {
    let content = (viewport - 58.0 - SETTINGS_LEFT_INSET - SETTINGS_RIGHT_INSET
        - SETTINGS_SCROLLBAR_GUTTER).clamp(0.0, SETTINGS_MAX_WIDTH);
    let grid = (content - 2.0 * 17.0).max(0.0);
    let columns = ((grid + SETTINGS_GRID_GAP) / (SETTINGS_GRID_MIN_TRACK + SETTINGS_GRID_GAP))
        .floor().max(1.0);
    let track = (grid - SETTINGS_GRID_GAP * (columns - 1.0)) / columns;
    // Quantize down by a CSS layout subpixel rather than a whole pixel;
    // never wrap the last card because tracks rounded upward.
    ((track * 64.0).floor() / 64.0).min(grid)
}

#[cfg(test)]
#[test]
fn settings_pair_theme_tracks_reserve_scrollbar_and_fit_widths() {
    assert_eq!(settings_theme_tile_width(976.0), 160.390625);
    assert_eq!(settings_theme_tile_width(1360.0), 169.328125);
    assert_eq!(settings_theme_tile_width(250.0), 116.0);
    assert_eq!(settings_theme_tile_width(125.0), 0.0);
}

fn badge_surface() -> Div {
    div().flex().items_center().h(px(19.0)).gap_1().px(px(6.0)).rounded(px(5.0))
        .border_1().border_color(gpui::rgba(0xffffff1a)).bg(gpui::rgba(0x1010128c))
        .text_size(px(10.5)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(0xffffff))
}

fn poster_badge(text: String) -> Div { badge_surface().child(text) }

fn release_year(label: &str) -> Option<&str> {
    label.as_bytes().windows(4).position(|bytes| bytes.iter().all(u8::is_ascii_digit))
        .and_then(|index| label.get(index..index + 4))
}

#[cfg(test)]
#[test]
fn grid_tracks_leave_room_for_gaps_and_fit_a_small_window() {
    assert_eq!(poster_width(142.0), 142.0);
    assert_eq!(poster_width(300.0), 143.0);
    assert_eq!(poster_width(980.0), 151.0);
    assert_eq!(release_year("Весна 2026"), Some("2026"));
}

impl WindowState {
    fn page_wheel(&mut self, event: &gpui::ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let gpui::ScrollDelta::Lines(lines) = event.delta else { self.wheel_target = None; return; };
        if self.reduce_motion || !self.playback.smooth_scroll || lines.y == 0.0 { self.wheel_target = None; return; }
        let extent: f32 = self.page_scroll.max_offset().height.into();
        if extent <= 0.0 { return; }
        let current: f32 = self.page_scroll.offset().y.into();
        let start = self.wheel_target.unwrap_or(current);
        self.wheel_target = Some((start + lines.y * 38.0).clamp(-extent, 0.0));
        self.wheel_frame = std::time::Instant::now();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn ease_page_scroll(&mut self, window: &Window) {
        let Some(target) = self.wheel_target else { return; };
        let offset = self.page_scroll.offset();
        let position: f32 = offset.y.into();
        let total: f32 = self.page_scroll.max_offset().height.into();
        let target = target.clamp(-total, 0.0);
        let now = std::time::Instant::now();
        let elapsed = now.saturating_duration_since(self.wheel_frame).as_secs_f32();
        self.wheel_frame = now;
        if self.reduce_motion || (target - position).abs() < 0.7 {
            self.page_scroll.set_offset(gpui::point(offset.x, px(target)));
            self.wheel_target = None;
        } else {
            let ease = 1.0 - (-elapsed * 23.0).exp();
            self.page_scroll.set_offset(gpui::point(offset.x, px(position + (target - position) * ease)));
            window.request_animation_frame();
        }
    }

    pub(super) fn start_home_carousel(&self, window: &Window, cx: &Context<Self>) {
        use std::time::Duration;
        let clock = cx.background_executor().clone();
        cx.spawn_in(window, async move |weak, cx| loop {
            clock.timer(Duration::from_secs(2)).await;
            if weak.update_in(cx, |state, window, cx| {
                if state.reduce_motion || !state.playback.home_carousel || state.home_hovered || state.quick_themes || state.title_menu.is_some()
                    || !window.is_window_active() || state.home_changed_at.elapsed() < Duration::from_secs(7)
                    || !matches!(state.history.current(), Route::Feed { section: Section::Latest, page: 1, .. })
                { return; }
                if let Content::Feed(page) = &state.content {
                    let count = page.items.len().min(7);
                    if count > 1 {
                        state.select_home_slide((state.home_slide + 1) % count, cx);
                    }
                }
            }).is_err() { break; }
        }).detach();
    }

    fn select_home_slide(&mut self, index: usize, cx: &mut Context<Self>) {
        self.home_slide = index;
        self.home_changed_at = std::time::Instant::now();
        self.load_home_slide_details(cx);
        cx.notify();
    }

    pub(super) fn load_home_slide_details(&mut self, cx: &mut Context<Self>) {
        let Content::Feed(feed) = &self.content else { return; };
        let Some(item) = feed.items.get(self.home_slide) else { return; };
        let id = item.id;
        if id <= 0 || self.home_details.contains_key(&id) { return; }
        if self.home_details.len() >= 48 { self.home_details.clear(); }
        let slug = if item.slug_url.is_empty() { id.to_string() } else { item.slug_url.clone() };
        self.home_details.insert(id, None);
        let api = self.api.clone();
        let task = self.runtime.spawn(async move {
            let details = api.title(&slug).await?;
            let genres = details.genres.iter().take(3).map(|genre| genre.name.as_str()).collect::<Vec<_>>().join(" · ");
            Ok::<_, anilib_native::error::AppError>((genres, super::discussion::plain_text(&details.description)))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                if let Ok(Ok(details)) = result { s.home_details.insert(id, Some(details)); }
                else { s.home_details.remove(&id); }
                if matches!(&s.content, Content::Feed(feed) if feed.items.get(s.home_slide).is_some_and(|item| item.id == id)) {
                    cx.notify();
                }
            });
        }).detach();
    }

    pub(super) fn page(&self, window: &Window, cx: &Context<Self>, layout: &settings_layout_geometry::Session) -> Stateful<Div> {
        // Refresh keeps the downloads scroll container and keyboard focus mounted.
        let scroll_id = match self.history.current() {
            Route::Static(Section::Downloads) => usize::MAX,
            Route::Catalog(_) => usize::MAX - 1,
            _ => self.generation as usize,
        };
        let id = ("section-scroll", scroll_id);
        if matches!(self.history.current(), Route::Static(Section::Settings)) {
            return self.settings(window, cx, layout);
        }
        if matches!(self.history.current(), Route::Watch { .. } | Route::Offline { .. }) {
            return div().id(id).h_full().min_h_0().min_w_0().flex_1()
                .track_scroll(&self.page_scroll)
                .when(window.is_fullscreen(), |view| view.overflow_hidden())
                .when(!window.is_fullscreen(), |view| view.overflow_y_scroll().pt(px(18.0)).pr(px(24.0)).pl(px(8.0)).pb_5())
                .child(div().on_scroll_wheel(cx.listener(Self::page_wheel)).child(self.watch_page(window, cx)));
        }
        div().id(id).h_full().min_h_0().min_w_0().flex_1().overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .pt(px(18.0)).pr(px(24.0)).pb(px(48.0)).pl(px(8.0))
            .child(div().mx_auto().w_full()
                .when(self.history.current().active() != Some(Section::Latest), |view| view.max_w(px(1640.0)))
                .on_scroll_wheel(cx.listener(Self::page_wheel))
                .child(match self.history.current() {
                Route::Static(Section::Settings) => unreachable!(),
                Route::Static(Section::Downloads) => self.downloads_page(cx),
                Route::Static(Section::Account) => self.render_account(cx),
                Route::Static(section) => self.personal_page(*section, cx),
                Route::Details(_) => self.title_page(window, cx),
                Route::Watch { .. } | Route::Offline { .. } => unreachable!(),
                Route::Catalog(request) => self.catalog_page(request, window, cx),
                Route::Feed { section, page, query } => self.feed(*section, *page, query, window, cx),
            }))
    }

    pub(crate) fn render_account(&self, _: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let page = div().w_full().min_h(px(500.0)).flex().items_center().justify_center();
        page.text_color(rgb(p.text))
            .child(div().w_full().max_w(px(440.0)).child(self.account.clone())).into_any_element()
    }

    fn theme_card(&self, theme: &'static Theme, width: f32, cx: &Context<Self>,
        _layout: &settings_layout_geometry::Session, _index: Option<usize>) -> Stateful<Div> {
        let palette = self.palette();
        let swatch = theme.palette();
        let active = theme.id == self.theme.id;
        let preview = div().relative().w_full().h(px(86.0)).rounded(px(10.0)).overflow_hidden()
            .border_1().border_color(if active { rgb(palette.text).into() } else { gpui::rgba(0xffffff1a) })
            .when(active, |d| d.border_2())
            .bg(rgb(swatch.background))
            .child(gpui::svg().path(super::HALO_PATH).absolute().top(px(-26.0)).left(px(-18.0))
                .size(px(82.0)).text_color(gpui::rgba((theme.ambient[0] << 8) | 128)))
            .child(gpui::svg().path(super::HALO_PATH).absolute().bottom(px(-25.0)).right(px(-24.0))
                .size(px(78.0)).text_color(gpui::rgba((theme.ambient[1] << 8) | 89)))
            .child(div().h(px(12.0)).w_full().bg(gpui::rgba(0xffffff0f)).border_b_1()
                .border_color(gpui::rgba(0xffffff14)))
            .child(div().flex().mx(px(10.0)).mt(px(10.0)).gap(px(5.0))
                .children((0..4).map(|_| div().h(px(30.0)).flex_1().rounded(px(4.0)).border_1()
                    .border_color(gpui::rgba(0xffffff14)).bg(gpui::rgba(0xffffff14)))))
            .child(div().h(px(7.0)).w(px(38.0)).mx(px(10.0)).mt(px(15.0)).rounded_full()
                .bg(linear_gradient(0.0, linear_color_stop(rgb(swatch.accent), 0.0),
                    linear_color_stop(rgb(swatch.accent_end), 1.0))));
        div().id(theme.id).focusable().tab_stop(true).w(px(width)).max_w_full().flex_none()
            .flex().flex_col().gap(px(7.0)).rounded(px(10.0)).cursor_pointer()
            .hover(|s| s.bg(rgb(palette.control))).focus(|s| s.bg(rgb(palette.hover)))
            .children(std::iter::once(layout_measured!(_layout, match _index {
                Some(0) => Some("firstPreview"), Some(1) => Some("secondPreview"), _ => None,
            }, preview)))
            .child(div().text_size(px(12.0)).when(_index.is_some(), |d| d.line_height(px(18.0)))
                .text_color(rgb(if active { palette.text } else { palette.muted }))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(format!("{} · {}", theme.name, theme.description)))
            .on_click(cx.listener(move |s, _, _, cx| s.select_theme(theme, cx)))
            .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                    cx.stop_propagation();
                    s.select_theme(theme, cx);
                }
            }))
    }

    fn theme_search(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette();
        let focused = self.theme_search_focus.is_focused(window);
        let empty = self.theme_search.is_empty();
        div().id("filter-themes").tab_stop(true).track_focus(&self.theme_search_focus)
            .w_full().max_w(px(280.0)).h(px(30.0)).rounded(px(8.0))
            .flex().items_center().px(px(10.0)).overflow_hidden()
            .bg(rgb(p.control)).border_1().border_color(rgb(if focused { p.accent } else { p.border }))
            .cursor(gpui::CursorStyle::IBeam)
            .child(div().truncate().text_sm().text_color(rgb(if empty { p.muted } else { p.text }))
                .child(if empty { "Поиск темы (Киото, Неон, Норд…)".to_owned() } else { self.theme_search.clone() }))
            .on_click(cx.listener(|s, _, w, cx| { s.theme_search_focus.focus(w); cx.notify(); }))
            .on_key_down(cx.listener(Self::edit_theme_search))
    }

    pub(super) fn toggle_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_themes = !self.quick_themes;
        if self.quick_themes {
            self.theme_search.clear();
            self.theme_search_focus.focus(window);
        } else {
            self.page_focus.focus(window);
        }
        #[cfg(windows)]
        self.set_video_visibility(!self.quick_themes);
        cx.notify();
    }

    pub(super) fn quick_theme_picker(&self, window: &Window, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let height = (f32::from(window.viewport_size().height) - 105.0).clamp(156.0, 510.0);
        let filter = self.theme_search.trim().to_lowercase();
        let themes = themes::all().iter().filter(|theme| theme.matches(&filter)).peekable();
        let empty = themes.clone().next().is_none();
        div().absolute().inset_0()
            .child(div().absolute().inset_0().occlude()
                .on_any_mouse_down(cx.listener(|s, _, w, cx| {
                    s.toggle_theme_picker(w, cx);
                    cx.stop_propagation();
                })))
            .child(div().id("quick-theme-popup").absolute().occlude().right(px(125.0)).top(px(45.0))
                .w(px(370.0)).max_h(px(height)).p_3().rounded(px(12.0))
                .bg(rgb(p.panel)).border_1().border_color(rgb(p.border))
                .flex().flex_col().gap_2()
                .child(div().flex().items_center().justify_between().flex_none()
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Темы"))
                    .child(text_button("quick-theme-settings", "Настройки", p)
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.toggle_theme_picker(w, cx);
                            s.open_settings(super::SettingsTab::Appearance, w, cx);
                        }))))
                .child(self.theme_search(window, cx).w_full().flex_none())
                .child(div().id("quick-theme-grid").min_h_0().flex_1().overflow_y_scroll()
                    .child(div().flex().flex_wrap().gap_2()
                        .when(empty, |grid| grid.child("Темы не найдены"))
                        .children(themes.map(|theme| self.theme_card(theme, 158.0, cx, &Default::default(), None))))))
    }

    fn scroll_settings_to(&self, index: usize) {
        if index == 0 {
            self.settings_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        } else {
            self.settings_scroll.scroll_to_top_of_item(index);
        }
    }

    fn settings(&self, window: &Window, cx: &Context<Self>, _layout: &settings_layout_geometry::Session) -> Stateful<Div> {
        use gpui::FontWeight;

        const SECTIONS: [(&str, &str, &str); 10] = [
            ("Оформление", "Оформление", "theme"),
            ("Интерфейс", "Интерфейс", "layout-grid"),
            ("Просмотр", "Просмотр и загрузка", "circle-play"),
            ("Субтитры", "Субтитры", "captions"),
            ("Клипы", "Клипы", "clips"),
            ("Параллакс", "3D-параллакс, апскейл и дорисовка фона", "spark"),
            ("Хранилище", "Хранилище и уведомления", "hard-drive"),
            ("Распознавание", "Распознавание надписей (OCR)", "scan-text"),
            ("Клавиши", "Горячие клавиши приложения", "keyboard"),
            ("Аккаунт", "Аккаунт", "user-round"),
        ];

        let p = self.palette();
        let nav = div().flex().flex_none().flex_wrap().gap_1().p(px(6.0)).rounded(px(12.0))
            .bg(rgb(p.chrome)).border_1().border_color(rgb(p.border))
            .children(SECTIONS.iter().enumerate().map(|(i, (label, _, _))|
                layout_measured!(_layout, match i { 0 => Some("appearanceNav"), 9 => Some("accountNav"), _ => None }, div().id(("settings-section", i)).focusable().tab_stop(true).cursor_pointer()
                    .h(px(28.75)).flex().items_center().px(px(11.0)).rounded(px(8.0))
                    .text_size(px(12.5)).line_height(px(18.75)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.muted))
                    .hover(|d| d.bg(rgb(p.control)).text_color(rgb(p.text)))
                    .focus(|d| d.bg(rgb(p.control))).child(*label)
                    .on_click(cx.listener(move |s, _, _, cx| { s.scroll_settings_to(i); cx.notify(); }))
                    .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, _, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            s.scroll_settings_to(i);
                            cx.notify();
                        }
                    })))));

        let filter = self.theme_search.trim().to_lowercase();
        let matches: Vec<_> = themes::all().iter().filter(|theme| theme.matches(&filter)).collect();
        let count = matches.len();
        let available: f32 = window.viewport_size().width.into();
        let tile_width = settings_theme_tile_width(available);
        let card = |glyph, title: String, _appearance: bool| panel(p).gap(px(14.0))
            .children(std::iter::once(layout_measured!(_layout, _appearance.then_some("appearanceHeading"),
                div().flex().items_center().gap(px(12.0))
                .child(div().size(px(26.0)).rounded(px(8.0)).bg(gpui::rgba((p.accent << 8) | 34))
                    .flex().items_center().justify_center().child(icon(glyph, p.accent, 17.0)))
                .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child(title)))));
        let row = |title: &'static str, desc: &'static str, control: AnyElement| div()
            .flex().flex_wrap().items_center().justify_between().gap_3().py(px(10.0))
            .border_t_1().border_color(rgb(p.border))
            .child(div().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(title))
                .when(!desc.is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(rgb(p.dim)).child(desc))))
            .child(control);

        let sections = div().id("settings-sections").track_scroll(&self.settings_scroll)
            // Tauri has an empty section anchor between the navbar and card,
            // so its two grid gaps total 36px. Keep the existing scroll owner.
            .min_h_0().flex_1().mt(px(18.0)).overflow_y_scroll().flex().flex_col().gap(px(18.0)).pb(px(48.0))
            .children(SECTIONS.iter().enumerate().map(|(i, (_, name, glyph))| {
                let body = match i {
                    0 => card(glyph, format!("Оформление ({} тем)", themes::all().len()), true)
                        .child(div().flex().flex_col().gap(px(10.0)).min_w_0()
                        .child(div().flex().flex_wrap().items_center().justify_between().gap_2()
                            .children(std::iter::once(layout_measured!(_layout, Some("themeFilter"),
                                self.theme_search(window, cx).w(px(SETTINGS_THEME_FILTER_WIDTH)).max_w_full())))
                            .when(!self.theme_search.is_empty(), |d| d.child(
                                div().id("clear-theme-filter").tab_stop(true).cursor_pointer().px(px(10.0))
                                    .text_size(px(12.5)).text_color(rgb(p.muted))
                                    .child(format!("Сбросить ({count})"))
                                    .on_click(cx.listener(|s, _, _, cx| { s.theme_search.clear(); cx.notify(); }))
                                    .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, _, cx| {
                                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                            s.theme_search.clear();
                                            cx.stop_propagation();
                                            cx.notify();
                                        }
                                    })))))
                        .children(std::iter::once(layout_measured!(_layout, Some("themeGrid"),
                            div().flex().flex_wrap().gap(px(10.0))
                                .when(count == 0, |d| d.child(div().text_sm().text_color(rgb(p.muted)).child("Темы не найдены.")))
                                .children(matches.iter().enumerate().map(|(i,t)|
                                    layout_measured!(_layout, match i { 0 => Some("firstTile"), 1 => Some("secondTile"), _ => None },
                                        self.theme_card(t, tile_width, cx, _layout, Some(i)))))))))
                        .child(row("Случайная тема", "Ctrl+Shift+T — переключить на случайную тему.",
                            layout_measured!(_layout, Some("randomTheme"),
                                text_button("random-theme", "Мне повезёт", p)
                                    .on_click(cx.listener(|s, _, _, cx| s.select_random_theme(cx)))
                                    .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, _, cx| {
                                        if !e.is_held && matches!(e.keystroke.key.as_str(), "enter" | "space" | " ") {
                                            cx.stop_propagation();
                                            s.select_random_theme(cx);
                                        }
                                    }))).into_any_element()))
                        .when(!self.preferences.available() || self.theme_write_failed, |d| d.child(
                            div().text_size(px(12.5)).text_color(rgb(p.muted)).child(
                                "Не удалось сохранить настройки. Выбор действует в этой сессии."))),
                    1 => card(glyph, (*name).into(), false)
                        .child(row("Анимации", "", text_button("reduced-motion",
                            if self.reduce_motion { "Выкл" } else { "Полные" }, p)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_reduce_motion(cx)))
                            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, _, cx| {
                                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                    s.toggle_reduce_motion(cx);
                                }
                            })).into_any_element()))
                        .child(row("Автопрокрутка новинок", "", preference_switch("auto-carousel",
                            self.playback.home_carousel, p, cx, |s| s.playback.home_carousel = !s.playback.home_carousel)))
                        .child(row("Плавная прокрутка", "Для колеса мыши.", preference_switch("smooth-scroll",
                            self.playback.smooth_scroll, p, cx, |s| s.playback.smooth_scroll = !s.playback.smooth_scroll))),
                    2 => card(glyph, (*name).into(), false)
                        .child(row("Запускать серию автоматически", "", preference_switch("video-autoplay",
                            self.playback.autoplay, p, cx, |s| s.playback.autoplay = !s.playback.autoplay)))
                        .child(row("Создавать превью серий", "Кадры сохраняются в кэше и используются при следующем открытии.",
                            preference_switch("generate-previews", self.playback.generate_previews, p, cx,
                                |s| s.playback.generate_previews = !s.playback.generate_previews)))
                        .child(row("Качество видео", "Выбирается при открытии серии.",
                            div().flex().gap_1().children([480, 720, 1080, 1440, 2160].map(|quality| {
                                div().id(("playback-quality", quality as usize)).tab_stop(true).rounded_md()
                                    .px_2().py_1().bg(rgb(p.control)).hover(|d| d.bg(rgb(p.hover))).cursor_pointer()
                                    .when(self.playback.quality == quality, |d| d.text_color(rgb(p.accent)))
                                    .child(format!("{quality}p"))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.playback.quality = quality;
                                        s.save_preferences(cx);
                                    }))
                            })).into_any_element()))
                        .child(row("Следующая серия", "Переход после окончания воспроизведения.",
                            text_button("playback-next", if self.playback.autoplay_next { "Автоматически" } else { "Вручную" }, p)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.playback.autoplay_next = !s.playback.autoplay_next;
                                    s.save_preferences(cx);
                                })).into_any_element()))
                        .child(row("Соединения для серии", "Параллельная загрузка фрагментов.",
                            super::settings_tuning::stepper(self, super::settings_tuning::Setting::Connections, p, cx)))
                        .child(row("Лимит видеокэша", "Скачанные серии хранятся отдельно.",
                            super::settings_tuning::stepper(self, super::settings_tuning::Setting::Cache, p, cx)))
                        .child(row("Шаг перемотки", "Для клавиш плеера.",
                            super::settings_tuning::stepper(self, super::settings_tuning::Setting::Seek, p, cx))),
                    8 => card(glyph, (*name).into(), false)
                        .children([
                            ("Поиск аниме", "Ctrl + K"), ("Назад / вперёд", "Alt + ← / →"),
                            ("Сменить фокус", "Tab / Shift + Tab"), ("Открыть эту справку", "F1"),
                            ("Меню тайтла", "Shift + F10"), ("Случайная тема", "Ctrl + Shift + T"),
                        ].map(|(label, key)| row(label, "", div().px_2().py_1().rounded_md()
                            .text_xs().bg(rgb(p.control)).text_color(rgb(p.muted)).child(key).into_any_element()))),
                    9 => card(glyph, (*name).into(), false)
                        .child(row("Вход в AnimeLib", "Открывает отдельный экран аккаунта.", text_button(
                            "settings-account", "Открыть аккаунт", p)
                            .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::section(Section::Account), w, cx)))
                            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                    s.navigate(Route::section(Section::Account), w, cx);
                                }
                            })).into_any_element())),
                    _ => card(glyph, (*name).into(), false).child(div().text_sm().text_color(rgb(p.dim))
                        .child("Настройки этого раздела пока не перенесены в GPUI.")),
                };
                layout_measured!(_layout, (i == 0).then_some("appearancePanel"), body.flex_none())
            }));
        div().id("settings-layout").w_full().h_full().min_w_0().min_h_0().flex_1()
            .pt(px(18.0)).pr(px(SETTINGS_RIGHT_INSET + SETTINGS_SCROLLBAR_GUTTER))
            .pl(px(SETTINGS_LEFT_INSET)).flex()
            .child(div().w_full().max_w(px(SETTINGS_MAX_WIDTH)).min_h_0().flex().flex_col().gap(px(18.0))
                .children(std::iter::once(layout_measured!(_layout, Some("heading"),
                    div().flex_none().my(px(4.0)).h(px(25.2)).text_size(px(21.0))
                        .line_height(px(25.2)).font_weight(FontWeight::SEMIBOLD).child("Настройки"))))
                .children(std::iter::once(layout_measured!(_layout, Some("sectionNav"), nav))).child(sections))
    }

    /// The Tauri home structure: art behind a shaded banner, portrait cover and slide controls.
    fn latest_feature(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette();
        let compact = f32::from(window.viewport_size().width) < 760.0;
        let viewport = f32::from(window.viewport_size().width);
        let height = (viewport * 0.34).clamp(320.0, 520.0);
        let inset = (viewport * 0.03).clamp(24.0, 56.0);
        let portrait = (viewport * 0.13).clamp(150.0, 250.0);
        let gap = (viewport * 0.024).clamp(20.0, 44.0);
        let frame = div().id("home-feature").relative().w_full().h(px(height)).rounded(px(20.0))
            .overflow_hidden().border_1().border_color(rgb(p.border)).bg(rgb(p.panel));
        let Content::Feed(page) = &self.content else { return frame; };
        let count = page.items.len().min(7);
        if count == 0 { return frame; }
        let index = self.home_slide % count;
        let current = &page.items[index];
        let title = std::rc::Rc::new(current.clone());
        let art = super::posters::catalog_url(current).and_then(|key| self.posters.images.get(key).cloned());
        let art_layer = super::posters::catalog_url(current).and_then(|key| self.posters.soft_heroes.get(key)).map(|art| {
            let backdrop = gpui::img(art.clone()).absolute().size_full().rounded(px(20.0)).object_fit(gpui::ObjectFit::Fill);
            if !self.reduce_motion && window.is_window_active() {
                backdrop.with_animation(("hero-art", index),
                    Animation::new(std::time::Duration::from_millis(900)).with_easing(gpui::ease_in_out),
                    |art, progress| art.opacity(progress)).into_any_element()
            } else { backdrop.into_any_element() }
        });
        let episode = current.metadata.as_ref().and_then(|m| m.latest_items.as_ref())
            .and_then(|latest| latest.items.last()).filter(|episode| episode.id > 0 && !episode.number.is_empty());
        let badge = episode.map(|episode| format!("Серия {}", episode.number));
        let arrow = |id: &'static str, glyph: &'static str, ahead: bool| {
            div().id(id).tab_stop(true).cursor_pointer().size(px(42.0)).flex().items_center().justify_center()
                .rounded_full().bg(gpui::rgba(0x101015cc)).border_1().border_color(gpui::rgba(0xffffff25))
                .hover(|button| button.bg(gpui::rgba(0x3c3a49ee))).active(|button| button.opacity(0.75))
                .tooltip(super::chrome::tooltip(if ahead { "Далее" } else { "Назад" }, p))
                .child(icon(glyph, 0xffffff, 20.0))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.select_home_slide(if ahead { (index + 1) % count } else { (index + count - 1) % count }, cx);
                }))
                .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, _, cx| {
                    if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        s.select_home_slide(if ahead { (index + 1) % count } else { (index + count - 1) % count }, cx);
                    }
                }))
        };
        let info = div().min_w_0().max_w(px(820.0)).flex().flex_col().gap_3()
            .child(div().flex().flex_wrap().gap_2()
                .child(poster_badge("Новинка".into()))
                .when_some(current.kind.as_ref().filter(|v| !v.label.is_empty()), |d, format| d.child(poster_badge(format.label.clone())))
                .when_some(badge, |d, badge| d.child(poster_badge(badge))))
            .child(div().text_size(px((viewport * 0.028).clamp(26.0, 54.0))).text_color(rgb(0xffffff))
                .font_weight(gpui::FontWeight::BOLD).child(catalog::localized(current).to_owned()))
            .when_some(self.home_details.get(&current.id).and_then(Option::as_ref), |info, (genres, description)| {
                info.when(!genres.is_empty(), |info| info.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(genres.clone())))
                    .when(!description.is_empty(), |info| info.child(div().text_size(px(15.0)).line_height(px(23.0))
                        .line_clamp(if compact { 2 } else { 3 }).text_color(rgb(p.muted)).child(description.clone())))
            })
            .child(div().flex().gap_2().when_some(episode, |actions, episode| {
                let id = episode.id;
                let title = current.clone();
                actions.child(div().id("latest-episode-watch").tab_stop(true).cursor_pointer()
                    .px_3().h(px(34.0)).flex().items_center().gap_2().rounded_md()
                    .bg(rgb(p.text)).text_color(rgb(p.background)).hover(|d| d.bg(rgb(p.accent)))
                    .child(icon("play-filled", p.background, 15.0)).child(format!("Серия {}", episode.number))
                    .on_click(cx.listener(move |s, _, w, cx| s.navigate(
                        Route::Watch { title: Box::new(title.clone()), episode_id: id, start: None }, w, cx))))
            }).child(card_activation(
                text_button("latest-feature", "Подробнее", p).gap_2().child(icon("info", p.text, 15.0)),
                title.clone(), false, cx,
            )));
        let foreground = div().absolute().top_0().bottom_0().left(px(inset)).right(px(inset)).flex().items_center().gap(px(gap))
            .when(!compact, |d| d.child(div().w(px(portrait)).h(px(portrait * 1.5)).flex_none().rounded(px(14.0))
                .overflow_hidden().bg(rgb(p.control)).border_1().border_color(rgb(p.border))
                .when_some(art, |d, image| d.child(gpui::img(image).size_full().rounded(px(14.0)).object_fit(gpui::ObjectFit::Fill)))))
            .child(info);
        let foreground = if self.reduce_motion {
            foreground.into_any_element()
        } else {
            foreground.with_animation(("hero-foreground", index),
                Animation::new(std::time::Duration::from_millis(420)).with_easing(gpui::ease_in_out),
                |view, amount| view.opacity(0.2 + amount * 0.8)).into_any_element()
        };
        right_click(frame, title, false, cx).on_hover(cx.listener(|state, hovered: &bool, _, _| {
            state.home_hovered = *hovered;
            if !hovered { state.home_changed_at = std::time::Instant::now(); }
        })).when_some(art_layer, |d, picture| d.child(picture))
            .child(div().absolute().size_full().bg(linear_gradient(90.0,
                linear_color_stop(gpui::rgba(0x100e15fa), 0.0),
                linear_color_stop(gpui::rgba(0x100e154a), 1.0))))
            .child(foreground)
            .when(count > 1, |d| d
                .child(div().absolute().top(px(height / 2.0 - 21.0)).left(px(10.0)).child(arrow("hero-before", "chevron-left", false)))
                .child(div().absolute().top(px(height / 2.0 - 21.0)).right(px(10.0)).child(arrow("hero-after", "chevron-right", true)))
                .child(div().absolute().bottom(px(12.0)).w_full().flex().items_center().justify_center().gap_1()
                    .children((0..count).map(|dot| div().id(("hero-dot", dot)).w(px(24.0)).h(px(20.0))
                        .tab_stop(true).cursor_pointer().flex().items_center().justify_center()
                        .child(div().w(px(if dot == index { 20.0 } else { 8.0 })).h(px(5.0)).rounded_full()
                            .bg(rgb(if dot == index { p.accent } else { p.muted })))
                        .on_click(cx.listener(move |s, _, _, cx| s.select_home_slide(dot, cx)))
                        .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, _, cx| {
                            if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation(); s.select_home_slide(dot, cx);
                            }
                        })))) ))
    }

    /// Follow Tauri's home feed: compact landscape rows, ordered by the API and labeled by day.
    fn episode_feed(&self, data: &anilib_native::api::models::Page<anilib_native::api::models::AnimeSummary>,
        window: &Window, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let available = (f32::from(window.viewport_size().width) - 90.0).max(176.0);
        let columns = ((available + 10.0) / 370.0).floor().max(1.0);
        let width = ((available + 10.0) / columns - 10.0).floor();
        let mut groups: Vec<(&str, Vec<(usize, &anilib_native::api::models::AnimeSummary)>)> = Vec::new();
        for (i, item) in data.items.iter().enumerate() {
            if !self.home_filter.has_episodes(item) { continue; }
            let day = item.last_item_at.as_deref().and_then(|iso| iso.get(..10))
                .filter(|day| day.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
                .unwrap_or("Недавние обновления");
            if let Some((previous, rows)) = groups.last_mut() {
                if *previous == day { rows.push((i, item)); continue; }
            }
            groups.push((day, vec![(i, item)]));
        }
        div().flex().flex_col().gap_4().children(groups.into_iter().map(|(day, rows)| {
            div().flex().flex_col().gap_2()
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_sm().text_color(rgb(p.muted)).child(day.to_owned()))
                .child(div().flex().flex_wrap().gap(px(10.0)).children(rows.into_iter().map(|(i, item)| {
                    let art = super::posters::catalog_url(item).and_then(|key| self.posters.images.get(key).cloned());
                    let episodes = self.home_filter.numbers(item);
                    let start = episodes.len().saturating_sub(6);
                    let card = div().id(("episode-feed-item", i)).tab_stop(true).w(px(width)).flex_none()
                        .flex().gap_3().p_2().rounded(px(12.0)).border_1().border_color(rgb(p.border))
                        .bg(gpui::rgba(0xffffff09)).hover(|d| d.bg(gpui::rgba(0xffffff13))).focus(|d| d.border_color(rgb(p.accent)))
                        .cursor_pointer()
                        .child(div().w(px(56.0)).h(px(80.0)).flex_none().rounded(px(8.0)).overflow_hidden().bg(rgb(p.control))
                            .when_some(art, |d, image| d.child(gpui::img(image).size_full().rounded(px(8.0)).object_fit(gpui::ObjectFit::Fill))))
                        .child(div().min_w_0().flex_1().flex().flex_col().gap_2()
                            .child(div().truncate().font_weight(gpui::FontWeight::SEMIBOLD).child(catalog::localized(item).to_owned()))
                            .child(div().truncate().text_xs().text_color(rgb(p.muted))
                                .child(item.kind.as_ref().map(|value| value.label.clone()).unwrap_or_default()))
                            .child(div().flex().flex_wrap().gap_1()
                                .children(episodes[start..].iter().map(|episode| poster_badge(format!("Серия {episode}"))))));
                    title_card(card, item, false, cx)
                })))
        }))
    }

    /// Use the same translation scopes as the Tauri feed, without filtering the carousel.
    fn home_translation_controls(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        div().flex().items_center().p(px(3.0)).gap_1().rounded(px(8.0))
            .bg(gpui::rgba(0xffffff09)).border_1().border_color(gpui::rgba(0xffffff14))
            .children(FeedFilter::ITEMS.into_iter().map(|(key, item, label, glyph)| {
                let active = self.home_filter == item;
                div().id(key).focusable().tab_stop(true).h(px(23.0)).px_2().rounded(px(5.0)).flex().gap_1()
                    .items_center().cursor_pointer()
                    .text_size(px(12.0)).text_color(rgb(if active { p.text } else { p.muted }))
                    .when(active, |d| d.bg(gpui::rgba(0xffffff14)))
                    .hover(|d| d.bg(gpui::rgba(0xffffff1c)))
                    .when_some(glyph, |d, glyph| d.child(icon(glyph, p.muted, 13.0))).child(label)
                    .on_click(cx.listener(move |state, _, _, cx| { state.home_filter = item; cx.notify(); }))
                    .on_key_down(cx.listener(move |state, event: &gpui::KeyDownEvent, _, cx| {
                        if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            state.home_filter = item;
                            cx.notify();
                        }
                    }))
            }))
    }

    pub(super) fn feed(&self, section: Section, page: u32, query: &str, window: &Window, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let summary = if section == Section::Latest { "Последние обновления AnimeLib" } else { "Поиск и просмотр каталога AnimeLib" };
        let header = heading(section.label(), summary, p)
            .when(!query.is_empty(), |el| el.child(div().text_sm().text_color(rgb(p.accent))
                .child(format!("Поиск: {query}"))));
        let header = if section == Section::Latest && page == 1 && query.is_empty() {
            div().child(self.latest_feature(window, cx)).child(div().flex().items_center().gap_3().mt(px(23.0)).mb(px(16.0))
                .child(div().size(px(28.0)).rounded_md().flex().items_center().justify_center()
                    .bg(rgb(p.panel)).child(icon("spark", p.accent, 17.0)))
                .child(div().flex_1().text_size(px(21.0)).font_weight(gpui::FontWeight::BOLD).child("Вся лента"))
                .child(self.home_translation_controls(cx)))
        } else if section == Section::Catalog { div() } else { header };
        let body = match &self.content {
            Content::Feed(data) if data.items.is_empty() => message("Ничего не найдено",
                "Попробуйте изменить запрос или открыть «Новинки».", p),
            Content::Feed(data) => {
                let viewport = f32::from(window.viewport_size().width);
                let available = (viewport - 90.0).clamp(142.0, 1640.0)
                    - if section == Section::Catalog && !super::catalog_filters::stacked(viewport) { 290.0 } else { 0.0 };
                let width = poster_width(available);
                let grid = div().flex().flex_wrap().gap_x(px(14.0)).gap_y(px(20.0))
                    .children(data.items.iter().enumerate().map(|(i, entry)| {
                        let name = catalog::localized(entry).to_owned();
                        let kind = entry.kind.as_ref().map(|kind| kind.label.as_str()).filter(|value| !value.trim().is_empty());
                        let year = entry.release_date_string.as_deref().and_then(release_year);
                        let meta = [kind, year].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                        let ongoing = entry.status.as_ref().is_some_and(|status| status.id == 1);
                        let score = entry.rating.as_ref().and_then(|rate| {
                            let score = if rate.average_formated.is_empty() { &rate.average } else { &rate.average_formated };
                            score.replace(',', ".").parse::<f32>().ok().filter(|value| *value > 0.0 && *value <= 10.0)
                                .map(|number| format!("{number:.1}"))
                        });
                        let image = super::posters::catalog_url(entry).and_then(|key| self.posters.images.get(key).cloned());
                        let cover = div().relative().w_full().h(px(width * 1.5)).overflow_hidden()
                            .rounded(px(12.0)).border_1().border_color(gpui::rgba(0xffffff14))
                            .bg(linear_gradient(132.0, linear_color_stop(rgb(p.hero_start), 0.0),
                                linear_color_stop(rgb(p.hero_end), 1.0)))
                            .child(div().absolute().size_full().flex().items_center().justify_center()
                                .child(icon("clips", p.muted, 23.0)))
                            .when_some(image, |cover, image| cover.child(gpui::img(image).absolute().size_full().rounded(px(12.0)).object_fit(gpui::ObjectFit::Fill)))
                            .child(div().absolute().top(px(9.0)).left(px(9.0)).right(px(9.0))
                                .flex().justify_between().gap_1()
                                .child(div().when_some(score, |d, score| d.child(badge_surface()
                                    .child(icon("star-filled", 0xffffff, 11.0)).child(score))))
                                .when(ongoing, |d| d.child(badge_surface().border_color(gpui::rgba(0xffffff00))
                                    .bg(linear_gradient(90.0, linear_color_stop(rgb(p.accent), 0.0),
                                        linear_color_stop(rgb(p.accent_end), 1.0)))
                                    .text_color(rgb(0x141320)).child("Онгоинг"))))
                            .child(div().id(("poster-hover", i)).absolute().size_full().flex()
                                .justify_center().items_center().opacity(0.0)
                                .group_hover("catalog-poster", |s| s.opacity(1.0))
                                .child(div().size(px(42.0)).rounded_full().bg(gpui::rgba(0xffffff29))
                                    .border_1().border_color(gpui::rgba(0xffffff33))
                                    .flex().justify_center().items_center().child(icon("play-filled", 0xffffff, 22.0))));
                        let card = div().id(("anime-card", i)).group("catalog-poster").tab_stop(true).flex_none()
                            .w(px(width)).flex().flex_col().gap(px(9.0)).rounded(px(12.0)).cursor_pointer()
                            .hover(|s| s.text_color(rgb(0xffffff))).focus(|s| s.text_color(rgb(0xffffff)))
                            .child(cover)
                            .child(div().text_size(px(12.5)).line_height(px(16.25)).line_clamp(2)
                                .font_weight(gpui::FontWeight::SEMIBOLD).child(name))
                            .when(!meta.is_empty(), |d| d.child(div().mt(px(-5.0)).text_size(px(11.5))
                                .text_color(rgb(p.dim)).child(meta)));
                        title_card(card, entry, true, cx)
                    }));
                let list = if section == Section::Latest { self.episode_feed(data, window, cx) } else { grid };
                div().child(list).child(div().mt_4().flex().gap_3().items_center().justify_center()
                    .when(page > 1, |d| d.child(text_button("page-prev", "← Предыдущая", p)
                        .on_click(cx.listener(|s, _, w, cx| s.turn_page(-1, w, cx)))))
                    .child(div().text_sm().text_color(rgb(p.muted)).child(format!("Страница {page}")))
                    .when(data.has_next, |d| d.child(text_button("page-next", "Следующая →", p)
                        .on_click(cx.listener(|s, _, w, cx| s.turn_page(1, w, cx))))))
            }
            _ => self.message_for_content(cx),
        };

        div().child(header)
            .when(section == Section::Latest, |page| page.child(self.continue_watching(cx)))
            .child(body).into_any_element()
    }

    pub(super) fn message_for_content(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        match &self.content {
            Content::Error(text) => message(text, "Запрос можно повторить.", p)
                .child(div().child(text_button("reload-route", "Повторить", p)
                    .on_click(cx.listener(|s, _, _, cx| s.load_route(cx))))),
            _ => message("Загрузка", "Получаем данные через общий движок AniLib.", p),
        }
    }
}
