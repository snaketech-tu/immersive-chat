//! Which messages are shown, and for how long.

use crate::model::{EventCategory, Kind, Message};
use crate::settings::{Names, Settings, Twitch};

/// Well-known chat bots, hidden when "Show bots" is off.
pub const KNOWN_BOTS: &[&str] = &[
    "nightbot", "streamelements", "streamlabs", "moobot", "fossabot", "wizebot", "sery_bot", "soundalerts",
    "botrixoficial", "kofistreambot", "pokemoncommunitygame", "commanderroot", "streamlootsbot", "deepbot",
    "coebot", "phantombot", "ankhbot", "stay_hydrated_bot", "blerp", "own3d", "lumiastream", "creatisbot",
    "tangiabot", "frostytoolsdotcom", "botisimo", "restreambot", "mixitupbot", "songlistbot", "buttsbot",
    "streamstickers", "kickbot", "botrix",
];

/// Twitch USERNOTICE msg-id → event toggle in the settings.
pub fn twitch_event_category(msg_id: &str) -> EventCategory {
    match msg_id {
        "sub" | "resub" | "subgift" | "submysterygift" | "giftpaidupgrade" | "anongiftpaidupgrade" | "primepaidupgrade"
        | "communitypayforward" | "standardpayforward" => EventCategory::Subscriptions,
        "raid" | "unraid" => EventCategory::Raids,
        "announcement" => EventCategory::Announcements,
        _ => EventCategory::Other,
    }
}

pub fn should_show(m: &Message, s: &Settings) -> bool {
    let login = m.login.to_lowercase();
    let display = m.display_name.to_lowercase();
    let listed = |list: &Names| !login.is_empty() && (list.has(&login) || list.has(&display));
    match s.source(m.platform) {
        _ if m.kind == Kind::System => true,
        Some(src) => !listed(&src.blacklist) && (src.events || !m.kind.is_event()),
        None => !listed(&s.twitch.blacklist) && twitch_shows(m, &s.twitch, &login),
    }
}

fn twitch_shows(m: &Message, t: &Twitch, login: &str) -> bool {
    // Held messages are for the moderators: bot and command filters don't hide them.
    match &m.kind {
        _ if m.held.is_some() => t.automod,
        Kind::Chat => (t.show_bots || !KNOWN_BOTS.contains(&login)) && !(t.hide_commands && m.text.trim_start().starts_with('!')),
        Kind::Event { event_category } => match event_category {
            EventCategory::Subscriptions => t.events.subscriptions,
            EventCategory::Raids => t.events.raids,
            EventCategory::Announcements => t.events.announcements,
            EventCategory::Other => t.events.other,
        },
        Kind::Redemption => t.redemptions,
        Kind::System | Kind::Superchat { .. } => true,
    }
}

/// Seconds until the message fades, 0 = never. Notices fade after 15 s at most.
pub fn fade_after(m: &Message, s: &Settings) -> u32 {
    let (fade, secs) = (s.general.fade, s.general.fade_timeout);
    match (m.kind == Kind::System, fade) {
        (true, true) => secs.0.min(15),
        (true, false) => 15,
        (false, true) => secs.0,
        (false, false) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Platform;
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
        let mut raid = msg(Platform::Twitch, Kind::Event { event_category: EventCategory::Raids }, "a", "");
        assert!(!should_show(&raid, &s));
        raid.kind = Kind::Event { event_category: EventCategory::Subscriptions };
        assert!(should_show(&raid, &s));
        assert!(!should_show(&msg(Platform::Youtube, Kind::Superchat { amount: "1".into() }, "a", ""), &s));
        assert_eq!(twitch_event_category("resub"), EventCategory::Subscriptions);
    }

    #[test]
    fn fade() {
        let s = sanitize(&json!({ "general": { "fadeTimeout": 12 } }));
        assert_eq!(fade_after(&msg(Platform::Kick, Kind::Chat, "a", ""), &s), 12);
        assert_eq!(fade_after(&msg(Platform::Youtube, Kind::System, "a", ""), &s), 12);
        let s = sanitize(&json!({ "general": { "fade": false } }));
        assert_eq!(fade_after(&msg(Platform::Youtube, Kind::Chat, "a", ""), &s), 0);
        assert_eq!(fade_after(&msg(Platform::Youtube, Kind::System, "a", ""), &s), 15, "notices always go");
    }
}
