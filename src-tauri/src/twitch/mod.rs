//! Twitch: IRC chat over WebSocket, emotes (Twitch/7TV/BTTV/FFZ), badges, avatars,
//! channel point redemptions (EventSub) and sending messages.

pub mod api;
pub mod auth;
pub mod badges;
pub mod emote_sources;
pub mod eventsub;
pub mod safety;

use crate::filters::twitch_event_category;
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::irc::{self, IrcMessage};
use crate::model::{now_ms, unique_id, Badge, Delivery, Emote, Kind, Message, Platform, ReplyInfo};
use crate::text::{mentions, readable, tokenize};
use api::Helix;
use auth::User;
use futures_util::{SinkExt, StreamExt};
use safety::{Answer, Safety};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;

const IRC_URL: &str = "wss://irc-ws.chat.twitch.tv:443";
/// How long Twitch may take to confirm the JOIN before the channel name is doubted.
const JOIN_TIMEOUT: Duration = Duration::from_secs(12);
pub const MAX_MESSAGE_LENGTH: usize = 500;
/// Needed to see and decide about messages AutoMod holds back.
pub const AUTOMOD_SCOPE: &str = "moderator:manage:automod";
const BADGE_TEXT: &[&str] = &["broadcaster", "moderator", "vip", "subscriber", "founder", "staff", "partner"];

#[derive(Default)]
pub struct Data {
    pub channel: String,
    pub login: String, // empty = anonymous (read-only)
    pub user: Option<User>,
    pub state: String,
    pub userstate: HashMap<String, String>,
    pub room_id: String,
    pub third_party: HashMap<String, Emote>,
    pub user_emotes: Vec<Emote>,
    pub badges: HashMap<String, Badge>,
    pub avatars: HashMap<String, String>,
    pub avatar_queue: Vec<String>,
    pub avatar_flush_scheduled: bool,
    pub helix: Option<Helix>,
}

#[derive(Default)]
pub struct Twitch {
    pub data: Mutex<Data>,
    outgoing: Mutex<Option<mpsc::UnboundedSender<String>>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    safety: Mutex<Safety>,
}

/// Login info handed to `start`.
pub struct Login {
    pub token: String,
    pub user: User,
    pub client_id: String,
    /// Chat refused this login although the token is valid: read chat anonymously, but keep
    /// using the token for badges, emotes and profile pictures.
    pub read_only: bool,
}

enum Action {
    None,
    Pong(String),
    Reconnect,
    AuthFailed,
}

impl Twitch {
    pub fn stop(&self) {
        self.halt();
    }

    /// Stops everything. Returns the own messages Twitch has not answered yet: nobody will
    /// answer them now.
    fn halt(&self) -> Vec<Answer> {
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
        *self.outgoing.lock().unwrap() = None;
        {
            let mut d = self.data.lock().unwrap();
            d.state = "off".into();
            d.room_id.clear();
        }
        self.safety.lock().unwrap().reset_pending()
    }

    pub fn can_send(&self) -> bool {
        let d = self.data.lock().unwrap();
        d.state == "connected" && !d.login.is_empty()
    }

    pub fn channel(&self) -> String {
        self.data.lock().unwrap().channel.clone()
    }

    pub fn start(self: &Arc<Self>, ctx: Ctx, login: Option<Login>) {
        for a in self.halt() {
            deliver(&ctx, a);
        }
        let s = ctx.settings();
        let channel = if s.twitch.channel.is_empty() { login.as_ref().map(|l| l.user.login.clone()).unwrap_or_default() } else { s.twitch.channel.clone() };
        {
            let mut d = self.data.lock().unwrap();
            d.channel = channel.clone();
            d.login = login.as_ref().filter(|l| !l.read_only).map(|l| l.user.login.to_lowercase()).unwrap_or_default();
            d.user = login.as_ref().map(|l| l.user.clone());
            d.helix = login.as_ref().filter(|l| !l.client_id.is_empty()).map(|l| Helix { client_id: l.client_id.clone(), token: l.token.clone() });
            d.userstate.clear();
        }
        if channel.is_empty() {
            ctx.status(Platform::Twitch, "off", "", "");
            return;
        }
        let me = self.clone();
        let token = login.filter(|l| !l.read_only).map(|l| l.token).unwrap_or_default();
        let task = tokio::spawn(async move { me.run(ctx, channel, token).await });
        self.tasks.lock().unwrap().push(task);
    }

