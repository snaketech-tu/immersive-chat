//! Discord: one text channel of a server, read (and written to) through a bot the user
//! creates in Discord's developer portal. Discord forbids automating user accounts, so the
//! user's own login is never used.
//!
//! Reading goes through the Gateway (a websocket) with the GUILDS, GUILD_MESSAGES and
//! MESSAGE_CONTENT intents; sending and the server/channel list through the REST API.

use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::model::{Badge, Kind, Message, Part, Platform, Removal, ReplyInfo};
use crate::text::readable;
use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;

const API: &str = "https://discord.com/api/v10";
const GATEWAY: &str = "wss://gateway.discord.gg/?v=10&encoding=json";

/// Debug builds can be pointed at a stand-in for Discord (tests and screenshots without a bot).
pub(crate) fn endpoint(default: &str, var: &str) -> String {
    if cfg!(debug_assertions) {
        if let Ok(v) = std::env::var(var) {
            return v;
        }
    }
    default.to_string()
}

fn api() -> String {
    endpoint(API, "IMMERSIVE_CHAT_DISCORD_API")
}

/// GUILDS | GUILD_MESSAGES | MESSAGE_CONTENT
const INTENTS: u64 = (1 << 0) | (1 << 9) | (1 << 15);
/// Application flags: the Message Content intent is switched on in the developer portal
/// (GATEWAY_MESSAGE_CONTENT, or _LIMITED for apps that were not reviewed yet).
const FLAG_MESSAGE_CONTENT: u64 = (1 << 18) | (1 << 19);
/// What the invite link asks for: View Channels, Send Messages, Read Message History.
pub const INVITE_PERMISSIONS: u64 = (1 << 10) | (1 << 11) | (1 << 16);
/// Discord's limit for one message.
pub const MAX_LENGTH: usize = 2000;

/// The bot as it is saved (encrypted like the Twitch login).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    pub token: String,
    pub app_id: String,
    pub name: String,
    /// The Message Content intent was on when the token was checked.
    pub intent: bool,
}

impl Bot {
    pub fn invite_url(&self) -> String {
        invite_url(&self.app_id)
    }
}

pub fn invite_url(app_id: &str) -> String {
    format!("https://discord.com/oauth2/authorize?client_id={app_id}&scope=bot&permissions={INVITE_PERMISSIONS}")
}

/// A text channel the bot can be pointed at, for the picker in the settings.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub guild: String,
    pub guild_name: String,
}

/// What the running connection knows about the server, to show names and colours.
#[derive(Default)]
struct Guild {
    /// role id → (colour, position)
    roles: HashMap<String, (u64, i64)>,
    /// channel id → name, for "#channel" mentions
    channels: HashMap<String, String>,
}

impl Guild {
    fn from(d: &Value) -> Guild {
        let mut g = Guild::default();
        g.update_roles(d["roles"].as_array().map(Vec::as_slice).unwrap_or_default());
        for c in d["channels"].as_array().into_iter().flatten().chain(d["threads"].as_array().into_iter().flatten()) {
            if let (Some(id), Some(name)) = (c["id"].as_str(), c["name"].as_str()) {
                g.channels.insert(id.into(), name.into());
            }
        }
        g
    }

    fn update_roles(&mut self, roles: &[Value]) {
        for r in roles {
            if let Some(id) = r["id"].as_str() {
                self.roles.insert(id.into(), (r["color"].as_u64().unwrap_or(0), r["position"].as_i64().unwrap_or(0)));
            }
        }
    }

    /// The colour of a member's highest coloured role, like Discord shows the name.
    fn color(&self, member_roles: &Value) -> Option<String> {
        member_roles
            .as_array()?
            .iter()
            .filter_map(|id| self.roles.get(id.as_str()?))
            .filter(|(c, _)| *c != 0)
            .max_by_key(|(_, pos)| *pos)
            .map(|(c, _)| format!("#{c:06x}"))
    }
}

/// Keeps the Discord channel connected, and sends the user's replies.
pub struct Discord {
    file: PathBuf,
    bot: Mutex<Option<Bot>>,
    task: Mutex<Option<JoinHandle<()>>>,
    /// The bot's user id once the Gateway said hello, to tell its own messages apart.
    me: Mutex<String>,
}

