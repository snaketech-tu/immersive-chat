//! What the pages may ask the Rust side. Every request is one variant of `Request`, sent by
//! the pages as `{ channel, payload }`; `Request::allowed` says which page may send it.

use crate::app::{App, Page};
use crate::links::issue_link;
use crate::hub::Ev;
use crate::pages::{AuthStatus, DeviceCode, DiscordChannels, DiscordState, EmoteList, Event, Init, SettingsSaved, ThemeInfo, View};
use crate::settings::{toggled_favorite, Settings};
use crate::i18n::{self, t};
use crate::model::{HeldState, HeldUpdate, Platform};
use crate::platforms::{discord, youtube};
use crate::themes::{self, MAX_THEMES};
use crate::twitch::auth;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri_plugin_opener::OpenerExt;

/// Where to scroll the overlay's chat history.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
#[serde(untagged)]
pub enum Scroll {
    Page { page: i32 },
    To { to: ScrollEnd },
    Lines { dy: f64 },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ScrollEnd {
    Oldest,
    Newest,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "one flag per edge reads plainest")]
pub struct Size {
    width: f64,
    height: f64,
    /// The edges the grip moves.
    #[serde(default)]
    left: bool,
    #[serde(default)]
    right: bool,
    #[serde(default)]
    top: bool,
    #[serde(default)]
    bottom: bool,
    /// Which drag this step belongs to: a new number starts a new drag.
    #[serde(default)]
    drag: u32,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SendText {
    platform: Platform,
    text: String,
    reply_to: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct BugReport {
    title: String,
    body: String,
    diagnostics: bool,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "channel", content = "payload")]
pub enum Request {
    #[serde(rename = "app:init")]
    Init,
    #[serde(rename = "overlay:set-size")]
    OverlaySetSize(Size),
    #[serde(rename = "overlay:edit-done")]
    OverlayEditDone,
    #[serde(rename = "overlay:toggle-edit")]
    OverlayToggleEdit,
    #[serde(rename = "overlay:center")]
    OverlayCenter,
    #[serde(rename = "overlay:reset-position")]
    OverlayResetPosition,
    /// A few sample messages in the live overlay, to try a theme over the game.
    #[serde(rename = "overlay:test-messages")]
    OverlayTestMessages,
    #[serde(rename = "chat:history")]
    ChatHistory,
    #[serde(rename = "reply:get-emotes")]
    ReplyEmotes,
    #[serde(rename = "reply:send")]
    ReplySend(SendText),
    #[serde(rename = "reply:held-decide")]
    ReplyHeldDecide { id: String, allow: bool },
    #[serde(rename = "reply:close", rename_all = "camelCase")]
    ReplyClose { restore_focus: bool },
    #[serde(rename = "reply:resize")]
    ReplyResize(f64),
    /// The reply box is set to YouTube: load its chat page now, so sending is quick.
    #[serde(rename = "reply:prewarm")]
    ReplyPrewarm,
    #[serde(rename = "reply:target")]
    ReplyTarget(Option<String>),
    /// Keys and the mouse wheel in the reply box scroll the overlay, which never takes the
    /// focus or the mouse itself.
    #[serde(rename = "reply:scroll")]
    ReplyScroll(Scroll),
    #[serde(rename = "reply:open-settings")]
    ReplyOpenSettings { tab: Option<Platform> },
    /// Pin an emote (by name) or emoji (by character) to the picker's favorites, or take it
    /// off. Answers with the favorites as they are now.
    #[serde(rename = "reply:favorite")]
    ReplyFavorite { name: String, on: bool },
    #[serde(rename = "discord:set-token")]
    DiscordSetToken(String),
    #[serde(rename = "discord:remove")]
    DiscordRemove,
    #[serde(rename = "discord:channels")]
    DiscordChannels,
    #[serde(rename = "youtube:login")]
    YoutubeLogin,
    #[serde(rename = "youtube:logout")]
    YoutubeLogout,
    #[serde(rename = "youtube:detect")]
    YoutubeDetect(String),
    #[serde(rename = "settings:update")]
    SettingsUpdate(Value),
    #[serde(rename = "hotkeys:suspend")]
    HotkeysSuspend(bool),
    #[serde(rename = "theme:export")]
    ThemeExport(String),
    #[serde(rename = "theme:import")]
    ThemeImport,
    #[serde(rename = "auth:start")]
    AuthStart,
    #[serde(rename = "auth:cancel")]
    AuthCancel,
    #[serde(rename = "auth:logout")]
    AuthLogout,
    #[serde(rename = "setup:open")]
    SetupOpen,
    #[serde(rename = "setup:finish", rename_all = "camelCase")]
    SetupFinish { open_settings: bool },
    #[serde(rename = "diagnostics:get")]
    DiagnosticsGet,
    #[serde(rename = "bug:report")]
    BugReport(BugReport),
    #[serde(rename = "open-config-folder")]
    OpenConfigFolder,
    #[serde(rename = "update:install")]
    UpdateInstall,
    #[serde(rename = "open-external")]
    OpenExternal(String),
}

impl Request {
    /// Each page may ask only for what it needs; the setup may change settings and log in.
    pub fn allowed(&self, page: Page) -> bool {
        use Page::{Overlay, Reply, Settings, Setup};
        use Request as R;
        match self {
            R::OverlaySetSize(_) | R::OverlayEditDone | R::ChatHistory => page == Overlay,
            R::ReplySend(_) | R::ReplyHeldDecide { .. } | R::ReplyResize(_) | R::ReplyPrewarm | R::ReplyScroll(_) | R::ReplyFavorite { .. } => page == Reply,
            R::DiscordSetToken(_) | R::DiscordRemove | R::DiscordChannels | R::SettingsUpdate(_) | R::AuthStart => matches!(page, Settings | Setup),
            R::YoutubeLogin | R::YoutubeLogout | R::AuthLogout | R::ThemeImport | R::ThemeExport(_) | R::UpdateInstall | R::OverlayTestMessages => page == Settings,
            R::SetupFinish { .. } => page == Setup,
            R::Init
            | R::OverlayToggleEdit
            | R::OverlayCenter
            | R::OverlayResetPosition
            | R::ReplyEmotes
            | R::ReplyClose { .. }
            | R::ReplyTarget(_)
            | R::ReplyOpenSettings { .. }
            | R::YoutubeDetect(_)
            | R::HotkeysSuspend(_)
            | R::AuthCancel
            | R::SetupOpen
            | R::DiagnosticsGet
            | R::BugReport(_)
            | R::OpenConfigFolder
            | R::OpenExternal(_) => true,
        }
    }
}

/// An answer for the page.
fn to<T: Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap_or_default()
}

