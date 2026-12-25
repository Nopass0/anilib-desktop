//! Numeric Settings content paint bounds for separate opt-in debug Windows fixtures.
//! Do not add a layout node, register a hitbox, paint a shape, or request a
//! frame. The original element owns each of those operations.

use gpui::{AnyElement, App, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, ScrollHandle, Window};
use serde::Serialize;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc,
    sync::atomic::{AtomicU64, Ordering}};

static FRAME_NUMBER: AtomicU64 = AtomicU64::new(0);
const KEYS: [&str; 15] = ["rail", "railSettings", "page", "heading", "sectionNav",
    "appearanceNav", "accountNav", "appearancePanel", "appearanceHeading", "themeFilter",
    "themeGrid", "firstTile", "firstPreview", "secondTile", "secondPreview"];

#[derive(Clone, Copy, Serialize)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
impl Rect {
    fn new(bounds: Bounds<Pixels>) -> Self {
        Self { x: bounds.origin.x.into(), y: bounds.origin.y.into(),
            width: bounds.size.width.into(), height: bounds.size.height.into() }
    }
    fn valid(self) -> bool {
        [self.x, self.y, self.width, self.height].iter().all(|n| n.is_finite())
            && self.width > 0.0 && self.height > 0.0
    }
}

pub(super) struct Frame {
    bounds: BTreeMap<&'static str, Rect>,
    invalid: bool,
    scroll: ScrollHandle,
    random_filter: Option<bool>,
}
pub(super) type Session = Option<Rc<RefCell<Frame>>>;

pub(super) fn begin(ready: bool, random_filter: Option<bool>, scroll: &ScrollHandle) -> Session {
    let pair = std::env::var_os("ANILIB_SETTINGS_PAIR_CAPTURE").as_deref()
        == Some(std::ffi::OsStr::new("1"));
    let random_filter = if !pair && std::env::var_os("ANILIB_RANDOM_THEME_CAPTURE").as_deref()
        == Some(std::ffi::OsStr::new("1")) { random_filter } else { None };
    ((ready && pair) || random_filter.is_some())
        .then(|| Rc::new(RefCell::new(Frame {
            bounds: BTreeMap::new(), invalid: false, scroll: scroll.clone(), random_filter,
        })))
}

impl Frame {
    fn record(&mut self, key: &'static str, rect: Rect, window: &Window) {
        // The shell paints after the existing rail and page children. Its
        // sentinel verifies every selected real element appeared once.
        if let Some(filtered) = self.random_filter {
            self.record_random(key, rect, window, filtered);
            return;
        }
        if key == "complete" {
            let viewport = window.viewport_size();
            let width: f32 = viewport.width.into();
            let height: f32 = viewport.height.into();
            // The Settings heading/nav do not scroll in GPUI. The actual
            // tracked settings-sections Div has no border, so its GPUI
            // overflow mask uses the same bounds as ScrollHandle::bounds().
            let clip = Rect::new(self.scroll.bounds());
            let offset = self.scroll.offset();
            let x: f32 = offset.x.into();
            let y: f32 = offset.y.into();
            if self.invalid || self.bounds.len() != KEYS.len() ||
                !KEYS.iter().all(|k| self.bounds.contains_key(k)) ||
                !rect.valid() || !clip.valid() || !width.is_finite() ||
                !height.is_finite() || x != 0.0 || y != 0.0 {
                eprintln!("AniLib settings layout geometry invalid");
                return;
            }
            let generation = FRAME_NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
            eprintln!("AniLib settings layout geometry: {}", serde_json::json!({
                "generation": generation, "viewport": [width, height],
                "scrollOffset": [x, y], "pageClip": clip, "bounds": self.bounds,
            }));
        } else if !rect.valid() || !KEYS.contains(&key) ||
            self.bounds.insert(key, rect).is_some() {
            self.invalid = true;
        }
    }

    fn record_random(&mut self, key: &'static str, rect: Rect, window: &Window, filtered: bool) {
        // The separate disposable fixture measures actual filter/button
        // positions; no input, layout node, redraw or live user data.
        if key == "complete" {
            let clip = Rect::new(self.scroll.bounds());
            let viewport = window.viewport_size();
            let width: f32 = viewport.width.into();
            let height: f32 = viewport.height.into();
            if !self.invalid && self.bounds.contains_key("themeFilter") && rect.valid() && clip.valid()
                && width.is_finite() && height.is_finite() {
                eprintln!("AniLib random theme geometry: {}", serde_json::json!({
                    "viewport": [width, height], "pageClip": clip, "filtered": filtered,
                    "bounds": self.bounds,
                }));
            }
        } else if !rect.valid() || self.bounds.insert(key, rect).is_some() {
            self.invalid = true;
        }
    }
}

pub(super) fn measure<E: Element>(session: &Session, key: Option<&'static str>, inner: E) -> AnyElement {
    if let (Some(frame), Some(key)) = (session, key) {
        let selected = if frame.borrow().random_filter.is_some() {
            matches!(key, "themeFilter" | "randomTheme" | "complete")
        } else {
            key != "randomTheme"
        };
        if selected { return Measured { frame: frame.clone(), key, inner }.into_any(); }
    }
    inner.into_any()
}

struct Measured<E> {
    frame: Rc<RefCell<Frame>>,
    key: &'static str,
    inner: E,
}

impl<E: Element> IntoElement for Measured<E> {
    type Element = Self;
    fn into_element(self) -> Self { self }
}

impl<E: Element> Element for Measured<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> { self.inner.id() }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        self.inner.source_location()
    }
    fn request_layout(&mut self, id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>, window: &mut Window, cx: &mut App)
        -> (LayoutId, Self::RequestLayoutState) {
        self.inner.request_layout(id, inspector_id, window, cx)
    }
    fn prepaint(&mut self, id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>, bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App)
        -> Self::PrepaintState {
        self.inner.prepaint(id, inspector_id, bounds, layout, window, cx)
    }
    fn paint(&mut self, id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>, bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState, prepaint: &mut Self::PrepaintState,
        window: &mut Window, cx: &mut App) {
        let rect = Rect::new(bounds);
        self.inner.paint(id, inspector_id, bounds, layout, prepaint, window, cx);
        self.frame.borrow_mut().record(self.key, rect, window);
    }
}
