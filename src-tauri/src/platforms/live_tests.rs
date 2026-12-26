//! Live end-to-end checks for the chat sources that are read without an official API: look up a channel that is live right
//! now, connect with the real `Source` code, and count the chat messages that arrive.
//! They need the network and a busy live channel, so they are ignored by default:
//!
//! ```text
//! cargo test --lib live_ -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Each test finds a popular live channel itself. To test a given channel instead, set
//! `LIVE_CHZZK` (channel id), `LIVE_SOOP` (streamer id), `LIVE_BILIBILI` (room number),
//! `LIVE_YOUTUBE` (handle or video) or `LIVE_KICK` (channel).
//!
//! `.github/workflows/live.yml` runs them every day and opens an issue when one fails, so a
//! site change shows up there before users run into it.
//! `LIVE_SECONDS` sets how long to listen (default 60, Bilibili 120).
#![expect(clippy::print_stdout, reason = "the report is the point of these tests")]

use super::{bilibili::Bilibili, chzzk::Chzzk, fetch_json, kick::Kick, soop::Soop, youtube::YouTube, End, Source, Target};
use crate::hub::{Ctx, Ev};
use crate::model::Kind;
use crate::settings::Settings;
use serde_json::Value;
use std::sync::Arc;
use parking_lot::RwLock;
use std::time::Duration;

