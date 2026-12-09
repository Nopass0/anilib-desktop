//! Native page views. Unsupported product sections are explicitly labeled.

use anilib_native::catalog;
use gpui::{Animation, AnimationExt as _, AnyElement, Context, Div, Stateful, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb};

use super::{
    Content, Palette, SettingsTab, WindowState,
    themes::{self, Theme},
    chrome::{icon, text_button},
    routing::{Route, Section},
};

fn heading(title: &'static str, subtitle: &'static str, p: Palette) -> Div {
    div().flex().flex_col().gap_1().mb(px(16.0))
        .child(div().text_size(px(21.0)).font_weight(gpui::FontWeight::BOLD).child(title))
        .child(div().text_sm().text_color(rgb(p.muted)).child(subtitle))
}

fn panel(p: Palette) -> Div {
    div().flex().flex_col().gap_3().rounded(px(14.0)).p_4()
        .bg(rgb(p.panel)).border_1().border_color(rgb(p.border))
}

fn message(title: &'static str, description: &'static str, p: Palette) -> Div {
    panel(p)
        .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
        .child(div().text_sm().text_color(rgb(p.muted)).child(description))
}

impl WindowState {
    pub(super) fn page(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        // Refresh keeps the downloads scroll container and keyboard focus mounted.
        let scroll_id = if matches!(self.history.current(), Route::Static(Section::Downloads)) {
            usize::MAX
        } else {
            self.generation as usize
        };
        let id = ("section-scroll", scroll_id);
        div().id(id).h_full().min_h_0().min_w_0().flex_1().overflow_y_scroll()
            .pt(px(18.0)).pr(px(24.0)).pb(px(48.0)).pl(px(8.0))
            .child(div().mx_auto().w_full().max_w(px(1640.0)).child(match self.history.current() {
                Route::Static(Section::Settings) => self.settings(window, cx),
                Route::Static(Section::Downloads) => self.downloads_page(cx),
                Route::Static(Section::Account) => self.render_account(cx),
                Route::Static(section) => self.unavailable(*section),
                Route::Details(_) => self.details(cx),
                Route::Catalog(request) => self.catalog_page(request, window, cx),
                Route::Feed { section, page, query } => self.feed(*section, *page, query, cx),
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

    fn theme_card(&self, theme: &'static Theme, cx: &Context<Self>) -> Stateful<Div> {
        let palette = self.palette();
        let swatch = theme.palette();
        let active = theme.id == self.theme.id;
        let border = if active { swatch.accent } else { palette.border };
        let preview = div().w_full().h(px(83.0)).p(px(9.0)).rounded(px(11.0)).border_1()
            .border_color(rgb(border)).flex().flex_col().gap_2()
            .bg(linear_gradient(128.0, linear_color_stop(rgb(swatch.hero_start), 0.0),
                linear_color_stop(rgb(swatch.hero_end), 1.0)))
            .child(div().flex().items_center().justify_between()
                .child(div().flex().items_center().gap_1()
                    .children([swatch.accent, swatch.accent_end, swatch.muted].into_iter().map(|color|
                        div().size(px(4.0)).rounded_full().bg(rgb(color)))))
                .child(div().w(px(26.0)).h(px(3.0)).rounded_full().bg(gpui::rgba(0xffffff29))))
            .child(div().flex().gap_1().w_full().items_center()
                .children((0..4).map(|index|
                    div().h(px(24.0)).flex_1().rounded(px(4.0)).border_1()
                        .border_color(gpui::rgba(0xffffff2b))
                        .bg(gpui::rgba(if index == 0 { 0xffffff21 } else { 0xffffff0e })))))
            .child(div().h(px(4.0)).w(px(38.0)).rounded_full()
                .bg(linear_gradient(0.0, linear_color_stop(rgb(swatch.accent), 0.0),
                    linear_color_stop(rgb(swatch.accent_end), 1.0))));
        let marker = icon("theme", swatch.accent, 12.0);
        let marker = if active && !self.reduce_motion {
            marker.with_animation("active-palette-mark",
                Animation::new(std::time::Duration::from_millis(185)).with_easing(gpui::ease_in_out),
                |glyph, progress| glyph.opacity(0.4 + 0.6 * progress)).into_any_element()
        } else { marker.into_any_element() };
        div().id(theme.id).tab_stop(true).w(px(168.0)).max_w_full().min_h(px(126.0)).flex_none()
            .flex().flex_col().gap(px(5.0)).rounded(px(11.0)).cursor_pointer()
            .hover(|s| s.bg(rgb(palette.control))).focus(|s| s.bg(rgb(palette.hover)))
            .child(preview)
            .child(div().flex().items_center().justify_between().gap_1().px_1()
                .text_sm().text_color(rgb(if active { palette.text } else { palette.muted }))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(div().min_w_0().truncate().child(theme.name))
                .when(active, |el| el.child(marker)))
            .child(div().px_1().truncate().text_xs().text_color(rgb(palette.muted)).child(theme.description))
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
            .w_full().max_w(px(300.0)).h(px(32.0)).rounded(px(8.0))
            .flex().items_center().gap_2().px_2().overflow_hidden()
            .bg(rgb(p.control)).border_1().border_color(rgb(if focused { p.accent } else { p.border }))
            .cursor(gpui::CursorStyle::IBeam)
            .child(icon("search", p.dim, 15.0))
            .child(div().truncate().text_sm().text_color(rgb(if empty { p.muted } else { p.text }))
                .child(if empty { "Поиск темы (Киото, Неон, Норд…)".to_owned() } else { self.theme_search.clone() }))
            .on_click(cx.listener(|s, _, w, cx| { s.theme_search_focus.focus(w); cx.notify(); }))
            .on_key_down(cx.listener(Self::edit_theme_search))
    }

    fn settings(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let settings_nav = div().flex().flex_wrap().gap_1().p(px(6.0)).rounded(px(12.0))
            .bg(rgb(p.panel)).border_1().border_color(rgb(p.border))
            .child(text_button("settings-appearance", "Оформление", p).h(px(28.0))
                .when(self.settings_tab == SettingsTab::Appearance, |b| b.text_color(rgb(p.accent)))
                .on_click(cx.listener(|s, _, w, cx| s.open_settings(SettingsTab::Appearance, w, cx))))
            .child(text_button("settings-keys", "Клавиши", p).h(px(28.0))
                .when(self.settings_tab == SettingsTab::Keys, |b| b.text_color(rgb(p.accent)))
                .on_click(cx.listener(|s, _, w, cx| s.open_settings(SettingsTab::Keys, w, cx))))
            .child(text_button("settings-account", "Аккаунт", p).h(px(28.0))
                .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::section(Section::Account), w, cx))));
        let filter = self.theme_search.trim().to_lowercase();
        let matches: Vec<_> = themes::all().iter().filter(|theme| theme.matches(&filter)).collect();
        let appearance = || panel(p)
            .child(div().flex().items_center().gap_2().font_weight(gpui::FontWeight::SEMIBOLD)
                .child(icon("theme", p.accent, 17.0))
                .child(format!("Оформление ({} тем)", themes::all().len())))
            .child(div().flex().items_center().gap_2().flex_wrap()
                .child(self.theme_search(window, cx))
                .child(text_button("reduced-motion", if self.reduce_motion {
                    "Уменьшить движение: вкл."
                } else { "Уменьшить движение: выкл." }, p)
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_reduce_motion(cx))))
                .when(!filter.is_empty(), |d| d.child(text_button("clear-theme-filter", "Сбросить", p)
                    .on_click(cx.listener(|s, _, _, cx| { s.theme_search.clear(); cx.notify(); })))))
            .child(div().flex().flex_wrap().gap(px(12.0))
                .when(matches.is_empty(), |d| d.child(div().text_sm().text_color(rgb(p.muted)).child("Темы не найдены.")))
                .children(matches.into_iter().map(|theme| self.theme_card(theme, cx))))
            .child(div().text_size(px(12.5)).text_color(rgb(p.muted))
                .child(if !self.preferences.available() {
                    "Папка настроек недоступна: выбор действует до закрытия приложения."
                } else if self.theme_write_failed {
                    "Не удалось сохранить выбор. Изменение действует в этой сессии; повторите выбор, чтобы сохранить."
                } else {
                    "Оформление и настройка движения применяются сразу и сохраняются в GPUI."
                }));
        let body = match self.settings_tab {
            SettingsTab::Appearance => appearance(),
            SettingsTab::Keys => panel(p)
                .child(div().flex().items_center().gap_2().font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(icon("keyboard", p.accent, 17.0)).child("Горячие клавиши"))
                .children([
                    ("Поиск аниме", "Ctrl K"), ("Назад / вперёд", "Alt ← / Alt →"),
                    ("Сменить фокус", "Tab / Shift Tab"), ("Открыть эту справку", "F1"),
                ].map(|(label, key)| div().flex().items_center().justify_between().py_1()
                    .child(div().text_sm().child(label))
                    .child(div().px_2().py_1().rounded_md().text_xs().bg(rgb(p.control))
                        .text_color(rgb(p.muted)).child(key)))),
        };
        div().w_full().max_w(px(1100.0)).flex().flex_col().gap(px(18.0))
            .child(div().text_size(px(21.0)).font_weight(gpui::FontWeight::BOLD).child("Настройки"))
            .child(settings_nav).child(body).into_any_element()
    }

    fn latest_feature(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let mut frame = div().w_full().min_h(px(350.0)).rounded(px(20.0))
            .border_1().border_color(rgb(p.border)).p(px(24.0)).flex().flex_col().justify_end()
            .bg(linear_gradient(108.0,
                linear_color_stop(rgb(p.hero_start), 0.0),
                linear_color_stop(rgb(p.hero_end), 1.0)));
        if let Content::Feed(page) = &self.content {
            if let Some(title) = page.items.first() {
                let title = Box::new(title.clone());
                frame = frame
                    .child(div().mb_1().text_xs().text_color(rgb(p.accent)).child("ПОСЛЕДНИЕ ОБНОВЛЕНИЯ"))
                    .child(div().mb_3().max_w(px(780.0)).text_size(px(30.0))
                        .font_weight(gpui::FontWeight::BOLD).child(catalog::localized(&title).to_owned()))
                    .child(div().child(text_button("latest-feature", "Подробнее", p)
                        .on_click(cx.listener(move |s, _, w, cx| s.navigate(Route::Details(title.clone()), w, cx)))));
            }
        }
        frame
    }

    fn details(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let top = div().mb_3().child(text_button("details-back", "← Назад", p)
            .on_click(cx.listener(|s, _, w, cx| s.history_go(false, w, cx))));
        let body = match &self.content {
            Content::Title(title) => {
                let description = if title.detail.description.trim().is_empty() {
                    "Описание отсутствует.".to_owned()
                } else {
                    title.detail.description.clone()
                };
                let episodes = match &title.episodes {
                    Ok(rows) if !rows.is_empty() => rows.iter().map(|e| format!("Эпизод {}", e.number)).collect(),
                    Ok(_) => vec!["Нет доступных эпизодов.".into()],
                    Err(_) => vec!["Не удалось загрузить список эпизодов.".into()],
                };
                panel(p)
                    .child(div().text_2xl().font_weight(gpui::FontWeight::BOLD)
                        .child(catalog::localized(&title.detail.base).to_owned()))
                    .child(div().text_sm().text_color(rgb(p.muted)).child(description))
                    .child(div().mt_1().font_weight(gpui::FontWeight::SEMIBOLD).child("Эпизоды · метаданные"))
                    .children(episodes.into_iter().map(|line| div().text_sm().child(line)))
            }
            _ => self.message_for_content(cx),
        };
        div().child(top).child(body).into_any_element()
    }

    pub(super) fn feed(&self, section: Section, page: u32, query: &str, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let summary = if section == Section::Latest { "Последние обновления AnimeLib" } else { "Поиск и просмотр каталога AnimeLib" };
        let header = heading(section.label(), summary, p)
            .when(!query.is_empty(), |el| el.child(div().text_sm().text_color(rgb(p.accent))
                .child(format!("Поиск: {query}"))));
        let header = if section == Section::Latest && page == 1 && query.is_empty() {
            div().child(self.latest_feature(cx)).child(div().flex().items_center().gap_3().mt(px(23.0)).mb(px(16.0))
                .child(div().size(px(28.0)).rounded_md().flex().items_center().justify_center()
                    .bg(rgb(p.panel)).child(icon("spark", p.accent, 17.0)))
                .child(div().text_size(px(21.0)).font_weight(gpui::FontWeight::BOLD).child("Вся лента")))
        } else { header };
        let body = match &self.content {
            Content::Feed(data) if data.items.is_empty() => message("Ничего не найдено",
                "Попробуйте изменить запрос или открыть «Новинки».", p),
            Content::Feed(data) => {
                let grid = div().flex().flex_wrap().gap_3().children(data.items.iter().enumerate().map(|(i, entry)| {
                    let title = Box::new(entry.clone());
                    let name = catalog::localized(entry).to_owned();
                    let year = entry.release_date_string.clone().unwrap_or_default();
                    div().id(("anime-card", i)).tab_stop(true)
                        .w(px(204.0)).min_h(px(96.0)).flex().flex_col().justify_between()
                        .gap_1().p_3().rounded_lg().bg(rgb(p.panel))
                        .border_1().border_color(rgb(p.border)).cursor_pointer()
                        .hover(|s| s.bg(rgb(p.hover))).focus(|s| s.border_color(rgb(p.accent)))
                        .child(div().text_xs().text_color(rgb(p.accent)).child(year))
                        .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(name))
                        .child(div().text_xs().truncate().text_color(rgb(p.muted)).child(entry.name.clone()))
                        .on_click(cx.listener(move |s, _, w, cx| s.navigate(Route::Details(title.clone()), w, cx)))
                }));
                div().child(grid).child(div().mt_4().flex().gap_3().items_center().justify_center()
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

    fn message_for_content(&self, cx: &Context<Self>) -> Div {
        let p = self.palette();
        match &self.content {
            Content::Error(text) => message(text, "Запрос можно повторить.", p)
                .child(div().child(text_button("reload-route", "Повторить", p)
                    .on_click(cx.listener(|s, _, _, cx| s.load_route(cx))))),
            _ => message("Загрузка", "Получаем данные через общий движок AniLib.", p),
        }
    }
}