impl App {
    pub async fn ipc(self: Arc<Self>, page: Page, req: Request) -> Result<Value, String> {
        if !req.allowed(page) {
            return Err("not allowed".into());
        }
        Ok(match req {
            Request::Init => to(self.init_data()),
            Request::OverlaySetSize(size) => self.unit(|a| a.resize_overlay(&size)),
            Request::OverlayEditDone => self.unit(|a| a.set_edit_mode(false)),
            Request::OverlayToggleEdit => self.unit(|a| a.set_edit_mode(!a.ui.lock().edit_mode)),
            Request::OverlayCenter => self.unit(|a| a.center_overlay()),
            Request::OverlayResetPosition => self.unit(|a| a.set_overlay_bounds(a.default_bounds())),
            Request::OverlayTestMessages => self.unit(|a| crate::demo::test_messages(&a.ctx)),
            // Everything the app still remembers, for the overlay to show older messages again.
            Request::ChatHistory => to(self.hub.recent(usize::MAX)),
            Request::ReplyEmotes => to(EmoteList { emotes: self.twitch.emote_list(), emoji: crate::emoji::DATA.clone() }),
            Request::ReplySend(s) => to(self.send(s).await?),
            Request::ReplyHeldDecide { id, allow } => to(self.decide_held(&id, allow).await?),
            Request::ReplyClose { restore_focus } => self.unit(|a| a.close_reply(restore_focus)),
            Request::ReplyResize(h) => self.unit(|a| a.place_reply(h.clamp(60.0, 700.0).round())),
            Request::ReplyPrewarm => self.unit(|a| a.ytweb.prewarm()),
            Request::ReplyTarget(id) => self.unit(|a| a.emit(&Event::ReplyTarget(id))),
            Request::ReplyScroll(s) => self.unit(|a| a.emit(&Event::Scroll(s))),
            Request::ReplyOpenSettings { tab } => self.unit(|a| {
                a.close_reply(false);
                a.open_settings(Some(tab.unwrap_or(Platform::Twitch).key()));
            }),
            Request::ReplyFavorite { name, on } => to(self.set_favorite(&name, on)),
            Request::DiscordSetToken(token) => to(self.set_discord_token(&token).await?),
            Request::DiscordRemove => to(self.set_discord_bot(None)),
            Request::DiscordChannels => to(self.discord_channels().await?),
            Request::YoutubeLogin => to(self.ytweb.login()?),
            Request::YoutubeLogout => self.unit(|a| a.ytweb.logout()),
            Request::YoutubeDetect(link) => to(youtube::detect(&link).await?),
            Request::SettingsUpdate(patch) => to(self.change_settings(&patch)),
            Request::HotkeysSuspend(true) => self.unit(|a| a.unregister_hotkeys()),
            Request::HotkeysSuspend(false) => self.unit(|a| drop(a.register_hotkeys())),
            Request::ThemeExport(id) => to(self.export_theme(&id)?),
            Request::ThemeImport => to(self.import_theme()?),
            Request::AuthStart => to(self.start_login().await?),
            Request::AuthCancel => self.unit(|a| a.cancel_login()),
            Request::AuthLogout => self.unit(|a| a.logout()),
            Request::SetupOpen => self.unit(App::open_setup),
            Request::SetupFinish { open_settings } => self.unit(|a| {
                a.finish_setup();
                if open_settings {
                    a.open_settings(None);
                }
                if let Some(w) = a.win("setup") {
                    let _ = w.close();
                }
            }),
            Request::DiagnosticsGet => to(self.diagnostics()),
            Request::BugReport(b) => self.unit(|a| {
                let diag = if b.diagnostics { a.diagnostics() } else { String::new() };
                let title = Some(b.title.trim()).filter(|t| !t.is_empty()).unwrap_or("Bug report");
                let _ = a.handle.opener().open_url(issue_link(title, &b.body, &diag), None::<&str>);
            }),
            Request::OpenConfigFolder => self.unit(|a| a.open_config_folder()),
            Request::UpdateInstall => self.unit(|a| {
                let me = Arc::clone(a);
                let _ = a.handle.run_on_main_thread(move || me.offer_update(true));
            }),
            Request::OpenExternal(link) => self.unit(|a| a.open_link(&link)),
        })
    }

