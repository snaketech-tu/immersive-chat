//! Edge snapping for the overlay in edit mode: when one of its edges comes close to a border
//! of the monitor it is on, it jumps onto that border. Both the work area (screen without
//! taskbar) and the full screen count, so the overlay can sit flush above the taskbar or
//! flush with the screen edge in a fullscreen game. Hold Shift to place it freely.
//!
//! Everything is in physical pixels; the snap distance scales with the monitor's DPI.

use crate::settings::Bounds;

/// How close (in scaled pixels) an edge must come to a border to snap.
pub const DISTANCE: f64 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn of(b: Bounds) -> Self {
        Rect { left: b.x, top: b.y, right: b.x + b.width as i32, bottom: b.y + b.height as i32 }
    }
    pub fn bounds(self) -> Bounds {
        Bounds { x: self.left, y: self.top, width: (self.right - self.left).max(1) as u32, height: (self.bottom - self.top).max(1) as u32 }
    }
}

/// One monitor: the full screen, its work area and its scaling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub full: Rect,
    pub work: Rect,
    pub scale: f64,
}

/// The nearest of `lines` within `max` of `v`, as the offset to add to `v`.
fn pull(v: i32, lines: [i32; 2], max: i32) -> Option<i32> {
    lines.iter().map(|&l| l - v).filter(|d| d.abs() <= max).min_by_key(|d| d.abs())
}

/// The screen the middle of `r` is on, or the closest one.
fn screen_for(r: Rect, screens: &[Screen]) -> Option<Screen> {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let dist = |s: &Screen| {
        let dx = (s.full.left - cx).max(cx - s.full.right + 1).max(0) as i64;
        let dy = (s.full.top - cy).max(cy - s.full.bottom + 1).max(0) as i64;
        dx * dx + dy * dy
    };
    screens.iter().copied().min_by_key(dist)
}

/// Moving: keep the size, shift the window so a close edge lies on a border. Per axis the
/// closer of the two edges wins.
pub fn moved(r: Rect, screens: &[Screen]) -> Rect {
    let Some(s) = screen_for(r, screens) else { return r };
    let max = (DISTANCE * s.scale).round() as i32;
    let axis = |lo: i32, hi: i32, lo_lines: [i32; 2], hi_lines: [i32; 2]| {
        match (pull(lo, lo_lines, max), pull(hi, hi_lines, max)) {
            (Some(a), Some(b)) => {
                if a.abs() <= b.abs() {
                    a
                } else {
                    b
                }
            }
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => 0,
        }
    };
    let dx = axis(r.left, r.right, [s.work.left, s.full.left], [s.work.right, s.full.right]);
    let dy = axis(r.top, r.bottom, [s.work.top, s.full.top], [s.work.bottom, s.full.bottom]);
    Rect { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
}

/// Resizing with the bottom-right grip: the top-left corner stays, the right and bottom
/// edges snap. The size never drops below `min_w` × `min_h`.
pub fn resized(r: Rect, screens: &[Screen], min_w: i32, min_h: i32) -> Rect {
    let Some(s) = screen_for(r, screens) else { return r };
    let max = (DISTANCE * s.scale).round() as i32;
    let right = r.right + pull(r.right, [s.work.right, s.full.right], max).unwrap_or(0);
    let bottom = r.bottom + pull(r.bottom, [s.work.bottom, s.full.bottom], max).unwrap_or(0);
    Rect { right: right.max(r.left + min_w), bottom: bottom.max(r.top + min_h), ..r }
}

#[cfg(windows)]
mod imp {
    use super::{Rect, Screen};
    use crate::focus::Hwnd;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::WM_MOVING;

    fn rect(r: RECT) -> Rect {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }

    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<Screen>);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            out.push(Screen { full: rect(mi.rcMonitor), work: rect(mi.rcWork), scale: dx as f64 / 96.0 });
        }
        true.into()
    }

    /// All monitors right now, read straight from Windows (cheap; done once per move step).
    fn screens() -> Vec<Screen> {
        let mut out: Vec<Screen> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut out as *mut _ as isize));
        }
        out
    }

    pub fn bypass() -> bool {
        unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
    }

    /// WM_MOVING hands over the rectangle Windows is about to use while the window is being
    /// dragged; changing it in place makes the window stick to the border. Windows computes
    /// each step from the mouse, not from our change, so the window lets go again as soon as
    /// the mouse moves further than the snap distance.
    /// Windows only sends it during a drag by the user, never for moves made by the app.
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
        if msg == WM_MOVING && lp.0 != 0 && !bypass() {
            let r = &mut *(lp.0 as *mut RECT);
            let s = super::moved(rect(*r), &screens());
            *r = RECT { left: s.left, top: s.top, right: s.right, bottom: s.bottom };
            return LRESULT(1);
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }

    /// Hook the overlay window's drag loop. Must run on the thread that owns the window.
    pub fn install(w: Hwnd) -> bool {
        unsafe { SetWindowSubclass(HWND(w as *mut core::ffi::c_void), Some(proc), 0x5A4D, 0).as_bool() }
    }

    pub fn current_screens() -> Vec<Screen> {
        screens()
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Screen;
    use crate::focus::Hwnd;
    pub fn bypass() -> bool {
        false
    }
    pub fn install(_: Hwnd) -> bool {
        false
    }
    pub fn current_screens() -> Vec<Screen> {
        Vec::new()
    }
}

