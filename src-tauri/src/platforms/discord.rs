//! Discord: one text channel of a server, read (and written to) through a bot the user
//! creates in Discord's developer portal. Discord forbids automating user accounts, so the
//! user's own login is never used.
//!
//! Reading goes through the Gateway (a websocket) with the GUILDS, GUILD_MESSAGES and
//! MESSAGE_CONTENT intents; sending and the server/channel list through the REST API.

use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use super::{report_connected, End, Session, Source, Target};
use crate::model::{Badge, Kind, Message, Part, Platform, Removal, ReplyInfo};
use crate::text::readable;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::LazyLock;
use parking_lot::Mutex;
use std::time::Duration;
use crate::ws::{Data, Socket};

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
#[derive(Clone, Debug, Serialize, PartialEq, ts_rs::TS)]
#[ts(export)]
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
    /// The bot's user id once the Gateway said hello, to tell its own messages apart.
    me: Mutex<String>,
}

impl Discord {
    pub fn new(file: PathBuf) -> Discord {
        let bot = std::fs::read(&file).ok().and_then(|d| crate::secret::unprotect(&d)).and_then(|p| serde_json::from_slice(&p).ok());
        Discord { file, bot: Mutex::new(bot), me: Mutex::new(String::new()) }
    }

    pub fn bot(&self) -> Option<Bot> {
        self.bot.lock().clone()
    }

