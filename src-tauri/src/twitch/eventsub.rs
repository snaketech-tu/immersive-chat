//! EventSub over WebSocket for what IRC does not carry:
//! - channel point redemptions (rewards without text input). Needs the broadcaster's own token
//!   with `channel:read:redemptions`.
//! - messages AutoMod holds back, and the decisions about them. Needs the broadcaster or a
//!   moderator with `moderator:manage:automod`.

use super::api::{refused, Helix};
use super::Twitch;
use crate::hub::{Ctx, Ev};
use crate::i18n::t;
use crate::model::{held_id, EmoteScope, Held, HeldState, HeldUpdate, Kind, Message, Part, Platform};
use crate::text::{readable, twitch_emote};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use crate::ws::{Data, Socket};

const EVENTSUB_URL: &str = "wss://eventsub.wss.twitch.tv/ws";

/// What one socket ended with.
enum End {
    Retry,
    /// Twitch moved us; subscriptions carry over to the new URL.
    MoveTo(String),
    Stop,
}

/// What to subscribe to.
#[derive(Clone, Debug, Default)]
pub struct Subs {
    pub redemptions: bool,
    /// The logged-in broadcaster or moderator, for AutoMod's held messages.
    pub automod: Option<String>,
}

impl Subs {
    pub fn any(&self) -> bool {
        self.redemptions || self.automod.is_some()
    }
}

pub async fn run(ctx: Ctx, helix: Helix, broadcaster_id: String, tw: Arc<Twitch>, subs: Subs) {
    let mut feed = Feed { ctx: &ctx, helix: &helix, broadcaster_id: &broadcaster_id, tw: &tw, subs, retries: 0, active: vec![] };
    let mut wake = crate::power::subscribe();
    let mut moved = None;
    loop {
        match feed.session(moved.take()).await {
            End::Stop => return,
            End::MoveTo(u) => {
                moved = Some(u);
                continue;
            }
            End::Retry => {}
        }
        let delay = feed.next_pause();
        tokio::select! {
            () = tokio::time::sleep(delay) => {}
            Ok(()) = wake.recv() => feed.retries = 0,
        }
    }
}

/// The EventSub connection of one channel.
struct Feed<'a> {
    ctx: &'a Ctx,
    helix: &'a Helix,
    broadcaster_id: &'a str,
    tw: &'a Twitch,
    subs: Subs,
    retries: u32,
    /// What this connection carries already (it stays subscribed when Twitch moves us).
    active: Vec<&'static str>,
}

const REDEMPTION: &str = "channel.channel_points_custom_reward_redemption.add";
const AUTOMOD: [&str; 2] = ["automod.message.hold", "automod.message.update"];

/// A refusal that a new connection does not change. (Twitch also answers 400 when the socket
/// dropped before the request came in: "websocket transport session does not exist …".)
fn final_no(error: &str) -> bool {
    refused(error) && !error.contains("session")
}

