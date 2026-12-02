//! Test build only ("Send test" in the tray): try the two ways of sending that the plan for
//! Kick and YouTube replies depends on, before building the real feature.
//!
//! - Kick: official OAuth (PKCE + localhost redirect) and `POST api.kick.com/public/v1/chat`.
//!   The client secret is typed in by the tester and only kept in memory. The real feature
//!   will do the token exchange through a small server instead.
//! - YouTube: Google sign-in inside an app window (own WebView2 profile), then sending from
//!   the logged-in live chat popout, either by typing into its chat box or with the page's own
//!   `live_chat/send_message` request.
//!
//! Scripts run in the YouTube pages hand their result back through the page title
//! ("ic-result:<id>:<json>"), so those pages never get access to the app's IPC.

use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

/// This build is the send test: it must not update itself to a release.
pub const TEST_BUILD: bool = true;

const KICK_ID: &str = "https://id.kick.com";
const KICK_API: &str = "https://api.kick.com/public/v1";
const KICK_SCOPES: &str = "chat:write user:read channel:read";
const PUSHER_KEYS: [&str; 2] = ["32cbd69e4b950bf97679", "34bf7a0ff419a2a775b9"];

const YT_LOGIN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F";
const YT_LOGIN_WIN: &str = "lab-yt-login";
const YT_CHAT_WIN: &str = "lab-yt-chat";

#[derive(Default)]
struct KickState {
    client_id: String,
    client_secret: String,
    access: String,
    refresh: String,
    user: Value,
    broadcaster_id: Option<u64>,
}

#[derive(Default)]
pub struct Lab {
    kick: Mutex<KickState>,
}

static PENDING: LazyLock<Mutex<HashMap<String, oneshot::Sender<String>>>> = LazyLock::new(Default::default);

/// Honest user agent for Kick's API: other projects saw a browser user agent from a
/// non-browser HTTP stack get blocked by Cloudflare.
static KICK_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(concat!("ImmersiveChat/", env!("CARGO_PKG_VERSION"), " (+https://github.com/snaketech-tu/immersive-chat)"))
        .timeout(Duration::from_secs(20))
        .build()
        .expect("http client")
});

fn s(p: &Value, k: &str) -> String {
    p[k].as_str().unwrap_or_default().trim().to_string()
}

/// Token responses without the tokens themselves, for the test log.
fn redact(v: &Value) -> Value {
    let mut v = v.clone();
    for k in ["access_token", "refresh_token", "id_token"] {
        if let Some(t) = v.get(k).and_then(Value::as_str) {
            let n = t.len();
            v[k] = json!(format!("<{n} chars>"));
        }
    }
    v
}

async fn body_of(res: reqwest::Response) -> (u16, Value) {
    let status = res.status().as_u16();
    let text = res.text().await.unwrap_or_default();
    let body = serde_json::from_str(&text).unwrap_or_else(|_| json!(text.chars().take(2000).collect::<String>()));
    (status, body)
}

