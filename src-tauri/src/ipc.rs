//! What the pages may ask the Rust side. Every request is one variant of `Request`, sent by
//! the pages as `{ channel, payload }`; `Request::allowed` says which page may send it.

use crate::app::{issue_link, safe_link, App, Page};
use crate::hub::Ev;
use crate::i18n::{self, t};
use crate::model::{HeldState, HeldUpdate, Platform};
use crate::platforms::{discord, youtube};
use crate::themes::{self, MAX_THEMES};
use crate::twitch::auth;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tauri_plugin_opener::OpenerExt;

/// Where to scroll the overlay's chat history.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Scroll {
    Page { page: i32 },
    To { to: ScrollEnd },
    Lines { dy: f64 },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ScrollEnd {
    Oldest,
    Newest,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Size {
    width: f64,
    height: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendText {
    platform: Platform,
    text: String,
    reply_to: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BugReport {
    title: String,
    body: String,
    diagnostics: bool,
}

#[derive(Debug, Deserialize)]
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
    #[serde(rename = "hotkeys:check")]
    HotkeysCheck,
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
            R::ReplySend(_) | R::ReplyHeldDecide { .. } | R::ReplyResize(_) | R::ReplyPrewarm | R::ReplyScroll(_) => page == Reply,
            R::DiscordSetToken(_) | R::DiscordRemove | R::DiscordChannels | R::SettingsUpdate(_) | R::AuthStart => matches!(page, Settings | Setup),
            R::YoutubeLogin | R::YoutubeLogout | R::AuthLogout | R::ThemeImport | R::ThemeExport(_) | R::UpdateInstall => page == Settings,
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
            | R::HotkeysCheck
            | R::AuthCancel
            | R::SetupOpen
            | R::DiagnosticsGet
            | R::BugReport(_)
            | R::OpenConfigFolder
            | R::OpenExternal(_) => true,
        }
    }
}

