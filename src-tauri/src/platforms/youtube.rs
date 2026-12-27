//! YouTube live chat, read-only and without login, through the same web ("innertube")
//! endpoints that youtube.com's own chat popout uses.

use crate::http::client;
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use super::{report_connected, End, Session, Source as Chat, Target};
use crate::model::{now_ms, Badge, Kind, Message, Part, Platform, Removal};
use crate::text::readable_color;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;
use parking_lot::Mutex;
use std::time::{Duration, Instant};

/// The video whose chat is being read right now (None while offline or stopped).
/// Sending (`ytweb.rs`) opens the same video's chat.
static CURRENT_VIDEO: Mutex<Option<String>> = Mutex::new(None);

pub fn current_video() -> Option<String> {
    CURRENT_VIDEO.lock().clone()
}

fn set_current_video(v: Option<String>) {
    *CURRENT_VIDEO.lock() = v;
}

/// The web client version youtube.com handed the chat reader, for other requests about the
/// same video (the viewer count).
static CLIENT_VERSION: Mutex<String> = Mutex::new(String::new());

pub fn client_version() -> String {
    CLIENT_VERSION.lock().clone()
}

// ---------- parsing (pure) ----------

#[derive(Debug, PartialEq)]
pub enum Source {
    Video(String),
    LivePage(String),
}

static RE_VIDEO: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r"(?:v=|youtu\.be/|/live/|/shorts/|/embed/)([A-Za-z0-9_-]{11})"));
static RE_ID11: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r"^[A-Za-z0-9_-]{11}$"));
static RE_CHANNEL: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r"(?:^|/channel/)(UC[A-Za-z0-9_-]{22})"));
static RE_HANDLE_URL: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r"(?:^|youtube\.com/)@([A-Za-z0-9._-]{3,30})"));
static RE_HANDLE: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r"^[A-Za-z0-9._-]{3,30}$"));
static RE_CANON: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r#"<link rel="canonical" href="https://www\.youtube\.com/watch\?v=([A-Za-z0-9_-]{11})""#));
static RE_LIVE_FALSE: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r#""isLiveNow":\s*false"#));
static RE_LIVE_TRUE: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r#""isLiveNow":\s*true"#));
static RE_KEY: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r#""INNERTUBE_API_KEY":"([^"]+)""#));
static RE_VER: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r#""INNERTUBE_CONTEXT_CLIENT_VERSION":"([^"]+)""#));
static RE_VER2: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r#""clientVersion":"([^"]+)""#));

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
    let rest = html.get(at..)?;
    let body = rest.get(rest.find('{')?..)?;
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, c) in body.char_indices() {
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
                return serde_json::from_str(body.get(..=i)?).ok();
            }
        }
    }
    None
}

pub fn extract_config(html: &str) -> (String, String) {
    let key = RE_KEY.captures(html).map(|c| c[1].to_string()).unwrap_or_default();
    let ver = RE_VER.captures(html).or_else(|| RE_VER2.captures(html)).map_or_else(|| "2.20250101.00.00".into(), |c| c[1].to_string());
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
    // The page of a view chosen in the menu calls the same thing differently.
    let lc = [&data["contents"]["liveChatRenderer"], &data["continuationContents"]["liveChatContinuation"]].into_iter().find(|v| v.is_object())?;
    let (c, t) = continuation_of(lc)?;
    Some((c, t, lc["actions"].as_array().cloned().unwrap_or_default()))
}

