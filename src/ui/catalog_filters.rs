//! Native controls for the existing AniLib catalog. IDs come from the real /constants dictionary.

use std::time::Duration;

use anilib_native::catalog::{CatalogRequest, CatalogSort, GenreState};
use gpui::{Animation, AnimationExt as _, AnyElement, Context, Div, ElementId, Stateful, Window, div, prelude::*, px, rgb};

use super::{
    FilterDictionaries, Palette, WindowState,
    chrome::{icon, text_button},
    routing::Section,
};

#[derive(Clone, Copy)]
enum Mark { Plain, Included, Excluded }

const STACK_BELOW_PX: f32 = 1112.0;

fn stacked(width_px: f32) -> bool { width_px < STACK_BELOW_PX }

fn chip(
    id: impl Into<ElementId>, label: String, mark: Mark, p: Palette, animate: bool,
) -> Stateful<Div> {
    let marked = !matches!(mark, Mark::Plain);
    let accent = if matches!(mark, Mark::Excluded) { 0xff7a8a } else { p.accent };
    let tone = if marked { accent } else { p.text };
    let mut item = div().id(id).tab_stop(true).max_w_full().flex_none()
        .flex().items_center().gap_1().rounded(px(7.0)).px_2().h(px(29.0)).cursor_pointer()
        .bg(rgb(p.control)).border_1().border_color(rgb(if marked { accent } else { p.border }))
        .text_xs().text_color(rgb(tone))
        .hover(|el| el.bg(rgb(p.hover))).focus(|el| el.border_color(rgb(p.accent)));
    if marked {
        let glyph = if matches!(mark, Mark::Excluded) { "exclude" } else { "check" };
        let glyph_view = icon(glyph, accent, 12.0);
        item = item.child(if animate {
            glyph_view.with_animation(glyph, Animation::new(Duration::from_millis(140)),
                |view, t| view.opacity(0.5 + 0.5 * t))
                .into_any_element()
        } else {
            glyph_view.into_any_element()
        });
    }
    item.child(div().min_w_0().truncate().child(label))
}

fn group(glyph: &'static str, label: &'static str, p: Palette) -> Div {
    div().min_w_0().flex().flex_col().gap_2()
        .border_t_1().border_color(rgb(p.border)).pt_3()
        .child(div().flex().items_center().gap_2()
            .child(icon(glyph, p.accent, 14.0))
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(p.text)).child(label)))
}

fn row() -> Div { div().w_full().min_w_0().flex().flex_wrap().gap_1() }

fn group_pair(first: Div, second: Div, width_px: f32, stack: bool) -> Div {
    let pair = div().w_full().min_w_0().flex().gap_3();
    if stack && width_px >= 720.0 {
        pair.child(first.flex_1()).child(second.flex_1())
    } else {
        pair.flex_col().child(first).child(second)
    }
}

fn action(id: &'static str, glyph: &'static str, label: &'static str, p: Palette) -> Stateful<Div> {
    div().id(id).tab_stop(true).flex_none().cursor_pointer()
        .h(px(29.0)).rounded(px(7.0)).px_2().flex().items_center().gap_1()
        .text_xs().text_color(rgb(p.text)).bg(rgb(p.control)).border_1().border_color(rgb(p.border))
        .hover(|el| el.bg(rgb(p.hover))).focus(|el| el.border_color(rgb(p.accent)))
        .child(icon(glyph, p.muted, 13.0)).child(label)
}

fn flag(active: bool) -> Mark { if active { Mark::Included } else { Mark::Plain } }

