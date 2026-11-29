//! Global Twitch badges that work without a login.
//!
//! The Helix badge endpoints need a token, so anonymous (read-only) chat used to show
//! letter placeholders. Global badge images live on Twitch's CDN under fixed ids, so the
//! common ones are listed here. A login still loads the full list from Helix, including
//! the channel's own subscriber and bits badges, which then take precedence.

use crate::model::Badge;

const CDN: &str = "https://static-cdn.jtvnw.net/badges/v1";

/// (set/version, image id, title)
const GLOBAL: &[(&str, &str, &str)] = &[
    ("broadcaster/1", "5527c58c-fb7d-422d-b71b-f309dcb85cc1", "Broadcaster"),
    ("moderator/1", "3267646d-33f0-4b17-b3df-f923a41db1d0", "Moderator"),
    ("vip/1", "b817aba4-fad8-49e2-b88a-7cc744dfa6ec", "VIP"),
    ("partner/1", "d12a2e27-16f6-41d0-ab77-b780518f00a3", "Verified"),
    ("staff/1", "d97c37bd-a6f5-4c38-8f57-4e4bef88af34", "Staff"),
    ("admin/1", "9ef7e029-4cdf-4d4d-a0d5-e2b3fb2583fe", "Admin"),
    ("global_mod/1", "9384c43e-4ce7-4e94-b2a1-b93656896eba", "Global Moderator"),
    ("subscriber/0", "5d9f2208-5dd8-11e7-8513-2ff4adfae661", "Subscriber"),
    ("founder/0", "511b78a9-ab37-472f-9569-457753bbe7d3", "Founder"),
    ("premium/1", "bbbe0db0-a598-423e-86d0-f9fb98ca1933", "Prime Gaming"),
    ("turbo/1", "bd444ec6-8f34-4bf9-91f4-af1e3428d80f", "Turbo"),
    ("artist-badge/1", "4300a897-03dc-4e83-8c0e-c332fee7057f", "Artist"),
    ("bits/1", "73b5c3fb-24f9-4a82-a852-2f475b59411c", "cheer 1"),
    ("bits/100", "09d93036-e7ce-431c-9a9e-7044297133f2", "cheer 100"),
    ("bits/1000", "0d85a29e-79ad-4c63-a285-3acd2c66f2ba", "cheer 1000"),
    ("sub-gifter/1", "a5ef6c17-2e5b-4d8f-9b80-2779fd722414", "Sub Gifter"),
];

fn badge(set: &str, id: &str, title: &str) -> Badge {
    Badge {
        set: set.into(),
        url: Some(format!("{CDN}/{id}/1")),
        url2x: Some(format!("{CDN}/{id}/2")),
        title: Some(title.into()),
    }
}

/// Fallback image for a badge from the IRC `badges` tag. Subscriber and founder badges
/// of any tier fall back to Twitch's default star, which is what Twitch shows for
/// channels without their own badges.
pub fn fallback(set: &str, version: &str) -> Option<Badge> {
    let key = format!("{set}/{version}");
    if let Some((_, id, title)) = GLOBAL.iter().find(|(k, ..)| *k == key) {
        return Some(badge(set, id, title));
    }
    if matches!(set, "subscriber" | "founder") {
        let key = format!("{set}/0");
        return GLOBAL.iter().find(|(k, ..)| *k == key).map(|(_, id, title)| badge(set, id, title));
    }
    None
}

/// A few badges for the theme previews in the settings, keyed by set.
pub fn samples() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for (set, ver) in [("broadcaster", "1"), ("moderator", "1"), ("vip", "1"), ("subscriber", "0")] {
        if let Some(b) = fallback(set, ver) {
            m.insert(set.into(), serde_json::to_value(b).unwrap_or_default());
        }
    }
    serde_json::Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallbacks() {
        let b = fallback("moderator", "1").unwrap();
        assert_eq!(b.url.as_deref(), Some("https://static-cdn.jtvnw.net/badges/v1/3267646d-33f0-4b17-b3df-f923a41db1d0/1"));
        assert_eq!(b.title.as_deref(), Some("Moderator"));
        // Channel-specific sub tiers fall back to the default subscriber star.
        assert_eq!(fallback("subscriber", "3012").unwrap().url, fallback("subscriber", "0").unwrap().url);
        assert!(fallback("bits", "25000").is_none());
        assert!(fallback("predictions", "blue-1").is_none());
    }
}