/// `{ ok: true, … }` or `{ ok: false, error }`, as the pages expect.
fn answer(r: Result<Value, String>) -> Value {
    match r {
        Ok(mut v) => {
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".into(), json!(true));
                v
            } else {
                json!({ "ok": true })
            }
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

impl App {
    pub async fn ipc(self: Arc<Self>, page: Page, req: Request) -> Result<Value, String> {
        if !req.allowed(page) {
            return Err("not allowed".into());
        }
        Ok(match req {
            Request::Init => self.init_data(),
            Request::OverlaySetSize(size) => {
                self.resize_overlay(size.width, size.height);
                Value::Null
            }
            Request::OverlayEditDone => self.unit(|a| a.set_edit_mode(false)),
            Request::OverlayToggleEdit => self.unit(|a| a.set_edit_mode(!a.ui.lock().edit_mode)),
            Request::OverlayCenter => self.unit(|a| a.center_overlay()),
            Request::OverlayResetPosition => self.unit(|a| a.set_overlay_bounds(a.default_bounds())),
            // Everything the app still remembers, for the overlay to show older messages again.
            Request::ChatHistory => json!(self.hub.recent(usize::MAX)),
            Request::ReplyEmotes => json!({ "emotes": self.twitch.emote_list(), "emoji": crate::emoji::DATA["emoji"], "groups": crate::emoji::DATA["groups"] }),
            Request::ReplySend(s) => answer(self.send(s).await.map(|()| json!({}))),
            Request::ReplyHeldDecide { id, allow } => answer(self.decide_held(&id, allow).await.map(|()| json!({}))),
            Request::ReplyClose { restore_focus } => self.unit(|a| a.close_reply(restore_focus)),
            Request::ReplyResize(h) => self.unit(|a| a.place_reply(h.clamp(60.0, 700.0).round())),
            Request::ReplyPrewarm => self.unit(|a| a.ytweb.prewarm()),
            Request::ReplyTarget(id) => self.unit(|a| a.emit("overlay:reply-target", id)),
            Request::ReplyScroll(s) => self.unit(|a| a.emit("overlay:scroll", s)),
            Request::ReplyOpenSettings { tab } => {
                self.close_reply(false);
                self.open_settings(Some(tab.unwrap_or(Platform::Twitch).key()));
                Value::Null
            }
            Request::DiscordSetToken(token) => answer(self.set_discord_token(&token).await),
            Request::DiscordRemove => {
                self.discord.set_bot(None);
                self.restart(Platform::Discord);
                self.emit("chat:state", self.state());
                answer(Ok(json!({ "discord": self.discord_state() })))
            }
            Request::DiscordChannels => self.discord_channels().await,
            Request::YoutubeLogin => answer(self.ytweb.login().map(|()| json!({}))),
            Request::YoutubeLogout => self.unit(|a| a.ytweb.logout()),
            Request::YoutubeDetect(link) => answer(youtube::detect(&link).await.map(|id| json!({ "videoId": id }))),
            Request::SettingsUpdate(patch) => self.change_settings(&patch),
            Request::HotkeysSuspend(true) => self.unit(|a| a.unregister_hotkeys()),
            Request::HotkeysSuspend(false) => self.unit(|a| drop(a.register_hotkeys())),
            Request::HotkeysCheck => json!(self.register_hotkeys()),
            Request::ThemeExport(id) => answer(self.export_theme(&id)),
            Request::ThemeImport => answer(self.import_theme()),
            Request::AuthStart => answer(self.start_login().await),
            Request::AuthCancel => self.unit(|a| a.cancel_login()),
            Request::AuthLogout => self.unit(|a| a.logout()),
            Request::SetupOpen => self.unit(App::open_setup),
            Request::SetupFinish { open_settings } => {
                self.finish_setup();
                if open_settings {
                    self.open_settings(None);
                }
                if let Some(w) = self.win("setup") {
                    let _ = w.close();
                }
                Value::Null
            }
            Request::DiagnosticsGet => json!(self.diagnostics()),
            Request::BugReport(b) => {
                let diag = if b.diagnostics { self.diagnostics() } else { String::new() };
                let title = Some(b.title.trim()).filter(|t| !t.is_empty()).unwrap_or("Bug report");
                let _ = self.handle.opener().open_url(issue_link(title, &b.body, &diag), None::<&str>);
                json!(true)
            }
            Request::OpenConfigFolder => self.unit(|a| a.open_config_folder()),
            Request::UpdateInstall => {
                let me = Arc::clone(&self);
                let _ = self.handle.run_on_main_thread(move || me.install_update(false));
                Value::Null
            }
            Request::OpenExternal(link) => {
                if let Some(u) = safe_link(&link) {
                    let _ = self.handle.opener().open_url(u.as_str(), None::<&str>);
                }
                Value::Null
            }
        })
    }

    fn unit(self: &Arc<Self>, f: impl FnOnce(&Arc<Self>)) -> Value {
        f(self);
        Value::Null
    }

    fn init_data(&self) -> Value {
        let s = self.settings();
        let mut v = self.view();
        let extra = json!({
            "state": self.state(),
            "recent": self.hub.recent(s.general.max_messages.0 as usize),
            "editMode": self.ui.lock().edit_mode,
            "platform": if cfg!(windows) { "win32" } else { std::env::consts::OS },
            "focusHelper": crate::focus::AVAILABLE,
            "version": self.handle.package_info().version.to_string(),
            "strings": i18n::strings(),
            "themes": { "builtIn": *themes::BUILT_IN, "fields": themes::fields_json(), "max": MAX_THEMES },
            "sampleBadges": crate::twitch::badges::samples(),
            "update": *self.update.lock(),
            "configPath": self.config_dir(),
        });
        if let (Some(o), Value::Object(e)) = (v.as_object_mut(), extra) {
            o.extend(e);
        }
        v
    }

    async fn send(&self, s: SendText) -> Result<(), String> {
        let parent = s.reply_to.and_then(|id| self.hub.find(&id)).filter(|m| m.platform == s.platform);
        match s.platform {
            Platform::Youtube => self.ytweb.send(&self.ctx, &s.text, parent).await,
            Platform::Discord => self.discord.send(&self.ctx, &s.text, parent).await,
            Platform::Twitch | Platform::Kick | Platform::Chzzk | Platform::Soop | Platform::Bilibili => self.twitch.send(&self.ctx, &s.text, parent),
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

    async fn set_discord_token(&self, token: &str) -> Result<Value, String> {
        let bot = discord::check_token(token).await?;
        self.discord.set_bot(Some(bot));
        self.restart(Platform::Discord);
        self.emit("chat:state", self.state());
        Ok(json!({ "discord": self.discord_state() }))
    }

    async fn discord_channels(&self) -> Value {
        let Some(mut bot) = self.discord.bot() else { return answer(Err(t("discord.noBot", &[]))) };
        // Look at the intent again too: the user may have just switched it on.
        if let Ok(fresh) = discord::check_token(&bot.token).await {
            if fresh != bot {
                bot = fresh;
                self.discord.set_bot(Some(bot.clone()));
            }
        }
        let mut v = answer(discord::channels(&bot).await.map(|list| json!({ "channels": list })));
        v["discord"] = self.discord_state();
        v
    }

    fn export_theme(&self, id: &str) -> Result<Value, String> {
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
        std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| e.to_string())?;
        Ok(json!({}))
    }

    fn import_theme(&self) -> Result<Value, String> {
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
        self.emit("settings:changed", self.view());
        Ok(json!({ "settings": s, "id": id }))
    }

    async fn start_login(self: &Arc<Self>) -> Result<Value, String> {
        let client_id = self.settings().client_id;
        self.cancel_login();
        let device = auth::start_device_flow(&client_id).await?;
        let _ = self.handle.opener().open_url(&device.verification_uri, None::<&str>);
        let out = json!({ "userCode": device.user_code, "verificationUri": device.verification_uri });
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
                    me.emit("auth:status", json!({ "status": "success", "login": login }));
                }
                Err(e) => me.emit("auth:status", json!({ "status": "error", "message": e })),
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

    fn change_settings(&self, patch: &Value) -> Value {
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
        self.emit("settings:changed", self.view());
        self.update_tray();
        json!({ "settings": s, "hotkeyErrors": hotkey_errors })
    }

    fn resize_overlay(&self, width: f64, height: f64) {
        if !self.ui.lock().edit_mode {
            return;
        }
        let Some(w) = self.win("overlay") else { return };
        let scale = w.scale_factor().unwrap_or(1.0);
        let (min_w, min_h) = ((220.0 * scale).round() as i32, (120.0 * scale).round() as i32);
        let Ok(pos) = w.outer_position() else { return };
        let width = (width * scale).round().max(f64::from(min_w));
        let height = (height * scale).round().max(f64::from(min_h));
        let mut b = crate::settings::Bounds { x: pos.x, y: pos.y, width: width as u32, height: height as u32 };
        if !crate::snap::bypass() {
            b = crate::snap::resized(crate::snap::Rect::of(b), &self.snap_screens(), min_w, min_h).bounds();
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
        let unit: Request = serde_json::from_value(json!({ "channel": "hotkeys:check" })).unwrap();
        assert!(matches!(unit, Request::HotkeysCheck));
        let s: Request = serde_json::from_value(json!({ "channel": "reply:scroll", "payload": { "to": "oldest" } })).unwrap();
        assert!(matches!(s, Request::ReplyScroll(Scroll::To { to: ScrollEnd::Oldest })));
        let s: Request = serde_json::from_value(json!({ "channel": "reply:scroll", "payload": { "dy": -3.5 } })).unwrap();
        assert!(matches!(s, Request::ReplyScroll(Scroll::Lines { .. })));
        assert!(serde_json::from_value::<Request>(json!({ "channel": "nope" })).is_err());
        let up: Request = serde_json::from_value(json!({ "channel": "settings:update", "payload": { "a": 1 } })).unwrap();
        assert!(up.allowed(Page::Setup) && !up.allowed(Page::Overlay));
    }
}
