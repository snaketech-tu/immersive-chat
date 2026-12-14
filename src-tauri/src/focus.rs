//! Windows focus helpers: remember the window (the game) that was in front when the reply
//! hotkey was pressed, bring the reply box to the front, and hand the focus back after
//! sending. On other systems these are no-ops and the normal window focus is used.
#![allow(unsafe_code, reason = "Win32 calls; every unsafe block is a single FFI call")]

/// A window handle as a plain number (0 = none).
pub type Hwnd = isize;

#[cfg(windows)]
mod imp {
    use super::Hwnd;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongPtrW, IsIconic, IsWindow, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    fn h(v: Hwnd) -> HWND {
        HWND(v as *mut core::ffi::c_void)
    }

    pub fn foreground() -> Hwnd {
        unsafe { GetForegroundWindow().0 as Hwnd }
    }

    /// Pressing the global hotkey normally allows us to take the foreground; if Windows still
    /// refuses, the usual "tap Alt" trick unlocks SetForegroundWindow.
    pub fn bring_to_front(own: Hwnd) {
        unsafe {
            if GetForegroundWindow().0 as Hwnd == own {
                return;
            }
            keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
            let _ = SetForegroundWindow(h(own));
            keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    /// Give the focus back to `target`. A minimised window is left alone unless `unminimize`
    /// is set: a fullscreen game that minimised itself when the reply box took the focus is
    /// brought back up, so the user does not have to Alt-Tab after all.
    pub fn restore(target: Hwnd, unminimize: bool) -> bool {
        if target == 0 {
            return false;
        }
        unsafe {
            if !IsWindow(Some(h(target))).as_bool() {
                return false;
            }
            if IsIconic(h(target)).as_bool() {
                if !unminimize {
                    return false;
                }
                let _ = ShowWindow(h(target), SW_RESTORE);
            }
            SetForegroundWindow(h(target)).as_bool()
        }
    }

    /// Some games push themselves above other topmost windows; put us back on top.
    pub fn keep_on_top(w: Hwnd) {
        unsafe {
            let _ = SetWindowPos(h(w), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// A tool window: not in Alt+Tab and not on the taskbar.
    pub fn hide_from_alt_tab(w: Hwnd) {
        if w == 0 {
            return;
        }
        unsafe {
            let ex = GetWindowLongPtrW(h(w), GWL_EXSTYLE);
            let ex = (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
            SetWindowLongPtrW(h(w), GWL_EXSTYLE, ex);
        }
    }

    /// Move a window to `x`, `y` (physical pixels) and show it, without activating it.
    pub fn show_inactive_at(w: Hwnd, x: i32, y: i32) -> bool {
        w != 0 && unsafe { SetWindowPos(h(w), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW) }.is_ok()
    }

    pub const AVAILABLE: bool = true;
}

#[cfg(not(windows))]
mod imp {
    use super::Hwnd;
    pub fn foreground() -> Hwnd {
        0
    }
    pub fn bring_to_front(_: Hwnd) {}
    pub fn restore(_: Hwnd, _unminimize: bool) -> bool {
        false
    }
    pub fn keep_on_top(_: Hwnd) {}
    pub fn hide_from_alt_tab(_: Hwnd) {}
    pub fn show_inactive_at(_: Hwnd, _: i32, _: i32) -> bool {
        false
    }
    pub const AVAILABLE: bool = false;
}

pub use imp::*;

/// The native handle of a Tauri window as a number.
pub fn hwnd_of(w: &tauri::WebviewWindow) -> Hwnd {
    #[cfg(windows)]
    {
        w.hwnd().map_or(0, |h| h.0 as Hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = w;
        0
    }
}
