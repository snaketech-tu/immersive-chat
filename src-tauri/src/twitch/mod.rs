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
use crate::model::{SourceState, EmoteScope, Delivery, now_ms, unique_id, Badge, DeliveryUpdate, Emote, Kind, Message, Platform, Removal, ReplyInfo};
use crate::text::{mentions, readable, tokenize};
use api::Helix;
use auth::User;
use safety::{Answer, Safety};
use std::collections::HashMap;
use std::sync::Arc;
use parking_lot::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use crate::platforms::{End, Session};
use crate::ws::{self, Socket};
use tokio_tungstenite::tungstenite::Message as WsMessage;

const IRC_URL: &str = "wss://irc-ws.chat.twitch.tv:443";
/// How long Twitch may take to confirm the JOIN before the channel name is doubted.
const JOIN_TIMEOUT: Duration = Duration::from_secs(12);
pub const MAX_MESSAGE_LENGTH: usize = 500;
/// Needed to see and decide about messages AutoMod holds back.
pub const AUTOMOD_SCOPE: &str = "moderator:manage:automod";
/// Needed for /ban, /unban and /timeout from the reply box.
pub const BAN_SCOPE: &str = "moderator:manage:banned_users";
/// Needed for /clear from the reply box.
pub const CLEAR_SCOPE: &str = "moderator:manage:chat_messages";
/// Twitch's longest timeout: two weeks.
const MAX_TIMEOUT_SECS: u64 = 1_209_600;
const BADGE_TEXT: &[&str] = &["broadcaster", "moderator", "vip", "subscriber", "founder", "staff", "partner"];

#[derive(Default)]
pub struct Data {
    pub channel: String,
    pub login: String, // empty = anonymous (read-only)
    pub user: Option<User>,
    pub state: SourceState,
    pub userstate: HashMap<String, String>,
    pub room_id: String,
    /// The room that `third_party` and `badges` belong to (`room_id` is empty while stopped).
    pub assets_room: String,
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

/// The pause before try number `n` + 1 to load something: 30 s, doubling up to 10 minutes.
fn retry_pause(n: u32) -> Duration {
    Duration::from_secs((30u64 << n.saturating_sub(1).min(5)).min(600))
}

/// Something that needs a login: still to be loaded, or done (loaded, refused or no login).
enum Load<T> {
    Missing,
    Done(T),
}

impl<T: Default> Load<T> {
    /// Takes over an answer. Returns whether another try is worth it.
    fn take(&mut self, answer: Option<Result<T, String>>) -> bool {
        match answer {
            Some(Ok(v)) => *self = Load::Done(v),
            Some(Err(e)) => {
                log::warn!("{e}");
                if api::refused(&e) {
                    *self = Load::Done(T::default());
                }
            }
            None => {}
        }
        matches!(self, Load::Missing)
    }
}

/// Emotes and badges of one room, each loaded on its own.
struct RoomAssets {
    login: Option<(Helix, User)>,
    lists: emote_sources::Lists,
    global_badges: Load<HashMap<String, Badge>>,
    badges: Load<HashMap<String, Badge>>,
    emotes: Load<Vec<Emote>>,
}

/// Runs a request that is still needed.
async fn ask<T, R>(part: &Load<T>, request: Option<impl std::future::Future<Output = R>>) -> Option<R> {
    match (part, request) {
        (Load::Missing, Some(r)) => Some(r.await),
        _ => None,
    }
}

impl RoomAssets {
    fn new(providers: &crate::settings::Providers, login: Option<(Helix, User)>) -> RoomAssets {
        fn part<T: Default>(login: bool) -> Load<T> {
            if login { Load::Missing } else { Load::Done(T::default()) }
        }
        let has = login.is_some();
        RoomAssets { lists: emote_sources::Lists::new(providers), login, global_badges: part(has), badges: part(has), emotes: part(has) }
    }

    /// Loads what is missing into `tw`. Returns how much failed and is worth another try; None
    /// when `tw` is in another room by now.
    async fn load(&mut self, tw: &Twitch, room_id: &str) -> Option<usize> {
        let login = self.login.as_ref();
        let (errors, global, channel, emotes) = tokio::join!(
            self.lists.load(room_id),
            ask(&self.global_badges, login.map(|(h, _)| h.badges(None))),
            ask(&self.badges, login.map(|(h, _)| h.badges(Some(room_id)))),
            ask(&self.emotes, login.map(|(h, u)| h.user_emotes(&u.user_id, room_id))),
        );
        if !errors.is_empty() {
            log::warn!("emote sources: {}", errors.join("; "));
        }
        let again = [self.global_badges.take(global), self.badges.take(channel), self.emotes.take(emotes)];
        let mut d = tw.data.lock();
        if d.room_id != room_id {
            return None;
        }
        self.show(&mut d, room_id);
        Some(errors.len() + again.into_iter().filter(|a| *a).count())
    }