impl Lab {
    pub async fn ipc(&self, handle: &AppHandle, hub: &crate::hub::Hub, settings: &crate::settings::Settings, channel: &str, p: Value) -> Result<Value, String> {
        match channel {
            "lab:defaults" => Ok(json!({ "kickChannel": settings.kick.channel, "youtubeSource": settings.youtube.source })),
            "lab:kick-login" => self.kick_login(handle, &p).await,
            "lab:kick-channel" => self.kick_channel(&s(&p, "slug")).await,
            "lab:kick-send" => self.kick_send(&p).await,
            "lab:kick-refresh" => self.kick_refresh().await,
            "lab:kick-recent" => Ok(json!(hub
                .recent(300)
                .into_iter()
                .rev()
                .filter(|m| m.platform == crate::model::Platform::Kick && m.kind == crate::model::Kind::Chat)
                .take(15)
                .map(|m| json!({ "id": m.id, "name": m.display_name, "text": m.text }))
                .collect::<Vec<_>>())),
            "lab:kick-pusher" => Ok(pusher_probe().await),
            "lab:yt-login" => {
                open_yt_window(handle, YT_LOGIN_WIN, YT_LOGIN, 520.0, 760.0)?;
                Ok(json!({ "opened": YT_LOGIN }))
            }
            "lab:yt-check" => run_js(handle, YT_LOGIN_WIN, YT_CHECK).await,
            "lab:yt-open-chat" => {
                let input = s(&p, "source");
                let input = if input.is_empty() { settings.youtube.source.clone() } else { input };
                let vid = crate::platforms::youtube::detect(&input).await?;
                let url = format!("https://www.youtube.com/live_chat?is_popout=1&v={vid}");
                if let Some(w) = handle.get_webview_window(YT_CHAT_WIN) {
                    let _ = w.destroy();
                }
                open_yt_window(handle, YT_CHAT_WIN, &url, 420.0, 640.0)?;
                Ok(json!({ "videoId": vid, "opened": url }))
            }
            "lab:yt-chat-info" => run_js(handle, YT_CHAT_WIN, &with_helpers("", YT_CHAT_INFO)).await,
            "lab:yt-send-type" => run_js(handle, YT_CHAT_WIN, &with_helpers(&s(&p, "text"), YT_SEND_TYPE)).await,
            "lab:yt-send-fetch" => run_js(handle, YT_CHAT_WIN, &with_helpers(&s(&p, "text"), YT_SEND_FETCH)).await,
            "lab:yt-offscreen" => {
                let w = handle.get_webview_window(YT_CHAT_WIN).ok_or("Open the chat page first.")?;
                if p["on"].as_bool() == Some(true) {
                    // Outside every monitor but still a shown window (hidden pages get throttled).
                    w.set_position(tauri::PhysicalPosition::new(-20000, -20000)).map_err(|e| e.to_string())?;
                } else {
                    w.center().map_err(|e| e.to_string())?;
                }
                Ok(json!({ "position": format!("{:?}", w.outer_position().ok()) }))
            }
            "lab:yt-logout" => {
                for l in [YT_LOGIN_WIN, YT_CHAT_WIN] {
                    if let Some(w) = handle.get_webview_window(l) {
                        let _ = w.destroy();
                    }
                }
                let dir = yt_profile_dir(handle)?;
                tokio::time::sleep(Duration::from_millis(1500)).await; // let WebView2 release the folder
                let r = std::fs::remove_dir_all(&dir);
                Ok(json!({ "deleted": dir.to_string_lossy(), "result": format!("{r:?}") }))
            }
            _ => Err("unknown lab channel".into()),
        }
    }

    // ------------------------------------------------------------------ Kick

