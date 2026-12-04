//! YouTube live chat, read-only and without login, through the same web ("innertube")
//! endpoints that youtube.com's own chat popout uses.

use crate::http::client;
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::model::{now_ms, Badge, Kind, Message, Part, Platform, Removal};
use crate::text::readable_color;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

const OFFLINE_RETRY: Duration = Duration::from_secs(60);

/// The video whose chat is being read right now (None while offline or stopped).
/// Sending (`ytweb.rs`) opens the same video's chat.
static CURRENT_VIDEO: Mutex<Option<String>> = Mutex::new(None);

pub fn current_video() -> Option<String> {
    CURRENT_VIDEO.lock().unwrap().clone()
}

fn set_current_video(v: Option<String>) {
    *CURRENT_VIDEO.lock().unwrap() = v;
}

/// The web client version youtube.com handed the chat reader, for other requests about the
/// same video (the viewer count).
static CLIENT_VERSION: Mutex<String> = Mutex::new(String::new());

pub fn client_version() -> String {
    CLIENT_VERSION.lock().unwrap().clone()
}

// ---------- parsing (pure) ----------

#[derive(Debug, PartialEq)]
pub enum Source {
    Video(String),
    LivePage(String),
}

static RE_VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:v=|youtu\.be/|/live/|/shorts/|/embed/)([A-Za-z0-9_-]{11})").unwrap());
static RE_ID11: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").unwrap());
static RE_CHANNEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|/channel/)(UC[A-Za-z0-9_-]{22})").unwrap());
static RE_HANDLE_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|youtube\.com/)@([A-Za-z0-9._-]{3,30})").unwrap());
static RE_HANDLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{3,30}$").unwrap());
static RE_CANON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<link rel="canonical" href="https://www\.youtube\.com/watch\?v=([A-Za-z0-9_-]{11})""#).unwrap());
static RE_LIVE_FALSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""isLiveNow":\s*false"#).unwrap());
static RE_LIVE_TRUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""isLiveNow":\s*true"#).unwrap());
static RE_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""INNERTUBE_API_KEY":"([^"]+)""#).unwrap());
static RE_VER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""INNERTUBE_CONTEXT_CLIENT_VERSION":"([^"]+)""#).unwrap());
static RE_VER2: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""clientVersion":"([^"]+)""#).unwrap());

/// "@handle", channel id, channel/watch/live/youtu.be URL or a bare video id.
pub fn resolve_source(input: &str) -> Option<Source> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(c) = RE_VIDEO.captures(s) {
        return Some(Source::Video(c[1].into()));
    }
    if RE_ID11.is_match(s) && !s.starts_with("UC") {
        return Some(Source::Video(s.into()));
    }
    if let Some(c) = RE_CHANNEL.captures(s) {
        return Some(Source::LivePage(format!("https://www.youtube.com/channel/{}/live", &c[1])));
    }
    if let Some(c) = RE_HANDLE_URL.captures(s) {
        return Some(Source::LivePage(format!("https://www.youtube.com/@{}/live", &c[1])));
    }
    if RE_HANDLE.is_match(s) {
        return Some(Source::LivePage(format!("https://www.youtube.com/@{s}/live")));
    }
    None
}

/// The running stream's video id from a channel's /live page; None when offline or only scheduled.
pub fn live_video_id(html: &str) -> Option<String> {
    let id = RE_CANON.captures(html)?[1].to_string();
    if RE_LIVE_FALSE.is_match(html) && !RE_LIVE_TRUE.is_match(html) {
        return None;
    }
    Some(id)
}

/// The JSON object literal that follows `marker` in a page.
pub fn extract_json_after(html: &str, marker: &str) -> Option<Value> {
    let at = html.find(marker)?;
    let start = at + html[at..].find('{')?;
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, c) in html[start..].char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
        } else if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return serde_json::from_str(&html[start..start + i + 1]).ok();
            }
        }
    }
    None
}

pub fn extract_config(html: &str) -> (String, String) {
    let key = RE_KEY.captures(html).map(|c| c[1].to_string()).unwrap_or_default();
    let ver = RE_VER.captures(html).or_else(|| RE_VER2.captures(html)).map(|c| c[1].to_string()).unwrap_or_else(|| "2.20250101.00.00".into());
    (key, ver)
}