    /// What is still missing keeps what the same room had before a restart.
    fn show(&self, d: &mut Data, room_id: &str) {
        if d.assets_room != room_id {
            d.assets_room = room_id.into();
            d.third_party.clear();
            d.badges.clear();
            d.user_emotes.clear();
        }
        d.third_party = self.lists.by_name(&d.third_party);
        let mut badges = HashMap::new();
        if let Load::Done(b) = &self.global_badges {
            badges.clone_from(b);
        }
        let missing = matches!(self.global_badges, Load::Missing) || matches!(self.badges, Load::Missing);
        if missing || self.login.is_none() {
            badges.extend(std::mem::take(&mut d.badges));
        }
        if let Load::Done(b) = &self.badges {
            badges.extend(b.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        d.badges = badges;
        if let Load::Done(e) = &self.emotes {
            d.user_emotes.clone_from(e);
        }
    }
}

impl Twitch {
    /// Stops everything. Returns the own messages Twitch has not answered yet: nobody will
    /// answer them now.
    pub fn stop(&self) -> Vec<Answer> {
        for t in self.tasks.lock().drain(..) {
            t.abort();
        }
        *self.outgoing.lock() = None;
        {
            let mut d = self.data.lock();
            d.state = SourceState::Off;
            d.room_id.clear();
        }
        self.safety.lock().reset_pending()
    }

    pub fn can_send(&self) -> bool {
        let d = self.data.lock();
        d.state == SourceState::Connected && !d.login.is_empty()
    }

    pub fn channel(&self) -> String {
        self.data.lock().channel.clone()
    }

    pub fn start(self: &Arc<Self>, ctx: Ctx, login: Option<Login>) {
        for a in self.stop() {
            deliver(&ctx, a);
        }
        let s = ctx.settings();
        let channel = if s.twitch.channel.is_empty() { login.as_ref().map(|l| l.user.login.clone()).unwrap_or_default() } else { s.twitch.channel.clone() };
        {
            let mut d = self.data.lock();
            d.channel.clone_from(&channel);
            d.login = login.as_ref().filter(|l| !l.read_only).map(|l| l.user.login.to_lowercase()).unwrap_or_default();
            d.user = login.as_ref().map(|l| l.user.clone());
            d.helix = login.as_ref().filter(|l| !l.client_id.is_empty()).map(|l| Helix { client_id: l.client_id.clone(), token: l.token.clone() });
            d.userstate.clear();
        }
        if channel.is_empty() {
            ctx.status(Platform::Twitch, SourceState::Off, "", "");
            return;
        }
        let me = Arc::clone(self);
        let token = login.filter(|l| !l.read_only).map(|l| l.token).unwrap_or_default();
        let task = tokio::spawn(async move { me.run(ctx, channel, token).await });
        self.tasks.lock().push(task);
    }

    fn set_state(&self, ctx: &Ctx, state: SourceState) {
        let channel = {
            let mut d = self.data.lock();
            d.state = state;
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
            self.set_state(&ctx, SourceState::Connecting);
            let Err(end) = self.session(&ctx, &channel, &token, &mut told_no_join).await;
            *self.outgoing.lock() = None;
            for a in self.safety.lock().reset_pending() {
                deliver(&ctx, a);
            }
            match end {
                End::Fatal(_) => {
                    self.set_state(&ctx, SourceState::Error);
                    ctx.emit(Ev::TwitchAuthFailed);
                    return;
                }
                End::Now => retries = 0,
                _ if self.data.lock().state == SourceState::Connected => retries = 0,
                _ => {}
            }
            self.set_state(&ctx, SourceState::Disconnected);
            let delay = Duration::from_millis((1000u64 << retries.min(5)).min(30_000) + fastrand::u64(0..500));
            retries += 1;
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                Ok(()) = wake.recv() => retries = 0,
            }
        }
    }

    /// One IRC connection. A refused login ends it as `Fatal`.
    async fn session(self: &Arc<Self>, ctx: &Ctx, channel: &str, token: &str, told_no_join: &mut bool) -> Session {
        let mut ws = Socket::open("Twitch", IRC_URL, &[]).await?;
        // Any data answers the PING; none for 30 s means a dead socket (common after Wi-Fi drops).
        ws.keepalive(Duration::from_secs(30), WsMessage::Text("PING :keepalive\r\n".into()), 1);
        let login = self.data.lock().login.clone();
        let mut hello = vec!["CAP REQ :twitch.tv/tags twitch.tv/commands".to_string()];
        if login.is_empty() || token.is_empty() {
            hello.push(format!("NICK justinfan{}", fastrand::u32(10000..90000)));
        } else {
            hello.extend([format!("PASS oauth:{token}"), format!("NICK {login}")]);
        }
        hello.push(format!("JOIN #{channel}"));
        for line in hello {
            ws.text(format!("{line}\r\n")).await?;
        }
        let (otx, mut orx) = mpsc::unbounded_channel::<String>();
        *self.outgoing.lock() = Some(otx);
        let mut sweep = tokio::time::interval(Duration::from_secs(2));
        // Twitch does not answer a JOIN for a channel that does not exist: no error, nothing.
        // Without this the status would say "connecting" forever.
        let join_deadline = tokio::time::sleep(JOIN_TIMEOUT);
        tokio::pin!(join_deadline);
        let mut join_checked = false;
        loop {
            tokio::select! {
                () = &mut join_deadline, if !join_checked => {
                    join_checked = true;
                    self.check_join(ctx, channel, told_no_join);
                }
                d = ws.next() => {
                    let ws::Data::Text(text) = d? else { continue };
                    for line in text.split("\r\n").filter(|l| !l.is_empty()) {
                        match self.handle(ctx, line) {
                            Action::Pong(p) => ws.text(format!("PONG :{p}\r\n")).await?,
                            Action::Reconnect => return Err(End::Now),
                            Action::AuthFailed => return Err(End::Fatal(String::new())),
                            Action::None => {}
                        }
                    }
                }
                out = orx.recv() => ws.text(format!("{}\r\n", out.ok_or(End::Lost)?)).await?,
                _ = sweep.tick() => {
                    for a in self.safety.lock().sweep(Instant::now()) {
                        deliver(ctx, a);
                    }
                }
            }
        }
    }

    fn check_join(&self, ctx: &Ctx, channel: &str, told: &mut bool) {
        if self.data.lock().state == SourceState::Connected {
            return;
        }
        log::warn!("Twitch: no answer to JOIN #{channel}");
        ctx.status(Platform::Twitch, SourceState::Error, t("twitch.noJoinShort", &[("channel", channel)]), channel);
        if !*told {
            *told = true;
            ctx.system(Platform::Twitch, t("twitch.noJoin", &[("channel", channel)]));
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
                    let d = self.data.lock();
                    (d.login.clone(), d.channel.clone(), d.state)
                };
                if nick == login || nick.starts_with("justinfan") {
                    self.set_state(ctx, SourceState::Connected);
                    if was != SourceState::Connected {
                        let key = if login.is_empty() { "twitch.connectedReadOnly" } else { "twitch.connected" };
                        ctx.system(Platform::Twitch, t(key, &[("channel", &channel)]));
                    }
                }
            }
            "ROOMSTATE" => {
                let rid = m.tag("room-id");
                if !rid.is_empty() && std::mem::replace(&mut self.data.lock().room_id, rid.into()) != rid {
                    self.load_room(ctx.clone(), rid.into());
                }
            }
            "USERSTATE" | "GLOBALUSERSTATE" => {
                self.data.lock().userstate.extend(m.tags.iter().filter(|(k, _)| *k != "id").map(|(k, v)| (k.clone(), v.clone())));
                if m.command == "USERSTATE" {
                    let answer = self.safety.lock().on_userstate(m.tag("id"), Instant::now());
                    if let Some(a) = answer {
                        deliver(ctx, a);
                    }
                }
            }
            "PRIVMSG" => ctx.msg(self.render_irc(&m, Kind::Chat)),
            "USERNOTICE" => {
                let mut msg = self.render_irc(&m, Kind::Event { event_category: twitch_event_category(m.tag("msg-id")) });
                msg.system = m.tag("system-msg").to_string();
                ctx.msg(msg);
            }
            "CLEARCHAT" => {
                let login = m.param(1).to_lowercase();
                let platform = Platform::Twitch;
                ctx.emit(Ev::Remove(if login.is_empty() { Removal::All { platform } } else { Removal::User { platform, login } }));
            }
            "CLEARMSG" => ctx.emit(Ev::Remove(Removal::Ids { platform: Platform::Twitch, ids: vec![m.tag("target-msg-id").to_string()] })),
            "NOTICE" => {
                let text = m.param(1);
                let lower = text.to_lowercase();
                if lower.contains("login authentication failed") || lower.contains("improperly formatted auth") {
                    return Action::AuthFailed;
                }
                let answer = self.safety.lock().on_notice(m.tag("msg-id"), text, Instant::now());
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

    fn badge_list(d: &Data, raw: &[(String, String)], hide: bool) -> Vec<Badge> {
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
                d.avatar_queue.clear();
            }
            d.avatars.insert(login.to_string(), String::new()); // don't ask twice
            d.avatar_queue.push(login.to_string());
            if !d.avatar_flush_scheduled {
                d.avatar_flush_scheduled = true;
                let me = Arc::clone(self);
                tokio::spawn(async move { me.flush_avatars().await });
            }
        }
        String::new()
    }