    pub fn set_bot(&self, bot: Option<Bot>) {
        match &bot {
            None => {
                let _ = std::fs::remove_file(&self.file);
            }
            Some(b) => match crate::secret::protect(&serde_json::to_vec(b).unwrap_or_default()) {
                Some(data) => {
                    let tmp = self.file.with_extension("bin.tmp");
                    let written = std::fs::write(&tmp, data).and_then(|()| {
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
        *self.bot.lock() = bot;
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

impl Source for Discord {
    const PLATFORM: Platform = Platform::Discord;
    const NAME: &'static str = "Discord";
    type Info = Bot;

    fn target(&self, ctx: &Ctx) -> Option<Target> {
        let (id, label) = ctx.read(|s| (s.discord.base.channel.clone(), s.discord.label()));
        (self.bot().is_some() && !id.is_empty()).then_some(Target { id, label })
    }

    fn lookup(&self, _: &str) -> impl Future<Output = Result<Bot, String>> + Send {
        std::future::ready(self.bot().ok_or_else(|| t("discord.noBot", &[])))
    }

    /// One Gateway connection.
    async fn session(&self, ctx: &Ctx, target: &Target, bot: &Bot, connected: &mut bool) -> Session {
        let mut ws = Socket::open("Discord", &endpoint(GATEWAY, "IMMERSIVE_CHAT_DISCORD_GATEWAY"), &[]).await?;
        let mut room = Room { guild_id: ctx.read(|s| s.discord.guild.clone()), guild: Guild::default() };
        let mut seq: Option<u64> = None;
        let mut beat = tokio::time::interval(Duration::from_secs(3600));
        let mut acked = true;
        loop {
            let data = tokio::select! {
                d = ws.next() => d,
                _ = beat.tick() => {
                    if !acked {
                        return Err(End::Now); // a "zombied" connection: Discord says reconnect
                    }
                    acked = false;
                    ws.text(json!({ "op": 1, "d": seq }).to_string()).await?;
                    continue;
                }
            };
            let text = match data {
                Ok(Data::Text(t)) => t,
                Ok(Data::Binary(_)) => continue,
                Err(End::Lost) => return Err(ws.close_code.map_or(End::Lost, close_reason)),
                Err(e) => return Err(e),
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
                    beat = tokio::time::interval_at(tokio::time::Instant::now() + every.mul_f64(fastrand::f64()), every);
                    let properties = json!({ "os": std::env::consts::OS, "browser": "immersive-chat", "device": "immersive-chat" });
                    ws.text(json!({ "op": 2, "d": { "token": bot.token, "intents": INTENTS, "properties": properties } }).to_string()).await?;
                }
                1 => ws.text(json!({ "op": 1, "d": seq }).to_string()).await?,
                11 => acked = true,
                7 => return Err(End::Now),
                // Invalid session: wait a moment and log in again.
                9 => {
                    tokio::time::sleep(Duration::from_millis(1000 + fastrand::u64(..4000))).await;
                    return Err(End::Now);
                }
                0 => self.dispatch(ctx, target, bot, &mut room, v["t"].as_str().unwrap_or_default(), d, connected)?,
                _ => {}
            }
        }
    }
}

/// The server being read, as the Gateway described it.
struct Room {
    guild_id: String,
    guild: Guild,
}

impl Discord {
    /// One Gateway event. Ends the session when the bot cannot read the channel.
    #[expect(clippy::too_many_arguments, reason = "the session's state, passed down to keep the session short")]
    fn dispatch(&self, ctx: &Ctx, target: &Target, bot: &Bot, room: &mut Room, event: &str, d: &Value, connected: &mut bool) -> Result<(), End> {
        let here = d["channel_id"].as_str() == Some(target.id.as_str());
        let guild_id = Some(room.guild_id.as_str());
        match event {
            "READY" => {
                *self.me.lock() = d["user"]["id"].as_str().unwrap_or_default().to_string();
                if !d["guilds"].as_array().into_iter().flatten().any(|g| g["id"].as_str() == guild_id) {
                    return Err(End::Fatal(t("discord.notInServer", &[("bot", &bot.name)])));
                }
            }
            "GUILD_CREATE" if d["id"].as_str() == guild_id => {
                room.guild = Guild::from(d);
                if !room.guild.channels.contains_key(&target.id) {
                    return Err(End::Fatal(t("discord.noChannel", &[("bot", &bot.name)])));
                }
                report_connected(ctx, Platform::Discord, "Discord", &target.label, connected);
            }
            "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" if d["guild_id"].as_str() == guild_id => room.guild.update_roles(std::slice::from_ref(&d["role"])),
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "THREAD_CREATE" | "THREAD_UPDATE" => {
                if let (Some(id), Some(name)) = (d["id"].as_str(), d["name"].as_str()) {
                    room.guild.channels.insert(id.into(), name.into());
                }
            }
            "MESSAGE_CREATE" if here => {
                let me = self.me.lock().clone();
                if let Some(m) = render(d, &room.guild, &me, ctx.read(|s| s.discord.base.hide_badges)) {
                    ctx.msg(m);
                }
            }
            "MESSAGE_DELETE" if here => {
                if let Some(id) = d["id"].as_str() {
                    ctx.emit(Ev::Remove(Removal::Ids { platform: Platform::Discord, ids: vec![id.into()] }));
                }
            }
            "MESSAGE_DELETE_BULK" if here => {
                let ids = d["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect();
                ctx.emit(Ev::Remove(Removal::Ids { platform: Platform::Discord, ids }));
            }
            _ => {}
        }
        Ok(())
    }
}

/// The Gateway's close codes: some mean the user has to change something.
fn close_reason(code: u16) -> End {
    match code {
        4004 => End::Fatal(t("discord.badToken", &[])),
        4014 => End::Fatal(t("discord.intentOff", &[])),
        // Rate limited or a session problem: start over in a while.
        _ => End::Lost,
    }
}

fn send_error(status: u16, j: &Value, bot: &str) -> String {
    match (status, j["code"].as_u64().unwrap_or(0)) {
        (401, _) => t("discord.badToken", &[]),
        (403, _) | (_, 50001 | 50013) => t("discord.cannotWrite", &[("bot", bot)]),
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
            let parent = c["parent_id"].as_str().map_or(-1, pos);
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
        None => format!("https://cdn.discordapp.com/embed/avatars/{}.png", id.parse::<u64>().map_or(0, |n| (n >> 22) % 6)),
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
        7..=11 => Kind::EVENT,
        _ => return None,
    };
    let mut m = Message::new(Platform::Discord, kind, id);
    m.timestamp = snowflake_ms(id).unwrap_or(m.timestamp);
    m.login.clone_from(&login);
    m.display_name.clone_from(&name);
    m.avatar = avatar(user);
    if m.kind != Kind::Chat {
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
    m.text = parts.iter().map(Part::plain).collect();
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

static TOKEN: LazyLock<Regex> = LazyLock::new(|| crate::text::re(r"<(a?):(\w{1,32}):(\d+)>|<@!?(\d+)>|<@&(\d+)>|<#(\d+)>|<t:(-?\d+)(?::[tTdDfFR])?>|\|\|(?s:.+?)\|\|"));

/// Discord's markup → overlay parts: custom emoji become images, mentions names, spoilers
/// stay hidden (the overlay may be on stream).
fn tokenize(content: &str, d: &Value, guild: &Guild) -> Vec<Part> {
    crate::text::split_by(content, &TOKEN, |c, parts| {
        let group = |i: usize| c.get(i).map(|m| m.as_str());
        if let (Some(name), Some(id)) = (group(2), group(3)) {
            let ext = if group(1).unwrap_or_default().is_empty() { "webp?" } else { "webp?animated=true&" };
            let url = |size: u32| format!("https://cdn.discordapp.com/emojis/{id}.{ext}size={size}");
            parts.push(Part::Emote { name: format!(":{name}:"), url: url(48), url2x: url(96), provider: "discord".into(), zero_width: false });
        } else if let Some(uid) = group(4) {
            match d["mentions"].as_array().into_iter().flatten().find(|u| u["id"].as_str() == Some(uid)) {
                Some(u) => parts.push(Part::Mention { text: format!("@{}", display_name(u, &u["member"])), login: u["username"].as_str().unwrap_or_default().into() }),
                None => parts.text("@?"),
            }
        } else if group(5).is_some() {
            parts.text("@role");
        } else if let Some(ch) = group(6) {
            parts.text(&format!("#{}", guild.channels.get(ch).map_or("channel", String::as_str)));
        } else if let Some(ts) = group(7) {
            let when = ts.parse::<i64>().ok().and_then(|s| chrono::DateTime::from_timestamp(s, 0));
            parts.text(&when.map(|w| w.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default());
        } else {
            parts.text("▒▒▒▒");
        }
    })
}

/// The text of a message, for the "replying to" line.
fn plain(content: &str, d: &Value, guild: &Guild) -> String {
    tokenize(content, d, guild).iter().map(Part::plain).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guild() -> Guild {
        Guild::from(&json!({
            "roles": [{ "id": "r1", "color": 0x00ff_0000, "position": 1 }, { "id": "r2", "color": 0x0000_ff00, "position": 5 }, { "id": "r3", "color": 0, "position": 9 }],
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
        assert_eq!(m.timestamp, (1_180_000_000_000_000_000_u64 >> 22) as i64 + 1_420_070_400_000);
    }

    #[test]
    fn own_and_system_messages() {
        let mine = json!({ "id": "5", "type": 0, "content": "yo", "author": { "id": "42", "username": "mybot", "bot": true } });
        let m = render(&mine, &guild(), "42", false).unwrap();
        assert!(m.is_self && !m.mention);
        assert_eq!(m.badges.len(), 1);
        assert_eq!(render(&mine, &guild(), "42", true).unwrap().badges, vec![]);
        assert!(render(&json!({ "id": "6", "type": 6, "content": "", "author": { "id": "1" } }), &guild(), "", false).is_none(), "pins are left out");
        let join = render(&json!({ "id": "6", "type": 7, "content": "", "author": { "id": "1", "username": "neo" } }), &guild(), "", false).unwrap();
        assert_eq!(join.kind, Kind::EVENT);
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
        assert_eq!(close_reason(4014), End::Fatal(t("discord.intentOff", &[])));
        assert_eq!(close_reason(1001), End::Lost);
    }
}
