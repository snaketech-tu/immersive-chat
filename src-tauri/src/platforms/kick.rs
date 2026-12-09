//! Kick chat (read-only, anonymous) through Kick's public Pusher websocket.

use crate::http::client;
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use super::{report_connected, End, Session, Source, Target};
use crate::model::{now_ms, unique_id, Badge, Kind, Message, Platform, Removal, ReplyInfo};
use crate::text::{readable, strip_kick_emotes, tokenize_kick};
use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use parking_lot::Mutex;
use std::time::Duration;
use crate::ws::{Data, Socket};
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
        let months = b["count"].as_u64().unwrap_or(1);
        let sub = info.sub_badges.iter().find(|(m, _)| months >= *m).or(info.sub_badges.last()).filter(|_| t == "subscriber");
        if let Some((_, url)) = sub {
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
    m.display_name = sender["username"].as_str().map_or_else(|| login.clone(), String::from);
    m.color = readable(sender["identity"]["color"].as_str().unwrap_or_default(), &login);
    m.badges = if hide_badges { vec![] } else { badges(&sender["identity"], info) };
    m.parts = tokenize_kick(content);
    m.text = content.into();
    m.timestamp = d["created_at"].as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map_or_else(now_ms, |t| t.timestamp_millis());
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
    let mut m = Message::new(Platform::Kick, Kind::EVENT, unique_id("kick-ev"));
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
        "App\\Events\\MessageDeletedEvent" => Ev::Remove(Removal::Ids { platform: Platform::Kick, ids: vec![data["message"]["id"].as_str()?.into()] }),
        // Messages are keyed by the slug ("some-one"), which differs from the lower-cased
        // username ("some_one") for names with an underscore.
        "App\\Events\\UserBannedEvent" => {
            let user = &data["user"];
            let login = user["slug"].as_str().or_else(|| user["username"].as_str())?.to_lowercase();
            Ev::Remove(Removal::User { platform: Platform::Kick, login })
        }
        "App\\Events\\ChatroomClearEvent" => Ev::Remove(Removal::All { platform: Platform::Kick }),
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
    pub browser_json: Mutex<Option<BrowserJson>>,
}

impl Source for Kick {
    const PLATFORM: Platform = Platform::Kick;
    const NAME: &'static str = "Kick";
    type Info = Info;

    async fn lookup(&self, channel: &str) -> Result<Info, String> {
        let fallback = self.browser_json.lock().clone();
        lookup(channel, fallback.as_ref()).await
    }

    async fn session(&self, ctx: &Ctx, target: &Target, info: &Info, connected: &mut bool) -> Session {
        let mut ws = Socket::open("Kick", &pusher_url(), &[]).await?;
        // Pusher's activity timeout is 120 s; it pings us, and we ping every minute.
        ws.keepalive(Duration::from_secs(60), pusher("pusher:ping", &json!({})), 1);
        loop {
            let Data::Text(text) = ws.next().await? else { continue };
            let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
            let name = msg["event"].as_str().unwrap_or_default();
            let data = match &msg["data"] {
                Value::String(s) => serde_json::from_str(s).unwrap_or(Value::String(s.clone())),
                v => v.clone(),
            };
            match name {
                "pusher:connection_established" => {
                    for ch in [format!("chatrooms.{}.v2", info.chatroom_id), format!("channel.{}", info.channel_id)] {
                        ws.send(pusher("pusher:subscribe", &json!({ "auth": "", "channel": ch }))).await?;
                    }
                }
                "pusher_internal:subscription_succeeded" => report_connected(ctx, Platform::Kick, "Kick", &target.label, connected),
                "pusher:ping" => ws.send(pusher("pusher:pong", &json!({}))).await?,
                "pusher:error" => {
                    log::warn!("Kick: {}", data["message"]);
                    if data["code"].as_u64() == Some(PUSHER_UNKNOWN_KEY) {
                        PUSHER_KEY.fetch_add(1, Ordering::Relaxed);
                        return Err(End::Lost); // reconnect with the next key
                    }
                }
                _ => {
                    if let Some(ev) = handle_event(name, &data, info, ctx.read(|s| s.general.hide_badges)) {
                        ctx.emit(ev);
                    }
                }
            }
        }
    }
}

fn pusher(event: &str, data: &Value) -> WsMessage {
    WsMessage::Text(json!({ "event": event, "data": data }).to_string().into())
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
        let j = match (status, fallback) {
            (404, _) if i + 1 < tries.len() => continue,
            (404, _) => return Err(t("kick.notFound", &[("channel", slug)])),
            (200..=299, _) => res.json::<Value>().await.map_err(|e| e.to_string())?,
            (403 | 429, Some(f)) => f(url).await?,
            _ => return Err(t("kick.loadFailed", &[("status", &status.to_string())])),
        };
        return parse_channel(&j);
    }
    Err(t("kick.notFound", &[("channel", slug)]))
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
        assert_eq!(m.timestamp, 1_704_067_200_000);
        assert_eq!(m.badges[0].url.as_deref(), Some("b6"));
        assert_eq!(m.badges[1].set, "vip");
        assert_eq!(m.reply.as_ref().unwrap().parent_body, "yo Hey");
        assert_eq!(m.parts.len(), 2);

        let Some(Ev::Msg(g)) = handle_event("App\\Events\\GiftedSubscriptionsEvent", &json!({ "gifter_username": "Zed", "gifted_usernames": ["a", "b"] }), &info, false) else { panic!() };
        assert_eq!(g.system, "Zed gifted 2 subs");
        assert!(matches!(handle_event("App\\Events\\ChatroomClearEvent", &json!({}), &info, false), Some(Ev::Remove(Removal::All { .. }))));
        // A ban removes the user's messages: they are stored under the slug, not the username.
        let ban = json!({ "user": { "username": "Some_One", "slug": "some-one" } });
        assert!(matches!(handle_event("App\\Events\\UserBannedEvent", &ban, &info, false), Some(Ev::Remove(Removal::User { login, .. })) if login == "some-one"));
        let ban = json!({ "user": { "username": "Ann" } });
        assert!(matches!(handle_event("App\\Events\\UserBannedEvent", &ban, &info, false), Some(Ev::Remove(Removal::User { login, .. })) if login == "ann"));
        assert!(handle_event("App\\Events\\Other", &json!({}), &info, false).is_none());
    }
}
