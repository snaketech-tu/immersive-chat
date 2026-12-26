//! Small Helix client: badges, emotes the user may use, profile pictures.

use crate::http::client;
use crate::model::{Badge, Emote, EmoteScope};
use crate::text::twitch_emote;
use serde_json::Value;
use std::collections::HashMap;

/// Whether a request failed because Twitch said no ("403: missing scope", "Helix /users → 401"),
/// so asking again changes nothing. A timeout, a lost connection, a rate limit (429) or an error
/// on Twitch's side (5xx) passes on its own.
pub fn refused(error: &str) -> bool {
    let number = |s: Option<&str>| s.and_then(|s| s.trim().parse::<u16>().ok());
    let status = number(error.split(':').next()).or_else(|| number(error.rsplit('→').next())).unwrap_or(0);
    (400..500).contains(&status) && !matches!(status, 408 | 429)
}

#[derive(Clone)]
pub struct Helix {
    pub client_id: String,
    pub token: String,
}

impl Helix {
    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, String> {
        let res = client()
            .get(format!("https://api.twitch.tv/helix{path}"))
            .query(query)
            .header("Client-Id", &self.client_id)
            .header("Authorization", format!("Bearer {}", self.token))
            .send()
            .await
            .map_err(crate::http::describe)?;
        if !res.status().is_success() {
            return Err(format!("Helix {path} → {}", res.status().as_u16()));
        }
        res.json().await.map_err(|e| e.to_string())
    }

