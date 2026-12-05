//! The Tauri side: windows (overlay, reply box, settings), tray, global hotkeys, the IPC
//! channels the pages use, Twitch login, and wiring the chat sources to the UI.

use crate::focus::{self, Hwnd};
use crate::hub::{Ctx, Ev, Hub};
use crate::i18n::{self, t};
use crate::model::{Platform, Removal};
use crate::platforms::bilibili::Bilibili;
use crate::platforms::chzzk::Chzzk;
use crate::platforms::discord::{self, Discord};
use crate::platforms::kick::{BrowserJson, Kick};
use crate::platforms::soop::Soop;
use crate::platforms::Runner;
use crate::platforms::youtube::{self, YouTube};
use crate::settings::{Bounds, Settings, SettingsFile};
use crate::snap;
use crate::themes;
use crate::twitch::auth::{self, TokenFile, Tokens, User};
use crate::twitch::{Login, Twitch, MAX_MESSAGE_LENGTH};
use crate::updates::{self, Update};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const REPO: &str = "snaketech-tu/immersive-chat";
const REPLY_WIDTH_MIN: f64 = 400.0;
const REPLY_WIDTH_MAX: f64 = 640.0;
/// The pages that may talk to the Rust side. Every other window (the hidden one that loads
/// Kick's channel data) shows a web page from the internet and gets no access.
const PAGES: [&str; 4] = ["overlay", "reply", "settings", "setup"];
/// Windows refuses to open longer links (ShellExecute limit), so bug reports stay below it.
const MAX_LINK: usize = 2000;

/// A monitor's usable area in physical pixels, plus its scaling.
#[derive(Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale: f64,
}

#[derive(Default)]
struct Ui {
    edit_mode: bool,
    reply_open: bool,
    game_hwnd: Hwnd,
    /// The window that was in front when edit mode started; it gets the focus back after.
    edit_return_hwnd: Hwnd,
    reply_height: f64,
    /// The chat history hotkey is on: Page Up/Down etc. are taken from the game meanwhile.
    history: bool,
    /// Counts history key presses, so only the latest one's idle timer closes it.
    history_gen: u64,
}

/// While the chat history is open these keys scroll it; they go back to the game after.
const HISTORY_KEYS: [(&str, &str); 5] = [
    ("PageUp", "history:older"),
    ("PageDown", "history:newer"),
    ("Control+Home", "history:oldest"),
    ("Control+End", "history:newest"),
    ("Escape", "history:close"),
];
/// The chat history closes by itself after this long without one of its keys.
const HISTORY_IDLE: Duration = Duration::from_secs(10);

pub struct App {
    handle: AppHandle,
    settings: Arc<RwLock<Settings>>,
    file: SettingsFile,
    tokens: TokenFile,
    login: Mutex<Option<(Tokens, User)>>,
    hub: Hub,
    ctx: Ctx,
    twitch: Arc<Twitch>,
    youtube: Arc<YouTube>,
    kick: Arc<Kick>,
    chzzk: Runner<Chzzk>,
    soop: Runner<Soop>,
    bilibili: Runner<Bilibili>,
    /// Discord through the user's own bot (reads and replies), when there is one.
    discord: Arc<Discord>,
    /// Discord without a bot: Discord's Streamkit overlay in a hidden window (read-only).
    discord_kit: Arc<crate::platforms::discordkit::DiscordKit>,
    ui: Mutex<Ui>,
    /// Ask for the viewer counts now (the counter was turned on, a source connected).
    viewers_now: tokio::sync::Notify,
    update: Mutex<Option<Update>>,
    /// The signed update behind `update`, when it can be installed in place.
    pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
    device: Mutex<Option<JoinHandle<()>>>,
    tray: Mutex<Option<TrayIcon>>,
    shortcuts: Mutex<Vec<(Shortcut, &'static str)>>,
    save_tx: mpsc::UnboundedSender<()>,
    /// Only one login check at a time: refresh tokens are single-use, two checks running
    /// together would make the second one fail and log the user out.
    auth_lock: tokio::sync::Mutex<()>,
    /// Times in a row Twitch chat refused a login that Twitch's own check accepts.
    auth_failures: AtomicU32,
    /// Replies to YouTube through the logged-in website.
    ytweb: Arc<crate::ytweb::YtWeb>,
    /// One change of the chat history keys at a time.
    history_keys: tokio::sync::Mutex<()>,
}

type Shared = Arc<App>;

impl App {
    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    fn update_settings(&self, patch: &Value) -> Settings {
        let s = {
            let mut w = self.settings.write().unwrap();
            *w = w.patched(patch);
            w.clone()
        };
        *crate::twitch::SETTINGS_VIEW.lock().unwrap() = Some((s.twitch.hide_badges, s.general.highlight_mentions));
        i18n::set_lang(&s.general.language);
        let _ = self.save_tx.send(());
        s
    }

    fn win(&self, label: &str) -> Option<WebviewWindow> {
        self.handle.get_webview_window(label)
    }

    fn emit(&self, ev: &str, payload: impl serde::Serialize + Clone) {
        let _ = self.handle.emit(ev, payload);
    }

    fn view(&self) -> Value {
        let s = self.settings();
        let theme = themes::find_theme(&s.theme, &s.themes);
        json!({ "settings": s, "themeCss": themes::theme_css(&theme), "theme": theme })
    }

    fn state(&self) -> Value {
        let p = self.hub.status.lock().unwrap().clone();
        let active = p.named().iter().filter(|(_, s)| s.state != "off").count();
        let user = self.login.lock().unwrap().as_ref().map(|(_, u)| json!({ "login": u.login }));
        let yt = self.ytweb.account();
        json!({
            "platforms": p,
            "user": user,
            "canSend": self.twitch.can_send(),
            "twitchChannel": self.twitch.channel(),
            "anyActive": active > 0,
            "activeCount": active,
            "youtube": { "loggedIn": yt.logged_in, "account": yt.handle, "canSend": self.ytweb.can_send() },
            "discord": self.discord_state(),
            "maxLength": { "twitch": MAX_MESSAGE_LENGTH, "youtube": crate::ytweb::MAX_LENGTH, "discord": discord::MAX_LENGTH },
            "viewers": *self.hub.viewers.lock().unwrap(),
        })
    }

    /// The Discord bot as the pages see it: never the token itself.
    fn discord_state(&self) -> Value {
        let connected = self.hub.status.lock().unwrap().discord.state == "connected";
        match self.discord.bot() {
            Some(b) => json!({ "bot": b.name, "appId": b.app_id, "intent": b.intent, "inviteUrl": b.invite_url(), "canSend": connected, "channel": self.settings().discord.channel_name }),
            None => json!({ "bot": null, "canSend": false }),
        }
    }

    // ------------------------------------------------------------------ sources

    /// Discord reads through the bot when one is set up (it also sees replies, deletions and
    /// roles), otherwise through Streamkit, which needs no bot but the Discord app running.
    fn start_discord(&self) {
        self.discord.stop();
        self.discord_kit.stop();
        let s = self.settings().discord;
        if self.discord.bot().is_some() || s.base.channel.is_empty() || s.guild.is_empty() {
            self.discord.start(self.ctx.clone());
        } else {
            self.discord_kit.start(self.ctx.clone(), s.guild.clone(), s.base.channel.clone(), s.label(), false);
        }
    }

    fn start_twitch(&self) {
        self.start_twitch_as(false);
    }

    fn start_twitch_as(&self, read_only: bool) {
        let login = self.login.lock().unwrap().clone();
        let typed = self.settings().client_id;
        let channel_before = self.twitch.channel();
        self.twitch.start(
            self.ctx.clone(),
            login.map(|(tk, user)| {
                // Helix only accepts the client ID the token was made for, whatever is typed now.
                let client_id = if user.client_id.is_empty() { typed.clone() } else { user.client_id.clone() };
                Login { token: tk.access_token, user, client_id, read_only }
            }),
        );
        // Another channel is another chat. A reconnect to the same one (refreshed login,
        // emote settings) keeps what is on screen.
        if self.twitch.channel() != channel_before {
            self.clear_chat(Platform::Twitch);
        }
    }

    /// Take a platform's messages off the overlay and out of the reply targets.
    fn clear_chat(&self, p: Platform) {
        let r = Removal { platform: Some(p), all: true, ..Default::default() };
        self.hub.remove(&r);
        self.emit("chat:remove", r);
    }

    fn restart(&self, p: Platform) {
        match p {
            Platform::Twitch => self.start_twitch(),
            Platform::Youtube => {
                self.clear_chat(p);
                self.youtube.start(self.ctx.clone())
            }
            Platform::Kick => {
                self.clear_chat(p);
                self.kick.start(self.ctx.clone())
            }
            Platform::Chzzk => {
                self.clear_chat(p);
                self.chzzk.start(self.ctx.clone())
            }
            Platform::Soop => {
                self.clear_chat(p);
                self.soop.start(self.ctx.clone())
            }
            Platform::Bilibili => {
                self.clear_chat(p);
                self.bilibili.start(self.ctx.clone())
            }
            Platform::Discord => {
                self.clear_chat(p);
                self.start_discord()
            }
        }
    }

