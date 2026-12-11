//! Building the app's windows (overlay, reply box, settings, setup) and the tray icon.

use crate::app::{App, Shared};
use crate::placement::{place_window, REPLY_WIDTH_MIN};
use crate::focus::{self};
use crate::snap;
use std::sync::Arc;
use std::time::Duration;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// A see-through, frameless window that stays on top and out of the taskbar.
pub(crate) fn floating<'a>(app: &'a App, label: &str, title: &str, hide_from_capture: bool) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    WebviewWindowBuilder::new(&app.handle, label, WebviewUrl::App(format!("{label}.html").into()))
        .title(title)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .visible(false)
        .content_protected(hide_from_capture)
}

pub(crate) fn build_windows(app: &Shared) -> tauri::Result<()> {
    let s = app.settings();
    let b = app.visible_bounds(s.overlay.bounds);
    let scale = app.area_for(b).scale.max(0.5);
    let overlay = floating(app, "overlay", "Immersive Chat Overlay", s.general.hide_from_capture)
        .focusable(false)
        // Rough size for the first frame; `place_window` then sets the exact pixels.
        .inner_size(f64::from(b.width) / scale, f64::from(b.height) / scale)
        .build()?;
    place_window(&overlay, b);
    // Stick to the monitor borders while it is dragged in edit mode.
    snap::install(focus::hwnd_of(&overlay));
    if cfg!(windows) {
        let _ = overlay.set_ignore_cursor_events(true);
    }
    {
        let me = Arc::clone(app);
        overlay.on_window_event(move |e| {
            // Only what the user does in edit mode is remembered. Windows also moves windows on
            // its own (monitor unplugged, resolution changed), and that must not overwrite it.
            if let WindowEvent::Moved(_) | WindowEvent::Resized(_) = e {
                if me.ui.lock().edit_mode {
                    me.save_overlay_bounds(None);
                }
            }
            // Alt+F4 in edit mode would destroy the overlay until the next start: it only
            // ends edit mode.
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                if me.ui.lock().edit_mode {
                    me.set_edit_mode(false);
                }
            }
        });
    }
    if s.overlay.visible {
        // Give the page a moment to paint so it doesn't flash white.
        let me = Arc::clone(app);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let h = me.handle.clone();
            let _ = h.run_on_main_thread(move || {
                if let Some(w) = me.win("overlay") {
                    me.show_overlay(&w);
                }
                me.update_tray();
            });
        });
    }

    let reply = floating(app, "reply", "Immersive Chat Reply", s.general.hide_from_capture)
        .inner_size(REPLY_WIDTH_MIN, 120.0)
        .build()?;
    let me = Arc::clone(app);
    reply.on_window_event(move |e| {
        // Clicking back into the game closes the box without stealing focus again.
        if let WindowEvent::Focused(false) = e {
            if me.ui.lock().reply_open {
                me.close_reply(false);
            }
        }
        // Alt+F4 while typing closes the box like Esc; the window itself stays for next time.
        if let WindowEvent::CloseRequested { api, .. } = e {
            api.prevent_close();
            me.close_reply(true);
        }
    });
    Ok(())
}

pub(crate) fn build_tray(app: &Shared) -> tauri::Result<()> {
    let menu = app.build_menu()?;
    let me = Arc::clone(app);
    let me2 = Arc::clone(app);
    let mut b = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("Immersive Chat")
        .show_menu_on_left_click(false)
        .on_menu_event(move |_, ev| me.on_menu(ev.id().as_ref()))
        .on_tray_icon_event(move |_, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                me2.open_settings(None);
            }
        });
    if let Some(icon) = app.handle.default_window_icon() {
        b = b.icon(icon.clone());
    }
    *app.tray.lock() = Some(b.build(&app.handle)?);
    Ok(())
}
