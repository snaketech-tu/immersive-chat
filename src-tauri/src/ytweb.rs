//! Replies to YouTube live chat through the YouTube website, logged in inside the app.
//!
//! The user logs in to Google once in a window of the app, which keeps its own WebView2
//! profile (cookies stay on this PC, the app never sees the password). To send, the app keeps
//! the stream's chat popout loaded in a window outside every monitor and types the message
//! into its chat box, so YouTube's own page code sends it, bot check included. No Google
//! Cloud project and no API quota are involved.
//!
//! Scripts run in the YouTube pages hand their result back through the page title
//! ("ic-result:<id>:<json>"), so those pages never get access to the app's IPC.

use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::model::{unique_id, Delivery, Kind, Message, Part, Platform, Removal, ReplyInfo};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::oneshot;

/// YouTube live chat takes at most 200 characters per message.
pub const MAX_LENGTH: usize = 200;
const LOGIN_WIN: &str = "yt-login";
const CHAT_WIN: &str = "yt-chat";
const LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F";
/// YouTube allows about 11 messages per 30 seconds; stay below it.
const RATE_LIMIT: usize = 10;
const RATE_WINDOW: Duration = Duration::from_secs(31);
/// Own message not back in the chat after this long: tell the user it was not shown.
const ECHO_TIMEOUT: Duration = Duration::from_secs(30);
/// A late echo still replaces the "not shown" mark within this time.
const ECHO_FORGET: Duration = Duration::from_secs(180);
/// Close the hidden chat page when nothing was sent for this long.
const IDLE_CLOSE: Duration = Duration::from_secs(15 * 60);
/// Outside every monitor, but still a shown window: hidden pages get throttled.
pub(crate) const OFFSCREEN: f64 = -20000.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    #[serde(default)]
    pub logged_in: bool,
    /// The @handle YouTube shows for the account (empty until a chat page was opened).
    #[serde(default)]
    pub handle: String,
    /// Logging out could not delete the profile folder (still in use): delete it at the next start.
    #[serde(default)]
    pub wipe: bool,
}

struct Pending {
    id: String,
    /// The message's letters and digits (see `echo_key`).
    key: String,
    at: Instant,
    timed_out: bool,
}

/// What an incoming YouTube message means for our own sent messages.
pub enum Echo {
    /// Not ours (or nothing pending).
    None,
    /// Our message came back: confirm the local copy and drop this one.
    Confirmed(Delivery),
    /// It came back after we said it was not shown: remove the local copy and show this one.
    Late(String),
}

pub type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct YtWeb {
    handle: AppHandle,
    file: PathBuf,
    profile: PathBuf,
    account: Mutex<Account>,
    /// Video whose chat is loaded in the hidden window.
    loaded: Mutex<Option<String>>,
    last_used: Mutex<Instant>,
    sent: Mutex<VecDeque<Instant>>,
    pending: Mutex<Vec<Pending>>,
    /// One page load or send at a time.
    busy: tokio::sync::Mutex<()>,
    notify: Mutex<Option<Notify>>,
}

static RESULTS: LazyLock<Mutex<HashMap<String, oneshot::Sender<String>>>> = LazyLock::new(Default::default);

impl YtWeb {
    pub fn new(handle: AppHandle, config_dir: PathBuf, data_dir: PathBuf) -> Arc<Self> {
        let file = config_dir.join("youtube-login.json");
        let profile = data_dir.join("youtube-profile");
        let mut account: Account = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if account.wipe {
            // Nothing has opened the profile yet in this run, so it can be deleted now.
            if !profile.exists() || std::fs::remove_dir_all(&profile).is_ok() {
                account = Account::default();
                let _ = std::fs::write(&file, serde_json::to_vec(&account).unwrap_or_default());
            }
        }
        let me = Arc::new(YtWeb {
            handle,
            file,
            profile,
            account: Mutex::new(account),
            loaded: Mutex::new(None),
            last_used: Mutex::new(Instant::now()),
            sent: Mutex::new(VecDeque::new()),
            pending: Mutex::new(vec![]),
            busy: tokio::sync::Mutex::new(()),
            notify: Mutex::new(None),
        });
        me.spawn_idle_closer();
        me
    }

