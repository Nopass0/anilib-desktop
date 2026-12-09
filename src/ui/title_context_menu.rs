//! Native context actions for title cards. The popup lives above the scrolling page.

use std::rc::Rc;

use anilib_native::{api::models::AnimeSummary, catalog};
use gpui::{
    BoxShadow, ClipboardItem, Context, Div, FocusHandle, KeyDownEvent, MouseButton, Pixels, Point,
    ScrollHandle, Stateful, TextRun, Window, div, font, point, prelude::*, px, rgb, rgba,
};

use super::{WindowState, chrome::icon, routing::Route};

const MARGIN: f32 = 8.0;
// Tauri .ctx-menu and its rows use a 1.5 line height, with 5px padding
// inside the 1px border. Keep these separate from viewport clamping.
const MIN_WIDTH: f32 = 200.0;
const MAX_WIDTH: f32 = 300.0;
const HEADER_SIZE: f32 = 10.5;
const LABEL_SIZE: f32 = 12.5;
const HEADER: f32 = HEADER_SIZE * 1.5 + 8.0;
const ROW: f32 = LABEL_SIZE * 1.5 + 14.0;
const SEPARATOR: f32 = 9.0;
const PADDING: f32 = 5.0;
const ITEM_INSET: f32 = 9.0;
const ICON: f32 = 14.0;
const ICON_GAP: f32 = 10.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Open,
    CopyName,
    CopyLink,
    OpenWebsite,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Открыть тайтл",
            Self::CopyName => "Копировать название",
            Self::CopyLink => "Копировать ссылку",
            Self::OpenWebsite => "Открыть на сайте",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Open | Self::OpenWebsite => "external-link",
            Self::CopyName => "copy",
            Self::CopyLink => "link",
        }
    }
}

pub(super) struct TitleContextMenu {
    title: Rc<AnimeSummary>,
    name: String,
    header: String,
    link: Option<url::Url>,
    actions: &'static [Action],
    selected: usize,
    anchor: Point<Pixels>,
    restore_focus: Option<FocusHandle>,
}

fn website(slug: &str) -> Option<url::Url> {
    // Keep the origin constant and treat the API slug as a single path segment.
    let slug = slug.trim();
    if slug.is_empty() || matches!(slug, "." | "..") {
        return None;
    }
    let mut link = url::Url::parse("https://v5.animelib.org/ru/anime/").ok()?;
    link.path_segments_mut().ok()?.pop_if_empty().push(slug);
    Some(link)
}

fn actions(link: bool) -> &'static [Action] {
    if link {
        &[Action::Open, Action::CopyName, Action::CopyLink, Action::OpenWebsite]
    } else {
        &[Action::Open, Action::CopyName]
    }
}

fn fit_popup(origin: f32, viewport: f32, extent: f32) -> f32 {
    let inset = MARGIN.min((viewport - extent).max(0.0) / 2.0);
    origin.clamp(inset, (viewport - extent - inset).max(inset))
}

/// The banner routes right clicks from its art/heading to the same menu as the
/// keyboard shortcut on its primary button, without taking over slide clicks.
pub(super) fn right_click<E: InteractiveElement>(
    element: E,
    title: Rc<AnimeSummary>,
    external: bool,
    cx: &Context<WindowState>,
) -> E {
    element.on_mouse_down(MouseButton::Right, cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| {
        cx.stop_propagation();
        s.show_title_menu(&title, external, e.position, w, cx);
    }))
}

/// Share normal activation and keyboard context-menu invocation between title cards.
pub(super) fn card_activation(
    element: Stateful<Div>,
    title: Rc<AnimeSummary>,
    external: bool,
    cx: &Context<WindowState>,
) -> Stateful<Div> {
    let bounds = ScrollHandle::new();
    let mouse_title = title.clone();
    element.focusable().tab_stop(true).track_scroll(&bounds)
        .on_click(cx.listener(move |s, _, w, cx| {
            s.navigate(Route::Details(Box::new((*mouse_title).clone())), w, cx);
        }))
        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
            let key = &e.keystroke;
            let mods = key.modifiers;
            if e.is_held || mods.alt || mods.control || mods.platform {
                return;
            }
            match key.key.as_str() {
                "enter" | "space" if !mods.shift => {
                    cx.stop_propagation();
                    s.navigate(Route::Details(Box::new((*title).clone())), w, cx);
                }
                "f10" if mods.shift => {
                    cx.stop_propagation();
                    let anchor = bounds.bounds();
                    s.show_title_menu(
                        &title, external, point(anchor.left(), anchor.bottom()), w, cx,
                    );
                }
                _ => {}
            }
        }))
}

