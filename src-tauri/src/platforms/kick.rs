//! Kick chat (read-only, anonymous) through Kick's public Pusher websocket.

use crate::http::client;
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::model::{now_ms, unique_id, Badge, Kind, Message, Platform, Removal, ReplyInfo};
use crate::text::{readable, strip_kick_emotes, tokenize_kick};
use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;

/// Kick's public Pusher app keys, the one in use first. Kick switched off 32cbd69e4b950bf97679 in
/// late 2026 ("App key … not in this cluster"); when a key is refused, the next one is tried.
const PUSHER_KEYS: [&str; 2] = ["34bf7a0ff419a2a775b9", "32cbd69e4b950bf97679"];
static PUSHER_KEY: AtomicUsize = AtomicUsize::new(0);

fn pusher_url() -> String {
    let key = PUSHER_KEYS[PUSHER_KEY.load(Ordering::Relaxed) % PUSHER_KEYS.len()];
    format!("wss://ws-us2.pusher.com/app/{key}?protocol=7&client=js&version=8.4.0&flash=false")
}

/// Pusher's answer to an app key it does not know (any more).
const PUSHER_UNKNOWN_KEY: u64 = 4001;

/// Fallback for JSON behind Cloudflare: load the URL in a hidden browser window.
pub type BrowserJson = Arc<dyn Fn(String) -> BoxFuture<'static, Result<Value, String>> + Send + Sync>;

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub chatroom_id: u64,
    pub channel_id: u64,
    /// (months, image url), most months first
    pub sub_badges: Vec<(u64, String)>,
}

pub fn parse_channel(j: &Value) -> Result<Info, String> {
    let chatroom_id = j["chatroom"]["id"].as_u64().ok_or_else(|| t("kick.noChatId", &[]))?;
    let mut sub_badges: Vec<(u64, String)> =
        j["subscriber_badges"].as_array().into_iter().flatten().filter_map(|b| Some((b["months"].as_u64().unwrap_or(0), b["badge_image"]["src"].as_str()?.to_string()))).collect();
    sub_badges.sort_by_key(|b| std::cmp::Reverse(b.0));
    Ok(Info { chatroom_id, channel_id: j["id"].as_u64().unwrap_or(0), sub_badges })
}

fn badge_set(t: &str) -> Option<&'static str> {
    Some(match t {
        "broadcaster" => "broadcaster",
        "moderator" => "moderator",
        "vip" | "og" => "vip",
        "subscriber" | "founder" => "subscriber",
        "staff" => "staff",
        "verified" => "partner",
        _ => return None,
    })
}

pub fn badges(identity: &Value, info: &Info) -> Vec<Badge> {
    let mut out = vec![];
    for b in identity["badges"].as_array().into_iter().flatten() {
        let t = b["type"].as_str().unwrap_or_default();
        let title = b["text"].as_str().unwrap_or(t);
        if t == "subscriber" && !info.sub_badges.is_empty() {
            let months = b["count"].as_u64().unwrap_or(1);
            let (_, url) = info.sub_badges.iter().find(|(m, _)| months >= *m).unwrap_or(info.sub_badges.last().unwrap());
            out.push(Badge { set: "subscriber".into(), url: Some(url.clone()), url2x: None, title: Some(title.into()) });
        } else if let Some(set) = badge_set(t) {
            out.push(Badge::text_only(set, title));
        }
    }
    out
}