    /// Asks for the queued profile pictures until none are left. During an outage they are asked
    /// for again every 30 to 60 s: new chatters wait for this too.
    async fn flush_avatars(self: Arc<Self>) {
        let mut failures = 0u32;
        loop {
            let pause = if failures == 0 { Duration::from_millis(400) } else { retry_pause(failures).min(Duration::from_secs(60)) };
            tokio::time::sleep(pause).await;
            let Some((helix, logins)) = self.next_avatars() else { return };
            match helix.avatars(&logins).await {
                Ok(found) => {
                    failures = 0;
                    self.show_avatars(found);
                }
                Err(e) => {
                    log::warn!("{e}");
                    if !api::refused(&e) {
                        failures += 1;
                        self.data.lock().avatar_queue.extend(logins);
                    }
                }
            }
        }
    }

    /// The next logins to ask for, as many as fit in one request. None ends the flush.
    fn next_avatars(&self) -> Option<(Helix, Vec<String>)> {
        let mut d = self.data.lock();
        let n = d.avatar_queue.len().min(100);
        let logins: Vec<String> = d.avatar_queue.drain(..n).collect();
        if let (Some(helix), false, false) = (d.helix.clone(), logins.is_empty(), d.room_id.is_empty()) {
            return Some((helix, logins));
        }
        // Stopped or logged out: whoever is still waiting is asked for when they write again.
        for login in logins.into_iter().chain(std::mem::take(&mut d.avatar_queue)) {
            d.avatars.remove(&login);
        }
        d.avatar_flush_scheduled = false;
        None
    }

