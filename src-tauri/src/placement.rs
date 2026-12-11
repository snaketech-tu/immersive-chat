//! Where the windows go: monitor work areas, the overlay's first and saved position, and the
//! reply box next to it.

use crate::app::App;
use crate::settings::Bounds;
use crate::snap;
use serde_json::json;
use tauri::WebviewWindow;

pub(crate) const REPLY_WIDTH_MIN: f64 = 400.0;
pub(crate) const REPLY_WIDTH_MAX: f64 = 640.0;

/// A monitor's usable area in physical pixels, plus its scaling.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
    pub(crate) scale: f64,
}

impl Area {
    pub(crate) fn of(m: &tauri::Monitor) -> Self {
        let wa = m.work_area();
        Self { x: f64::from(wa.position.x), y: f64::from(wa.position.y), w: f64::from(wa.size.width), h: f64::from(wa.size.height), scale: m.scale_factor() }
    }
}

impl App {
    pub(crate) fn monitors(&self) -> Vec<Area> {
        self.handle.available_monitors().map(|l| l.iter().map(Area::of).collect()).unwrap_or_default()
    }

    pub(crate) fn primary_area(&self) -> Area {
        let primary = self.handle.primary_monitor().ok().flatten().map(|m| Area::of(&m));
        primary
            .or_else(|| self.monitors().first().copied())
            .unwrap_or(Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0, scale: 1.0 })
    }

    /// The monitor the middle of `b` is on.
    pub(crate) fn area_for(&self, b: Bounds) -> Area {
        let (cx, cy) = (f64::from(b.x) + f64::from(b.width) / 2.0, f64::from(b.y) + f64::from(b.height) / 2.0);
        self.monitors().into_iter().find(|a| cx >= a.x && cx < a.x + a.w && cy >= a.y && cy < a.y + a.h).unwrap_or_else(|| self.primary_area())
    }

    /// Monitors for edge snapping: Windows' own list, else the one from the window library.
    pub(crate) fn snap_screens(&self) -> Vec<snap::Screen> {
        let live = snap::current_screens();
        if !live.is_empty() {
            return live;
        }
        let rect = |x: i32, y: i32, w: u32, h: u32| snap::Rect { left: x, top: y, right: x + w as i32, bottom: y + h as i32 };
        let list = self.handle.available_monitors().unwrap_or_default();
        list.iter()
            .map(|m| {
                let (p, s, wa) = (m.position(), m.size(), m.work_area());
                snap::Screen { full: rect(p.x, p.y, s.width, s.height), work: rect(wa.position.x, wa.position.y, wa.size.width, wa.size.height), scale: m.scale_factor() }
            })
            .collect()
    }

    pub(crate) fn default_bounds(&self) -> Bounds {
        default_bounds_in(self.primary_area())
    }

    /// Keep saved bounds usable when monitors changed since the last run.
    pub(crate) fn visible_bounds(&self, b: Option<Bounds>) -> Bounds {
        match b {
            Some(b) if on_any_monitor(b, &self.monitors()) => b,
            _ => self.default_bounds(),
        }
    }

    pub(crate) fn overlay_bounds(&self) -> Bounds {
        let Some(w) = self.win("overlay") else { return self.default_bounds() };
        match (w.outer_position(), w.inner_size()) {
            (Ok(p), Ok(s)) if s.width > 0 && s.height > 0 => Bounds { x: p.x, y: p.y, width: s.width, height: s.height },
            _ => self.default_bounds(),
        }
    }

    pub(crate) fn set_overlay_bounds(&self, b: Bounds) {
        if let Some(w) = self.win("overlay") {
            place_window(&w, b);
        }
        self.save_overlay_bounds(Some(b));
    }

    pub(crate) fn save_overlay_bounds(&self, b: Option<Bounds>) {
        let b = b.unwrap_or_else(|| self.overlay_bounds());
        // Windows parks minimised windows at -32000/-32000: never remember that.
        if b.x <= -30_000 || b.y <= -30_000 {
            return;
        }
        if self.settings().overlay.bounds != Some(b) {
            self.update_settings(&json!({ "overlay": { "bounds": b } }));
        }
    }
}

/// First start: right edge of the main monitor, vertically centred.
pub(crate) fn default_bounds_in(a: Area) -> Bounds {
    let width = (380.0 * a.scale).round().min(a.w);
    let height = (520.0 * a.scale).min(a.h * 0.55).round();
    let x = (a.x + a.w - width - 24.0 * a.scale).max(a.x);
    Bounds { x: x.round() as i32, y: (a.y + (a.h - height) / 2.0).round() as i32, width: width as u32, height: height as u32 }
}