/// (continuation token, poll delay in ms)
pub fn continuation_of(live_chat: &Value) -> Option<(String, u64)> {
    let c = &live_chat["continuations"][0];
    ["invalidationContinuationData", "timedContinuationData", "reloadContinuationData", "liveChatReplayContinuationData"]
        .iter()
        .map(|k| &c[*k])
        .find(|d| d.is_object())
        .and_then(|d| Some((d["continuation"].as_str()?.to_string(), d["timeoutMs"].as_u64().unwrap_or(3000))))
}

pub fn initial_from_live_chat(html: &str) -> Option<(String, u64, Vec<Value>)> {
    let data = extract_json_after(html, "ytInitialData")?;
    let lc = &data["contents"]["liveChatRenderer"];
    if !lc.is_object() {
        return None;
    }
    let (c, t) = continuation_of(lc)?;
    Some((c, t, lc["actions"].as_array().cloned().unwrap_or_default()))
}

fn text_of(t: &Value) -> String {
    if let Some(s) = t["simpleText"].as_str() {
        return s.into();
    }
    t["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| r["text"].as_str().or_else(|| r["emoji"]["shortcuts"][0].as_str()).unwrap_or_default())
        .collect()
}

fn best_thumb(thumbs: &Value, target: u64) -> String {
    let mut v: Vec<&Value> = thumbs.as_array().into_iter().flatten().collect();
    if v.is_empty() {
        return String::new();
    }
    v.sort_by_key(|t| t["width"].as_u64().unwrap_or(0));
    let pick = v.iter().find(|t| t["width"].as_u64().unwrap_or(0) >= target).unwrap_or(v.last().unwrap());
    pick["url"].as_str().unwrap_or_default().into()
}

pub fn runs_to_parts(runs: &Value) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    for r in runs.as_array().into_iter().flatten() {
        let p = if let Some(t) = r["text"].as_str() {
            Part::text(t)
        } else if r["emoji"].is_object() {
            let e = &r["emoji"];
            if e["isCustomEmoji"].as_bool().unwrap_or(false) {
                let name = e["shortcuts"][0].as_str().or_else(|| e["searchTerms"][0].as_str()).unwrap_or("emoji");
                let th = &e["image"]["thumbnails"];
                Part::Emote { name: name.into(), url: best_thumb(th, 24), url2x: best_thumb(th, 48), provider: "youtube".into(), zero_width: false }
            } else {
                Part::text(e["emojiId"].as_str().or_else(|| e["shortcuts"][0].as_str()).unwrap_or_default())
            }
        } else {
            continue;
        };
        match (out.last_mut(), &p) {
            (Some(Part::Text { text: last }), Part::Text { text }) => last.push_str(text),
            _ => out.push(p),
        }
    }
    out
}

fn badges_of(list: &Value) -> Vec<Badge> {
    let mut out = vec![];
    for b in list.as_array().into_iter().flatten() {
        let r = &b["liveChatAuthorBadgeRenderer"];
        if !r.is_object() {
            continue;
        }
        let tip = r["tooltip"].as_str();
        let set = match r["icon"]["iconType"].as_str() {
            Some("OWNER") => Some("broadcaster"),
            Some("MODERATOR") => Some("moderator"),
            Some("VERIFIED") => Some("partner"),
            _ => None,
        };
        if let Some(set) = set {
            out.push(Badge::text_only(set, tip.unwrap_or(set)));
        } else if r["customThumbnail"].is_object() {
            let th = &r["customThumbnail"]["thumbnails"];
            out.push(Badge { set: "member".into(), url: Some(best_thumb(th, 16)), url2x: Some(best_thumb(th, 32)), title: Some(tip.map(String::from).unwrap_or_else(|| t("youtube.member", &[]))) });
        }
    }
    out
}

/// YouTube ARGB number → translucent CSS colour for super chats.
pub fn argb_to_css(n: &Value) -> Option<String> {
    let n = n.as_u64()? as u32;
    let a = ((n >> 24) & 255) as f64 / 255.0;
    Some(format!("rgba({}, {}, {}, {:.2})", (n >> 16) & 255, (n >> 8) & 255, n & 255, (a * 0.75).max(0.35)))
}

pub struct Item {
    pub message: Message,
    pub author_channel_id: String,
}

#[allow(clippy::large_enum_variant)]
pub enum Action {
    Message(Item),
    Remove(String),
    RemoveAuthor(String),
}

