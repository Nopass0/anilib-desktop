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