impl Feed<'_> {
    /// Subscribes to what is wanted and not active yet. What Twitch refuses is dropped, so a
    /// reconnect does not ask (and complain) again. Returns whether all of the rest is active.
    async fn subscribe(&mut self, session: &str) -> bool {
        let mut complete = true;
        let own = json!({ "broadcaster_user_id": self.broadcaster_id });
        if self.subs.redemptions {
            complete &= self.subscribe_to(session, REDEMPTION, "1", own).await;
        }
        for kind in AUTOMOD {
            // (Asked each time: a refusal of the first takes the second along.)
            let Some(moderator) = &self.subs.automod else { break };
            let cond = json!({ "broadcaster_user_id": self.broadcaster_id, "moderator_user_id": moderator });
            complete &= self.subscribe_to(session, kind, "2", cond).await;
        }
        complete
    }

    /// False when it failed in a way that is worth another try.
    async fn subscribe_to(&mut self, session: &str, kind: &'static str, version: &str, cond: Value) -> bool {
        if self.active.contains(&kind) {
            return true;
        }
        // Short: Twitch waits 10 s for the first subscription, and nothing is read meanwhile.
        let request = tokio::time::timeout(Duration::from_secs(4), self.helix.subscribe(session, kind, version, cond));
        match request.await.unwrap_or_else(|_| Err("no answer".into())) {
            Ok(()) => self.active.push(kind),
            // The subscription exists: only the answer to an earlier try got lost.
            Err(e) if e.starts_with("409") => self.active.push(kind),
            Err(e) => {
                log::warn!("EventSub {kind}: {e}");
                if !final_no(&e) {
                    return false;
                }
                self.give_up(kind, &e);
            }
        }
        true
    }

    /// Twitch does not let us have `kind` (any more): say so once and stop asking.
    fn give_up(&mut self, kind: &str, detail: &str) {
        let (wanted, text) = if kind == REDEMPTION {
            (std::mem::take(&mut self.subs.redemptions), "twitch.redemptionsUnavailable")
        } else {
            (self.subs.automod.take().is_some(), "twitch.automodUnavailable") // both topics go
        };
        if wanted {
            self.ctx.system(Platform::Twitch, format!("Twitch: {}", t(text, &[("detail", detail)])));
        }
    }

    /// One socket: a new one subscribes, one Twitch `moved` us to carries the subscriptions over.
    async fn session(&mut self, moved: Option<String>) -> End {
        if moved.is_none() {
            self.active.clear();
        }
        let Ok(mut ws) = Socket::open("EventSub", moved.as_deref().unwrap_or(EVENTSUB_URL), &[]).await else { return End::Retry };
        // Twitch sends a keepalive when there is nothing else; missing it means the socket died.
        let mut keepalive = Duration::from_secs(15);
        let mut dead = Instant::now() + keepalive;
        let mut session = String::new();
        // While a subscription is missing: when to ask for it again, on this same connection.
        let mut again: Option<Instant> = None;
        loop {
            let next = tokio::time::timeout_at(again.map_or(dead, |a| a.min(dead)), ws.next()).await;
            if next.is_err() && again.is_some_and(|a| a < dead) {
                again = self.subscribe_or_wait(&session).await;
                if !self.subs.any() {
                    return End::Stop;
                }
                dead = Instant::now() + keepalive; // (nothing was read during the requests)
                continue;
            }
            let Ok(Ok(Data::Text(text))) = next else { return End::Retry };
            dead = Instant::now() + keepalive;
            let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
            match msg["metadata"]["message_type"].as_str().unwrap_or_default() {
                "session_welcome" => {
                    let s = &msg["payload"]["session"];
                    keepalive = Duration::from_secs(s["keepalive_timeout_seconds"].as_u64().unwrap_or(10).min(600) + 5);
                    session = s["id"].as_str().unwrap_or_default().into();
                    again = self.subscribe_or_wait(&session).await;
                    if !self.subs.any() {
                        return End::Stop;
                    }
                    if self.active.is_empty() {
                        self.retries = self.retries.saturating_sub(1); // `run` counts this one
                        return End::Retry; // Twitch closes a connection without subscriptions
                    }
                    dead = Instant::now() + keepalive;
                }
                "session_reconnect" => {
                    if let Some(u) = msg["payload"]["session"]["reconnect_url"].as_str() {
                        return End::MoveTo(u.to_string());
                    }
                }
                "notification" => self.notify(&msg),
                "revocation" => {
                    let sub = &msg["payload"]["subscription"];
                    let status = sub["status"].as_str().unwrap_or_default();
                    log::warn!("EventSub {} revoked: {status}", sub["type"]);
                    self.give_up(sub["type"].as_str().unwrap_or_default(), &status.replace('_', " "));
                    if !self.subs.any() {
                        return End::Stop;
                    }
                }
                _ => {}
            }
        }
    }

    /// Subscribes to what is missing. Returns when to try again if something still is.
    async fn subscribe_or_wait(&mut self, session: &str) -> Option<Instant> {
        if self.subscribe(session).await {
            self.retries = 0;
            return None;
        }
        Some(Instant::now() + self.next_pause())
    }

    /// 2 s, doubling up to a minute.
    fn next_pause(&mut self) -> Duration {
        let pause = Duration::from_millis((2000u64 << self.retries.min(5)).min(60_000));
        self.retries += 1;
        pause
    }

    fn notify(&self, msg: &Value) {
        let e = &msg["payload"]["event"];
        match msg["metadata"]["subscription_type"].as_str().unwrap_or_default() {
            REDEMPTION => self.ctx.msg(redemption(e, self.tw)),
            "automod.message.hold" => self.ctx.msg(held(e, self.tw)),
            "automod.message.update" => self.ctx.emit(Ev::Held(held_update(e))),
            _ => {}
        }
    }
}

pub fn redemption(e: &Value, tw: &Twitch) -> Message {
    let s = |k: &str| e[k].as_str().unwrap_or_default().to_string();
    let login = s("user_login");
    let name = if s("user_name").is_empty() { login.clone() } else { s("user_name") };
    let input = s("user_input");
    let mut m = Message::new(Platform::Twitch, Kind::Redemption, s("id"));
    m.color = readable("", &login);
    m.parts = if input.is_empty() { vec![] } else { tw.tokenize_plain(&input) };
    let sep = t("thousands", &[]);
    m.system = t(
        "twitch.redeemed",
        &[("name", &name), ("reward", e["reward"]["title"].as_str().unwrap_or_default()), ("cost", &thousands(e["reward"]["cost"].as_u64().unwrap_or(0), &sep))],
    );
    m.timestamp = chrono::DateTime::parse_from_rfc3339(&s("redeemed_at")).map_or(m.timestamp, |t| t.timestamp_millis());
    m.avatar = tw.data.lock().avatars.get(&login).cloned().unwrap_or_default();
    m.display_name = name;
    m.login = login;
    m.text = input;
    m
}