    fn apply_settings(&self, before: &Settings, after: &Settings) {
        if before.twitch.channel != after.twitch.channel
            || before.client_id != after.client_id
            || before.providers != after.providers
            || before.twitch.redemptions != after.twitch.redemptions
            || before.twitch.automod != after.twitch.automod
        {
            self.restart(Platform::Twitch);
        }
        if before.youtube.source != after.youtube.source {
            self.restart(Platform::Youtube);
        }
        for p in [Platform::Kick, Platform::Chzzk, Platform::Soop, Platform::Bilibili, Platform::Discord] {
            if before.read_only(p).map(|k| &k.channel) != after.read_only(p).map(|k| &k.channel) {
                self.restart(p);
            }
        }
        if before.general.show_viewer_count != after.general.show_viewer_count {
            self.viewers_now.notify_one();
        }
    }

    // ------------------------------------------------------------------ viewer counts

    /// What the viewer counter can ask right now: connected sources that offer a count.
    fn viewer_targets(&self) -> crate::viewers::Targets {
        let s = self.settings();
        let st = self.hub.status.lock().unwrap().clone();
        let on = |x: &crate::model::SourceStatus| x.state == "connected";
        let twitch = if on(&st.twitch) {
            let d = self.twitch.data.lock().unwrap();
            d.helix.clone().filter(|_| !d.channel.is_empty()).map(|h| (h, d.channel.clone()))
        } else {
            None
        };
        let youtube = youtube::current_video().filter(|_| on(&st.youtube)).map(|v| (v, youtube::client_version()));
        let kick = on(&st.kick).then(|| (s.kick.channel.clone(), self.kick.browser_json.lock().unwrap().clone()));
        crate::viewers::Targets {
            twitch,
            youtube,
            kick,
            chzzk: on(&st.chzzk).then(|| s.chzzk.channel.clone()),
            soop: on(&st.soop).then(|| s.soop.channel.clone()),
        }
    }

    fn set_viewers(&self, c: crate::viewers::Counts) {
        let changed = {
            let mut v = self.hub.viewers.lock().unwrap();
            let changed = *v != c;
            *v = c;
            changed
        };
        if changed {
            self.emit("chat:state", self.state());
        }
    }

    /// The client ID for token calls: the one the login was made with, else the one typed
    /// in the settings (which the user may have changed or cleared since).
    fn token_client_id(&self) -> String {
        let own = self.login.lock().unwrap().as_ref().map(|(_, u)| u.client_id.clone()).filter(|c| !c.is_empty());
        own.unwrap_or_else(|| self.settings().client_id)
    }

    fn access_token(&self) -> Option<String> {
        self.login.lock().unwrap().as_ref().map(|(t, _)| t.access_token.clone())
    }

    fn set_login(&self, l: Option<(Tokens, User)>) {
        let key = |x: Option<&(Tokens, User)>| x.map(|(t, u)| (t.access_token.clone(), u.login.clone()));
        let changed = key(self.login.lock().unwrap().as_ref()) != key(l.as_ref());
        self.tokens.save(l.as_ref().map(|(t, _)| t));
        *self.login.lock().unwrap() = l;
        if changed {
            self.auth_failures.store(0, Ordering::Relaxed);
            self.restart(Platform::Twitch);
            self.emit("chat:state", self.state());
            self.update_tray();
        }
    }

    /// Check the saved Twitch login (Twitch asks apps to do this hourly) and refresh it.
    /// Also picks up a saved login that could not be checked at the last start (no internet).
    async fn revalidate(&self) {
        let _one_at_a_time = self.auth_lock.lock().await;
        let before = self.access_token();
        let current = self.login.lock().unwrap().as_ref().map(|(t, _)| t.clone());
        let Some(tk) = current.or_else(|| self.tokens.load()) else { return };
        // New tokens are stored at once: the old refresh token is used up by then.
        // (Not after a logout in the meantime, which must stay a logout.)
        let keep = |fresh: &Tokens| {
            if self.access_token() != before {
                return;
            }
            self.tokens.save(Some(fresh));
            if let Some((t, _)) = self.login.lock().unwrap().as_mut() {
                *t = fresh.clone();
            }
        };
        let result = auth::ensure_valid(&self.token_client_id(), &tk, &keep).await;
        let now = self.access_token();
        // `keep` already put the refreshed token in place; Twitch itself still runs on the old one.
        let refreshed = now != before && matches!(&result, Ok(Some((t, _))) if Some(&t.access_token) == now.as_ref());
        if now != before && !refreshed {
            return; // logged out or in anew while we were asking Twitch: that decision wins
        }
        match result {
            Ok(l) => {
                if l.is_none() {
                    self.system(&t("twitch.expired", &[]));
                }
                self.set_login(l);
                if refreshed {
                    self.restart(Platform::Twitch);
                }
            }
            Err(e) => log::warn!("Twitch login check: {e}"),
        }
    }

    /// Twitch chat refused the login. Usually the token ran out: check and refresh it, then
    /// connect again. If chat keeps refusing a token that Twitch's own check accepts, stay
    /// connected read-only instead of trying forever.
    async fn on_twitch_auth_failed(&self) {
        let failures = self.auth_failures.fetch_add(1, Ordering::Relaxed) + 1;
        let before = self.access_token();
        self.revalidate().await;
        let now = self.access_token();
        if now.is_none() || now != before {
            return; // logged out, or a fresh token already restarted Twitch
        }
        if failures >= 3 {
            self.system(&t("twitch.chatRefused", &[]));
            self.start_twitch_as(true);
            self.emit("chat:state", self.state());
            return;
        }
        if failures == 1 {
            self.system(&t("twitch.loginRefused", &[]));
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        if self.access_token() == now {
            self.start_twitch();
        }
    }

    fn system(&self, text: &str) {
        self.ctx.system(Platform::Twitch, text);
    }

    // ------------------------------------------------------------------ overlay

    // Positions are kept in physical pixels. Scaled ("logical") coordinates depend on the
    // monitor's scaling, so with two monitors at 100 % and 150 % the overlay would come back
    // in the wrong place.

    fn monitors(&self) -> Vec<Area> {
        let area = |m: &tauri::Monitor| {
            let wa = m.work_area();
            Area { x: wa.position.x as f64, y: wa.position.y as f64, w: wa.size.width as f64, h: wa.size.height as f64, scale: m.scale_factor() }
        };
        self.handle.available_monitors().map(|l| l.iter().map(area).collect()).unwrap_or_default()
    }

    fn primary_area(&self) -> Area {
        self.handle
            .primary_monitor()
            .ok()
            .flatten()
            .map(|m| {
                let wa = m.work_area();
                Area { x: wa.position.x as f64, y: wa.position.y as f64, w: wa.size.width as f64, h: wa.size.height as f64, scale: m.scale_factor() }
            })
            .or_else(|| self.monitors().first().copied())
            .unwrap_or(Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0, scale: 1.0 })
    }

    /// The monitor the middle of `b` is on.
    fn area_for(&self, b: Bounds) -> Area {
        let (cx, cy) = (b.x as f64 + b.width as f64 / 2.0, b.y as f64 + b.height as f64 / 2.0);
        self.monitors().into_iter().find(|a| cx >= a.x && cx < a.x + a.w && cy >= a.y && cy < a.y + a.h).unwrap_or_else(|| self.primary_area())
    }