    fn unit(self: &Arc<Self>, f: impl FnOnce(&Arc<Self>)) -> Value {
        f(self);
        Value::Null
    }

    fn init_data(&self) -> Init {
        let View { settings, theme } = self.view();
        Init {
            state: self.state(),
            recent: self.hub.recent(settings.general.max_messages.0 as usize),
            edit_mode: self.ui.lock().edit_mode,
            windows: cfg!(windows),
            focus_helper: crate::focus::AVAILABLE,
            version: self.handle.package_info().version.to_string(),
            strings: i18n::strings().clone(),
            themes: ThemeInfo { built_in: themes::BUILT_IN.clone(), fields: themes::fields(), max: MAX_THEMES as u32 },
            sample_badges: crate::twitch::badges::samples(),
            update: self.update.lock().clone(),
            config_path: self.config_dir().display().to_string(),
            built_in_client_id: crate::settings::has_built_in_client_id(),
            settings,
            theme,
        }
    }

    async fn send(&self, s: SendText) -> Result<(), String> {
        let parent = s.reply_to.and_then(|id| self.hub.find(&id)).filter(|m| m.platform == s.platform);
        match s.platform {
            Platform::Youtube => self.ytweb.send(&self.ctx, &s.text, parent).await,
            Platform::Discord => self.discord.send(&self.ctx, &s.text, parent).await,
            Platform::Twitch => match crate::twitch::parse_mod_command(&s.text) {
                Some(cmd) => self.twitch.moderate(&self.ctx, cmd?).await,
                None => self.twitch.send(&self.ctx, &s.text, parent),
            },
            Platform::Kick | Platform::Chzzk | Platform::Soop | Platform::Bilibili => self.twitch.send(&self.ctx, &s.text, parent),
        }
    }