/// A message AutoMod holds back, shown with the reason until a moderator decides.
pub fn held(e: &Value, tw: &Twitch) -> Message {
    let s = |k: &str| e[k].as_str().unwrap_or_default().to_string();
    let msg_id = s("message_id");
    let login = s("user_login");
    let name = if s("user_name").is_empty() { login.clone() } else { s("user_name") };
    let mut m = Message::new(Platform::Twitch, Kind::Chat, held_id(&msg_id));
    m.text = e["message"]["text"].as_str().unwrap_or_default().to_string();
    let mut parts: Vec<Part> = vec![];
    for f in e["message"]["fragments"].as_array().into_iter().flatten() {
        let text = f["text"].as_str().unwrap_or_default();
        match f["emote"]["id"].as_str() {
            Some(id) if f["type"] == "emote" => parts.push(twitch_emote(id, text, EmoteScope::Other).part()),
            _ => parts.extend(tw.tokenize_plain(text)),
        }
    }
    if parts.is_empty() && !m.text.is_empty() {
        parts = tw.tokenize_plain(&m.text);
    }
    m.parts = parts;
    let reason = match e["reason"].as_str().unwrap_or("automod") {
        "blocked_term" => t("twitch.held.blockedTerm", &[]),
        "blocked_link" => t("twitch.held.blockedLink", &[]),
        _ => {
            let a = &e["automod"];
            let category = a["category"].as_str().unwrap_or_default().replace('_', " ");
            match a["level"].as_u64() {
                Some(level) if !category.is_empty() => t("twitch.held.automod", &[("category", &category), ("level", &level.to_string())]),
                _ => t("twitch.held.automodPlain", &[]),
            }
        }
    };
    m.held = Some(Held { msg_id, reason, state: HeldState::Pending, by: None });
    m.color = readable("", &login);
    m.timestamp = chrono::DateTime::parse_from_rfc3339(&s("held_at")).map_or(m.timestamp, |t| t.timestamp_millis());
    m.avatar = tw.data.lock().avatars.get(&login).cloned().unwrap_or_default();
    m.display_name = name;
    m.login = login;
    m
}

pub fn held_update(e: &Value) -> HeldUpdate {
    let by = e["moderator_user_name"].as_str().or(e["moderator_user_login"].as_str()).filter(|x| !x.is_empty()).map(String::from);
    let state = match e["status"].as_str().map(str::to_lowercase).as_deref() {
        Some("approved") => HeldState::Approved,
        Some("denied") => HeldState::Denied,
        _ => HeldState::Expired,
    };
    HeldUpdate { id: held_id(e["message_id"].as_str().unwrap_or_default()), state, by }
}

/// 12345 → "12.345" (German) or "12,345" (English).
fn thousands(n: u64, sep: &str) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_redemption() {
        let tw = Twitch::default();
        let m = redemption(
            &json!({ "id": "r1", "user_login": "bob", "user_name": "Bob", "user_input": "hi", "redeemed_at": "2024-01-01T00:00:00Z", "reward": { "title": "Hydrate", "cost": 12500 } }),
            &tw,
        );
        assert_eq!(m.system, "Bob redeemed “Hydrate” (12,500)");
        assert_eq!(m.timestamp, 1_704_067_200_000);
        assert_eq!(m.kind, Kind::Redemption);
        assert_eq!(thousands(999, "."), "999");
        assert_eq!(thousands(1_000_000, "."), "1.000.000");
        assert_eq!(thousands(12_500, ","), "12,500");
    }

    #[test]
    fn a_lost_socket_is_no_refusal() {
        assert!(final_no("403: subscription missing proper authorization"));
        assert!(!final_no("400: websocket transport session does not exist or has already disconnected"));
        assert!(!final_no("503"));
    }

    #[test]
    fn parses_held_messages() {
        let tw = Twitch::default();
        let e = json!({
            "user_login": "bad", "user_name": "Bad", "message_id": "m1", "held_at": "2024-01-01T00:00:00Z",
            "message": { "text": "you Kappa", "fragments": [
                { "type": "text", "text": "you ", "emote": null, "cheermote": null },
                { "type": "emote", "text": "Kappa", "emote": { "id": "25", "emote_set_id": "0" }, "cheermote": null },
            ] },
            "reason": "automod", "automod": { "category": "swearing", "level": 4, "boundaries": [] }, "blocked_term": null,
        });
        let m = held(&e, &tw);
        assert_eq!(m.id, "held-m1");
        assert!(!m.can_reply);
        let h = m.held.unwrap();
        assert_eq!((h.msg_id.as_str(), h.state), ("m1", HeldState::Pending));
        assert_eq!(h.reason, "AutoMod: swearing, level 4");
        assert!(matches!(&m.parts[1], Part::Emote { name, .. } if name == "Kappa"));
        let term = held(&json!({ "message_id": "m2", "user_login": "x", "message": { "text": "hi" }, "reason": "blocked_term" }), &tw);
        assert_eq!(term.held.unwrap().reason, "Blocked term");
        assert_eq!(term.parts, vec![Part::text("hi")]);
        let u = held_update(&json!({ "message_id": "m1", "status": "Approved", "moderator_user_name": "Mod" }));
        assert_eq!((u.id.as_str(), u.state, u.by.as_deref()), ("held-m1", HeldState::Approved, Some("Mod")));
    }
}
