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
    let mut feed = Feed { ctx: &ctx, helix: &helix, broadcaster_id: &broadcaster_id, tw: &tw, subs, retries: 0 };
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
        let delay = Duration::from_millis((2000u64 << feed.retries.min(5)).min(60_000));
        feed.retries += 1;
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
}

/// A refusal that a new connection does not change. (Twitch also answers 400 when the socket
/// dropped before the request came in: "websocket transport session does not exist …".)
fn final_no(error: &str) -> bool {
    refused(error) && !error.contains("session")
}

/// Subscribes to what is wanted. What Twitch refuses is dropped, so a reconnect does not ask (and
/// complain) again. `Err` for a failure that is worth another try.
async fn subscribe_all(ctx: &Ctx, helix: &Helix, session: &str, broadcaster_id: &str, subs: &mut Subs) -> Result<(), String> {
    if subs.redemptions {
        let cond = json!({ "broadcaster_user_id": broadcaster_id });
        if let Err(e) = helix.subscribe(session, "channel.channel_points_custom_reward_redemption.add", "1", cond).await {
            if !final_no(&e) {
                return Err(e);
            }
            ctx.system(Platform::Twitch, format!("Twitch: {}", t("twitch.redemptionsUnavailable", &[("detail", &e)])));
            subs.redemptions = false;
        }
    }
    let Some(moderator) = subs.automod.clone() else { return Ok(()) };
    let cond = json!({ "broadcaster_user_id": broadcaster_id, "moderator_user_id": moderator });
    for kind in ["automod.message.hold", "automod.message.update"] {
        if let Err(e) = helix.subscribe(session, kind, "2", cond.clone()).await {
            if !final_no(&e) {
                return Err(e);
            }
            log::warn!("EventSub {kind}: {e}");
            ctx.system(Platform::Twitch, format!("Twitch: {}", t("twitch.automodUnavailable", &[("detail", &e)])));
            subs.automod = None;
            break;
        }
    }
    Ok(())
}

impl Feed<'_> {
    /// One socket: a new one subscribes, one Twitch `moved` us to carries the subscriptions over.
    async fn session(&mut self, moved: Option<String>) -> End {
        let subscribe = moved.is_none();
        let Ok(mut ws) = Socket::open("EventSub", moved.as_deref().unwrap_or(EVENTSUB_URL), &[]).await else { return End::Retry };
        // Twitch sends a keepalive when there is nothing else; missing it means the socket died.
        let mut keepalive = Duration::from_secs(15);
        loop {
            let Ok(Ok(Data::Text(text))) = tokio::time::timeout(keepalive, ws.next()).await else { return End::Retry };
            let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
            match msg["metadata"]["message_type"].as_str().unwrap_or_default() {
                "session_welcome" => {
                    let s = &msg["payload"]["session"];
                    keepalive = Duration::from_secs(s["keepalive_timeout_seconds"].as_u64().unwrap_or(10).min(600) + 5);
                    if subscribe {
                        if let Err(e) = subscribe_all(self.ctx, self.helix, s["id"].as_str().unwrap_or_default(), self.broadcaster_id, &mut self.subs).await {
                            log::warn!("EventSub: {e}; trying again");
                            return End::Retry;
                        }
                        if !self.subs.any() {
                            return End::Stop;
                        }
                    }
                    self.retries = 0; // only now: a failing subscription keeps the growing pause
                }
                "session_reconnect" => {
                    if let Some(u) = msg["payload"]["session"]["reconnect_url"].as_str() {
                        return End::MoveTo(u.to_string());
                    }
                }
                "notification" => self.notify(&msg),
                "revocation" => {
                    let sub = &msg["payload"]["subscription"];
                    log::warn!("EventSub {} revoked: {}", sub["type"], sub["status"]);
                    match sub["type"].as_str().unwrap_or_default() {
                        "channel.channel_points_custom_reward_redemption.add" => self.subs.redemptions = false,
                        _ => self.subs.automod = None, // lost moderator rights: both AutoMod topics go
                    }
                    if !self.subs.any() {
                        return End::Stop;
                    }
                }
                _ => {}
            }
        }
    }

    fn notify(&self, msg: &Value) {
        let e = &msg["payload"]["event"];
        match msg["metadata"]["subscription_type"].as_str().unwrap_or_default() {
            "channel.channel_points_custom_reward_redemption.add" => self.ctx.msg(redemption(e, self.tw)),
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
