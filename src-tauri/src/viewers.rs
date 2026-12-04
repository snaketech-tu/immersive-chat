//! Live viewer counts for the overlay (optional, off by default). The app asks every source
//! that is connected and offers a count once a minute; an offline channel has no count.
//!
//! Twitch needs the login (Helix), YouTube, Kick, CHZZK and SOOP answer without one.
//! Bilibili is left out: it only publishes a "popularity" score, not people watching.

use crate::http::client;
use crate::platforms::kick::BrowserJson;
use crate::twitch::api::Helix;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How often the counts are asked for.
pub const INTERVAL_SECS: u64 = 60;

/// What is needed to ask each source; `None` where the source is off or can't tell.
#[derive(Default)]
pub struct Targets {
    /// Helix with the login, and the channel name.
    pub twitch: Option<(Helix, String)>,
    /// The live video, and the web client version the chat reader uses.
    pub youtube: Option<(String, String)>,
    /// The channel name, and the browser fallback for when Kick refuses the plain request.
    pub kick: Option<(String, Option<BrowserJson>)>,
    pub chzzk: Option<String>,
    pub soop: Option<String>,
}

/// Viewer counts by platform key ("twitch", "youtube" …), only for channels that are live.
pub type Counts = BTreeMap<&'static str, u64>;

/// What one source answered: a count, offline (None), or a failed request.
type Answer = Option<Result<Option<u64>, String>>;

/// Ask every source in `t`. A source whose request failed keeps its count from `before`, so
/// one lost request does not make the number blink away.
pub async fn fetch(t: Targets, before: &Counts) -> Counts {
    let twitch = async {
        let (h, channel) = t.twitch.as_ref()?;
        Some(h.viewer_count(channel).await)
    };
    let youtube = async {
        let (video, version) = t.youtube.as_ref()?;
        Some(youtube(video, version).await)
    };
    let kick = async {
        let (channel, fallback) = t.kick.as_ref()?;
        Some(kick(channel, fallback.as_ref()).await)
    };
    let chzzk = async {
        let channel = t.chzzk.as_ref()?;
        Some(chzzk(channel).await)
    };
    let soop = async {
        let channel = t.soop.as_ref()?;
        Some(get(&format!("https://chapi.sooplive.co.kr/api/{channel}/station")).await.map(|j| soop_count(&j)))
    };
    let (tw, yt, ki, ch, so) = tokio::join!(twitch, youtube, kick, chzzk, soop);
    merge([("twitch", tw), ("youtube", yt), ("kick", ki), ("chzzk", ch), ("soop", so)], before)
}

