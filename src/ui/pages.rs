//! Native page views. Unsupported product sections are explicitly labeled.

use anilib_native::catalog;
use gpui::{Animation, AnimationExt as _, AnyElement, Context, Div, Stateful, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb};

use super::{
    Content, Palette, WindowState,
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
    pub(super) fn page(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        // Refresh keeps the downloads scroll container and keyboard focus mounted.
        let scroll_id = match self.history.current() {
            Route::Static(Section::Downloads) => usize::MAX,
            Route::Catalog(_) => usize::MAX - 1,
            _ => self.generation as usize,
        };
        let id = ("section-scroll", scroll_id);
        if matches!(self.history.current(), Route::Static(Section::Settings)) {
            return self.settings(window, cx);
        }
        div().id(id).h_full().min_h_0().min_w_0().flex_1().overflow_y_scroll()
            .pt(px(18.0)).pr(px(24.0)).pb(px(48.0)).pl(px(8.0))
            .child(div().mx_auto().w_full().max_w(px(1640.0)).child(match self.history.current() {
                Route::Static(Section::Settings) => unreachable!(),
                Route::Static(Section::Downloads) => self.downloads_page(cx),
                Route::Static(Section::Account) => self.render_account(cx),
                Route::Static(section) => self.unavailable(*section),
                Route::Details(_) => self.title_page(window, cx),
                Route::Catalog(request) => self.catalog_page(request, window, cx),
                Route::Feed { section, page, query } => self.feed(*section, *page, query, window, cx),
            }))
    }

    pub(crate) fn render_account(&self, _: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let page = div().w_full().min_h(px(500.0)).flex().items_center().justify_center();
        if let Some(account) = &self.account {
            page.child(div().w_full().max_w(px(440.0)).child(account.clone())).into_any_element()
        } else {
            page.child(div().max_w(px(440.0)).child(message("Аккаунт",
                "В этой сборке провайдер входа ещё не подключён.", p))).into_any_element()
        }
    }

    fn unavailable(&self, section: Section) -> AnyElement {
        let p = self.palette();
        let description = match section {
            Section::Lists => "Экран списков и закладок ещё не перенесён.",
            Section::Stats => "Экран статистики просмотра ещё не перенесён.",
            Section::Moments => "Работа с сохранёнными моментами пока не подключена к GPUI.",
            Section::Clips => "Редактор и каталог клипов пока не подключены к GPUI.",
            _ => "Этот раздел пока не перенесён.",
        };
        div().child(heading(section.label(), "Экспериментальная сборка GPUI", p))
            .child(message("В разработке", description, p)).into_any_element()
    }

    fn theme_card(&self, theme: &'static Theme, width: f32, cx: &Context<Self>) -> Stateful<Div> {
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
            .child(preview)
            .child(div().text_size(px(12.0)).text_color(rgb(if active { palette.text } else { palette.muted }))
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

    fn scroll_settings_to(&self, index: usize) {
        if index == 0 {
            self.settings_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        } else {
            self.settings_scroll.scroll_to_top_of_item(index);
        }
    }

    fn settings(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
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
                div().id(("settings-section", i)).focusable().tab_stop(true).cursor_pointer()
                    .h(px(27.0)).flex().items_center().px(px(11.0)).rounded(px(8.0))
                    .text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.muted))
                    .hover(|d| d.bg(rgb(p.control)).text_color(rgb(p.text)))
                    .focus(|d| d.bg(rgb(p.control))).child(*label)
                    .on_click(cx.listener(move |s, _, _, cx| { s.scroll_settings_to(i); cx.notify(); }))
                    .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, _, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            s.scroll_settings_to(i);
                            cx.notify();
                        }
                    }))));

        let filter = self.theme_search.trim().to_lowercase();
        let matches: Vec<_> = themes::all().iter().filter(|theme| theme.matches(&filter)).collect();
        let count = matches.len();
        let available: f32 = window.viewport_size().width.into();
        // Reserve the main sidebar, horizontal content insets and the panel's padding.
        let width = (available - 90.0).min(1100.0) - 34.0;
        let columns = ((width + 10.0) / 160.0).floor().max(1.0);
        let tile_width = ((width - 10.0 * (columns - 1.0)) / columns).floor().max(150.0);
        let card = |glyph, title: String| panel(p).gap(px(14.0))
            .child(div().flex().items_center().gap(px(12.0))
                .child(div().size(px(26.0)).rounded(px(8.0)).bg(gpui::rgba((p.accent << 8) | 34))
                    .flex().items_center().justify_center().child(icon(glyph, p.accent, 17.0)))
                .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child(title)));
        let row = |title: &'static str, desc: &'static str, control: AnyElement| div()
            .flex().flex_wrap().items_center().justify_between().gap_3().py(px(10.0))
            .border_t_1().border_color(rgb(p.border))
            .child(div().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(title))
                .when(!desc.is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(rgb(p.dim)).child(desc))))
            .child(control);

        let sections = div().id("settings-sections").track_scroll(&self.settings_scroll)
            .min_h_0().flex_1().overflow_y_scroll().flex().flex_col().gap(px(18.0)).pb(px(48.0))
            .children(SECTIONS.iter().enumerate().map(|(i, (_, name, glyph))| {
                let body = match i {
                    0 => card(glyph, format!("Оформление ({} тем)", themes::all().len()))
                        .child(div().flex().flex_wrap().items_center().justify_between().gap_2()
                            .child(self.theme_search(window, cx))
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
                        .child(div().flex().flex_wrap().gap(px(10.0))
                            .when(count == 0, |d| d.child(div().text_sm().text_color(rgb(p.muted)).child("Темы не найдены.")))
                            .children(matches.iter().map(|t| self.theme_card(t, tile_width, cx))))
                        .when(!self.preferences.available() || self.theme_write_failed, |d| d.child(
                            div().text_size(px(12.5)).text_color(rgb(p.muted)).child(
                                "Не удалось сохранить настройки. Выбор действует в этой сессии."))),
                    1 => card(glyph, (*name).into())
                        .child(row("Анимации", "", text_button("reduced-motion",
                            if self.reduce_motion { "Выкл" } else { "Полные" }, p)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_reduce_motion(cx)))
                            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, _, cx| {
                                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                    s.toggle_reduce_motion(cx);
                                }
                            })).into_any_element())),
                    8 => card(glyph, (*name).into())
                        .children([
                            ("Поиск аниме", "Ctrl + K"), ("Назад / вперёд", "Alt + ← / →"),
                            ("Сменить фокус", "Tab / Shift + Tab"), ("Открыть эту справку", "F1"),
                            ("Меню тайтла", "Shift + F10"),
                        ].map(|(label, key)| row(label, "", div().px_2().py_1().rounded_md()
                            .text_xs().bg(rgb(p.control)).text_color(rgb(p.muted)).child(key).into_any_element()))),
                    9 => card(glyph, (*name).into())
                        .child(row("Вход в AnimeLib", "Открывает отдельный экран аккаунта.", text_button(
                            "settings-account", "Открыть аккаунт", p)
                            .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::section(Section::Account), w, cx)))
                            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                    s.navigate(Route::section(Section::Account), w, cx);
                                }
                            })).into_any_element())),
                    _ => card(glyph, (*name).into()).child(div().text_sm().text_color(rgb(p.dim))
                        .child("Настройки этого раздела пока не перенесены в GPUI.")),
                };
                body.flex_none()
            }));
        div().id("settings-layout").w_full().h_full().min_w_0().min_h_0().flex_1()
            .pt(px(14.0)).pr(px(24.0)).pl(px(8.0)).flex()
            .child(div().w_full().max_w(px(1100.0)).min_h_0().flex().flex_col().gap(px(18.0))
                .child(div().flex_none().my(px(4.0)).text_size(px(21.0)).font_weight(FontWeight::SEMIBOLD)
                    .child("Настройки"))
                .child(nav).child(sections))
    }

    /// The Tauri home structure: art behind a shaded banner, portrait cover and slide controls.
    fn latest_feature(&self, window: &Window, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let compact = f32::from(window.viewport_size().width) < 760.0;
        let viewport = f32::from(window.viewport_size().width);
        let height = (viewport * 0.34).clamp(320.0, 520.0);
        let inset = (viewport * 0.03).clamp(24.0, 56.0);
        let portrait = (viewport * 0.13).clamp(150.0, 250.0);
        let gap = (viewport * 0.024).clamp(20.0, 44.0);
        let frame = div().relative().w_full().h(px(height)).rounded(px(20.0))
            .overflow_hidden().border_1().border_color(rgb(p.border)).bg(rgb(p.panel));
        let Content::Feed(page) = &self.content else { return frame; };
        let count = page.items.len().min(7);
        if count == 0 { return frame; }
        let index = self.home_slide % count;
        let current = &page.items[index];
        let title = std::rc::Rc::new(current.clone());
        let art = super::posters::url(current).and_then(|key| self.posters.images.get(key).cloned());
        let art_layer = super::posters::url(current).and_then(|key| self.posters.soft_heroes.get(key)).map(|art| {
            let backdrop = gpui::img(art.clone()).absolute().size_full().rounded(px(20.0)).object_fit(gpui::ObjectFit::Fill);
            if !self.reduce_motion && window.is_window_active() {
                backdrop.with_animation(("hero-art", index),
                    Animation::new(std::time::Duration::from_millis(900)).with_easing(gpui::ease_in_out),
                    |art, progress| art.opacity(progress)).into_any_element()
            } else { backdrop.into_any_element() }
        });
        let badge = current.metadata.as_ref().and_then(|m| m.latest_items.as_ref())
            .and_then(|latest| latest.items.last()).filter(|episode| !episode.number.is_empty())
            .map(|episode| format!("Серия {}", episode.number));
        let arrow = |id: &'static str, label: &'static str, ahead: bool| {
            text_button(id, label, p).w(px(34.0)).h(px(36.0)).px_0()
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.home_slide = if ahead { (index + 1) % count } else { (index + count - 1) % count };
                    cx.notify();
                }))
                .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, _, cx| {
                    if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        s.home_slide = if ahead { (index + 1) % count } else { (index + count - 1) % count };
                        cx.notify();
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
            .child(div().flex().child(card_activation(
                text_button("latest-feature", "Подробнее", p).gap_2().child(icon("info", p.text, 15.0)),
                title.clone(), false, cx,
            )));
        right_click(frame, title, false, cx).when_some(art_layer, |d, picture| d.child(picture))
            .child(div().absolute().size_full().bg(linear_gradient(90.0,
                linear_color_stop(gpui::rgba(0x100e15fa), 0.0),
                linear_color_stop(gpui::rgba(0x100e154a), 1.0))))
            .child(div().absolute().top_0().bottom_0().left(px(inset)).right(px(inset)).flex().items_center().gap(px(gap))
                .when(!compact, |d| d.child(div().w(px(portrait)).h(px(portrait * 1.5)).flex_none().rounded(px(14.0))
                    .overflow_hidden().bg(rgb(p.control)).border_1().border_color(rgb(p.border))
                    .when_some(art, |d, image| d.child(gpui::img(image).size_full().rounded(px(14.0)).object_fit(gpui::ObjectFit::Fill)))))
                .child(info))
            .when(count > 1, |d| d
                .child(div().absolute().top(px(height / 2.0 - 18.0)).left(px(10.0)).child(arrow("hero-before", "‹", false)))
                .child(div().absolute().top(px(height / 2.0 - 18.0)).right(px(10.0)).child(arrow("hero-after", "›", true)))
                .child(div().absolute().bottom(px(12.0)).w_full().flex().items_center().justify_center().gap_1()
                    .children((0..count).map(|dot| div().id(("hero-dot", dot)).w(px(24.0)).h(px(20.0))
                        .tab_stop(true).cursor_pointer().flex().items_center().justify_center()
                        .child(div().w(px(if dot == index { 20.0 } else { 8.0 })).h(px(5.0)).rounded_full()
                            .bg(rgb(if dot == index { p.accent } else { p.muted })))
                        .on_click(cx.listener(move |s, _, _, cx| { s.home_slide = dot; cx.notify(); }))
                        .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, _, cx| {
                            if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation(); s.home_slide = dot; cx.notify();
                            }
                        })))) ))
    }

    /// Follow Tauri's home feed: compact landscape rows, ordered by the API and labeled by day.
    fn episode_feed(&self, data: &anilib_native::api::models::Page<anilib_native::api::models::AnimeSummary>,
        window: &Window, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let available = (f32::from(window.viewport_size().width) - 90.0).clamp(176.0, 1640.0);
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
                    let art = super::posters::url(item).and_then(|key| self.posters.images.get(key).cloned());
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

        div().child(header).child(body).into_any_element()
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