fn listen_for(default_secs: u64) -> Duration {
    Duration::from_secs(std::env::var("LIVE_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(default_secs))
}

/// The channel from the environment, or else the first of `found` that the lookup accepts
/// (popular channels can be limited to their country, for example).
async fn pick<S: Source>(source: &S, var: &str, found: Option<Vec<String>>) -> String {
    if let Ok(c) = std::env::var(var) {
        if !c.trim().is_empty() {
            return c.trim().to_string();
        }
    }
    for c in found.unwrap_or_default().into_iter().take(10) {
        match source.lookup(&c).await {
            Ok(_) => return c,
            Err(e) => println!("  skipping {c}: {e}"),
        }
    }
    panic!("could not find a live channel by myself; set {var}")
}

/// Look up `channel`, connect, and listen. Fails unless the chat accepted the connection
/// and at least one chat message arrived.
async fn run<S: Source>(source: &S, channel: &str, listen: Duration) {
    println!("{}: channel {channel}", S::NAME);
    let info = source.lookup(channel).await.unwrap_or_else(|e| panic!("{}: lookup failed: {e}", S::NAME));
    let chat = listen_to(source, channel, &info, listen).await;
    assert!(chat > 0, "{}: connected, but no chat message arrived", S::NAME);
}

/// Connect to a chat that was looked up and listen. Returns how many chat messages arrived;
/// fails when the chat does not accept or does not keep the connection.
async fn listen_to<S: Source>(source: &S, channel: &str, info: &S::Info, listen: Duration) -> usize {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let ctx = Ctx { tx, settings: Arc::new(RwLock::new(Settings::default())) };
    let mut connected = false;
    let target = Target::same(channel.to_string());
    let end = tokio::time::timeout(listen, source.session(&ctx, &target, info, &mut connected)).await;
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
        Ok(Err(e)) => format!("ended early: {e:?}"),
        Ok(Ok(never)) => match *never {},
    };
    println!("{}: connected={connected}, {chat} chat messages, {events} other events, {system} notices, {ended}", S::NAME);
    assert!(connected, "{}: the chat never accepted the connection", S::NAME);
    assert!(matches!(end, Err(_) | Ok(Err(End::Now))), "{}: the connection dropped", S::NAME);
    chat
}

/// Say on the workflow run's page, not only in the log, that a green check left something out.
fn not_checked(what: &str) {
    println!("::warning title=Not checked::{what}");
}

async fn json(url: &str) -> Option<Value> {
    fetch_json(url, "test").await.map_err(|e| println!("  discovery {url}: {e}")).ok()
}

/// The `path` field of each item in a list, as text (some ids are numbers).
fn strings(v: &Value, path: &[&str]) -> Vec<String> {
    let field = |x: &Value| {
        let f = path.iter().fold(x, |x, k| &x[*k]);
        f.as_str().map(String::from).or_else(|| f.as_i64().map(|n| n.to_string()))
    };
    v.as_array().into_iter().flatten().filter_map(field).collect()
}

#[tokio::test]
#[ignore = "needs the network and a live CHZZK channel"]
async fn live_chzzk() {
    let found = json("https://api.chzzk.naver.com/service/v1/lives?size=10&sortType=POPULAR").await.map(|j| strings(&j["content"]["data"], &["channel", "channelId"]));
    run(&Chzzk, &pick(&Chzzk, "LIVE_CHZZK", found).await, listen_for(60)).await;
}

#[tokio::test]
#[ignore = "needs the network and a live SOOP channel"]
async fn live_soop() {
    let found = json("https://live.sooplive.co.kr/api/main_broad_list_api.php?selectType=action&orderType=view_cnt&pageNo=1&lang=ko_KR").await.map(|j| strings(&j["broad"], &["user_id"]));
    run(&Soop, &pick(&Soop, "LIVE_SOOP", found).await, listen_for(60)).await;
}

#[tokio::test]
#[ignore = "needs the network and a live Bilibili room"]
async fn live_bilibili() {
    // The most watched rooms overall are often chat rooms with little chat; game rooms
    // (parent area 2) chat more. Danmaku is slower than on the other sites: listen longer.
    let mut found = vec![];
    for area in ["2", "0"] {
        let url = format!("https://api.live.bilibili.com/room/v1/Area/getListByAreaID?areaId={area}&sort=online&pageSize=5&page=1");
        if let Some(j) = json(&url).await {
            found.extend(strings(&j["data"], &["roomid"]));
        }
    }
    run(&Bilibili, &pick(&Bilibili, "LIVE_BILIBILI", Some(found)).await, listen_for(120)).await;
}

/// True when YouTube answers this network with its "Sign in to confirm you're not a bot" page
/// instead of the channel's /live page. It does that to GitHub's servers: the page then has no
/// stream in it and the app would wrongly call the channel offline. At home it comes through.
async fn youtube_bot_check(channel: &str) -> bool {
    let Some(super::youtube::Source::LivePage(url)) = super::youtube::resolve_source(channel) else { return false };
    let Ok(res) = crate::http::client().get(&url).send().await else { return false };
    let html = res.text().await.unwrap_or_default();
    html.contains("\"LOGIN_REQUIRED\"") && html.contains("not a bot")
}

/// A running stream of `channel` from its public list of streams, for when /live is refused.
/// None when that list is refused too. Streams whose chat page the app cannot read are a
/// failure: that is what this check is for.
async fn listed_stream(channel: &str) -> Option<String> {
    let html = super::youtube::page(&format!("https://www.youtube.com/{channel}/streams")).await.ok()?;
    let mut ids: Vec<&str> = html.split("\"videoId\":\"").skip(1).filter_map(|s| s.get(..11)).collect();
    ids.dedup();
    ids.truncate(5); // running streams come first
    let mut errors = vec![];
    for id in &ids {
        match YouTube::default().lookup(id).await {
            Ok(_) => return Some((*id).into()),
            Err(e) => errors.push(format!("{id}: {e}")),
        }
    }
    assert!(errors.is_empty(), "YouTube: no listed stream has a readable chat: {errors:?}");
    None
}

#[tokio::test]
#[ignore = "needs the network and a live YouTube stream"]
async fn live_youtube() {
    // A 24/7 stream with a busy chat; its handle finds the running stream.
    let channel = std::env::var("LIVE_YOUTUBE").ok().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| "@LofiGirl".into());
    let mut stream = channel.trim().to_string();
    if youtube_bot_check(&stream).await {
        let Some(id) = listed_stream(&stream).await else {
            return not_checked("YouTube asked this network to sign in to confirm it is not a bot, so nothing about YouTube was tested.");
        };
        not_checked("YouTube refused the channel's /live page to this network, so finding a channel's stream was not tested. Reading its chat was.");
        stream = id;
    }
    let video = super::youtube::detect(&stream).await.unwrap_or_else(|e| panic!("YouTube: {e}"));
    let html = super::youtube::page(&format!("https://www.youtube.com/live_chat?is_popout=1&v={video}")).await.unwrap_or_else(|e| panic!("YouTube: {e}"));
    assert!(super::youtube::all_messages(&html).await.is_ok(), "YouTube: the \"Live chat\" view with all messages was not found");
    run(&YouTube::default(), &stream, listen_for(60)).await;
}

/// A busy Kick chat whose numbers are known (xqc): they stay the same for a channel, so this
/// one needs no lookup.
const KNOWN_KICK_CHAT: (&str, u64) = ("xqc", 668);