pub(super) fn title_card(
    element: Stateful<Div>,
    title: &AnimeSummary,
    external: bool,
    cx: &Context<WindowState>,
) -> Stateful<Div> {
    let title = Rc::new(title.clone());
    card_activation(right_click(element, title.clone(), external, cx), title, external, cx)
}

impl WindowState {
    fn show_title_menu(
        &mut self,
        title: &Rc<AnimeSummary>,
        external: bool,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let restore_focus = window.focused(cx);
        let link = if external { website(&title.slug_url) } else { None };
        let name = catalog::localized(title).to_owned();
        let header: String = name.chars().take(200).map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
        self.title_menu = Some(TitleContextMenu {
            title: title.clone(),
            name,
            header,
            actions: actions(link.is_some()),
            link,
            selected: 0,
            anchor,
            restore_focus,
        });
        self.title_menu_focus.focus(window);
        cx.notify();
    }

    fn dismiss_title_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<TitleContextMenu> {
        let menu = self.title_menu.take()?;
        menu.restore_focus.as_ref().unwrap_or(&self.page_focus).focus(window);
        cx.notify();
        Some(menu)
    }

    fn run_title_action(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.dismiss_title_menu(window, cx) else { return; };
        match menu.actions.get(index) {
            Some(Action::Open) => self.navigate(Route::Details(Box::new((*menu.title).clone())), window, cx),
            Some(Action::CopyName) => cx.write_to_clipboard(ClipboardItem::new_string(menu.name)),
            Some(Action::CopyLink) => {
                if let Some(link) = menu.link {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()));
                }
            }
            Some(Action::OpenWebsite) => {
                if let Some(link) = menu.link {
                    cx.open_url(link.as_str());
                }
            }
            None => {}
        }
    }

    fn title_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.title_menu.as_mut() else { return; };
        cx.stop_propagation();
        let selected = menu.selected;
        let count = menu.actions.len();
        let key = &event.keystroke;
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
            return;
        }
        menu.selected = match key.key.as_str() {
            "escape" => { self.dismiss_title_menu(window, cx); return; }
            "enter" | "space" if !event.is_held => {
                self.run_title_action(selected, window, cx);
                return;
            }
            "up" => (selected + count - 1) % count,
            "down" => (selected + 1) % count,
            "tab" if key.modifiers.shift => (selected + count - 1) % count,
            "tab" => (selected + 1) % count,
            "home" => 0,
            "end" => count - 1,
            _ => return,
        };
        cx.notify();
    }

    pub(super) fn title_menu_overlay(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let menu = self.title_menu.as_ref()?;
        let p = self.palette();
        let viewport = window.viewport_size();
        let vw = f32::from(viewport.width);
        let vh = f32::from(viewport.height);
        let menu_font = font(crate::native_fonts::family(cx));
        let measure = |text: &str, font_size: f32| {
            let run = TextRun {
                len: text.len(),
                font: menu_font.clone(),
                color: rgb(p.text).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            f32::from(window.text_system().shape_line(text.to_owned().into(), px(font_size), &[run], None).width)
        };
        let mut text_width = measure(&menu.header, HEADER_SIZE);
        for action in menu.actions {
            text_width = text_width.max(measure(action.label(), LABEL_SIZE) + ICON + ICON_GAP);
        }
        let frame_inset = (PADDING + 1.0) * 2.0;
        let width = (text_width.ceil() + ITEM_INSET * 2.0 + frame_inset)
            .clamp(MIN_WIDTH, MAX_WIDTH).min(vw);
        let height = HEADER + ROW * menu.actions.len() as f32 + SEPARATOR + frame_inset;
        let location = point(
            px(fit_popup(f32::from(menu.anchor.x), vw, width)),
            px(fit_popup(f32::from(menu.anchor.y), vh, height)),
        );
        let actions = menu.actions.iter().copied().enumerate().flat_map(|(i, action)| {
            let divider = (i == 1).then(|| div().h(px(1.0)).flex_none()
                .mx(px(6.0)).my(px(4.0)).bg(rgb(p.border)).into_any_element());
            let button = div().id(("title-menu-item", i)).h(px(ROW)).flex_none().px(px(ITEM_INSET))
                .flex().items_center().gap(px(ICON_GAP)).rounded(px(7.0)).cursor_pointer()
                .text_size(px(LABEL_SIZE)).line_height(px(LABEL_SIZE * 1.5))
                .when(i == menu.selected, |d| d.bg(rgba(0xffffff14)))
                .hover(|d| d.bg(rgba(0xffffff14)))
                .child(icon(action.icon(), p.muted, ICON))
                .child(div().min_w_0().truncate().child(action.label()))
                .on_hover(cx.listener(move |s, hovered, _, cx| {
                    if *hovered && let Some(menu) = s.title_menu.as_mut() && menu.selected != i {
                        menu.selected = i;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |s, _, w, cx| s.run_title_action(i, w, cx)));
            [divider, Some(button.into_any_element())].into_iter().flatten()
        });

        // Keep popup and shield as siblings. Occlusion ensures the same outside
        // click cannot activate an underlying card or other GPUI control.
        Some(div().absolute().top_0().left_0().size_full()
            .child(div().absolute().top_0().left_0().size_full().occlude()
                .on_any_mouse_down(cx.listener(|s, _, w, cx| {
                    s.dismiss_title_menu(w, cx);
                    cx.stop_propagation();
                })))
            .child(div().id("title-context-menu").absolute().left(location.x).top(location.y)
                .w(px(width)).h(px(height.min(vh))).occlude()
                .track_focus(&self.title_menu_focus).on_key_down(cx.listener(Self::title_menu_key))
                .flex().flex_col().p(px(PADDING)).rounded(px(11.0))
                .border_1().border_color(rgb(p.border)).bg(rgb(p.panel)).overflow_y_scroll()
                .shadow(vec![BoxShadow {
                    color: rgba(0x00000099).into(),
                    offset: point(px(0.0), px(24.0)),
                    blur_radius: px(60.0),
                    spread_radius: px(-20.0),
                }])
                .child(div().h(px(HEADER)).flex_none().px(px(ITEM_INSET)).pt(px(5.0)).pb(px(3.0))
                    .text_size(px(HEADER_SIZE)).line_height(px(HEADER_SIZE * 1.5))
                    .text_color(rgb(p.dim)).child(div().min_w_0().truncate().child(menu.header.clone())))
                .children(actions)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_clamps_to_both_viewport_edges() {
        assert_eq!(fit_popup(-12.0, 800.0, MIN_WIDTH), 8.0);
        assert_eq!(fit_popup(35.0, 800.0, MIN_WIDTH), 35.0);
        assert_eq!(fit_popup(799.0, 800.0, MIN_WIDTH), 592.0);
        assert_eq!(fit_popup(140.0, 150.0, 150.0), 0.0);
    }

    #[test]
    fn external_links_keep_the_trusted_host_and_single_slug_segment() {
        assert_eq!(
            website("42--summer").unwrap().as_str(),
            "https://v5.animelib.org/ru/anime/42--summer"
        );
        let tricky = website("//wrong.example?test#sample").unwrap();
        assert_eq!(tricky.host_str(), Some("v5.animelib.org"));
        assert_eq!(tricky.query(), None);
        assert_eq!(tricky.fragment(), None);
        assert_eq!(tricky.path_segments().unwrap().count(), 3);
        for missing in ["", " ", ".", ".."] {
            assert!(website(missing).is_none());
        }
        assert_eq!(actions(false), &[Action::Open, Action::CopyName]);
        assert_eq!(actions(true).len(), 4);
    }
}