impl WindowState {
    pub(super) fn catalog_page(&self, request: &CatalogRequest, window: &Window, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let options = &request.options;
        let animate = !self.reduce_motion && window.is_window_active();
        let width_px = window.viewport_size().width.into();
        let stack = stacked(width_px);

        let toolbar = group("sort", "Сортировка", p)
            .child(row().children(CatalogSort::ALL.into_iter().enumerate().map(|(i, sort)| {
                chip(("catalog-sort", i), sort.label().into(), flag(options.sort.unwrap_or_default() == sort), p, animate)
                    .on_click(cx.listener(move |state, _, window, cx| {
                        state.update_catalog_options(|fields| fields.sort = Some(sort), window, cx);
                    }))
            })))
            .child(div().child(action("catalog-order",
                if options.ascending == Some(true) { "ascending" } else { "descending" },
                if options.ascending == Some(true) { "По возрастанию" } else { "По убыванию" }, p)
                .on_click(cx.listener(|state, _, window, cx| {
                    state.update_catalog_options(|fields| {
                        fields.ascending = Some(fields.ascending != Some(true));
                    }, window, cx);
                }))));

        let years = group("calendar", "Год выхода", p)
            .child(row().children([
                ("Любой", None, None), ("2020 и позже", Some(2020), None),
                ("2010–2019", Some(2010), Some(2019)), ("2000–2009", Some(2000), Some(2009)),
                ("До 2000", None, Some(1999)),
            ].into_iter().enumerate().map(|(i, (label, min, max))| {
                chip(("catalog-year", i), label.into(),
                    flag(options.year_min == min && options.year_max == max), p, animate)
                    .on_click(cx.listener(move |state, _, window, cx| {
                        state.update_catalog_options(|fields| {
                            fields.year_min = min;
                            fields.year_max = max;
                        }, window, cx);
                    }))
            })));

        let ratings = group("star", "Рейтинг от", p)
            .child(row().children([
                ("Любой", None), ("7.0", Some(14)), ("7.5", Some(15)),
                ("8.0", Some(16)), ("9.0", Some(18)),
            ].into_iter().enumerate().map(|(i, (label, rating))| {
                chip(("catalog-rating", i), label.into(), flag(options.rating_half_points == rating), p, animate)
                    .on_click(cx.listener(move |state, _, window, cx| {
                        state.update_catalog_options(|fields| fields.rating_half_points = rating, window, cx);
                    }))
            })));

        let dictionaries = match &self.filter_dictionaries {
            FilterDictionaries::Ready(d) => div().flex().flex_col().gap_3()
                .child(group("layers", "Формат", p)
                    .child(row().children(d.types.iter().filter(|entry| entry.id > 0 && !entry.label.trim().is_empty()).map(|entry| {
                        let id = entry.id;
                        chip(("catalog-format", id as usize), entry.label.clone(), flag(options.types.contains(&id)), p, animate)
                            .on_click(cx.listener(move |state, _, window, cx| {
                                state.update_catalog_options(|fields| fields.toggle_format(id), window, cx);
                            }))
                    }))))
                .child(group("status", "Статус", p)
                    .child(row().children(d.status.iter().filter(|entry| entry.id > 0 && !entry.label.trim().is_empty()).map(|entry| {
                        let id = entry.id;
                        chip(("catalog-status", id as usize), entry.label.clone(), flag(options.status.contains(&id)), p, animate)
                            .on_click(cx.listener(move |state, _, window, cx| {
                                state.update_catalog_options(|fields| fields.toggle_status(id), window, cx);
                            }))
                    }))))
                .child(group("tags", "Жанры", p)
                    .child(div().text_xs().text_color(rgb(p.dim)).child("Не выбран → добавить → исключить"))
                    .child(row().children(d.genres.iter().filter(|entry| entry.id > 0 && !entry.label.trim().is_empty()).map(|entry| {
                        let id = entry.id;
                        let (label, mark) = match options.genre_state(id) {
                            GenreState::Neutral => (entry.label.clone(), Mark::Plain),
                            GenreState::Include => (entry.label.clone(), Mark::Included),
                            GenreState::Exclude => (entry.label.clone(), Mark::Excluded),
                        };
                        chip(("catalog-genre", id as usize), label, mark, p, animate)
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

        let filters = div().min_w_0().flex_none().flex().flex_col().gap_3().p_3()
            .when(stack, |panel| panel.w_full())
            .when(!stack, |panel| panel.w(px(286.0)))
            .rounded(px(13.0)).border_1().border_color(rgb(p.border)).bg(rgb(p.panel))
            .child(div().flex().flex_wrap().items_center().justify_between().gap_2()
                .child(div().flex().items_center().gap_2()
                    .child(div().size(px(29.0)).rounded(px(8.0)).flex().items_center()
                        .justify_center().bg(rgb(p.control)).child(icon("filter", p.accent, 16.0)))
                    .child(div().flex().flex_col()
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Фильтры"))
                        .child(div().text_xs().text_color(rgb(p.muted))
                            .child(format!("Выбрано: {}", options.filter_count())))))
                .child(action("reset-catalog-filters", "reset", "Сбросить", p)
                    .on_click(cx.listener(|state, _, window, cx| {
                        state.update_catalog_options(|fields| *fields = fields.without_filters(), window, cx);
                    }))))
            .child(toolbar).child(group_pair(years, ratings, width_px, stack)).child(dictionaries);
        let results = div().flex_1().min_w_0().w_full()
            .child(self.feed(Section::Catalog, request.page, &request.query, cx));
        let layout = div().w_full().min_w_0().flex().gap_4().items_start();
        if stack {
            layout.flex_col().child(filters).child(results).into_any_element()
        } else {
            layout.child(results).child(filters).into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_panel_stacks_on_small_windows_and_stays_beside_results_on_larger_windows() {
        for width in [320.0, 768.0, 960.0, 1024.0, 1111.0] {
            assert!(stacked(width), "{width}px");
        }
        for width in [1112.0, 1280.0, 1360.0, 1920.0] {
            assert!(!stacked(width), "{width}px");
        }
    }

    #[test]
    fn catalog_glyphs_exist_in_the_native_asset_registry() {
        for glyph in ["filter", "sort", "calendar", "star", "layers", "status", "tags",
            "reset", "ascending", "descending", "check", "exclude"] {
            assert!(super::super::icons::NAMES.contains(&glyph));
            assert!(super::super::icons::asset(glyph).unwrap().contains("<path"));
        }
    }
}