    /// Monitors for edge snapping: Windows' own list, else the one from the window library.
    fn snap_screens(&self) -> Vec<snap::Screen> {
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

    fn default_bounds(&self) -> Bounds {
        default_bounds_in(self.primary_area())
    }

    /// Keep saved bounds usable when monitors changed since the last run.
    fn visible_bounds(&self, b: Option<Bounds>) -> Bounds {
        match b {
            Some(b) if on_any_monitor(b, &self.monitors()) => b,
            _ => self.default_bounds(),
        }
    }

    fn overlay_bounds(&self) -> Bounds {
        let Some(w) = self.win("overlay") else { return self.default_bounds() };
        match (w.outer_position(), w.inner_size()) {
            (Ok(p), Ok(s)) if s.width > 0 && s.height > 0 => Bounds { x: p.x, y: p.y, width: s.width, height: s.height },
            _ => self.default_bounds(),
        }
    }

    fn set_overlay_bounds(&self, b: Bounds) {
        if let Some(w) = self.win("overlay") {
            place_window(&w, b);
        }
        self.save_overlay_bounds(Some(b));
    }

    fn save_overlay_bounds(&self, b: Option<Bounds>) {
        let b = b.unwrap_or_else(|| self.overlay_bounds());
        // Windows parks minimised windows at -32000/-32000: never remember that.
        if b.x <= -30_000 || b.y <= -30_000 {
            return;
        }
        if self.settings().overlay.bounds != Some(b) {
            self.update_settings(&json!({ "overlay": { "bounds": b } }));
        }
    }

    fn overlay_visible(&self) -> bool {
        self.win("overlay").and_then(|w| w.is_visible().ok()).unwrap_or(false)
    }

    /// Always through the window library: a window shown behind its back still counts as
    /// hidden there, and its next style change (click-through, focusable) hides it again.
    /// The overlay is not focusable outside edit mode, so this does not take the game's focus.
    fn show_inactive(w: &WebviewWindow) {
        let _ = w.show();
    }

    /// Show without taking the focus from the game; click-through unless in edit mode.
    fn show_overlay(&self, w: &WebviewWindow) {
        Self::show_inactive(w);
        // (GTK can only set the input shape once the window exists on screen.)
        let _ = w.set_ignore_cursor_events(!self.ui.lock().unwrap().edit_mode);
    }

    fn set_overlay_visible(&self, visible: bool) {
        let Some(w) = self.win("overlay") else { return };
        if visible {
            self.show_overlay(&w);
        } else {
            self.end_history(false);
            if self.ui.lock().unwrap().edit_mode {
                self.set_edit_mode(false);
            }
            let _ = w.hide();
        }
        self.update_settings(&json!({ "overlay": { "visible": visible } }));
        self.update_tray();
    }

    /// Edit mode = the opposite of Ghost Chat's "vanish": visible frame, draggable, clickable.
    fn set_edit_mode(&self, on: bool) {
        let Some(w) = self.win("overlay") else { return };
        if on {
            self.end_history(false);
        }
        let own = focus::hwnd_of(&w);
        let back_to = {
            let mut ui = self.ui.lock().unwrap();
            ui.edit_mode = on;
            if on {
                let fg = focus::foreground();
                ui.edit_return_hwnd = if fg != own { fg } else { 0 };
                0
            } else {
                std::mem::take(&mut ui.edit_return_hwnd)
            }
        };
        if on && !self.overlay_visible() {
            self.set_overlay_visible(true);
        }
        let _ = w.set_ignore_cursor_events(!on);
        let _ = w.set_focusable(on);
        if on {
            let _ = w.set_focus();
        } else {
            self.save_overlay_bounds(None);
            // Hand the focus back (game or settings) while the overlay still has it.
            if focus::foreground() == own {
                focus::restore(back_to, false);
            }
        }
        self.emit("overlay:edit-mode", on);
        self.update_tray();
    }

    fn center_overlay(&self) {
        let b = self.overlay_bounds();
        let a = self.area_for(b);
        self.set_overlay_bounds(Bounds { x: (a.x + (a.w - b.width as f64) / 2.0).round() as i32, y: (a.y + (a.h - b.height as f64) / 2.0).round() as i32, ..b });
        if !self.overlay_visible() {
            self.set_overlay_visible(true);
        }
    }

    fn apply_capture_protection(&self) {
        let hide = self.settings().general.hide_from_capture;
        for l in ["overlay", "reply"] {
            if let Some(w) = self.win(l) {
                let _ = w.set_content_protected(hide);
            }
        }
    }

    // ------------------------------------------------------------------ reply box

    /// Put the reply box under the overlay (above it when there is no room). `height` is in
    /// scaled pixels, as the page reports it.
    fn place_reply(&self, height: f64) {
        let Some(w) = self.win("reply") else { return };
        self.ui.lock().unwrap().reply_height = height;
        let ob = self.overlay_bounds();
        place_window(&w, reply_bounds(ob, self.area_for(ob), height));
    }

    fn open_reply(&self) {
        let Some(w) = self.win("reply") else { return };
        if self.ui.lock().unwrap().reply_open {
            return self.close_reply(true);
        }
        // The box takes over from the history hotkey and keeps the view where it is.
        self.end_history(true);
        let own = focus::hwnd_of(&w);
        let fg = focus::foreground();
        let height = {
            let mut ui = self.ui.lock().unwrap();
            ui.game_hwnd = if fg != 0 && fg != own { fg } else { 0 };
            ui.reply_open = true;
            ui.reply_height
        };
        self.place_reply(if height > 0.0 { height } else { 120.0 });
        self.emit("reply:open", json!({ "targets": self.hub.reply_targets(), "held": self.hub.held_pending(), "state": self.state() }));
        let _ = w.show();
        let _ = w.set_focus();
        focus::bring_to_front(own);
        self.emit("overlay:reply-mode", json!({ "active": true }));
    }

    fn close_reply(&self, restore_focus: bool) {
        let game = {
            let mut ui = self.ui.lock().unwrap();
            if !ui.reply_open {
                return;
            }
            ui.reply_open = false;
            std::mem::take(&mut ui.game_hwnd)
        };
        self.emit("overlay:reply-mode", json!({ "active": false }));
        self.emit("reply:closed", ());
        // Hand the focus back while the reply box still has it: Windows only lets the
        // foreground program choose the next foreground window.
        if restore_focus && self.settings().general.restore_focus && game != 0 {
            focus::restore(game, true);
        }
        if let Some(w) = self.win("reply") {
            let _ = w.hide();
        }
    }

    // ------------------------------------------------------------------ settings window

    fn open_settings(self: &Arc<Self>, tab: Option<&str>) {
        if let Some(w) = self.win("settings") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            if let Some(tab) = tab {
                self.emit("settings:tab", tab);
            }
            return;
        }
        let script = tab.map(|t| format!("if (!location.hash) history.replaceState(null, '', '#{t}');")).unwrap_or_default();
        let me = self.clone();
        let built = WebviewWindowBuilder::new(&self.handle, "settings", WebviewUrl::App("settings.html".into()))
            .title("Immersive Chat")
            .inner_size(860.0, 820.0)
            .min_inner_size(680.0, 520.0)
            .background_color(tauri::window::Color(24, 24, 27, 255))
            .initialization_script(&script)
            .build();
        match built {
            Ok(w) => w.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    me.register_hotkeys(); // in case recording a hotkey was interrupted
                }
            }),
            Err(e) => log::error!("settings window: {e}"),
        }
    }

    // ------------------------------------------------------------------ first-run setup

    /// The setup wizard: channel, optional Twitch login, hotkeys, overlay placement. It opens
    /// by itself until it was finished or closed once, and from the tray or settings after.
    fn open_setup(self: &Arc<Self>) {
        if let Some(w) = self.win("setup") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let me = self.clone();
        let built = WebviewWindowBuilder::new(&self.handle, "setup", WebviewUrl::App("setup.html".into()))
            .title("Immersive Chat")
            .inner_size(640.0, 680.0)
            .min_inner_size(520.0, 560.0)
            .center()
            .background_color(tauri::window::Color(24, 24, 27, 255))
            .build();
        match built {
            Ok(w) => w.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    // Closed early counts as skipped: it can be opened again from the tray.
                    me.finish_setup();
                }
            }),
            Err(e) => log::error!("setup window: {e}"),
        }
    }

    fn finish_setup(&self) {
        if self.ui.lock().unwrap().edit_mode {
            self.set_edit_mode(false);
        }
        if !self.settings().setup_done {
            self.update_settings(&json!({ "setupDone": true }));
        }
    }

    // ------------------------------------------------------------------ hotkeys & tray

    fn register_hotkeys(&self) -> Vec<Value> {
        self.end_history(false);
        let gs = self.handle.global_shortcut();
        let _ = gs.unregister_all();
        let hk = self.settings().hotkeys;
        let mut failed = vec![];
        let mut list = vec![];
        for (name, accel) in [("reply", &hk.reply), ("toggleOverlay", &hk.toggle_overlay), ("editMode", &hk.edit_mode), ("history", &hk.history)] {
            if accel.is_empty() {
                continue;
            }
            match to_shortcut(accel) {
                Some(sc) if gs.register(sc).is_ok() => list.push((sc, name)),
                _ => failed.push(json!({ "name": name, "accel": accel })),
            }
        }
        *self.shortcuts.lock().unwrap() = list;
        failed
    }

    /// Tell the user in the overlay when a hotkey could not be registered.
    fn report_hotkeys(&self, failed: &[Value]) {
        if failed.is_empty() {
            return;
        }
        log::warn!("hotkeys already in use: {failed:?}");
        let keys: Vec<&str> = failed.iter().filter_map(|f| f["accel"].as_str()).collect();
        self.system(&t("hotkeys.busy", &[("keys", &keys.join(", "))]));
    }

    fn on_shortcut(self: &Arc<Self>, sc: &Shortcut) {
        let action = self.shortcuts.lock().unwrap().iter().find(|(s, _)| s == sc).map(|(_, a)| *a);
        match action {
            Some("reply") => self.open_reply(),
            Some("toggleOverlay") => self.set_overlay_visible(!self.overlay_visible()),
            Some("editMode") => {
                let on = !self.ui.lock().unwrap().edit_mode;
                self.set_edit_mode(on)
            }
            Some("history") => {
                if self.ui.lock().unwrap().history {
                    self.end_history(false);
                } else {
                    self.start_history();
                }
            }
            Some(key) if key.starts_with("history:") => {
                let p = match key {
                    "history:older" => json!({ "page": -1 }),
                    "history:newer" => json!({ "page": 1 }),
                    "history:oldest" => json!({ "to": "oldest" }),
                    "history:newest" => json!({ "to": "newest" }),
                    _ => return self.end_history(false),
                };
                self.emit("overlay:scroll", p);
                self.arm_history_timer();
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ chat history hotkey

    /// Show the chat again over the game, faded messages too, without taking the focus:
    /// the scroll keys are global hotkeys for as long as it is open.
    fn start_history(self: &Arc<Self>) {
        {
            let ui = self.ui.lock().unwrap();
            if ui.history || ui.reply_open || ui.edit_mode {
                return;
            }
        }
        if !self.overlay_visible() || self.settings().custom_source.enabled {
            return;
        }
        self.ui.lock().unwrap().history = true;
        self.sync_history_keys();
        self.emit("overlay:history", json!({ "active": true }));
        self.arm_history_timer();
    }

    /// Give the scroll keys back to the game. `keep_view`: the reply box takes over from here.
    fn end_history(&self, keep_view: bool) {
        {
            let mut ui = self.ui.lock().unwrap();
            if !ui.history {
                return;
            }
            ui.history = false;
            ui.history_gen += 1;
        }
        self.sync_history_keys();
        self.emit("overlay:history", json!({ "active": false, "keepView": keep_view }));
    }

    /// Register the scroll keys while the history is open, and only then. This runs apart
    /// from the caller: it is often a hotkey, and hotkeys can't be (un)registered from within
    /// one (the hotkey thread would wait for itself).
    fn sync_history_keys(&self) {
        let Some(me) = self.handle.try_state::<Shared>().map(|s| s.inner().clone()) else { return };
        tauri::async_runtime::spawn(async move {
            let _one_at_a_time = me.history_keys.lock().await;
            let want = me.ui.lock().unwrap().history;
            let has = me.shortcuts.lock().unwrap().iter().any(|(_, n)| n.starts_with("history:"));
            let gs = me.handle.global_shortcut();
            if want && !has {
                let mut added = vec![];
                for (accel, name) in HISTORY_KEYS {
                    // (A key another program holds is left out; the others still work.)
                    if let Some(sc) = to_shortcut(accel) {
                        if gs.register(sc).is_ok() {
                            added.push((sc, name));
                        }
                    }
                }
                me.shortcuts.lock().unwrap().extend(added);
            } else if !want && has {
                let gone: Vec<Shortcut> = {
                    let mut list = me.shortcuts.lock().unwrap();
                    let gone = list.iter().filter(|(_, n)| n.starts_with("history:")).map(|(sc, _)| *sc).collect();
                    list.retain(|(_, n)| !n.starts_with("history:"));
                    gone
                };
                for sc in gone {
                    let _ = gs.unregister(sc);
                }
            }
        });
    }

    /// Close the history once its keys rest for a while.
    fn arm_history_timer(self: &Arc<Self>) {
        let gen = {
            let mut ui = self.ui.lock().unwrap();
            ui.history_gen += 1;
            ui.history_gen
        };
        let me = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(HISTORY_IDLE).await;
            let Some(me) = me.upgrade() else { return };
            let idle = {
                let ui = me.ui.lock().unwrap();
                ui.history && ui.history_gen == gen
            };
            if idle {
                me.end_history(false);
            }
        });
    }

    fn status_line(&self) -> String {
        let p = self.hub.status.lock().unwrap().clone();
        let on: Vec<String> = p
            .named()
            .into_iter()
            .filter(|(_, s)| s.state != "off")
            .map(|(n, s)| format!("{n}: {}", t(&format!("state.{}", s.state), &[])))
            .collect();
        if on.is_empty() {
            t("tray.noSource", &[])
        } else {
            on.join(" · ")
        }
    }

    fn build_menu(&self) -> tauri::Result<Menu<tauri::Wry>> {
        let h = &self.handle;
        let hk = self.settings().hotkeys;
        let user = self.login.lock().unwrap().as_ref().map(|(_, u)| u.login.clone());
        let edit = self.ui.lock().unwrap().edit_mode;
        let menu = Menu::new(h)?;
        menu.append(&MenuItem::with_id(h, "status", self.status_line(), false, None::<&str>)?)?;
        let who = match &user {
            Some(l) => t("tray.loggedIn", &[("login", l)]),
            None => t("tray.loggedOut", &[]),
        };
        menu.append(&MenuItem::with_id(h, "user", who, false, None::<&str>)?)?;
        if let Some(u) = self.update.lock().unwrap().as_ref() {
            let label = if u.installing {
                t("tray.updating", &[("version", &u.version)])
            } else if u.installable {
                t("tray.updateInstall", &[("version", &u.version)])
            } else {
                t("tray.update", &[("version", &u.version)])
            };
            menu.append(&MenuItem::with_id(h, "update", label, !u.installing, None::<&str>)?)?;
        }
        menu.append(&PredefinedMenuItem::separator(h)?)?;
        menu.append(&MenuItem::with_id(h, "reply", format!("{}  ({})", t("tray.reply", &[]), hk.reply), true, None::<&str>)?)?;
        menu.append(&CheckMenuItem::with_id(h, "show", t("tray.show", &[]), true, self.overlay_visible(), None::<&str>)?)?;
        menu.append(&CheckMenuItem::with_id(h, "vanish", t("tray.vanish", &[]), true, !edit, None::<&str>)?)?;
        menu.append(&MenuItem::with_id(h, "center", t("tray.center", &[]), true, None::<&str>)?)?;
        menu.append(&PredefinedMenuItem::separator(h)?)?;
        menu.append(&MenuItem::with_id(h, "settings", t("tray.settings", &[]), true, None::<&str>)?)?;
        menu.append(&MenuItem::with_id(h, "setup", t("tray.setup", &[]), true, None::<&str>)?)?;
        menu.append(&MenuItem::with_id(h, "config", t("tray.config", &[]), true, None::<&str>)?)?;
        menu.append(&MenuItem::with_id(h, "quit", t("tray.quit", &[]), true, None::<&str>)?)?;
        Ok(menu)
    }

    fn set_update(&self, u: Option<Update>) {
        *self.update.lock().unwrap() = u.clone();
        self.emit("app:update", u);
        self.update_tray();
    }

    fn open_release_page(&self, u: &Update) {
        if let Some(link) = safe_link(&u.url) {
            let _ = self.handle.opener().open_url(link.as_str(), None::<&str>);
        }
    }

    /// Downloads and installs the update, then restarts. Without a signed update (or when
    /// installing fails) it opens the release page instead.
    ///
    /// `auto` is the background install right after an update was found: it waits while the
    /// user is placing the overlay or typing a reply, and never opens the browser.
    fn install_update(self: &Arc<Self>, auto: bool) {
        let Some(info) = self.update.lock().unwrap().clone() else { return };
        if info.installing {
            return;
        }
        if auto {
            let ui = self.ui.lock().unwrap();
            if ui.edit_mode || ui.reply_open {
                return;
            }
        }
        let Some(pending) = self.pending_update.lock().unwrap().clone() else {
            if !auto {
                self.open_release_page(&info);
            }
            return;
        };
        log::info!("installing update {}{}", info.version, if auto { " (automatic)" } else { "" });
        self.set_update(Some(Update { installing: true, ..info.clone() }));
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            match updates::install(pending).await {
                Ok(()) => me.handle.restart(),
                Err(e) => {
                    log::warn!("update {}: {e}", info.version);
                    let m = me.clone();
                    let _ = me.handle.run_on_main_thread(move || {
                        m.set_update(Some(Update { installing: false, ..info.clone() }));
                        if !auto {
                            m.open_release_page(&info);
                        }
                    });
                }
            }
        });
    }

    fn update_tray(&self) {
        let Some(tray) = self.tray.lock().unwrap().clone() else { return };
        match self.build_menu() {
            Ok(m) => {
                let _ = tray.set_menu(Some(m));
            }
            Err(e) => log::warn!("tray: {e}"),
        }
        let _ = tray.set_tooltip(Some(format!("Immersive Chat – {}", self.status_line())));
    }

    fn on_menu(self: &Arc<Self>, id: &str) {
        match id {
            "update" => self.install_update(false),
            "reply" => self.open_reply(),
            "show" => self.set_overlay_visible(!self.overlay_visible()),
            "vanish" => {
                let on = !self.ui.lock().unwrap().edit_mode;
                self.set_edit_mode(on)
            }
            "center" => self.center_overlay(),
            "settings" => self.open_settings(None),
            "setup" => self.open_setup(),
            "config" => self.open_config_folder(),
            "quit" => {
                self.twitch.stop();
                self.youtube.stop();
                self.kick.stop();
                self.chzzk.stop();
                self.soop.stop();
                self.bilibili.stop();
                self.discord.stop();
                self.discord_kit.stop();
                self.handle.exit(0);
            }
            _ => {}
        }
    }

    fn config_dir(&self) -> std::path::PathBuf {
        self.file.path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
    }

    fn open_config_folder(&self) {
        let _ = self.handle.opener().open_path(self.config_dir().to_string_lossy(), None::<&str>);
    }

    // ------------------------------------------------------------------ diagnostics

    fn diagnostics(&self) -> String {
        let st = self.state();
        let s = self.settings();
        let p = &st["platforms"];
        let mut lines = vec![
            format!("Immersive Chat {} · Tauri {} · {} {}", self.handle.package_info().version, tauri::VERSION, std::env::consts::OS, std::env::consts::ARCH),
            format!(
                "Twitch: {} {} ({})",
                p["twitch"]["state"].as_str().unwrap_or(""),
                if s.twitch.channel.is_empty() { "-" } else { &s.twitch.channel },
                if st["user"].is_null() { "anonymous" } else { "logged in" }
            ),
            format!("YouTube: {} {}", p["youtube"]["state"].as_str().unwrap_or(""), p["youtube"]["detail"].as_str().unwrap_or("")),
            format!("Kick: {} {}", p["kick"]["state"].as_str().unwrap_or(""), p["kick"]["detail"].as_str().unwrap_or("")),
            format!("CHZZK: {} {}", p["chzzk"]["state"].as_str().unwrap_or(""), p["chzzk"]["detail"].as_str().unwrap_or("")),
            format!("SOOP: {} {}", p["soop"]["state"].as_str().unwrap_or(""), p["soop"]["detail"].as_str().unwrap_or("")),
            format!("Bilibili: {} {}", p["bilibili"]["state"].as_str().unwrap_or(""), p["bilibili"]["detail"].as_str().unwrap_or("")),
            format!("Discord: {} {}", p["discord"]["state"].as_str().unwrap_or(""), p["discord"]["detail"].as_str().unwrap_or("")),
            format!("Capture protection: {} · focus helper: {} · language: {}", s.general.hide_from_capture, focus::AVAILABLE, s.general.language),
            "--- Log ---".into(),
        ];
        lines.extend(crate::logbuf::lines(40));
        lines.join("\n")
    }

    // ------------------------------------------------------------------ IPC

    async fn ipc(self: Arc<Self>, label: String, channel: String, p: Value) -> Result<Value, String> {
        if !PAGES.contains(&label.as_str()) {
            return Err("not allowed".into());
        }
        let from = |l: &str| label == l;
        let ok = json!({ "ok": true });
        Ok(match channel.as_str() {
            "app:init" => {
                let s = self.settings();
                let mut v = self.view();
                let extra = json!({
                    "state": self.state(),
                    "recent": self.hub.recent(s.general.max_messages as usize),
                    "editMode": self.ui.lock().unwrap().edit_mode,
                    "platform": if cfg!(windows) { "win32" } else { std::env::consts::OS },
                    "focusHelper": focus::AVAILABLE,
                    "version": self.handle.package_info().version.to_string(),
                    "strings": i18n::strings(),
                    "themes": { "builtIn": *themes::BUILT_IN, "fields": themes::fields_json(), "max": crate::settings::MAX_THEMES },
                    "sampleBadges": crate::twitch::badges::samples(),
                    "update": *self.update.lock().unwrap(),
                    "configPath": self.config_dir(),
                });
                if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
                    o.extend(e.clone());
                }
                v
            }
            // overlay
            "overlay:set-size" => {
                if from("overlay") && self.ui.lock().unwrap().edit_mode {
                    if let Some(w) = self.win("overlay") {
                        let scale = w.scale_factor().unwrap_or(1.0);
                        let (min_w, min_h) = ((220.0 * scale).round() as i32, (120.0 * scale).round() as i32);
                        let width = (p["width"].as_f64().unwrap_or(380.0) * scale).round().max(min_w as f64);
                        let height = (p["height"].as_f64().unwrap_or(400.0) * scale).round().max(min_h as f64);
                        if let Ok(pos) = w.outer_position() {
                            let mut b = Bounds { x: pos.x, y: pos.y, width: width as u32, height: height as u32 };
                            if !snap::bypass() {
                                b = snap::resized(snap::Rect::of(b), &self.snap_screens(), min_w, min_h).bounds();
                            }
                            let _ = w.set_size(tauri::PhysicalSize::new(b.width, b.height));
                        }
                    }
                }
                Value::Null
            }
            "overlay:edit-done" => {
                if from("overlay") {
                    self.set_edit_mode(false);
                }
                Value::Null
            }
            "overlay:toggle-edit" => {
                let on = !self.ui.lock().unwrap().edit_mode;
                self.set_edit_mode(on);
                Value::Null
            }
            "overlay:center" => {
                self.center_overlay();
                Value::Null
            }
            "overlay:reset-position" => {
                self.set_overlay_bounds(self.default_bounds());
                Value::Null
            }
            // reply
            "reply:get-emotes" => json!({ "emotes": self.twitch.emote_list(), "emoji": crate::emoji::DATA["emoji"], "groups": crate::emoji::DATA["groups"] }),
            "reply:send" if !from("reply") => return Err("not allowed".into()),
            "reply:send" => {
                let text = p["text"].as_str().unwrap_or_default();
                let want = match p["platform"].as_str() {
                    Some("youtube") => Platform::Youtube,
                    Some("discord") => Platform::Discord,
                    _ => Platform::Twitch,
                };
                let parent = p["replyTo"].as_str().and_then(|id| self.hub.find(id)).filter(|m| m.platform == want);
                let sent = match want {
                    Platform::Youtube => self.ytweb.send(&self.ctx, text, parent).await,
                    Platform::Discord => self.discord.send(&self.ctx, text, parent).await,
                    _ => self.twitch.send(&self.ctx, text, parent),
                };
                match sent {
                    Ok(()) => ok,
                    Err(e) => json!({ "ok": false, "error": e }),
                }
            }
            "reply:held-decide" if !from("reply") => return Err("not allowed".into()),
            "reply:held-decide" => {
                let id = p["id"].as_str().unwrap_or_default();
                let allow = p["allow"].as_bool() == Some(true);
                let Some(held) = self.hub.find(id).and_then(|m| m.held).filter(|h| h.state == "pending") else {
                    return Ok(json!({ "ok": false, "error": crate::i18n::t("held.gone", &[]) }));
                };
                match self.twitch.automod_decide(&held.msg_id, allow).await {
                    Ok(()) => {
                        // EventSub reports the decision too; show it now rather than waiting for it.
                        let me = self.twitch.data.lock().unwrap().user.as_ref().map(|u| u.login.clone());
                        self.ctx.emit(Ev::Held(crate::model::HeldUpdate { id: id.into(), state: (if allow { "approved" } else { "denied" }).into(), by: me }));
                        ok
                    }
                    Err(e) => json!({ "ok": false, "error": e }),
                }
            }
            "reply:close" => {
                self.close_reply(p["restoreFocus"].as_bool() != Some(false));
                Value::Null
            }
            "reply:resize" => {
                if from("reply") {
                    self.place_reply(p.as_f64().unwrap_or(120.0).clamp(60.0, 700.0).round());
                }
                Value::Null
            }
            // The reply box is set to YouTube: load its chat page now, so sending is quick.
            "reply:prewarm" => {
                if from("reply") {
                    self.ytweb.prewarm();
                }
                Value::Null
            }
            "reply:target" => {
                self.emit("overlay:reply-target", p.as_str());
                Value::Null
            }
            // Reading back through the chat from the reply box: keys and the mouse wheel there
            // scroll the overlay, which never takes the focus or the mouse itself.
            "reply:scroll" => {
                if from("reply") {
                    self.emit("overlay:scroll", p);
                }
                Value::Null
            }
            // Everything the app still remembers, for the overlay to show older messages again.
            "chat:history" => {
                if !from("overlay") {
                    return Err("not allowed".into());
                }
                json!(self.hub.recent(usize::MAX))
            }
            "reply:open-settings" => {
                self.close_reply(false);
                let tab = match p["tab"].as_str() {
                    Some("youtube") => "youtube",
                    Some("discord") => "discord",
                    _ => "twitch",
                };
                self.open_settings(Some(tab));
                Value::Null
            }
            // Discord bot (the settings and the setup page)
            "discord:set-token" | "discord:remove" | "discord:channels" if !from("settings") && !from("setup") => return Err("not allowed".into()),
            "discord:set-token" => match discord::check_token(p.as_str().unwrap_or_default()).await {
                Ok(bot) => {
                    self.discord.set_bot(Some(bot));
                    self.restart(Platform::Discord);
                    self.emit("chat:state", self.state());
                    json!({ "ok": true, "discord": self.discord_state() })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            },
            "discord:remove" => {
                self.discord.set_bot(None);
                self.restart(Platform::Discord);
                self.emit("chat:state", self.state());
                json!({ "ok": true, "discord": self.discord_state() })
            }
            "discord:channels" => {
                let Some(mut bot) = self.discord.bot() else { return Ok(json!({ "ok": false, "error": t("discord.noBot", &[]) })) };
                // Look at the intent again too: the user may have just switched it on.
                if let Ok(fresh) = discord::check_token(&bot.token).await {
                    if fresh != bot {
                        bot = fresh;
                        self.discord.set_bot(Some(bot.clone()));
                    }
                }
                match discord::channels(&bot).await {
                    Ok(list) => json!({ "ok": true, "channels": list, "discord": self.discord_state() }),
                    Err(e) => json!({ "ok": false, "error": e, "discord": self.discord_state() }),
                }
            }
            "youtube:login" | "youtube:logout" if !from("settings") => return Err("not allowed".into()),
            "youtube:login" => match self.ytweb.login() {
                Ok(()) => ok,
                Err(e) => json!({ "ok": false, "error": e }),
            },
            "youtube:logout" => {
                self.ytweb.logout();
                ok
            }
            // settings (the setup page may change settings and log in, nothing else)
            "settings:update" | "auth:start" if !from("settings") && !from("setup") => return Err("not allowed".into()),
            "auth:logout" | "theme:import" | "theme:export" if !from("settings") => return Err("not allowed".into()),
            "settings:update" => {
                let before = self.settings();
                let s = self.update_settings(&p);
                let mut hotkey_errors = vec![];
                if before.hotkeys != s.hotkeys {
                    hotkey_errors = self.register_hotkeys();
                }
                if before.general.hide_from_capture != s.general.hide_from_capture {
                    self.apply_capture_protection();
                }
                if before.general.launch_at_startup != s.general.launch_at_startup && !cfg!(debug_assertions) {
                    use tauri_plugin_autostart::ManagerExt;
                    let al = self.handle.autolaunch();
                    let r = if s.general.launch_at_startup { al.enable() } else { al.disable() };
                    if let Err(e) = r {
                        log::warn!("autostart: {e}");
                    }
                }
                self.apply_settings(&before, &s);
                self.emit("settings:changed", self.view());
                self.update_tray();
                json!({ "settings": s, "hotkeyErrors": hotkey_errors })
            }
            "hotkeys:suspend" => {
                if p.as_bool() == Some(true) {
                    let _ = self.handle.global_shortcut().unregister_all();
                } else {
                    self.register_hotkeys();
                }
                Value::Null
            }
            "hotkeys:check" => json!(self.register_hotkeys()),
            // themes
            "theme:export" => {
                let s = self.settings();
                let mut theme = themes::find_theme(p.as_str().unwrap_or(&s.theme), &s.themes);
                let name: String = theme["name"].as_str().unwrap_or("theme").chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
                use tauri_plugin_dialog::DialogExt;
                let path = self
                    .handle
                    .dialog()
                    .file()
                    .set_title(t("theme.exportTitle", &[]))
                    .set_file_name(format!("{name}.theme.json"))
                    .add_filter("Immersive Chat Theme", &["json"])
                    .blocking_save_file();
                let Some(path) = path.and_then(|p| p.into_path().ok()) else { return Ok(json!({ "ok": false })) };
                if let Some(o) = theme.as_object_mut() {
                    o.remove("builtIn");
                    o.insert("immersiveChatTheme".into(), json!(1));
                }
                std::fs::write(&path, serde_json::to_string_pretty(&theme).unwrap_or_default()).map_err(|e| e.to_string())?;
                ok
            }
            "theme:import" => {
                use tauri_plugin_dialog::DialogExt;
                let path = self.handle.dialog().file().set_title(t("theme.importTitle", &[])).add_filter("Theme", &["json"]).blocking_pick_file();
                let Some(path) = path.and_then(|p| p.into_path().ok()) else { return Ok(json!({ "ok": false })) };
                let mut list = self.settings().themes;
                if list.len() >= crate::settings::MAX_THEMES {
                    return Ok(json!({ "ok": false, "error": t("theme.tooMany", &[("max", &crate::settings::MAX_THEMES.to_string())]) }));
                }
                // A theme file is a few hundred bytes; don't read a huge file picked by mistake.
                if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
                    return Ok(json!({ "ok": false, "error": t("theme.invalid", &[]) }));
                }
                let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()));
                match raw {
                    Ok(mut raw) if raw.is_object() => {
                        let id = themes::new_id();
                        raw["id"] = json!(id);
                        let theme = themes::sanitize_theme(&raw);
                        list.push(theme);
                        let s = self.update_settings(&json!({ "themes": list, "theme": id }));
                        self.emit("settings:changed", self.view());
                        json!({ "ok": true, "settings": s, "id": id })
                    }
                    Ok(_) => json!({ "ok": false, "error": t("theme.invalid", &[]) }),
                    Err(e) => json!({ "ok": false, "error": format!("{} ({e})", t("theme.invalid", &[])) }),
                }
            }
            "youtube:detect" => match youtube::detect(p.as_str().unwrap_or_default()).await {
                Ok(id) => json!({ "ok": true, "videoId": id }),
                Err(e) => json!({ "ok": false, "error": e }),
            },
            // Twitch login
            "auth:start" => {
                let client_id = self.settings().client_id;
                if let Some(t) = self.device.lock().unwrap().take() {
                    t.abort();
                }
                let device = match auth::start_device_flow(&client_id).await {
                    Ok(d) => d,
                    Err(e) => return Ok(json!({ "ok": false, "error": e })),
                };
                let _ = self.handle.opener().open_url(&device.verification_uri, None::<&str>);
                let out = json!({ "ok": true, "userCode": device.user_code, "verificationUri": device.verification_uri });
                let me = self.clone();
                let task = tokio::spawn(async move {
                    let r = async {
                        let tokens = auth::poll_device_token(&client_id, &device).await?;
                        auth::validate(&tokens.access_token).await?.map(|u| (tokens, u)).ok_or_else(|| t("auth.notConfirmed", &[]))
                    }
                    .await;
                    match r {
                        Ok((tk, user)) => {
                            let login = user.login.clone();
                            // Not in the middle of a running login check.
                            let _one_at_a_time = me.auth_lock.lock().await;
                            me.set_login(Some((tk, user)));
                            me.emit("auth:status", json!({ "status": "success", "login": login }));
                        }
                        Err(e) => me.emit("auth:status", json!({ "status": "error", "message": e })),
                    }
                });
                *self.device.lock().unwrap() = Some(task);
                out
            }
            "auth:cancel" => {
                if let Some(t) = self.device.lock().unwrap().take() {
                    t.abort();
                }
                Value::Null
            }
            "auth:logout" => {
                let old = self.login.lock().unwrap().clone();
                let cid = self.token_client_id();
                self.set_login(None);
                if let Some((tk, _)) = old {
                    tokio::spawn(async move { auth::revoke(&cid, &tk.access_token).await });
                }
                Value::Null
            }
            // first-run setup
            "setup:open" => {
                self.open_setup();
                Value::Null
            }
            "setup:finish" if !from("setup") => return Err("not allowed".into()),
            "setup:finish" => {
                self.finish_setup();
                if p["openSettings"].as_bool() == Some(true) {
                    self.open_settings(None);
                }
                if let Some(w) = self.win("setup") {
                    let _ = w.close();
                }
                Value::Null
            }
            // help
            "diagnostics:get" => json!(self.diagnostics()),
            "bug:report" => {
                let diag = if p["diagnostics"].as_bool() == Some(false) { String::new() } else { self.diagnostics() };
                let title = p["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("Bug report");
                let link = issue_link(title, p["body"].as_str().unwrap_or(""), &diag);
                let _ = self.handle.opener().open_url(link, None::<&str>);
                json!(true)
            }
            "open-config-folder" => {
                self.open_config_folder();
                Value::Null
            }
            "update:install" => {
                if from("settings") {
                    let me = self.clone();
                    let _ = self.handle.run_on_main_thread(move || me.install_update(false));
                }
                Value::Null
            }
            "open-external" => {
                if let Some(u) = p.as_str().and_then(safe_link) {
                    let _ = self.handle.opener().open_url(u.as_str(), None::<&str>);
                }
                Value::Null
            }
            other => return Err(format!("unknown channel: {other}")),
        })
    }
}

