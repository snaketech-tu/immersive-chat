//! Bilibili live chat (China; read-only, anonymous) through the danmaku websocket that the
//! Bilibili website uses. Not an official API, so a site change may need an update here.
//!
//! Without a Bilibili login the chat hides the senders' names ("names hidden" notice).

use super::{fetch_json, report_connected, End, Source};
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::model::{now_ms, unique_id, Badge, Kind, Message, Part, Platform, Removal};
use crate::text::{readable, tokenize_by};
use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio_tungstenite::tungstenite::Message as WsMessage;

pub struct Bilibili;

#[derive(Clone, Debug)]
pub struct Info {
    pub room_id: u64,
    pub token: String,
    pub hosts: Vec<String>,
    /// The visitor id (`buvid3`) the website gets before it connects. Without it in the
    /// auth packet, the chat accepts the connection but sends no chat messages.
    pub buvid: String,
}

const OP_HEARTBEAT: u32 = 2;
const OP_HEARTBEAT_REPLY: u32 = 3;
const OP_MESSAGE: u32 = 5;
const OP_AUTH: u32 = 7;
const OP_AUTH_REPLY: u32 = 8;

/// Header: packet length, header length (16), version, operation, sequence; big endian.
pub fn packet(op: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + body.len());
    out.extend_from_slice(&(16 + body.len() as u32).to_be_bytes());
    out.extend_from_slice(&16u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&op.to_be_bytes());
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(body);
    out
}

/// All packets in a frame as (operation, body). Version 2 bodies are zlib-packed packets.
pub fn unpack(data: &[u8], out: &mut Vec<(u32, Vec<u8>)>) {
    let mut at = 0;
    while at + 16 <= data.len() {
        let be32 = |i: usize| u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        let len = be32(at) as usize;
        let head = u16::from_be_bytes([data[at + 4], data[at + 5]]) as usize;
        let ver = u16::from_be_bytes([data[at + 6], data[at + 7]]);
        let op = be32(at + 8);
        if len < head || head < 16 || at + len > data.len() {
            return;
        }
        let body = &data[at + head..at + len];
        if ver == 2 {
            let mut inflated = vec![];
            if flate2::read::ZlibDecoder::new(body).take(8 << 20).read_to_end(&mut inflated).is_ok() {
                unpack(&inflated, out);
            }
        } else {
            out.push((op, body.to_vec()));
        }
        at += len;
    }
}

// ------------------------------------------------------------------ lookup

/// The order Bilibili mixes the two WBI keys into the signing key.
const MIXIN: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29, 28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4, 22, 25, 54, 21, 56,
    59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

/// The signing key from the two image names in `nav` ("…/<key>.png").
pub fn mixin_key(nav: &Value) -> Option<String> {
    let name = |k: &str| nav["data"]["wbi_img"][k].as_str().and_then(|u| u.rsplit('/').next()).and_then(|f| f.split('.').next()).map(String::from);
    let raw: Vec<char> = (name("img_url")? + &name("sub_url")?).chars().collect();
    (raw.len() >= 64).then(|| MIXIN.iter().map(|i| raw[*i]).take(32).collect())
}

/// Sign query parameters the way the website does (WBI): sorted, with `wts`, then w_rid.
pub fn signed_query(params: &[(&str, String)], key: &str, now_secs: i64) -> String {
    let mut p: Vec<(String, String)> = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    p.push(("wts".into(), now_secs.to_string()));
    p.sort();
    let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    let q = p.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
    let sig = md5_hex(format!("{q}{key}").as_bytes());
    format!("{q}&w_rid={sig}")
}

pub fn parse_room(j: &Value) -> Result<u64, String> {
    if j["code"].as_i64() != Some(0) {
        return Err(t("source.notFound", &[]));
    }
    j["data"]["room_id"].as_u64().ok_or_else(|| t("source.notFound", &[]))
}

