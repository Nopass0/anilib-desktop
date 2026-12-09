//! Win32 caption actions for GPUI client-side chrome.

#[cfg(windows)]
use {
    super::CaptionAction,
    gpui::Window,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    windows_sys::Win32::{
        Foundation::{HWND, POINT},
        UI::{
            Input::KeyboardAndMouse::ReleaseCapture,
            WindowsAndMessaging::{
                GetCursorPos, HTCAPTION, IsZoomed, PostMessageW, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE,
                SC_RESTORE, WM_CLOSE, WM_SYSCOMMAND,
            },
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
    // GPUI's input callback must have returned before resize/close or the native move loop.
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

#[cfg(windows)]
pub(super) fn start_move(window: &Window) {
    let Some(hwnd) = hwnd(window) else { return };
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) } == 0 {
        return;
    }
    // Client mouse-down makes GPUI capture the pointer. Hand it back to Windows
    // to run its own caption drag loop, including snapping. A synthetic
    // WM_NCLBUTTONDOWN would re-enter GPUI and count as another click.
    unsafe { ReleaseCapture() };
    post(
        hwnd,
        WM_SYSCOMMAND,
        (SC_MOVE | HTCAPTION) as usize,
        pack_screen_point(point.x, point.y),
    );
}

fn pack_screen_point(x: i32, y: i32) -> isize {
    // Win32 mouse messages store signed 16-bit screen coordinates, which can be negative
    // on a monitor above/left of the primary display.
    let x = u32::from(x as u16);
    let y = u32::from(y as u16);
    (x | (y << 16)) as isize
}

#[cfg(test)]
mod tests {
    use super::pack_screen_point;

    #[test]
    fn win32_screen_point_preserves_negative_monitor_coordinates() {
        for (x, y) in [(80, 60), (-1200, 400), (2560, -900), (-300, -400)] {
            let packed = pack_screen_point(x, y);
            assert_eq!(i32::from(packed as i16), x);
            assert_eq!(i32::from((packed >> 16) as i16), y);
        }
    }
}