/// True when enough of the overlay is on some monitor to see and grab it: a strip of its top
/// bar (where it is dragged in edit mode) must be on screen.
pub(crate) fn on_any_monitor(b: Bounds, monitors: &[Area]) -> bool {
    let (bx, by, bw) = (f64::from(b.x), f64::from(b.y), f64::from(b.width));
    monitors.iter().any(|a| bx + bw > a.x + 60.0 && bx < a.x + a.w - 60.0 && by + 40.0 > a.y && by < a.y + a.h - 40.0)
}

/// Where the reply box goes for an overlay at `ob` on monitor `a`: below the overlay, above
/// it when there is no room, and always fully on that monitor. `height` is in scaled pixels.
pub(crate) fn reply_bounds(ob: Bounds, a: Area, height: f64) -> Bounds {
    let width = f64::from(ob.width).clamp(REPLY_WIDTH_MIN * a.scale, REPLY_WIDTH_MAX * a.scale).min(a.w).round();
    let h = (height * a.scale).round().min(a.h);
    let gap = (6.0 * a.scale).round();
    let bottom = f64::from(ob.y) + f64::from(ob.height);
    let x = f64::from(ob.x).min(a.x + a.w - width).max(a.x);
    let y = if a.y + a.h - bottom >= h + gap { bottom + gap } else { f64::from(ob.y) - h - gap };
    let y = y.min(a.y + a.h - h).max(a.y);
    Bounds { x: x.round() as i32, y: y.round() as i32, width: width as u32, height: h as u32 }
}

/// Move first, then size: moving to a monitor with another scaling makes Windows rescale
/// the window, and the size set afterwards is the one that counts.
pub(crate) fn place_window(w: &WebviewWindow, b: Bounds) {
    let _ = w.set_position(tauri::PhysicalPosition::new(b.x, b.y));
    let _ = w.set_size(tauri::PhysicalSize::new(b.width, b.height));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Bounds;

    const FHD: Area = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0, scale: 1.0 };
    /// A 4K monitor at 150 % to the left of the main one.
    const UHD_LEFT: Area = Area { x: -3840.0, y: 0.0, w: 3840.0, h: 2100.0, scale: 1.5 };

    #[test]
    fn first_start_position() {
        let b = default_bounds_in(FHD);
        assert_eq!((b.width, b.height), (380, 520));
        assert_eq!(b.x, 1920 - 380 - 24);
        let big = default_bounds_in(UHD_LEFT);
        assert_eq!(big.width, 570); // 380 scaled by 150 %
        assert!(on_any_monitor(big, &[UHD_LEFT]));
    }

    #[test]
    fn saved_position_is_only_used_when_visible() {
        let saved = Bounds { x: -3000, y: 300, width: 500, height: 700 };
        assert!(on_any_monitor(saved, &[FHD, UHD_LEFT]));
        assert!(!on_any_monitor(saved, &[FHD])); // second monitor unplugged
        assert!(!on_any_monitor(Bounds { x: 1900, y: 100, width: 400, height: 500 }, &[FHD]));
        // Placed partly past the left edge (Shift while dragging): still visible, so it is kept.
        assert!(on_any_monitor(Bounds { x: -150, y: 100, width: 400, height: 500 }, &[FHD]));
        assert!(!on_any_monitor(Bounds { x: -380, y: 100, width: 400, height: 500 }, &[FHD]));
        assert!(!on_any_monitor(Bounds { x: 100, y: 1030, width: 400, height: 500 }, &[FHD]));
    }

    #[test]
    fn reply_box_stays_on_the_overlay_monitor() {
        // Room below: directly under the overlay, at least the minimum width.
        let r = reply_bounds(Bounds { x: 1500, y: 100, width: 380, height: 500 }, FHD, 120.0);
        assert_eq!((r.x, r.y, r.width, r.height), (1500, 606, 400, 120));
        // Overlay reaches the bottom: above it.
        let r = reply_bounds(Bounds { x: 1500, y: 500, width: 380, height: 540 }, FHD, 120.0);
        assert_eq!(r.y, 500 - 120 - 6);
        // Scaled monitor: sizes grow with the scaling and stay inside the monitor.
        let r = reply_bounds(Bounds { x: -400, y: 100, width: 380, height: 500 }, UHD_LEFT, 120.0);
        assert_eq!((r.width, r.height), (600, 180));
        assert_eq!(r.x + r.width as i32, 0);
    }
}