pub fn parse_danmu_info(j: &Value, room_id: u64) -> Result<Info, String> {
    let d = &j["data"];
    let token = d["token"].as_str().filter(|s| !s.is_empty());
    let hosts: Vec<String> = d["host_list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| {
            let host = h["host"].as_str()?;
            let ok = host.ends_with(".bilibili.com") && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
            ok.then(|| format!("wss://{host}:{}/sub", h["wss_port"].as_u64().unwrap_or(443)))
        })
        .collect();
    match token {
        Some(token) if j["code"].as_i64() == Some(0) && !hosts.is_empty() => Ok(Info { room_id, token: token.into(), hosts, buvid: String::new() }),
        _ => Err(t("source.noChat", &[("platform", "Bilibili")])),
    }
}

/// A visitor id, as the website gets one for logged-out viewers. Empty if Bilibili gives none.
async fn buvid() -> String {
    match fetch_json("https://api.bilibili.com/x/frontend/finger/spi", "Bilibili").await {
        Ok(j) => parse_buvid(&j),
        Err(e) => {
            log::warn!("Bilibili: no visitor id: {e}");
            String::new()
        }
    }
}

pub fn parse_buvid(j: &Value) -> String {
    j["data"]["b_3"].as_str().filter(|s| s.len() < 100 && !s.is_empty()).unwrap_or_default().to_string()
}

/// The auth packet; `buvid` only when there is one.
pub fn auth_body(info: &Info) -> Value {
    let mut auth = json!({ "uid": 0, "roomid": info.room_id, "protover": 2, "platform": "web", "type": 2, "key": info.token });
    if !info.buvid.is_empty() {
        auth["buvid"] = json!(info.buvid);
    }
    auth
}

impl Source for Bilibili {
    const PLATFORM: Platform = Platform::Bilibili;
    const NAME: &'static str = "Bilibili";
    type Info = Info;

    async fn lookup(channel: &str) -> Result<Info, String> {
        // Short room numbers ("1") stand for a long one.
        let room_id = parse_room(&fetch_json(&format!("https://api.live.bilibili.com/room/v1/Room/room_init?id={channel}"), "Bilibili").await?)?;
        // The signing key; `nav` answers "not logged in" but still carries it.
        let key = mixin_key(&fetch_json("https://api.bilibili.com/x/web-interface/nav", "Bilibili").await?).ok_or_else(|| t("source.noChat", &[("platform", "Bilibili")]))?;
        let q = signed_query(&[("id", room_id.to_string()), ("type", "0".into())], &key, now_ms() / 1000);
        let j = fetch_json(&format!("https://api.live.bilibili.com/xlive/web-room/v1/index/getDanmuInfo?{q}"), "Bilibili").await?;
        let mut info = parse_danmu_info(&j, room_id)?;
        info.buvid = buvid().await;
        Ok(info)
    }

