//! Discord without a bot: Discord's own Streamkit chat overlay (streamkit.discord.com), loaded in a
//! hidden window. Streamkit talks to the Discord desktop app on this PC, so the app has to be
//! running and Discord asks once whether Streamkit may read it. Read-only.
//!
//! The page has no API for us: a small script in the page watches the message list and the app
//! collects what is new about once a second. Streamkit's markup is Discord's to change, so this
//! may need an update now and then (class names start with "Chat_<part>__").

use crate::hub::Ctx;
use crate::i18n::t;
use crate::model::{unique_id, Kind, Message, Part, Platform};
use crate::text::readable;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::task::JoinHandle;

const WIN: &str = "discord-streamkit";
/// How long the page may take to show the chat before it counts as a problem.
const READY_TIMEOUT: Duration = Duration::from_secs(25);
/// How long the chat may be gone from a page that showed it before the page is opened again.
const LOST_TIMEOUT: Duration = Duration::from_secs(10);

pub fn overlay_url(guild: &str, channel: &str) -> String {
    // Debug builds can point this at a stand-in page.
    let base = super::discord::endpoint("https://streamkit.discord.com", "IMMERSIVE_CHAT_DISCORD_STREAMKIT");
    format!("{base}/overlay/chat/{guild}/{channel}?icon=true&online=true&logo=white&text_color=%23ffffff&text_size=14&text_outline_color=%23000000&text_outline_size=0&text_shadow_color=%23000000&text_shadow_size=0&bg_color=%231e2124&bg_opacity=0.95&bg_shadow_color=%23000000&bg_shadow_size=0&invite_code=&limit_speaking=false&small_avatars=false&hide_names=false&fade_chat=0")
}

pub struct DiscordKit {
    handle: AppHandle,
    profile: PathBuf,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl DiscordKit {
    pub fn new(handle: AppHandle, data_dir: PathBuf) -> DiscordKit {
        DiscordKit { handle, profile: data_dir.join("discord-streamkit"), task: Mutex::new(None) }
    }

    pub fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        if let Some(w) = self.handle.get_webview_window(WIN) {
            let _ = w.destroy();
        }
    }

    pub fn start(self: &std::sync::Arc<Self>, ctx: Ctx, guild: String, channel: String, label: String, can_reply: bool) {
        self.stop();
        let me = self.clone();
        let t = tokio::spawn(async move {
            let p = Platform::Discord;
            let mut wake = crate::power::subscribe();
            let mut shown = String::new();
            let mut failures = 0u32;
            loop {
                if shown.is_empty() {
                    ctx.status(p, "connecting", "", label.clone());
                }
                let mut connected = false;
                let end = me.session(&ctx, &guild, &channel, &label, can_reply, &mut connected).await;
                if let Some(w) = me.handle.get_webview_window(WIN) {
                    let _ = w.destroy();
                }
                if connected {
                    failures = 0;
                    shown.clear();
                }
                let delay = match end {
                    Ok(()) => {
                        ctx.status(p, "disconnected", "", label.clone());
                        Duration::from_secs(5)
                    }
                    Err(e) => {
                        ctx.status(p, "error", e.clone(), label.clone());
                        if shown != e {
                            ctx.system(p, t("source.error", &[("platform", "Discord"), ("error", &e)]));
                            shown = e;
                        }
                        // Each try loads a page: wait longer while the Discord app stays closed.
                        failures += 1;
                        Duration::from_secs((30 * u64::from(failures)).min(300))
                    }
                };
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    Ok(()) = wake.recv() => failures = 0,
                }
            }
        });
        *self.task.lock().unwrap() = Some(t);
    }

    fn open(&self, url: &str) -> Result<WebviewWindow, String> {
        let target: url::Url = url.parse().map_err(|e: url::ParseError| e.to_string())?;
        let w = WebviewWindowBuilder::new(&self.handle, WIN, WebviewUrl::External(target))
            .data_directory(self.profile.clone())
            .on_document_title_changed(|_w: WebviewWindow, title: String| crate::ytweb::on_result_title(&title))
            .title("Immersive Chat – Discord")
            .inner_size(420.0, 700.0)
            .position(crate::ytweb::OFFSCREEN, crate::ytweb::OFFSCREEN)
            .decorations(false)
            .skip_taskbar(true)
            .focused(false)
            .build()
            .map_err(|e| e.to_string())?;
        crate::focus::hide_from_alt_tab(crate::focus::hwnd_of(&w));
        Ok(w)
    }

    /// Read the chat until the page stops answering. Err is a sentence for the user.
    async fn session(&self, ctx: &Ctx, guild: &str, channel: &str, label: &str, can_reply: bool, connected: &mut bool) -> Result<(), String> {
        self.open(&overlay_url(guild, channel))?;
        let started = Instant::now();
        let mut last_ready = Instant::now();
        let mut silent = 0;
        loop {
            tokio::time::sleep(Duration::from_millis(if *connected { 900 } else { 1500 })).await;
            let r = match crate::ytweb::run_js(&self.handle, WIN, COLLECT, Duration::from_secs(5)).await {
                Ok(r) => r,
                Err(e) => {
                    log::debug!("Discord Streamkit: {e}");
                    silent += 1;
                    if !*connected && started.elapsed() > READY_TIMEOUT {
                        // The page never answered (no connection, or it does not load).
                        return Err(t("discord.streamkitNotReady", &[]));
                    }
                    if silent >= 5 {
                        return Ok(()); // the page hangs or crashed: open it again
                    }
                    continue;
                }
            };
            silent = 0;
            if r["ready"] == true {
                last_ready = Instant::now();
                if !*connected {
                    *connected = true;
                    ctx.status(Platform::Discord, "connected", "", label);
                    ctx.system(Platform::Discord, t("source.connected", &[("platform", "Discord"), ("channel", label)]));
                }
                for row in r["rows"].as_array().into_iter().flatten() {
                    if let Some(m) = render(row, can_reply) {
                        ctx.msg(m);
                    }
                }
            } else if !*connected && started.elapsed() > READY_TIMEOUT {
                log::warn!("Discord Streamkit not ready: {}", r["page"].as_str().unwrap_or_default());
                return Err(t("discord.streamkitNotReady", &[]));
            } else if *connected && last_ready.elapsed() > LOST_TIMEOUT {
                // The list stayed away (Discord app closed?): start over.
                return Ok(());
            }
        }
    }
}

