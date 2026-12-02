//! Live end-to-end checks for the read-only sources: look up a channel that is live right
//! now, connect with the real `Source` code, and count the chat messages that arrive.
//! They need the network and a busy live channel, so they are ignored by default:
//!
//! ```text
//! cargo test --lib live_ -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Each test finds a popular live channel itself. To test a given channel instead, set
//! `LIVE_CHZZK` (channel id), `LIVE_SOOP` (streamer id) or `LIVE_BILIBILI` (room number).
//! `LIVE_SECONDS` sets how long to listen (default 60).

use super::{bilibili::Bilibili, chzzk::Chzzk, fetch_json, soop::Soop, End, Source};
use crate::hub::{Ctx, Ev};
use crate::model::Kind;
use crate::settings::Settings;
use serde_json::Value;
use std::sync::{Arc, RwLock};
use std::time::Duration;

fn listen_for() -> Duration {
    Duration::from_secs(std::env::var("LIVE_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(60))
}

/// The channel from the environment, or else the first channel `find` names.
async fn channel(var: &str, find: impl std::future::Future<Output = Option<String>>) -> String {
    if let Ok(c) = std::env::var(var) {
        if !c.trim().is_empty() {
            return c.trim().to_string();
        }
    }
    find.await.unwrap_or_else(|| panic!("could not find a live channel by myself; set {var}"))
}

/// Look up `channel`, connect, and listen. Fails unless the chat accepted the connection
/// and at least one chat message arrived.
async fn run<S: Source>(channel: &str) {
    println!("{}: channel {channel}", S::NAME);
    let info = S::lookup(channel).await.unwrap_or_else(|e| panic!("{}: lookup failed: {e}", S::NAME));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let ctx = Ctx { tx, settings: Arc::new(RwLock::new(Settings::default())) };
    let mut wake = crate::power::subscribe();
    let mut connected = false;
    let end = tokio::time::timeout(listen_for(), S::session(&ctx, channel, &info, &mut connected, &mut wake)).await;
    let (mut chat, mut events, mut system) = (0, 0, 0);
    while let Ok(ev) = rx.try_recv() {
        if let Ev::Msg(m) = ev {
            match m.kind {
                Kind::Chat => {
                    chat += 1;
                    if chat <= 5 {
                        println!("  {}: {}", m.display_name, m.text);
                    }
                }
                Kind::System => {
                    system += 1;
                    println!("  [system] {}", m.text);
                }
                _ => events += 1,
            }
        }
    }
    let ended = match &end {
        Err(_) => "still connected".to_string(),
        Ok(e) => format!("ended early: {e:?}"),
    };
    println!("{}: connected={connected}, {chat} chat messages, {events} other events, {system} notices, {ended}", S::NAME);
    assert!(connected, "{}: the chat never accepted the connection", S::NAME);
    assert!(chat > 0, "{}: connected, but no chat message arrived", S::NAME);
    assert!(matches!(end, Err(_) | Ok(End::Moved)), "{}: the connection dropped", S::NAME);
}

async fn json(url: &str) -> Option<Value> {
    fetch_json(url, "test").await.map_err(|e| println!("  discovery {url}: {e}")).ok()
}

#[tokio::test]
#[ignore = "needs the network and a live CHZZK channel"]
async fn live_chzzk() {
    let c = channel("LIVE_CHZZK", async {
        let j = json("https://api.chzzk.naver.com/service/v1/lives?size=1&sortType=POPULAR").await?;
        j["content"]["data"][0]["channel"]["channelId"].as_str().map(String::from)
    })
    .await;
    run::<Chzzk>(&c).await;
}

#[tokio::test]
#[ignore = "needs the network and a live SOOP channel"]
async fn live_soop() {
    let c = channel("LIVE_SOOP", async {
        let j = json("https://live.sooplive.co.kr/api/main_broad_list_api.php?selectType=action&orderType=view_cnt&pageNo=1&lang=ko_KR").await?;
        j["broad"][0]["user_id"].as_str().map(String::from)
    })
    .await;
    run::<Soop>(&c).await;
}

#[tokio::test]
#[ignore = "needs the network and a live Bilibili room"]
async fn live_bilibili() {
    let c = channel("LIVE_BILIBILI", async {
        let j = json("https://api.live.bilibili.com/room/v1/Area/getListByAreaID?areaId=0&sort=online&pageSize=1&page=1").await?;
        j["data"][0]["roomid"].as_i64().map(|n| n.to_string())
    })
    .await;
    run::<Bilibili>(&c).await;
}