    async fn decide_held(&self, id: &str, allow: bool) -> Result<(), String> {
        let held = self.hub.find(id).and_then(|m| m.held).filter(|h| h.state == HeldState::Pending).ok_or_else(|| t("held.gone", &[]))?;
        self.twitch.automod_decide(&held.msg_id, allow).await?;
        // EventSub reports the decision too; show it now rather than waiting for it.
        let by = self.twitch.data.lock().user.as_ref().map(|u| u.login.clone());
        let state = if allow { HeldState::Approved } else { HeldState::Denied };
        self.ctx.emit(Ev::Held(HeldUpdate { id: id.into(), state, by }));
        Ok(())
    }

    async fn set_discord_token(&self, token: &str) -> Result<DiscordState, String> {
        Ok(self.set_discord_bot(Some(discord::check_token(token).await?)))
    }

    fn set_discord_bot(&self, bot: Option<discord::Bot>) -> DiscordState {
        self.discord.set_bot(bot);
        self.restart(Platform::Discord);
        self.emit_state();
        self.discord_state()
    }

    async fn discord_channels(&self) -> Result<DiscordChannels, String> {
        let Some(mut bot) = self.discord.bot() else { return Err(t("discord.noBot", &[])) };
        // Look at the intent again too: the user may have just switched it on.
        if let Ok(fresh) = discord::check_token(&bot.token).await {
            if fresh != bot {
                bot = fresh;
                self.discord.set_bot(Some(bot.clone()));
            }
        }
        let channels = discord::channels(&bot).await?;
        Ok(DiscordChannels { channels, discord: self.discord_state() })
    }

