//! Native page views. Unsupported product sections are explicitly labeled.

use anilib_native::catalog;
use gpui::{AnyElement, Context, Div, Stateful, div, linear_color_stop, linear_gradient, prelude::*, px, rgb};

use super::{
    Appearance, Content, Palette, SettingsTab, WindowState,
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
    pub(super) fn page(&self, cx: &Context<Self>) -> Stateful<Div> {
        let id = ("section-scroll", self.generation as usize);
        div().id(id).h_full().min_h_0().min_w_0().flex_1().overflow_y_scroll()
            .pt(px(18.0)).pr(px(24.0)).pb(px(48.0)).pl(px(8.0))
            .child(div().mx_auto().w_full().max_w(px(1640.0)).child(match self.history.current() {
                Route::Static(Section::Settings) => self.settings(cx),
                Route::Static(Section::Account) => self.render_account(cx),
                Route::Static(section) => self.unavailable(*section),
                Route::Details(_) => self.details(cx),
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
            Section::Downloads => "Сетевой движок сохранён, но управление загрузками пока не подключено.",
            _ => "Этот раздел пока не перенесён.",
        };
        div().child(heading(section.label(), "Экспериментальная сборка GPUI", p))
            .child(message("В разработке", description, p)).into_any_element()
    }

    fn theme_card(
        &self, id: &'static str, title: &'static str, note: &'static str,
        appearance: Appearance, cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette();
        let swatch = appearance.palette();
        let active = appearance == self.appearance;
        div().id(id).tab_stop(true).w(px(168.0)).h(px(92.0)).flex_none()
            .rounded(px(12.0)).border_1().border_color(rgb(if active { p.accent } else { p.border }))
            .bg(linear_gradient(132.0, linear_color_stop(rgb(swatch.background), 0.0),
                linear_color_stop(rgb(swatch.control), 1.0)))
            .flex().flex_col().justify_end().gap_1().p_3().cursor_pointer()
            .hover(|el| el.border_color(rgb(p.muted))).focus(|el| el.border_color(rgb(p.accent)))
            .child(div().flex().items_center().justify_between().text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD).child(title)
                .child(div().size(px(8.0)).rounded_full().bg(rgb(swatch.accent))))
            .child(div().text_xs().text_color(rgb(p.muted)).child(note))
            .on_click(cx.listener(move |s, _, _, cx| { s.appearance = appearance; cx.notify(); }))
    }

    fn settings(&self, cx: &Context<Self>) -> AnyElement {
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
        let body = match self.settings_tab {
            SettingsTab::Appearance => panel(p)
                .child(div().flex().items_center().gap_2().font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(icon("theme", p.accent, 17.0)).child("Оформление"))
                .child(div().flex().flex_wrap().gap(px(14.0))
                    .child(self.theme_card("theme-graphite", "Графит", "Стандартная тёмная", Appearance::Graphite, cx))
                    .child(self.theme_card("theme-midnight", "Полночь", "Холодная тёмная", Appearance::Midnight, cx)))
                .child(div().text_size(px(12.5)).text_color(rgb(p.muted))
                    .child("В версии GPUI пока две темы. Выбор действует до закрытия приложения.")),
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
                linear_color_stop(rgb(if self.appearance == Appearance::Graphite { 0x2f2636 } else { 0x252340 }), 0.0),
                linear_color_stop(rgb(if self.appearance == Appearance::Graphite { 0x20262c } else { 0x1c2c41 }), 1.0)));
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

    fn feed(&self, section: Section, page: u32, query: &str, cx: &Context<Self>) -> AnyElement {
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