    fn show_avatars(&self, found: HashMap<String, String>) {
        let ctx_tx = AVATAR_SINK.lock().clone();
        let mut d = self.data.lock();
        for (login, url) in found {
            d.avatars.insert(login.clone(), url.clone());
            if let Some(tx) = &ctx_tx {
                let _ = tx.send(Ev::Avatar { platform: Platform::Twitch, login, url });
            }
        }
    }

    fn render_irc(self: &Arc<Self>, m: &IrcMessage, kind: Kind) -> Message {
        let (action, text) = irc::parse_action(m.param(1));
        let login = if m.tag("login").is_empty() { m.nick.clone().unwrap_or_default() } else { m.tag("login").to_string() }.to_lowercase();
        let ranges = irc::parse_emotes_tag(m.tag("emotes"));
        let badges_raw = irc::parse_badges_tag(m.tag("badges"));
        let hide_badges = *HIDE_BADGES.lock();
        let mut d = self.data.lock();
        let mut msg = Message::new(Platform::Twitch, kind, if m.tag("id").is_empty() { unique_id("tw") } else { m.tag("id").to_string() });
        msg.display_name = if m.tag("display-name").is_empty() { login.clone() } else { m.tag("display-name").to_string() };
        msg.color = readable(m.tag("color"), &login);
        msg.badges = Self::badge_list(&d, &badges_raw, hide_badges);
        msg.parts = if text.is_empty() { vec![] } else { tokenize(&text, &ranges, &d.third_party) };
        msg.action = action;
        msg.timestamp = m.tag("tmi-sent-ts").parse().unwrap_or_else(|_| now_ms());
        msg.is_self = !d.login.is_empty() && login == d.login;
        // (Always detected: the overlay decides whether to highlight it, and the sound needs it.)
        msg.mention = !msg.is_self && !d.login.is_empty() && mentions(&text, &d.login);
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
        msg.can_reply = msg.kind == Kind::Chat;
        msg
    }

