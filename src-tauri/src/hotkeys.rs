//! Global hotkeys: parsing the accelerators from the settings, registering them, what each
//! one does, and the chat history keys that are only taken from the game while it is open.

use crate::app::{App, Shared};
use crate::ipc::{Scroll, ScrollEnd};
use crate::pages::{BusyHotkey, Event, History};
use crate::i18n::t;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// What a hotkey or tray entry does.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Action {
    Reply,
    ToggleOverlay,
    EditMode,
    History,
    /// One of the keys of the open chat history: scroll it, or close it (`None`).
    HistoryKey(Option<Scroll>),
}

/// While the chat history is open these keys scroll it; they go back to the game after.
pub(crate) const HISTORY_KEYS: [(&str, Option<Scroll>); 5] = [
    ("PageUp", Some(Scroll::Page { page: -1 })),
    ("PageDown", Some(Scroll::Page { page: 1 })),
    ("Control+Home", Some(Scroll::To { to: ScrollEnd::Oldest })),
    ("Control+End", Some(Scroll::To { to: ScrollEnd::Newest })),
    ("Escape", None),
];
/// The chat history closes by itself after this long without one of its keys.
pub(crate) const HISTORY_IDLE: Duration = Duration::from_secs(10);

impl App {
    pub(crate) fn unregister_hotkeys(&self) {
        let _ = self.handle.global_shortcut().unregister_all();
    }

    pub(crate) fn register_hotkeys(&self) -> Vec<BusyHotkey> {
        self.end_history(false);
        let gs = self.handle.global_shortcut();
        let _ = gs.unregister_all();
        let hk = self.settings().hotkeys;
        let mut failed = vec![];
        let mut list = vec![];
        let keys = [("reply", &hk.reply, Action::Reply), ("toggleOverlay", &hk.toggle_overlay, Action::ToggleOverlay), ("editMode", &hk.edit_mode, Action::EditMode), ("history", &hk.history, Action::History)];
        for (name, accel, action) in keys.into_iter().filter(|(_, a, _)| !a.is_empty()) {
            match to_shortcut(accel) {
                Some(sc) if gs.register(sc).is_ok() => list.push((sc, action)),
                _ => failed.push(BusyHotkey { name: name.into(), accel: accel.clone() }),
            }
        }
        *self.shortcuts.lock() = list;
        failed
    }

    /// Tell the user in the overlay when a hotkey could not be registered.
    pub(crate) fn report_hotkeys(&self, failed: &[BusyHotkey]) {
        if failed.is_empty() {
            return;
        }
        log::warn!("hotkeys already in use: {failed:?}");
        let keys: Vec<&str> = failed.iter().map(|f| f.accel.as_str()).collect();
        self.system(&t("hotkeys.busy", &[("keys", &keys.join(", "))]));
    }

    pub(crate) fn on_shortcut(self: &Arc<Self>, sc: &Shortcut) {
        let action = self.shortcuts.lock().iter().find(|(s, _)| s == sc).map(|(_, a)| *a);
        if let Some(a) = action {
            self.act(a);
        }
    }

    pub(crate) fn act(self: &Arc<Self>, action: Action) {
        let (edit, history) = { let ui = self.ui.lock(); (ui.edit_mode, ui.history) };
        match action {
            Action::Reply => self.open_reply(),
            Action::ToggleOverlay => self.set_overlay_visible(!self.overlay_visible()),
            Action::EditMode => self.set_edit_mode(!edit),
            Action::History if history => self.end_history(false),
            Action::History => self.start_history(),
            Action::HistoryKey(None) => self.end_history(false),
            Action::HistoryKey(Some(s)) => {
                self.emit(&Event::Scroll(s));
                self.arm_history_timer();
            }
        }
    }

    // ------------------------------------------------------------------ chat history hotkey

    /// Show the chat again over the game, faded messages too, without taking the focus:
    /// the scroll keys are global hotkeys for as long as it is open.
    pub(crate) fn start_history(self: &Arc<Self>) {
        {
            let ui = self.ui.lock();
            if ui.history || ui.reply_open || ui.edit_mode {
                return;
            }
        }
        if !self.overlay_visible() || self.settings().custom_source.enabled {
            return;
        }
        self.ui.lock().history = true;
        self.sync_history_keys();
        self.emit(&Event::History(History { active: true, keep_view: false }));
        self.arm_history_timer();
    }