/// One message as the page script collected it → what the overlay shows.
pub fn render(row: &Value, can_reply: bool) -> Option<Message> {
    let name: String = row["name"].as_str().unwrap_or_default().trim().chars().take(64).collect();
    let mut parts = vec![];
    for p in row["parts"].as_array().into_iter().flatten() {
        match (p["t"].as_str(), p["v"].as_str()) {
            (Some("text"), Some(v)) => match parts.last_mut() {
                Some(Part::Text { text }) => text.push_str(v),
                _ => parts.push(Part::text(v)),
            },
            (Some("emoji"), Some(v)) => {
                let url = p["url"].as_str().unwrap_or_default();
                // Only Discord's own emoji pictures; anything else stays its name.
                if url.starts_with("https://cdn.discordapp.com/emojis/") {
                    parts.push(Part::Emote { name: v.into(), url: url.into(), url2x: String::new(), provider: "discord".into(), zero_width: false });
                } else {
                    match parts.last_mut() {
                        Some(Part::Text { text }) => text.push_str(v),
                        _ => parts.push(Part::text(v)),
                    }
                }
            }
            _ => {}
        }
    }
    // Trim the ends, keep the inside as written.
    if let Some(Part::Text { text }) = parts.first_mut() {
        *text = text.trim_start().to_string();
    }
    if let Some(Part::Text { text }) = parts.last_mut() {
        *text = text.trim_end().to_string();
    }
    parts.retain(|p| !matches!(p, Part::Text { text } if text.is_empty()));
    if name.is_empty() || parts.is_empty() {
        return None;
    }
    let mut m = Message::new(Platform::Discord, Kind::Chat, unique_id("dsk"));
    m.login = name.to_lowercase();
    m.display_name = name;
    m.color = readable(&css_color(row["color"].as_str().unwrap_or_default()), &m.login);
    if let Some(a) = row["avatar"].as_str().filter(|a| a.starts_with("https://cdn.discordapp.com/")) {
        m.avatar = a.into();
    }
    m.text = parts
        .iter()
        .map(|p| match p {
            Part::Text { text } => text.as_str(),
            Part::Emote { name, .. } => name.as_str(),
            Part::Mention { text, .. } => text.as_str(),
        })
        .collect();
    m.parts = parts;
    m.can_reply = can_reply;
    Some(m)
}

/// "rgb(250, 166, 26)" or "#faa61a" → "#faa61a"; anything else → "".
pub fn css_color(c: &str) -> String {
    let c = c.trim();
    if c.starts_with('#') && c.len() == 7 && c[1..].chars().all(|x| x.is_ascii_hexdigit()) {
        return c.to_lowercase();
    }
    let inner = c.strip_prefix("rgb(").or_else(|| c.strip_prefix("rgba(")).and_then(|r| r.strip_suffix(')'));
    let Some(inner) = inner else { return String::new() };
    let n: Vec<u8> = inner.split(',').take(3).filter_map(|x| x.trim().parse().ok()).collect();
    if n.len() == 3 {
        format!("#{:02x}{:02x}{:02x}", n[0], n[1], n[2])
    } else {
        String::new()
    }
}