    fn set_state(&self, ctx: &Ctx, state: &str) {
        let channel = {
            let mut d = self.data.lock().unwrap();
            d.state = state.into();
            d.channel.clone()
        };
        ctx.status(Platform::Twitch, state, "", channel);
    }

    async fn run(self: Arc<Self>, ctx: Ctx, channel: String, token: String) {
        let mut retries: u32 = 0;
        let mut wake = crate::power::subscribe();
        // The "does this channel exist?" notice is shown once, not after every reconnect.
        let mut told_no_join = false;
        loop {
            self.set_state(&ctx, "connecting");
            let mut auth_failed = false;
            match crate::http::ws_connect(IRC_URL).await {
                Ok(ws) => {
                    let (mut write, mut read) = ws.split();
                    let login = self.data.lock().unwrap().login.clone();
                    let mut hello = vec!["CAP REQ :twitch.tv/tags twitch.tv/commands".to_string()];
                    if !login.is_empty() && !token.is_empty() {
                        hello.push(format!("PASS oauth:{token}"));
                        hello.push(format!("NICK {login}"));
                    } else {
                        hello.push(format!("NICK justinfan{}", fastrand::u32(10000..90000)));
                    }
                    hello.push(format!("JOIN #{channel}"));
                    let mut ok = true;
                    for l in hello {
                        if write.send(WsMessage::Text(format!("{l}\r\n").into())).await.is_err() {
                            ok = false;
                        }
                    }
                    let (otx, mut orx) = mpsc::unbounded_channel::<String>();
                    *self.outgoing.lock().unwrap() = Some(otx);
                    let mut ping = tokio::time::interval(Duration::from_secs(30));
                    ping.tick().await;
                    let mut sweep = tokio::time::interval(Duration::from_secs(2));
                    // Set when we pinged; any incoming data clears it. Still set at the next
                    // tick = no answer for 30 s = dead socket (common after Wi-Fi drops).
                    let mut ping_open = false;
                    // Twitch does not answer a JOIN for a channel that does not exist: no
                    // error, nothing. Without this the status would say "connecting" forever.
                    let join_deadline = tokio::time::sleep(JOIN_TIMEOUT);
                    tokio::pin!(join_deadline);
                    let mut join_checked = false;
                    while ok && !orx.is_closed() {
                        tokio::select! {
                            _ = &mut join_deadline, if !join_checked => {
                                join_checked = true;
                                if self.data.lock().unwrap().state != "connected" {
                                    log::warn!("Twitch: no answer to JOIN #{channel}");
                                    ctx.status(Platform::Twitch, "error", t("twitch.noJoinShort", &[("channel", &channel)]), channel.clone());
                                    if !told_no_join {
                                        told_no_join = true;
                                        ctx.system(Platform::Twitch, t("twitch.noJoin", &[("channel", &channel)]));
                                    }
                                }
                            }
                            frame = read.next() => match frame {
                                Some(Ok(WsMessage::Text(t))) => {
                                    ping_open = false;
                                    let mut reconnect = false;
                                    for line in t.as_str().split("\r\n").filter(|l| !l.is_empty()) {
                                        match self.handle(&ctx, line) {
                                            Action::Pong(p) => { let _ = write.send(WsMessage::Text(format!("PONG :{p}\r\n").into())).await; }
                                            Action::Reconnect => { reconnect = true; retries = 0; }
                                            Action::AuthFailed => { auth_failed = true; reconnect = true; }
                                            Action::None => {}
                                        }
                                        if self.data.lock().unwrap().state == "connected" { retries = 0; }
                                    }
                                    if reconnect { break; }
                                }
                                Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break,
                                _ => {}
                            },
                            Some(out) = orx.recv() => {
                                if write.send(WsMessage::Text(format!("{out}\r\n").into())).await.is_err() { break; }
                            },
                            _ = ping.tick() => {
                                if ping_open { log::warn!("Twitch: no answer to PING, reconnecting"); break; }
                                ping_open = true;
                                let _ = write.send(WsMessage::Text("PING :keepalive\r\n".into())).await;
                            }
                            _ = sweep.tick() => {
                                let answers = self.safety.lock().unwrap().sweep(Instant::now());
                                for a in answers { deliver(&ctx, a); }
                            }
                            Ok(()) = wake.recv() => {
                                log::info!("Twitch: reconnecting after wake-up");
                                retries = 0;
                                break;
                            }
                        }
                    }
                    *self.outgoing.lock().unwrap() = None;
                    let lost = self.safety.lock().unwrap().reset_pending();
                    for a in lost { deliver(&ctx, a); }
                }
                Err(e) => log::warn!("Twitch: {e}"),
            }
            if auth_failed {
                self.set_state(&ctx, "error");
                ctx.emit(Ev::TwitchAuthFailed);
                return;
            }
            self.set_state(&ctx, "disconnected");
            let delay = Duration::from_millis((1000u64 << retries.min(5)).min(30_000) + fastrand::u64(0..500));
            retries += 1;
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                Ok(()) = wake.recv() => { retries = 0; }
            }
        }
    }

    fn handle(self: &Arc<Self>, ctx: &Ctx, line: &str) -> Action {
        let Some(m) = irc::parse_line(line) else { return Action::None };
        match m.command.as_str() {
            "PING" => return Action::Pong(if m.param(0).is_empty() { "tmi.twitch.tv".into() } else { m.param(0).into() }),
            "RECONNECT" => return Action::Reconnect,
            "JOIN" => {
                let nick = m.nick.clone().unwrap_or_default();
                let (login, channel, was) = {
                    let d = self.data.lock().unwrap();
                    (d.login.clone(), d.channel.clone(), d.state.clone())
                };
                if nick == login || nick.starts_with("justinfan") {
                    self.set_state(ctx, "connected");
                    if was != "connected" {
                        let key = if login.is_empty() { "twitch.connectedReadOnly" } else { "twitch.connected" };
                        ctx.system(Platform::Twitch, t(key, &[("channel", &channel)]));
                    }
                }
            }
            "ROOMSTATE" => {
                let rid = m.tag("room-id").to_string();
                let changed = {
                    let mut d = self.data.lock().unwrap();
                    if !rid.is_empty() && d.room_id != rid {
                        d.room_id = rid.clone();
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    self.load_room(ctx.clone(), rid);
                }
            }
            "USERSTATE" | "GLOBALUSERSTATE" => {
                {
                    let mut d = self.data.lock().unwrap();
                    for (k, v) in &m.tags {
                        if k != "id" {
                            d.userstate.insert(k.clone(), v.clone());
                        }
                    }
                }
                if m.command == "USERSTATE" {
                    let answer = self.safety.lock().unwrap().on_userstate(m.tag("id"), Instant::now());
                    if let Some(a) = answer {
                        deliver(ctx, a);
                    }
                }
            }
            "PRIVMSG" => {
                let msg = self.render_irc(&m, Kind::Chat);
                ctx.msg(msg);
            }
            "USERNOTICE" => {
                let mut msg = self.render_irc(&m, Kind::Event);
                msg.system = m.tag("system-msg").to_string();
                msg.event_category = Some(twitch_event_category(m.tag("msg-id")).into());
                ctx.msg(msg);
            }
            "CLEARCHAT" => {
                let login = m.param(1).to_lowercase();
                ctx.emit(Ev::Remove(crate::model::Removal {
                    platform: Some(Platform::Twitch),
                    all: login.is_empty(),
                    login: Some(login).filter(|l| !l.is_empty()),
                    ids: None,
                }));
            }
            "CLEARMSG" => ctx.emit(Ev::Remove(crate::model::Removal {
                platform: Some(Platform::Twitch),
                ids: Some(vec![m.tag("target-msg-id").to_string()]),
                ..Default::default()
            })),
            "NOTICE" => {
                let text = m.param(1);
                if text.to_lowercase().contains("login authentication failed") || text.to_lowercase().contains("improperly formatted auth") {
                    return Action::AuthFailed;
                }
                let answer = self.safety.lock().unwrap().on_notice(m.tag("msg-id"), text, Instant::now());
                if let Some(a) = answer {
                    deliver(ctx, a); // shown on the message itself
                } else if !text.is_empty() {
                    ctx.system(Platform::Twitch, format!("Twitch: {text}"));
                }
            }
            _ => {}
        }
        Action::None
    }

    fn badge_list(&self, d: &Data, raw: &[(String, String)], hide: bool) -> Vec<Badge> {
        if hide {
            return vec![];
        }
        raw.iter()
            .filter_map(|(set, ver)| {
                // Helix (with login) → built-in global images → a letter for the important ones.
                d.badges
                    .get(&format!("{set}/{ver}"))
                    .cloned()
                    .or_else(|| badges::fallback(set, ver))
                    .or_else(|| BADGE_TEXT.contains(&set.as_str()).then(|| Badge::text_only(set, set)))
            })
            .collect()
    }

    fn avatar(self: &Arc<Self>, d: &mut Data, login: &str) -> String {
        if login.is_empty() {
            return String::new();
        }
        if let Some(a) = d.avatars.get(login) {
            return a.clone();
        }
        if d.helix.is_some() {
            if d.avatars.len() > 5000 {
                d.avatars.clear(); // a very long, very busy stream: start the cache over
            }
            d.avatars.insert(login.to_string(), String::new()); // don't ask twice
            d.avatar_queue.push(login.to_string());
            if !d.avatar_flush_scheduled {
                d.avatar_flush_scheduled = true;
                let me = self.clone();
                tokio::spawn(async move { me.flush_avatars().await });
            }
        }
        String::new()
    }

    async fn flush_avatars(self: Arc<Self>) {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let (logins, helix) = {
            let mut d = self.data.lock().unwrap();
            d.avatar_flush_scheduled = false;
            let n = d.avatar_queue.len().min(100);
            (d.avatar_queue.drain(..n).collect::<Vec<_>>(), d.helix.clone())
        };
        let (Some(helix), false) = (helix, logins.is_empty()) else { return };
        match helix.avatars(&logins).await {
            Ok(found) => {
                let ctx_tx = AVATAR_SINK.lock().unwrap().clone();
                let mut d = self.data.lock().unwrap();
                for (login, url) in found {
                    d.avatars.insert(login.clone(), url.clone());
                    if let Some(tx) = &ctx_tx {
                        let _ = tx.send(Ev::Avatar { platform: Platform::Twitch, login, url });
                    }
                }
            }
            Err(e) => log::warn!("{e}"),
        }
    }

    fn render_irc(self: &Arc<Self>, m: &IrcMessage, kind: Kind) -> Message {
        let (action, text) = irc::parse_action(m.param(1));
        let login = if m.tag("login").is_empty() { m.nick.clone().unwrap_or_default() } else { m.tag("login").to_string() }.to_lowercase();
        let ranges = irc::parse_emotes_tag(m.tag("emotes"));
        let badges_raw = irc::parse_badges_tag(m.tag("badges"));
        let settings = *SETTINGS_VIEW.lock().unwrap();
        let mut d = self.data.lock().unwrap();
        let mut msg = Message::new(Platform::Twitch, kind, if m.tag("id").is_empty() { unique_id("tw") } else { m.tag("id").to_string() });
        msg.display_name = if m.tag("display-name").is_empty() { login.clone() } else { m.tag("display-name").to_string() };
        msg.color = readable(m.tag("color"), &login);
        msg.badges = self.badge_list(&d, &badges_raw, settings.as_ref().is_some_and(|s| s.0));
        msg.parts = if text.is_empty() { vec![] } else { tokenize(&text, &ranges, &d.third_party) };
        msg.action = action;
        msg.timestamp = m.tag("tmi-sent-ts").parse().unwrap_or_else(|_| now_ms());
        msg.is_self = !d.login.is_empty() && login == d.login;
        msg.mention = settings.as_ref().is_some_and(|s| s.1) && !msg.is_self && !d.login.is_empty() && mentions(&text, &d.login);
        msg.first_message = m.tag("first-msg") == "1";
        msg.highlighted = m.tag("msg-id") == "highlighted-message";
        if !m.tag("reply-parent-msg-id").is_empty() {
            msg.reply = Some(ReplyInfo {
                parent_id: m.tag("reply-parent-msg-id").into(),
                parent_login: m.tag("reply-parent-user-login").into(),
                parent_display_name: if m.tag("reply-parent-display-name").is_empty() { m.tag("reply-parent-user-login").into() } else { m.tag("reply-parent-display-name").into() },
                parent_body: m.tag("reply-parent-msg-body").into(),
            });
        }
        msg.avatar = self.avatar(&mut d, &login);
        msg.login = login;
        msg.text = text;
        msg.can_reply = kind == Kind::Chat;
        msg
    }

    fn load_room(self: &Arc<Self>, ctx: Ctx, room_id: String) {
        let me = self.clone();
        let task = tokio::spawn(async move {
            let s = ctx.settings();
            let (helix, user) = {
                let d = me.data.lock().unwrap();
                (d.helix.clone(), d.user.clone())
            };
            let third = emote_sources::load(&room_id, &s.providers);
            let extra = async {
                match (&helix, &user) {
                    (Some(h), Some(u)) => {
                        let (b, e) = tokio::join!(h.badges(&room_id), h.user_emotes(&u.user_id, &room_id));
                        (Some(b), e.map_err(|e| log::warn!("{e}")).ok())
                    }
                    _ => (None, None),
                }
            };
            let ((third, errors), (badges, emotes)) = tokio::join!(third, extra);
            if !errors.is_empty() {
                log::warn!("emote sources: {}", errors.join("; "));
            }
            {
                let mut d = me.data.lock().unwrap();
                if d.room_id != room_id {
                    return;
                }
                d.third_party = third;
                if let Some(b) = badges {
                    d.badges = b;
                }
                if let Some(e) = emotes {
                    d.user_emotes = e;
                }
            }
            ctx.emit(Ev::Emotes);
            // Channel points: only the broadcaster may read their own redemptions.
            // AutoMod's held messages: the broadcaster and the moderators.
            let (Some(h), Some(u)) = (helix, user) else { return };
            let has = |scope: &str| u.scopes.iter().any(|x| x == scope);
            let own = u.user_id == room_id;
            let mut subs = eventsub::Subs::default();
            if s.twitch.redemptions && own {
                if has("channel:read:redemptions") {
                    subs.redemptions = true;
                } else {
                    ctx.system(Platform::Twitch, t("twitch.redemptionScope", &[]));
                }
            }
            if s.twitch.automod && (own || me.is_moderator()) {
                if has(AUTOMOD_SCOPE) {
                    subs.automod = Some(u.user_id.clone());
                } else {
                    ctx.system(Platform::Twitch, t("twitch.automodScope", &[]));
                }
            }
            if subs.any() {
                let t = tokio::spawn(eventsub::run(ctx.clone(), h, room_id.clone(), me.clone(), subs));
                me.tasks.lock().unwrap().push(t);
            }
        });
        self.tasks.lock().unwrap().push(task);
    }

    /// The logged-in user moderates this channel (as Twitch said when joining).
    fn is_moderator(&self) -> bool {
        let d = self.data.lock().unwrap();
        let badges = d.userstate.get("badges").map(String::as_str).unwrap_or("");
        d.userstate.get("mod").is_some_and(|m| m == "1") || irc::parse_badges_tag(badges).iter().any(|(set, _)| matches!(set.as_str(), "broadcaster" | "moderator"))
    }

    /// Allow or deny a message AutoMod holds back.
    pub async fn automod_decide(&self, msg_id: &str, allow: bool) -> Result<(), String> {
        let (helix, user) = {
            let d = self.data.lock().unwrap();
            (d.helix.clone(), d.user.clone())
        };
        let (Some(helix), Some(user)) = (helix, user) else { return Err(t("send.notLoggedIn", &[])) };
        helix.automod_decide(&user.user_id, msg_id, allow).await.map_err(|e| {
            let key = match e.split(':').next().unwrap_or_default() {
                "404" => "held.gone",
                "403" => "held.notModerator",
                "401" => "twitch.automodScope",
                _ => "held.failed",
            };
            log::warn!("AutoMod decision: {e}");
            t(key, &[("detail", &e)])
        })
    }

    /// Broadcaster, moderators and VIPs get Twitch's higher limit (100 per 30 s).
    fn privileged(&self) -> bool {
        let d = self.data.lock().unwrap();
        let badges = d.userstate.get("badges").map(String::as_str).unwrap_or("");
        d.userstate.get("mod").is_some_and(|m| m == "1")
            || irc::parse_badges_tag(badges).iter().any(|(set, _)| matches!(set.as_str(), "broadcaster" | "moderator" | "vip"))
    }

    /// Emotes for the picker / autocomplete: channel first, then the user's Twitch emotes, then globals.
    pub fn emote_list(&self) -> Vec<Emote> {
        let d = self.data.lock().unwrap();
        let mut seen = std::collections::HashSet::new();
        let mut list: Vec<Emote> = d.user_emotes.iter().chain(d.third_party.values()).filter(|e| seen.insert(e.name.clone())).cloned().collect();
        let rank = |s: &str| match s {
            "channel" => 0,
            "other" => 1,
            _ => 2,
        };
        list.sort_by_key(|e| rank(&e.scope));
        list
    }

    /// Third-party emote by name, used to render redemption texts.
    pub fn tokenize_plain(&self, text: &str) -> Vec<crate::model::Part> {
        tokenize(text, &[], &self.data.lock().unwrap().third_party)
    }

    /// Send a chat message and show it right away (Twitch does not echo own messages).
    pub fn send(&self, ctx: &Ctx, text: &str, parent: Option<Message>) -> Result<(), String> {
        let (login, state) = {
            let d = self.data.lock().unwrap();
            (d.login.clone(), d.state.clone())
        };
        if login.is_empty() {
            return Err(t("send.notLoggedIn", &[]));
        }
        if state != "connected" {
            return Err(t("send.noConnection", &[]));
        }
        let (action, body) = validate_outgoing(&crate::emoji::replace_shortcodes(text))?;
        let privileged = self.privileged();
        self.safety.lock().unwrap().check(&format!("{action}{body}"), privileged, Instant::now())?;
        let payload = if action { format!("\u{1}ACTION {body}\u{1}") } else { body.clone() };
        let channel = self.channel();
        let tags = parent.as_ref().map(|p| format!("@reply-parent-msg-id={} ", irc::escape_tag(&p.id))).unwrap_or_default();
        let line = format!("{tags}PRIVMSG #{channel} :{payload}");
        let tx = self.outgoing.lock().unwrap().clone().ok_or_else(|| t("send.noConnection", &[]))?;
        tx.send(line).map_err(|_| t("send.noConnection", &[]))?;
        let local_id = unique_id("self");
        self.safety.lock().unwrap().sent(&local_id, Instant::now());

        // local echo
        let s = ctx.settings();
        let d = self.data.lock().unwrap();
        let mut named = d.third_party.clone();
        for e in &d.user_emotes {
            named.insert(e.name.clone(), e.clone());
        }
        let us = &d.userstate;
        let mut msg = Message::new(Platform::Twitch, Kind::Chat, local_id);
        msg.delivery = Some("pending".into());
        msg.login = login.clone();
        msg.display_name = us.get("display-name").cloned().filter(|x| !x.is_empty()).unwrap_or(login.clone());
        msg.color = readable(us.get("color").map(String::as_str).unwrap_or(""), &login);
        msg.badges = self.badge_list(&d, &irc::parse_badges_tag(us.get("badges").map(String::as_str).unwrap_or("")), s.twitch.hide_badges);
        msg.parts = tokenize(&body, &[], &named);
        msg.text = body;
        msg.action = action;
        msg.is_self = true;
        msg.avatar = d.avatars.get(&login).cloned().unwrap_or_default();
        msg.reply = parent.map(|p| ReplyInfo { parent_id: p.id, parent_login: p.login, parent_display_name: p.display_name, parent_body: p.text });
        drop(d);
        ctx.msg(msg);
        Ok(())
    }
}

