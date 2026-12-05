//! Settings: a typed struct built from (possibly partial, old or broken) JSON, plus
//! the settings file on disk. The UI sends partial JSON patches that are deep-merged.

use crate::themes;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::LazyLock;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct General {
    pub language: String,
    /// Set once the user picks a language themselves. Older versions saved German as the
    /// default without asking, so a "de" without this flag is read as English.
    pub language_chosen: bool,
    pub show_timestamps: bool,
    pub show_waiting_message: bool,
    pub max_messages: u32,
    pub opacity: f64,
    pub hide_from_capture: bool,
    pub restore_focus: bool,
    pub highlight_mentions: bool,
    pub launch_at_startup: bool,
    /// Open the settings window every time the app starts.
    pub open_settings_on_start: bool,
    pub show_platform_icons: bool,
    /// Show how many people watch each live channel (off by default).
    pub show_viewer_count: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TwitchEvents {
    pub subscriptions: bool,
    pub raids: bool,
    pub announcements: bool,
    pub other: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Twitch {
    pub channel: String,
    pub fade: bool,
    pub fade_timeout: u32,
    pub show_bots: bool,
    pub hide_commands: bool,
    pub hide_badges: bool,
    pub blacklist: Vec<String>,
    pub events: TwitchEvents,
    pub redemptions: bool,
    /// Show messages AutoMod holds back (broadcaster and moderators) with allow / deny.
    pub automod: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct YouTube {
    pub source: String,
    pub fade: bool,
    pub fade_timeout: u32,
    pub blacklist: Vec<String>,
    pub hide_badges: bool,
    pub events: bool,
}

/// Settings of a read-only channel source: Kick, CHZZK, SOOP and Bilibili.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Kick {
    pub channel: String,
    pub fade: bool,
    pub fade_timeout: u32,
    pub blacklist: Vec<String>,
    pub hide_badges: bool,
    pub events: bool,
}

/// Discord: the channel picked in the settings (by id), with the names to show for it. The
/// bot's token is not kept here but encrypted in its own file (see `platforms::discord`).
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Discord {
    #[serde(flatten)]
    pub base: Kick,
    pub guild: String,
    pub guild_name: String,
    pub channel_name: String,
}

impl Discord {
    /// "Server › #channel", for the status line and notices.
    pub fn label(&self) -> String {
        match (self.guild_name.is_empty(), self.channel_name.is_empty()) {
            (_, true) => crate::i18n::t("discord.thisChannel", &[]),
            (true, false) => format!("#{}", self.channel_name),
            (false, false) => format!("{} › #{}", self.guild_name, self.channel_name),
        }
    }
}

/// A Discord channel link → (server id, channel id). Takes the link Discord copies for a
/// channel ("discord.com/channels/<server>/<channel>", also from the PTB and Canary apps) and
/// Streamkit's chat overlay link ("streamkit.discord.com/overlay/chat/<server>/<channel>").
pub fn parse_discord_link(v: &str) -> Option<(String, String)> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|[/.])(?:discord(?:app)?\.com/channels|streamkit\.discord\.com/overlay/chat)/(\d{5,25})/(\d{5,25})(?:[/?#]|$)").unwrap());
    let c = RE.captures(v.trim())?;
    Some((c[1].to_string(), c[2].to_string()))
}

/// A Discord id (snowflake): digits only.
fn snowflake(v: &str) -> String {
    let v = v.trim();
    if !v.is_empty() && v.len() <= 25 && v.chars().all(|c| c.is_ascii_digit()) {
        v.into()
    } else {
        String::new()
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CustomSource {
    pub enabled: bool,
    pub url: String,
}

/// Overlay position and size in physical pixels, so the overlay comes back to the exact
/// same spot when monitors use different scaling.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Overlay {
    pub bounds: Option<Bounds>,
    pub visible: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hotkeys {
    pub reply: String,
    pub toggle_overlay: String,
    pub edit_mode: String,
    pub history: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Providers {
    pub seventv: bool,
    pub bttv: bool,
    pub ffz: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub client_id: String,
    /// The first-run setup was finished or skipped; it opens by itself only until then.
    pub setup_done: bool,
    pub general: General,
    pub twitch: Twitch,
    pub youtube: YouTube,
    pub kick: Kick,
    pub chzzk: Kick,
    pub soop: Kick,
    pub bilibili: Kick,
    pub discord: Discord,
    pub custom_source: CustomSource,
    pub theme: String,
    pub themes: Vec<Value>,
    pub overlay: Overlay,
    pub hotkeys: Hotkeys,
    pub providers: Providers,
}

impl Default for Settings {
    fn default() -> Self {
        sanitize(&Value::Null)
    }
}

/// How many own themes are kept.
pub const MAX_THEMES: usize = 50;

// ------------------------------------------------------------------ lenient readers

struct R<'a>(&'a Value);

impl<'a> R<'a> {
    fn get(&self, k: &str) -> R<'a> {
        R(self.0.get(k).unwrap_or(&Value::Null))
    }
    fn bool(&self, k: &str, d: bool) -> bool {
        self.0.get(k).and_then(Value::as_bool).unwrap_or(d)
    }
    fn num(&self, k: &str, min: f64, max: f64, d: f64) -> f64 {
        let v = self.0.get(k);
        let n = v.and_then(Value::as_f64).or_else(|| v.and_then(Value::as_str).and_then(|s| s.trim().parse().ok()));
        match n {
            Some(n) if n.is_finite() => n.clamp(min, max),
            _ => d,
        }
    }
    fn int(&self, k: &str, min: f64, max: f64, d: f64) -> u32 {
        self.num(k, min, max, d).round() as u32
    }
    fn str(&self, k: &str, d: &str, max: usize) -> String {
        match self.0.get(k).and_then(Value::as_str) {
            Some(s) => s.trim().chars().take(max).collect(),
            None => d.to_string(),
        }
    }
}

/// Normalise a channel name: strip "#", "@", URLs and whitespace.
pub fn normalize_channel(v: &str, host: &str) -> String {
    let mut c = v.trim().to_lowercase();
    // A link: the name is what follows "twitch.tv/" (or "twitch.tv/popout/").
    if let Some(at) = c.find(&format!("{host}/")) {
        let rest = &c[at + host.len() + 1..];
        let rest = rest.strip_prefix("popout/").unwrap_or(rest);
        let name: String = rest.chars().take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '-').collect();
        if !name.is_empty() {
            c = name;
        }
    }
    let c = c.trim_start_matches(['#', '@']).to_string();
    static OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9_-]{1,30}$").unwrap());
    if OK.is_match(&c) {
        c
    } else {
        String::new()
    }
}

fn read_only_source(k: &R, channel: String) -> Kick {
    Kick {
        channel,
        fade: k.bool("fade", true),
        fade_timeout: k.int("fadeTimeout", 1.0, 3600.0, 30.0),
        blacklist: parse_list(k.0.get("blacklist")),
        hide_badges: k.bool("hideBadges", false),
        events: k.bool("events", true),
    }
}

/// A CHZZK channel is a 32-character hex ID, as in "chzzk.naver.com/live/<id>".
pub fn normalize_chzzk(v: &str) -> String {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[^0-9a-f])([0-9a-f]{32})(?:[^0-9a-f]|$)").unwrap());
    ID.captures(&v.trim().to_lowercase()).map(|c| c[1].to_string()).unwrap_or_default()
}