pub fn parse_actions(actions: &[Value]) -> Vec<Action> {
    let mut out = vec![];
    for a in actions {
        let item = &a["addChatItemAction"]["item"];
        if item.is_object() {
            if let Some(m) = parse_item(item) {
                out.push(Action::Message(m));
            }
        } else if let Some(id) = a["markChatItemAsDeletedAction"]["targetItemId"].as_str() {
            out.push(Action::Remove(id.into()));
        } else if let Some(id) = a["markChatItemsByAuthorAsDeletedAction"]["externalChannelId"].as_str() {
            out.push(Action::RemoveAuthor(id.into()));
        } else if let Some(id) = a["removeChatItemAction"]["targetItemId"].as_str() {
            out.push(Action::Remove(id.into()));
        }
    }
    out
}

fn parse_item(item: &Value) -> Option<Item> {
    let (ty, r) = item.as_object()?.iter().next()?;
    let kind = match ty.as_str() {
        "liveChatTextMessageRenderer" => Kind::Chat,
        "liveChatPaidMessageRenderer" | "liveChatPaidStickerRenderer" => Kind::Superchat,
        "liveChatMembershipItemRenderer" | "liveChatSponsorshipsGiftPurchaseAnnouncementRenderer" => Kind::Event,
        _ => return None,
    };
    let mut m = Message::new(Platform::Youtube, kind, r["id"].as_str().unwrap_or_default());
    m.display_name = text_of(&r["authorName"]).trim_start_matches('@').to_string();
    m.avatar = best_thumb(&r["authorPhoto"]["thumbnails"], 32);
    m.badges = badges_of(&r["authorBadges"]);
    m.timestamp = r["timestampUsec"].as_str().and_then(|s| s.parse::<i64>().ok()).map(|u| u / 1000).unwrap_or_else(now_ms);
    match ty.as_str() {
        "liveChatTextMessageRenderer" => {
            m.parts = runs_to_parts(&r["message"]["runs"]);
            m.text = text_of(&r["message"]);
            m.can_reply = true;
        }
        "liveChatPaidMessageRenderer" => {
            let amount = text_of(&r["purchaseAmountText"]);
            m.parts = runs_to_parts(&r["message"]["runs"]);
            m.text = text_of(&r["message"]);
            m.system = format!("Super Chat {amount}");
            m.amount = Some(amount);
            m.highlight_color = argb_to_css(&r["bodyBackgroundColor"]);
        }
        "liveChatPaidStickerRenderer" => {
            let amount = text_of(&r["purchaseAmountText"]);
            m.system = format!("Super Sticker {amount}");
            m.amount = Some(amount);
            m.highlight_color = argb_to_css(&r["backgroundColor"]);
        }
        "liveChatMembershipItemRenderer" => {
            m.parts = runs_to_parts(&r["message"]["runs"]);
            m.text = text_of(&r["message"]);
            m.system = [text_of(&r["headerPrimaryText"]), text_of(&r["headerSubtext"])].into_iter().find(|s| !s.is_empty()).unwrap_or_else(|| t("youtube.newMember", &[]));
        }
        _ => {
            let h = &r["header"]["liveChatSponsorshipsHeaderRenderer"];
            let name = text_of(&h["authorName"]);
            if !name.is_empty() {
                m.display_name = name.trim_start_matches('@').to_string();
            }
            m.system = Some(text_of(&h["primaryText"])).filter(|s| !s.is_empty()).unwrap_or_else(|| t("youtube.gifted", &[]));
        }
    }
    m.login = m.display_name.to_lowercase();
    // YouTube has no user colours; use the role colours of its own chat.
    let has = |s: &str| m.badges.iter().any(|b| b.set == s);
    m.color = if has("broadcaster") {
        "#FFD600".into()
    } else if has("moderator") {
        "#5E84F1".into()
    } else if has("member") {
        "#2BA640".into()
    } else {
        readable_color("", &m.login, 0.7)
    };
    Some(Item { author_channel_id: r["authorExternalChannelId"].as_str().unwrap_or_default().into(), message: m })
}

// ---------- source ----------

#[derive(Default)]
pub struct YouTube {
    task: Mutex<Option<JoinHandle<()>>>,
}

async fn page(url: &str) -> Result<String, String> {
    let res = client().get(url).header("Accept-Language", crate::i18n::accept_language()).send().await.map_err(crate::http::describe)?;
    if !res.status().is_success() {
        return Err(t("youtube.http", &[("status", &res.status().as_u16().to_string())]));
    }
    res.text().await.map_err(|e| e.to_string())
}

/// The video id of the running stream for a handle/channel/URL.
pub async fn detect(input: &str) -> Result<String, String> {
    match resolve_source(input).ok_or_else(|| t("youtube.badInput", &[]))? {
        Source::Video(v) => Ok(v),
        Source::LivePage(u) => live_video_id(&page(&u).await?).ok_or_else(|| t("youtube.notLive", &[])),
    }
}