fn deliver(ctx: &Ctx, a: Answer) {
    ctx.emit(Ev::Delivery(match a {
        Answer::Accepted(id, new_id) => Delivery { id, new_id, state: "sent".into(), reason: None },
        Answer::Refused(id, reason) => Delivery { id, new_id: None, state: "rejected".into(), reason: Some(reason) },
    }));
}

/// Checks and normalises an outgoing message. Returns (is_action, body).
pub fn validate_outgoing(text: &str) -> Result<(bool, String), String> {
    // Line breaks would end the IRC line; other control characters have no place in chat either.
    let mut body: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string();
    if body.is_empty() {
        return Err(t("send.empty", &[]));
    }
    let mut action = false;
    let lower = body.to_lowercase();
    if lower.starts_with("/me ") {
        action = true;
        body = body[4..].trim().to_string();
        if body.is_empty() {
            return Err(t("send.empty", &[]));
        }
    } else if body.starts_with('/') && !body.starts_with("//") {
        return Err(t("send.noCommands", &[]));
    }
    if body.chars().count() > MAX_MESSAGE_LENGTH {
        return Err(t("send.tooLong", &[("max", &MAX_MESSAGE_LENGTH.to_string())]));
    }
    Ok((action, body))
}

/// (hide_badges, highlight_mentions) – updated by the app whenever settings change,
/// so rendering in the IRC loop doesn't need to lock the settings.
pub static SETTINGS_VIEW: Mutex<Option<(bool, bool)>> = Mutex::new(None);
/// Where avatar updates go (set once at startup).
pub static AVATAR_SINK: Mutex<Option<mpsc::UnboundedSender<Ev>>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outgoing_validation() {
        assert_eq!(validate_outgoing("hello\nworld").unwrap(), (false, "hello world".into()));
        assert_eq!(validate_outgoing("a\r\nJOIN #x\u{0}b").unwrap(), (false, "a  JOIN #x b".into()));
        assert_eq!(validate_outgoing("/ME waves").unwrap(), (true, "waves".into()));
        assert!(validate_outgoing("/me   ").is_err());
        assert_eq!(validate_outgoing("/me waves").unwrap(), (true, "waves".into()));
        assert!(validate_outgoing("/ban x").is_err());
        assert!(validate_outgoing("   ").is_err());
        assert!(validate_outgoing(&"x".repeat(501)).is_err());
        assert!(validate_outgoing(&"ä".repeat(500)).is_ok());
    }

    #[test]
    fn renders_privmsg() {
        let tw = Arc::new(Twitch::default());
        tw.data.lock().unwrap().login = "me".into();
        let m = irc::parse_line("@display-name=Foo;color=#123456;emotes=25:0-4;id=m1;tmi-sent-ts=1000;badges=subscriber/6;reply-parent-msg-id=p1;reply-parent-user-login=me :foo!foo@foo.tmi.twitch.tv PRIVMSG #c :Kappa hi @me").unwrap();
        let r = tw.render_irc(&m, Kind::Chat);
        assert_eq!(r.display_name, "Foo");
        assert_eq!(r.timestamp, 1000);
        assert_eq!(r.badges[0].set, "subscriber");
        assert!(r.badges[0].url.is_some(), "anonymous chat still gets badge images");
        assert!(r.reply.is_some());
        assert!(r.can_reply);
        assert!(matches!(r.parts[0], crate::model::Part::Emote { .. }));
    }
}