/// A SOOP streamer ID, also from links like "play.sooplive.co.kr/<id>/<broadcast>" or the
/// old AfreecaTV addresses.
pub fn normalize_soop(v: &str) -> String {
    let lower = v.trim().to_lowercase();
    for host in ["sooplive.co.kr", "sooplive.com", "afreecatv.com"] {
        if lower.contains(&format!("{host}/")) {
            let c = normalize_channel(&lower, host);
            // "ch.sooplive.co.kr/station/<id>" is the old station link.
            if c == "station" {
                return normalize_channel(&lower.replacen("/station/", "/", 1), host);
            }
            return c;
        }
    }
    normalize_channel(&lower, "sooplive.co.kr")
}

/// A Bilibili live room number, also from "live.bilibili.com/<room>".
pub fn normalize_bilibili(v: &str) -> String {
    let v = v.trim();
    let rest = v.find("live.bilibili.com/").map(|at| &v[at + "live.bilibili.com/".len()..]).unwrap_or(v);
    let rest = rest.strip_prefix("h5/").unwrap_or(rest);
    let room: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let whole = room.len() == rest.len() || v.contains("bilibili.com/");
    if whole && !room.is_empty() && room.len() <= 12 && !room.trim_start_matches('0').is_empty() {
        room
    } else {
        String::new()
    }
}

