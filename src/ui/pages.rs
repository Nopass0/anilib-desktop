//! Native page views. Unsupported product sections are explicitly labeled.

use anilib_native::catalog;
use gpui::{AnyElement, Context, Div, Stateful, div, prelude::*, px, rgb};

use super::{
    Appearance, Content, Palette, WindowState,
    chrome::text_button,
    routing::{Route, Section},
};

fn heading(title: &'static str, subtitle: &'static str, p: Palette) -> Div {
    div().flex().flex_col().gap_1().mb_5()
        .child(div().text_2xl().font_weight(gpui::FontWeight::BOLD).child(title))
        .child(div().text_sm().text_color(rgb(p.muted)).child(subtitle))
}

fn panel(p: Palette) -> Div {
    div().flex().flex_col().gap_3().rounded_lg().p_4()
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
            .p_5()
            .child(match self.history.current() {
                Route::Static(Section::Settings) => self.settings(cx),
                Route::Static(Section::Account) => self.render_account(cx),
                Route::Static(section) => self.unavailable(*section),
                Route::Details(_) => self.details(cx),
                Route::Feed { section, page, query } => self.feed(*section, *page, query, cx),
            })
    }

    pub(crate) fn render_account(&self, _: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let page = div()
            .child(heading("Аккаунт", "Учётная запись AniLib", p));
        if let Some(account) = &self.account {
            page.child(account.clone()).into_any_element()
        } else {
            page.child(message("Гостевой режим", "В этой сборке провайдер входа ещё не подключён.", p))
                .into_any_element()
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

    fn settings(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        div().child(heading("Настройки", "Оформление нативного окна", p))
            .child(panel(p)
                .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD).child("Тема"))
                .child(div().text_sm().text_color(rgb(p.muted))
                    .child("Тема применяется сразу и действует до закрытия приложения."))
                .child(div().flex().gap_2()
                    .child(text_button("theme-graphite", if self.appearance == Appearance::Graphite { "● Графит" } else { "Графит" }, p)
                        .on_click(cx.listener(|s, _, _, cx| { s.appearance = Appearance::Graphite; cx.notify(); })))
                    .child(text_button("theme-midnight", if self.appearance == Appearance::Midnight { "● Полночь" } else { "Полночь" }, p)
                        .on_click(cx.listener(|s, _, _, cx| { s.appearance = Appearance::Midnight; cx.notify(); })))))
            .into_any_element()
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