enum End {
    Retry(String),
    /// The PC woke up: connect again right away.
    Woke,
}

impl YouTube {
    pub fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        set_current_video(None);
    }

    pub fn start(self: &Arc<Self>, ctx: Ctx) {
        self.stop();
        let source = ctx.settings().youtube.source;
        if source.is_empty() {
            ctx.status(Platform::Youtube, "off", "", "");
            return;
        }
        let t = tokio::spawn(async move {
            let mut wake = crate::power::subscribe();
            let mut authors = HashMap::new();
            // The last problem shown in the overlay, so "no live stream" appears once and not every minute.
            let mut shown = String::new();
            loop {
                if shown.is_empty() {
                    ctx.status(Platform::Youtube, "connecting", "", source.clone());
                }
                let end = session(&ctx, &source, &mut authors, &mut wake, &mut shown).await;
                set_current_video(None);
                match end {
                    End::Woke => continue,
                    End::Retry(e) => {
                        ctx.status(Platform::Youtube, "error", e.clone(), source.clone());
                        if shown != e {
                            ctx.system(Platform::Youtube, t("youtube.retry", &[("error", &e)]));
                            shown = e;
                        }
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep(OFFLINE_RETRY) => {}
                    Ok(()) = wake.recv() => {}
                }
            }
        });
        *self.task.lock().unwrap() = Some(t);
    }
}

async fn session(ctx: &Ctx, source: &str, authors: &mut HashMap<String, String>, wake: &mut tokio::sync::broadcast::Receiver<()>, shown: &mut String) -> End {
    let start = async {
        let vid = detect(source).await?;
        let html = page(&format!("https://www.youtube.com/live_chat?is_popout=1&v={vid}")).await?;
        let cfg = extract_config(&html);
        let init = initial_from_live_chat(&html).ok_or_else(|| t("youtube.chatDisabled", &[]))?;
        Ok::<_, String>((vid, cfg, init))
    };
    let (vid, (key, version), (mut cont, _, actions)) = match start.await {
        Ok(v) => v,
        Err(e) => return End::Retry(e),
    };
    set_current_video(Some(vid));
    version.clone_into(&mut CLIENT_VERSION.lock().unwrap());
    ctx.status(Platform::Youtube, "connected", "", source);
    shown.clear();
    ctx.system(Platform::Youtube, t("youtube.connected", &[("source", source)]));
    let first = parse_actions(&actions);
    let skip = first.len().saturating_sub(10);
    apply(ctx, first.into_iter().skip(skip).collect(), authors);
    let url = format!("https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?prettyPrint=false{}", if key.is_empty() { String::new() } else { format!("&key={key}") });
    let mut delay = Duration::from_secs(1);
    let mut failures = 0u32;
    loop {
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            // After sleep the continuation token is usually stale: start over.
            Ok(()) = wake.recv() => return End::Woke,
        }
        let body = json!({ "context": { "client": { "clientName": "WEB", "clientVersion": version, "hl": crate::i18n::lang() } }, "continuation": cont });
        let res = client().post(&url).json(&body).send().await;
        let j: Result<Value, String> = match res {
            Ok(r) if r.status().is_success() => r.json().await.map_err(|e| e.to_string()),
            Ok(r) => Err(format!("live chat request failed ({})", r.status().as_u16())),
            Err(e) => Err(e.to_string()),
        };
        let j = match j {
            Ok(j) => j,
            Err(e) => {
                log::warn!("YouTube: {e}");
                failures += 1;
                if failures >= 6 {
                    return End::Retry(t("youtube.lost", &[]));
                }
                delay = Duration::from_secs(5);
                continue;
            }
        };
        failures = 0;
        let live = &j["continuationContents"]["liveChatContinuation"];
        let Some((next, timeout)) = continuation_of(live) else {
            ctx.system(Platform::Youtube, t("youtube.ended", &[]));
            // Already announced above; the status line carries the short form.
            let short = t("youtube.endedShort", &[]);
            *shown = short.clone();
            return End::Retry(short);
        };
        apply(ctx, parse_actions(live["actions"].as_array().map(Vec::as_slice).unwrap_or(&[])), authors);
        cont = next;
        delay = Duration::from_millis(timeout.clamp(1000, 8000));
    }
}