pub fn render(d: &Value, info: &Info, hide_badges: bool) -> Message {
    let sender = &d["sender"];
    let login = sender["slug"].as_str().or_else(|| sender["username"].as_str()).unwrap_or_default().to_lowercase();
    let content = d["content"].as_str().unwrap_or_default();
    let mut m = Message::new(Platform::Kick, Kind::Chat, d["id"].as_str().unwrap_or_default());
    m.display_name = sender["username"].as_str().map(String::from).unwrap_or_else(|| login.clone());
    m.color = readable(sender["identity"]["color"].as_str().unwrap_or_default(), &login);
    m.badges = if hide_badges { vec![] } else { badges(&sender["identity"], info) };
    m.parts = tokenize_kick(content);
    m.text = content.into();
    m.timestamp = d["created_at"].as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|t| t.timestamp_millis()).unwrap_or_else(now_ms);
    let orig = &d["metadata"]["original_sender"];
    if d["type"] == "reply" && orig.is_object() {
        let name = orig["username"].as_str().unwrap_or_default();
        m.reply = Some(ReplyInfo {
            parent_id: d["metadata"]["original_message"]["id"].as_str().unwrap_or_default().into(),
            parent_login: name.to_lowercase(),
            parent_display_name: name.into(),
            parent_body: strip_kick_emotes(d["metadata"]["original_message"]["content"].as_str().unwrap_or_default()),
        });
    }
    m.login = login;
    m
}

fn event(login: &str, text: String) -> Message {
    let mut m = Message::new(Platform::Kick, Kind::Event, unique_id("kick-ev"));
    m.login = login.to_lowercase();
    m.display_name = login.into();
    m.system = text;
    m
}

/// One Pusher frame → what to show. `None` for frames that need no UI action.
pub fn handle_event(event_name: &str, data: &Value, info: &Info, hide_badges: bool) -> Option<Ev> {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Some(match event_name {
        "App\\Events\\ChatMessageEvent" => Ev::Msg(render(data, info, hide_badges)),
        "App\\Events\\MessageDeletedEvent" => Ev::Remove(Removal { platform: Some(Platform::Kick), ids: Some(vec![data["message"]["id"].as_str()?.into()]), ..Default::default() }),
        // Messages are keyed by the slug ("some-one"), which differs from the lower-cased
        // username ("some_one") for names with an underscore.
        "App\\Events\\UserBannedEvent" => {
            let user = &data["user"];
            let login = user["slug"].as_str().or_else(|| user["username"].as_str())?.to_lowercase();
            Ev::Remove(Removal { platform: Some(Platform::Kick), login: Some(login), ..Default::default() })
        }
        "App\\Events\\ChatroomClearEvent" => Ev::Remove(Removal { platform: Some(Platform::Kick), all: true, ..Default::default() }),
        "App\\Events\\SubscriptionEvent" => {
            let u = s(&data["username"]);
            let months = data["months"].as_u64().unwrap_or(1);
            let text = if months > 1 { t("kick.subscribedMonths", &[("user", &u), ("months", &months.to_string())]) } else { t("kick.subscribed", &[("user", &u)]) };
            Ev::Msg(event(&u, text))
        }
        "App\\Events\\GiftedSubscriptionsEvent" => {
            let g = s(&data["gifter_username"]);
            let n = data["gifted_usernames"].as_array().map(Vec::len).filter(|n| *n > 0).unwrap_or(1);
            let who = if g.is_empty() { t("kick.someone", &[]) } else { g.clone() };
            let text = if n > 1 { t("kick.giftedN", &[("user", &who), ("n", &n.to_string())]) } else { t("kick.gifted1", &[("user", &who)]) };
            Ev::Msg(event(&g, text))
        }
        "App\\Events\\StreamHostEvent" => {
            let h = s(&data["host_username"]);
            Ev::Msg(event(&h, t("kick.host", &[("user", &h), ("viewers", &data["number_viewers"].as_u64().unwrap_or(0).to_string())])))
        }
        _ => return None,
    })
}

#[derive(Default)]
pub struct Kick {
    task: Mutex<Option<JoinHandle<()>>>,
    pub browser_json: Mutex<Option<BrowserJson>>,
}

