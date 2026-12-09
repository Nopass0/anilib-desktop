//! Title bar and left navigation rail built from native GPUI elements.

use gpui::{
    App, AppContext as _, Context, Div, MouseButton, Stateful, Window, WindowControlArea, div, img,
    prelude::*, px, rgb, svg,
};

use super::{
    Appearance, LOGO_PATH, Palette, WindowState,
    routing::{Route, Section},
};

const NAV: &[(Section, &str)] = &[
    (Section::Latest, "home"), (Section::Catalog, "catalog"), (Section::Lists, "lists"),
    (Section::Stats, "stats"), (Section::Moments, "moments"), (Section::Clips, "clips"),
    (Section::Downloads, "downloads"),
];

struct Hint(&'static str, Palette);

impl gpui::Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px_2().py_1().rounded_md().border_1().border_color(rgb(self.1.border))
            .bg(rgb(self.1.panel)).text_color(rgb(self.1.text)).text_xs().child(self.0)
    }
}

fn tooltip(label: &'static str, palette: Palette) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| Hint(label, palette)).into()
}

pub(super) fn text_button(id: &'static str, label: &'static str, p: Palette) -> Stateful<Div> {
    div().id(id).tab_stop(true).cursor_pointer().px_3().py_2().rounded_md().text_sm()
        .text_color(rgb(p.text)).bg(rgb(p.panel)).border_1().border_color(rgb(p.border))
        .hover(|s| s.bg(rgb(p.hover))).focus(|s| s.border_color(rgb(p.accent)))
        .child(label)
}

fn icon(name: &'static str, color: u32, width: f32) -> gpui::Svg {
    svg().path(name).size(px(width)).text_color(rgb(color)).flex_none()
}

fn icon_button(
    id: &'static str, glyph: &'static str, label: &'static str, p: Palette, enabled: bool,
) -> Stateful<Div> {
    div().id(id).tab_stop(enabled)
        .size(px(32.0)).flex_none().flex().items_center().justify_center()
        .rounded_md().border_1().border_color(rgb(p.chrome))
        .when(enabled, |button| button.cursor_pointer()
            .hover(|s| s.bg(rgb(if id == "window-close" { 0xb63246 } else { p.hover })))
            .focus(|s| s.border_color(rgb(p.accent)))
            .tooltip(tooltip(label, p)))
        .child(icon(glyph, if enabled { p.text } else { 0x66666c }, 16.0))
}

fn drag_area(element: Div) -> Div {
    if cfg!(target_os = "windows") {
        element.window_control_area(WindowControlArea::Drag)
    } else {
        element.on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
    }
}

impl WindowState {
    pub(super) fn titlebar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let search_focused = self.search_focus.is_focused(window);
        let maximized = window.is_maximized();
        let search_empty = self.search.is_empty();
        let back = self.history.can_back();
        let forward = self.history.can_forward();

        let brand = drag_area(div().h_full().flex().items_center().gap_2().flex_none()
            .child(img(gpui::ImageSource::Resource(gpui::Resource::Embedded(LOGO_PATH.into()))).size(px(24.0)).flex_none())
            .child(div().flex().text_sm().font_weight(gpui::FontWeight::SEMIBOLD)
                .child("Ani").child(div().text_color(rgb(p.accent)).child("Lib"))));

        let search = div().id("native-search").tab_stop(true).track_focus(&self.search_focus)
            .on_key_down(cx.listener(Self::edit_search))
            .on_click(cx.listener(|state, _, window, cx| {
                state.search_focus.focus(window);
                cx.notify();
            }))
            .h(px(30.0)).flex_1().min_w(px(100.0)).max_w(px(420.0))
            .flex().items_center().overflow_hidden().gap_2().px_2()
            .rounded_md().bg(rgb(p.background)).border_1()
            .border_color(rgb(if search_focused { p.accent } else { p.border }))
            .cursor(gpui::CursorStyle::IBeam)
            .child(icon("search", p.muted, 15.0))
            .child(div().min_w_0().flex_1().truncate().text_sm()
                .text_color(rgb(if search_empty { p.muted } else { p.text }))
                .child(if search_empty { "Поиск по AniLib".to_owned() } else { self.search.clone() }))
            .child(div().text_xs().text_color(rgb(p.muted)).child(if search_focused { "Enter" } else { "Ctrl+L" }));

        div().h(px(46.0)).flex_none().flex().items_center().gap_2().px_3()
            .bg(rgb(p.chrome)).border_b_1().border_color(rgb(p.border))
            .child(brand)
            .child(icon_button("history-back", "back", "Назад · Alt+←", p, back)
                .when(back, |b| b.on_click(cx.listener(|s, _, w, cx| s.history_go(false, w, cx)))))
            .child(icon_button("history-forward", "forward", "Вперёд · Alt+→", p, forward)
                .when(forward, |b| b.on_click(cx.listener(|s, _, w, cx| s.history_go(true, w, cx)))))
            .child(drag_area(div().flex_1().h_full()))
            .child(search)
            .child(drag_area(div().flex_1().h_full()))
            .child(icon_button("title-theme", "theme", "Переключить тему", p, true)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.appearance = match s.appearance { Appearance::Graphite => Appearance::Midnight, Appearance::Midnight => Appearance::Graphite };
                    cx.notify();
                })))
            .child(icon_button("title-account", "account", "Аккаунт", p, true)
                .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::section(Section::Account), w, cx))))
            .when(!cfg!(target_os = "macos"), |b| {
                b.child(div().ml_1().flex().flex_none().items_center().gap_0p5()
                    .child(icon_button("window-minimize", "minimize", "Свернуть", p, true)
                        .on_click(|_, w, _| w.minimize_window()))
                    .child(icon_button("window-maximize",
                        if maximized { "restore" } else { "maximize" },
                        if maximized { "Восстановить" } else { "Развернуть" }, p, true)
                        .on_click(|_, w, _| { w.zoom_window(); w.refresh(); }))
                    .child(icon_button("window-close", "close", "Закрыть", p, true)
                        .on_click(|_, w, _| w.remove_window())))
            })
    }

    fn nav_item(&self, section: Section, glyph: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette();
        let active = self.history.current().active() == Some(section);
        div().id(glyph).tab_stop(true).w_full().h(px(55.0)).flex_none()
            .flex().flex_col().items_center().justify_center().gap_1().rounded_md()
            .border_1().border_color(rgb(if active { p.border } else { p.chrome }))
            .bg(rgb(if active { p.panel } else { p.chrome }))
            .text_xs().text_color(rgb(if active { p.accent } else { p.muted }))
            .hover(|s| s.bg(rgb(p.hover))).focus(|s| s.border_color(rgb(p.accent)))
            .cursor_pointer()
            .child(icon(glyph, if active { p.accent } else { p.muted }, 18.0))
            .child(div().max_w_full().truncate().child(section.label()))
            .on_click(cx.listener(move |s, _, w, cx| s.navigate(Route::section(section), w, cx)))
    }

    pub(super) fn rail(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette();
        div().id("rail").w(px(104.0)).h_full().min_h_0().flex_none().flex().flex_col()
            .overflow_y_scroll().gap_1().p_2()
            .bg(rgb(p.chrome)).border_r_1().border_color(rgb(p.border))
            .children(NAV.iter().map(|&(section, glyph)| self.nav_item(section, glyph, cx)))
            .child(div().flex_1().min_h_2())
            .child(self.nav_item(Section::Settings, "settings", cx))
    }
}