/// "a, b c" or ["a","b"] → unique lower-case names.
pub fn parse_list(v: Option<&Value>) -> Vec<String> {
    let raw = match v {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let mut out: Vec<String> = vec![];
    for x in raw.split([' ', ',', ';', '\n', '\t']) {
        let x = x.trim().trim_start_matches('@').to_lowercase();
        if !x.is_empty() && !out.contains(&x) {
            out.push(x);
        }
    }
    out.truncate(500);
    out
}

pub fn sanitize_url(v: &str) -> String {
    match url::Url::parse(v.trim()) {
        Ok(u) if u.scheme() == "https" || u.scheme() == "http" => u.to_string(),
        _ => String::new(),
    }
}

fn bounds(v: &Value) -> Option<Bounds> {
    let g = |k: &str| v.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
    let (x, y, w, h) = (g("x")?, g("y")?, g("width")?, g("height")?);
    if !(150.0..=20_000.0).contains(&w) || !(80.0..=20_000.0).contains(&h) || x.abs() > 100_000.0 || y.abs() > 100_000.0 {
        return None;
    }
    Some(Bounds { x: x.round() as i32, y: y.round() as i32, width: w.round() as u32, height: h.round() as u32 })
}

/// Build settings from any JSON value, falling back to defaults field by field.
pub fn sanitize(input: &Value) -> Settings {
    let s = R(input);
    let g = s.get("general");
    let tw = s.get("twitch");
    let ev = tw.get("events");
    let yt = s.get("youtube");
    let k = s.get("kick");
    let cs = s.get("customSource");
    let ov = s.get("overlay");
    let hk = s.get("hotkeys");
    let p = s.get("providers");
    let lang = g.str("language", "en", 5);
    let language_chosen = g.bool("languageChosen", false);
    Settings {
        client_id: s.str("clientId", "", 64).chars().filter(char::is_ascii_alphanumeric).collect(),
        setup_done: s.bool("setupDone", false),
        general: General {
            language: if (lang != "de" || language_chosen) && crate::i18n::is_supported(&lang) { lang } else { "en".into() },
            language_chosen,
            show_timestamps: g.bool("showTimestamps", false),
            show_waiting_message: g.bool("showWaitingMessage", true),
            max_messages: g.int("maxMessages", 5.0, 300.0, 60.0),
            opacity: g.num("opacity", 0.2, 1.0, 1.0),
            hide_from_capture: g.bool("hideFromCapture", true),
            restore_focus: g.bool("restoreFocus", true),
            highlight_mentions: g.bool("highlightMentions", true),
            launch_at_startup: g.bool("launchAtStartup", false),
            open_settings_on_start: g.bool("openSettingsOnStart", true),
            show_platform_icons: g.bool("showPlatformIcons", true),
            show_viewer_count: g.bool("showViewerCount", false),
        },
        twitch: Twitch {
            channel: normalize_channel(&tw.str("channel", "", 200), "twitch.tv"),
            fade: tw.bool("fade", true),
            fade_timeout: tw.int("fadeTimeout", 1.0, 3600.0, 30.0),
            show_bots: tw.bool("showBots", true),
            hide_commands: tw.bool("hideCommands", false),
            hide_badges: tw.bool("hideBadges", false),
            blacklist: parse_list(tw.0.get("blacklist")),
            events: TwitchEvents {
                subscriptions: ev.bool("subscriptions", true),
                raids: ev.bool("raids", true),
                announcements: ev.bool("announcements", true),
                other: ev.bool("other", true),
            },
            redemptions: tw.bool("redemptions", true),
            automod: tw.bool("automod", true),
        },
        youtube: YouTube {
            source: yt.str("source", "", 300),
            fade: yt.bool("fade", true),
            fade_timeout: yt.int("fadeTimeout", 1.0, 3600.0, 30.0),
            blacklist: parse_list(yt.0.get("blacklist")),
            hide_badges: yt.bool("hideBadges", false),
            events: yt.bool("events", true),
        },
        kick: read_only_source(&k, normalize_channel(&k.str("channel", "", 200), "kick.com")),
        chzzk: read_only_source(&s.get("chzzk"), normalize_chzzk(&s.get("chzzk").str("channel", "", 300))),
        soop: read_only_source(&s.get("soop"), normalize_soop(&s.get("soop").str("channel", "", 300))),
        bilibili: read_only_source(&s.get("bilibili"), normalize_bilibili(&s.get("bilibili").str("channel", "", 300))),
        discord: {
            let d = s.get("discord");
            let raw = d.str("channel", "", 300);
            let (guild, channel) = match parse_discord_link(&raw) {
                Some(ids) => ids,
                // A channel id from the bot's channel list comes with its server; alone it is of no use.
                None => match (snowflake(&d.str("guild", "", 30)), snowflake(&raw)) {
                    (g, c) if !g.is_empty() && !c.is_empty() => (g, c),
                    _ => (String::new(), String::new()),
                },
            };
            let named = |k: &str| if channel.is_empty() { String::new() } else { d.str(k, "", 100) };
            Discord { guild_name: named("guildName"), channel_name: named("channelName"), base: read_only_source(&d, channel), guild }
        },
        custom_source: CustomSource { enabled: cs.bool("enabled", false), url: sanitize_url(&cs.str("url", "", 2000)) },
        theme: Some(s.str("theme", "default", 80)).filter(|t| !t.is_empty()).unwrap_or_else(|| "default".into()),
        themes: input
            .get("themes")
            .and_then(Value::as_array)
            .map(|a| a.iter().take(MAX_THEMES).map(themes::sanitize_theme).collect())
            .unwrap_or_default(),
        overlay: Overlay { bounds: bounds(ov.get("bounds").0), visible: ov.bool("visible", true) },
        hotkeys: Hotkeys {
            reply: hk.str("reply", "Control+Shift+Enter", 60),
            toggle_overlay: hk.str("toggleOverlay", "Control+Shift+O", 60),
            edit_mode: hk.str("editMode", "Control+Shift+L", 60),
            history: hk.str("history", "Control+Shift+H", 60),
        },
        providers: Providers { seventv: p.bool("seventv", true), bttv: p.bool("bttv", true), ffz: p.bool("ffz", true) },
    }
}

/// Merge plain objects recursively; arrays and scalars in `patch` replace the old value.
pub fn deep_merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                match b.get_mut(k) {
                    Some(existing) if existing.is_object() && v.is_object() => deep_merge(existing, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

impl Settings {
    /// The settings of a read-only channel source (all but Twitch and YouTube).
    pub fn read_only(&self, p: crate::model::Platform) -> Option<&Kick> {
        use crate::model::Platform as P;
        match p {
            P::Kick => Some(&self.kick),
            P::Chzzk => Some(&self.chzzk),
            P::Soop => Some(&self.soop),
            P::Bilibili => Some(&self.bilibili),
            P::Discord => Some(&self.discord.base),
            P::Twitch | P::Youtube => None,
        }
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }

    /// Apply a partial JSON patch from the UI.
    pub fn patched(&self, patch: &Value) -> Settings {
        let mut v = self.to_value();
        deep_merge(&mut v, patch);
        // Picking a language in the setup or the settings is the user's own choice.
        if patch.get("general").and_then(|g| g.get("language")).is_some() {
            v["general"]["languageChosen"] = json!(true);
        }
        sanitize(&v)
    }
}

pub struct SettingsFile {
    pub path: PathBuf,
}

impl SettingsFile {
    pub fn load(&self) -> Settings {
        let Ok(text) = std::fs::read_to_string(&self.path) else { return sanitize(&Value::Null) };
        match serde_json::from_str::<Value>(&text) {
            Ok(v) if v.is_object() => sanitize(&v),
            _ => {
                // Unreadable (edited by hand, disk problem): start from the defaults, but keep
                // the file, because the next save would overwrite it for good.
                let keep = self.path.with_extension("broken.json");
                match std::fs::copy(&self.path, &keep) {
                    Ok(_) => log::error!("settings.json could not be read, starting with defaults; the old file is kept as {}", keep.display()),
                    Err(e) => log::error!("settings.json could not be read, starting with defaults ({e})"),
                }
                sanitize(&Value::Null)
            }
        }
    }

    pub fn save(&self, s: &Settings) {
        let tmp = self.path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(s).unwrap_or_default();
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&tmp, data).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        } else {
            log::error!("settings could not be saved");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let s = Settings::default();
        assert_eq!(s.general.language, "en");
        assert_eq!(s.twitch.fade_timeout, 30);
        assert_eq!(s.hotkeys.reply, "Control+Shift+Enter");
        assert_eq!(s.hotkeys.history, "Control+Shift+H");
        assert!(!s.setup_done);
    }

    #[test]
    fn setup_done_is_remembered() {
        let s = Settings::default().patched(&json!({ "setupDone": true }));
        assert!(s.setup_done);
        let text = serde_json::to_string_pretty(&s).unwrap();
        assert!(text.contains("\"setupDone\": true"));
        assert!(sanitize(&serde_json::from_str::<Value>(&text).unwrap()).setup_done);
        // Settings from before the setup existed: not done yet, so it shows once.
        assert!(!sanitize(&json!({ "twitch": { "channel": "foo" } })).setup_done);
    }

    #[test]
    fn clamps_and_rejects() {
        let s = sanitize(&json!({ "general": { "opacity": 5, "maxMessages": "x", "language": "fr" }, "twitch": { "fadeTimeout": 9999, "channel": "https://www.twitch.tv/SnakeTech" }, "overlay": { "bounds": { "x": 1, "y": 2, "width": 10, "height": 10 } } }));
        assert_eq!(s.general.opacity, 1.0);
        assert_eq!(s.general.max_messages, 60);
        assert_eq!(s.general.language, "en");
        assert_eq!(s.twitch.fade_timeout, 3600);
        assert_eq!(s.twitch.channel, "snaketech");
        assert_eq!(s.overlay.bounds, None);
    }

    #[test]
    fn helpers() {
        assert_eq!(normalize_channel("#Foo_Bar", "twitch.tv"), "foo_bar");
        assert_eq!(normalize_channel("kick.com/some-one", "kick.com"), "some-one");
        assert_eq!(normalize_channel("bad name!", "twitch.tv"), "");
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(normalize_chzzk(&format!("https://chzzk.naver.com/live/{}", id.to_uppercase())), id);
        assert_eq!(normalize_chzzk(id), id);
        assert_eq!(normalize_chzzk("snaketech"), "");
        assert_eq!(normalize_soop("https://play.sooplive.co.kr/Phonics1/281234567"), "phonics1");
        assert_eq!(normalize_soop("ch.sooplive.co.kr/phonics1"), "phonics1");
        assert_eq!(normalize_soop("https://bj.afreecatv.com/phonics1"), "phonics1");
        assert_eq!(normalize_soop("phonics1"), "phonics1");
        assert_eq!(normalize_bilibili("https://live.bilibili.com/5440?spm_id_from=333"), "5440");
        assert_eq!(normalize_bilibili("live.bilibili.com/h5/21452505"), "21452505");
        assert_eq!(normalize_bilibili(" 1 "), "1");
        assert_eq!(normalize_bilibili("12ab"), "");
        assert_eq!(normalize_bilibili("0"), "");
        let ids = |g: &str, c: &str| Some((g.to_string(), c.to_string()));
        assert_eq!(parse_discord_link("https://discord.com/channels/123456/789012"), ids("123456", "789012"));
        assert_eq!(parse_discord_link(" https://ptb.discord.com/channels/123456/789012/1111111 "), ids("123456", "789012"));
        assert_eq!(parse_discord_link("https://streamkit.discord.com/overlay/chat/123456/789012?icon=true"), ids("123456", "789012"));
        assert_eq!(parse_discord_link("https://discord.com/channels/@me/789012"), None);
        assert_eq!(parse_discord_link("https://evil.example/discord.com/channels/123456/789012x"), None);
        let s = sanitize(&json!({ "discord": { "channel": "https://discord.com/channels/123456/789012" } }));
        assert_eq!((s.discord.guild.as_str(), s.discord.base.channel.as_str()), ("123456", "789012"));
        let s = sanitize(&json!({ "discord": { "channel": "789012", "guild": "123456", "channelName": "general" } }));
        assert_eq!((s.discord.guild.as_str(), s.discord.base.channel.as_str(), s.discord.channel_name.as_str()), ("123456", "789012", "general"));
        let s = sanitize(&json!({ "discord": { "channel": "789012", "guild": "" } }));
        assert!(s.discord.base.channel.is_empty() && s.discord.guild.is_empty());
        let s = sanitize(&json!({ "discord": { "channel": "nonsense", "guild": "1" } }));
        assert!(s.discord.base.channel.is_empty() && s.discord.guild.is_empty());
        assert_eq!(normalize_channel("https://www.twitch.tv/popout/Foo/chat?popout=", "twitch.tv"), "foo");
        assert_eq!(normalize_channel("twitch.tv/", "twitch.tv"), "");
        assert_eq!(normalize_channel(" @SnakeTech ", "twitch.tv"), "snaketech");
        assert_eq!(parse_list(Some(&json!("Nightbot, @Foo  foo;bar"))), vec!["nightbot", "foo", "bar"]);
        assert_eq!(sanitize_url("javascript:alert(1)"), "");
        assert_eq!(sanitize_url("https://example.com/x"), "https://example.com/x");
    }

    #[test]
    fn patch_round_trip() {
        let s = Settings::default();
        let p = s.patched(&json!({ "twitch": { "events": { "raids": false } }, "general": { "language": "de" } }));
        assert!(!p.twitch.events.raids);
        assert!(p.twitch.events.subscriptions);
        assert_eq!(p.general.language, "de");
        assert!(p.general.language_chosen);
        assert_eq!(sanitize(&p.to_value()), p);
    }

    #[test]
    fn german_saved_as_the_old_default_becomes_english() {
        // Written by older versions, which defaulted to German without asking.
        assert_eq!(sanitize(&json!({ "general": { "language": "de" } })).general.language, "en");
        // Picked by the user: stays German, also after saving and loading.
        let s = sanitize(&json!({ "general": { "language": "de", "languageChosen": true } }));
        assert_eq!(s.general.language, "de");
        assert_eq!(sanitize(&s.to_value()).general.language, "de");
    }

    #[test]
    fn keeps_every_app_language() {
        for l in ["zh-CN", "ja", "ko"] {
            let s = Settings::default().patched(&json!({ "general": { "language": l } }));
            assert_eq!(s.general.language, l);
            assert_eq!(sanitize(&s.to_value()).general.language, l);
        }
        assert_eq!(sanitize(&json!({ "general": { "language": "zh", "languageChosen": true } })).general.language, "en");
    }

    #[test]
    fn broken_settings_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("ic-settings-{}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let f = SettingsFile { path: dir.join("settings.json") };
        assert_eq!(f.load(), Settings::default(), "no file yet");
        let s = Settings::default().patched(&json!({ "twitch": { "channel": "foo" } }));
        f.save(&s);
        assert_eq!(f.load(), s);
        assert!(!dir.join("settings.broken.json").exists());
        std::fs::write(&f.path, "{ \"twitch\": { \"channel\": \"foo\" ").unwrap();
        assert_eq!(f.load(), Settings::default());
        assert!(std::fs::read_to_string(dir.join("settings.broken.json")).unwrap().contains("foo"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn overlay_position_survives_save_and_load() {
        let b = Bounds { x: -1920, y: 40, width: 420, height: 600 };
        let s = Settings::default().patched(&json!({ "overlay": { "bounds": b } }));
        assert_eq!(s.overlay.bounds, Some(b));
        // What is written to disk must read back the same.
        let text = serde_json::to_string_pretty(&s).unwrap();
        let back = sanitize(&serde_json::from_str::<Value>(&text).unwrap());
        assert_eq!(back.overlay.bounds, Some(b));
        // Other overlay changes keep the position.
        assert_eq!(back.patched(&json!({ "overlay": { "visible": false } })).overlay.bounds, Some(b));
        assert_eq!(sanitize(&json!({ "overlay": { "bounds": { "x": 0, "y": 0, "width": 99999, "height": 300 } } })).overlay.bounds, None);
    }
}