    /// Emotes and badges of the room, then what needs a login. What fails to load is tried again
    /// with growing pauses: an emote service that was down for a minute is not gone for the stream.
    fn load_room(self: &Arc<Self>, ctx: Ctx, room_id: String) {
        let me = Arc::clone(self);
        let task = tokio::spawn(async move {
            let (helix, user) = me.creds();
            let mut assets = RoomAssets::new(&ctx.settings().providers, helix.clone().zip(user.clone()));
            let Some(mut failed) = assets.load(&me, &room_id).await else { return };
            ctx.emit(Ev::Emotes);
            if let Some((h, u)) = helix.zip(user) {
                me.start_eventsub(&ctx, h, &u, &room_id);
            }
            let mut tries = 0;
            while failed > 0 {
                tries += 1;
                tokio::time::sleep(retry_pause(tries)).await;
                let Some(left) = assets.load(&me, &room_id).await else { return };
                if left < failed {
                    ctx.emit(Ev::Emotes);
                }
                failed = left;
            }
        });
        self.tasks.lock().push(task);
    }

    fn start_eventsub(self: &Arc<Self>, ctx: &Ctx, h: Helix, u: &User, room_id: &str) {
        let s = ctx.settings();
        // Channel points: only the broadcaster may read their own redemptions.
        // AutoMod's held messages: the broadcaster and the moderators.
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
        if s.twitch.automod && (own || self.moderates(false)) {
            if has(AUTOMOD_SCOPE) {
                subs.automod = Some(u.user_id.clone());
            } else {
                ctx.system(Platform::Twitch, t("twitch.automodScope", &[]));
            }
        }
        if subs.any() {
            let t = tokio::spawn(eventsub::run(ctx.clone(), h, room_id.to_string(), Arc::clone(self), subs));
            self.tasks.lock().push(t);
        }
    }

    fn creds(&self) -> (Option<Helix>, Option<User>) {
        let d = self.data.lock();
        (d.helix.clone(), d.user.clone())
    }

    /// The logged-in user moderates this channel (as Twitch said when joining). `vip`: VIPs
    /// count too (broadcaster, moderators and VIPs get Twitch's higher limit, 100 per 30 s).
    fn moderates(&self, vip: bool) -> bool {
        let d = self.data.lock();
        let badges = irc::parse_badges_tag(d.userstate.get("badges").map_or("", String::as_str));
        d.userstate.get("mod").is_some_and(|m| m == "1") || badges.iter().any(|(set, _)| matches!(set.as_str(), "broadcaster" | "moderator") || (vip && set == "vip"))
    }

