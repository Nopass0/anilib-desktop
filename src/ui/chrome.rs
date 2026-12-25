//! Native title bar and navigation matched to the current AniLib surface tokens.

use gpui::{
    App, AppContext as _, Context, Div, Stateful, Window, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rgb, svg,
};
use rand::seq::SliceRandom;

use super::{
    Content, LOGO_PATH, Palette, SettingsTab, WindowState, settings_layout_geometry,
    routing::{Route, Section},
};

#[cfg(windows)]
#[path = "windows_caption.rs"]
mod windows_caption;

#[cfg(all(windows, debug_assertions))]
#[path = "titlebar_geometry.rs"]
mod titlebar_geometry;

// In ordinary builds the exact original elements are passed through. The
// runtime opt-out also converts the unchanged element into its usual dynamic
// representation, without adding a child, layout node or hitbox.
// The measured children use ParentElement::children with a single item:
// GPUI 0.2.2 dispatches IntoElement::into_any_element there, whereas child
// would wrap an existing AnyElement in an extra Drawable.
macro_rules! measured {
    ($session:ident, $key:literal, $element:expr) => {{
        #[cfg(all(windows, debug_assertions))]
        { titlebar_geometry::measure(&$session, $key, $element) }
        #[cfg(not(all(windows, debug_assertions)))]
        { $element }
    }};
}

const TITLEBAR: f32 = 40.0;
const RAIL: f32 = 58.0;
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

pub(super) fn tooltip(label: &'static str, palette: Palette) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| Hint(label, palette)).into()
}

pub(super) fn text_button(id: &'static str, label: &'static str, p: Palette) -> Stateful<Div> {
    div().id(id).tab_stop(true).cursor_pointer().px_3().h(px(30.0)).rounded(px(8.0))
        .flex().items_center().justify_center().text_sm()
        .text_color(rgb(p.text)).bg(rgb(p.control)).border_1().border_color(rgb(p.border))
        .hover(|s| s.bg(rgb(p.hover))).focus(|s| s.border_color(rgb(p.accent))).child(label)
}

pub(super) fn icon(name: &'static str, color: u32, width: f32) -> gpui::Svg {
    svg().path(name).size(px(width)).text_color(rgb(color)).flex_none()
}

fn icon_button(
    id: &'static str, glyph: &'static str, label: &'static str, p: Palette, enabled: bool,
) -> Stateful<Div> {
    div().id(id).tab_stop(enabled).size(px(26.0)).flex_none()
        .flex().items_center().justify_center().rounded(px(7.0))
        .border_1().border_color(rgb(p.chrome))
        .when(enabled, |button| button.cursor_pointer().hover(|s| s.bg(rgb(p.control)))
            .focus(|s| s.border_color(rgb(p.accent))).tooltip(tooltip(label, p)))
        .child(icon(glyph, if enabled { p.muted } else { p.dim },
            if matches!(glyph, "dice" | "keyboard") { 16.0 } else { 15.0 }))
}

#[derive(Clone, Copy)]
enum CaptionAction {
    Minimize,
    ToggleMaximize,
    Close,
}

fn window_button(
    id: &'static str, glyph: &'static str, label: &'static str, p: Palette, action: CaptionAction,
) -> Stateful<Div> {
    // Keep the controls as client hitboxes: mouse and keyboard invoke the same handler.
    let hover = if glyph == "close" { 0xe5484d } else { p.hover };
    div().id(id).tab_stop(true).w(px(44.0)).h_full().flex_none()
        .flex().items_center().justify_center().cursor_pointer()
        .border_1().border_color(rgb(p.chrome)).hover(move |s| s.bg(rgb(hover)))
        .focus(|s| s.border_color(rgb(p.accent))).tooltip(tooltip(label, p))
        .child(icon(glyph, p.muted, match glyph {
            "maximize" => 12.0,
            "restore" => 13.0,
            "close" => 17.0,
            _ => 16.0,
        }))
        .on_click(move |_, window, _cx| {
            #[cfg(windows)]
            windows_caption::activate(window, action);
            #[cfg(not(windows))]
            match action {
                CaptionAction::Minimize => window.minimize_window(),
                CaptionAction::ToggleMaximize => {
                    window.zoom_window();
                    window.refresh();
                }
                CaptionAction::Close => _cx.quit(),
            }
        })
}

fn drag_area(element: Div, _slot: usize) -> Div {
    #[cfg(windows)]
    return element.relative().child(
        gpui::canvas(|_, _, _| (), move |bounds, (), window, _| {
            windows_caption::record_drag_bounds(window, _slot, bounds);
        }).absolute().inset_0(),
    );

    #[cfg(not(windows))]
    element.on_mouse_down(gpui::MouseButton::Left, |event, window, _| {
        if event.click_count == 2 {
            window.zoom_window();
        } else if event.click_count == 1 {
            window.start_window_move();
        }
    })
}