impl Discord {
    pub fn new(file: PathBuf) -> Discord {
        let bot = std::fs::read(&file).ok().and_then(|d| crate::secret::unprotect(&d)).and_then(|p| serde_json::from_slice(&p).ok());
        Discord { file, bot: Mutex::new(bot), task: Mutex::new(None), me: Mutex::new(String::new()) }
    }

    pub fn bot(&self) -> Option<Bot> {
        self.bot.lock().unwrap().clone()
    }

    pub fn set_bot(&self, bot: Option<Bot>) {
        match &bot {
            None => {
                let _ = std::fs::remove_file(&self.file);
            }
            Some(b) => match crate::secret::protect(&serde_json::to_vec(b).unwrap_or_default()) {
                Some(data) => {
                    let tmp = self.file.with_extension("bin.tmp");
                    let written = std::fs::write(&tmp, data).and_then(|_| {
                        crate::secret::owner_only(&tmp);
                        std::fs::rename(&tmp, &self.file)
                    });
                    if let Err(e) = written {
                        log::error!("Discord bot could not be saved: {e}");
                    }
                }
                None => log::error!("Discord bot could not be encrypted, it is not saved"),
            },
        }
        *self.bot.lock().unwrap() = bot;
    }

    pub fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
    }

    pub fn start(self: &std::sync::Arc<Self>, ctx: Ctx) {
        self.stop();
        let p = Platform::Discord;
        let channel = ctx.read(|s| s.discord.base.channel.clone());
        let Some(bot) = self.bot().filter(|_| !channel.is_empty()) else {
            ctx.status(p, "off", "", "");
            return;
        };
        let label = ctx.read(|s| s.discord.label());
        let me = self.clone();
        let t = tokio::spawn(async move {
            let mut retries = 0u32;
            let mut wake = crate::power::subscribe();
            let mut shown = String::new();
            loop {
                if shown.is_empty() {
                    ctx.status(p, "connecting", "", label.clone());
                }
                let mut connected = false;
                let end = me.session(&ctx, &bot, &channel, &label, &mut connected, &mut wake).await;
                if connected {
                    retries = 0;
                    shown.clear();
                }
                let delay = match end {
                    Ok(Again::Now) => {
                        retries = 0;
                        continue;
                    }
                    Ok(Again::Later) => {
                        ctx.status(p, "disconnected", "", label.clone());
                        Duration::from_millis((2000u64 << retries.min(5)).min(60_000))
                    }
                    // Wrong token, intent off, no access: say it once, then look again now and then
                    // (the user may fix it in the developer portal without touching the app).
                    Err(e) => {
                        ctx.status(p, "error", e.clone(), label.clone());
                        if shown != e {
                            ctx.system(p, t("source.error", &[("platform", "Discord"), ("error", &e)]));
                            shown = e;
                        }
                        Duration::from_secs(120)
                    }
                };
                retries += 1;
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    Ok(()) = wake.recv() => retries = 0,
                }
            }
        });
        *self.task.lock().unwrap() = Some(t);
    }

    /// One Gateway connection. Err is a problem the user has to fix, with the sentence for it.
    async fn session(&self, ctx: &Ctx, bot: &Bot, channel: &str, label: &str, connected: &mut bool, wake: &mut tokio::sync::broadcast::Receiver<()>) -> Result<Again, String> {
        let ws = match crate::http::ws_connect(&endpoint(GATEWAY, "IMMERSIVE_CHAT_DISCORD_GATEWAY")).await {
            Ok(ws) => ws,
            Err(e) => {
                log::warn!("Discord: {e}");
                return Ok(Again::Later);
            }
        };
        let (mut write, mut read) = ws.split();
        let guild_id = ctx.read(|s| s.discord.guild.clone());
        let mut guild = Guild::default();
        let mut seq: Option<u64> = None;
        let mut beat = tokio::time::interval(Duration::from_secs(3600));
        let mut acked = true;
        loop {
            let frame = tokio::select! {
                f = read.next() => f,
                _ = beat.tick() => {
                    if !acked {
                        return Ok(Again::Now); // a "zombied" connection: Discord says reconnect
                    }
                    acked = false;
                    if write.send(WsMessage::Text(json!({ "op": 1, "d": seq }).to_string().into())).await.is_err() {
                        return Ok(Again::Later);
                    }
                    continue;
                }
                Ok(()) = wake.recv() => return Ok(Again::Now),
            };
            let text = match frame {
                Some(Ok(WsMessage::Text(t))) => t.to_string(),
                Some(Ok(WsMessage::Close(Some(c)))) => return close_reason(u16::from(c.code)),
                Some(Ok(WsMessage::Close(None))) | None | Some(Err(_)) => return Ok(Again::Later),
                _ => continue,
            };
            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
            if let Some(s) = v["s"].as_u64() {
                seq = Some(s);
            }
            let d = &v["d"];
            match v["op"].as_u64().unwrap_or(99) {
                // Hello: heartbeat as asked, then log in.
                10 => {
                    let every = Duration::from_millis(d["heartbeat_interval"].as_u64().unwrap_or(41_250).max(1000));
                    // The first beat comes after a random part of the interval, as Discord asks.
                    let first = every.mul_f64(fastrand::f64());
                    beat = tokio::time::interval_at(tokio::time::Instant::now() + first, every);
                    let identify = json!({ "op": 2, "d": {
                        "token": bot.token,
                        "intents": INTENTS,
                        "properties": { "os": std::env::consts::OS, "browser": "immersive-chat", "device": "immersive-chat" },
                    }});
                    if write.send(WsMessage::Text(identify.to_string().into())).await.is_err() {
                        return Ok(Again::Later);
                    }
                }
                1 => {
                    let _ = write.send(WsMessage::Text(json!({ "op": 1, "d": seq }).to_string().into())).await;
                }
                11 => acked = true,
                7 => return Ok(Again::Now),
                // Invalid session: wait a moment and log in again.
                9 => {
                    tokio::time::sleep(Duration::from_millis(1000 + fastrand::u64(..4000))).await;
                    return Ok(Again::Now);
                }
                0 => match v["t"].as_str().unwrap_or_default() {
                    "READY" => {
                        *self.me.lock().unwrap() = d["user"]["id"].as_str().unwrap_or_default().to_string();
                        let in_guild = d["guilds"].as_array().into_iter().flatten().any(|g| g["id"].as_str() == Some(guild_id.as_str()));
                        if !in_guild {
                            return Err(t("discord.notInServer", &[("bot", &bot.name)]));
                        }
                    }
                    "GUILD_CREATE" if d["id"].as_str() == Some(guild_id.as_str()) => {
                        guild = Guild::from(d);
                        if !guild.channels.contains_key(channel) {
                            return Err(t("discord.noChannel", &[("bot", &bot.name)]));
                        }
                        if !*connected {
                            *connected = true;
                            ctx.status(Platform::Discord, "connected", "", label);
                            ctx.system(Platform::Discord, t("source.connected", &[("platform", "Discord"), ("channel", label)]));
                        }
                    }
                    "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" if d["guild_id"].as_str() == Some(guild_id.as_str()) => {
                        guild.update_roles(std::slice::from_ref(&d["role"]));
                    }
                    "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "THREAD_CREATE" | "THREAD_UPDATE" => {
                        if let (Some(id), Some(name)) = (d["id"].as_str(), d["name"].as_str()) {
                            guild.channels.insert(id.into(), name.into());
                        }
                    }
                    "MESSAGE_CREATE" if d["channel_id"].as_str() == Some(channel) => {
                        let me = self.me.lock().unwrap().clone();
                        let hide_badges = ctx.read(|s| s.discord.base.hide_badges);
                        if let Some(m) = render(d, &guild, &me, hide_badges) {
                            ctx.msg(m);
                        }
                    }
                    "MESSAGE_DELETE" if d["channel_id"].as_str() == Some(channel) => {
                        if let Some(id) = d["id"].as_str() {
                            ctx.emit(Ev::Remove(Removal { platform: Some(Platform::Discord), ids: Some(vec![id.into()]), ..Default::default() }));
                        }
                    }
                    "MESSAGE_DELETE_BULK" if d["channel_id"].as_str() == Some(channel) => {
                        let ids: Vec<String> = d["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect();
                        ctx.emit(Ev::Remove(Removal { platform: Some(Platform::Discord), ids: Some(ids), ..Default::default() }));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    /// Post a message to the channel, as a reply when `parent` is given.
    pub async fn send(&self, ctx: &Ctx, text: &str, parent: Option<Message>) -> Result<(), String> {
        // Discord turns typed ":joy:" into an emoji only in its own app, not for bots.
        let text = crate::emoji::replace_shortcodes(text.trim());
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        if text.chars().count() > MAX_LENGTH {
            return Err(t("send.tooLong", &[("max", &MAX_LENGTH.to_string())]));
        }
        let Some(bot) = self.bot() else { return Err(t("discord.noBot", &[])) };
        let channel = ctx.read(|s| s.discord.base.channel.clone());
        if channel.is_empty() {
            return Err(t("discord.noChannelSet", &[]));
        }
        let mut body = json!({
            "content": text,
            // Typed "@everyone" or role names must not ping anybody: only people, and the one answered.
            "allowed_mentions": { "parse": ["users"], "replied_user": true },
        });
        if let Some(p) = parent {
            body["message_reference"] = json!({ "message_id": p.id, "fail_if_not_exists": false });
        }
        let res = crate::http::client()
            .post(format!("{}/channels/{channel}/messages", api()))
            .header("Authorization", format!("Bot {}", bot.token))
            .json(&body)
            .send()
            .await
            .map_err(crate::http::describe)?;
        let status = res.status().as_u16();
        if res.status().is_success() {
            return Ok(());
        }
        let j: Value = res.json().await.unwrap_or_default();
        Err(send_error(status, &j, &bot.name))
    }
}

/// What to do after a connection ended without a problem for the user.
#[derive(Debug, PartialEq)]
enum Again {
    Now,
    Later,
}

/// The Gateway's close codes: some mean the user has to change something.
fn close_reason(code: u16) -> Result<Again, String> {
    match code {
        4004 => Err(t("discord.badToken", &[])),
        4014 => Err(t("discord.intentOff", &[])),
        // Rate limited or a session problem: start over in a while.
        _ => Ok(Again::Later),
    }
}

fn send_error(status: u16, j: &Value, bot: &str) -> String {
    match (status, j["code"].as_u64().unwrap_or(0)) {
        (401, _) => t("discord.badToken", &[]),
        (403, _) | (_, 50001) | (_, 50013) => t("discord.cannotWrite", &[("bot", bot)]),
        (429, _) => t("discord.slowDown", &[]),
        _ => {
            let msg = j["message"].as_str().unwrap_or_default();
            t("source.http", &[("platform", "Discord"), ("status", format!("{status} {msg}").trim())])
        }
    }
}

async fn api_get(token: &str, path: &str) -> Result<Value, String> {
    let res = crate::http::client().get(format!("{}{path}", api())).header("Authorization", format!("Bot {token}")).send().await.map_err(crate::http::describe)?;
    let status = res.status().as_u16();
    if status == 401 {
        return Err(t("discord.badToken", &[]));
    }
    if !res.status().is_success() {
        return Err(t("source.http", &[("platform", "Discord"), ("status", &status.to_string())]));
    }
    res.json().await.map_err(|e| e.to_string())
}

/// Check a pasted token and find out which bot it belongs to.
pub async fn check_token(token: &str) -> Result<Bot, String> {
    let token = clean_token(token);
    if token.is_empty() {
        return Err(t("discord.badToken", &[]));
    }
    let app = api_get(&token, "/oauth2/applications/@me").await?;
    let app_id = app["id"].as_str().unwrap_or_default().to_string();
    let name = app["bot"]["username"].as_str().or_else(|| app["name"].as_str()).unwrap_or("Bot").to_string();
    let intent = app["flags"].as_u64().unwrap_or(0) & FLAG_MESSAGE_CONTENT != 0;
    Ok(Bot { token, app_id, name, intent })
}

/// A token as pasted: without spaces, quotes or a "Bot " in front.
pub fn clean_token(token: &str) -> String {
    let t = token.trim().trim_matches(['"', '\'']).trim();
    let t = t.strip_prefix("Bot ").or_else(|| t.strip_prefix("bot ")).unwrap_or(t);
    t.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The text channels of every server the bot is in, for the picker.
pub async fn channels(bot: &Bot) -> Result<Vec<Channel>, String> {
    let guilds = api_get(&bot.token, "/users/@me/guilds").await?;
    let mut out = vec![];
    for g in guilds.as_array().into_iter().flatten().take(25) {
        let (Some(gid), Some(gname)) = (g["id"].as_str(), g["name"].as_str()) else { continue };
        let list = api_get(&bot.token, &format!("/guilds/{gid}/channels")).await?;
        out.extend(text_channels(&list, gid, gname));
    }
    Ok(out)
}

/// Text, announcement and voice channels (voice channels have a text chat too), in the
/// order Discord shows them: by category, then position.
pub fn text_channels(list: &Value, gid: &str, gname: &str) -> Vec<Channel> {
    let all = list.as_array().map(Vec::as_slice).unwrap_or_default();
    let pos = |id: &str| all.iter().find(|c| c["id"].as_str() == Some(id)).and_then(|c| c["position"].as_i64()).unwrap_or(-1);
    let mut v: Vec<(i64, i64, i64, Channel)> = all
        .iter()
        .filter(|c| matches!(c["type"].as_u64(), Some(0 | 2 | 5)))
        .filter_map(|c| {
            let id = c["id"].as_str()?.to_string();
            let name = c["name"].as_str()?.to_string();
            let parent = c["parent_id"].as_str().map(pos).unwrap_or(-1);
            // Voice channels come after the text channels of their category.
            let voice = i64::from(c["type"].as_u64() == Some(2));
            Some((parent, voice, c["position"].as_i64().unwrap_or(0), Channel { id, name, guild: gid.into(), guild_name: gname.into() }))
        })
        .collect();
    v.sort_by_key(|(a, b, c, _)| (*a, *b, *c));
    v.into_iter().map(|(_, _, _, c)| c).collect()
}

fn snowflake_ms(id: &str) -> Option<i64> {
    // Discord ids carry the creation time: milliseconds since 2015 in the upper bits.
    id.parse::<u64>().ok().map(|n| ((n >> 22) + 1_420_070_400_000) as i64)
}

fn avatar(user: &Value) -> String {
    let id = user["id"].as_str().unwrap_or_default();
    match user["avatar"].as_str() {
        Some(hash) => format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=64"),
        None => format!("https://cdn.discordapp.com/embed/avatars/{}.png", id.parse::<u64>().map(|n| (n >> 22) % 6).unwrap_or(0)),
    }
}

fn display_name(user: &Value, member: &Value) -> String {
    member["nick"].as_str().or_else(|| user["global_name"].as_str()).or_else(|| user["username"].as_str()).unwrap_or_default().to_string()
}

/// A MESSAGE_CREATE → what the overlay shows. None for messages it does not show (pins,
/// thread starts and other system messages).
fn render(d: &Value, guild: &Guild, me: &str, hide_badges: bool) -> Option<Message> {
    let id = d["id"].as_str()?;
    let user = &d["author"];
    let member = &d["member"];
    let login = user["username"].as_str().unwrap_or_default().to_string();
    let name = display_name(user, member);
    let kind = match d["type"].as_u64().unwrap_or(0) {
        0 | 19 | 20 | 23 => Kind::Chat,
        7..=11 => Kind::Event,
        _ => return None,
    };
    let mut m = Message::new(Platform::Discord, kind, id);
    m.timestamp = snowflake_ms(id).unwrap_or(m.timestamp);
    m.login = login.clone();
    m.display_name = name.clone();
    m.avatar = avatar(user);
    if kind == Kind::Event {
        let text = match d["type"].as_u64() {
            Some(7) => t("discord.joined", &[("user", &name)]),
            _ => t("discord.boosted", &[("user", &name)]),
        };
        m.system = text;
        return Some(m);
    }
    m.color = readable(&guild.color(&member["roles"]).unwrap_or_default(), &login);
    if !hide_badges && (user["bot"].as_bool() == Some(true) || d["webhook_id"].is_string()) {
        m.badges.push(Badge::text_only("bot", "APP"));
    }
    let content = d["content"].as_str().unwrap_or_default();
    let mut parts = tokenize(content, d, guild);
    // Files and stickers as their names, so a message with only a picture is not empty.
    let extras: Vec<String> = d["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["filename"].as_str())
        .chain(d["sticker_items"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str()))
        .map(|n| format!("[{n}]"))
        .collect();
    if !extras.is_empty() {
        let sep = if parts.is_empty() { "" } else { " " };
        parts.push(Part::text(format!("{sep}{}", extras.join(" "))));
    }
    if parts.is_empty() {
        return None; // only an embed (a link preview without text) or a poll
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
    m.is_self = !me.is_empty() && user["id"].as_str() == Some(me);
    m.mention = !m.is_self && d["mentions"].as_array().into_iter().flatten().any(|u| u["id"].as_str() == Some(me));
    m.can_reply = true;
    let parent = &d["referenced_message"];
    if parent.is_object() {
        let pu = &parent["author"];
        m.reply = Some(ReplyInfo {
            parent_id: parent["id"].as_str().unwrap_or_default().into(),
            parent_login: pu["username"].as_str().unwrap_or_default().into(),
            parent_display_name: display_name(pu, &parent["member"]),
            parent_body: plain(parent["content"].as_str().unwrap_or_default(), parent, guild),
        });
    }
    Some(m)
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<(a?):(\w{1,32}):(\d+)>|<@!?(\d+)>|<@&(\d+)>|<#(\d+)>|<t:(-?\d+)(?::[tTdDfFR])?>|\|\|(?s:.+?)\|\|").unwrap());

/// Discord's markup → overlay parts: custom emoji become images, mentions names, spoilers
/// stay hidden (the overlay may be on stream).
fn tokenize(content: &str, d: &Value, guild: &Guild) -> Vec<Part> {
    let mut parts: Vec<Part> = vec![];
    let mut text = String::new();
    let mut last = 0;
    let flush = |text: &mut String, parts: &mut Vec<Part>| {
        if !text.is_empty() {
            parts.push(Part::text(std::mem::take(text)));
        }
    };
    for c in TOKEN.captures_iter(content) {
        let whole = c.get(0).unwrap();
        text.push_str(&content[last..whole.start()]);
        last = whole.end();
        if let (Some(name), Some(id)) = (c.get(2), c.get(3)) {
            flush(&mut text, &mut parts);
            let ext = if c[1].is_empty() { "webp" } else { "webp?animated=true&" };
            let sep = if ext.ends_with('&') { "" } else { "?" };
            parts.push(Part::Emote {
                name: format!(":{}:", name.as_str()),
                url: format!("https://cdn.discordapp.com/emojis/{}.{ext}{sep}size=48", id.as_str()),
                url2x: format!("https://cdn.discordapp.com/emojis/{}.{ext}{sep}size=96", id.as_str()),
                provider: "discord".into(),
                zero_width: false,
            });
        } else if let Some(uid) = c.get(4) {
            let u = d["mentions"].as_array().into_iter().flatten().find(|u| u["id"].as_str() == Some(uid.as_str()));
            match u {
                Some(u) => {
                    flush(&mut text, &mut parts);
                    let login = u["username"].as_str().unwrap_or_default().to_string();
                    parts.push(Part::Mention { text: format!("@{}", display_name(u, &u["member"])), login });
                }
                None => text.push_str("@?"),
            }
        } else if c.get(5).is_some() {
            text.push_str("@role");
        } else if let Some(ch) = c.get(6) {
            text.push('#');
            text.push_str(guild.channels.get(ch.as_str()).map(String::as_str).unwrap_or("channel"));
        } else if let Some(ts) = c.get(7) {
            let when = ts.as_str().parse::<i64>().ok().and_then(|s| chrono::DateTime::from_timestamp(s, 0));
            text.push_str(&when.map(|w| w.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default());
        } else {
            text.push_str("▒▒▒▒");
        }
    }
    text.push_str(&content[last..]);
    flush(&mut text, &mut parts);
    parts
}

/// The text of a message, for the "replying to" line.
fn plain(content: &str, d: &Value, guild: &Guild) -> String {
    tokenize(content, d, guild)
        .into_iter()
        .map(|p| match p {
            Part::Text { text } => text,
            Part::Emote { name, .. } => name,
            Part::Mention { text, .. } => text,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guild() -> Guild {
        Guild::from(&json!({
            "roles": [{ "id": "r1", "color": 0xff0000, "position": 1 }, { "id": "r2", "color": 0x00ff00, "position": 5 }, { "id": "r3", "color": 0, "position": 9 }],
            "channels": [{ "id": "55", "name": "general" }],
        }))
    }

    #[test]
    fn message() {
        let d = json!({
            "id": "1180000000000000000", "type": 19, "channel_id": "c1",
            "content": "hi <@42> look <:pog:123> <a:dance:456> in <#55> ||secret|| <@&9>",
            "author": { "id": "7", "username": "anna", "global_name": "Anna", "avatar": "abc" },
            "member": { "nick": "Anni", "roles": ["r1", "r2", "r3"] },
            "mentions": [{ "id": "42", "username": "bob", "global_name": "Bob" }],
            "attachments": [{ "filename": "cat.png" }],
            "referenced_message": { "id": "1", "content": "first <:pog:123>", "author": { "id": "42", "username": "bob" } },
        });
        let m = render(&d, &guild(), "42", false).unwrap();
        assert_eq!(m.display_name, "Anni");
        assert_eq!(m.login, "anna");
        assert_eq!(m.color, readable("#00ff00", "anna"), "highest coloured role");
        assert_eq!(m.avatar, "https://cdn.discordapp.com/avatars/7/abc.png?size=64");
        assert_eq!(m.text, "hi @Bob look :pog: :dance: in #general ▒▒▒▒ @role [cat.png]");
        assert!(m.mention, "the bot was mentioned");
        assert!(matches!(&m.parts[3], Part::Emote { url, .. } if url == "https://cdn.discordapp.com/emojis/123.webp?size=48"));
        assert!(matches!(&m.parts[5], Part::Emote { url, .. } if url == "https://cdn.discordapp.com/emojis/456.webp?animated=true&size=48"));
        let r = m.reply.unwrap();
        assert_eq!((r.parent_id.as_str(), r.parent_display_name.as_str(), r.parent_body.as_str()), ("1", "bob", "first :pog:"));
        assert_eq!(m.timestamp, (1180000000000000000u64 >> 22) as i64 + 1_420_070_400_000);
    }

    #[test]
    fn own_and_system_messages() {
        let mine = json!({ "id": "5", "type": 0, "content": "yo", "author": { "id": "42", "username": "mybot", "bot": true } });
        let m = render(&mine, &guild(), "42", false).unwrap();
        assert!(m.is_self && !m.mention);
        assert_eq!(m.badges.len(), 1);
        assert!(render(&mine, &guild(), "42", true).unwrap().badges.is_empty());
        assert!(render(&json!({ "id": "6", "type": 6, "content": "", "author": { "id": "1" } }), &guild(), "", false).is_none(), "pins are left out");
        let join = render(&json!({ "id": "6", "type": 7, "content": "", "author": { "id": "1", "username": "neo" } }), &guild(), "", false).unwrap();
        assert_eq!(join.kind, Kind::Event);
        assert!(render(&json!({ "id": "8", "type": 0, "content": "", "author": { "id": "1" }, "embeds": [{}] }), &guild(), "", false).is_none());
    }

    #[test]
    fn tokens_and_channels() {
        assert_eq!(clean_token("  \"Bot abc.def \" "), "abc.def");
        assert_eq!(clean_token("abc\n"), "abc");
        let list = json!([
            { "id": "cat2", "type": 4, "name": "Games", "position": 2 },
            { "id": "cat1", "type": 4, "name": "Info", "position": 1 },
            { "id": "v", "type": 2, "name": "Voice", "position": 0, "parent_id": "cat1" },
            { "id": "a", "type": 0, "name": "chat", "position": 1, "parent_id": "cat2" },
            { "id": "b", "type": 0, "name": "rules", "position": 0, "parent_id": "cat1" },
            { "id": "c", "type": 5, "name": "news", "position": 0 },
            { "id": "f", "type": 15, "name": "forum", "position": 3 },
        ]);
        let names: Vec<String> = text_channels(&list, "g", "Guild").into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["news", "rules", "Voice", "chat"]);
        assert!(invite_url("123").contains("client_id=123") && invite_url("123").contains("permissions=68608"));
        assert_eq!(close_reason(4014), Err(t("discord.intentOff", &[])));
        assert_eq!(close_reason(1001), Ok(Again::Later));
    }
}
