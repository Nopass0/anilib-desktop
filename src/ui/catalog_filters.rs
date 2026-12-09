//! Native controls for the existing AniLib catalog. IDs come from the real /constants dictionary.

use anilib_native::catalog::{CatalogRequest, CatalogSort, GenreState};
use gpui::{AnyElement, Context, Div, ElementId, Stateful, div, prelude::*, px, rgb};

use super::{
    FilterDictionaries, Palette, WindowState,
    chrome::text_button,
    routing::Section,
};

#[derive(Clone, Copy)]
enum Mark { Plain, Included, Excluded }

fn chip(
    id: impl Into<ElementId>, label: String, mark: Mark, p: Palette,
) -> Stateful<Div> {
    let marked = !matches!(mark, Mark::Plain);
    let accent = if matches!(mark, Mark::Excluded) { 0xff7a8a } else { p.accent };
    div().id(id).tab_stop(true).max_w_full().flex_none()
        .flex().items_center().rounded(px(7.0)).px_2().h(px(26.0)).cursor_pointer()
        .bg(rgb(p.control)).border_1().border_color(rgb(if marked { accent } else { p.border }))
        .text_xs().text_color(rgb(if marked { accent } else { p.muted }))
        .hover(|el| el.bg(rgb(p.hover))).focus(|el| el.border_color(rgb(p.accent)))
        .child(div().truncate().child(label))
}

fn group(label: &'static str, p: Palette) -> Div {
    div().flex().flex_col().gap_1()
        .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(p.text)).child(label))
}

fn row() -> Div { div().flex().flex_wrap().gap_1() }

fn flag(active: bool) -> Mark { if active { Mark::Included } else { Mark::Plain } }

impl WindowState {
    pub(super) fn catalog_page(&self, request: &CatalogRequest, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let options = &request.options;

        let toolbar = group("Сортировка", p)
            .child(row().children(CatalogSort::ALL.into_iter().enumerate().map(|(i, sort)| {
                chip(("catalog-sort", i), sort.label().into(), flag(options.sort.unwrap_or_default() == sort), p)
                    .on_click(cx.listener(move |state, _, window, cx| {
                        state.update_catalog_options(|fields| fields.sort = Some(sort), window, cx);
                    }))
            })))
            .child(div().child(text_button("catalog-order",
                if options.ascending == Some(true) { "↑ По возрастанию" } else { "↓ По убыванию" }, p)
                .on_click(cx.listener(|state, _, window, cx| {
                    state.update_catalog_options(|fields| {
                        fields.ascending = Some(fields.ascending != Some(true));
                    }, window, cx);
                }))));

        let years = group("Год выхода", p)
            .child(row().children([
                ("Любой", None, None), ("2020 и позже", Some(2020), None),
                ("2010–2019", Some(2010), Some(2019)), ("2000–2009", Some(2000), Some(2009)),
                ("До 2000", None, Some(1999)),
            ].into_iter().enumerate().map(|(i, (label, min, max))| {
                chip(("catalog-year", i), label.into(),
                    flag(options.year_min == min && options.year_max == max), p)
                    .on_click(cx.listener(move |state, _, window, cx| {
                        state.update_catalog_options(|fields| {
                            fields.year_min = min;
                            fields.year_max = max;
                        }, window, cx);
                    }))
            })));

        let ratings = group("Рейтинг от", p)
            .child(row().children([
                ("Любой", None), ("7.0", Some(14)), ("7.5", Some(15)),
                ("8.0", Some(16)), ("9.0", Some(18)),
            ].into_iter().enumerate().map(|(i, (label, rating))| {
                chip(("catalog-rating", i), label.into(), flag(options.rating_half_points == rating), p)
                    .on_click(cx.listener(move |state, _, window, cx| {
                        state.update_catalog_options(|fields| fields.rating_half_points = rating, window, cx);
                    }))
            })));

        let dictionaries = match &self.filter_dictionaries {
            FilterDictionaries::Ready(d) => div().flex().flex_col().gap_3()
                .child(group("Формат", p)
                    .child(row().children(d.types.iter().filter(|entry| entry.id > 0 && !entry.label.trim().is_empty()).map(|entry| {
                        let id = entry.id;
                        chip(("catalog-format", id as usize), entry.label.clone(), flag(options.types.contains(&id)), p)
                            .on_click(cx.listener(move |state, _, window, cx| {
                                state.update_catalog_options(|fields| fields.toggle_format(id), window, cx);
                            }))
                    }))))
                .child(group("Статус", p)
                    .child(row().children(d.status.iter().filter(|entry| entry.id > 0 && !entry.label.trim().is_empty()).map(|entry| {
                        let id = entry.id;
                        chip(("catalog-status", id as usize), entry.label.clone(), flag(options.status.contains(&id)), p)
                            .on_click(cx.listener(move |state, _, window, cx| {
                                state.update_catalog_options(|fields| fields.toggle_status(id), window, cx);
                            }))
                    }))))
                .child(group("Жанры", p)
                    .child(div().text_xs().text_color(rgb(p.dim)).child("Не выбран → добавить → исключить"))
                    .child(row().children(d.genres.iter().filter(|entry| entry.id > 0 && !entry.label.trim().is_empty()).map(|entry| {
                        let id = entry.id;
                        let (label, mark) = match options.genre_state(id) {
                            GenreState::Neutral => (entry.label.clone(), Mark::Plain),
                            GenreState::Include => (format!("+ {}", entry.label), Mark::Included),
                            GenreState::Exclude => (format!("− {}", entry.label), Mark::Excluded),
                        };
                        chip(("catalog-genre", id as usize), label, mark, p)
                            .on_click(cx.listener(move |state, _, window, cx| {
                                state.update_catalog_options(|fields| fields.cycle_genre(id), window, cx);
                            }))
                    })))),
            FilterDictionaries::Failed => div().flex().flex_col().gap_1()
                .child(div().text_xs().text_color(rgb(p.muted)).child("Не удалось загрузить форматы, статусы и жанры."))
                .child(div().child(text_button("retry-filter-dictionaries", "Повторить", p)
                    .on_click(cx.listener(|state, _, _, cx| state.load_filter_dictionaries(cx))))),
            _ => div().text_xs().text_color(rgb(p.muted)).child("Загружаем форматы, статусы и жанры…"),
        };

        let filters = div().w(px(266.0)).flex_none().flex().flex_col().gap_3().p_3()
            .rounded(px(12.0)).border_1().border_color(rgb(p.border)).bg(rgb(p.panel))
            .child(div().flex().items_center().justify_between().gap_1()
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("Фильтры · {}", options.filter_count())))
                .child(text_button("reset-catalog-filters", "Сброс", p)
                    .on_click(cx.listener(|state, _, window, cx| {
                        state.update_catalog_options(|fields| *fields = fields.without_filters(), window, cx);
                    }))))
            .child(toolbar).child(years).child(ratings).child(dictionaries);

        div().flex().gap_4().items_start()
            .child(div().flex_1().min_w_0().child(self.feed(Section::Catalog, request.page, &request.query, cx)))
            .child(filters).into_any_element()
    }
}
