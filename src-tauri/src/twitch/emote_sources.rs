//! Third-party emotes (7TV, BetterTTV, FrankerFaceZ). Public endpoints, no login; the channel
//! is identified by its Twitch user id. Each provider fails on its own without blocking chat.

use crate::http::get_json;
use crate::model::{Emote, EmoteScope};
use crate::settings::Providers;
use serde_json::Value;
use std::collections::HashMap;

fn https(u: &str) -> String {
    if let Some(r) = u.strip_prefix("//") {
        format!("https://{r}")
    } else {
        u.to_string()
    }
}

pub fn seventv(e: &Value, scope: EmoteScope) -> Emote {
    let id = e["id"].as_str().unwrap_or_default();
    let data = &e["data"];
    let base = data["host"]["url"].as_str().map_or_else(|| format!("https://cdn.7tv.app/emote/{id}"), https);
    let flags = e["flags"].as_u64().unwrap_or(0);
    let dflags = data["flags"].as_u64().unwrap_or(0);
    Emote {
        name: e["name"].as_str().unwrap_or_default().into(),
        id: id.into(),
        url: format!("{base}/1x.webp"),
        url2x: format!("{base}/2x.webp"),
        provider: "7tv".into(),
        // ActiveEmote flag 1 = zero-width, or emote data flag 256 = zero-width by default
        zero_width: flags & 1 != 0 || dflags & 256 != 0,
        scope,
    }
}

const BTTV_ZERO_WIDTH: &[&str] = &["SoSnowy", "IceCold", "SantaHat", "TopHat", "ReinDeer", "CandyCane", "cvMask", "cvHazmat"];

pub fn bttv(e: &Value, scope: EmoteScope) -> Emote {
    let id = e["id"].as_str().unwrap_or_default();
    let code = e["code"].as_str().unwrap_or_default();
    Emote {
        name: code.into(),
        id: id.into(),
        url: format!("https://cdn.betterttv.net/emote/{id}/1x"),
        url2x: format!("https://cdn.betterttv.net/emote/{id}/2x"),
        provider: "bttv".into(),
        zero_width: BTTV_ZERO_WIDTH.contains(&code),
        scope,
    }
}

pub fn ffz_sets(j: &Value, only: Option<&[u64]>, scope: EmoteScope) -> Vec<Emote> {
    let mut out = vec![];
    let Some(sets) = j["sets"].as_object() else { return out };
    for (id, set) in sets {
        if let Some(only) = only {
            if !only.contains(&id.parse().unwrap_or(u64::MAX)) {
                continue;
            }
        }
        for e in set["emoticons"].as_array().into_iter().flatten() {
            let urls = &e["urls"];
            let one = urls["1"].as_str().or_else(|| urls.as_object().and_then(|o| o.values().next()).and_then(Value::as_str));
            let Some(one) = one else { continue };
            out.push(Emote {
                name: e["name"].as_str().unwrap_or_default().into(),
                id: e["id"].to_string(),
                url: https(one),
                url2x: https(urls["2"].as_str().unwrap_or(one)),
                provider: "ffz".into(),
                zero_width: e["modifier"].as_bool().unwrap_or(false),
                scope,
            });
        }
    }
    out
}

async fn load_provider(key: &str, room_id: &str) -> (Vec<Emote>, Vec<Emote>, Vec<String>) {
    let mut errors = vec![];
    let mut take = |r: Result<Option<Value>, String>, what: &str| match r {
        Ok(v) => v,
        Err(e) => {
            errors.push(format!("{key} {what}: {e}"));
            None
        }
    };
    let (global, channel) = match key {
        "seventv" => {
            let cu = format!("https://7tv.io/v3/users/twitch/{room_id}");
            let (g, c) = tokio::join!(get_json("https://7tv.io/v3/emote-sets/global"), get_json(&cu));
            let g = take(g, "global");
            let c = take(c, "channel");
            (
                g.map(|j| j["emotes"].as_array().into_iter().flatten().map(|e| seventv(e, EmoteScope::Global)).collect()).unwrap_or_default(),
                c.map(|j| j["emote_set"]["emotes"].as_array().into_iter().flatten().map(|e| seventv(e, EmoteScope::Channel)).collect()).unwrap_or_default(),
            )
        }
        "bttv" => {
            let cu = format!("https://api.betterttv.net/3/cached/users/twitch/{room_id}");
            let (g, c) = tokio::join!(get_json("https://api.betterttv.net/3/cached/emotes/global"), get_json(&cu));
            let g = take(g, "global");
            let c = take(c, "channel");
            (
                g.map(|j| j.as_array().into_iter().flatten().map(|e| bttv(e, EmoteScope::Global)).collect()).unwrap_or_default(),
                c.map(|j| {
                    j["channelEmotes"].as_array().into_iter().flatten().chain(j["sharedEmotes"].as_array().into_iter().flatten()).map(|e| bttv(e, EmoteScope::Channel)).collect()
                })
                .unwrap_or_default(),
            )
        }
        _ => {
            let cu = format!("https://api.frankerfacez.com/v1/room/id/{room_id}");
            let (g, c) = tokio::join!(get_json("https://api.frankerfacez.com/v1/set/global"), get_json(&cu));
            let g = take(g, "global");
            let c = take(c, "channel");
            (
                g.map(|j| {
                    let defaults: Vec<u64> = j["default_sets"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                    ffz_sets(&j, Some(&defaults), EmoteScope::Global)
                })
                .unwrap_or_default(),
                c.map(|j| ffz_sets(&j, None, EmoteScope::Channel)).unwrap_or_default(),
            )
        }
    };
    (global, channel, errors)
}

/// Channel emotes override globals; 7TV wins over BTTV over FFZ.
pub async fn load(room_id: &str, enabled: &Providers) -> (HashMap<String, Emote>, Vec<String>) {
    let order: Vec<&str> = [("ffz", enabled.ffz), ("bttv", enabled.bttv), ("seventv", enabled.seventv)]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(k, _)| k)
        .collect();
    let results = futures_util::future::join_all(order.iter().map(|k| load_provider(k, room_id))).await;
    let mut map = HashMap::new();
    let mut errors = vec![];
    for (g, _, e) in &results {
        for em in g {
            map.insert(em.name.clone(), em.clone());
        }
        errors.extend(e.iter().cloned());
    }
    for (_, c, _) in &results {
        for em in c {
            map.insert(em.name.clone(), em.clone());
        }
    }
    (map, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_providers() {
        let e = seventv(&json!({ "id": "a", "name": "Hat", "flags": 1, "data": { "host": { "url": "//cdn.7tv.app/emote/a" } } }), EmoteScope::Channel);
        assert!(e.zero_width);
        assert_eq!(e.url, "https://cdn.7tv.app/emote/a/1x.webp");
        assert!(bttv(&json!({ "id": "b", "code": "SoSnowy" }), EmoteScope::Global).zero_width);
        let f = ffz_sets(&json!({ "sets": { "3": { "emoticons": [{ "id": 9, "name": "F", "urls": { "1": "//cdn.ffz/9/1" } }] }, "4": { "emoticons": [{ "id": 1, "name": "X", "urls": { "1": "x" } }] } } }), Some(&[3]), EmoteScope::Global);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].url, "https://cdn.ffz/9/1");
    }
}