fn apply(ctx: &Ctx, items: Vec<Action>, authors: &mut HashMap<String, String>) {
    let hide = ctx.read(|s| s.youtube.hide_badges);
    for it in items {
        match it {
            Action::Remove(id) => ctx.emit(Ev::Remove(Removal { platform: Some(Platform::Youtube), ids: Some(vec![id]), ..Default::default() })),
            Action::RemoveAuthor(ch) => {
                if let Some(login) = authors.get(&ch) {
                    ctx.emit(Ev::Remove(Removal { platform: Some(Platform::Youtube), login: Some(login.clone()), ..Default::default() }));
                }
            }
            Action::Message(Item { mut message, author_channel_id }) => {
                if !author_channel_id.is_empty() {
                    if authors.len() > 5000 {
                        authors.clear();
                    }
                    authors.insert(author_channel_id, message.login.clone());
                }
                if hide {
                    message.badges.clear();
                }
                ctx.msg(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_inputs() {
        assert_eq!(resolve_source("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), Some(Source::Video("dQw4w9WgXcQ".into())));
        assert_eq!(resolve_source("youtu.be/dQw4w9WgXcQ"), Some(Source::Video("dQw4w9WgXcQ".into())));
        assert_eq!(resolve_source("@Some.Handle"), Some(Source::LivePage("https://www.youtube.com/@Some.Handle/live".into())));
        assert_eq!(
            resolve_source("https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv"),
            Some(Source::LivePage("https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv/live".into()))
        );
        assert_eq!(resolve_source("a b"), None);
    }

    #[test]
    fn live_page_and_initial_data() {
        let html = r#"<link rel="canonical" href="https://www.youtube.com/watch?v=abcdefghijk">"isLiveNow":true"#;
        assert_eq!(live_video_id(html).as_deref(), Some("abcdefghijk"));
        assert_eq!(live_video_id(r#"<link rel="canonical" href="https://www.youtube.com/watch?v=abcdefghijk">"isLiveNow":false"#), None);
        let page = r#"x"INNERTUBE_API_KEY":"K1" window["ytInitialData"] = {"contents":{"liveChatRenderer":{"continuations":[{"invalidationContinuationData":{"continuation":"C1","timeoutMs":5000}}],"actions":[{"x":"}"}]}}};"#;
        let (c, t, a) = initial_from_live_chat(page).unwrap();
        assert_eq!((c.as_str(), t, a.len()), ("C1", 5000, 1));
        assert_eq!(extract_config(page).0, "K1");
    }

    #[test]
    fn parses_items() {
        let actions = serde_json::json!([
            { "addChatItemAction": { "item": { "liveChatTextMessageRenderer": {
                "id": "y1", "authorName": { "simpleText": "@Ann" }, "timestampUsec": "1700000000000000",
                "authorBadges": [{ "liveChatAuthorBadgeRenderer": { "icon": { "iconType": "MODERATOR" }, "tooltip": "Moderator" } }],
                "message": { "runs": [{ "text": "hi " }, { "emoji": { "emojiId": "😀" } }, { "emoji": { "isCustomEmoji": true, "shortcuts": [":yt:"], "image": { "thumbnails": [{ "url": "u24", "width": 24 }, { "url": "u48", "width": 48 }] } } }] }
            } } } },
            { "addChatItemAction": { "item": { "liveChatPaidMessageRenderer": { "id": "y2", "authorName": { "simpleText": "Bob" }, "purchaseAmountText": { "simpleText": "5 €" }, "bodyBackgroundColor": 4280191205u64 } } } },
            { "markChatItemAsDeletedAction": { "targetItemId": "y1" } }
        ]);
        let out = parse_actions(actions.as_array().unwrap());
        assert_eq!(out.len(), 3);
        let Action::Message(Item { message: m, .. }) = &out[0] else { panic!() };
        assert_eq!(m.display_name, "Ann");
        assert_eq!(m.color, "#5E84F1");
        assert_eq!(m.timestamp, 1700000000000);
        assert_eq!(m.parts.len(), 2);
        assert!(matches!(&m.parts[0], Part::Text { text } if text == "hi 😀"));
        assert!(matches!(&m.parts[1], Part::Emote { url, .. } if url == "u24"));
        let Action::Message(Item { message: s, .. }) = &out[1] else { panic!() };
        assert_eq!(s.kind, Kind::Superchat);
        assert_eq!(s.system, "Super Chat 5 €");
        assert_eq!(s.highlight_color.as_deref(), Some("rgba(30, 136, 229, 0.75)"));
        assert!(matches!(&out[2], Action::Remove(id) if id == "y1"));
    }
}