    /// Give the scroll keys back to the game. `keep_view`: the reply box takes over from here.
    pub(crate) fn end_history(&self, keep_view: bool) {
        {
            let mut ui = self.ui.lock();
            if !ui.history {
                return;
            }
            ui.history = false;
            ui.history_gen += 1;
        }
        self.sync_history_keys();
        self.emit(&Event::History(History { active: false, keep_view }));
    }

    /// Register the scroll keys while the history is open, and only then. This runs apart
    /// from the caller: it is often a hotkey, and hotkeys can't be (un)registered from within
    /// one (the hotkey thread would wait for itself).
    pub(crate) fn sync_history_keys(&self) {
        let Some(me) = self.handle.try_state::<Shared>().map(|s| Arc::clone(s.inner())) else { return };
        tauri::async_runtime::spawn(async move {
            let _one_at_a_time = me.history_keys.lock().await;
            let want = me.ui.lock().history;
            let is_key = |a: &Action| matches!(a, Action::HistoryKey(_));
            let has = me.shortcuts.lock().iter().any(|(_, a)| is_key(a));
            let gs = me.handle.global_shortcut();
            if want && !has {
                // (A key another program holds is left out; the others still work.)
                let added: Vec<_> = HISTORY_KEYS
                    .into_iter()
                    .filter_map(|(accel, s)| to_shortcut(accel).filter(|sc| gs.register(*sc).is_ok()).map(|sc| (sc, Action::HistoryKey(s))))
                    .collect();
                me.shortcuts.lock().extend(added);
            } else if !want && has {
                let gone: Vec<Shortcut> = {
                    let mut list = me.shortcuts.lock();
                    let gone = list.iter().filter(|(_, a)| is_key(a)).map(|(sc, _)| *sc).collect();
                    list.retain(|(_, a)| !is_key(a));
                    gone
                };
                for sc in gone {
                    let _ = gs.unregister(sc);
                }
            }
        });
    }

    /// Close the history once its keys rest for a while.
    pub(crate) fn arm_history_timer(self: &Arc<Self>) {
        let gen = {
            let mut ui = self.ui.lock();
            ui.history_gen += 1;
            ui.history_gen
        };
        let me = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(HISTORY_IDLE).await;
            let Some(me) = me.upgrade() else { return };
            let idle = {
                let ui = me.ui.lock();
                ui.history && ui.history_gen == gen
            };
            if idle {
                me.end_history(false);
            }
        });
    }
}

/// Settings use Electron-style accelerators ("Control+Shift+Enter", "num5", "Plus").
pub fn to_shortcut(accel: &str) -> Option<Shortcut> {
    let mapped: Vec<String> = accel
        .split('+')
        .filter(|k| !k.is_empty())
        .map(|k| match k {
            "Plus" => "NumpadAdd".to_string(),
            "CommandOrControl" | "CmdOrCtrl" => "Control".to_string(),
            k => k.to_string(),
        })
        .collect();
    mapped.join("+").parse().ok()
}

pub(crate) fn on_hotkey(app: &AppHandle, sc: &Shortcut, ev: tauri_plugin_global_shortcut::ShortcutEvent) {
    if ev.state() != ShortcutState::Pressed {
        return;
    }
    let Some(a) = app.try_state::<Shared>().map(|s| Arc::clone(s.inner())) else { return };
    // On Windows hotkeys already arrive on the main thread. Elsewhere they come on the hotkey
    // thread, which must not wait for the main thread: that one may be waiting for it, to
    // (un)register the chat history keys.
    if cfg!(windows) {
        a.on_shortcut(sc);
    } else {
        let sc = *sc;
        let _ = app.run_on_main_thread(move || a.on_shortcut(&sc));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn accelerators() {
        assert!(super::to_shortcut("Control+Shift+Enter").is_some());
        assert!(super::to_shortcut("Alt+num5").is_some());
        assert!(super::to_shortcut("Control+Plus").is_some());
        assert!(super::to_shortcut("F9").is_some());
        assert!(super::to_shortcut("Control+Nope").is_none());
        for (accel, _) in super::HISTORY_KEYS {
            assert!(super::to_shortcut(accel).is_some(), "{accel}");
        }
    }
}