    fn export_theme(&self, id: &str) -> Result<(), String> {
        use tauri_plugin_dialog::DialogExt;
        let s = self.settings();
        let theme = themes::find_theme(id, &s.themes);
        let name: String = theme.name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        let dialog = self.handle.dialog().file().set_title(t("theme.exportTitle", &[])).set_file_name(format!("{name}.theme.json"));
        let Some(path) = dialog.add_filter("Immersive Chat Theme", &["json"]).blocking_save_file().and_then(|p| p.into_path().ok()) else { return Err(String::new()) };
        let mut v = json!(theme);
        if let Some(o) = v.as_object_mut() {
            o.remove("builtIn");
            o.insert("immersiveChatTheme".into(), json!(1));
        }
        std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| e.to_string())
    }

    fn import_theme(&self) -> Result<Settings, String> {
        use tauri_plugin_dialog::DialogExt;
        let dialog = self.handle.dialog().file().set_title(t("theme.importTitle", &[])).add_filter("Theme", &["json"]);
        let Some(path) = dialog.blocking_pick_file().and_then(|p| p.into_path().ok()) else { return Err(String::new()) };
        let mut list = self.settings().themes;
        if list.len() >= MAX_THEMES {
            return Err(t("theme.tooMany", &[("max", &MAX_THEMES.to_string())]));
        }
        // A theme file is a few hundred bytes; don't read a huge file picked by mistake.
        let invalid = |e: &dyn std::fmt::Display| format!("{} ({e})", t("theme.invalid", &[]));
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
            return Err(t("theme.invalid", &[]));
        }
        let text = std::fs::read_to_string(&path).map_err(|e| invalid(&e))?;
        let mut raw = serde_json::from_str::<Value>(&text).map_err(|e| invalid(&e))?;
        let Some(o) = raw.as_object_mut() else { return Err(t("theme.invalid", &[])) };
        let id = themes::new_id();
        o.insert("id".into(), json!(id));
        list.push(themes::sanitize_theme(&raw));
        let s = self.update_settings(&json!({ "themes": list, "theme": id }));
        self.emit(&Event::SettingsChanged(self.view()));
        Ok(s)
    }

    async fn start_login(self: &Arc<Self>) -> Result<DeviceCode, String> {
        let client_id = self.settings().twitch_client_id();
        self.cancel_login();
        let device = auth::start_device_flow(&client_id).await?;
        let _ = self.handle.opener().open_url(&device.verification_uri, None::<&str>);
        let out = DeviceCode { user_code: device.user_code.clone() };
        let me = Arc::clone(self);
        let task = tokio::spawn(async move {
            let r = async {
                let tokens = auth::poll_device_token(&client_id, &device).await?;
                auth::validate(&tokens.access_token).await?.map(|u| (tokens, u)).ok_or_else(|| t("auth.notConfirmed", &[]))
            };
            match r.await {
                Ok((tk, user)) => {
                    let login = user.login.clone();
                    // Not in the middle of a running login check.
                    let _one_at_a_time = me.auth_lock.lock().await;
                    me.set_login(Some((tk, user)));
                    me.emit(&Event::AuthStatus(AuthStatus::Success { login }));
                }
                Err(message) => me.emit(&Event::AuthStatus(AuthStatus::Error { message })),
            }
        });
        *self.device.lock() = Some(task);
        Ok(out)
    }

    fn cancel_login(&self) {
        if let Some(t) = self.device.lock().take() {
            t.abort();
        }
    }

    fn logout(&self) {
        let old = self.login.lock().clone();
        let cid = self.token_client_id();
        self.set_login(None);
        if let Some((tk, _)) = old {
            tokio::spawn(async move { auth::revoke(&cid, &tk.access_token).await });
        }
    }

    /// The reply box may not change settings, only this one list: new favorites go last, and
    /// when there are too many the oldest make room. Only the reply box shows favorites, so
    /// the change is saved without telling the other pages (they would redraw for nothing),
    /// and they only ever send patches, which leave the list alone.
    fn set_favorite(&self, name: &str, on: bool) -> Vec<String> {
        let s = self.update_settings_with(|s| toggled_favorite(&s.favorite_emotes, name, on).map_or_else(|| json!({}), |list| json!({ "favoriteEmotes": list })));
        s.favorite_emotes
    }

    fn change_settings(&self, patch: &Value) -> SettingsSaved {
        let before = self.settings();
        let s = self.update_settings(patch);
        let hotkey_errors = if before.hotkeys == s.hotkeys { vec![] } else { self.register_hotkeys() };
        if before.general.hide_from_capture != s.general.hide_from_capture {
            self.apply_capture_protection();
        }
        if before.general.launch_at_startup != s.general.launch_at_startup && !cfg!(debug_assertions) {
            use tauri_plugin_autostart::ManagerExt;
            let al = self.handle.autolaunch();
            if let Err(e) = if s.general.launch_at_startup { al.enable() } else { al.disable() } {
                log::warn!("autostart: {e}");
            }
        }
        self.apply_settings(&before, &s);
        self.emit(&Event::SettingsChanged(self.view()));
        self.update_tray();
        SettingsSaved { settings: s, hotkey_errors }
    }

    /// A resize grip of the overlay was dragged: the new size in CSS pixels, and which
    /// edges move. The opposite edges stay where they are.
    fn resize_overlay(&self, size: &Size) {
        if !self.ui.lock().edit_mode {
            return;
        }
        let Some(w) = self.win("overlay") else { return };
        let (Ok(pos), Ok(now)) = (w.outer_position(), w.outer_size()) else { return };
        let current = crate::snap::Rect { left: pos.x, top: pos.y, right: pos.x + now.width as i32, bottom: pos.y + now.height as i32 };
        // Every step of a drag works from where the overlay was when it started, never from
        // its position right now: moving and resizing are two steps, so a left or top edge
        // drag could find them half done and let the opposite edge wander.
        // (The first step of a drag to arrive finds the overlay still where the drag started.)
        let start = {
            let mut ui = self.ui.lock();
            match ui.resize_from {
                Some((drag, start)) if drag == size.drag => start,
                _ => {
                    ui.resize_from = Some((size.drag, current));
                    current
                }
            }
        };
        let scale = w.scale_factor().unwrap_or(1.0);
        let (min_w, min_h) = ((220.0 * scale).round() as i32, (120.0 * scale).round() as i32);
        let width = ((size.width * scale).round() as i32).max(min_w);
        let height = ((size.height * scale).round() as i32).max(min_h);
        let mut r = start;
        if size.left {
            r.left = start.right - width;
        } else if size.right {
            r.right = start.left + width;
        }
        if size.top {
            r.top = start.bottom - height;
        } else if size.bottom {
            r.bottom = start.top + height;
        }
        if !crate::snap::bypass() {
            let grip = crate::snap::Grip { left: size.left, right: size.right, top: size.top, bottom: size.bottom };
            r = crate::snap::resized(r, grip, &self.snap_screens(), min_w, min_h);
        }
        let b = r.bounds();
        if b.x != pos.x || b.y != pos.y {
            let _ = w.set_position(tauri::PhysicalPosition::new(b.x, b.y));
        }
        let _ = w.set_size(tauri::PhysicalSize::new(b.width, b.height));
    }
}