/// Match the desktop flex contract: a zero-basis wing may grow, but its
/// non-shrinking controls and automatic min-content width take precedence.
fn titlebar_wing() -> Div {
    div().h_full().flex_1().flex_shrink_0().flex().items_center().gap_1()
}

/// Allocate up to 600px for search; when the actual wings need more room,
/// shrink search rather than letting a wing's controls overflow into it.
fn titlebar_search() -> Div {
    div().w(px(600.0)).min_w(px(0.0)).flex_initial()
}

impl WindowState {
    pub(super) fn titlebar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        #[cfg(all(windows, debug_assertions))]
        let geometry = titlebar_geometry::begin(self.settings_pair_attestation == Some(true));
        #[cfg(windows)]
        windows_caption::begin_frame(window, self.title_menu.is_none() && !self.quick_themes && !window.is_fullscreen());
        let p = self.palette();
        let search_focused = self.search_focus.is_focused(window);
        let maximized = window.is_maximized();
        let search_empty = self.search.is_empty();
        let back = self.history.can_back();
        let forward = self.history.can_forward();
        let controls = !cfg!(target_os = "macos");
        let can_pick = matches!(&self.content, Content::Feed(feed) if !feed.items.is_empty());

        let brand = drag_area(div().h_full().flex().items_center().gap(px(10.0)).mr(px(10.0)).flex_none()
            .child(img(gpui::ImageSource::Resource(gpui::Resource::Embedded(LOGO_PATH.into())))
                .size(px(20.0)).flex_none())
            .child(div().flex().text_size(px(14.0)).font_weight(gpui::FontWeight::BOLD)
                .child("Ani").child(div().text_color(rgb(p.accent)).child("Lib"))), 0);

        let search = titlebar_search().id("native-search").tab_stop(true).track_focus(&self.search_focus)
            .on_key_down(cx.listener(Self::edit_search))
            .on_click(cx.listener(|state, _, window, cx| {
                state.search_focus.focus(window);
                cx.notify();
            }))
            .h(px(28.0))
            .flex().items_center().overflow_hidden().gap_2().pl(px(10.0)).pr(px(6.0))
            .rounded(px(8.0)).bg(rgb(p.control)).border_1().hover(|s| s.bg(rgb(p.hover)))
            .border_color(rgb(if search_focused { p.accent } else { p.border }))
            .cursor(gpui::CursorStyle::IBeam)
            .child(icon("search", p.dim, 16.0))
            .child(div().min_w_0().flex_1().truncate().text_size(px(13.0))
                .text_color(rgb(if search_empty { p.dim } else { p.text }))
                .child(if search_empty { "Поиск аниме…".to_owned() } else { self.search.clone() }))
            .child(div().text_size(px(11.0)).px_1().rounded(px(6.0)).border_1()
                .border_color(rgb(p.border)).text_color(rgb(p.dim))
                .child(if search_focused { "Enter" } else { "Ctrl K" }));

        let left = titlebar_wing()
            .children(std::iter::once(measured!(geometry, "brand", brand)))
            .children(std::iter::once(measured!(geometry, "back", icon_button("history-back", "back", "Назад · Alt+←", p, back)
                .when(back, |b| b.on_click(cx.listener(|s, _, w, cx| s.history_go(false, w, cx)))))))
            .children(std::iter::once(measured!(geometry, "forward", icon_button("history-forward", "forward", "Вперёд · Alt+→", p, forward)
                .when(forward, |b| b.on_click(cx.listener(|s, _, w, cx| s.history_go(true, w, cx)))))))
            .child(drag_area(div().flex_1().min_w_0().h_full(), 1));

