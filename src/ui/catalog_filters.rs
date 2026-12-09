//! Native catalog layout and controls, based on CatalogPage.tsx + app.css.

use anilib_native::catalog::{CatalogRequest, CatalogSort, GenreState};
use gpui::{AnyElement, Context, Div, ElementId, KeyDownEvent, Stateful, Window, div, prelude::*, px, rgba, rgb};

use super::{
    FilterDictionaries, Palette, WindowState,
    chrome::{icon, text_button},
    routing::{Route, Section},
};

pub(super) fn stacked(width_px: f32) -> bool { width_px <= 1200.0 }

fn pill(id: impl Into<ElementId>, label: String, mark: GenreState, p: Palette) -> Stateful<Div> {
    let (fill, line) = match mark {
        GenreState::Neutral => (rgba(0xffffff09), rgb(p.border).into()),
        GenreState::Include => (rgba((p.accent << 8) | 35), rgba((p.accent << 8) | 140)),
        GenreState::Exclude => (rgba(0xff7a8a1a), rgba(0xff7a8a80)),
    };
    div().id(id).tab_stop(true).max_w_full().flex_none().flex().items_center()
        .rounded_full().px(px(10.0)).h(px(24.0)).cursor_pointer()
        .bg(fill).border_1().border_color(line)
        .text_size(px(11.5)).text_color(rgb(if mark == GenreState::Neutral { p.muted } else { p.text }))
        .when(mark == GenreState::Exclude, |d| d.line_through())
        .hover(|d| d.bg(rgb(p.hover))).focus(|d| d.border_color(rgb(p.accent)))
        .child(div().min_w_0().truncate().child(label))
}

fn flag(active: bool) -> GenreState { if active { GenreState::Include } else { GenreState::Neutral } }

fn caption(label: impl Into<gpui::SharedString>, p: Palette) -> Div {
    div().mt(px(18.0)).mb(px(9.0)).text_size(px(11.0)).font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(p.dim)).child(label.into())
}

fn chips() -> Div { div().w_full().min_w_0().flex().flex_wrap().gap(px(6.0)) }

fn control(id: impl Into<ElementId>, p: Palette) -> Stateful<Div> {
    div().id(id).tab_stop(true).h(px(30.0)).rounded(px(8.0)).px(px(10.0))
        .flex().items_center().gap_2().text_sm().cursor_pointer()
        .bg(rgb(p.control)).border_1().border_color(rgb(p.border))
        .hover(|d| d.bg(rgb(p.hover))).focus(|d| d.border_color(rgb(p.accent)))
}

fn activate(e: &KeyDownEvent) -> bool { matches!(e.keystroke.key.as_str(), "enter" | "space") }

