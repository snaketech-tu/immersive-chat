//! CHZZK chat (Naver, Korea; read-only, anonymous) through the chat websocket that the
//! CHZZK website uses. Not an official API, so a site change may need an update here.

use super::{fetch_json, report_connected, End, Source};
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::model::{now_ms, Badge, Kind, Message, Platform, Removal};
use crate::text::{readable, tokenize_by};
use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio_tungstenite::tungstenite::Message as WsMessage;

pub struct Chzzk;

#[derive(Clone, Debug)]
pub struct Info {
    pub chat_channel_id: String,
    pub token: String,
}

const API: &str = "https://api.chzzk.naver.com";

/// The chat of a channel: its `chatChannelId` from the live status. Offline channels may
/// have none.
pub fn parse_status(j: &Value) -> Result<String, String> {
    let c = &j["content"];
    if c.is_null() {
        return Err(t("source.notFound", &[]));
    }
    c["chatChannelId"].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| t("source.notLive", &[]))
}

async fn chat_channel(channel: &str) -> Result<String, String> {
    let url = format!("{API}/polling/v2/channels/{channel}/live-status");
    let res = crate::http::client().get(&url).header("Accept", "application/json").send().await.map_err(crate::http::describe)?;
    let status = res.status();
    let j: Value = res.json().await.unwrap_or(Value::Null);
    status_error(status.as_u16(), &j).map_or_else(|| parse_status(&j), Err)
}

/// A refused live status as a sentence. Streams the streamer limited to Korea answer 500
/// with code 9004 outside Korea.
pub fn status_error(status: u16, j: &Value) -> Option<String> {
    if j["code"].as_i64() == Some(9004) {
        return Some(t("source.krOnly", &[]));
    }
    (!(200..300).contains(&status)).then(|| t("source.http", &[("platform", "CHZZK"), ("status", &status.to_string())]))
}

/// The chat server: CHZZK spreads chats over kr-ss1 … kr-ss9 by the chat ID.
pub fn server(chat_channel_id: &str) -> String {
    let n = chat_channel_id.chars().map(|c| c as u32).sum::<u32>() % 9 + 1;
    format!("wss://kr-ss{n}.chat.naver.com/chat")
}

impl Source for Chzzk {
    const PLATFORM: Platform = Platform::Chzzk;
    const NAME: &'static str = "CHZZK";
    type Info = Info;

    async fn lookup(channel: &str) -> Result<Info, String> {
        let chat_channel_id = chat_channel(channel).await?;
        let url = format!("https://comm-api.game.naver.com/nng_main/v1/chats/access-token?channelId={chat_channel_id}&chatType=STREAMING");
        let j = fetch_json(&url, "CHZZK").await?;
        let token = j["content"]["accessToken"].as_str().ok_or_else(|| t("source.noChat", &[("platform", "CHZZK")]))?.to_string();
        Ok(Info { chat_channel_id, token })
    }