    async fn kick_login(&self, handle: &AppHandle, p: &Value) -> Result<Value, String> {
        let client_id = s(p, "clientId");
        let client_secret = s(p, "clientSecret");
        let port: u16 = p["port"].as_u64().and_then(|n| u16::try_from(n).ok()).filter(|n| *n > 0).ok_or("Port missing")?;
        let path = {
            let v = s(p, "path");
            if v.is_empty() { "/callback".to_string() } else { v }
        };
        if client_id.is_empty() || client_secret.is_empty() {
            return Err("Client ID and Client Secret are needed.".into());
        }
        let redirect = format!("http://localhost:{port}{path}");
        let verifier: String = (0..64).map(|_| fastrand::choice(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~".iter()).map(|c| *c as char).unwrap()).collect();
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = format!("{:016x}", fastrand::u64(..));
        let mut auth = url::Url::parse(&format!("{KICK_ID}/oauth/authorize")).unwrap();
        auth.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("scope", KICK_SCOPES)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);

        let listeners = bind_loopback(port).await?;
        handle.opener().open_url(auth.as_str(), None::<&str>).map_err(|e| e.to_string())?;
        let code = tokio::time::timeout(Duration::from_secs(300), wait_for_code(&listeners, &path, &state))
            .await
            .map_err(|_| "No answer from the browser within 5 minutes.".to_string())??;
        drop(listeners);

        let res = KICK_HTTP
            .post(format!("{KICK_ID}/oauth/token"))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("client_id", client_id.as_str()),
                ("client_secret", client_secret.as_str()),
                ("redirect_uri", redirect.as_str()),
                ("code_verifier", verifier.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("token request failed: {e}"))?;
        let (status, body) = body_of(res).await;
        let access = body["access_token"].as_str().unwrap_or_default().to_string();
        if access.is_empty() {
            return Ok(json!({ "step": "token exchange", "status": status, "body": redact(&body) }));
        }
        let user = self.kick_get(&access, "/users").await;
        {
            let mut k = self.kick.lock().unwrap();
            k.client_id = client_id;
            k.client_secret = client_secret;
            k.access = access;
            k.refresh = body["refresh_token"].as_str().unwrap_or_default().to_string();
            k.user = user.clone();
        }
        Ok(json!({ "redirect": redirect, "token": { "status": status, "body": redact(&body) }, "me": user }))
    }

    async fn kick_get(&self, access: &str, path: &str) -> Value {
        match KICK_HTTP.get(format!("{KICK_API}{path}")).bearer_auth(access).header("Accept", "application/json").send().await {
            Ok(r) => {
                let (status, body) = body_of(r).await;
                json!({ "status": status, "body": body })
            }
            Err(e) => json!({ "error": e.to_string() }),
        }
    }

    fn access(&self) -> Result<String, String> {
        let a = self.kick.lock().unwrap().access.clone();
        if a.is_empty() { Err("Log in to Kick first.".into()) } else { Ok(a) }
    }

    async fn kick_channel(&self, slug: &str) -> Result<Value, String> {
        let access = self.access()?;
        let slug: String = url::form_urlencoded::byte_serialize(slug.to_lowercase().as_bytes()).collect();
        let r = self.kick_get(&access, &format!("/channels?slug={slug}")).await;
        let id = r["body"]["data"][0]["broadcaster_user_id"].as_u64();
        self.kick.lock().unwrap().broadcaster_id = id;
        Ok(json!({ "broadcasterUserId": id, "response": r }))
    }

    async fn kick_send(&self, p: &Value) -> Result<Value, String> {
        let access = self.access()?;
        let id = self.kick.lock().unwrap().broadcaster_id.ok_or("Look up the channel first.")?;
        let mut body = json!({ "type": "user", "broadcaster_user_id": id, "content": s(p, "text") });
        let reply = s(p, "replyTo");
        if !reply.is_empty() {
            body["reply_to_message_id"] = json!(reply);
        }
        let started = std::time::Instant::now();
        let res = KICK_HTTP.post(format!("{KICK_API}/chat")).bearer_auth(&access).json(&body).send().await.map_err(|e| e.to_string())?;
        let headers: Value = res
            .headers()
            .iter()
            .filter(|(k, _)| k.as_str().contains("ratelimit") || k.as_str() == "retry-after")
            .map(|(k, v)| (k.to_string(), json!(v.to_str().unwrap_or_default())))
            .collect::<serde_json::Map<_, _>>()
            .into();
        let (status, answer) = body_of(res).await;
        Ok(json!({ "sent": body, "status": status, "body": answer, "rateHeaders": headers, "ms": started.elapsed().as_millis() as u64 }))
    }

    async fn kick_refresh(&self) -> Result<Value, String> {
        let (id, secret, refresh) = {
            let k = self.kick.lock().unwrap();
            (k.client_id.clone(), k.client_secret.clone(), k.refresh.clone())
        };
        if refresh.is_empty() {
            return Err("Log in to Kick first.".into());
        }
        let res = KICK_HTTP
            .post(format!("{KICK_ID}/oauth/token"))
            .form(&[("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("client_id", id.as_str()), ("client_secret", secret.as_str())])
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let (status, body) = body_of(res).await;
        let new_refresh = body["refresh_token"].as_str().unwrap_or_default().to_string();
        let changed = !new_refresh.is_empty() && new_refresh != refresh;
        if let Some(a) = body["access_token"].as_str() {
            let mut k = self.kick.lock().unwrap();
            k.access = a.to_string();
            if !new_refresh.is_empty() {
                k.refresh = new_refresh;
            }
        }
        Ok(json!({ "status": status, "body": redact(&body), "refreshTokenChanged": changed }))
    }
}

// ------------------------------------------------------------------ localhost redirect

async fn bind_loopback(port: u16) -> Result<Vec<TcpListener>, String> {
    // "localhost" can resolve to either address, so listen on both.
    let mut v = vec![];
    let mut errors = vec![];
    for addr in [format!("127.0.0.1:{port}"), format!("[::1]:{port}")] {
        match TcpListener::bind(&addr).await {
            Ok(l) => v.push(l),
            Err(e) => errors.push(format!("{addr}: {e}")),
        }
    }
    if v.is_empty() {
        return Err(format!("Port {port} is not free: {}", errors.join("; ")));
    }
    Ok(v)
}

async fn accept_any(ls: &[TcpListener]) -> std::io::Result<TcpStream> {
    let a = ls[0].accept();
    if ls.len() == 1 {
        return a.await.map(|(s, _)| s);
    }
    tokio::select! {
        r = a => r.map(|(s, _)| s),
        r = ls[1].accept() => r.map(|(s, _)| s),
    }
}

async fn wait_for_code(ls: &[TcpListener], path: &str, state: &str) -> Result<String, String> {
    loop {
        let mut stream = accept_any(ls).await.map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 8192];
        let mut n = 0;
        while n < buf.len() {
            match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf[n..])).await {
                Ok(Ok(0)) | Err(_) => break,
                Ok(Ok(k)) => {
                    n += k;
                    if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                Ok(Err(_)) => break,
            }
        }
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let target = req.split_whitespace().nth(1).unwrap_or("/").to_string();
        let Ok(u) = url::Url::parse(&format!("http://localhost{target}")) else { continue };
        if u.path() != path {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        }
        let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
        let (ok, msg) = if let Some(e) = q.get("error") {
            (false, format!("Kick refused: {e} {}", q.get("error_description").cloned().unwrap_or_default()))
        } else if q.get("state").map(String::as_str) != Some(state) {
            (false, "Wrong state parameter.".to_string())
        } else if let Some(c) = q.get("code") {
            (true, c.clone())
        } else {
            (false, format!("No code in the redirect: {target}"))
        };
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>Immersive Chat</title><body style=\"font:16px system-ui;background:#18181b;color:#eee;padding:40px\"><h2>{}</h2><p>You can close this tab.</p>",
            if ok { "Kick login done" } else { "Kick login failed" }
        );
        let _ = stream
            .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes())
            .await;
        return if ok { Ok(msg) } else { Err(msg) };
    }
}