impl WindowState {
    fn catalog_toolbar(&self, request: &CatalogRequest, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let selected = request.options.sort.unwrap_or_default();
        let asc = request.options.ascending == Some(true);
        let options = div().absolute().top(px(34.0)).right_0().min_w(px(168.0)).p_1().flex().flex_col()
            .rounded(px(10.0)).bg(gpui::rgba(0xffffff09)).border_1().border_color(rgb(p.border)).shadow_lg()
            .children(CatalogSort::ALL.into_iter().enumerate().map(|(i, sort)| {
                div().id(("catalog-sort-choice", i)).tab_stop(true).h(px(28.0)).px_2().rounded_md()
                    .flex().items_center().justify_between().gap_2().cursor_pointer().text_sm()
                    .hover(|d| d.bg(rgb(p.hover))).focus(|d| d.bg(rgb(p.hover)))
                    .child(sort.label()).when(selected == sort, |d| d.child(icon("check", p.accent, 13.0)))
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_catalog_sort(sort, w, cx)))
                    .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                        if activate(e) { cx.stop_propagation(); s.choose_catalog_sort(sort, w, cx); }
                        if e.keystroke.key == "escape" {
                            s.catalog_sort_open = false;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
            }));
        div().min_w_0().w_full().mb(px(18.0)).flex().flex_wrap().items_center().gap(px(10.0))
            .child(div().text_size(px(21.0)).font_weight(gpui::FontWeight::SEMIBOLD).child("Каталог"))
            .when(!request.query.is_empty(), |d| d.child(div().rounded_full().px(px(10.0))
                .h(px(24.0)).max_w(px(220.0)).flex().items_center().text_size(px(11.5))
                .border_1().border_color(rgba((p.accent << 8) | 140)).bg(rgba((p.accent << 8) | 35))
                .child(div().truncate().child(format!("«{}»", request.query)))))
            .child(div().flex_1())
            .child(div().relative().child(control("catalog-sort", p)
                .child(selected.label()).child(div().text_xs().text_color(rgb(p.muted)).child("⌄"))
                .on_click(cx.listener(|s, _, _, cx| { s.catalog_sort_open = !s.catalog_sort_open; cx.notify(); }))
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                    if activate(e) || e.keystroke.key == "escape" {
                        s.catalog_sort_open = e.keystroke.key != "escape" && !s.catalog_sort_open;
                        cx.stop_propagation();
                        cx.notify();
                    }
                })))
                .when(self.catalog_sort_open, |d| d.child(gpui::deferred(options).with_priority(1))))
            .child(control("catalog-order", p).size(px(30.0)).px_0().justify_center()
                .child(icon(if asc { "ascending" } else { "descending" }, p.muted, 16.0))
                .on_click(cx.listener(|s, _, w, cx| s.flip_order(w, cx)))
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                    if activate(e) { cx.stop_propagation(); s.flip_order(w, cx); }
                })))
    }

    fn choose_catalog_sort(&mut self, sort: CatalogSort, window: &mut Window, cx: &mut Context<Self>) {
        self.catalog_sort_open = false;
        self.update_catalog_options(|f| f.sort = Some(sort), window, cx);
        cx.notify();
    }

    fn flip_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_catalog_options(|f| f.ascending = Some(f.ascending != Some(true)), window, cx);
    }

    fn catalog_year_input(&self, from: bool, year: Option<i32>, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette();
        let focus = if from { &self.catalog_from_focus } else { &self.catalog_to_focus };
        let current = year.map(|n| n.to_string()).unwrap_or_default();
        let value = self.catalog_year_draft.as_ref().filter(|(field, _)| *field == from)
            .map(|(_, v)| v).unwrap_or(&current);
        let hint = if from { "от" } else { "до" };
        control(if from { "catalog-year-from" } else { "catalog-year-to" }, p)
            .flex_1().min_w_0().track_focus(focus).cursor(gpui::CursorStyle::IBeam)
            .border_color(rgb(if focus.is_focused(window) { p.accent } else { p.border }))
            .text_color(rgb(if value.is_empty() { p.muted } else { p.text }))
            .child(if value.is_empty() { hint.to_owned() } else { value.clone() })
            .on_click(cx.listener(move |s, _, w, cx| {
                let focus = if from { &s.catalog_from_focus } else { &s.catalog_to_focus };
                focus.focus(w);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| s.edit_catalog_year(from, e, w, cx)))
    }

    fn edit_catalog_year(&mut self, from: bool, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.control || k.modifiers.platform || k.modifiers.alt { return; }
        let Route::Catalog(r) = self.history.current() else { return; };
        let current = if from { r.options.year_min } else { r.options.year_max };
        let value = self.catalog_year_draft.as_ref().filter(|(field, _)| *field == from)
            .map(|(_, v)| v.clone()).unwrap_or_else(|| current.map(|n| n.to_string()).unwrap_or_default());
        let mut draft = value.clone();
        match k.key.as_str() {
            "escape" => self.catalog_year_draft = None,
            "enter" | "tab" => {
                if self.catalog_year_draft.as_ref().is_some_and(|(field, _)| *field == from) {
                    let year = if value.is_empty() { None }
                        else if let Ok(n) = value.parse::<i32>() {
                            if n >= 1950 { Some(n) } else { return; }
                        } else { return; };
                    self.catalog_year_draft = None;
                    self.update_catalog_options(|f| {
                        if from { f.year_min = year; } else { f.year_max = year; }
                    }, w, cx);
                }
                if k.key == "tab" { return; }
            }
            "backspace" => { draft.pop(); self.catalog_year_draft = Some((from, draft)); }
            "delete" => self.catalog_year_draft = Some((from, String::new())),
            _ => {
                let Some(c) = k.key_char.as_deref().filter(|c| c.len() == 1 && c.as_bytes()[0].is_ascii_digit()) else { return; };
                if draft.len() == 4 { draft.clear(); }
                draft.push_str(c);
                self.catalog_year_draft = Some((from, draft));
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn update_rating(&mut self, half_points: u8, w: &mut Window, cx: &mut Context<Self>) {
        self.update_catalog_options(|f| f.rating_half_points = (half_points > 0).then_some(half_points), w, cx);
    }

    pub(super) fn catalog_page(&self, request: &CatalogRequest, window: &Window, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let o = &request.options;
        let stack = stacked(window.viewport_size().width.into());
        let selected_rating = o.rating_half_points.unwrap_or(0);
        let genre_query = self.catalog_genre_query.to_lowercase();
        let data = match &self.filter_dictionaries { FilterDictionaries::Ready(d) => Some(d), _ => None };
        let mut filters = div().id("catalog-filters").min_w_0().flex_none().flex().flex_col()
            .p(px(18.0)).rounded(px(18.0)).border_1().border_color(rgb(p.border)).bg(rgb(p.panel))
            .when(stack, |d| d.w_full())
            .when(!stack, |d| d.w(px(270.0)).max_h(window.viewport_size().height - px(83.0)).overflow_y_scroll())
            .child(div().flex().items_center().gap_2()
                .child(div().font_weight(gpui::FontWeight::BOLD).child("Фильтры"))
                .when(o.filter_count() > 0, |d| d.child(div().rounded_full().px_2().py(px(2.0))
                    .text_size(px(11.5)).text_color(rgb(p.accent)).bg(rgba((p.accent << 8) | 35))
                    .child(o.filter_count().to_string())))
                .child(div().flex_1())
                .child(div().id("reset-catalog-filters").tab_stop(true).cursor_pointer()
                    .flex().items_center().gap_1().h(px(26.0)).px_2().rounded_md().text_xs()
                    .text_color(rgb(p.muted)).hover(|d| d.bg(rgb(p.hover))).focus(|d| d.bg(rgb(p.hover)))
                    .child(icon("reset", p.muted, 13.0)).child("Сброс")
                    .on_click(cx.listener(|s, _, w, cx| s.reset_catalog_filters(w, cx)))
                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                        if activate(e) { cx.stop_propagation(); s.reset_catalog_filters(w, cx); }
                    }))))
            .child(caption("ФОРМАТ", p))
            .child(chips().children(data.into_iter().flat_map(|d| d.types.iter())
                .filter(|e| e.id > 0 && !e.label.trim().is_empty())
                .map(|e| {
                    let id = e.id;
                    pill(("catalog-type", id as usize), e.label.clone(), flag(o.types.contains(&id)), p)
                        .on_click(cx.listener(move |s, _, w, cx| s.update_catalog_options(|f| f.toggle_format(id), w, cx)))
                        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                            if activate(e) { cx.stop_propagation(); s.update_catalog_options(|f| f.toggle_format(id), w, cx); }
                        }))
                })))
            .child(caption("СТАТУС", p))
            .child(chips().children(data.into_iter().flat_map(|d| d.status.iter())
                .filter(|e| e.id > 0 && !e.label.trim().is_empty())
                .map(|e| {
                    let id = e.id;
                    pill(("catalog-status", id as usize), e.label.clone(), flag(o.status.contains(&id)), p)
                        .on_click(cx.listener(move |s, _, w, cx| s.update_catalog_options(|f| f.toggle_status(id), w, cx)))
                        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                            if activate(e) { cx.stop_propagation(); s.update_catalog_options(|f| f.toggle_status(id), w, cx); }
                        }))
                })))
            .child(caption("ГОД ВЫХОДА", p))
            .child(div().flex().gap_2()
                .child(self.catalog_year_input(true, o.year_min, window, cx))
                .child(self.catalog_year_input(false, o.year_max, window, cx)))
            .child(caption(format!("РЕЙТИНГ ОТ {}", f32::from(selected_rating) / 2.0), p))
            .child(div().id("catalog-rating-slider").tab_stop(true).w_full().relative().h(px(18.0))
                .rounded_md().focus(|d| d.bg(rgb(p.control)))
                .child(div().absolute().left_0().right_0().top(px(6.0)).h(px(6.0)).rounded_full()
                    .bg(rgb(p.control)).child(div().h_full().w(gpui::relative(f32::from(selected_rating) / 20.0))
                        .rounded_full().bg(rgb(p.accent))))
                .child(div().absolute().top(px(2.0)).left(gpui::relative(f32::from(selected_rating) / 20.0))
                    .ml(px(-6.0)).size(px(13.0)).rounded_full().bg(rgb(p.text)))
                .child(div().absolute().inset_0().flex().children((0..=20).map(|n|
                    div().id(("catalog-rating-value", n as usize)).flex_1().h_full().cursor_pointer()
                        .on_click(cx.listener(move |s, _, w, cx| s.update_rating(n, w, cx))))))
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                    let next = match e.keystroke.key.as_str() {
                        "left" | "down" => selected_rating.saturating_sub(1),
                        "right" | "up" => (selected_rating + 1).min(20),
                        "home" => 0,
                        "end" => 20,
                        _ => return,
                    };
                    cx.stop_propagation();
                    s.update_rating(next, w, cx);
                })))
            .child(caption("ЖАНРЫ · КЛИК — ВКЛЮЧИТЬ, ЕЩЁ КЛИК — ИСКЛЮЧИТЬ", p))
            .child(control("catalog-genre-search", p).track_focus(&self.catalog_genre_focus).mb_2()
                .cursor(gpui::CursorStyle::IBeam)
                .text_color(rgb(if genre_query.is_empty() { p.muted } else { p.text }))
                .border_color(rgb(if self.catalog_genre_focus.is_focused(window) { p.accent } else { p.border }))
                .child(div().truncate().child(if genre_query.is_empty() {
                    "Найти жанр".to_owned()
                } else { self.catalog_genre_query.clone() }))
                .on_click(cx.listener(|s, _, w, cx| { s.catalog_genre_focus.focus(w); cx.notify(); }))
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| s.edit_catalog_genre_query(e, cx))))
            .child(chips().children(data.into_iter().flat_map(|d| d.genres.iter())
                .filter(|e| e.id > 0 && !e.label.trim().is_empty() && e.label.to_lowercase().contains(&genre_query))
                .map(|e| {
                    let id = e.id;
                    pill(("catalog-genre", id as usize), e.label.clone(), o.genre_state(id), p)
                        .on_click(cx.listener(move |s, _, w, cx| s.update_catalog_options(|f| f.cycle_genre(id), w, cx)))
                        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                            if activate(e) { cx.stop_propagation(); s.update_catalog_options(|f| f.cycle_genre(id), w, cx); }
                        }))
                })));
        if data.is_none() {
            filters = filters.child(match &self.filter_dictionaries {
                FilterDictionaries::Failed => div().mt_2().flex().flex_col().gap_2()
                    .child(div().text_xs().text_color(rgb(p.muted)).child("Не удалось загрузить форматы, статусы и жанры."))
                    .child(text_button("retry-filter-dictionaries", "Повторить", p)
                        .on_click(cx.listener(|s, _, _, cx| s.load_filter_dictionaries(cx)))),
                _ => div().mt_2().text_xs().text_color(rgb(p.muted)).child("Загружаем форматы, статусы и жанры…"),
            });
        }
        let results = div().min_w_0().flex_1().when(stack, |d| d.w_full())
            .child(self.catalog_toolbar(request, cx))
            .child(self.feed(Section::Catalog, request.page, &request.query, window, cx));
        div().w_full().min_w_0().flex().items_start().gap(px(20.0))
            .when(stack, |d| d.flex_col()).child(results).child(filters).into_any_element()
    }

    fn edit_catalog_genre_query(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.key == "tab" { return; }
        if (k.modifiers.control || k.modifiers.platform) && k.key == "v" {
            if let Some(value) = cx.read_from_clipboard().and_then(|entry| entry.text()) {
                let space = 80usize.saturating_sub(self.catalog_genre_query.chars().count());
                self.catalog_genre_query.extend(value.chars().filter(|c| !c.is_control()).take(space));
            }
        } else if k.modifiers.control || k.modifiers.platform || k.modifiers.alt { return; }
        else { match k.key.as_str() {
            "backspace" => { self.catalog_genre_query.pop(); }
            "escape" => self.catalog_genre_query.clear(),
            _ => {
                let Some(value) = &k.key_char else { return; };
                let space = 80usize.saturating_sub(self.catalog_genre_query.chars().count());
                self.catalog_genre_query.extend(value.chars().filter(|c| !c.is_control()).take(space));
            }
        }}
        cx.stop_propagation();
        cx.notify();
    }

    fn reset_catalog_filters(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.catalog_year_draft = None;
        self.update_catalog_options(|f| *f = f.without_filters(), w, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_breakpoint_matches_tauri() {
        for width in [320.0, 768.0, 960.0, 1024.0, 1200.0] {
            assert!(stacked(width), "{width}px");
        }
        for width in [1200.5, 1280.0, 1360.0, 1920.0] {
            assert!(!stacked(width), "{width}px");
        }
    }
}