impl Kick {
    pub fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
    }

    pub fn start(self: &Arc<Self>, ctx: Ctx) {
        self.stop();
        let channel = ctx.settings().kick.channel;
        if channel.is_empty() {
            ctx.status(Platform::Kick, "off", "", "");
            return;
        }
        let fallback = self.browser_json.lock().unwrap().clone();
        let t = tokio::spawn(async move {
            let mut retries = 0u32;
            let mut wake = crate::power::subscribe();
            let mut info: Option<Info> = None;
            // The last lookup problem shown in the overlay, so it appears once and not on every retry.
            let mut shown = String::new();
            loop {
                if shown.is_empty() {
                    ctx.status(Platform::Kick, "connecting", "", channel.clone());
                }
                if info.is_none() {
                    match lookup(&channel, fallback.as_ref()).await {
                        Ok(i) => {
                            info = Some(i);
                            shown.clear();
                        }
                        Err(e) => {
                            ctx.status(Platform::Kick, "error", e.clone(), channel.clone());
                            if shown != e {
                                ctx.system(Platform::Kick, t("kick.error", &[("error", &e)]));
                                shown = e;
                            }
                        }
                    }
                }
                if let Some(i) = &info {
                    if session(&ctx, &channel, i, &mut retries, &mut wake).await {
                        retries = 0;
                        continue; // woke from sleep: reconnect right away
                    }
                    ctx.status(Platform::Kick, "disconnected", "", channel.clone());
                }
                let delay = Duration::from_millis((2000u64 << retries.min(5)).min(60_000));
                retries += 1;
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    Ok(()) = wake.recv() => retries = 0,
                }
            }
        });
        *self.task.lock().unwrap() = Some(t);
    }
}

pub async fn lookup(slug: &str, fallback: Option<&BrowserJson>) -> Result<Info, String> {
    // Kick writes a username's "_" as "-" in the channel address ("snake_tech" is kick.com/snake-tech).
    let dashed = slug.replace('_', "-");
    let mut tries = vec![slug];
    if dashed != slug {
        tries.push(&dashed);
    }
    for (i, s) in tries.iter().enumerate() {
        let url = format!("https://kick.com/api/v2/channels/{}", url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>());
        let res = client().get(&url).header("Accept", "application/json").send().await.map_err(crate::http::describe)?;
        let status = res.status().as_u16();
        let j = match status {
            404 if i + 1 < tries.len() => continue,
            404 => return Err(t("kick.notFound", &[("channel", slug)])),
            200..=299 => res.json::<Value>().await.map_err(|e| e.to_string())?,
            403 | 429 if fallback.is_some() => (fallback.unwrap())(url).await?,
            _ => return Err(t("kick.loadFailed", &[("status", &status.to_string())])),
        };
        return parse_channel(&j);
    }
    Err(t("kick.notFound", &[("channel", slug)]))
}