    async fn session(ctx: &Ctx, channel: &str, info: &Info, connected: &mut bool, wake: &mut Receiver<()>) -> End {
        let ws = match crate::http::ws_connect_with(&server(&info.chat_channel_id), &[("Origin", "https://chzzk.naver.com")]).await {
            Ok(ws) => ws,
            Err(e) => {
                log::warn!("CHZZK: {e}");
                return End::Lost;
            }
        };
        let (mut write, mut read) = ws.split();
        let hello = json!({
            "ver": "2", "cmd": 100, "svcid": "game", "cid": info.chat_channel_id, "tid": 1,
            "bdy": { "uid": null, "devType": 2001, "accTkn": info.token, "auth": "READ" },
        });
        if write.send(WsMessage::Text(hello.to_string().into())).await.is_err() {
            return End::Lost;
        }
        // The server pings every 20 s; when it is quiet for a minute we ping, and give up
        // if that gets no answer either.
        let mut quiet = tokio::time::interval(Duration::from_secs(60));
        quiet.tick().await;
        let mut ping_open = false;
        // A new broadcast can get a new chat: check now and then whether it moved.
        let mut recheck = tokio::time::interval(Duration::from_secs(180));
        recheck.tick().await;
        loop {
            let frame = tokio::select! {
                f = read.next() => f,
                _ = quiet.tick() => {
                    if ping_open { return End::Lost; }
                    ping_open = true;
                    let _ = write.send(WsMessage::Text(json!({ "ver": "2", "cmd": 0 }).to_string().into())).await;
                    continue;
                }
                _ = recheck.tick() => {
                    match chat_channel(channel).await {
                        Ok(id) if id != info.chat_channel_id => return End::Moved,
                        _ => continue,
                    }
                }
                Ok(()) = wake.recv() => return End::Woke,
            };
            let text = match frame {
                Some(Ok(WsMessage::Text(t))) => t,
                Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return End::Lost,
                _ => continue,
            };
            ping_open = false;
            quiet.reset();
            let Ok(msg) = serde_json::from_str::<Value>(text.as_str()) else { continue };
            match msg["cmd"].as_i64().unwrap_or(-1) {
                // Server ping.
                0 => {
                    let _ = write.send(WsMessage::Text(json!({ "ver": "2", "cmd": 10000 }).to_string().into())).await;
                }
                // Connected.
                10100 => {
                    if msg["retCode"].as_i64().unwrap_or(0) != 0 {
                        log::warn!("CHZZK: connect refused: {}", msg["retMsg"]);
                        return End::Lost;
                    }
                    report_connected::<Chzzk>(ctx, channel, connected);
                }
                cmd => {
                    let hide = ctx.read(|s| s.chzzk.hide_badges);
                    for ev in handle(cmd, &msg["bdy"], hide) {
                        ctx.emit(ev);
                    }
                }
            }
        }
    }
}

/// Profile and extras come as JSON inside a string.
fn inner(v: &Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        v => v.clone(),
    }
}

fn str_of<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter().find_map(|k| v[*k].as_str()).unwrap_or_default()
}

fn time_of(v: &Value) -> i64 {
    ["msgTime", "messageTime", "ctime"].iter().find_map(|k| v[*k].as_i64()).unwrap_or_else(now_ms)
}

/// The id CHZZK gives a message nowhere, so it is made from the sender and the time;
/// a hidden message (cmd 94008) names the same two.
fn message_id(uid: &str, time: i64) -> String {
    format!("{uid}-{time}")
}

pub fn badges(profile: &Value) -> Vec<Badge> {
    let mut out = vec![];
    let role = profile["userRoleCode"].as_str().unwrap_or_default();
    match role {
        "streamer" => out.push(Badge::text_only("broadcaster", "Streamer")),
        "streaming_chat_manager" | "streaming_channel_manager" | "streaming_channel_owner" | "manager" => out.push(Badge::text_only("moderator", "Manager")),
        _ => {}
    }
    let img = |b: &Value, set: &str, title: &str| b["imageUrl"].as_str().filter(|u| u.starts_with("https://")).map(|u| Badge { set: set.into(), url: Some(u.into()), url2x: None, title: Some(title.into()) });
    if let Some(b) = img(&profile["streamingProperty"]["subscription"]["badge"], "subscriber", "Subscriber") {
        out.push(b);
    }
    for b in profile["activityBadges"].as_array().into_iter().flatten().filter(|b| b["activated"].as_bool().unwrap_or(true)) {
        if let Some(b) = img(b, "chzzk", "Badge") {
            out.push(b);
        }
    }
    out
}