/// A chat page opens on "Top chat", which leaves out what YouTube takes for spam. This is the
/// token of the menu's second entry, "Live chat", which shows every message. The entries have
/// no other mark than their order: the titles are translated.
fn all_messages_token(html: &str) -> Option<String> {
    let data = extract_json_after(html, "ytInitialData")?;
    let menu = &data["contents"]["liveChatRenderer"]["header"]["liveChatHeaderRenderer"]["viewSelector"]["sortFilterSubMenuRenderer"]["subMenuItems"];
    menu[1]["continuation"]["reloadContinuationData"]["continuation"].as_str().map(String::from)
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
    v.sort_by_key(|t| t["width"].as_u64().unwrap_or(0));
    let pick = v.iter().find(|t| t["width"].as_u64().unwrap_or(0) >= target).or(v.last()).copied().unwrap_or(&Value::Null);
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
            out.push(Badge { set: "member".into(), url: Some(best_thumb(th, 16)), url2x: Some(best_thumb(th, 32)), title: Some(tip.map_or_else(|| t("youtube.member", &[]), String::from)) });
        }
    }
    out
}

/// YouTube ARGB number → translucent CSS colour for super chats.
pub fn argb_to_css(n: &Value) -> Option<String> {
    let n = n.as_u64()? as u32;
    let a = f64::from((n >> 24) & 255) / 255.0;
    Some(format!("rgba({}, {}, {}, {:.2})", (n >> 16) & 255, (n >> 8) & 255, n & 255, (a * 0.75).max(0.35)))
}

pub struct Item {
    pub message: Message,
    pub author_channel_id: String,
}

#[expect(clippy::large_enum_variant, reason = "short-lived, one per poll")]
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
        } else if let Some(m) = parse_item(&a["replaceChatItemAction"]["replacementItem"]) {
            // The text of a message that was held back at first (one shown already is known).
            out.push(Action::Message(m));
        } else if let Some(id) = a["removeChatItemByAuthorAction"]["externalChannelId"].as_str() {
            out.push(Action::RemoveAuthor(id.into()));
        } else if let Some(id) = a["removeChatItemAction"]["targetItemId"].as_str() {
            out.push(Action::Remove(id.into()));
        }
    }
    out
}

/// A gift ("Ann sent Vice City heart"). It has a newer shape than the other items, without a time.
fn parse_gift(r: &Value) -> Item {
    let mut m = Message::new(Platform::Youtube, Kind::EVENT, r["id"].as_str().unwrap_or_default());
    m.display_name = r["authorName"]["content"].as_str().unwrap_or_default().trim().trim_start_matches('@').into();
    m.login = m.display_name.to_lowercase();
    m.avatar = best_thumb(&r["authorAvatar"]["avatarViewModel"]["image"]["sources"], 32);
    m.color = readable_color("", &m.login, 0.7);
    m.system = r["text"]["content"].as_str().unwrap_or_default().into();
    Item { message: m, author_channel_id: String::new() }
}