#[tauri::command]
pub async fn ipc(window: tauri::WebviewWindow, state: tauri::State<'_, Arc<App>>, request: Request) -> Result<Value, String> {
    let page = Page::of(window.label()).ok_or("not allowed")?;
    Arc::clone(state.inner()).ipc(page, request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_from_the_pages() {
        let r: Request = serde_json::from_value(json!({ "channel": "reply:send", "payload": { "platform": "youtube", "text": "hi", "replyTo": null } })).unwrap();
        assert!(matches!(&r, Request::ReplySend(s) if s.platform == Platform::Youtube && s.text == "hi"));
        assert!(r.allowed(Page::Reply) && !r.allowed(Page::Settings));
        let unit: Request = serde_json::from_value(json!({ "channel": "app:init", "payload": null })).unwrap();
        assert!(matches!(unit, Request::Init));
        let unit: Request = serde_json::from_value(json!({ "channel": "auth:cancel" })).unwrap();
        assert!(matches!(unit, Request::AuthCancel));
        let s: Request = serde_json::from_value(json!({ "channel": "reply:scroll", "payload": { "to": "oldest" } })).unwrap();
        assert!(matches!(s, Request::ReplyScroll(Scroll::To { to: ScrollEnd::Oldest })));
        let s: Request = serde_json::from_value(json!({ "channel": "reply:scroll", "payload": { "dy": -3.5 } })).unwrap();
        assert!(matches!(s, Request::ReplyScroll(Scroll::Lines { .. })));
        assert!(serde_json::from_value::<Request>(json!({ "channel": "nope" })).is_err());
        let up: Request = serde_json::from_value(json!({ "channel": "settings:update", "payload": { "a": 1 } })).unwrap();
        assert!(up.allowed(Page::Setup) && !up.allowed(Page::Overlay));
    }
}