    /// Called whenever the login state changes (the app refreshes the pages and the tray).
    pub fn on_change(&self, f: Notify) {
        *self.notify.lock().unwrap() = Some(f);
    }

    fn changed(&self) {
        let f = self.notify.lock().unwrap().clone();
        if let Some(f) = f {
            f();
        }
    }

    pub fn account(&self) -> Account {
        self.account.lock().unwrap().clone()
    }

    fn set_account(&self, a: Account) {
        {
            let mut cur = self.account.lock().unwrap();
            if *cur == a {
                return;
            }
            *cur = a.clone();
        }
        if let Err(e) = std::fs::write(&self.file, serde_json::to_vec_pretty(&a).unwrap_or_default()) {
            log::warn!("youtube login file: {e}");
        }
        crate::secret::owner_only(&self.file);
        self.changed();
    }

    /// Logged in and the YouTube reader is connected to a live stream.
    pub fn can_send(&self) -> bool {
        self.account().logged_in && crate::platforms::youtube::current_video().is_some()
    }

    // ------------------------------------------------------------------ login

    /// Open the Google sign-in window. Logged in = it ends up on youtube.com with a session.
    pub fn login(self: &Arc<Self>) -> Result<(), String> {
        if let Some(w) = self.handle.get_webview_window(LOGIN_WIN) {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return Ok(());
        }
        // Right after logging out the old cookies may still be there: they must go first,
        // or the window would log straight back in to the old account.
        if self.account().wipe {
            if self.profile.exists() && std::fs::remove_dir_all(&self.profile).is_err() {
                return Err(t("ytsend.logoutPending", &[]));
            }
            self.set_account(Account::default());
        }
        let me = self.clone();
        let w = self
            .window(LOGIN_WIN, LOGIN_URL)?
            .title(t("ytsend.loginTitle", &[]))
            .inner_size(520.0, 760.0)
            .center()
            .on_page_load(move |_w, p| {
                if p.event() != PageLoadEvent::Finished || p.url().host_str() != Some("www.youtube.com") {
                    return;
                }
                let me = me.clone();
                tauri::async_runtime::spawn(async move {
                    let check = "return { loggedIn: !!(window.ytcfg && ytcfg.data_ && ytcfg.data_.LOGGED_IN) };";
                    match run_js(&me.handle, LOGIN_WIN, check, Duration::from_secs(10)).await {
                        Ok(v) if v["loggedIn"] == true => {
                            let handle = me.account().handle;
                            me.set_account(Account { logged_in: true, handle, wipe: false });
                            if let Some(w) = me.handle.get_webview_window(LOGIN_WIN) {
                                let _ = w.destroy();
                            }
                        }
                        Ok(_) => {}
                        Err(e) => log::warn!("youtube login check: {e}"),
                    }
                });
            })
            .build()
            .map_err(|e| e.to_string())?;
        // Logged in or closed by the user: either way the settings stop waiting.
        let weak = Arc::downgrade(self);
        w.on_window_event(move |e| {
            if let (tauri::WindowEvent::Destroyed, Some(me)) = (e, weak.upgrade()) {
                let _ = me.handle.emit("youtube:login", json!({ "ok": me.account().logged_in }));
            }
        });
        Ok(())
    }