pub use imp::{bypass, current_screens, install};

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    /// 1920×1080 at 100 % with a 40 px taskbar, and a 2560×1440 monitor at 150 % to its right.
    fn screens() -> Vec<Screen> {
        vec![
            Screen { full: r(0, 0, 1920, 1080), work: r(0, 0, 1920, 1040), scale: 1.0 },
            Screen { full: r(1920, 0, 4480, 1440), work: r(1920, 0, 4480, 1440), scale: 1.5 },
        ]
    }

    #[test]
    fn snaps_to_close_edges_and_keeps_the_size() {
        let s = screens();
        // 10 px from the left, 12 px from the top: both snap.
        assert_eq!(moved(r(10, 12, 390, 532), &s), r(0, 0, 380, 520));
        // Right edge 8 px short of the screen edge.
        assert_eq!(moved(r(1532, 300, 1912, 820), &s), r(1540, 300, 1920, 820));
        // Far from every edge: untouched.
        assert_eq!(moved(r(500, 300, 880, 820), &s), r(500, 300, 880, 820));
    }

    #[test]
    fn bottom_snaps_above_the_taskbar_or_to_the_screen_edge() {
        let s = screens();
        assert_eq!(moved(r(500, 510, 880, 1030), &s), r(500, 520, 880, 1040));
        assert_eq!(moved(r(500, 555, 880, 1075), &s), r(500, 560, 880, 1080));
    }

    #[test]
    fn uses_the_scaling_of_the_monitor_it_is_on() {
        let s = screens();
        // 20 px is too far at 100 % but within 24 px at 150 %.
        assert_eq!(moved(r(20, 300, 400, 820), &s), r(20, 300, 400, 820));
        assert_eq!(moved(r(1940, 300, 2510, 1080), &s), r(1920, 300, 2490, 1080));
    }

    #[test]
    fn edge_between_two_monitors() {
        let s = screens();
        // Mostly on the left monitor, right edge just past the shared border.
        assert_eq!(moved(r(1550, 300, 1930, 820), &s), r(1540, 300, 1920, 820));
        // Mostly on the right monitor, left edge just before it.
        assert_eq!(moved(r(1910, 300, 2480, 1080), &s), r(1920, 300, 2490, 1080));
    }

    #[test]
    fn resizing_snaps_right_and_bottom_only() {
        let s = screens();
        assert_eq!(resized(r(1500, 500, 1910, 1035), &s, 220, 120), r(1500, 500, 1920, 1040));
        assert_eq!(resized(r(1500, 500, 1800, 900), &s, 220, 120), r(1500, 500, 1800, 900));
    }

    #[test]
    fn no_monitors_no_change() {
        assert_eq!(moved(r(3, 3, 100, 100), &[]), r(3, 3, 100, 100));
    }
}