    /// Everything the user can send in the broadcaster's chat (globals, subs, follower emotes …).
    pub async fn user_emotes(&self, user_id: &str, broadcaster_id: &str) -> Result<Vec<Emote>, String> {
        let mut out = vec![];
        let mut after = String::new();
        for _ in 0..30 {
            let mut q = vec![("user_id", user_id), ("broadcaster_id", broadcaster_id)];
            if !after.is_empty() {
                q.push(("after", after.as_str()));
            }
            let j = self.get("/chat/emotes/user", &q).await?;
            for e in j["data"].as_array().into_iter().flatten() {
                let scope = if e["emote_type"] == "globals" {
                    EmoteScope::Global
                } else if e["owner_id"].as_str() == Some(broadcaster_id) {
                    EmoteScope::Channel
                } else {
                    EmoteScope::Other
                };
                out.push(twitch_emote(e["id"].as_str().unwrap_or_default(), e["name"].as_str().unwrap_or_default(), scope));
            }
            after = j["pagination"]["cursor"].as_str().unwrap_or_default().to_string();
            if after.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    /// "set/version" → badge image, channel badges override globals. The flag says whether a
    /// second try could find more.
    pub async fn badges(&self, broadcaster_id: &str) -> (HashMap<String, Badge>, bool) {
        let mut again = false;
        let mut failed = |e: String| {
            log::warn!("{e}");
            again |= !refused(&e);
        };
        let mut map = HashMap::new();
        let mut add = |j: Value| {
            for set in j["data"].as_array().into_iter().flatten() {
                let sid = set["set_id"].as_str().unwrap_or_default();
                for v in set["versions"].as_array().into_iter().flatten() {
                    map.insert(
                        format!("{sid}/{}", v["id"].as_str().unwrap_or_default()),
                        Badge {
                            set: sid.into(),
                            url: v["image_url_1x"].as_str().map(String::from),
                            url2x: v["image_url_2x"].as_str().map(String::from),
                            title: v["title"].as_str().map(String::from),
                        },
                    );
                }
            }
        };
        match self.get("/chat/badges/global", &[]).await {
            Ok(j) => add(j),
            Err(e) => failed(e),
        }
        match self.get("/chat/badges", &[("broadcaster_id", broadcaster_id)]).await {
            Ok(j) => add(j),
            Err(e) => failed(e),
        }
        (map, again)
    }

    /// People watching `login`'s stream right now; None while offline.
    pub async fn viewer_count(&self, login: &str) -> Result<Option<u64>, String> {
        Ok(crate::viewers::twitch_count(&self.get("/streams", &[("user_login", login)]).await?))
    }

    /// Profile pictures for up to 100 logins.
    pub async fn avatars(&self, logins: &[String]) -> Result<HashMap<String, String>, String> {
        let q: Vec<(&str, &str)> = logins.iter().take(100).map(|l| ("login", l.as_str())).collect();
        let j = self.get("/users", &q).await?;
        Ok(j["data"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|u| (u["login"].as_str().unwrap_or_default().to_string(), u["profile_image_url"].as_str().unwrap_or_default().to_string()))
            .collect())
    }

    /// Subscribe an EventSub websocket session to one event type.
    /// The error is Twitch's reason ("403: subscription missing proper authorization").
    pub async fn subscribe(&self, session_id: &str, kind: &str, version: &str, condition: Value) -> Result<(), String> {
        let body = serde_json::json!({
            "type": kind,
            "version": version,
            "condition": condition,
            "transport": { "method": "websocket", "session_id": session_id },
        });
        self.post("/eventsub/subscriptions", &[], &body).await
    }

    /// Allow or deny a message AutoMod holds back. `moderator_id` is the logged-in user.
    pub async fn automod_decide(&self, moderator_id: &str, msg_id: &str, allow: bool) -> Result<(), String> {
        let body = serde_json::json!({ "user_id": moderator_id, "msg_id": msg_id, "action": if allow { "ALLOW" } else { "DENY" } });
        self.post("/moderation/automod/message", &[], &body).await
    }

    /// The user id of a login; None when there is no such user.
    pub async fn user_id(&self, login: &str) -> Result<Option<String>, String> {
        let j = self.get("/users", &[("login", login)]).await.map_err(|e| e.replace(" → ", ": ").replace("Helix /users: ", ""))?;
        Ok(j["data"][0]["id"].as_str().map(String::from))
    }

    /// Ban a user, or time them out for `secs`.
    pub async fn ban(&self, broadcaster_id: &str, moderator_id: &str, user_id: &str, secs: Option<u64>, reason: &str) -> Result<(), String> {
        let mut data = serde_json::json!({ "user_id": user_id });
        if let Some(s) = secs {
            data["duration"] = s.into();
        }
        if !reason.is_empty() {
            data["reason"] = reason.chars().take(500).collect::<String>().into();
        }
        let query = [("broadcaster_id", broadcaster_id), ("moderator_id", moderator_id)];
        self.post("/moderation/bans", &query, &serde_json::json!({ "data": data })).await
    }

    /// Lift a ban or a timeout.
    pub async fn unban(&self, broadcaster_id: &str, moderator_id: &str, user_id: &str) -> Result<(), String> {
        self.delete("/moderation/bans", &[("broadcaster_id", broadcaster_id), ("moderator_id", moderator_id), ("user_id", user_id)]).await
    }

    /// Remove every message from the chat.
    pub async fn clear_chat(&self, broadcaster_id: &str, moderator_id: &str) -> Result<(), String> {
        self.delete("/moderation/chat", &[("broadcaster_id", broadcaster_id), ("moderator_id", moderator_id)]).await
    }

    async fn delete(&self, path: &str, query: &[(&str, &str)]) -> Result<(), String> {
        let res = client()
            .delete(format!("https://api.twitch.tv/helix{path}"))
            .query(query)
            .header("Client-Id", &self.client_id)
            .header("Authorization", format!("Bearer {}", self.token))
            .send()
            .await
            .map_err(crate::http::describe)?;
        Self::outcome(res).await
    }

    async fn outcome(res: reqwest::Response) -> Result<(), String> {
        if res.status().is_success() {
            return Ok(());
        }
        let status = res.status().as_u16();
        let detail = res.json::<Value>().await.ok().and_then(|j| j["message"].as_str().map(String::from)).unwrap_or_default();
        Err(if detail.is_empty() { status.to_string() } else { format!("{status}: {detail}") })
    }

    async fn post(&self, path: &str, query: &[(&str, &str)], body: &Value) -> Result<(), String> {
        let res = client()
            .post(format!("https://api.twitch.tv/helix{path}"))
            .query(query)
            .header("Client-Id", &self.client_id)
            .header("Authorization", format!("Bearer {}", self.token))
            .json(body)
            .send()
            .await
            .map_err(crate::http::describe)?;
        Self::outcome(res).await
    }
}

#[cfg(test)]
mod tests {
    use super::refused;

    #[test]
    fn tells_a_refusal_from_an_outage() {
        assert!(refused("403: subscription missing proper authorization"));
        assert!(refused("401"));
        assert!(refused("Helix /users → 400"));
        assert!(!refused("Helix /users → 502"));
        assert!(!refused("429: Too Many Requests"));
        assert!(!refused("503"));
        assert!(!refused("api.twitch.tv can't be reached. Check your internet connection."));
        assert!(!refused("error decoding response body"));
    }
}