#[tokio::test]
#[ignore = "needs the network and a live Kick channel"]
async fn live_kick() {
    // Without the app's hidden browser, Kick's Cloudflare turns away the channel lookup from
    // many networks (data centres especially). That is not a broken Kick.
    let blocked = |e: &str| ["403", "429"].iter().any(|code| e.contains(&format!("({code})")));
    let mut why = "the channel lookup was refused".to_string();
    let found = match std::env::var("LIVE_KICK") {
        Ok(c) if !c.trim().is_empty() => vec![c.trim().to_string()],
        _ => match fetch_json("https://kick.com/stream/featured-livestreams/en", "Kick").await {
            Ok(j) => strings(&j["data"], &["channel", "slug"]),
            Err(e) => {
                why = format!("the list of live channels gave an error ({e})");
                vec![]
            }
        },
    };
    if found.is_empty() && !why.contains("error") {
        why = "the list of live channels was empty".into();
    }
    let mut refused = 0;
    for c in found.iter().take(10) {
        match Kick::default().lookup(c).await {
            Ok(_) => return run(&Kick::default(), c, listen_for(60)).await,
            Err(e) if blocked(&e) => refused += 1,
            Err(e) => println!("  skipping {c}: {e}"),
        }
    }
    assert!(found.is_empty() || refused > 0, "Kick: no featured channel could be looked up; set LIVE_KICK");
    // The chat itself is not behind Cloudflare. A key that Kick switched off, or a new
    // connection protocol, still shows here; the channel may be offline, so silence is no failure.
    let (channel, id) = KNOWN_KICK_CHAT;
    let info = super::kick::Info { chatroom_id: id, channel_id: id, sub_badges: vec![] };
    let chat = listen_to(&Kick::default(), channel, &info, listen_for(60)).await;
    let tested = if chat > 0 { "Connecting and reading messages works" } else { "Connecting works, but no message came (the channel may be offline), so reading messages was not tested" };
    not_checked(&format!("Kick: {why}, so finding a channel was not tested. {tested}."));
}

/// The viewer counter against popular live channels: every source that offers a count must
/// give one (Kick may refuse plain requests from some networks; it is only reported).
/// Bilibili's numbers are printed for comparison, the app does not use them.
#[tokio::test]
#[ignore = "needs the network and live channels"]
async fn live_viewers() {
    use crate::viewers;
    let mut missing = vec![];
    let first = |v: Option<Vec<String>>| v.unwrap_or_default().into_iter().take(3).collect::<Vec<_>>();

    for c in first(json("https://api.chzzk.naver.com/service/v1/lives?size=10&sortType=POPULAR").await.map(|j| strings(&j["content"]["data"], &["channel", "channelId"]))) {
        let r = viewers::chzzk(&c).await;
        println!("CHZZK {c}: {r:?}");
        // Streams limited to Korea give no count abroad either (live_chzzk skips them too).
        let korea_only = r.as_ref().is_err_and(|e| *e == crate::i18n::t("source.krOnly", &[]));
        if !korea_only && !matches!(r, Ok(Some(_))) {
            missing.push(format!("CHZZK {c}"));
        }
    }
    for c in first(json("https://live.sooplive.co.kr/api/main_broad_list_api.php?selectType=action&orderType=view_cnt&pageNo=1&lang=ko_KR").await.map(|j| strings(&j["broad"], &["user_id"]))) {
        let r = viewers::get(&format!("https://chapi.sooplive.co.kr/api/{c}/station")).await.map(|j| viewers::soop_count(&j));
        println!("SOOP {c}: {r:?}");
        if !matches!(r, Ok(Some(_))) {
            missing.push(format!("SOOP {c}"));
        }
    }
    let yt = std::env::var("LIVE_YOUTUBE").unwrap_or_else(|_| "@LofiGirl".into());
    match super::youtube::detect(&yt).await {
        Ok(video) => {
            let r = viewers::youtube(&video, "").await;
            println!("YouTube {yt} ({video}): {r:?}");
            if !matches!(r, Ok(Some(_))) {
                missing.push(format!("YouTube {yt}"));
            }
        }
        Err(_) if youtube_bot_check(&yt).await => not_checked("YouTube asked this network to sign in to confirm it is not a bot, so its viewer count was not tested."),
        Err(e) => missing.push(format!("YouTube {yt}: {e}")),
    }
    let kick = match std::env::var("LIVE_KICK") {
        Ok(c) => vec![c],
        Err(_) => first(json("https://kick.com/stream/featured-livestreams/en").await.map(|j| strings(&j["data"], &["channel", "slug"]))),
    };
    let mut kick_counts = 0_usize;
    for c in kick {
        let r = viewers::kick(&c, None).await;
        println!("Kick {c}: {r:?}");
        kick_counts += usize::from(matches!(r, Ok(Some(_))));
    }
    if kick_counts == 0 {
        not_checked("Kick gave no viewer count to this network, so its counter was not tested.");
    }
    for room in first(json("https://api.live.bilibili.com/room/v1/Area/getListByAreaID?areaId=0&sort=online&pageSize=5&page=1").await.map(|j| strings(&j["data"], &["roomid"]))) {
        let info = json(&format!("https://api.live.bilibili.com/room/v1/Room/get_info?room_id={room}")).await.unwrap_or_default();
        let uid = info["data"]["uid"].as_i64().unwrap_or(0);
        let rank = json(&format!("https://api.live.bilibili.com/xlive/general-interface/v1/rank/getOnlineGoldRank?ruid={uid}&roomId={room}&page=1&pageSize=1")).await.unwrap_or_default();
        println!("Bilibili {room}: get_info.online={} (popularity), onlineNum={} (high-energy users)", info["data"]["online"], rank["data"]["onlineNum"]);
    }
    assert!(missing.is_empty(), "no count for: {missing:?}");
}