    /// Allow or deny a message AutoMod holds back.
    pub async fn automod_decide(&self, msg_id: &str, allow: bool) -> Result<(), String> {
        let (Some(helix), Some(user)) = self.creds() else { return Err(t("send.notLoggedIn", &[])) };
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

    /// Emotes for the picker / autocomplete: channel first, then the user's Twitch emotes, then globals.
    pub fn emote_list(&self) -> Vec<Emote> {
        let d = self.data.lock();
        let mut seen = std::collections::HashSet::new();
        let mut list: Vec<Emote> = d.user_emotes.iter().chain(d.third_party.values()).filter(|e| seen.insert(e.name.clone())).cloned().collect();
        list.sort_by_key(|e| match e.scope {
            EmoteScope::Channel => 0,
            EmoteScope::Other => 1,
            EmoteScope::Global => 2,
        });
        list
    }

    /// Third-party emote by name, used to render redemption texts.
    pub fn tokenize_plain(&self, text: &str) -> Vec<crate::model::Part> {
        tokenize(text, &[], &self.data.lock().third_party)
    }

    /// Run a moderator command from the reply box through Helix (Twitch's chat no longer runs
    /// them for apps) and say in the chat what happened.
    pub async fn moderate(&self, ctx: &Ctx, cmd: ModCommand) -> Result<(), String> {
        let (Some(helix), Some(user)) = self.creds() else { return Err(t("send.notLoggedIn", &[])) };
        let room = self.data.lock().room_id.clone();
        if room.is_empty() {
            return Err(t("send.noConnection", &[]));
        }
        let fail = |e: String| {
            log::warn!("moderator command: {e}");
            let key = match e.split(':').next().unwrap_or_default() {
                "401" => "mod.scope",
                "403" => "mod.notModerator",
                _ => "mod.failed",
            };
            t(key, &[("detail", &e)])
        };
        let target = async |login: &str| helix.user_id(login).await.map_err(fail)?.ok_or_else(|| t("mod.noUser", &[("detail", login)]));
        let done = match &cmd {
            ModCommand::Ban { login, reason } => {
                helix.ban(&room, &user.user_id, &target(login).await?, None, reason).await.map_err(fail)?;
                t("mod.banned", &[("user", login)])
            }
            ModCommand::Timeout { login, secs, reason } => {
                helix.ban(&room, &user.user_id, &target(login).await?, Some(*secs), reason).await.map_err(fail)?;
                t("mod.timedOut", &[("user", login), ("duration", &human_duration(*secs))])
            }
            ModCommand::Unban { login } => {
                helix.unban(&room, &user.user_id, &target(login).await?).await.map_err(fail)?;
                t("mod.unbanned", &[("user", login)])
            }
            ModCommand::Clear => {
                helix.clear_chat(&room, &user.user_id).await.map_err(fail)?;
                t("mod.cleared", &[])
            }
        };
        ctx.system(Platform::Twitch, done);
        Ok(())
    }

    /// Send a chat message and show it right away (Twitch does not echo own messages).
    pub fn send(&self, ctx: &Ctx, text: &str, parent: Option<Message>) -> Result<(), String> {
        let (login, state) = {
            let d = self.data.lock();
            (d.login.clone(), d.state)
        };
        if login.is_empty() {
            return Err(t("send.notLoggedIn", &[]));
        }
        if state != SourceState::Connected {
            return Err(t("send.noConnection", &[]));
        }
        let (action, body) = validate_outgoing(&crate::emoji::replace_shortcodes(text))?;
        let privileged = self.moderates(true);
        self.safety.lock().check(&format!("{action}{body}"), privileged, Instant::now())?;
        let payload = if action { format!("\u{1}ACTION {body}\u{1}") } else { body.clone() };
        let channel = self.channel();
        let tags = parent.as_ref().map(|p| format!("@reply-parent-msg-id={} ", irc::escape_tag(&p.id))).unwrap_or_default();
        let line = format!("{tags}PRIVMSG #{channel} :{payload}");
        let tx = self.outgoing.lock().clone().ok_or_else(|| t("send.noConnection", &[]))?;
        tx.send(line).map_err(|_| t("send.noConnection", &[]))?;
        let local_id = unique_id("self");
        self.safety.lock().sent(&local_id, Instant::now());

        // local echo
        let s = ctx.settings();
        let d = self.data.lock();
        let mut named = d.third_party.clone();
        named.extend(d.user_emotes.iter().map(|e| (e.name.clone(), e.clone())));
        let us = &d.userstate;
        let mut msg = Message::new(Platform::Twitch, Kind::Chat, local_id);
        msg.delivery = Delivery::Pending;
        msg.login.clone_from(&login);
        msg.display_name = us.get("display-name").cloned().filter(|x| !x.is_empty()).unwrap_or(login.clone());
        msg.color = readable(us.get("color").map_or("", String::as_str), &login);
        msg.badges = Self::badge_list(&d, &irc::parse_badges_tag(us.get("badges").map_or("", String::as_str)), s.general.hide_badges);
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
        Answer::Accepted(id, new_id) => DeliveryUpdate::Sent { id, new_id },
        Answer::Refused(id, reason) => DeliveryUpdate::Rejected { id, reason: Some(reason) },
    }));
}

/// A moderator command typed in the reply box.
#[derive(Debug, PartialEq, Eq)]
pub enum ModCommand {
    Ban { login: String, reason: String },
    Timeout { login: String, secs: u64, reason: String },
    Unban { login: String },
    Clear,
}