    /// Forget the login: close the pages and delete the profile with its cookies.
    pub fn logout(self: &Arc<Self>) {
        for l in [LOGIN_WIN, CHAT_WIN] {
            if let Some(w) = self.handle.get_webview_window(l) {
                let _ = w.destroy();
            }
        }
        *self.loaded.lock().unwrap() = None;
        self.set_account(Account { logged_in: false, handle: String::new(), wipe: true });
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            // WebView2 lets go of the folder a moment after its windows are gone.
            for _ in 0..10 {
                tokio::time::sleep(Duration::from_millis(700)).await;
                // Logging in again deletes it itself (and then the folder belongs to the new login).
                if !me.account().wipe || me.handle.get_webview_window(LOGIN_WIN).is_some() {
                    return;
                }
                if !me.profile.exists() || std::fs::remove_dir_all(&me.profile).is_ok() {
                    me.set_account(Account::default());
                    return;
                }
            }
            log::warn!("youtube profile still in use, deleting it at the next start");
        });
    }

    fn window<'a>(&'a self, label: &'a str, url: &str) -> Result<WebviewWindowBuilder<'a, tauri::Wry, AppHandle>, String> {
        let target: url::Url = url.parse().map_err(|e: url::ParseError| e.to_string())?;
        Ok(WebviewWindowBuilder::new(&self.handle, label, WebviewUrl::External(target))
            .data_directory(self.profile.clone())
            .on_document_title_changed(|_w: WebviewWindow, title: String| on_result_title(&title)))
    }

    // ------------------------------------------------------------------ the hidden chat page

    /// Load the chat of the stream that is being read, if it is not loaded yet, and wait until
    /// it can be typed into. Returns what the page says about the chat.
    async fn ensure_chat(self: &Arc<Self>, video: &str) -> Result<Value, String> {
        let r = self.load_chat(video).await;
        if r.is_err() {
            // Start from scratch next time (the page may have crashed or gone somewhere else).
            self.close_chat();
        }
        r
    }

    async fn load_chat(self: &Arc<Self>, video: &str) -> Result<Value, String> {
        let url = format!("https://www.youtube.com/live_chat?is_popout=1&v={video}");
        let current = self.loaded.lock().unwrap().clone();
        match self.handle.get_webview_window(CHAT_WIN) {
            Some(_) if current.as_deref() == Some(video) => {}
            Some(w) => {
                w.navigate(url.parse().map_err(|e: url::ParseError| e.to_string())?).map_err(|e| e.to_string())?;
                *self.loaded.lock().unwrap() = Some(video.to_string());
            }
            None => {
                let w = self
                    .window(CHAT_WIN, &url)?
                    .title("Immersive Chat – YouTube")
                    .inner_size(400.0, 600.0)
                    .position(OFFSCREEN, OFFSCREEN)
                    .decorations(false)
                    .skip_taskbar(true)
                    .focused(false)
                    .build()
                    .map_err(|e| e.to_string())?;
                crate::focus::hide_from_alt_tab(crate::focus::hwnd_of(&w));
                *self.loaded.lock().unwrap() = Some(video.to_string());
            }
        }
        *self.last_used.lock().unwrap() = Instant::now();
        let started = Instant::now();
        loop {
            // (Right after a new stream was opened, the old page may still answer: wait for the new one.)
            let info = run_js(&self.handle, CHAT_WIN, &with_helpers("", CHAT_INFO), Duration::from_secs(3)).await.ok().filter(|i| i["video"] == video);
            if let Some(info) = info {
                if info["loggedIn"] == false && info["ready"] == true {
                    self.set_account(Account { logged_in: false, handle: String::new(), wipe: false });
                    return Err(t("ytsend.loginExpired", &[]));
                }
                if let Some(h) = info["author"].as_str().filter(|h| !h.is_empty()) {
                    let a = self.account();
                    if a.handle != h {
                        self.set_account(Account { handle: h.to_string(), ..a });
                    }
                }
                if info["canType"] == true || info["restriction"].is_string() {
                    return Ok(info);
                }
            }
            if started.elapsed() > Duration::from_secs(20) {
                return Err(t("ytsend.pageTimeout", &[]));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    fn close_chat(&self) {
        if let Some(w) = self.handle.get_webview_window(CHAT_WIN) {
            let _ = w.destroy();
        }
        *self.loaded.lock().unwrap() = None;
    }

    /// Load the chat page ahead of time (when the reply box opens), so sending is quick.
    pub fn prewarm(self: &Arc<Self>) {
        if !self.can_send() {
            return;
        }
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let Some(video) = crate::platforms::youtube::current_video() else { return };
            let _busy = me.busy.lock().await;
            if let Err(e) = me.ensure_chat(&video).await {
                log::info!("youtube chat page: {e}");
            }
        });
    }

    fn spawn_idle_closer(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let Some(me) = weak.upgrade() else { return };
                let idle = me.last_used.lock().unwrap().elapsed() > IDLE_CLOSE;
                let video = crate::platforms::youtube::current_video();
                let stale = me.loaded.lock().unwrap().clone() != video;
                if (idle || stale) && me.loaded.lock().unwrap().is_some() {
                    if let Ok(_busy) = me.busy.try_lock() {
                        me.close_chat();
                    }
                }
            }
        });
    }

    // ------------------------------------------------------------------ sending

    fn check_rate(&self) -> Result<(), String> {
        let now = Instant::now();
        let mut sent = self.sent.lock().unwrap();
        while sent.front().is_some_and(|t| now.duration_since(*t) >= RATE_WINDOW) {
            sent.pop_front();
        }
        if sent.len() >= RATE_LIMIT {
            let wait = RATE_WINDOW.saturating_sub(now.duration_since(sent[0])).as_secs() + 1;
            return Err(t("ytsend.limit", &[("limit", &RATE_LIMIT.to_string()), ("wait", &wait.to_string())]));
        }
        sent.push_back(now);
        Ok(())
    }

    /// Send a message (a reply starts with @name, YouTube has no reply threads). It shows
    /// right away as "sending" and is confirmed when it comes back through the chat reader.
    pub async fn send(self: &Arc<Self>, ctx: &Ctx, text: &str, parent: Option<Message>) -> Result<(), String> {
        if !self.account().logged_in {
            return Err(t("ytsend.notLoggedIn", &[]));
        }
        let video = crate::platforms::youtube::current_video().ok_or_else(|| t("ytsend.noStream", &[]))?;
        let body = compose(text, parent.as_ref())?;
        self.check_rate()?;

        // Shown (and waited for) before it is sent: the echo can come back very quickly.
        let id = unique_id("self");
        let account = self.account();
        let mut m = Message::new(Platform::Youtube, Kind::Chat, id.clone());
        m.display_name = if account.handle.is_empty() { t("ytsend.you", &[]) } else { account.handle.trim_start_matches('@').to_string() };
        m.login = m.display_name.to_lowercase();
        m.color = crate::text::readable_color("", &m.login, 0.7);
        m.parts = vec![Part::text(body.clone())];
        m.text = body.clone();
        m.is_self = true;
        m.delivery = Some("pending".into());
        m.reply = parent.map(|p| ReplyInfo { parent_id: p.id, parent_login: p.login, parent_display_name: p.display_name, parent_body: p.text });
        self.pending.lock().unwrap().push(Pending { id: id.clone(), key: echo_key(&body), at: Instant::now(), timed_out: false });
        ctx.msg(m);

        if let Err(e) = self.deliver(&video, &body).await {
            let waiting = {
                let mut p = self.pending.lock().unwrap();
                let before = p.len();
                p.retain(|x| x.id != id);
                p.len() != before
            };
            // Unless it came back through the chat after all: then it was sent.
            if waiting {
                ctx.emit(Ev::Remove(Removal { platform: Some(Platform::Youtube), ids: Some(vec![id]), ..Default::default() }));
                return Err(e);
            }
            log::warn!("youtube send reported \"{e}\", but the message is in the chat");
            return Ok(());
        }

        let me = self.clone();
        let ctx = ctx.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(ECHO_TIMEOUT).await;
            let expired = {
                let mut p = me.pending.lock().unwrap();
                match p.iter_mut().find(|x| x.id == id && !x.timed_out) {
                    Some(x) => {
                        x.timed_out = true;
                        true
                    }
                    None => false,
                }
            };
            if expired {
                ctx.emit(Ev::Delivery(Delivery { id, new_id: None, state: "rejected".into(), reason: Some(t("ytsend.notShown", &[])) }));
            }
        });
        Ok(())
    }

    /// Type the message into the hidden chat page and press send.
    async fn deliver(self: &Arc<Self>, video: &str, body: &str) -> Result<(), String> {
        let _busy = self.busy.lock().await;
        let info = self.ensure_chat(video).await?;
        if let Some(r) = info["restriction"].as_str() {
            return Err(if r.is_empty() { t("ytsend.restricted", &[]) } else { r.to_string() });
        }
        let r = run_js(&self.handle, CHAT_WIN, &with_helpers(body, SEND), Duration::from_secs(15)).await?;
        *self.last_used.lock().unwrap() = Instant::now();
        if r["error"].is_string() || r["boxAfter"].as_str().is_some_and(|b| !b.trim().is_empty()) {
            log::warn!("youtube send: {r}");
            let page = r["pageError"].as_str().unwrap_or_default();
            return Err(if page.is_empty() { t("ytsend.notAccepted", &[]) } else { page.to_string() });
        }
        Ok(())
    }

    /// Mark our own messages and match them with the ones we sent.
    pub fn match_echo(&self, m: &mut Message) -> Echo {
        if m.platform != Platform::Youtube {
            return Echo::None;
        }
        let handle = self.account().handle.trim_start_matches('@').to_lowercase();
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|p| p.at.elapsed() < ECHO_FORGET);
        let (ours, pos) = pick_echo(&pending, &handle, m);
        if ours || pos.is_some() {
            // Ours (also when written somewhere else, e.g. on the phone): not a reply target.
            m.is_self = true;
            m.can_reply = false;
        }
        let Some(pos) = pos else { return Echo::None };
        let p = pending.remove(pos);
        if p.timed_out {
            Echo::Late(p.id)
        } else {
            Echo::Confirmed(Delivery { id: p.id, new_id: Some(m.id.clone()), state: "sent".into(), reason: None })
        }
    }
}