/// First start: right edge of the main monitor, vertically centred.
fn default_bounds_in(a: Area) -> Bounds {
    let width = (380.0 * a.scale).round().min(a.w);
    let height = (520.0 * a.scale).min(a.h * 0.55).round();
    let x = (a.x + a.w - width - 24.0 * a.scale).max(a.x);
    Bounds { x: x.round() as i32, y: (a.y + (a.h - height) / 2.0).round() as i32, width: width as u32, height: height as u32 }
}

/// True when enough of the overlay is on some monitor to see and grab it: a strip of its top
/// bar (where it is dragged in edit mode) must be on screen.
fn on_any_monitor(b: Bounds, monitors: &[Area]) -> bool {
    let (bx, by, bw) = (b.x as f64, b.y as f64, b.width as f64);
    monitors.iter().any(|a| bx + bw > a.x + 60.0 && bx < a.x + a.w - 60.0 && by + 40.0 > a.y && by < a.y + a.h - 40.0)
}

/// Where the reply box goes for an overlay at `ob` on monitor `a`: below the overlay, above
/// it when there is no room, and always fully on that monitor. `height` is in scaled pixels.
fn reply_bounds(ob: Bounds, a: Area, height: f64) -> Bounds {
    let width = (ob.width as f64).clamp(REPLY_WIDTH_MIN * a.scale, REPLY_WIDTH_MAX * a.scale).min(a.w).round();
    let h = (height * a.scale).round().min(a.h);
    let gap = (6.0 * a.scale).round();
    let bottom = ob.y as f64 + ob.height as f64;
    let x = (ob.x as f64).min(a.x + a.w - width).max(a.x);
    let y = if a.y + a.h - bottom >= h + gap { bottom + gap } else { ob.y as f64 - h - gap };
    let y = y.min(a.y + a.h - h).max(a.y);
    Bounds { x: x.round() as i32, y: y.round() as i32, width: width as u32, height: h as u32 }
}