fn parse_item(item: &Value) -> Option<Item> {
    let (ty, r) = item.as_object()?.iter().next()?;
    if ty == "giftMessageViewModel" {
        return Some(parse_gift(r));
    }
    let kind = match ty.as_str() {
        "liveChatTextMessageRenderer" => Kind::Chat,
        "liveChatPaidMessageRenderer" | "liveChatPaidStickerRenderer" => Kind::Superchat { amount: text_of(&r["purchaseAmountText"]) },
        "liveChatMembershipItemRenderer" | "liveChatSponsorshipsGiftPurchaseAnnouncementRenderer" => Kind::EVENT,
        _ => return None,
    };
    let mut m = Message::new(Platform::Youtube, kind, r["id"].as_str().unwrap_or_default());
    m.display_name = text_of(&r["authorName"]).trim_start_matches('@').to_string();
    m.avatar = best_thumb(&r["authorPhoto"]["thumbnails"], 32);
    m.badges = badges_of(&r["authorBadges"]);
    m.timestamp = r["timestampUsec"].as_str().and_then(|s| s.parse::<i64>().ok()).map_or_else(now_ms, |u| u / 1000);
    match ty.as_str() {
        "liveChatTextMessageRenderer" => {
            m.parts = runs_to_parts(&r["message"]["runs"]);
            m.text = text_of(&r["message"]);
            m.can_reply = true;
        }
        "liveChatPaidMessageRenderer" => {
            m.parts = runs_to_parts(&r["message"]["runs"]);
            m.text = text_of(&r["message"]);
            m.system = format!("Super Chat {}", text_of(&r["purchaseAmountText"]));
            m.highlight_color = argb_to_css(&r["bodyBackgroundColor"]);
        }
        "liveChatPaidStickerRenderer" => {
            m.system = format!("Super Sticker {}", text_of(&r["purchaseAmountText"]));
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
    seen: Mutex<Seen>,
}

/// What was read last, to catch up after a short interruption without showing anything twice.
#[derive(Default)]
struct Seen {
    video: String,
    /// When (ms).
    at: i64,
    /// The newest messages, also those that were too old to show.
    ids: VecDeque<String>,
    /// Channel id → login, since a ban names only the channel.
    authors: HashMap<String, String>,
}

impl Seen {
    /// The messages of a chat page that belong in the overlay: all new ones when `video` was
    /// read a moment ago, or else the last few.
    fn first(&mut self, video: &str, page: Vec<Action>) -> Vec<Action> {
        let catch_up = self.video == video && now_ms() - self.at < CATCH_UP_MS;
        if !catch_up {
            *self = Seen { video: video.into(), ..Seen::default() };
        }
        let skip = if catch_up { 0 } else { page.len().saturating_sub(FIRST_MESSAGES) };
        self.new_ones(page).into_iter().skip(skip).collect()
    }

    fn remember_authors(&mut self, actions: &[Action]) {
        for a in actions {
            let Action::Message(i) = a else { continue };
            if !i.author_channel_id.is_empty() {
                if self.authors.len() > 5000 {
                    self.authors.clear();
                }
                self.authors.insert(i.author_channel_id.clone(), i.message.login.clone());
            }
        }
    }

    /// Leaves out messages that were here before.
    fn new_ones(&mut self, actions: Vec<Action>) -> Vec<Action> {
        self.at = now_ms();
        self.remember_authors(&actions);
        let new = actions.into_iter().filter(|a| match a {
            Action::Message(i) if !i.message.id.is_empty() && self.ids.contains(&i.message.id) => false,
            Action::Message(i) => {
                self.ids.push_back(i.message.id.clone());
                true
            }
            _ => true,
        });
        let new = new.collect();
        let extra = self.ids.len().saturating_sub(500); // a page has fewer than 100
        self.ids.drain(..extra);
        new
    }
}

/// Reading again within this time shows everything the chat page still has; later, or on another
/// stream, only its last `FIRST_MESSAGES`.
const CATCH_UP_MS: i64 = 5 * 60_000;
const FIRST_MESSAGES: usize = 10;
/// How often to try "Live chat" again while only "Top chat" could be loaded.
const VIEW_RETRY: Duration = Duration::from_secs(60);

pub(super) async fn page(url: &str) -> Result<String, String> {
    let res = client().get(url).header("Accept-Language", crate::i18n::lang().accept_language()).send().await.map_err(crate::http::describe)?;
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

type Start = (String, u64, Vec<Value>);

/// The view behind a menu entry's token, loaded the way the menu does it. `Ok(None)` when the
/// page has no chat in it.
async fn view(token: &str) -> Result<Option<Start>, String> {
    page(&format!("https://www.youtube.com/live_chat?is_popout=1&continuation={token}")).await.map(|p| initial_from_live_chat(&p))
}

/// Opens "Live chat" for a page that shows "Top chat". Without it, "Top chat" is still better
/// than no chat; the token comes back when another try can help.
pub(super) async fn all_messages(html: &str) -> Result<Start, Option<String>> {
    let Some(token) = all_messages_token(html) else {
        log::warn!("YouTube: no \"Live chat\" in the menu, reading \"Top chat\"");
        return Err(None);
    };
    match view(&token).await {
        Ok(Some(start)) => Ok(start),
        Ok(None) => {
            log::warn!("YouTube: \"Live chat\" came without a chat, reading \"Top chat\" for now");
            Err(Some(token))
        }
        Err(e) => {
            log::warn!("YouTube: \"Live chat\": {e}; reading \"Top chat\" for now");
            Err(Some(token))
        }
    }
}

/// The live chat of a running stream, as its popout page starts it.
pub struct Info {
    video: String,
    key: String,
    version: String,
    continuation: String,
    actions: Vec<Value>,
    /// The token of "Live chat" while it could not be loaded: `continuation` is "Top chat" then.
    all_messages: Option<String>,
}

/// While a chat is read, the video it belongs to (for replies and the viewer count).
struct Reading;

impl Reading {
    fn start(info: &Info) -> Reading {
        set_current_video(Some(info.video.clone()));
        info.version.clone_into(&mut CLIENT_VERSION.lock());
        Reading
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        set_current_video(None);
    }
}

impl Chat for YouTube {
    const PLATFORM: Platform = Platform::Youtube;
    const NAME: &'static str = "YouTube";
    /// Offline channels are checked again every minute.
    const RETRY: Duration = Duration::from_secs(60);
    const ERROR_TEXT: &'static str = "youtube.retry";
    type Info = Info;

    fn target(&self, ctx: &Ctx) -> Option<Target> {
        *self.seen.lock() = Seen::default(); // the overlay was cleared: show the last messages again
        let channel = ctx.read(|s| s.channel(Self::PLATFORM).to_string());
        (!channel.is_empty()).then(|| Target::same(channel))
    }

    async fn lookup(&self, source: &str) -> Result<Info, String> {
        let video = detect(source).await?;
        let html = page(&format!("https://www.youtube.com/live_chat?is_popout=1&v={video}")).await?;
        let (key, version) = extract_config(&html);
        let top = initial_from_live_chat(&html).ok_or_else(|| t("youtube.chatDisabled", &[]))?;
        let ((continuation, _, actions), all_messages) = match all_messages(&html).await {
            Ok(start) => (start, None),
            Err(token) => (top, token),
        };
        Ok(Info { video, key, version, continuation, actions, all_messages })
    }

    async fn session(&self, ctx: &Ctx, target: &Target, info: &Info, connected: &mut bool) -> Session {
        let _reading = Reading::start(info);
        report_connected(ctx, Platform::Youtube, "YouTube", &target.label, connected);
        let first = parse_actions(&info.actions);
        let first = self.seen.lock().first(&info.video, first);
        self.apply(ctx, first);
        let mut all_messages = info.all_messages.clone();
        let mut next_view = Instant::now() + VIEW_RETRY;
        let key = if info.key.is_empty() { String::new() } else { format!("&key={}", info.key) };
        let url = format!("https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?prettyPrint=false{key}");
        let mut continuation = info.continuation.clone();
        let mut wake = crate::power::subscribe();
        let mut delay = Duration::from_secs(1);
        let mut failures = 0u32;
        loop {
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                // After sleep the continuation token is usually stale: start over.
                Ok(()) = wake.recv() => return Err(End::Now),
            }
            let body = json!({ "context": { "client": { "clientName": "WEB", "clientVersion": info.version, "hl": crate::i18n::lang() } }, "continuation": continuation });
            let j = match poll(&url, &body).await {
                Ok(j) => j,
                Err(e) => {
                    log::warn!("YouTube: {e}");
                    failures += 1;
                    if failures >= 6 {
                        return Err(End::Failed(t("youtube.lost", &[])));
                    }
                    delay = Duration::from_secs(5);
                    continue;
                }
            };
            failures = 0;
            let live = &j["continuationContents"]["liveChatContinuation"];
            let Some((next, timeout)) = continuation_of(live) else {
                ctx.system(Platform::Youtube, t("youtube.ended", &[]));
                return Err(End::Lost);
            };
            let new = self.seen.lock().new_ones(parse_actions(live["actions"].as_array().map_or(&[][..], Vec::as_slice)));
            self.apply(ctx, new);
            continuation = next;
            if let Some(token) = all_messages.take_if(|_| Instant::now() >= next_view) {
                next_view = Instant::now() + VIEW_RETRY;
                match view(&token).await {
                    Ok(Some((all, _, actions))) => {
                        let mut new = self.seen.lock().new_ones(parse_actions(&actions));
                        new.drain(..new.len().saturating_sub(FIRST_MESSAGES));
                        self.apply(ctx, new);
                        continuation = all;
                    }
                    Ok(None) | Err(_) => all_messages = Some(token),
                }
            }
            delay = Duration::from_millis(timeout.clamp(1000, 8000));
        }
    }
}

async fn poll(url: &str, body: &Value) -> Result<Value, String> {
    let r = client().post(url).json(body).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("live chat request failed ({})", r.status().as_u16()));
    }
    r.json().await.map_err(|e| e.to_string())
}

