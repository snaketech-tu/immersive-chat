//! SOOP chat (formerly AfreecaTV, Korea; read-only, anonymous) through the chat websocket
//! that the SOOP player uses. Not an official API, so a site change may need an update here.
//!
//! Packets: ESC TAB, a 4-digit service code, the 6-digit body length, "00", then the body:
//! fields that each start with a form feed (0x0c).

use super::{report_connected, End, Source};
use crate::hub::Ctx;
use crate::i18n::t;
use crate::model::{unique_id, Badge, Kind, Message, Platform};
use crate::text::{group_digits, readable};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio_tungstenite::tungstenite::Message as WsMessage;

pub struct Soop;

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// wss://<chat domain>:<port>/Websocket/<streamer>
    pub url: String,
    pub chat_no: String,
}

const F: char = '\x0c';

pub fn packet(service: u16, fields: &[&str]) -> Vec<u8> {
    let body: String = fields.iter().map(|f| format!("{F}{f}")).collect();
    let mut out = format!("\x1b\t{service:04}{:06}00", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// A packet → (service code, fields). Field 0 is the (empty) text before the first form feed.
pub fn parse(data: &[u8]) -> Option<(u16, Vec<String>)> {
    if data.len() < 14 || data[0] != 0x1b || data[1] != b'\t' {
        return None;
    }
    let service = std::str::from_utf8(&data[2..6]).ok()?.parse().ok()?;
    let body = String::from_utf8_lossy(&data[14..]);
    Some((service, body.split(F).map(String::from).collect()))
}

/// The player's channel data → where the chat is. RESULT 1 means live.
pub fn parse_channel(j: &Value, streamer: &str) -> Result<Info, String> {
    let c = &j["CHANNEL"];
    let s = |k: &str| c[k].as_str().map(String::from).or_else(|| c[k].as_i64().map(|n| n.to_string())).unwrap_or_default();
    match c["RESULT"].as_i64().unwrap_or(0) {
        1 => {}
        0 => return Err(t("source.notLive", &[])),
        -6 => return Err(t("soop.adult", &[])),
        _ => return Err(t("source.notFound", &[])),
    }
    let (domain, chat_no) = (s("CHDOMAIN").to_lowercase(), s("CHATNO"));
    let port: u32 = s("CHPT").parse().unwrap_or(0);
    let ok_domain = !domain.is_empty() && domain.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-');
    if !ok_domain || port == 0 || chat_no.is_empty() {
        return Err(t("source.noChat", &[("platform", "SOOP")]));
    }
    // The secure socket listens one port above the plain one.
    Ok(Info { url: format!("wss://{domain}:{}/Websocket/{streamer}", port + 1), chat_no })
}

impl Source for Soop {
    const PLATFORM: Platform = Platform::Soop;
    const NAME: &'static str = "SOOP";
    type Info = Info;

    async fn lookup(channel: &str) -> Result<Info, String> {
        let url = format!("https://live.sooplive.co.kr/afreeca/player_live_api.php?bjid={channel}");
        let body = format!("bid={channel}&type=live&pwd=&player_type=html5&stream_type=common&quality=HD&mode=landing&from_api=0&is_revive=false");
        let res = crate::http::client()
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .body(body)
            .send()
            .await
            .map_err(crate::http::describe)?;
        if !res.status().is_success() {
            return Err(t("source.http", &[("platform", "SOOP"), ("status", &res.status().as_u16().to_string())]));
        }
        parse_channel(&res.json::<Value>().await.map_err(|e| e.to_string())?, channel)
    }

    async fn session(ctx: &Ctx, channel: &str, info: &Info, connected: &mut bool, wake: &mut Receiver<()>) -> End {
        let ws = match crate::http::ws_connect_with(&info.url, &[("Sec-WebSocket-Protocol", "chat"), ("Origin", "https://play.sooplive.co.kr")]).await {
            Ok(ws) => ws,
            Err(e) => {
                log::warn!("SOOP: {e}");
                return End::Lost;
            }
        };
        let (mut write, mut read) = ws.split();
        // Log in as a guest, then join the chat room.
        if write.send(WsMessage::Binary(packet(1, &["", "", "16", ""]).into())).await.is_err() {
            return End::Lost;
        }
        let mut ping = tokio::time::interval(Duration::from_secs(60));
        ping.tick().await;
        let mut quiet_pings = 0;
        loop {
            let frame = tokio::select! {
                f = read.next() => f,
                _ = ping.tick() => {
                    quiet_pings += 1;
                    if quiet_pings > 3 { return End::Lost; }
                    let _ = write.send(WsMessage::Binary(packet(0, &[""]).into())).await;
                    continue;
                }
                Ok(()) = wake.recv() => return End::Woke,
            };
            let data = match frame {
                Some(Ok(WsMessage::Binary(b))) => b.to_vec(),
                Some(Ok(WsMessage::Text(t))) => t.as_bytes().to_vec(),
                Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return End::Lost,
                _ => continue,
            };
            quiet_pings = 0;
            let Some((service, fields)) = parse(&data) else { continue };
            match service {
                // Logged in: join the room.
                1 => {
                    let join = packet(2, &[&info.chat_no, "", "", "", "", ""]);
                    if write.send(WsMessage::Binary(join.into())).await.is_err() {
                        return End::Lost;
                    }
                }
                2 => report_connected::<Soop>(ctx, channel, connected),
                _ => {
                    let hide = ctx.read(|s| s.soop.hide_badges);
                    if let Some(m) = handle(service, &fields, hide) {
                        ctx.msg(m);
                    }
                }
            }
        }
    }
}

// User flags (first number of the flag field).
const FLAG_BJ: u64 = 1 << 2;
const FLAG_MANAGER: u64 = 1 << 8;

/// "id(2)" → "id": the number counts the user's open windows.
fn user_id(raw: &str) -> String {
    raw.split('(').next().unwrap_or_default().trim().to_lowercase()
}

/// One packet → what to show.
pub fn handle(service: u16, f: &[String], hide_badges: bool) -> Option<Message> {
    let get = |i: usize| f.get(i).map(String::as_str).unwrap_or_default();
    match service {
        // Chat: text, user id, …, nickname, flags.
        5 => {
            let (text, id) = (get(1), user_id(get(2)));
            if f.len() < 7 || text == "-1" || id.is_empty() || id == "-1" {
                return None;
            }
            let mut m = Message::new(Platform::Soop, Kind::Chat, unique_id("soop"));
            m.display_name = if get(6).is_empty() { id.clone() } else { get(6).into() };
            m.color = readable("", &id);
            let flags: u64 = get(7).split('|').next().and_then(|n| n.parse().ok()).unwrap_or(0);
            if !hide_badges {
                if flags & FLAG_BJ != 0 {
                    m.badges.push(Badge::text_only("broadcaster", "BJ"));
                } else if flags & FLAG_MANAGER != 0 {
                    m.badges.push(Badge::text_only("moderator", "Manager"));
                }
            }
            m.parts = vec![crate::model::Part::text(text)];
            m.text = text.into();
            m.login = id;
            Some(m)
        }
        // Star balloons: streamer, user id, nickname, count.
        18 => {
            let (id, count) = (user_id(get(2)), get(4).parse::<i64>().ok()?);
            let mut m = Message::new(Platform::Soop, Kind::Superchat, unique_id("soop-ev"));
            m.display_name = if get(3).is_empty() { id.clone() } else { get(3).into() };
            m.color = readable("", &id);
            m.login = id;
            m.system = t("soop.balloons", &[("user", &m.display_name), ("n", &group_digits(count))]);
            m.amount = Some(group_digits(count));
            Some(m)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builds_and_reads_packets() {
        assert_eq!(packet(1, &["", "", "16", ""]), b"\x1b\t000100000600\x0c\x0c\x0c16\x0c".to_vec());
        assert_eq!(packet(2, &["123", "", "", "", "", ""]), b"\x1b\t000200000900\x0c123\x0c\x0c\x0c\x0c\x0c".to_vec());
        let raw = "\x1b\t000500004000\x0c안녕 hi\x0cuser1(2)\x0c0\x0c0\x0c0\x0c닉네임\x0c256|0\x0c";
        let (svc, f) = parse(raw.as_bytes()).unwrap();
        assert_eq!(svc, 5);
        let m = handle(svc, &f, false).unwrap();
        assert_eq!((m.text.as_str(), m.login.as_str(), m.display_name.as_str()), ("안녕 hi", "user1", "닉네임"));
        assert_eq!(m.badges[0].set, "moderator");
        assert!(handle(5, &["".into(), "-1".into(), "x".into()], false).is_none());
        assert!(parse(b"nope").is_none());

        let (svc, f) = parse("\x1b\t001800003000\x0cbj\x0cfan1\x0c팬\x0c1000\x0c".as_bytes()).unwrap();
        let m = handle(svc, &f, false).unwrap();
        assert_eq!((m.kind, m.amount.as_deref()), (Kind::Superchat, Some("1,000")));
        assert_eq!(m.system, "팬 sent 1,000 star balloons");
    }

    #[test]
    fn reads_the_channel() {
        let j = json!({ "CHANNEL": { "RESULT": 1, "CHDOMAIN": "Chat-A.sooplive.co.kr", "CHATNO": "4321", "CHPT": "8001" } });
        assert_eq!(parse_channel(&j, "bj1").unwrap(), Info { url: "wss://chat-a.sooplive.co.kr:8002/Websocket/bj1".into(), chat_no: "4321".into() });
        assert!(parse_channel(&json!({ "CHANNEL": { "RESULT": 0 } }), "bj1").is_err());
        let bad = json!({ "CHANNEL": { "RESULT": 1, "CHDOMAIN": "evil.com/x?", "CHATNO": "1", "CHPT": "1" } });
        assert!(parse_channel(&bad, "bj1").is_err());
    }
}