pub fn render(d: &Value, hide_badges: bool) -> Message {
    let profile = inner(&d["profile"]);
    let extras = inner(&d["extras"]);
    let uid = str_of(d, &["uid", "userId"]).to_string();
    let time = time_of(d);
    let text = str_of(d, &["msg", "content"]);
    let mut m = Message::new(Platform::Chzzk, Kind::Chat, message_id(&uid, time));
    let name = profile["nickname"].as_str().unwrap_or_default();
    m.display_name = if name.is_empty() { t("chzzk.anonymous", &[]) } else { name.into() };
    // The user hash is no name to type; the nickname is what people use for @mentions.
    m.login = if name.is_empty() { uid.clone() } else { name.to_lowercase() };
    m.color = readable(profile["streamingProperty"]["nicknameColor"]["colorCode"].as_str().map(|c| format!("#{}", c.trim_start_matches('#'))).as_deref().unwrap_or(""), &uid);
    m.badges = if hide_badges { vec![] } else { badges(&profile) };
    static EMOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{:[^:{}\s]+:\}").unwrap());
    let emojis = &extras["emojis"];
    m.parts = tokenize_by(text, &EMOTE, "chzzk", |code| {
        let name = &code[2..code.len() - 2];
        emojis[name].as_str().filter(|u| u.starts_with("https://")).map(|u| (name.to_string(), u.to_string()))
    });
    m.text = text.into();
    m.timestamp = time;
    m
}

fn cheese(n: i64) -> String {
    t("chzzk.cheese", &[("n", &crate::text::group_digits(n))])
}

