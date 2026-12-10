//! Win32 caption actions for GPUI client-side chrome.

#[cfg(windows)]
use {
    super::CaptionAction,
    gpui::Window,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            IsZoomed, PostMessageW, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, WM_CLOSE, WM_SYSCOMMAND,
        },
    },
};

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

#[cfg(windows)]
fn post(hwnd: HWND, message: u32, wparam: usize, lparam: isize) {
    // The originating Window owns this HWND. Queue rather than send the message:
    // GPUI's input callback must return before resizing or closing the window.
    if unsafe { PostMessageW(hwnd, message, wparam, lparam) } == 0 {
        log::warn!(
            "Could not queue window caption action: {}",
            std::io::Error::last_os_error()
        );
    }
}

#[cfg(windows)]
pub(super) fn activate(window: &Window, action: CaptionAction) {
    let Some(hwnd) = hwnd(window) else { return };
    let command = match action {
        CaptionAction::Minimize => SC_MINIMIZE,
        CaptionAction::ToggleMaximize => {
            if unsafe { IsZoomed(hwnd) } != 0 {
                SC_RESTORE
            } else {
                SC_MAXIMIZE
            }
        }
        CaptionAction::Close => return post(hwnd, WM_CLOSE, 0, 0),
    };
    post(hwnd, WM_SYSCOMMAND, command as usize, 0);
}

#[path = "caption_geometry.rs"]
mod geometry;

use geometry::{DragRect, screen_point};
use gpui::{Bounds, Pixels};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{OnceLock, atomic::{AtomicUsize, Ordering}},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            DefWindowProcW, HTCAPTION, HTCLIENT, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN,
        },
    },
};

const SUBCLASS: usize = 1;

// The isolated Windows smoke opts into this bounded debug-only geometry log.
// No input text, account data, tokens or installed settings are recorded.
fn trace_caption(event: impl FnOnce() -> String) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    static REMAINING: AtomicUsize = AtomicUsize::new(64);
    if !cfg!(debug_assertions)
        || !*ENABLED.get_or_init(|| std::env::var_os("ANILIB_CAPTION_DIAGNOSTICS").is_some())
    {
        return;
    }
    if REMAINING.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
        eprintln!("AniLib caption trace: {}", event());
    }
}

type HitAreas = [Option<DragRect>; 3];

struct CaptionFrame {
    enabled: bool,
    areas: HitAreas,
}

thread_local! {
    // HWNDs and their callbacks are both owned by the GPUI UI thread.
    static FRAMES: RefCell<HashMap<usize, CaptionFrame>> = RefCell::new(HashMap::new());
}

/// Install once per own window and reset areas before a new titlebar paints.
/// Overlays and fullscreen opt out so stale rectangles cannot claim mouse input.
pub(super) fn begin_frame(window: &Window, enabled: bool) {
    let Some(hwnd) = hwnd(window) else { return };
    let key = hwnd as usize;
    let installed = FRAMES.with(|frames| frames.borrow().contains_key(&key));
    // SAFETY: GPUI supplied its own live HWND on the UI thread. The callback
    // carries no borrowed pointer, and removes itself at WM_NCDESTROY.
    if !installed {
        let attached = unsafe { SetWindowSubclass(hwnd, Some(hit_test), SUBCLASS, 0) } != 0;
        trace_caption(|| format!("attach hwnd=0x{key:x} enabled={enabled} success={attached}"));
        if !attached {
            log::warn!("Could not attach the Windows caption hit-test bridge");
            return;
        }
    }
    FRAMES.with(|frames| {
        frames.borrow_mut().insert(
            key,
            CaptionFrame {
                enabled,
                areas: [None; 3],
            },
        );
    });
}

/// Save an actual painted area for the brand or one empty strip; never
/// classify the search and caption button elements as draggable.
pub(super) fn record_drag_bounds(window: &Window, slot: usize, bounds: Bounds<Pixels>) {
    let Some(hwnd) = hwnd(window) else { return };
    let area = DragRect::new(
        bounds.origin.x.into(),
        bounds.origin.y.into(),
        bounds.size.width.into(),
        bounds.size.height.into(),
    );
    FRAMES.with(|frames| {
        if let Some(frame) = frames.borrow_mut().get_mut(&(hwnd as usize)) {
            if frame.enabled
                && let Some(item) = frame.areas.get_mut(slot)
            {
                *item = area;
            }
        }
    });
}

unsafe extern "system" fn hit_test(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if message == WM_NCDESTROY {
        FRAMES.with(|frames| {
            frames.borrow_mut().remove(&(hwnd as usize));
        });
        // SAFETY: remove the exact pair inserted on this HWND.
        unsafe { RemoveWindowSubclass(hwnd, Some(hit_test), id) };
    }
    if message == WM_NCLBUTTONDOWN && wparam == HTCAPTION as WPARAM
        && caption_point(hwnd, lparam)
    {
        // This point is within one of the app's painted, non-interactive drag
        // areas. Let Windows own the actual move gesture; GPUI client pointer
        // dispatch must not consume the non-client press for this area.
        // SAFETY: this is our HWND and the original Win32 message. No Rust
        // borrow is held while the normal system move loop can re-enter us.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    // SAFETY: pass the original message and arguments down the Win32 chain
    // without holding Rust state. Preserve resize and other non-client zones.
    let native = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message != WM_NCHITTEST || native != HTCLIENT as LRESULT {
        return native;
    }
    if caption_point(hwnd, lparam) { HTCAPTION as LRESULT } else { native }
}

/// Test the signed screen coordinates against the three known painted bands.
fn caption_point(hwnd: HWND, lparam: LPARAM) -> bool {
    let (x, y) = screen_point(lparam);
    let mut point = POINT { x, y };
    // SAFETY: the point is writable for the duration of this call and HWND
    // belongs to the window currently delivering the message.
    if unsafe { ScreenToClient(hwnd, &mut point) } == 0 {
        return false;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let (enabled, areas) = FRAMES.with(|frames| {
        frames.borrow().get(&(hwnd as usize))
            .map_or((false, [None; 3]), |frame| (frame.enabled, frame.areas))
    });
    let drag = enabled && areas.iter().flatten().any(|area| area.contains(point.x, point.y, dpi));
    trace_caption(|| format!(
        "hit hwnd={hwnd:p} client=({}, {}) dpi={dpi} enabled={enabled} areas={areas:?} drag={drag}",
        point.x, point.y,
    ));
    drag
}
