//! Snapping the overlay to the screen borders in edit mode. Moving is the native window drag,
//! so on Windows the overlay's window procedure adjusts the rectangle while it is dragged
//! (`WM_MOVING`); resizing goes through the page's grip and is snapped in `app.rs`.
//! Holding Shift while dragging turns snapping off.

/// How close (in unscaled pixels) an edge has to come to a border to snap onto it.
pub const DISTANCE: f64 = 16.0;

/// A rectangle in physical pixels, right and bottom exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The smallest of the given offsets that is within `dist`, if any.
fn nearest(offsets: [i32; 2], dist: i32) -> i32 {
    offsets.into_iter().filter(|d| d.abs() <= dist).min_by_key(|d| d.abs()).unwrap_or(0)
}

/// Moves `r` without changing its size so that an edge close to a border of `area` lies on it.
pub fn snap_move(r: Rect, area: Rect, dist: i32) -> Rect {
    let dx = nearest([area.left - r.left, area.right - r.right], dist);
    let dy = nearest([area.top - r.top, area.bottom - r.bottom], dist);
    Rect { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
}

/// Resizing with the grip moves the right and bottom edges; those snap to the area's borders.
pub fn snap_resize(r: Rect, area: Rect, dist: i32) -> Rect {
    let snap = |edge: i32, border: i32| if (border - edge).abs() <= dist { border } else { edge };
    Rect { right: snap(r.right, area.right), bottom: snap(r.bottom, area.bottom), ..r }
}

#[cfg(windows)]
mod imp {
    use super::{snap_move, Rect, DISTANCE};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::WM_MOVING;

    const SUBCLASS_ID: usize = 0x5_4A_50; // any number unique for this window

    fn from_win(r: RECT) -> Rect {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
        // The high bit of GetKeyState is set while the key is down.
        if msg == WM_MOVING && lp.0 != 0 && GetKeyState(VK_SHIFT.0 as i32) >= 0 {
            let r = &mut *(lp.0 as *mut RECT);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
                let dist = (DISTANCE * GetDpiForWindow(hwnd) as f64 / 96.0).round() as i32;
                let s = snap_move(from_win(*r), from_win(mi.rcWork), dist);
                *r = RECT { left: s.left, top: s.top, right: s.right, bottom: s.bottom };
            }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }

    /// Must run on the thread that owns the window (the main thread).
    pub fn install(hwnd: isize) {
        if hwnd != 0 {
            unsafe {
                let _ = SetWindowSubclass(HWND(hwnd as *mut core::ffi::c_void), Some(proc), SUBCLASS_ID, 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn install(_: isize) {}
}

pub use imp::install;

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1040 };

    fn rect(left: i32, top: i32, w: i32, h: i32) -> Rect {
        Rect { left, top, right: left + w, bottom: top + h }
    }

    #[test]
    fn moving_snaps_close_edges_and_keeps_the_size() {
        assert_eq!(snap_move(rect(10, 500, 380, 520), SCREEN, 16), rect(0, 500, 380, 520));
        assert_eq!(snap_move(rect(1530, 510, 380, 520), SCREEN, 16), rect(1540, 520, 380, 520));
        assert_eq!(snap_move(rect(-12, -5, 380, 520), SCREEN, 16), rect(0, 0, 380, 520));
    }

    #[test]
    fn moving_leaves_far_edges_alone() {
        let r = rect(100, 300, 380, 520);
        assert_eq!(snap_move(r, SCREEN, 16), r);
    }

    #[test]
    fn moving_picks_the_closer_border_when_both_are_near() {
        // As wide as the screen minus 10: left is 4 away, right is 6 away.
        assert_eq!(snap_move(rect(4, 200, 1910, 300), SCREEN, 16), rect(0, 200, 1910, 300));
    }

    #[test]
    fn moving_works_on_a_second_monitor() {
        let right = Rect { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert_eq!(snap_move(rect(1930, 40, 380, 520), right, 16), rect(1920, 40, 380, 520));
    }

    #[test]
    fn resizing_snaps_only_right_and_bottom() {
        assert_eq!(snap_resize(rect(1500, 500, 410, 530), SCREEN, 16), Rect { left: 1500, top: 500, right: 1920, bottom: 1040 });
        assert_eq!(snap_resize(rect(5, 5, 300, 300), SCREEN, 16), rect(5, 5, 300, 300));
    }
}