/// Whether an incoming message was written by the logged-in account, and which of the
/// messages waiting for their echo it is.
fn pick_echo(pending: &[Pending], handle: &str, m: &Message) -> (bool, Option<usize>) {
    // (Our local copy, still "sending", passes through here too.)
    if m.platform != Platform::Youtube || m.kind != Kind::Chat || m.delivery.is_some() {
        return (false, None);
    }
    let ours = !handle.is_empty() && m.login == handle;
    if pending.is_empty() || (!ours && !handle.is_empty()) {
        return (ours, None);
    }
    // The reader may give emoji back as :shortcuts:, so compare letters and digits only.
    let key = echo_key(&parts_text(&m.parts));
    let pos = match pending.iter().position(|p| p.key == key) {
        // Without the account's name only the same, non-empty text counts. (The name is not
        // taken over from such a match: someone else may have written the same.)
        Some(i) if ours || !key.is_empty() => Some(i),
        // Ours for sure, but changed on the way: the oldest one.
        None if ours => Some(0),
        _ => None,
    };
    (ours, pos)
}

/// The text that goes out: emoji shortcodes as emoji, a reply with the @name in front.
pub fn compose(text: &str, parent: Option<&Message>) -> Result<String, String> {
    let mut body = crate::emoji::replace_shortcodes(text.trim()).trim().to_string();
    if body.is_empty() {
        return Err(t("send.empty", &[]));
    }
    if let Some(p) = parent {
        let at = format!("@{}", p.display_name.trim_start_matches('@'));
        if !body.to_lowercase().starts_with(&at.to_lowercase()) {
            body = format!("{at} {body}");
        }
    }
    if body.chars().count() > MAX_LENGTH {
        return Err(t("send.tooLong", &[("max", &MAX_LENGTH.to_string())]));
    }
    Ok(body)
}