/// Runs one socket. Returns true when it ended because the PC woke up.
async fn session(ctx: &Ctx, channel: &str, info: &Info, retries: &mut u32, wake: &mut tokio::sync::broadcast::Receiver<()>) -> bool {
    let ws = match crate::http::ws_connect(&pusher_url()).await {
        Ok(ws) => ws,
        Err(e) => {
            log::warn!("Kick: {e}");
            return false;
        }
    };
    let (mut write, mut read) = ws.split();
    let mut connected = false;
    // Pusher's activity timeout is 120 s; it pings us, and we ping when it's quiet.
    let mut ping = tokio::time::interval(Duration::from_secs(60));
    ping.tick().await;
    let mut ping_open = false;
    loop {
        let frame = tokio::select! {
            f = read.next() => f,
            _ = ping.tick() => {
                if ping_open { return false; }
                ping_open = true;
                let _ = write.send(WsMessage::Text(json!({ "event": "pusher:ping", "data": {} }).to_string().into())).await;
                continue;
            }
            Ok(()) = wake.recv() => return true,
        };
        let text = match frame {
            Some(Ok(WsMessage::Text(t))) => t,
            Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return false,
            _ => continue,
        };
        ping_open = false;
        let Ok(msg) = serde_json::from_str::<Value>(text.as_str()) else { continue };
        let name = msg["event"].as_str().unwrap_or_default();
        let data = match &msg["data"] {
            Value::String(s) => serde_json::from_str(s).unwrap_or(Value::String(s.clone())),
            v => v.clone(),
        };
        match name {
            "pusher:connection_established" => {
                for ch in [format!("chatrooms.{}.v2", info.chatroom_id), format!("channel.{}", info.channel_id)] {
                    let sub = json!({ "event": "pusher:subscribe", "data": { "auth": "", "channel": ch } });
                    let _ = write.send(WsMessage::Text(sub.to_string().into())).await;
                }
            }
            "pusher_internal:subscription_succeeded" => {
                if !connected {
                    connected = true;
                    *retries = 0;
                    ctx.status(Platform::Kick, "connected", "", channel);
                    ctx.system(Platform::Kick, t("kick.connected", &[("channel", channel)]));
                }
            }
            "pusher:ping" => {
                let _ = write.send(WsMessage::Text(json!({ "event": "pusher:pong", "data": {} }).to_string().into())).await;
            }
            "pusher:pong" => {}
            "pusher:error" => {
                log::warn!("Kick: {}", data["message"]);
                if data["code"].as_u64() == Some(PUSHER_UNKNOWN_KEY) {
                    PUSHER_KEY.fetch_add(1, Ordering::Relaxed);
                    return false; // reconnect with the next key
                }
            }
            _ => {
                let hide = ctx.read(|s| s.kick.hide_badges);
                if let Some(ev) = handle_event(name, &data, info, hide) {
                    ctx.emit(ev);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_channel_and_messages() {
        let info = parse_channel(&json!({ "id": 7, "chatroom": { "id": 42 }, "subscriber_badges": [{ "months": 1, "badge_image": { "src": "b1" } }, { "months": 6, "badge_image": { "src": "b6" } }] })).unwrap();
        assert_eq!((info.chatroom_id, info.channel_id), (42, 7));
        assert_eq!(info.sub_badges[0], (6, "b6".into()));
        assert!(parse_channel(&json!({})).is_err());

        let d = json!({
            "id": "k1", "content": "hi [emote:37226:KEKW]", "type": "reply", "created_at": "2024-01-01T00:00:00+00:00",
            "sender": { "slug": "ann", "username": "Ann", "identity": { "color": "#FF0000", "badges": [{ "type": "subscriber", "count": 8, "text": "Sub" }, { "type": "og", "text": "OG" }] } },
            "metadata": { "original_sender": { "username": "Bob" }, "original_message": { "id": "k0", "content": "yo [emote:1:Hey]" } }
        });
        let Some(Ev::Msg(m)) = handle_event("App\\Events\\ChatMessageEvent", &d, &info, false) else { panic!() };
        assert_eq!(m.login, "ann");
        assert_eq!(m.timestamp, 1704067200000);
        assert_eq!(m.badges[0].url.as_deref(), Some("b6"));
        assert_eq!(m.badges[1].set, "vip");
        assert_eq!(m.reply.as_ref().unwrap().parent_body, "yo Hey");
        assert_eq!(m.parts.len(), 2);

        let Some(Ev::Msg(g)) = handle_event("App\\Events\\GiftedSubscriptionsEvent", &json!({ "gifter_username": "Zed", "gifted_usernames": ["a", "b"] }), &info, false) else { panic!() };
        assert_eq!(g.system, "Zed gifted 2 subs");
        assert!(matches!(handle_event("App\\Events\\ChatroomClearEvent", &json!({}), &info, false), Some(Ev::Remove(r)) if r.all));
        // A ban removes the user's messages: they are stored under the slug, not the username.
        let ban = json!({ "user": { "username": "Some_One", "slug": "some-one" } });
        assert!(matches!(handle_event("App\\Events\\UserBannedEvent", &ban, &info, false), Some(Ev::Remove(r)) if r.login.as_deref() == Some("some-one")));
        let ban = json!({ "user": { "username": "Ann" } });
        assert!(matches!(handle_event("App\\Events\\UserBannedEvent", &ban, &info, false), Some(Ev::Remove(r)) if r.login.as_deref() == Some("ann")));
        assert!(handle_event("App\\Events\\Other", &json!({}), &info, false).is_none());
    }
}