/// Move first, then size: moving to a monitor with another scaling makes Windows rescale
/// the window, and the size set afterwards is the one that counts.
fn place_window(w: &WebviewWindow, b: Bounds) {
    let _ = w.set_position(tauri::PhysicalPosition::new(b.x, b.y));
    let _ = w.set_size(tauri::PhysicalSize::new(b.width, b.height));
}

/// A link for the browser: https on one of the sites the app itself links to.
fn safe_link(raw: &str) -> Option<url::Url> {
    let u = url::Url::parse(raw).ok()?;
    let host = u.host_str()?;
    let known = ["twitch.tv", "github.com", "youtube.com", "kick.com", "chzzk.naver.com", "sooplive.co.kr", "bilibili.com", "discord.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")));
    (u.scheme() == "https" && known).then_some(u)
}

/// The "new issue" link for a bug report. Windows cannot open very long links, so the
/// diagnostics are cut from the top (oldest log lines first) until it fits.
fn issue_link(title: &str, text: &str, diagnostics: &str) -> String {
    let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    let title: String = title.chars().take(120).collect();
    let mut text: String = text.chars().take(1500).collect();
    let mut lines: Vec<&str> = diagnostics.lines().collect();
    loop {
        let body = if lines.is_empty() { text.clone() } else { format!("{text}\n\n<details><summary>Diagnostics</summary>\n\n```\n{}\n```\n</details>", lines.join("\n")) };
        let link = format!("https://github.com/{REPO}/issues/new?title={}&body={}", enc(&title), enc(&body));
        if link.len() <= MAX_LINK {
            return link;
        }
        if lines.len() > 5 {
            lines.remove(5); // keep the five summary lines, drop the oldest log line
        } else if !lines.is_empty() {
            lines.clear();
        } else if text.chars().count() > 20 {
            text = text.chars().take(text.chars().count() * 3 / 4).collect();
        } else {
            return link;
        }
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

#[tauri::command]
async fn ipc(window: WebviewWindow, state: tauri::State<'_, Shared>, channel: String, payload: Value) -> Result<Value, String> {
    let app = state.inner().clone();
    app.ipc(window.label().to_string(), channel, payload).await
}

/// Kick sits behind Cloudflare. When the plain request is refused, load the URL in a hidden
/// browser window (which passes the check like a normal browser) and read the JSON from it.
fn browser_json(handle: AppHandle) -> BrowserJson {
    Arc::new(move |url: String| {
        let handle = handle.clone();
        Box::pin(async move {
            let (tx, rx) = tokio::sync::oneshot::channel::<String>();
            let tx = Arc::new(Mutex::new(Some(tx)));
            let label = format!("fetch-{}", fastrand::u32(..));
            // Once the page is JSON, hand it over through a navigation we intercept.
            let script = r#"(function () {
  function check() {
    try {
      var t = (document.body && document.body.innerText || '').trim();
      if (t[0] === '{' || t[0] === '[') { JSON.parse(t); location.href = 'https://ic-result.invalid/#' + encodeURIComponent(t); return; }
    } catch (e) {}
    setTimeout(check, 750);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', check); else check();
})();"#;
            let target: url::Url = url.parse().map_err(|_| t("kick.timeout", &[]))?;
            let tx2 = tx.clone();
            let w = WebviewWindowBuilder::new(&handle, &label, WebviewUrl::External(target))
                .visible(false)
                .skip_taskbar(true)
                .initialization_script(script)
                .on_navigation(move |u| {
                    if u.host_str() == Some("ic-result.invalid") {
                        let text = url::form_urlencoded::parse(format!("v={}", u.fragment().unwrap_or("")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default();
                        if let Some(t) = tx2.lock().unwrap().take() {
                            let _ = t.send(text);
                        }
                        return false;
                    }
                    true
                })
                .build()
                .map_err(|e| e.to_string())?;
            let r = tokio::time::timeout(Duration::from_secs(25), rx).await;
            let _ = w.destroy();
            match r {
                Ok(Ok(text)) => serde_json::from_str(&text).map_err(|e| e.to_string()),
                _ => Err(t("kick.timeout", &[])),
            }
        })
    })
}

fn build_windows(app: &Shared) -> tauri::Result<()> {
    let s = app.settings();
    let b = app.visible_bounds(s.overlay.bounds);
    let scale = app.area_for(b).scale.max(0.5);
    let overlay = WebviewWindowBuilder::new(&app.handle, "overlay", WebviewUrl::App("overlay.html".into()))
        .title("Immersive Chat Overlay")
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
        .focusable(false)
        .visible(false)
        .content_protected(s.general.hide_from_capture)
        // Rough size for the first frame; `place_window` then sets the exact pixels.
        .inner_size(b.width as f64 / scale, b.height as f64 / scale)
        .build()?;
    place_window(&overlay, b);
    // Stick to the monitor borders while it is dragged in edit mode.
    snap::install(focus::hwnd_of(&overlay));
    if cfg!(windows) {
        let _ = overlay.set_ignore_cursor_events(true);
    }
    {
        let me = app.clone();
        overlay.on_window_event(move |e| {
            // Only what the user does in edit mode is remembered. Windows also moves windows on
            // its own (monitor unplugged, resolution changed), and that must not overwrite it.
            if let WindowEvent::Moved(_) | WindowEvent::Resized(_) = e {
                if me.ui.lock().unwrap().edit_mode {
                    me.save_overlay_bounds(None);
                }
            }
            // Alt+F4 in edit mode would destroy the overlay until the next start: it only
            // ends edit mode.
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                if me.ui.lock().unwrap().edit_mode {
                    me.set_edit_mode(false);
                }
            }
        });
    }
    if s.overlay.visible {
        // Give the page a moment to paint so it doesn't flash white.
        let me = app.clone();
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

    let reply = WebviewWindowBuilder::new(&app.handle, "reply", WebviewUrl::App("reply.html".into()))
        .title("Immersive Chat Reply")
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
        .content_protected(s.general.hide_from_capture)
        .inner_size(REPLY_WIDTH_MIN, 120.0)
        .build()?;
    let me = app.clone();
    reply.on_window_event(move |e| {
        // Clicking back into the game closes the box without stealing focus again.
        if let WindowEvent::Focused(false) = e {
            if me.ui.lock().unwrap().reply_open {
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

fn build_tray(app: &Shared) -> tauri::Result<()> {
    let menu = app.build_menu()?;
    let me = app.clone();
    let me2 = app.clone();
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
    *app.tray.lock().unwrap() = Some(b.build(&app.handle)?);
    Ok(())
}

/// Routes events from the chat sources to the hub and the pages.
fn spawn_event_loop(app: Shared, mut rx: mpsc::UnboundedReceiver<Ev>) {
    tauri::async_runtime::spawn(async move {
        while let Some(ev) = rx.recv().await {
            match ev {
                Ev::Status(p, s) => {
                    if s.state == "connected" {
                        app.viewers_now.notify_one();
                    }
                    if p == Platform::Twitch && s.state == "connected" && app.twitch.can_send() {
                        app.auth_failures.store(0, Ordering::Relaxed);
                    }
                    app.hub.set_status(p, s);
                    app.emit("chat:state", app.state());
                    let me = app.clone();
                    let _ = app.handle.run_on_main_thread(move || me.update_tray());
                }
                Ev::Msg(mut m) => {
                    // Our own YouTube messages come back through the reader: confirm the local copy.
                    match app.ytweb.match_echo(&mut m) {
                        crate::ytweb::Echo::Confirmed(d) => {
                            app.hub.delivery(&d);
                            app.emit("chat:delivery", d);
                            continue;
                        }
                        crate::ytweb::Echo::Late(local) => {
                            let r = Removal { platform: Some(Platform::Youtube), ids: Some(vec![local]), ..Default::default() };
                            app.hub.remove(&r);
                            app.emit("chat:remove", r);
                        }
                        crate::ytweb::Echo::None => {}
                    }
                    // (Bound first, so the settings are not locked while the pages are told.)
                    let shown = app.hub.accept(m, &app.settings.read().unwrap());
                    if let Some(m) = shown {
                        app.emit("chat:message", m);
                    }
                }
                Ev::Remove(r) => {
                    app.hub.remove(&r);
                    app.emit("chat:remove", r);
                }
                Ev::Delivery(d) => {
                    app.hub.delivery(&d);
                    app.emit("chat:delivery", d);
                }
                Ev::Held(u) => {
                    // Shown once: our own decision and Twitch's report of it both arrive.
                    if app.hub.held(&u) {
                        app.emit("chat:held", u);
                    }
                }
                Ev::Avatar { platform, login, url } => app.emit("chat:avatar", json!({ "platform": platform, "login": login, "url": url })),
                Ev::Emotes => app.emit("chat:emotes", ()),
                Ev::TwitchAuthFailed => {
                    let me = app.clone();
                    tokio::spawn(async move { me.on_twitch_auth_failed().await });
                }
            }
        }
    });
}

/// Asks for the viewer counts once a minute while the counter is on, and right away when it
/// is turned on or a source connects.
fn spawn_viewer_counter(app: std::sync::Weak<App>) {
    tauri::async_runtime::spawn(async move {
        loop {
            let Some(me) = app.upgrade() else { return };
            if me.settings().general.show_viewer_count {
                let before = me.hub.viewers.lock().unwrap().clone();
                let counts = crate::viewers::fetch(me.viewer_targets(), &before).await;
                // The counter may have been turned off while asking.
                if me.settings().general.show_viewer_count {
                    me.set_viewers(counts);
                }
            } else {
                me.set_viewers(Default::default());
            }
            let wait = async {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(crate::viewers::INTERVAL_SECS)) => {}
                    _ = me.viewers_now.notified() => {
                        // A source that just connected: give its status a moment to settle.
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            };
            wait.await;
        }
    });
}

/// Writes settings at most twice a second (dragging the overlay sends many moves).
fn spawn_saver(app: std::sync::Weak<App>, mut rx: mpsc::UnboundedReceiver<()>) {
    tauri::async_runtime::spawn(async move {
        while rx.recv().await.is_some() {
            tokio::time::sleep(Duration::from_millis(500)).await;
            while rx.try_recv().is_ok() {}
            let Some(app) = app.upgrade() else { return };
            let s = app.settings();
            app.file.save(&s);
        }
    });
}

pub fn run() {
    crate::logbuf::install();
    // Lets the sources use tokio::spawn from any thread, including the UI thread.
    let tauri::async_runtime::RuntimeHandle::Tokio(rt) = tauri::async_runtime::handle();
    let _guard = rt.enter();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(a) = app.try_state::<Shared>() {
                a.open_settings(None);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, sc, ev| {
                    if ev.state() != ShortcutState::Pressed {
                        return;
                    }
                    let Some(a) = app.try_state::<Shared>().map(|s| s.inner().clone()) else { return };
                    // On Windows hotkeys already arrive on the main thread. Elsewhere they come on
                    // the hotkey thread, which must not wait for the main thread: that one may be
                    // waiting for it, to (un)register the chat history keys.
                    if cfg!(windows) {
                        a.on_shortcut(sc);
                    } else {
                        let sc = *sc;
                        let _ = app.run_on_main_thread(move || a.on_shortcut(&sc));
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![ipc])
        .setup(|tapp| {
            let handle = tapp.handle().clone();
            let dir = handle.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            let file = SettingsFile { path: dir.join("settings.json") };
            let settings = file.load();
            i18n::set_lang(&settings.general.language);
            *crate::twitch::SETTINGS_VIEW.lock().unwrap() = Some((settings.twitch.hide_badges, settings.general.highlight_mentions));
            let settings = Arc::new(RwLock::new(settings));
            let (tx, rx) = mpsc::unbounded_channel();
            *crate::twitch::AVATAR_SINK.lock().unwrap() = Some(tx.clone());
            let (save_tx, save_rx) = mpsc::unbounded_channel();
            let kick = Arc::new(Kick::default());
            *kick.browser_json.lock().unwrap() = Some(browser_json(handle.clone()));
            let app: Shared = Arc::new(App {
                handle: handle.clone(),
                ctx: Ctx { tx, settings: settings.clone() },
                settings,
                file,
                tokens: TokenFile { path: dir.join("twitch-token.bin") },
                login: Mutex::new(None),
                hub: Hub::default(),
                twitch: Arc::new(Twitch::default()),
                youtube: Arc::new(YouTube::default()),
                kick,
                chzzk: Runner::default(),
                soop: Runner::default(),
                bilibili: Runner::default(),
                discord: Arc::new(Discord::new(dir.join("discord-bot.bin"))),
                discord_kit: Arc::new(crate::platforms::discordkit::DiscordKit::new(handle.clone(), handle.path().app_local_data_dir()?)),
                ui: Mutex::new(Ui::default()),
                viewers_now: tokio::sync::Notify::new(),
                update: Mutex::new(None),
                pending_update: Mutex::new(None),
                device: Mutex::new(None),
                tray: Mutex::new(None),
                shortcuts: Mutex::new(vec![]),
                history_keys: tokio::sync::Mutex::new(()),
                save_tx,
                auth_lock: tokio::sync::Mutex::new(()),
                auth_failures: AtomicU32::new(0),
                ytweb: crate::ytweb::YtWeb::new(handle.clone(), dir.clone(), handle.path().app_local_data_dir()?),
            });
            {
                let weak = Arc::downgrade(&app);
                app.ytweb.on_change(Arc::new(move || {
                    if let Some(me) = weak.upgrade() {
                        me.emit("chat:state", me.state());
                    }
                }));
            }
            handle.manage(app.clone());
            spawn_saver(Arc::downgrade(&app), save_rx);
            spawn_event_loop(app.clone(), rx);
            spawn_viewer_counter(Arc::downgrade(&app));
            build_windows(&app)?;
            build_tray(&app)?;
            let failed = app.register_hotkeys();
            if !failed.is_empty() {
                // A moment later, so the overlay page is there to show the notice.
                let me = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    me.report_hotkeys(&failed);
                });
            }

            // After sleep: the sources reconnect themselves; the Twitch login is checked again.
            {
                let me = app.clone();
                crate::power::spawn_watchdog(move || {
                    let me = me.clone();
                    tokio::spawn(async move { me.revalidate().await });
                });
            }

            let me = app.clone();
            tauri::async_runtime::spawn(async move {
                let s = me.settings();
                let mut unchecked = false;
                let mut expired = false;
                if let Some(tk) = me.tokens.load() {
                    let _one_at_a_time = me.auth_lock.lock().await;
                    let keep = |fresh: &Tokens| me.tokens.save(Some(fresh));
                    match auth::ensure_valid(&s.client_id, &tk, &keep).await {
                        Ok(l) => {
                            expired = l.is_none();
                            me.tokens.save(l.as_ref().map(|(t, _)| t));
                            *me.login.lock().unwrap() = l;
                        }
                        // Offline at start: keep the token, Twitch connects read-only for now
                        // and the login is checked again below.
                        Err(e) => {
                            log::warn!("Twitch login check: {e}");
                            unchecked = true;
                        }
                    }
                }
                me.start_twitch();
                if expired {
                    // Say so: otherwise the reply box is the first place the user notices.
                    me.system(&t("twitch.expired", &[]));
                }
                if unchecked {
                    let m = me.clone();
                    tokio::spawn(async move {
                        for secs in [15, 60, 300] {
                            tokio::time::sleep(Duration::from_secs(secs)).await;
                            if m.login.lock().unwrap().is_some() {
                                break;
                            }
                            m.revalidate().await;
                        }
                    });
                }
                me.youtube.start(me.ctx.clone());
                me.kick.start(me.ctx.clone());
                me.chzzk.start(me.ctx.clone());
                me.soop.start(me.ctx.clone());
                me.bilibili.start(me.ctx.clone());
                me.start_discord();
                if std::env::var_os("IMMERSIVE_CHAT_DEMO").is_some() {
                    crate::demo::start(me.ctx.clone());
                }
                let has_source = !s.twitch.channel.is_empty() || !s.youtube.source.is_empty() || [Platform::Kick, Platform::Chzzk, Platform::Soop, Platform::Bilibili, Platform::Discord].iter().any(|p| s.read_only(*p).is_some_and(|k| !k.channel.is_empty()))
                    || me.login.lock().unwrap().is_some();
                let setup_done = s.setup_done;
                let open_settings = s.general.open_settings_on_start;
                let m2 = me.clone();
                let _ = me.handle.run_on_main_thread(move || {
                    m2.update_tray();
                    if !setup_done {
                        m2.open_setup();
                    } else if open_settings || !has_source {
                        m2.open_settings(None);
                    }
                });

                // Hourly token check (Twitch requires it) and the z-order keeper.
                let m3 = me.clone();
                tokio::spawn(async move {
                    let mut tick = tokio::time::interval(Duration::from_secs(3600));
                    tick.tick().await;
                    loop {
                        tick.tick().await;
                        m3.revalidate().await;
                    }
                });
                if cfg!(windows) {
                    let m4 = me.clone();
                    tokio::spawn(async move {
                        loop {
                            tokio::time::sleep(Duration::from_secs(4)).await;
                            let m = m4.clone();
                            let _ = m4.handle.run_on_main_thread(move || {
                                let (edit, reply) = {
                                    let ui = m.ui.lock().unwrap();
                                    (ui.edit_mode, ui.reply_open)
                                };
                                if let Some(w) = m.win("overlay") {
                                    if !edit && w.is_visible().unwrap_or(false) {
                                        focus::keep_on_top(focus::hwnd_of(&w));
                                    }
                                }
                                if reply {
                                    if let Some(w) = m.win("reply") {
                                        focus::keep_on_top(focus::hwnd_of(&w));
                                    }
                                }
                            });
                        }
                    });
                }

                // Look for updates now and then every six hours. A signed update is downloaded
                // and installed right away (the app restarts by itself). While an update is
                // known but not installed yet (the release is still being built, or the user
                // is busy in edit mode or the reply box), look again every ten minutes.
                let version = me.handle.package_info().version.to_string();
                loop {
                    let busy = me.update.lock().unwrap().as_ref().is_some_and(|u| u.installing);
                    let mut found = false;
                    if !busy {
                        if let Some((u, pending)) = updates::check(&me.handle, REPO, &version).await {
                            found = true;
                            *me.pending_update.lock().unwrap() = pending;
                            let m5 = me.clone();
                            let _ = me.handle.run_on_main_thread(move || {
                                m5.set_update(Some(u));
                                m5.install_update(true);
                            });
                        }
                    }
                    let wait = if found { 10 * 60 } else { 6 * 3600 };
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                }
            });
            Ok(())
        });

    let app = builder.build(tauri::generate_context!()).expect("Immersive Chat could not start");
    app.run(|handle, ev| match ev {
        // Keep running in the tray when the settings window closes.
        tauri::RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        tauri::RunEvent::Exit => {
            if let Some(a) = handle.try_state::<Shared>() {
                a.file.save(&a.settings());
                let _ = handle.global_shortcut().unregister_all();
            }
        }
        _ => {}
    });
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

    use super::{default_bounds_in, issue_link, on_any_monitor, reply_bounds, safe_link, Area, MAX_LINK};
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

    #[test]
    fn links_for_the_browser() {
        assert!(safe_link("https://github.com/snaketech-tu/immersive-chat/releases/tag/v1").is_some());
        assert!(safe_link("https://dev.twitch.tv/console/apps/create").is_some());
        assert!(safe_link("http://github.com/x").is_none());
        assert!(safe_link("https://github.com.evil.example/x").is_none());
        assert!(safe_link("file:///C:/Windows/System32/calc.exe").is_none());
        assert!(safe_link("javascript:alert(1)").is_none());
    }

    #[test]
    fn bug_report_link_fits_windows() {
        let log: Vec<String> = (0..40).map(|i| format!("12:00:{i:02} WARN  something went wrong with a rather long line #{i}")).collect();
        let diag = format!("Immersive Chat 0.2.0\nTwitch: connected\nYouTube: off\nKick: off\nCapture protection: true\n--- Log ---\n{}", log.join("\n"));
        let link = issue_link("Overlay ist weg", "Was ist passiert?\nNichts mehr zu sehen.", &diag);
        assert!(link.len() <= MAX_LINK, "{}", link.len());
        assert!(link.starts_with("https://github.com/snaketech-tu/immersive-chat/issues/new?title=Overlay"));
        assert!(link.contains("Immersive+Chat+0.2.0"), "summary lines are kept");
        assert!(link.contains("%2339"), "newest log line is kept");
        assert!(!link.contains("%230%0A"), "oldest log line is dropped first");
        // Even an endless description still gives a link that opens.
        assert!(issue_link("t", &"äö ".repeat(5000), &diag).len() <= MAX_LINK);
        assert!(!issue_link("t", "short", "").contains("Diagnostics"));
    }
}