/// `/ban name [reason]`, `/timeout name [10m] [reason]`, `/unban name` (also `/untimeout`) and
/// `/clear`. None for anything else, an error for one of these without a valid name.
pub fn parse_mod_command(text: &str) -> Option<Result<ModCommand, String>> {
    let mut words = text.split_whitespace();
    let cmd = words.next()?.strip_prefix('/')?.to_ascii_lowercase();
    if !matches!(cmd.as_str(), "ban" | "timeout" | "unban" | "untimeout" | "clear") {
        return None;
    }
    if cmd == "clear" {
        return Some(Ok(ModCommand::Clear));
    }
    let login = crate::settings::normalize_channel(words.next().unwrap_or_default(), "twitch.tv");
    if login.is_empty() {
        return Some(Err(t("mod.usage", &[("command", &format!("/{cmd}"))])));
    }
    let rest: Vec<&str> = words.collect();
    Some(Ok(match cmd.as_str() {
        "ban" => ModCommand::Ban { login, reason: rest.join(" ") },
        "timeout" => {
            let (secs, reason) = match rest.split_first() {
                Some((first, more)) if parse_duration(first).is_some() => (parse_duration(first).unwrap_or(600), more.join(" ")),
                _ => (600, rest.join(" ")),
            };
            ModCommand::Timeout { login, secs, reason }
        }
        _ => ModCommand::Unban { login },
    }))
}

/// "90", "90s", "10m", "2h", "1d", "1w" → seconds (1 s to two weeks).
fn parse_duration(v: &str) -> Option<u64> {
    let v = v.to_ascii_lowercase();
    let (num, unit) = v.find(|c: char| !c.is_ascii_digit()).map_or((v.as_str(), ""), |i| v.split_at(i));
    let n: u64 = num.parse().ok()?;
    let mult = match unit {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return None,
    };
    Some(n.checked_mul(mult)?.clamp(1, MAX_TIMEOUT_SECS))
}

/// 600 → "10m", 3600 → "1h", 90 → "90s".
fn human_duration(secs: u64) -> String {
    match secs {
        s if s % 604_800 == 0 => format!("{}w", s / 604_800),
        s if s % 86_400 == 0 => format!("{}d", s / 86_400),
        s if s % 3600 == 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// Checks and normalises an outgoing message. Returns (is_action, body).
pub fn validate_outgoing(text: &str) -> Result<(bool, String), String> {
    // Line breaks would end the IRC line; other control characters have no place in chat either.
    let mut body: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string();
    if body.is_empty() {
        return Err(t("send.empty", &[]));
    }
    let mut action = false;
    if let Some(rest) = body.get(..4).filter(|p| p.eq_ignore_ascii_case("/me ")).and(body.get(4..)) {
        action = true;
        body = rest.trim().to_string();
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

/// The "hide badges" setting – updated by the app whenever settings change, so rendering in
/// the IRC loop doesn't need to lock the settings.
pub static HIDE_BADGES: Mutex<bool> = Mutex::new(false);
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
    fn moderator_commands() {
        let ok = |s: &str| parse_mod_command(s).unwrap().unwrap();
        assert_eq!(ok("/ban @Troll99 spam links"), ModCommand::Ban { login: "troll99".into(), reason: "spam links".into() });
        assert_eq!(ok("/timeout troll 10m be nice"), ModCommand::Timeout { login: "troll".into(), secs: 600, reason: "be nice".into() });
        assert_eq!(ok("/TIMEOUT troll"), ModCommand::Timeout { login: "troll".into(), secs: 600, reason: String::new() });
        assert_eq!(ok("/timeout troll 90"), ModCommand::Timeout { login: "troll".into(), secs: 90, reason: String::new() });
        assert_eq!(ok("/timeout troll later please"), ModCommand::Timeout { login: "troll".into(), secs: 600, reason: "later please".into() });
        assert_eq!(ok("/timeout troll 9w"), ModCommand::Timeout { login: "troll".into(), secs: MAX_TIMEOUT_SECS, reason: String::new() });
        assert_eq!(ok("/untimeout troll"), ModCommand::Unban { login: "troll".into() });
        assert_eq!(ok("/clear"), ModCommand::Clear);
        assert!(parse_mod_command("/ban").unwrap().is_err());
        assert!(parse_mod_command("/me waves").is_none());
        assert!(parse_mod_command("hello /ban x").is_none());
        assert_eq!(human_duration(600), "10m");
        assert_eq!(human_duration(90), "90s");
        assert_eq!(human_duration(86_400), "1d");
    }

    #[test]
    fn renders_privmsg() {
        let tw = Arc::new(Twitch::default());
        tw.data.lock().login = "me".into();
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