/// One chat frame → what to show.
pub fn handle(cmd: i64, bdy: &Value, hide_badges: bool) -> Vec<Ev> {
    let list = || bdy.as_array().cloned().unwrap_or_else(|| vec![bdy.clone()]);
    match cmd {
        // Chat messages, and donations / subscriptions (which also come as chat messages).
        93101 | 93102 => list()
            .into_iter()
            .filter(|d| !matches!(d["msgStatusType"].as_str(), Some("HIDDEN" | "CBOTBLIND")))
            .filter_map(|d| {
                let mut m = render(&d, hide_badges);
                let extras = inner(&d["extras"]);
                let code = d["msgTypeCode"].as_i64().or_else(|| d["messageTypeCode"].as_i64()).unwrap_or(1);
                if code == 10 || (cmd == 93102 && extras["payAmount"].is_number()) {
                    let amount = cheese(extras["payAmount"].as_i64().unwrap_or(0));
                    m.kind = Kind::Superchat;
                    if extras["isAnonymous"].as_bool() == Some(true) {
                        m.display_name = t("chzzk.anonymous", &[]);
                    }
                    m.system = t("chzzk.donation", &[("user", &m.display_name), ("amount", &amount)]);
                    m.amount = Some(amount);
                } else if code == 11 {
                    m.kind = Kind::Event;
                    let months = extras["month"].as_i64().unwrap_or(1).to_string();
                    m.system = t("chzzk.subscribed", &[("user", &m.display_name), ("months", &months)]);
                } else if code == 12 {
                    // A gifted subscription, one frame per receiver; the sender stays anonymous.
                    let receiver = extras["receiverNickname"].as_str().filter(|n| !n.is_empty())?;
                    m.kind = Kind::Event;
                    m.display_name = receiver.into();
                    m.login = receiver.to_lowercase();
                    m.system = t("chzzk.giftReceived", &[("user", receiver)]);
                } else if m.text.is_empty() {
                    // Other notices without text (new kinds the app does not know yet).
                    return None;
                }
                Some(Ev::Msg(m))
            })
            .collect(),
        // A manager hid a message.
        94008 => {
            let uid = str_of(bdy, &["userId", "uid"]);
            if uid.is_empty() {
                return vec![];
            }
            vec![Ev::Remove(Removal { platform: Some(Platform::Chzzk), ids: Some(vec![message_id(uid, time_of(bdy))]), ..Default::default() })]
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_streams_limited_to_korea() {
        let kr = json!({ "code": 9004, "message": "해외 시청 불가능한 컨텐츠 입니다." });
        assert_eq!(status_error(500, &kr), Some(t("source.krOnly", &[])));
        assert_eq!(status_error(500, &Value::Null), Some(t("source.http", &[("platform", "CHZZK"), ("status", "500")])));
        assert_eq!(status_error(200, &json!({ "code": 200 })), None);
    }

    #[test]
    fn reads_status_and_picks_a_server() {
        assert_eq!(parse_status(&json!({ "content": { "chatChannelId": "N1abc" } })).unwrap(), "N1abc");
        assert!(parse_status(&json!({ "content": { "chatChannelId": null } })).is_err());
        assert!(parse_status(&json!({ "content": null })).is_err());
        let s = server("N1abc");
        assert!(s.starts_with("wss://kr-ss") && s.ends_with(".chat.naver.com/chat"));
    }

    #[test]
    fn renders_chat_donations_and_hides() {
        let profile = json!({
            "nickname": "치지직", "userRoleCode": "streaming_chat_manager",
            "streamingProperty": { "nicknameColor": { "colorCode": "CC000" }, "subscription": { "badge": { "imageUrl": "https://x/sub.png" } } },
            "activityBadges": [{ "imageUrl": "https://x/a.png", "activated": true }, { "imageUrl": "https://x/b.png", "activated": false }],
        });
        let extras = json!({ "emojis": { "smile": "https://x/smile.png" } });
        let d = json!([{ "uid": "u1", "msg": "hi {:smile:}", "msgTime": 1704067200000i64, "msgTypeCode": 1, "profile": profile.to_string(), "extras": extras.to_string() }]);
        let evs = handle(93101, &d, false);
        let Some(Ev::Msg(m)) = evs.first() else { panic!() };
        assert_eq!((m.display_name.as_str(), m.login.as_str(), m.id.as_str()), ("치지직", "치지직", "u1-1704067200000"));
        assert_eq!(m.badges.iter().map(|b| b.set.as_str()).collect::<Vec<_>>(), vec!["moderator", "subscriber", "chzzk"]);
        assert_eq!(m.parts.len(), 2);
        assert!(handle(93101, &d, true).iter().all(|e| matches!(e, Ev::Msg(m) if m.badges.is_empty())));

        let don = json!([{ "uid": "u2", "msg": "go", "msgTime": 1, "msgTypeCode": 10, "profile": "null", "extras": json!({ "payAmount": 1000, "isAnonymous": true }).to_string() }]);
        let Some(Ev::Msg(m)) = handle(93102, &don, false).into_iter().next() else { panic!() };
        assert_eq!(m.kind, Kind::Superchat);
        assert_eq!(m.amount.as_deref(), Some("1,000 cheese"));
        assert_eq!(m.system, "Anonymous donated 1,000 cheese");

        let hidden = json!([{ "uid": "u3", "msg": "x", "msgStatusType": "HIDDEN" }]);
        assert!(handle(93101, &hidden, false).is_empty());
        let blind = json!({ "userId": "u1", "messageTime": 1704067200000i64 });
        assert!(matches!(&handle(94008, &blind, false)[0], Ev::Remove(r) if r.ids.as_deref() == Some(&["u1-1704067200000".to_string()][..])));
        assert!(handle(12345, &json!({}), false).is_empty());

        // Seen live: a gifted sub arrives with profile null and uid "anonymous".
        let gift = json!([{ "uid": "anonymous", "profile": null, "msg": "", "msgTypeCode": 12, "msgStatusType": "NORMAL", "msgTime": 5,
            "extras": json!({ "giftType": "SUBSCRIPTION_GIFT_RECEIVER", "receiverNickname": "박사 붐", "giftTierName": "도리" }).to_string() }]);
        let Some(Ev::Msg(m)) = handle(93102, &gift, false).into_iter().next() else { panic!() };
        assert_eq!((m.kind, m.system.as_str()), (Kind::Event, "박사 붐 received a gifted sub"));
        assert!(handle(93102, &json!([{ "uid": "x", "profile": null, "msg": "", "msgTypeCode": 99 }]), false).is_empty());
        // Several messages in one frame.
        let two = json!([{ "uid": "a", "msg": "1", "msgTime": 1 }, { "uid": "b", "msg": "2", "msgTime": 2 }]);
        assert_eq!(handle(93101, &two, false).len(), 2);
    }
}