fn merge(answers: [(&'static str, Answer); 5], before: &Counts) -> Counts {
    let mut out = Counts::new();
    for (k, a) in answers {
        let n = match a {
            None | Some(Ok(None)) => None,
            Some(Ok(Some(n))) => Some(n),
            Some(Err(e)) => {
                log::debug!("viewers, {k}: {e}");
                before.get(k).copied()
            }
        };
        if let Some(n) = n {
            out.insert(k, n);
        }
    }
    out
}

pub(crate) async fn get(url: &str) -> Result<Value, String> {
    let res = client().get(url).header("Accept", "application/json").send().await.map_err(crate::http::describe)?;
    if !res.status().is_success() {
        return Err(res.status().as_u16().to_string());
    }
    res.json().await.map_err(|e| e.to_string())
}

/// A web client version YouTube accepts, for when the chat page did not name one.
const YOUTUBE_CLIENT_VERSION: &str = "2.20261201.00.00";

pub(crate) async fn youtube(video: &str, version: &str) -> Result<Option<u64>, String> {
    let version = if version.is_empty() { YOUTUBE_CLIENT_VERSION } else { version };
    let body = json!({ "context": { "client": { "clientName": "WEB", "clientVersion": version, "hl": "en" } }, "videoId": video });
    let res = client().post("https://www.youtube.com/youtubei/v1/updated_metadata?prettyPrint=false").json(&body).send().await.map_err(crate::http::describe)?;
    if !res.status().is_success() {
        return Err(res.status().as_u16().to_string());
    }
    Ok(youtube_count(&res.json().await.map_err(|e| e.to_string())?))
}

pub(crate) async fn chzzk(channel: &str) -> Result<Option<u64>, String> {
    let url = format!("https://api.chzzk.naver.com/polling/v2/channels/{channel}/live-status");
    let res = client().get(&url).header("Accept", "application/json").send().await.map_err(crate::http::describe)?;
    let status = res.status().as_u16();
    let j: Value = res.json().await.unwrap_or(Value::Null);
    match crate::platforms::chzzk::status_error(status, &j) {
        Some(e) => Err(e),
        None => Ok(chzzk_count(&j)),
    }
}

/// Kick's bot protection refuses the app's own HTTP client on many PCs, so the count usually
/// comes through the browser fallback, a hidden page. While gaming, open it at most this often.
const KICK_FALLBACK_EVERY: Duration = Duration::from_secs(120);
static KICK_FALLBACK_LAST: Mutex<Option<Instant>> = Mutex::new(None);

pub(crate) async fn kick(channel: &str, fallback: Option<&BrowserJson>) -> Result<Option<u64>, String> {
    // Kick writes a username's "_" as "-" in the channel address, like the chat lookup.
    let dashed = channel.replace('_', "-");
    let mut tries = vec![channel];
    if dashed != channel {
        tries.push(&dashed);
    }
    for s in tries {
        let url = format!("https://kick.com/api/v2/channels/{}/livestream", url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>());
        let res = client().get(&url).header("Accept", "application/json").send().await.map_err(crate::http::describe)?;
        let j = match res.status().as_u16() {
            404 => continue,
            200..=299 => res.json::<Value>().await.map_err(|e| e.to_string())?,
            403 | 429 if fallback.is_some() => {
                {
                    let mut last = KICK_FALLBACK_LAST.lock().unwrap();
                    if last.is_some_and(|t| t.elapsed() < KICK_FALLBACK_EVERY) {
                        // The count from the last time stays meanwhile.
                        return Err("refused, browser fallback used recently".into());
                    }
                    *last = Some(Instant::now());
                }
                (fallback.unwrap())(url).await?
            }
            status => return Err(status.to_string()),
        };
        return Ok(kick_count(&j));
    }
    Ok(None)
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Helix `/streams`: one entry while live, none while offline.
pub fn twitch_count(j: &Value) -> Option<u64> {
    number(&j["data"][0]["viewer_count"])
}

/// `updated_metadata`: the "N watching now" of a live video (a video that has ended has
/// only its views, which are not people watching).
pub fn youtube_count(j: &Value) -> Option<u64> {
    let r = j["actions"].as_array()?.iter().find_map(|a| a.get("updateViewershipAction"))?;
    let r = &r["viewCount"]["videoViewCountRenderer"];
    if r["isLive"].as_bool() != Some(true) {
        return None;
    }
    number(&r["originalViewCount"])
}

/// `/api/v2/channels/<name>/livestream`: `data` is null while offline.
pub fn kick_count(j: &Value) -> Option<u64> {
    number(&j["data"]["viewers"])
}

/// CHZZK live status: the count is only meaningful while the broadcast is open.
pub fn chzzk_count(j: &Value) -> Option<u64> {
    let c = &j["content"];
    (c["status"].as_str() == Some("OPEN")).then(|| number(&c["concurrentUserCount"])).flatten()
}

/// SOOP station: `broad` is null while offline.
pub fn soop_count(j: &Value) -> Option<u64> {
    number(&j["broad"]["current_sum_viewer"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_counts() {
        assert_eq!(twitch_count(&json!({ "data": [{ "viewer_count": 1234, "type": "live" }] })), Some(1234));
        assert_eq!(twitch_count(&json!({ "data": [] })), None);

        let yt = |live: bool| json!({ "actions": [{ "updateDateTextAction": {} }, { "updateViewershipAction": { "viewCount": { "videoViewCountRenderer": {
            "viewCount": { "simpleText": "8,999 watching now" }, "isLive": live, "originalViewCount": "8999" } } } }] });
        assert_eq!(youtube_count(&yt(true)), Some(8999));
        assert_eq!(youtube_count(&yt(false)), None);
        assert_eq!(youtube_count(&json!({})), None);

        assert_eq!(kick_count(&json!({ "data": { "id": 1, "viewers": 12052 } })), Some(12052));
        assert_eq!(kick_count(&json!({ "data": null })), None);

        assert_eq!(chzzk_count(&json!({ "content": { "status": "OPEN", "concurrentUserCount": 321 } })), Some(321));
        assert_eq!(chzzk_count(&json!({ "content": { "status": "CLOSE", "concurrentUserCount": 0 } })), None);

        assert_eq!(soop_count(&json!({ "broad": { "user_id": "x", "current_sum_viewer": 43312 } })), Some(43312));
        assert_eq!(soop_count(&json!({ "broad": null })), None);
    }

    #[test]
    fn failed_requests_keep_the_last_count() {
        let before: Counts = [("twitch", 10), ("youtube", 20), ("kick", 30)].into_iter().collect();
        let now = merge(
            [("twitch", Some(Ok(Some(11)))), ("youtube", Some(Err("timeout".into()))), ("kick", Some(Ok(None))), ("chzzk", Some(Err("x".into()))), ("soop", None)],
            &before,
        );
        assert_eq!(now, [("twitch", 11), ("youtube", 20)].into_iter().collect::<Counts>());
    }
}