// ------------------------------------------------------------------ Kick reading check

async fn pusher_probe() -> Value {
    let mut out = serde_json::Map::new();
    for key in PUSHER_KEYS {
        let url = format!("wss://ws-us2.pusher.com/app/{key}?protocol=7&client=js&version=8.4.0&flash=false");
        let r = match crate::http::ws_connect(&url).await {
            Ok(mut ws) => {
                use futures_util::StreamExt;
                match tokio::time::timeout(Duration::from_secs(10), ws.next()).await {
                    Ok(Some(Ok(m))) => m.to_string(),
                    Ok(Some(Err(e))) => format!("error: {e}"),
                    Ok(None) => "closed without a message".into(),
                    Err(_) => "no message within 10 s".into(),
                }
            }
            Err(e) => format!("connect failed: {e}"),
        };
        out.insert(key.into(), json!(r));
    }
    out.insert("inUse".into(), json!(PUSHER_KEYS[0]));
    out.into()
}

// ------------------------------------------------------------------ YouTube

fn yt_profile_dir(handle: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(handle.path().app_local_data_dir().map_err(|e| e.to_string())?.join("lab-youtube-profile"))
}

fn open_yt_window(handle: &AppHandle, label: &str, url: &str, w: f64, h: f64) -> Result<(), String> {
    if let Some(win) = handle.get_webview_window(label) {
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    let target: url::Url = url.parse().map_err(|e: url::ParseError| e.to_string())?;
    // Default WebView2 user agent and flags on purpose: the test is whether Google lets a
    // normal embedded Edge sign in, without pretending to be something else.
    WebviewWindowBuilder::new(handle, label, WebviewUrl::External(target))
        .title(if label == YT_LOGIN_WIN { "Sign in to YouTube (test)" } else { "YouTube chat (test)" })
        .inner_size(w, h)
        .data_directory(yt_profile_dir(handle)?)
        .on_document_title_changed(|_w: WebviewWindow, title: String| {
            if let Some(rest) = title.strip_prefix("ic-result:") {
                if let Some((id, payload)) = rest.split_once(':') {
                    if let Some(tx) = PENDING.lock().unwrap().remove(id) {
                        let _ = tx.send(payload.to_string());
                    }
                }
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Run `body` (the inside of an async function) in a YouTube window and wait for its return value.
async fn run_js(handle: &AppHandle, label: &str, body: &str) -> Result<Value, String> {
    let w = handle.get_webview_window(label).ok_or("That window is not open.")?;
    let id = format!("{:08x}", fastrand::u32(..));
    let (tx, rx) = oneshot::channel();
    PENDING.lock().unwrap().insert(id.clone(), tx);
    let js = format!(
        "(async () => {{ let r; try {{ r = await (async () => {{\n{body}\n}})(); }} catch (e) {{ r = {{ error: String((e && e.stack) || e) }}; }}\n\
         let t = JSON.stringify(r === undefined ? null : r); if (t.length > 6000) t = JSON.stringify({{ truncated: t.slice(0, 6000) }});\n\
         document.title = 'ic-result:' + {id:?} + ':' + t; }})();"
    );
    w.eval(js).map_err(|e| e.to_string())?;
    match tokio::time::timeout(Duration::from_secs(20), rx).await {
        Ok(Ok(text)) => serde_json::from_str(&text).map_err(|e| format!("{e}: {text}")),
        _ => {
            PENDING.lock().unwrap().remove(&id);
            Err("No answer from the page within 20 s.".into())
        }
    }
}

const YT_CHECK: &str = r#"
const cfg = (window.ytcfg && ytcfg.data_) || {};
return {
  url: location.href,
  loggedIn: cfg.LOGGED_IN === true,
  hasSapisidCookie: /(^|; )(SAPISID|__Secure-3PAPISID)=/.test(document.cookie),
  userAgent: navigator.userAgent,
  brands: (navigator.userAgentData && navigator.userAgentData.brands || []).map(b => b.brand + ' ' + b.version),
};
"#;

/// Helpers shared by the chat page scripts.
const YT_CHAT_HELPERS: &str = r#"
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cfg = (window.ytcfg && ytcfg.data_) || {};
const inputRenderer = document.querySelector('yt-live-chat-message-input-renderer');
const inputData = inputRenderer && (inputRenderer.data || (inputRenderer.__data && inputRenderer.__data.data));
const initial = window.ytInitialData && window.ytInitialData.contents && window.ytInitialData.contents.liveChatRenderer;
const panel = (initial && initial.actionPanel) || null;
const fromInit = panel && panel.liveChatMessageInputRenderer;
const msgInput = inputData || fromInit || null;
const sendParams = (() => {
  const pick = (r) => r && r.sendButton && r.sendButton.buttonRenderer && r.sendButton.buttonRenderer.serviceEndpoint
    && r.sendButton.buttonRenderer.serviceEndpoint.sendLiveChatMessageEndpoint && r.sendButton.buttonRenderer.serviceEndpoint.sendLiveChatMessageEndpoint.params;
  return pick(inputData) || pick(fromInit) || null;
})();
const editable = document.querySelector('yt-live-chat-text-input-field-renderer div#input[contenteditable]') || document.querySelector('div#input[contenteditable]');
const textOf = (r) => r ? (r.simpleText || (r.runs || []).map((x) => x.text || (x.emoji && x.emoji.shortcuts && x.emoji.shortcuts[0]) || '').join('')) : '';
"#;

const YT_CHAT_INFO: &str = r#"
const field = msgInput && msgInput.inputField && msgInput.inputField.liveChatTextInputFieldRenderer;
const restricted = panel && !panel.liveChatMessageInputRenderer ? (Object.values(panel)[0] || null) : null;
return {
  url: location.href,
  loggedIn: cfg.LOGGED_IN === true,
  canType: !!editable,
  hasSendParams: !!sendParams,
  maxCharacterLimit: field ? field.maxCharacterLimit : null,
  placeholder: field ? textOf(field.placeholder) : null,
  author: msgInput ? textOf(msgInput.authorName) : null,
  restriction: panel && !panel.liveChatMessageInputRenderer ? { kind: Object.keys(panel)[0], text: restricted ? textOf(restricted.message) : null } : null,
  emojiCount: (window.ytInitialData && JSON.stringify(window.ytInitialData).match(/"emojiId"/g) || []).length,
  visibility: document.visibilityState,
  hidden: document.hidden,
};
"#;

const YT_SEND_TYPE: &str = r#"
if (!editable) return { error: 'No chat box on the page (not logged in, or chat restricted).' };
editable.focus();
document.execCommand('selectAll', false);
document.execCommand('delete', false);
const inserted = document.execCommand('insertText', false, TEXT);
await sleep(200);
const btn = document.querySelector('yt-live-chat-message-input-renderer #send-button button')
  || document.querySelector('#send-button button') || document.querySelector('#send-button yt-button-renderer') || document.querySelector('#send-button');
const disabled = btn ? (btn.disabled || btn.getAttribute('aria-disabled') === 'true') : null;
if (btn) btn.click();
await sleep(1200);
return { inserted, buttonFound: !!btn, buttonDisabledBeforeClick: disabled, boxAfter: editable.textContent, visibility: document.visibilityState };
"#;

const YT_SEND_FETCH: &str = r#"
if (!sendParams) return { error: 'No send parameters on the page (not logged in, or chat restricted).' };
const cookie = (n) => { const m = document.cookie.match(new RegExp('(?:^|; )' + n.replace(/[-.]/g, '\\$&') + '=([^;]*)')); return m ? decodeURIComponent(m[1]) : null; };
const sha1 = async (s) => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-1', new TextEncoder().encode(s)))).map((b) => b.toString(16).padStart(2, '0')).join('');
const ts = Math.floor(Date.now() / 1000);
const origin = 'https://www.youtube.com';
const parts = [];
for (const [name, c] of [['SAPISIDHASH', cookie('SAPISID') || cookie('__Secure-3PAPISID')], ['SAPISID1PHASH', cookie('__Secure-1PAPISID')], ['SAPISID3PHASH', cookie('__Secure-3PAPISID')]]) {
  if (c) parts.push(name + ' ' + ts + '_' + (await sha1(ts + ' ' + c + ' ' + origin)));
}
if (!parts.length) return { error: 'No SAPISID cookie readable: not logged in?' };
const headers = { 'Content-Type': 'application/json', Authorization: parts.join(' '), 'X-Origin': origin };
if (cfg.SESSION_INDEX != null) headers['X-Goog-AuthUser'] = String(cfg.SESSION_INDEX);
if (cfg.VISITOR_DATA) headers['X-Goog-Visitor-Id'] = cfg.VISITOR_DATA;
if (cfg.INNERTUBE_CONTEXT_CLIENT_NAME) headers['X-Youtube-Client-Name'] = String(cfg.INNERTUBE_CONTEXT_CLIENT_NAME);
if (cfg.INNERTUBE_CLIENT_VERSION) headers['X-Youtube-Client-Version'] = cfg.INNERTUBE_CLIENT_VERSION;
if (cfg.DELEGATED_SESSION_ID) headers['X-Goog-PageId'] = cfg.DELEGATED_SESSION_ID;
const body = { context: cfg.INNERTUBE_CONTEXT, params: sendParams, clientMessageId: crypto.randomUUID(), richMessage: { textSegments: [{ text: TEXT }] } };
const key = cfg.INNERTUBE_API_KEY ? '&key=' + cfg.INNERTUBE_API_KEY : '';
const res = await fetch('/youtubei/v1/live_chat/send_message?prettyPrint=false' + key, { method: 'POST', credentials: 'include', headers, body: JSON.stringify(body) });
const text = await res.text();
let j = null; try { j = JSON.parse(text); } catch (e) {}
const actions = j && j.actions ? j.actions.map((a) => Object.keys(a)[0]) : [];
return { status: res.status, actions, error: j && j.error ? j.error : null, attestation: text.includes('runAttestationCommand') || text.includes('RunAttestation'), sample: text.slice(0, 1500) };
"#;

/// A chat page script with the shared helpers and the text to send (as a JSON string literal).
fn with_helpers(text: &str, script: &str) -> String {
    format!("const TEXT = {};\n{YT_CHAT_HELPERS}\n{script}", json!(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens() {
        let v = redact(&json!({ "access_token": "abcdef", "refresh_token": "xyz", "expires_in": 3600 }));
        assert_eq!(v["access_token"], "<6 chars>");
        assert_eq!(v["refresh_token"], "<3 chars>");
        assert_eq!(v["expires_in"], 3600);
    }

    #[tokio::test]
    async fn loopback_redirect_returns_the_code() {
        let port = 38000 + (fastrand::u16(..) % 2000);
        let Ok(ls) = bind_loopback(port).await else { return };
        let client = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(b"GET /callback?code=C0DE&state=st HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out
        });
        let code = wait_for_code(&ls, "/callback", "st").await.unwrap();
        assert_eq!(code, "C0DE");
        assert!(client.await.unwrap().contains("Kick login done"));
    }

    #[tokio::test]
    async fn loopback_rejects_wrong_state() {
        let port = 40000 + (fastrand::u16(..) % 2000);
        let Ok(ls) = bind_loopback(port).await else { return };
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(b"GET /callback?code=C&state=evil HTTP/1.1\r\n\r\n").await.unwrap();
        });
        assert!(wait_for_code(&ls, "/callback", "st").await.is_err());
    }
}