/// What an own message is recognised by when it comes back: its letters and digits, lower
/// case, without emoji and without `:shortcut:` words (the form YouTube may give emoji back in).
fn echo_key(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(':') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let word = after.find(':').filter(|&j| j > 0 && after[..j].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-'));
        match word {
            Some(j) => rest = &after[j + 1..],
            None => {
                out.push(':');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The text of a message as it was written (emoji as emoji, not as :shortcut:).
fn parts_text(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| match p {
            Part::Text { text } | Part::Mention { text, .. } => text.as_str(),
            Part::Emote { .. } => "",
        })
        .collect()
}

/// A hidden page answers `run_js` through its title: "ic-result:<id>:<json>".
pub(crate) fn on_result_title(title: &str) {
    if let Some(rest) = title.strip_prefix("ic-result:") {
        if let Some((id, payload)) = rest.split_once(':') {
            if let Some(tx) = RESULTS.lock().unwrap().remove(id) {
                let _ = tx.send(payload.to_string());
            }
        }
    }
}

/// Run `body` (the inside of an async function) in one of the hidden windows (YouTube, Discord
/// Streamkit) and wait for its return value. The page must pass its title changes to `on_result_title`.
pub(crate) async fn run_js(handle: &AppHandle, label: &str, body: &str, wait: Duration) -> Result<Value, String> {
    let w = handle.get_webview_window(label).ok_or("window closed")?;
    let id = format!("{:08x}", fastrand::u32(..));
    let (tx, rx) = oneshot::channel();
    RESULTS.lock().unwrap().insert(id.clone(), tx);
    let js = format!(
        "(async () => {{ let r; try {{ r = await (async () => {{\n{body}\n}})(); }} catch (e) {{ r = {{ error: String((e && e.message) || e) }}; }}\n\
         let t = JSON.stringify(r === undefined ? null : r); if (t.length > 4000) t = JSON.stringify({{ error: 'answer too long' }});\n\
         document.title = 'ic-result:' + {id:?} + ':' + t; }})();"
    );
    if let Err(e) = w.eval(js) {
        RESULTS.lock().unwrap().remove(&id);
        return Err(e.to_string());
    }
    match tokio::time::timeout(wait, rx).await {
        Ok(Ok(text)) => serde_json::from_str(&text).map_err(|e| { log::warn!("run_js answer {}: {e}", text.len()); e.to_string() }),
        _ => {
            RESULTS.lock().unwrap().remove(&id);
            Err(t("ytsend.pageTimeout", &[]))
        }
    }
}

/// A chat page script with the shared helpers and the text to send (as a JSON string literal).
fn with_helpers(text: &str, script: &str) -> String {
    format!("const TEXT = {};\n{HELPERS}\n{script}", json!(text))
}

const HELPERS: &str = r#"
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cfg = (window.ytcfg && ytcfg.data_) || {};
const inputRenderer = document.querySelector('yt-live-chat-message-input-renderer');
const inputData = inputRenderer && (inputRenderer.data || (inputRenderer.__data && inputRenderer.__data.data));
const initial = window.ytInitialData && window.ytInitialData.contents && window.ytInitialData.contents.liveChatRenderer;
const panel = (initial && initial.actionPanel) || null;
const msgInput = inputData || (panel && panel.liveChatMessageInputRenderer) || null;
const editable = document.querySelector('yt-live-chat-text-input-field-renderer div#input[contenteditable]') || document.querySelector('div#input[contenteditable]');
const textOf = (r) => r ? (r.simpleText || (r.runs || []).map((x) => x.text || '').join('')) : '';
"#;

const CHAT_INFO: &str = r#"
const ready = document.readyState === 'complete' && !!window.ytcfg;
const restricted = panel && !panel.liveChatMessageInputRenderer ? (Object.values(panel)[0] || {}) : null;
return {
  video: new URLSearchParams(location.search).get('v') || '',
  ready,
  loggedIn: cfg.LOGGED_IN === true,
  canType: !!editable,
  author: msgInput ? textOf(msgInput.authorName) : '',
  restriction: restricted ? textOf(restricted.message) : null,
};
"#;

const SEND: &str = r#"
if (!editable) return { error: 'no chat box' };
editable.focus();
document.execCommand('selectAll', false);
document.execCommand('delete', false);
document.execCommand('insertText', false, TEXT);
await sleep(150);
const btn = document.querySelector('yt-live-chat-message-input-renderer #send-button button') || document.querySelector('#send-button button') || document.querySelector('#send-button');
if (!btn) return { error: 'no send button' };
btn.click();
for (let i = 0; i < 12 && editable.textContent.trim(); i++) await sleep(100);
await sleep(300);
const err = document.querySelector('yt-live-chat-message-input-renderer #error-message, yt-live-chat-message-input-renderer .error, tp-yt-paper-toast#toast[opened]');
return { boxAfter: editable.textContent, pageError: err ? err.textContent.trim().slice(0, 200) : '' };
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn parent(name: &str) -> Message {
        let mut m = Message::new(Platform::Youtube, Kind::Chat, "p1");
        m.display_name = name.into();
        m
    }

    #[test]
    fn composes_replies_and_emoji() {
        assert_eq!(compose("  hi :joy:  ", None).unwrap(), "hi 😂");
        assert_eq!(compose("thanks", Some(&parent("Mia"))).unwrap(), "@Mia thanks");
        assert_eq!(compose("@mia thanks", Some(&parent("Mia"))).unwrap(), "@mia thanks");
        assert!(compose("   ", None).is_err());
        assert!(compose(&"x".repeat(201), None).is_err());
        assert!(compose(&"x".repeat(200), None).is_ok());
    }

    #[test]
    fn matches_echoes() {
        let wait = |id: &str, text: &str| Pending { id: id.into(), key: echo_key(text), at: Instant::now(), timed_out: false };
        let msg = |login: &str, text: &str| {
            let mut m = Message::new(Platform::Youtube, Kind::Chat, "yt1");
            m.login = login.into();
            m.parts = vec![Part::text(text)];
            m
        };
        let pending = vec![wait("a", "first"), wait("b", "@Mia hi 😂")];
        assert_eq!(pick_echo(&pending, "me", &msg("me", "@Mia hi :face-with-tears-of-joy:")), (true, Some(1)), "emoji as shortcut");
        assert_eq!(pick_echo(&pending, "me", &msg("me", "changed")), (true, Some(0)), "ours: the oldest");
        assert_eq!(pick_echo(&pending, "me", &msg("other", "first")), (false, None), "someone else");
        assert_eq!(pick_echo(&[], "me", &msg("me", "from the phone")), (true, None));
        // Name not known yet: only the same, non-empty text.
        assert_eq!(pick_echo(&pending, "", &msg("x", "first")), (false, Some(0)));
        assert_eq!(pick_echo(&pending, "", &msg("x", "other")), (false, None));
        assert_eq!(pick_echo(&[wait("c", "😂")], "", &msg("x", "👍")), (false, None));
        // Our own local copy is never its own echo.
        let mut local = msg("me", "first");
        local.delivery = Some("pending".into());
        assert_eq!(pick_echo(&pending, "me", &local), (false, None));
    }

    #[test]
    fn recognises_own_messages() {
        // Sent "@Mia hi 😂 ❤️", the reader gives the emoji back as text or as :shortcuts:.
        assert_eq!(echo_key("@Mia hi 😂 ❤️"), "miahi");
        assert_eq!(echo_key("@mia  HI ❤"), "miahi");
        assert_eq!(echo_key("😂"), "");
        assert_eq!(echo_key("hi :face-with-tears-of-joy: 10:30 :) a:b"), "hi1030ab");
        let parts = vec![Part::text("@Mia hi "), Part::Emote { name: ":yt:".into(), url: String::new(), url2x: String::new(), provider: "youtube".into(), zero_width: false }];
        assert_eq!(parts_text(&parts), "@Mia hi ");
    }
}