    async fn session(ctx: &Ctx, channel: &str, info: &Info, connected: &mut bool, wake: &mut Receiver<()>) -> End {
        let host = &info.hosts[fastrand::usize(..info.hosts.len())];
        let ws = match crate::http::ws_connect_with(host, &[("Origin", "https://live.bilibili.com")]).await {
            Ok(ws) => ws,
            Err(e) => {
                log::warn!("Bilibili: {e}");
                return End::Lost;
            }
        };
        let (mut write, mut read) = ws.split();
        let auth = auth_body(info);
        if write.send(WsMessage::Binary(packet(OP_AUTH, auth.to_string().as_bytes()).into())).await.is_err() {
            return End::Lost;
        }
        // A heartbeat every 30 s; the server answers each one.
        let mut beat = tokio::time::interval(Duration::from_secs(30));
        let mut unanswered = 0;
        loop {
            let frame = tokio::select! {
                f = read.next() => f,
                _ = beat.tick() => {
                    unanswered += 1;
                    if unanswered > 2 { return End::Lost; }
                    let _ = write.send(WsMessage::Binary(packet(OP_HEARTBEAT, b"").into())).await;
                    continue;
                }
                Ok(()) = wake.recv() => return End::Woke,
            };
            let data = match frame {
                Some(Ok(WsMessage::Binary(b))) => b,
                Some(Ok(WsMessage::Close(_)) | Err(_)) | None => return End::Lost,
                _ => continue,
            };
            let mut packets = vec![];
            unpack(&data, &mut packets);
            for (op, body) in packets {
                match op {
                    OP_AUTH_REPLY => {
                        let ok = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v["code"].as_i64()) == Some(0);
                        if !ok {
                            log::warn!("Bilibili: auth refused: {}", String::from_utf8_lossy(&body));
                            return End::Lost;
                        }
                        report_connected::<Bilibili>(ctx, channel, connected);
                    }
                    OP_HEARTBEAT_REPLY => unanswered = 0,
                    OP_MESSAGE => {
                        unanswered = 0;
                        let Ok(v) = serde_json::from_slice::<Value>(&body) else { continue };
                        let hide = ctx.read(|s| s.bilibili.hide_badges);
                        if let Some(ev) = handle(&v, hide) {
                            ctx.emit(ev);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

// ------------------------------------------------------------------ messages

fn https(url: &str) -> Option<String> {
    let u = url.strip_prefix("http://").map_or_else(|| url.to_string(), |r| format!("https://{r}"));
    u.starts_with("https://").then_some(u)
}

/// JSON that may come as a string.
fn inner(v: &Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        v => v.clone(),
    }
}

/// The name users are kept under: the user ID, or the name when the ID is hidden (0).
fn login_of(uid: u64, name: &str) -> String {
    if uid != 0 {
        uid.to_string()
    } else {
        name.to_lowercase()
    }
}

fn guard_title(level: u64) -> Option<&'static str> {
    Some(match level {
        1 => "总督",
        2 => "提督",
        3 => "舰长",
        _ => return None,
    })
}

static NAMES_HIDDEN_SHOWN: AtomicBool = AtomicBool::new(false);

static EMOTE: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r"\[[^\[\]\s]{1,24}\]"));

pub fn render_danmu(info: &Value, hide_badges: bool) -> Message {
    let meta = &info[0];
    let extra = inner(&meta[15]["extra"]);
    let uid = info[2][0].as_u64().unwrap_or(0);
    let name = info[2][1].as_str().unwrap_or_default();
    let text = info[1].as_str().unwrap_or_default();
    let id = extra["id_str"].as_str().filter(|s| !s.is_empty()).map_or_else(|| unique_id("bili"), String::from);
    let mut m = Message::new(Platform::Bilibili, Kind::Chat, id);
    m.display_name = name.into();
    m.login = login_of(uid, name);
    m.color = readable("", &m.login);
    m.timestamp = meta[4].as_i64().unwrap_or_else(now_ms);
    if !hide_badges {
        if info[2][2].as_i64() == Some(1) {
            m.badges.push(Badge::text_only("moderator", "房管"));
        }
        if let Some(title) = info[7].as_u64().and_then(guard_title) {
            m.badges.push(Badge::text_only("subscriber", title));
        }
    }
    // A sticker: the whole message is one image.
    let sticker = inner(&meta[13]);
    if meta[12].as_i64() == Some(1) {
        if let Some(url) = sticker["url"].as_str().and_then(https) {
            m.parts = vec![Part::Emote { name: text.into(), url, url2x: String::new(), provider: "bilibili".into(), zero_width: false }];
            m.text = text.into();
            return m;
        }
    }
    let emots = &extra["emots"];
    m.parts = tokenize_by(text, &EMOTE, "bilibili", |code| emots[code]["url"].as_str().and_then(https).map(|u| (code.to_string(), u)));
    m.text = text.into();
    m
}

fn event(kind: Kind, id: String, uid: u64, name: &str, system: String) -> Message {
    let mut m = Message::new(Platform::Bilibili, kind, id);
    m.display_name = name.into();
    m.login = login_of(uid, name);
    m.color = readable("", &m.login);
    m.system = system;
    m
}

/// One danmaku message → what to show.
pub fn handle(v: &Value, hide_badges: bool) -> Option<Ev> {
    let cmd = v["cmd"].as_str().unwrap_or_default();
    // Variants like "DANMU_MSG:4:0:2:2:2:0" are the same message.
    let cmd = cmd.split(':').next().unwrap_or_default();
    let d = &v["data"];
    Some(match cmd {
        "DANMU_MSG" => Ev::Msg(render_danmu(&v["info"], hide_badges)),
        "SUPER_CHAT_MESSAGE" => {
            let uid = d["uid"].as_u64().unwrap_or(0);
            let amount = format!("¥{}", d["price"].as_u64().unwrap_or(0));
            let mut m = event(Kind::Superchat { amount: amount.clone() }, format!("sc-{}", d["id"]), uid, d["user_info"]["uname"].as_str().unwrap_or_default(), format!("Super Chat {amount}"));
            let text = d["message"].as_str().unwrap_or_default();
            m.parts = vec![Part::text(text)];
            m.text = text.into();
            m.highlight_color = d["background_bottom_color"].as_str().filter(|c| c.starts_with('#') && c.len() <= 9).map(String::from);
            Ev::Msg(m)
        }
        "GUARD_BUY" => {
            let name = d["username"].as_str().unwrap_or_default();
            let title = d["gift_name"].as_str().map(String::from).or_else(|| d["guard_level"].as_u64().and_then(guard_title).map(String::from)).unwrap_or_default();
            Ev::Msg(event(Kind::EVENT, unique_id("bili-ev"), d["uid"].as_u64().unwrap_or(0), name, t("bilibili.guard", &[("user", name), ("title", &title)])))
        }
        "ROOM_BLOCK_MSG" => {
            let uid = d["uid"].as_u64().or_else(|| v["uid"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
            if uid == 0 {
                return None;
            }
            Ev::Remove(Removal::User { platform: Platform::Bilibili, login: uid.to_string() })
        }
        "LOG_IN_NOTICE" => {
            // "Log in to see the names": say it once, in the app's language.
            if NAMES_HIDDEN_SHOWN.swap(true, Ordering::Relaxed) {
                return None;
            }
            Ev::Msg(Message::system(Platform::Bilibili, t("bilibili.namesHidden", &[])))
        }
        _ => return None,
    })
}

// ------------------------------------------------------------------ MD5 (for the WBI signature)

pub fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15,
        21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64).map(|i| ((f64::from(i) + 1.0).sin().abs() * 4_294_967_296.0) as u32).collect();
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_le_bytes());
    let mut h: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for chunk in msg.chunks(64) {
        let w: Vec<u32> = chunk.chunks(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(w[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().flat_map(|x| x.to_le_bytes()).fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn md5_and_signing() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(md5_hex(&[b'a'; 100]), "36a92cc94a9e0fa21f625f8bfb007adf");
        let img: String = (0..32).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        let nav = json!({ "data": { "wbi_img": { "img_url": format!("https://i0.hdslb.com/bfs/wbi/{img}.png"), "sub_url": format!("https://i0.hdslb.com/bfs/wbi/{}.png", img.to_uppercase()) } } });
        let key = mixin_key(&nav).unwrap();
        assert_eq!(key.len(), 32);
        let q = signed_query(&[("type", "0".into()), ("id", "5440".into())], &key, 1_700_000_000);
        assert!(q.starts_with("id=5440&type=0&wts=1700000000&w_rid="));
        assert!(q.ends_with(&md5_hex(format!("id=5440&type=0&wts=1700000000{key}").as_bytes())));
        assert!(mixin_key(&json!({})).is_none());
    }

    #[test]
    fn packets_round_trip() {
        let msg = json!({ "cmd": "DANMU_MSG", "info": [] }).to_string();
        let inner = [packet(OP_MESSAGE, msg.as_bytes()), packet(OP_MESSAGE, msg.as_bytes())].concat();
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
        z.write_all(&inner).unwrap();
        let mut outer = packet(OP_MESSAGE, &z.finish().unwrap());
        outer[6..8].copy_from_slice(&2u16.to_be_bytes());
        let frame = [outer, packet(OP_HEARTBEAT_REPLY, &[0, 0, 0, 7])].concat();
        let mut out = vec![];
        unpack(&frame, &mut out);
        assert_eq!(out.iter().map(|(op, _)| *op).collect::<Vec<_>>(), vec![OP_MESSAGE, OP_MESSAGE, OP_HEARTBEAT_REPLY]);
        assert_eq!(out[0].1, msg.as_bytes());
        unpack(&[0, 0, 0, 99, 0, 16], &mut out);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn reads_lookups() {
        assert_eq!(parse_room(&json!({ "code": 0, "data": { "room_id": 5440 } })).unwrap(), 5440);
        assert!(parse_room(&json!({ "code": 60004, "data": null })).is_err());
        let j = json!({ "code": 0, "data": { "token": "tk", "host_list": [{ "host": "hw-sg-live-comet-03.chat.bilibili.com", "wss_port": 443 }, { "host": "evil.example", "wss_port": 443 }] } });
        let info = parse_danmu_info(&j, 5440).unwrap();
        assert_eq!(info.hosts, vec!["wss://hw-sg-live-comet-03.chat.bilibili.com:443/sub"]);
        assert!(parse_danmu_info(&json!({ "code": -352 }), 1).is_err());
    }

    #[test]
    fn renders_danmaku() {
        let extra = json!({ "id_str": "abc", "emots": { "[dog]": { "url": "http://i0.hdslb.com/dog.png" } } }).to_string();
        let mut meta = vec![json!(0); 16];
        meta[4] = json!(1_704_067_200_000_i64);
        meta[13] = json!("{}");
        meta[15] = json!({ "extra": extra });
        let v = json!({ "cmd": "DANMU_MSG:4:0:2:2:2:0", "info": [meta, "hi [dog] [cat]", [42, "用户", 1], [], [], [], [], 3] });
        let Some(Ev::Msg(m)) = handle(&v, false) else { panic!() };
        assert_eq!((m.id.as_str(), m.login.as_str(), m.timestamp), ("abc", "42", 1_704_067_200_000));
        assert_eq!(m.badges.iter().map(|b| b.title.as_deref().unwrap()).collect::<Vec<_>>(), vec!["房管", "舰长"]);
        assert!(matches!(&m.parts[1], Part::Emote { url, .. } if url == "https://i0.hdslb.com/dog.png"));
        assert_eq!(m.parts[2], Part::text(" [cat]"));

        let sc = json!({ "cmd": "SUPER_CHAT_MESSAGE", "data": { "id": 7, "uid": 9, "price": 30, "message": "加油", "user_info": { "uname": "A" }, "background_bottom_color": "#2A60B2" } });
        let Some(Ev::Msg(m)) = handle(&sc, false) else { panic!() };
        assert_eq!((m.kind, m.id.as_str()), (Kind::Superchat { amount: "¥30".into() }, "sc-7"));
        assert!(matches!(handle(&json!({ "cmd": "ROOM_BLOCK_MSG", "data": { "uid": 42 } }), false), Some(Ev::Remove(Removal::User { login, .. })) if login == "42"));
        assert!(handle(&json!({ "cmd": "ROOM_BLOCK_MSG", "data": { "uid": 0 } }), false).is_none());
        assert!(handle(&json!({ "cmd": "ENTRY_EFFECT" }), false).is_none());
    }

    #[test]
    fn sends_the_visitor_id_when_there_is_one() {
        let buvid = parse_buvid(&json!({ "code": 0, "data": { "b_3": "ABC-123infoc", "b_4": "x" } }));
        assert_eq!(buvid, "ABC-123infoc");
        assert_eq!(parse_buvid(&json!({ "code": -1 })), "");
        let mut info = Info { room_id: 7, token: "k".into(), hosts: vec![], buvid };
        assert_eq!(auth_body(&info)["buvid"], "ABC-123infoc");
        info.buvid.clear();
        assert!(auth_body(&info).get("buvid").is_none());
        assert_eq!(auth_body(&info)["key"], "k");
    }
}