/// Runs in the Streamkit page. The first call starts watching the message list (messages that
/// are already there are skipped: they may be old); every call returns what came since.
const COLLECT: &str = r#"
const pick = (root, part) => root && root.querySelector(`[class^="Chat_${part}__"], [class*=" Chat_${part}__"]`);
const list = document.querySelector('[class^="Chat_messages__"], [class*=" Chat_messages__"]');
if (!list) {
  const page = (document.body && document.body.innerText || '').replace(/\s+/g, ' ').slice(0, 200);
  return { ready: false, page };
}
const isRow = (n) => n.nodeType === 1 && /(^| )Chat_message__/.test(n.className || '');
const rowsIn = (n) => n.nodeType !== 1 ? [] : [...(isRow(n) ? [n] : []), ...n.querySelectorAll('[class^="Chat_message__"], [class*=" Chat_message__"]')];
const st = window.__ic || (window.__ic = { queue: [], list: null, obs: null });
if (st.list !== list) {
  if (st.obs) st.obs.disconnect();
  st.list = list;
  rowsIn(list).forEach((r) => { r.dataset.icSeen = '1'; });
  st.obs = new MutationObserver((muts) => {
    for (const m of muts) for (const n of m.addedNodes) for (const r of rowsIn(n)) {
      if (r.dataset.icSeen) continue;
      r.dataset.icSeen = '1';
      st.queue.push(r);
    }
  });
  st.obs.observe(list, { childList: true, subtree: true });
}
const partsOf = (node, out) => {
  for (const c of node.childNodes) {
    if (c.nodeType === 3) out.push({ t: 'text', v: c.textContent });
    else if (c.nodeType === 1 && c.tagName === 'IMG') out.push({ t: 'emoji', v: (c.alt || '').slice(0, 100), url: (c.currentSrc || c.src || '').slice(0, 200) });
    else if (c.nodeType === 1 && c.tagName === 'BR') out.push({ t: 'text', v: ' ' });
    else if (c.nodeType === 1) partsOf(c, out);
  }
  return out;
};
const rows = [];
let size = 0;
// The answer comes back through the page title, and some web views cut titles at 1024
// characters: rows are kept small (long messages end in "…"), and what does not fit any more
// waits for the next call.
const ROW_MAX = 800;
const shrink = (row) => {
  while (JSON.stringify(row).length > ROW_MAX && row.parts.length) {
    const last = row.parts[row.parts.length - 1];
    if (last.t === 'text' && last.v.length > 40) last.v = last.v.slice(0, Math.floor(last.v.length / 2)) + '…';
    else row.parts.pop();
  }
  return row;
};
while (st.queue.length) {
  const r = st.queue[0];
  const name = pick(r, 'username');
  const text = pick(r, 'messageText');
  const avatar = r.querySelector('img[class*="avatar" i], img[class*="Avatar"]');
  const row = shrink({
    name: (name ? name.textContent : '').slice(0, 64),
    color: name ? name.style.color.slice(0, 40) : '',
    avatar: avatar ? avatar.src.slice(0, 200) : '',
    parts: text ? partsOf(text, []).slice(0, 200) : [],
  });
  const len = JSON.stringify(row).length;
  if (rows.length && size + len > ROW_MAX) break;
  st.queue.shift();
  size += len;
  rows.push(row);
}
return { ready: true, rows };
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_collected_rows() {
        let row = json!({
            "name": " Lena ", "color": "rgb(235, 69, 158)", "avatar": "https://cdn.discordapp.com/avatars/1/a.png",
            "parts": [{ "t": "text", "v": " hi " }, { "t": "emoji", "v": ":pog:", "url": "https://cdn.discordapp.com/emojis/12.webp?size=48" }, { "t": "emoji", "v": "😂", "url": "https://discord.com/assets/x.svg" }, { "t": "text", "v": " ok " }],
        });
        let m = render(&row, true).unwrap();
        assert_eq!(m.display_name, "Lena");
        assert_eq!(m.color, readable("#eb459e", "lena"));
        assert_eq!(m.text, "hi :pog:😂 ok");
        assert_eq!(m.parts.len(), 3);
        assert!(m.can_reply);
        assert!(render(&json!({ "name": "x", "parts": [{ "t": "text", "v": "  " }] }), false).is_none());
        assert!(render(&json!({ "name": "", "parts": [{ "t": "text", "v": "a" }] }), false).is_none());
        let evil = render(&json!({ "name": "x", "avatar": "file:///c", "parts": [{ "t": "emoji", "v": ":a:", "url": "https://evil.example/a.png" }] }), false).unwrap();
        assert!(evil.avatar.is_empty() && matches!(&evil.parts[0], Part::Text { text } if text == ":a:"));
    }

    #[test]
    fn colors_and_url() {
        assert_eq!(css_color("rgb(250, 166, 26)"), "#faa61a");
        assert_eq!(css_color("#FAA61A"), "#faa61a");
        assert_eq!(css_color("red"), "");
        assert!(overlay_url("1", "2").starts_with("https://streamkit.discord.com/overlay/chat/1/2?"));
    }
}
