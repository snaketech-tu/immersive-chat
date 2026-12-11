//! The Tauri side: windows (overlay, reply box, settings), tray, global hotkeys, the IPC
//! channels the pages use, Twitch login, and wiring the chat sources to the UI.

use crate::focus::{self, Hwnd};
use crate::ipc::{Scroll, ScrollEnd};
use crate::pages::{Avatar, BusyHotkey, ChatState, DiscordBot, DiscordState, Event, History, MaxLength, ReplyOpen, User as PageUser, View, YoutubeState};
use crate::hub::{Ctx, Ev, Hub};
use crate::i18n::{self, t};
use crate::model::{DeliveryUpdate, Platform, Removal, SourceState};
use crate::platforms::bilibili::Bilibili;
use crate::platforms::chzzk::Chzzk;
use crate::platforms::discord::{self, Discord};
use crate::platforms::discordkit::DiscordKit;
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
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use parking_lot::{Mutex, RwLock};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// The argument the system start entry passes, so a start at login stays quiet.
const AUTOSTART_ARG: &str = "--autostart";

const REPO: &str = "snaketech-tu/immersive-chat";
const REPLY_WIDTH_MIN: f64 = 400.0;
const REPLY_WIDTH_MAX: f64 = 640.0;
/// The pages that may talk to the Rust side. Every other window (the hidden one that loads
/// Kick's channel data) shows a web page from the internet and gets no access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overlay,
    Reply,
    Settings,
    Setup,
}

impl Page {
    pub fn of(label: &str) -> Option<Page> {
        match label {
            "overlay" => Some(Page::Overlay),
            "reply" => Some(Page::Reply),
            "settings" => Some(Page::Settings),
            "setup" => Some(Page::Setup),
            _ => None,
        }
    }
}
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

impl Area {
    fn of(m: &tauri::Monitor) -> Self {
        let wa = m.work_area();
        Self { x: f64::from(wa.position.x), y: f64::from(wa.position.y), w: f64::from(wa.size.width), h: f64::from(wa.size.height), scale: m.scale_factor() }
    }
}

#[derive(Default)]
pub(crate) struct Ui {
    pub(crate) edit_mode: bool,
    reply_open: bool,
    game_hwnd: Hwnd,
    /// The window that was in front when edit mode started; it gets the focus back after.
    edit_return_hwnd: Hwnd,
    reply_height: f64,
    /// The current resize drag and where the overlay was when it started (every step works
    /// from there).
    pub(crate) resize_from: Option<(u32, snap::Rect)>,
    /// The chat history hotkey is on: Page Up/Down etc. are taken from the game meanwhile.
    history: bool,
    /// Counts history key presses, so only the latest one's idle timer closes it.
    history_gen: u64,
}

/// What a hotkey or tray entry does.
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Reply,
    ToggleOverlay,
    EditMode,
    History,
    /// One of the keys of the open chat history: scroll it, or close it (`None`).
    HistoryKey(Option<Scroll>),
}

/// While the chat history is open these keys scroll it; they go back to the game after.
const HISTORY_KEYS: [(&str, Option<Scroll>); 5] = [
    ("PageUp", Some(Scroll::Page { page: -1 })),
    ("PageDown", Some(Scroll::Page { page: 1 })),
    ("Control+Home", Some(Scroll::To { to: ScrollEnd::Oldest })),
    ("Control+End", Some(Scroll::To { to: ScrollEnd::Newest })),
    ("Escape", None),
];
/// The chat history closes by itself after this long without one of its keys.
const HISTORY_IDLE: Duration = Duration::from_secs(10);

pub struct App {
    pub(crate) handle: AppHandle,
    pub(crate) settings: Arc<RwLock<Settings>>,
    pub(crate) file: SettingsFile,
    pub(crate) tokens: TokenFile,
    pub(crate) login: Mutex<Option<(Tokens, User)>>,
    pub(crate) hub: Hub,
    pub(crate) ctx: Ctx,
    pub(crate) twitch: Arc<Twitch>,
    pub(crate) youtube: Runner<YouTube>,
    pub(crate) kick: Runner<Kick>,
    pub(crate) chzzk: Runner<Chzzk>,
    pub(crate) soop: Runner<Soop>,
    pub(crate) bilibili: Runner<Bilibili>,
    /// Discord through the user's own bot (reads and replies), when there is one.
    pub(crate) discord: Runner<Discord>,
    /// Discord without a bot: Discord's Streamkit overlay in a hidden window (read-only).
    pub(crate) discord_kit: Runner<DiscordKit>,
    pub(crate) ui: Mutex<Ui>,
    /// Ask for the viewer counts now (the counter was turned on, a source connected).
    pub(crate) viewers_now: tokio::sync::Notify,
    pub(crate) update: Mutex<Option<Update>>,
    /// The signed update behind `update`, when it can be installed in place.
    pub(crate) pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// The version the user was last asked about, so the prompt comes once per version.
    update_asked: Mutex<Option<String>>,
    /// True while the "install the update?" dialog is open.
    update_dialog: AtomicBool,
    pub(crate) device: Mutex<Option<JoinHandle<()>>>,
    pub(crate) tray: Mutex<Option<TrayIcon>>,
    shortcuts: Mutex<Vec<(Shortcut, Action)>>,
    pub(crate) save_tx: mpsc::UnboundedSender<()>,
    /// Only one login check at a time: refresh tokens are single-use, two checks running
    /// together would make the second one fail and log the user out.
    pub(crate) auth_lock: tokio::sync::Mutex<()>,
    /// Times in a row Twitch chat refused a login that Twitch's own check accepts.
    pub(crate) auth_failures: AtomicU32,
    /// Replies to YouTube through the logged-in website.
    pub(crate) ytweb: Arc<crate::ytweb::YtWeb>,
    /// One change of the chat history keys at a time.
    pub(crate) history_keys: tokio::sync::Mutex<()>,
}