        let right = titlebar_wing().justify_end()
            .child(drag_area(div().flex_1().min_w_0().h_full(), 2))
            .children(std::iter::once(measured!(geometry, "random", icon_button("title-random", "dice", "Случайный тайтл с текущей страницы", p, can_pick)
                .when(can_pick, |b| b.on_click(cx.listener(|s, _, w, cx| {
                    if let Content::Feed(feed) = &s.content {
                        let title = feed.items.choose(&mut rand::thread_rng()).cloned();
                        if let Some(title) = title { s.navigate(Route::Details(Box::new(title)), w, cx); }
                    }
                }))))))
            .children(std::iter::once(measured!(geometry, "keys", icon_button("title-keys", "keyboard", "Горячие клавиши · F1", p, true)
                .on_click(cx.listener(|s, _, w, cx| s.open_settings(SettingsTab::Keys, w, cx))))))
            .children(std::iter::once(measured!(geometry, "theme", div().id("title-theme").tab_stop(true).size(px(30.0)).flex_none()
                .flex().items_center().justify_center().rounded_md().cursor_pointer()
                .hover(|el| el.bg(rgb(p.control))).tooltip(tooltip("Выбрать тему", p))
                .child(div().size(px(14.0)).rounded_full().bg(linear_gradient(120.0,
                    linear_color_stop(rgb(p.accent), 0.0),
                    linear_color_stop(rgb(p.accent_end), 1.0))))
                .on_click(cx.listener(|s, _, w, cx| s.toggle_theme_picker(w, cx))))))
            .children(std::iter::once(measured!(geometry, "guest", text_button("title-account", "", p).h(px(27.0)).gap_1().px_2().flex_none()
                .child(div().max_w(px(95.0)).truncate().child(self.account.read(cx).username().unwrap_or("Аккаунт").to_owned()))
                .child(icon(if self.account.read(cx).api().is_some() { "user-round" } else { "account" }, p.muted, 15.0))
                .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::section(Section::Account), w, cx))))))
            .when(controls, |b| {
                b.children(std::iter::once(measured!(geometry, "windowControls", div().ml_2().h_full().flex().flex_none().items_center()
                    .children(std::iter::once(measured!(geometry, "minimize", window_button("window-minimize", "minimize", "Свернуть", p,
                        CaptionAction::Minimize))))
                    .children(std::iter::once(measured!(geometry, "maximize", window_button("window-maximize",
                        if maximized { "restore" } else { "maximize" },
                        if maximized { "Восстановить" } else { "Развернуть" }, p,
                        CaptionAction::ToggleMaximize))))
                    .children(std::iter::once(measured!(geometry, "close", window_button("window-close", "close", "Закрыть", p,
                        CaptionAction::Close)))))))
            });

        let bar = div().relative().h(px(TITLEBAR)).flex_none().flex().items_center().gap_3().pl_3()
            .bg(rgb(p.chrome)).border_b_1().border_color(rgb(p.border))
            .children(std::iter::once(measured!(geometry, "left", left)))
            .children(std::iter::once(measured!(geometry, "searchBox", search)))
            .children(std::iter::once(measured!(geometry, "right", right)))
            .child(div().absolute().bottom_0().left_0().w_full().h(px(1.0)).flex().justify_center()
                .child(div().w_2_3().h_full().bg(linear_gradient(90.0,
                    linear_color_stop(gpui::rgba(p.accent << 8), 0.0),
                    linear_color_stop(gpui::rgba((p.accent_end << 8) | 0x18), 1.0)))));
        measured!(geometry, "titlebar", bar)
    }

    fn nav_item(&self, section: Section, glyph: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette();
        let active = self.history.current().active() == Some(section);
        div().id(glyph).tab_stop(true).size(px(40.0)).flex_none().relative()
            .flex().items_center().justify_center().rounded(px(10.0))
            .when(active, |b| b.bg(rgb(p.panel)))
            .hover(|s| s.bg(rgb(p.hover))).focus(|s| s.bg(rgb(p.hover))).active(|s| s.bg(rgb(p.control)))
            .cursor_pointer().tooltip(tooltip(section.label(), p))
            .child(icon(glyph, if active { p.accent } else { p.dim }, 19.0))
            .when(active, |b| b.child(div().absolute().top(px(10.0)).left(px(-10.0))
                .w(px(3.0)).h(px(18.0)).rounded_full().bg(rgb(p.accent))))
            .on_click(cx.listener(move |s, _, w, cx| {
                if section == Section::Settings {
                    s.open_settings(SettingsTab::Appearance, w, cx);
                } else {
                    s.navigate(Route::section(section), w, cx);
                }
            }))
    }

    pub(super) fn rail(&self, cx: &Context<Self>, _layout: &settings_layout_geometry::Session) -> Stateful<Div> {
        div().id("rail").w(px(RAIL)).h_full().min_h_0().flex_none().flex().flex_col()
            .items_center().overflow_y_scroll().gap(px(6.0)).pt(px(14.0)).pb(px(12.0))
            .children(NAV.iter().map(|&(section, glyph)| self.nav_item(section, glyph, cx)))
            .child(div().flex_1().min_h_2())
            .children(std::iter::once(layout_measured!(_layout, Some("railSettings"),
                self.nav_item(Section::Settings, "settings", cx))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_flex_contract_uses_intrinsic_wings_and_shrinkable_search() {
        let mut wing = titlebar_wing();
        let style = wing.style();
        assert_eq!(style.flex_grow, Some(1.0));
        assert_eq!(style.flex_shrink, Some(0.0));
        assert_eq!(style.flex_basis, Some(gpui::relative(0.0).into()));
        // Unset means GPUI Style's automatic minimum, not an explicit zero.
        assert_eq!(style.min_size.width, None);

        let mut search = titlebar_search();
        let style = search.style();
        assert_eq!(style.flex_grow, Some(0.0));
        assert_eq!(style.flex_shrink, Some(1.0));
        assert_eq!(style.flex_basis, Some(gpui::Length::Auto));
        assert_eq!(style.size.width, Some(px(600.0).into()));
        assert_eq!(style.min_size.width, Some(px(0.0).into()));
    }
}
