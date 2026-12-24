//! Numeric paint bounds for the opt-in debug Windows Settings pair.
//! Do not add a layout node, register a hitbox, paint a shape, or request a
//! frame. The original element owns each of those operations.

use gpui::{AnyElement, App, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Window};
use serde::Serialize;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc,
    sync::atomic::{AtomicU64, Ordering}};

static FRAME_NUMBER: AtomicU64 = AtomicU64::new(0);
const KEYS: [&str; 15] = ["titlebar", "left", "brand", "back", "forward",
    "searchBox", "right", "random", "keys", "theme", "guest",
    "windowControls", "minimize", "maximize", "close"];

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

#[derive(Default)]
pub(super) struct Frame {
    bounds: BTreeMap<&'static str, Option<Rect>>,
    invalid: bool,
}
type Session = Rc<RefCell<Frame>>;

pub(super) fn begin(ready: bool) -> Option<Session> {
    (ready && std::env::var_os("ANILIB_SETTINGS_PAIR_CAPTURE").as_deref()
        == Some(std::ffi::OsStr::new("1")))
        .then(|| Rc::new(RefCell::new(Frame::default())))
}

impl Frame {
    fn record(&mut self, key: &'static str, rect: Rect, window: &Window) {
        if !rect.valid() || !KEYS.contains(&key) ||
            self.bounds.insert(key, Some(rect)).is_some() {
            self.invalid = true;
        }
        // Root paint delegates to the original Div before collecting itself,
        // so all its descendants must already have contributed exactly once.
        if key == "titlebar" {
            if self.invalid || self.bounds.len() != KEYS.len() ||
                !KEYS.iter().all(|k| self.bounds.contains_key(k)) {
                eprintln!("AniLib titlebar geometry invalid");
                return;
            }
            // GPUI has one real search control; there is no distinct outer
            // search wrapper corresponding to the browser DOM element.
            self.bounds.insert("search", None);
            let viewport = window.viewport_size();
            let width: f32 = viewport.width.into();
            let height: f32 = viewport.height.into();
            if !width.is_finite() || !height.is_finite() {
                eprintln!("AniLib titlebar geometry invalid");
                return;
            }
            let generation = FRAME_NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
            eprintln!("AniLib titlebar geometry: {}", serde_json::json!({
                "generation": generation, "viewport": [width, height],
                "bounds": self.bounds,
            }));
        }
    }
}

pub(super) fn measure<E: Element>(session: &Option<Session>, key: &'static str, inner: E) -> AnyElement {
    if let Some(frame) = session {
        Measured { frame: frame.clone(), key, inner }.into_any()
    } else {
        inner.into_any()
    }
}

struct Measured<E> {
    frame: Session,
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
