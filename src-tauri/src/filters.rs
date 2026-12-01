//! Which messages are shown, and for how long.

use crate::model::{Kind, Message, Platform};
use crate::settings::Settings;

/// Well-known chat bots, hidden when "Show bots" is off.
pub const KNOWN_BOTS: &[&str] = &[
    "nightbot", "streamelements", "streamlabs", "moobot", "fossabot", "wizebot", "sery_bot", "soundalerts",
    "botrixoficial", "kofistreambot", "pokemoncommunitygame", "commanderroot", "streamlootsbot", "deepbot",
    "coebot", "phantombot", "ankhbot", "stay_hydrated_bot", "blerp", "own3d", "lumiastream", "creatisbot",
    "tangiabot", "frostytoolsdotcom", "botisimo", "restreambot", "mixitupbot", "songlistbot", "buttsbot",
    "streamstickers", "kickbot", "botrix",
];

/// Twitch USERNOTICE msg-id → event toggle in the settings.
pub fn twitch_event_category(msg_id: &str) -> &'static str {
    match msg_id {
        "sub" | "resub" | "subgift" | "submysterygift" | "giftpaidupgrade" | "anongiftpaidupgrade" | "primepaidupgrade"
        | "communitypayforward" | "standardpayforward" => "subscriptions",
        "raid" | "unraid" => "raids",
        "announcement" => "announcements",
        _ => "other",
    }
}

pub fn should_show(m: &Message, s: &Settings) -> bool {
    if m.kind == Kind::System {
        return true;
    }
    let login = m.login.to_lowercase();
    let display = m.display_name.to_lowercase();
    let listed = |list: &[String]| !login.is_empty() && (list.contains(&login) || list.contains(&display));
    match m.platform {
        Platform::Twitch => {
            let t = &s.twitch;
            if listed(&t.blacklist) {
                return false;
            }
            // Held messages are for the moderators: bot and command filters don't hide them.
            if m.held.is_some() {
                return t.automod;
            }
            match m.kind {
                Kind::Chat => {
                    if !t.show_bots && KNOWN_BOTS.contains(&login.as_str()) {
                        return false;
                    }
                    if t.hide_commands && m.text.trim_start().starts_with('!') {
                        return false;
                    }
                }
                Kind::Event => {
                    let on = match m.event_category.as_deref().unwrap_or("other") {
                        "subscriptions" => t.events.subscriptions,
                        "raids" => t.events.raids,
                        "announcements" => t.events.announcements,
                        _ => t.events.other,
                    };
                    if !on {
                        return false;
                    }
                }
                Kind::Redemption => return t.redemptions,
                _ => {}
            }
            true
        }
        Platform::Youtube => !listed(&s.youtube.blacklist) && (s.youtube.events || !matches!(m.kind, Kind::Event | Kind::Superchat)),
        Platform::Kick => !listed(&s.kick.blacklist) && (s.kick.events || m.kind != Kind::Event),
        p => s.read_only(p).is_some_and(|k| !listed(&k.blacklist) && (k.events || !matches!(m.kind, Kind::Event | Kind::Superchat))),
    }
}

/// Seconds until the message fades, 0 = never.
pub fn fade_after(m: &Message, s: &Settings) -> u32 {
    let (fade, secs) = match m.platform {
        Platform::Twitch => (s.twitch.fade, s.twitch.fade_timeout),
        Platform::Youtube => (s.youtube.fade, s.youtube.fade_timeout),
        p => s.read_only(p).map(|k| (k.fade, k.fade_timeout)).unwrap_or((true, 30)),
    };
    if m.kind == Kind::System {
        return if fade { secs.min(15) } else { 15 };
    }
    if fade {
        secs
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::sanitize;
    use serde_json::json;

    fn msg(platform: Platform, kind: Kind, login: &str, text: &str) -> Message {
        let mut m = Message::new(platform, kind, "x");
        m.login = login.into();
        m.display_name = login.into();
        m.text = text.into();
        m
    }

    #[test]
    fn filters() {
        let s = sanitize(&json!({ "twitch": { "showBots": false, "hideCommands": true, "blacklist": "troll", "events": { "raids": false } }, "youtube": { "events": false } }));
        assert!(should_show(&msg(Platform::Twitch, Kind::Chat, "viewer", "hi"), &s));
        assert!(!should_show(&msg(Platform::Twitch, Kind::Chat, "troll", "hi"), &s));
        assert!(!should_show(&msg(Platform::Twitch, Kind::Chat, "nightbot", "hi"), &s));
        assert!(!should_show(&msg(Platform::Twitch, Kind::Chat, "viewer", "!uptime"), &s));
        let mut raid = msg(Platform::Twitch, Kind::Event, "a", "");
        raid.event_category = Some("raids".into());
        assert!(!should_show(&raid, &s));
        raid.event_category = Some("subscriptions".into());
        assert!(should_show(&raid, &s));
        assert!(!should_show(&msg(Platform::Youtube, Kind::Superchat, "a", ""), &s));
        assert_eq!(twitch_event_category("resub"), "subscriptions");
    }

    #[test]
    fn fade() {
        let s = sanitize(&json!({ "kick": { "fade": false }, "youtube": { "fadeTimeout": 12 } }));
        assert_eq!(fade_after(&msg(Platform::Kick, Kind::Chat, "a", ""), &s), 0);
        assert_eq!(fade_after(&msg(Platform::Youtube, Kind::Chat, "a", ""), &s), 12);
    }
}
