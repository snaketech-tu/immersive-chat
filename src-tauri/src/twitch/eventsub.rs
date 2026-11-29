//! EventSub over WebSocket for channel point redemptions (rewards without text input are not
//! part of IRC). Needs the broadcaster's own token with `channel:read:redemptions`.

use super::api::Helix;
use super::Twitch;
use crate::hub::Ctx;
use crate::model::{Kind, Message, Platform};
use crate::text::readable;
use futures_util::StreamExt;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message as WsMessage;

const EVENTSUB_URL: &str = "wss://eventsub.wss.twitch.tv/ws";

/// What one socket ended with.
enum End {
    Retry,
    /// Twitch moved us; subscriptions carry over to the new URL.
    MoveTo(String),
    Stop,
}

pub async fn run(ctx: Ctx, helix: Helix, broadcaster_id: String, tw: Arc<Twitch>) {
    let mut retries: u32 = 0;
    let mut url = EVENTSUB_URL.to_string();
    let mut subscribe = true;
    let mut wake = crate::power::subscribe();
    loop {
        match session(&ctx, &helix, &broadcaster_id, &tw, &url, subscribe, &mut retries, &mut wake).await {
            End::Stop => return,
            End::MoveTo(u) => {
                url = u;
                subscribe = false;
                continue;
            }
            End::Retry => {
                url = EVENTSUB_URL.into();
                subscribe = true;
            }
        }
        let delay = Duration::from_millis((2000u64 << retries.min(5)).min(60_000));
        retries += 1;
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            Ok(()) = wake.recv() => retries = 0,
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn session(
    ctx: &Ctx,
    helix: &Helix,
    broadcaster_id: &str,
    tw: &Arc<Twitch>,
    url: &str,
    subscribe: bool,
    retries: &mut u32,
    wake: &mut tokio::sync::broadcast::Receiver<()>,
) -> End {
    let Ok((ws, _)) = tokio_tungstenite::connect_async(url).await else { return End::Retry };
    let (_write, mut read) = ws.split();
    let mut keepalive = Duration::from_secs(15);
    loop {
        let frame = tokio::select! {
            f = tokio::time::timeout(keepalive, read.next()) => f,
            Ok(()) = wake.recv() => return End::Retry,
        };
        let text = match frame {
            Err(_) => return End::Retry, // no keepalive in time
            Ok(Some(Ok(WsMessage::Text(t)))) => t,
            Ok(Some(Ok(WsMessage::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => return End::Retry,
            Ok(Some(Ok(_))) => continue,
        };
        let Ok(msg) = serde_json::from_str::<Value>(text.as_str()) else { continue };
        match msg["metadata"]["message_type"].as_str().unwrap_or_default() {
            "session_welcome" => {
                *retries = 0;
                let s = &msg["payload"]["session"];
                keepalive = Duration::from_secs(s["keepalive_timeout_seconds"].as_u64().unwrap_or(10) + 5);
                if subscribe {
                    if let Err(e) = helix.subscribe_redemptions(s["id"].as_str().unwrap_or_default(), broadcaster_id).await {
                        ctx.system(Platform::Twitch, format!("Twitch: {e}"));
                        return End::Stop;
                    }
                }
            }
            "session_reconnect" => {
                if let Some(u) = msg["payload"]["session"]["reconnect_url"].as_str() {
                    return End::MoveTo(u.to_string());
                }
            }
            "notification" if msg["metadata"]["subscription_type"] == "channel.channel_points_custom_reward_redemption.add" => {
                ctx.msg(redemption(&msg["payload"]["event"], tw));
            }
            "revocation" => {
                log::warn!("EventSub revoked: {}", msg["payload"]["subscription"]["status"]);
                return End::Stop;
            }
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
    let sep = crate::i18n::t("thousands", &[]);
    m.system = crate::i18n::t(
        "twitch.redeemed",
        &[("name", &name), ("reward", e["reward"]["title"].as_str().unwrap_or_default()), ("cost", &thousands(e["reward"]["cost"].as_u64().unwrap_or(0), &sep))],
    );
    m.timestamp = chrono::DateTime::parse_from_rfc3339(&s("redeemed_at")).map(|t| t.timestamp_millis()).unwrap_or(m.timestamp);
    m.avatar = tw.data.lock().unwrap().avatars.get(&login).cloned().unwrap_or_default();
    m.display_name = name;
    m.login = login;
    m.text = input;
    m
}

/// 12345 → "12.345" (German) or "12,345" (English).
fn thousands(n: u64, sep: &str) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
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
        assert_eq!(m.system, "Bob hat „Hydrate“ eingelöst (12.500)");
        assert_eq!(m.timestamp, 1704067200000);
        assert_eq!(m.kind, Kind::Redemption);
        assert_eq!(thousands(999, "."), "999");
        assert_eq!(thousands(1_000_000, "."), "1.000.000");
        assert_eq!(thousands(12_500, ","), "12,500");
    }
}