type Shared = Arc<App>;

impl App {
    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }

    pub(crate) fn update_settings(&self, patch: &Value) -> Settings {
        let s = {
            let mut w = self.settings.write();
            *w = w.patched(patch);
            w.clone()
        };
        *crate::twitch::HIDE_BADGES.lock() = s.general.hide_badges;
        i18n::set_lang(s.general.language);
        let _ = self.save_tx.send(());
        s
    }

    pub(crate) fn win(&self, label: &str) -> Option<WebviewWindow> {
        self.handle.get_webview_window(label)
    }

    pub(crate) fn emit(&self, ev: &Event) {
        let (name, payload) = ev.split();
        let _ = self.handle.emit(&name, payload);
    }

    pub(crate) fn view(&self) -> View {
        let s = self.settings();
        let theme = themes::find_theme(&s.theme, &s.themes);
        View { settings: s, theme }
    }

    pub(crate) fn state(&self) -> ChatState {
        let platforms = self.hub.status.lock().clone();
        let yt = self.ytweb.account();
        ChatState {
            active_count: platforms.iter().filter(|(_, s)| s.state != SourceState::Off).count() as u32,
            platforms,
            user: self.login.lock().as_ref().map(|(_, u)| PageUser { login: u.login.clone() }),
            can_send: self.twitch.can_send(),
            twitch_channel: self.twitch.channel(),
            youtube: YoutubeState { logged_in: yt.logged_in, account: yt.handle, can_send: self.ytweb.can_send() },
            discord: self.discord_state(),
            max_length: MaxLength { twitch: MAX_MESSAGE_LENGTH as u32, youtube: crate::ytweb::MAX_LENGTH as u32, discord: discord::MAX_LENGTH as u32 },
            viewers: *self.hub.viewers.lock(),
        }
    }

    pub(crate) fn discord_state(&self) -> DiscordState {
        let bot = self.discord.bot().map(|b| DiscordBot { invite_url: b.invite_url(), name: b.name, app_id: b.app_id, intent: b.intent });
        DiscordState {
            can_send: bot.is_some() && self.hub.state(Platform::Discord) == SourceState::Connected,
            bot,
            channel: self.settings().discord.channel_name,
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
            self.discord_kit.start(self.ctx.clone());
        }
    }

    fn start_twitch(&self) {
        self.start_twitch_as(false);
    }

    fn start_twitch_as(&self, read_only: bool) {
        let login = self.login.lock().clone();
        let typed = self.settings().twitch_client_id();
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
    fn clear_chat(&self, platform: Platform) {
        self.remove(Removal::All { platform });
    }

    fn remove(&self, r: Removal) {
        self.hub.remove(&r);
        self.emit(&Event::Remove(r));
    }

    fn deliver(&self, d: DeliveryUpdate) {
        self.hub.delivery(&d);
        self.emit(&Event::Delivery(d));
    }

    pub(crate) fn emit_state(&self) {
        self.emit(&Event::State(self.state()));
    }

    fn start(&self, p: Platform) {
        let ctx = self.ctx.clone();
        match p {
            Platform::Twitch => self.start_twitch(),
            Platform::Youtube => self.youtube.start(ctx),
            Platform::Kick => self.kick.start(ctx),
            Platform::Chzzk => self.chzzk.start(ctx),
            Platform::Soop => self.soop.start(ctx),
            Platform::Bilibili => self.bilibili.start(ctx),
            Platform::Discord => self.start_discord(),
        }
    }

    /// Connect a source anew. Twitch keeps what is on screen when the channel stays the same.
    pub(crate) fn restart(&self, p: Platform) {
        if p != Platform::Twitch {
            self.clear_chat(p);
        }
        self.start(p);
    }

    fn stop_all(&self) {
        self.twitch.stop();
        self.youtube.stop();
        self.kick.stop();
        self.chzzk.stop();
        self.soop.stop();
        self.bilibili.stop();
        self.discord.stop();
        self.discord_kit.stop();
    }

    pub(crate) fn apply_settings(&self, before: &Settings, after: &Settings) {
        if before.twitch.channel != after.twitch.channel
            || before.client_id != after.client_id
            || before.providers != after.providers
            || before.twitch.redemptions != after.twitch.redemptions
            || before.twitch.automod != after.twitch.automod
        {
            self.restart(Platform::Twitch);
        }
        for p in Platform::ALL.into_iter().skip(1) {
            if before.channel(p) != after.channel(p) {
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
        let st = self.hub.status.lock().clone();
        let on = |p: Platform| st[p].state == SourceState::Connected;
        let twitch = if on(Platform::Twitch) {
            let d = self.twitch.data.lock();
            d.helix.clone().filter(|_| !d.channel.is_empty()).map(|h| (h, d.channel.clone()))
        } else {
            None
        };
        let youtube = youtube::current_video().filter(|_| on(Platform::Youtube)).map(|v| (v, youtube::client_version()));
        let kick = on(Platform::Kick).then(|| (s.kick.channel.clone(), self.kick.browser_json.lock().clone()));
        crate::viewers::Targets {
            twitch,
            youtube,
            kick,
            chzzk: on(Platform::Chzzk).then(|| s.chzzk.channel.clone()),
            soop: on(Platform::Soop).then(|| s.soop.channel.clone()),
        }
    }

    fn set_viewers(&self, c: crate::viewers::Counts) {
        if std::mem::replace(&mut *self.hub.viewers.lock(), c) != c {
            self.emit_state();
        }
    }

    /// The client ID for token calls: the one the login was made with, else the one typed
    /// in the settings (which the user may have changed or cleared since).
    pub(crate) fn token_client_id(&self) -> String {
        let own = self.login.lock().as_ref().map(|(_, u)| u.client_id.clone()).filter(|c| !c.is_empty());
        own.unwrap_or_else(|| self.settings().twitch_client_id())
    }

    fn access_token(&self) -> Option<String> {
        self.login.lock().as_ref().map(|(t, _)| t.access_token.clone())
    }

    pub(crate) fn set_login(&self, l: Option<(Tokens, User)>) {
        let key = |x: Option<&(Tokens, User)>| x.map(|(t, u)| (t.access_token.clone(), u.login.clone()));
        let changed = key(self.login.lock().as_ref()) != key(l.as_ref());
        self.tokens.save(l.as_ref().map(|(t, _)| t));
        *self.login.lock() = l;
        if changed {
            self.auth_failures.store(0, Ordering::Relaxed);
            self.restart(Platform::Twitch);
            self.emit_state();
            self.update_tray();
        }
    }

    /// Check the saved Twitch login (Twitch asks apps to do this hourly) and refresh it.
    /// Also picks up a saved login that could not be checked at the last start (no internet).
    async fn revalidate(&self) {
        let _one_at_a_time = self.auth_lock.lock().await;
        let before = self.access_token();
        let current = self.login.lock().as_ref().map(|(t, _)| t.clone());
        let Some(tk) = current.or_else(|| self.tokens.load()) else { return };
        // New tokens are stored at once: the old refresh token is used up by then.
        // (Not after a logout in the meantime, which must stay a logout.)
        let keep = |fresh: &Tokens| {
            if self.access_token() != before {
                return;
            }
            self.tokens.save(Some(fresh));
            if let Some((t, _)) = self.login.lock().as_mut() {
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
            self.emit_state();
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
        self.handle.available_monitors().map(|l| l.iter().map(Area::of).collect()).unwrap_or_default()
    }

    fn primary_area(&self) -> Area {
        let primary = self.handle.primary_monitor().ok().flatten().map(|m| Area::of(&m));
        primary
            .or_else(|| self.monitors().first().copied())
            .unwrap_or(Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0, scale: 1.0 })
    }

    /// The monitor the middle of `b` is on.
    fn area_for(&self, b: Bounds) -> Area {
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

    pub(crate) fn set_overlay_bounds(&self, b: Bounds) {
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
        let _ = w.set_ignore_cursor_events(!self.ui.lock().edit_mode);
    }

    fn set_overlay_visible(&self, visible: bool) {
        let Some(w) = self.win("overlay") else { return };
        if visible {
            self.show_overlay(&w);
        } else {
            self.end_history(false);
            if self.ui.lock().edit_mode {
                self.set_edit_mode(false);
            }
            let _ = w.hide();
        }
        self.update_settings(&json!({ "overlay": { "visible": visible } }));
        self.update_tray();
    }

    /// Edit mode = the opposite of Ghost Chat's "vanish": visible frame, draggable, clickable.
    pub(crate) fn set_edit_mode(&self, on: bool) {
        let Some(w) = self.win("overlay") else { return };
        if on {
            self.end_history(false);
        }
        let own = focus::hwnd_of(&w);
        let back_to = {
            let mut ui = self.ui.lock();
            ui.edit_mode = on;
            if on {
                let fg = focus::foreground();
                ui.edit_return_hwnd = if fg == own { 0 } else { fg };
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
        self.emit(&Event::EditMode(on));
        self.update_tray();
    }

    pub(crate) fn center_overlay(&self) {
        let b = self.overlay_bounds();
        let a = self.area_for(b);
        self.set_overlay_bounds(Bounds { x: (a.x + (a.w - f64::from(b.width)) / 2.0).round() as i32, y: (a.y + (a.h - f64::from(b.height)) / 2.0).round() as i32, ..b });
        if !self.overlay_visible() {
            self.set_overlay_visible(true);
        }
    }

    pub(crate) fn apply_capture_protection(&self) {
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
    pub(crate) fn place_reply(&self, height: f64) {
        let Some(w) = self.win("reply") else { return };
        self.ui.lock().reply_height = height;
        let ob = self.overlay_bounds();
        place_window(&w, reply_bounds(ob, self.area_for(ob), height));
    }

    fn open_reply(&self) {
        let Some(w) = self.win("reply") else { return };
        if self.ui.lock().reply_open {
            return self.close_reply(true);
        }
        // The box takes over from the history hotkey and keeps the view where it is.
        self.end_history(true);
        let own = focus::hwnd_of(&w);
        let fg = focus::foreground();
        let height = {
            let mut ui = self.ui.lock();
            ui.game_hwnd = if fg != 0 && fg != own { fg } else { 0 };
            ui.reply_open = true;
            ui.reply_height
        };
        self.place_reply(if height > 0.0 { height } else { 120.0 });
        self.emit(&Event::ReplyOpen(ReplyOpen { targets: self.hub.reply_targets(), held: self.hub.held_pending(), state: self.state() }));
        let _ = w.show();
        let _ = w.set_focus();
        focus::bring_to_front(own);
        self.emit(&Event::ReplyMode(true));
    }

    pub(crate) fn close_reply(&self, restore_focus: bool) {
        let game = {
            let mut ui = self.ui.lock();
            if !ui.reply_open {
                return;
            }
            ui.reply_open = false;
            std::mem::take(&mut ui.game_hwnd)
        };
        self.emit(&Event::ReplyMode(false));
        self.emit(&Event::ReplyClosed);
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

    /// The settings and setup windows: brought to the front when open (then true), else
    /// built. `closed` runs once the user closed it.
    fn open_page(self: &Arc<Self>, label: &str, size: [f64; 4], script: &str, closed: fn(&Self)) -> bool {
        if let Some(w) = self.win(label) {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return true;
        }
        let me = Arc::clone(self);
        let b = WebviewWindowBuilder::new(&self.handle, label, WebviewUrl::App(format!("{label}.html").into()))
            .title("Immersive Chat")
            .inner_size(size[0], size[1])
            .min_inner_size(size[2], size[3])
            .background_color(tauri::window::Color(24, 24, 27, 255))
            .initialization_script(script);
        match if label == "setup" { b.center() } else { b }.build() {
            Ok(w) => w.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    closed(&me);
                }
            }),
            Err(e) => log::error!("{label} window: {e}"),
        }
        false
    }

    pub(crate) fn open_settings(self: &Arc<Self>, tab: Option<&str>) {
        let script = tab.map(|t| format!("if (!location.hash) history.replaceState(null, '', '#{t}');")).unwrap_or_default();
        // Closing it re-registers the hotkeys, in case recording one was interrupted.
        if self.open_page("settings", [860.0, 820.0, 680.0, 520.0], &script, |me| drop(me.register_hotkeys())) {
            if let Some(tab) = tab {
                self.emit(&Event::SettingsTab(tab.into()));
            }
        }
        self.offer_update(false);
    }

    // ------------------------------------------------------------------ first-run setup

    /// The setup wizard: channel, optional Twitch login, hotkeys, overlay placement. It opens
    /// by itself until it was finished or closed once, and from the tray or settings after.
    /// Closed early counts as skipped: it can be opened again from the tray.
    pub(crate) fn open_setup(self: &Arc<Self>) {
        self.open_page("setup", [640.0, 680.0, 520.0, 560.0], "", Self::finish_setup);
    }

    pub(crate) fn finish_setup(&self) {
        if self.ui.lock().edit_mode {
            self.set_edit_mode(false);
        }
        if !self.settings().setup_done {
            self.update_settings(&json!({ "setupDone": true }));
        }
    }

    // ------------------------------------------------------------------ hotkeys & tray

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
    fn report_hotkeys(&self, failed: &[BusyHotkey]) {
        if failed.is_empty() {
            return;
        }
        log::warn!("hotkeys already in use: {failed:?}");
        let keys: Vec<&str> = failed.iter().map(|f| f.accel.as_str()).collect();
        self.system(&t("hotkeys.busy", &[("keys", &keys.join(", "))]));
    }

    fn on_shortcut(self: &Arc<Self>, sc: &Shortcut) {
        let action = self.shortcuts.lock().iter().find(|(s, _)| s == sc).map(|(_, a)| *a);
        if let Some(a) = action {
            self.act(a);
        }
    }

    fn act(self: &Arc<Self>, action: Action) {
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
    fn start_history(self: &Arc<Self>) {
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
    fn end_history(&self, keep_view: bool) {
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
    fn sync_history_keys(&self) {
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
    fn arm_history_timer(self: &Arc<Self>) {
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

    fn status_line(&self) -> String {
        let p = self.hub.status.lock().clone();
        let on: Vec<String> = p.iter().filter(|(_, s)| s.state != SourceState::Off).map(|(p, s)| format!("{}: {}", p.name(), t(&format!("state.{}", s.state.key()), &[]))).collect();
        if on.is_empty() {
            t("tray.noSource", &[])
        } else {
            on.join(" · ")
        }
    }

    fn build_menu(&self) -> tauri::Result<Menu<tauri::Wry>> {
        let h = &self.handle;
        let item = |id: &str, text: String, enabled: bool| MenuItem::with_id(h, id, text, enabled, None::<&str>);
        let entry = |id: &str| item(id, t(&format!("tray.{id}"), &[]), true);
        let check = |id: &str, on: bool| CheckMenuItem::with_id(h, id, t(&format!("tray.{id}"), &[]), true, on, None::<&str>);
        let who = self.login.lock().as_ref().map_or_else(|| t("tray.loggedOut", &[]), |(_, u)| t("tray.loggedIn", &[("login", &u.login)]));
        let menu = Menu::with_items(h, &[&item("status", self.status_line(), false)?, &item("user", who, false)?])?;
        if let Some(u) = self.update.lock().as_ref() {
            let key = if u.installing { "tray.updating" } else if u.installable { "tray.updateInstall" } else { "tray.update" };
            menu.append(&item("update", t(key, &[("version", &u.version)]), !u.installing)?)?;
        }
        let reply = format!("{}  ({})", t("tray.reply", &[]), self.settings().hotkeys.reply);
        let edit = self.ui.lock().edit_mode;
        menu.append_items(&[&PredefinedMenuItem::separator(h)?, &item("reply", reply, true)?, &check("show", self.overlay_visible())?, &check("vanish", edit)?, &entry("center")?])?;
        menu.append_items(&[&PredefinedMenuItem::separator(h)?, &entry("settings")?, &entry("setup")?, &entry("config")?, &entry("quit")?])?;
        Ok(menu)
    }

    fn set_update(&self, u: Option<Update>) {
        (*self.update.lock()).clone_from(&u);
        self.emit(&Event::Update(u));
        self.update_tray();
    }

    /// Open a link in the browser, if it is one `safe_link` lets through.
    pub(crate) fn open_link(&self, raw: &str) {
        if let Some(link) = safe_link(raw) {
            let _ = self.handle.opener().open_url(link.as_str(), None::<&str>);
        }
    }

    /// Asks whether to install the update now. `clicked` is the user picking it in the tray
    /// or the settings banner. Otherwise it only asks while the settings window is open, once
    /// per version: a dialog popping up over a game would take its focus. Without a signed
    /// update there is nothing to install in place, so a click opens the release page.
    pub(crate) fn offer_update(self: &Arc<Self>, clicked: bool) {
        let Some(info) = self.update.lock().clone() else { return };
        if info.installing {
            return;
        }
        if !info.installable {
            if clicked {
                self.open_link(&info.url);
            }
            return;
        }
        let settings = self.win("settings").filter(|w| w.is_visible().unwrap_or(false));
        if !clicked && settings.is_none() {
            return;
        }
        {
            let mut asked = self.update_asked.lock();
            if !clicked && asked.as_deref() == Some(info.version.as_str()) {
                return;
            }
            *asked = Some(info.version.clone());
        }
        if self.update_dialog.swap(true, Ordering::SeqCst) {
            return;
        }
        let current = self.handle.package_info().version.to_string();
        let mut message = t("update.ask", &[("version", &info.version), ("current", &current)]);
        let notes = self.pending_update.lock().as_ref().and_then(|u| u.body.as_deref()).map(updates::dialog_notes).unwrap_or_default();
        if !notes.is_empty() {
            message = format!("{message}\n\n{}\n{notes}", t("update.whatsNew", &[]));
        }
        let mut dialog = self
            .handle
            .dialog()
            .message(message)
            .title(t("update.title", &[]))
            .kind(MessageDialogKind::Info)
            .buttons(MessageDialogButtons::OkCancelCustom(t("update.install", &[]), t("update.later", &[])));
        if let Some(w) = &settings {
            dialog = dialog.parent(w);
        }
        let me = Arc::clone(self);
        dialog.show(move |yes| {
            me.update_dialog.store(false, Ordering::SeqCst);
            if yes {
                let m = Arc::clone(&me);
                let _ = me.handle.run_on_main_thread(move || m.install_update());
            }
        });
    }

    /// Downloads and installs the update the user agreed to, then restarts. Without a signed
    /// update (or when installing fails) it opens the release page instead.
    fn install_update(self: &Arc<Self>) {
        let Some(info) = self.update.lock().clone() else { return };
        if info.installing {
            return;
        }
        let Some(pending) = self.pending_update.lock().clone() else {
            self.open_link(&info.url);
            return;
        };
        log::info!("installing update {}", info.version);
        self.set_update(Some(Update { installing: true, ..info.clone() }));
        let me = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            // On Windows the installer ends the app while installing: no exit event follows.
            // (Should the install fail, the lines logged after the mark undo it.)
            crate::logbuf::clean_exit();
            match updates::install(pending).await {
                Ok(()) => me.handle.restart(),
                Err(e) => {
                    log::warn!("update {}: {e}", info.version);
                    let m = Arc::clone(&me);
                    let _ = me.handle.run_on_main_thread(move || {
                        m.set_update(Some(Update { installing: false, ..info.clone() }));
                        m.open_link(&info.url);
                    });
                }
            }
        });
    }

    pub(crate) fn update_tray(&self) {
        let Some(tray) = self.tray.lock().clone() else { return };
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
            "update" => self.offer_update(true),
            "reply" => self.act(Action::Reply),
            "show" => self.act(Action::ToggleOverlay),
            "vanish" => self.act(Action::EditMode),
            "center" => self.center_overlay(),
            "settings" => self.open_settings(None),
            "setup" => self.open_setup(),
            "config" => self.open_config_folder(),
            "quit" => {
                self.stop_all();
                self.handle.exit(0);
            }
            _ => {}
        }
    }

    pub(crate) fn config_dir(&self) -> std::path::PathBuf {
        self.file.path.parent().map(std::path::Path::to_path_buf).unwrap_or_default()
    }

    pub(crate) fn open_config_folder(&self) {
        let _ = self.handle.opener().open_path(self.config_dir().to_string_lossy(), None::<&str>);
    }

    // ------------------------------------------------------------------ diagnostics

    pub(crate) fn diagnostics(&self) -> String {
        let s = self.settings();
        let st = self.hub.status.lock().clone();
        let mut lines = vec![format!("Immersive Chat {} · Tauri {} · {} {}", self.handle.package_info().version, tauri::VERSION, std::env::consts::OS, std::env::consts::ARCH)];
        for (p, x) in st.iter() {
            let extra = match p {
                Platform::Twitch => format!("{} ({})", Some(s.twitch.channel.as_str()).filter(|c| !c.is_empty()).unwrap_or("-"), if self.login.lock().is_some() { "logged in" } else { "anonymous" }),
                _ => x.detail.clone(),
            };
            lines.push(format!("{}: {} {extra}", p.name(), x.state.key()));
        }
        lines.push(format!("Capture protection: {} · focus helper: {} · language: {}", s.general.hide_from_capture, focus::AVAILABLE, s.general.language.code()));
        lines.push("--- Log ---".into());
        lines.extend(crate::logbuf::lines(40));
        if let Some(previous) = crate::logbuf::previous() {
            lines.push("--- Previous session ---".into());
            lines.push(previous);
        }
        lines.join("\n")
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
    let (bx, by, bw) = (f64::from(b.x), f64::from(b.y), f64::from(b.width));
    monitors.iter().any(|a| bx + bw > a.x + 60.0 && bx < a.x + a.w - 60.0 && by + 40.0 > a.y && by < a.y + a.h - 40.0)
}

/// Where the reply box goes for an overlay at `ob` on monitor `a`: below the overlay, above
/// it when there is no room, and always fully on that monitor. `height` is in scaled pixels.
fn reply_bounds(ob: Bounds, a: Area, height: f64) -> Bounds {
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
pub(crate) fn issue_link(title: &str, text: &str, diagnostics: &str) -> String {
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
            let script = r"(function () {
  function check() {
    try {
      var t = (document.body && document.body.innerText || '').trim();
      if (t[0] === '{' || t[0] === '[') { JSON.parse(t); location.href = 'https://ic-result.invalid/#' + encodeURIComponent(t); return; }
    } catch (e) {}
    setTimeout(check, 750);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', check); else check();
})();";
            let target: url::Url = url.parse().map_err(|_| t("kick.timeout", &[]))?;
            let tx2 = Arc::clone(&tx);
            let w = WebviewWindowBuilder::new(&handle, &label, WebviewUrl::External(target))
                .visible(false)
                .skip_taskbar(true)
                .initialization_script(script)
                .on_navigation(move |u| {
                    if u.host_str() == Some("ic-result.invalid") {
                        let text = url::form_urlencoded::parse(format!("v={}", u.fragment().unwrap_or("")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default();
                        if let Some(t) = tx2.lock().take() {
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

/// A see-through, frameless window that stays on top and out of the taskbar.
fn floating<'a>(app: &'a App, label: &str, title: &str, hide_from_capture: bool) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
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

fn build_windows(app: &Shared) -> tauri::Result<()> {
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

fn build_tray(app: &Shared) -> tauri::Result<()> {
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

/// Routes events from the chat sources to the hub and the pages.
fn spawn_event_loop(app: Shared, mut rx: mpsc::UnboundedReceiver<Ev>) {
    tauri::async_runtime::spawn(async move {
        while let Some(ev) = rx.recv().await {
            match ev {
                Ev::Status(p, s) => {
                    if s.state == SourceState::Connected {
                        app.viewers_now.notify_one();
                    }
                    if p == Platform::Twitch && s.state == SourceState::Connected && app.twitch.can_send() {
                        app.auth_failures.store(0, Ordering::Relaxed);
                    }
                    app.hub.set_status(p, s);
                    app.emit_state();
                    let me = Arc::clone(&app);
                    let _ = app.handle.run_on_main_thread(move || me.update_tray());
                }
                Ev::Msg(mut m) => {
                    // Our own YouTube messages come back through the reader: confirm the local copy.
                    match app.ytweb.match_echo(&mut m) {
                        crate::ytweb::Echo::Confirmed(d) => {
                            app.deliver(d);
                            continue;
                        }
                        crate::ytweb::Echo::Late(local) => app.remove(Removal::Ids { platform: Platform::Youtube, ids: vec![local] }),
                        crate::ytweb::Echo::None => {}
                    }
                    // (Bound first, so the settings are not locked while the pages are told.)
                    let (shown, chime) = { let s = app.settings.read(); (app.hub.accept(m, &s), s.general.sound_alerts) };
                    if let Some(m) = shown {
                        if chime && crate::sound::wanted(&m) {
                            crate::sound::play();
                        }
                        app.emit(&Event::Message(m));
                    }
                }
                Ev::Remove(r) => app.remove(r),
                Ev::Delivery(d) => app.deliver(d),
                Ev::Held(u) => {
                    // Shown once: our own decision and Twitch's report of it both arrive.
                    if app.hub.held(&u) {
                        app.emit(&Event::Held(u));
                    }
                }
                Ev::Avatar { platform, login, url } => app.emit(&Event::Avatar(Avatar { platform, login, url })),
                Ev::Emotes => app.emit(&Event::Emotes),
                Ev::TwitchAuthFailed => {
                    let me = Arc::clone(&app);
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
                let before = *me.hub.viewers.lock();
                let counts = crate::viewers::fetch(me.viewer_targets(), &before).await;
                // The counter may have been turned off while asking.
                if me.settings().general.show_viewer_count {
                    me.set_viewers(counts);
                }
            } else {
                me.set_viewers(crate::viewers::Counts::default());
            }
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(crate::viewers::INTERVAL_SECS)) => {}
                () = me.viewers_now.notified() => {
                    // A source that just connected: give its status a moment to settle.
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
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

/// On a Wayland desktop, run under XWayland unless the user chose a backend: global hotkeys
/// and "always on top" only exist for X11 windows (native Wayland has neither for apps).
/// Must run first in `main`, before any thread starts (setting the environment is not thread-safe).
pub fn prefer_x11() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("DISPLAY").is_some() && std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11");
    }
}

pub fn run() {
    crate::logbuf::install();
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let backend = std::env::var("GDK_BACKEND").unwrap_or_default();
        log::info!("Wayland session, GDK backend: {}", if backend.is_empty() { "wayland (no XWayland: no global hotkeys, no always-on-top)" } else { &backend });
    }
    // Lets the sources use tokio::spawn from any thread, including the UI thread.
    let tauri::async_runtime::RuntimeHandle::Tokio(rt) = tauri::async_runtime::handle();
    let _guard = rt.enter();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // Starting the app again opens its settings, unless it's the system start doing it.
            if args.iter().any(|a| a == AUTOSTART_ARG) {
                return;
            }
            if let Some(a) = app.try_state::<Shared>() {
                a.open_settings(None);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec![AUTOSTART_ARG])))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(on_hotkey).build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![crate::ipc::ipc])
        .setup(|tapp| setup(tapp.handle()));

    #[expect(clippy::expect_used, reason = "without its windows the app has nothing to show")]
    let app = builder.build(tauri::generate_context!()).expect("Immersive Chat could not start");
    app.run(|handle, ev| {
        if let tauri::RunEvent::ExitRequested { code: None, api, .. } = &ev {
            // Keep running in the tray when the settings window closes.
            api.prevent_exit();
        } else if let (tauri::RunEvent::Exit, Some(a)) = (&ev, handle.try_state::<Shared>()) {
            a.file.save(&a.settings());
            let _ = handle.global_shortcut().unregister_all();
            crate::logbuf::clean_exit();
        }
    });
}

fn on_hotkey(app: &AppHandle, sc: &Shortcut, ev: tauri_plugin_global_shortcut::ShortcutEvent) {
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

fn setup(handle: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    match handle.path().app_log_dir() {
        Ok(logs) => crate::logbuf::attach_file(&logs),
        Err(e) => log::warn!("no log folder: {e}"),
    }
    let dir = handle.path().app_config_dir()?;
    let local = handle.path().app_local_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let file = SettingsFile { path: dir.join("settings.json") };
    let settings = file.load();
    i18n::set_lang(settings.general.language);
    *crate::twitch::HIDE_BADGES.lock() = settings.general.hide_badges;
    let settings = Arc::new(RwLock::new(settings));
    let (tx, rx) = mpsc::unbounded_channel();
    *crate::twitch::AVATAR_SINK.lock() = Some(tx.clone());
    let (save_tx, save_rx) = mpsc::unbounded_channel();
    let kick = Runner::new(Kick { browser_json: Mutex::new(Some(browser_json(handle.clone()))) });
    let app: Shared = Arc::new(App {
        handle: handle.clone(),
        ctx: Ctx { tx, settings: Arc::clone(&settings) },
        settings,
        file,
        tokens: TokenFile { path: dir.join("twitch-token.bin") },
        login: Mutex::new(None),
        hub: Hub::default(),
        twitch: Arc::new(Twitch::default()),
        youtube: Runner::new(YouTube),
        kick,
        chzzk: Runner::new(Chzzk),
        soop: Runner::new(Soop),
        bilibili: Runner::new(Bilibili),
        discord: Runner::new(Discord::new(dir.join("discord-bot.bin"))),
        discord_kit: Runner::new(DiscordKit::new(handle, &local)),
        ui: Mutex::new(Ui::default()),
        viewers_now: tokio::sync::Notify::new(),
        update: Mutex::new(None),
        pending_update: Mutex::new(None),
        update_asked: Mutex::new(None),
        update_dialog: AtomicBool::new(false),
        device: Mutex::new(None),
        tray: Mutex::new(None),
        shortcuts: Mutex::new(vec![]),
        history_keys: tokio::sync::Mutex::new(()),
        save_tx,
        auth_lock: tokio::sync::Mutex::new(()),
        auth_failures: AtomicU32::new(0),
        ytweb: crate::ytweb::YtWeb::new(handle, &dir, &local),
    });
    let weak = Arc::downgrade(&app);
    app.ytweb.on_change(Arc::new(move || {
        if let Some(me) = weak.upgrade() {
            me.emit_state();
        }
    }));
    handle.manage(Arc::clone(&app));
    spawn_saver(Arc::downgrade(&app), save_rx);
    spawn_event_loop(Arc::clone(&app), rx);
    spawn_viewer_counter(Arc::downgrade(&app));
    build_windows(&app)?;
    build_tray(&app)?;
    let failed = app.register_hotkeys();
    if !failed.is_empty() {
        // A moment later, so the overlay page is there to show the notice.
        let me = Arc::clone(&app);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(4)).await;
            me.report_hotkeys(&failed);
        });
    }
    // After sleep: the sources reconnect themselves; the Twitch login is checked again.
    let me = Arc::clone(&app);
    crate::power::spawn_watchdog(move || {
        let me = Arc::clone(&me);
        tokio::spawn(async move { me.revalidate().await });
    });
    tauri::async_runtime::spawn(startup(app));
    Ok(())
}

/// Outcome of the stored Twitch login at start.
enum LoginCheck {
    Fine,
    Expired,
    /// Offline at start: the token is kept, Twitch connects read-only for now.
    Unchecked,
}

async fn check_login(me: &App) -> LoginCheck {
    let Some(tk) = me.tokens.load() else { return LoginCheck::Fine };
    let _one_at_a_time = me.auth_lock.lock().await;
    let keep = |fresh: &Tokens| me.tokens.save(Some(fresh));
    let client_id = me.settings().twitch_client_id();
    match auth::ensure_valid(&client_id, &tk, &keep).await {
        Ok(l) => {
            let expired = l.is_none();
            me.tokens.save(l.as_ref().map(|(t, _)| t));
            *me.login.lock() = l;
            if expired { LoginCheck::Expired } else { LoginCheck::Fine }
        }
        Err(e) => {
            log::warn!("Twitch login check: {e}");
            LoginCheck::Unchecked
        }
    }
}

async fn startup(me: Shared) {
    let login = check_login(&me).await;
    me.start_twitch();
    match login {
        LoginCheck::Fine => {}
        // Say so: otherwise the reply box is the first place the user notices.
        LoginCheck::Expired => me.system(&t("twitch.expired", &[])),
        LoginCheck::Unchecked => {
            let m = Arc::clone(&me);
            tokio::spawn(async move {
                for secs in [15, 60, 300] {
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                    if m.login.lock().is_some() {
                        break;
                    }
                    m.revalidate().await;
                }
            });
        }
    }
    for p in Platform::ALL.into_iter().skip(1) {
        me.start(p);
    }
    if std::env::var_os("IMMERSIVE_CHAT_DEMO").is_some() {
        crate::demo::start(me.ctx.clone());
    }
    let s = me.settings();
    let has_source = Platform::ALL.iter().any(|p| !s.channel(*p).is_empty()) || me.login.lock().is_some();
    // Started with the system: stay in the tray (the settings would greet every boot).
    let autostarted = std::env::args().any(|a| a == AUTOSTART_ARG);
    if s.general.launch_at_startup && !cfg!(debug_assertions) {
        // Rewrites the start entry, so one made by an older version gets the argument too. Only
        // while it is still on: one switched off elsewhere (Task Manager) stays off.
        use tauri_plugin_autostart::ManagerExt;
        let autolaunch = me.handle.autolaunch();
        if autolaunch.is_enabled().unwrap_or(false) {
            if let Err(e) = autolaunch.enable() {
                log::warn!("autostart: {e}");
            }
        }
    }
    let m = Arc::clone(&me);
    let _ = me.handle.run_on_main_thread(move || {
        m.update_tray();
        if !s.setup_done {
            m.open_setup();
        } else if (s.general.open_settings_on_start && !autostarted) || !has_source {
            m.open_settings(None);
        }
    });

    // Hourly token check (Twitch requires it).
    let m = Arc::clone(&me);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        tick.tick().await;
        loop {
            tick.tick().await;
            m.revalidate().await;
        }
    });
    if cfg!(windows) {
        tokio::spawn(keep_on_top(Arc::clone(&me)));
    }
    update_loop(me).await;
}

/// Games that take the top of the z-order push the overlay below them; take it back.
async fn keep_on_top(me: Shared) {
    loop {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let m = Arc::clone(&me);
        let _ = me.handle.run_on_main_thread(move || {
            let (edit, reply) = {
                let ui = m.ui.lock();
                (ui.edit_mode, ui.reply_open)
            };
            let overlay = m.win("overlay").filter(|w| !edit && w.is_visible().unwrap_or(false));
            let reply = m.win("reply").filter(|_| reply);
            for w in overlay.iter().chain(reply.iter()) {
                focus::keep_on_top(focus::hwnd_of(w));
            }
        });
    }
}

/// Look for updates now and then every six hours. An update is only installed once the user
/// agrees (`offer_update`); until then the tray and the settings window offer it. While a
/// release is known but cannot be installed in place yet (its signed files are still being
/// built), look again every ten minutes.
async fn update_loop(me: Shared) {
    let version = me.handle.package_info().version.to_string();
    loop {
        let busy = me.update.lock().as_ref().is_some_and(|u| u.installing);
        let found = if busy { None } else { updates::check(&me.handle, REPO, &version).await };
        let building = found.as_ref().is_some_and(|(u, _)| !u.installable);
        let wait = if building { 10 * 60 } else { 6 * 3600 };
        if let Some((u, pending)) = found {
            *me.pending_update.lock() = pending;
            let m = Arc::clone(&me);
            let _ = me.handle.run_on_main_thread(move || {
                m.set_update(Some(u));
                m.offer_update(false);
            });
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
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
