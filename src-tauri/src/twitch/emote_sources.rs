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

fn list_url(key: &str, scope: EmoteScope, room_id: &str) -> String {
    let global = scope == EmoteScope::Global;
    match key {
        "7tv" if global => "https://7tv.io/v3/emote-sets/global".into(),
        "7tv" => format!("https://7tv.io/v3/users/twitch/{room_id}"),
        "bttv" if global => "https://api.betterttv.net/3/cached/emotes/global".into(),
        "bttv" => format!("https://api.betterttv.net/3/cached/users/twitch/{room_id}"),
        _ if global => "https://api.frankerfacez.com/v1/set/global".into(),
        _ => format!("https://api.frankerfacez.com/v1/room/id/{room_id}"),
    }
}

fn parse_list(key: &str, scope: EmoteScope, j: &Value) -> Vec<Emote> {
    let global = scope == EmoteScope::Global;
    let list = |v: &Value, one: fn(&Value, EmoteScope) -> Emote| v.as_array().into_iter().flatten().map(|e| one(e, scope)).collect::<Vec<_>>();
    match key {
        "7tv" => list(if global { &j["emotes"] } else { &j["emote_set"]["emotes"] }, seventv),
        "bttv" if global => list(j, bttv),
        "bttv" => [list(&j["channelEmotes"], bttv), list(&j["sharedEmotes"], bttv)].concat(),
        _ if global => {
            let defaults: Vec<u64> = j["default_sets"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            ffz_sets(j, Some(&defaults), scope)
        }
        _ => ffz_sets(j, None, scope),
    }
}

/// One provider's global or channel emotes; `emotes` is None until they are loaded.
struct List {
    /// As in `Emote::provider`.
    key: &'static str,
    scope: EmoteScope,
    emotes: Option<Vec<Emote>>,
}

/// The emote lists of one channel. Each loads on its own, so after an outage only the missing
/// ones are asked for again.
pub struct Lists(Vec<List>);

impl Lists {
    /// In the order they override each other: channel emotes win over globals, 7TV over BTTV
    /// over FFZ.
    pub fn new(enabled: &Providers) -> Lists {
        let on = [("ffz", enabled.ffz), ("bttv", enabled.bttv), ("7tv", enabled.seventv)];
        let of = |scope| on.into_iter().filter(|(_, on)| *on).map(move |(key, _)| List { key, scope, emotes: None });
        Lists(of(EmoteScope::Global).chain(of(EmoteScope::Channel)).collect())
    }

    /// Loads what is still missing. Returns what failed.
    pub async fn load(&mut self, room_id: &str) -> Vec<String> {
        let missing = self.0.iter_mut().filter(|l| l.emotes.is_none()).map(|l| async move {
            let url = list_url(l.key, l.scope, room_id);
            // None (404) is a channel without emotes there.
            let found = get_json(&url).await?.map(|j| parse_list(l.key, l.scope, &j));
            l.emotes = Some(found.unwrap_or_default());
            Ok(())
        });
        futures_util::future::join_all(missing).await.into_iter().filter_map(Result::err).collect()
    }

    /// All emotes. For a list that is still missing, what `old` (the same room's emotes from
    /// before a restart) has from it.
    pub fn by_name(&self, old: &HashMap<String, Emote>) -> HashMap<String, Emote> {
        let mut map = HashMap::new();
        for l in &self.0 {
            match &l.emotes {
                Some(list) => map.extend(list.iter().map(|e| (e.name.clone(), e.clone()))),
                None => map.extend(old.iter().filter(|(_, e)| e.provider == l.key && e.scope == l.scope).map(|(n, e)| (n.clone(), e.clone()))),
            }
        }
        map
    }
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

    #[test]
    fn lists_override_each_other() {
        let mut lists = Lists::new(&Providers { seventv: true, bttv: true, ffz: false });
        assert_eq!(lists.0.iter().map(|l| (l.key, l.scope)).collect::<Vec<_>>(), [
            ("bttv", EmoteScope::Global),
            ("7tv", EmoteScope::Global),
            ("bttv", EmoteScope::Channel),
            ("7tv", EmoteScope::Channel)
        ]);
        let global = parse_list("7tv", EmoteScope::Global, &json!({ "emotes": [{ "id": "g", "name": "Hat" }, { "id": "o", "name": "Only" }] }));
        let channel = parse_list("bttv", EmoteScope::Channel, &json!({ "channelEmotes": [{ "id": "c", "code": "Hat" }], "sharedEmotes": [{ "id": "s", "code": "Shared" }] }));
        lists.0[1].emotes = Some(global);
        lists.0[2].emotes = Some(channel);
        let map = lists.by_name(&HashMap::new()); // the two lists that failed to load are just not in it
        assert_eq!((map.len(), map["Hat"].id.as_str(), map["Only"].id.as_str(), map["Shared"].id.as_str()), (3, "c", "o", "s"));
        // After a restart, what a missing list had before stays; a loaded list replaces it.
        let old = [seventv(&json!({ "id": "k", "name": "Kept" }), EmoteScope::Channel), seventv(&json!({ "id": "r", "name": "Removed" }), EmoteScope::Global)];
        let map = lists.by_name(&old.into_iter().map(|e| (e.name.clone(), e)).collect());
        assert_eq!((map.len(), map.contains_key("Kept"), map.contains_key("Removed")), (4, true, false));
    }
}