impl YouTube {
    fn apply(&self, ctx: &Ctx, items: Vec<Action>) {
        let hide = ctx.read(|s| s.general.hide_badges);
        for it in items {
            match it {
                Action::Remove(id) => ctx.emit(Ev::Remove(Removal::Ids { platform: Platform::Youtube, ids: vec![id] })),
                Action::RemoveAuthor(ch) => {
                    if let Some(login) = self.seen.lock().authors.get(&ch).cloned() {
                        ctx.emit(Ev::Remove(Removal::User { platform: Platform::Youtube, login }));
                    }
                }
                Action::Message(Item { mut message, .. }) => {
                    if hide {
                        message.badges.clear();
                    }
                    ctx.msg(message);
                }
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
    fn finds_the_view_with_all_messages() {
        let entry = |title: &str, token: &str| json!({ "title": title, "continuation": { "reloadContinuationData": { "continuation": token } } });
        let page = |items: &Value| {
            let header = json!({ "liveChatHeaderRenderer": { "viewSelector": { "sortFilterSubMenuRenderer": { "subMenuItems": items } } } });
            format!("window[\"ytInitialData\"] = {};", json!({ "contents": { "liveChatRenderer": { "header": header } } }))
        };
        let both = page(&json!([entry("Top-Chat", "TOP"), entry("Livechat", "ALL")]));
        assert_eq!(all_messages_token(&both).as_deref(), Some("ALL"));
        assert_eq!(all_messages_token(&page(&json!([entry("Top-Chat", "TOP")]))), None);
        assert_eq!(all_messages_token("no data here"), None);
        let chosen = json!({ "continuationContents": { "liveChatContinuation": { "continuations": [{ "timedContinuationData": { "continuation": "C2", "timeoutMs": 900 } }], "actions": [1, 2] } } });
        let (token, timeout, actions) = initial_from_live_chat(&format!("window[\"ytInitialData\"] = {chosen};")).unwrap();
        assert_eq!((token.as_str(), timeout, actions.len()), ("C2", 900, 2));
    }

    #[test]
    fn catches_up_without_repeating() {
        let page = |ids: std::ops::Range<u32>| -> Vec<Action> {
            let items: Vec<Value> = ids.map(|i| json!({ "addChatItemAction": { "item": { "liveChatTextMessageRenderer": { "id": i.to_string() } } } })).collect();
            parse_actions(&items)
        };
        let ids = |a: Vec<Action>| -> Vec<String> { a.into_iter().filter_map(|a| if let Action::Message(i) = a { Some(i.message.id) } else { None }).collect() };
        let mut seen = Seen::default();
        assert_eq!(ids(seen.first("v", page(0..40))), (30..40).map(|i| i.to_string()).collect::<Vec<_>>());
        assert_eq!(ids(seen.new_ones(page(39..42))), ["40", "41"]);
        // Reconnected: what came meanwhile, not what the first connect left out.
        assert_eq!(ids(seen.first("v", page(10..60))), (42..60).map(|i| i.to_string()).collect::<Vec<_>>());
        // Too long ago, or another stream: only the last few.
        seen.at -= CATCH_UP_MS + 1;
        assert_eq!(ids(seen.first("v", page(50..90))).len(), FIRST_MESSAGES);
        assert_eq!(ids(seen.first("w", page(0..40))).len(), FIRST_MESSAGES);
    }

    #[test]
    fn bans_after_a_reconnect_and_restarts() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let ctx = Ctx { tx, settings: std::sync::Arc::new(parking_lot::RwLock::new(crate::settings::Settings::default())) };
        let page = || parse_actions(&[json!({ "addChatItemAction": { "item": { "liveChatTextMessageRenderer": { "id": "1", "authorName": { "simpleText": "Spam" }, "authorExternalChannelId": "UC1" } } } })]);
        let yt = YouTube::default();
        assert_eq!(yt.seen.lock().first("v", page()).len(), 1);
        // The message is known after a reconnect, and so is who wrote it.
        assert_eq!(yt.seen.lock().first("v", page()).len(), 0);
        yt.apply(&ctx, parse_actions(&[json!({ "removeChatItemByAuthorAction": { "externalChannelId": "UC1" } })]));
        assert!(matches!(rx.try_recv(), Ok(Ev::Remove(Removal::User { login, .. })) if login == "spam"));
        // A restart cleared the overlay.
        yt.target(&ctx);
        assert_eq!(yt.seen.lock().first("v", page()).len(), 1);
    }

    #[test]
    fn parses_items() {
        let actions = serde_json::json!([
            { "addChatItemAction": { "item": { "liveChatTextMessageRenderer": {
                "id": "y1", "authorName": { "simpleText": "@Ann" }, "timestampUsec": "1700000000000000",
                "authorBadges": [{ "liveChatAuthorBadgeRenderer": { "icon": { "iconType": "MODERATOR" }, "tooltip": "Moderator" } }],
                "message": { "runs": [{ "text": "hi " }, { "emoji": { "emojiId": "😀" } }, { "emoji": { "isCustomEmoji": true, "shortcuts": [":yt:"], "image": { "thumbnails": [{ "url": "u24", "width": 24 }, { "url": "u48", "width": 48 }] } } }] }
            } } } },
            { "addChatItemAction": { "item": { "liveChatPaidMessageRenderer": { "id": "y2", "authorName": { "simpleText": "Bob" }, "purchaseAmountText": { "simpleText": "5 €" }, "bodyBackgroundColor": 4_280_191_205_u64 } } } },
            { "markChatItemAsDeletedAction": { "targetItemId": "y1" } },
            { "addChatItemAction": { "item": { "giftMessageViewModel": {
                "id": "y3", "authorName": { "content": "@Cat " }, "text": { "content": "sent Vice City heart" },
                "authorAvatar": { "avatarViewModel": { "image": { "sources": [{ "url": "a32", "width": 32 }] } } }
            } } } }
        ]);
        let out = parse_actions(actions.as_array().unwrap());
        assert_eq!(out.len(), 4);
        let Action::Message(Item { message: m, .. }) = &out[0] else { panic!() };
        assert_eq!(m.display_name, "Ann");
        assert_eq!(m.color, "#5E84F1");
        assert_eq!(m.timestamp, 1_700_000_000_000);
        assert_eq!(m.parts.len(), 2);
        assert!(matches!(&m.parts[0], Part::Text { text } if text == "hi 😀"));
        assert!(matches!(&m.parts[1], Part::Emote { url, .. } if url == "u24"));
        let Action::Message(Item { message: s, .. }) = &out[1] else { panic!() };
        assert!(matches!(s.kind, Kind::Superchat { .. }));
        assert_eq!(s.system, "Super Chat 5 €");
        assert_eq!(s.highlight_color.as_deref(), Some("rgba(30, 136, 229, 0.75)"));
        assert!(matches!(&out[2], Action::Remove(id) if id == "y1"));
        let Action::Message(Item { message: g, .. }) = &out[3] else { panic!() };
        assert_eq!((g.id.as_str(), g.display_name.as_str(), g.system.as_str(), g.avatar.as_str()), ("y3", "Cat", "sent Vice City heart", "a32"));
        assert_eq!(g.kind, Kind::EVENT);
    }
}
