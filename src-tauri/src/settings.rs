//! Settings: typed structs read leniently from (possibly partial, old or broken) JSON, plus
//! the settings file on disk. The UI sends partial JSON patches that are deep-merged.
//!
//! Reading never fails: `lenient` first replaces every value whose JSON kind differs from the
//! default's, and the number and list types below read anything, so one bad field falls back
//! to its default without taking the others with it.

use crate::i18n::Lang;
use crate::model::Platform;
use crate::themes::{self, Theme};
use crate::text::re;
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use smart_default::SmartDefault;
use std::path::PathBuf;
use std::sync::LazyLock;
use ts_rs::TS;

/// A whole number clamped to `MIN..=MAX`; anything unreadable is `DEF`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(as = "u32")]
#[serde(transparent)]
pub struct Int<const MIN: u32, const MAX: u32, const DEF: u32>(pub u32);

impl<const MIN: u32, const MAX: u32, const DEF: u32> Default for Int<MIN, MAX, DEF> {
    fn default() -> Self {
        Int(DEF)
    }
}

impl<'de, const MIN: u32, const MAX: u32, const DEF: u32> Deserialize<'de> for Int<MIN, MAX, DEF> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let n = number(&Value::deserialize(d)?).map_or(DEF, |n| n.round().clamp(f64::from(MIN), f64::from(MAX)) as u32);
        Ok(Int(n))
    }
}

/// Seconds before a message fades out.
pub type FadeSecs = Int<1, 3600, 30>;

/// The overlay's opacity, 0.2 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, SmartDefault, TS)]
#[ts(as = "f64")]
#[serde(transparent)]
pub struct Opacity(#[default(1.0)] pub f64);

impl<'de> Deserialize<'de> for Opacity {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Opacity(number(&Value::deserialize(d)?).map_or(1.0, |n| n.clamp(0.2, 1.0))))
    }
}

/// A number, also from a string ("30"), as number inputs may send it.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n: &f64| n.is_finite())
}

/// Unique lower-case user names, from a list or from "a, b c" as typed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[ts(as = "Vec<String>")]
#[serde(transparent)]
pub struct Names(pub Vec<String>);

impl Names {
    pub fn has(&self, name: &str) -> bool {
        !name.is_empty() && self.0.iter().any(|n| n == name)
    }
}

impl<'de> Deserialize<'de> for Names {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Names(parse_list(&Value::deserialize(d)?)))
    }
}

/// `"a, b c"` or `["a","b"]` → unique lower-case names.
pub fn parse_list(v: &Value) -> Vec<String> {
    let raw = match v {
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","),
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    let mut out: Vec<String> = vec![];
    for x in raw.split([' ', ',', ';', '\n', '\t']).map(|x| x.trim().trim_start_matches('@').to_lowercase()) {
        if !x.is_empty() && !out.contains(&x) {
            out.push(x);
        }
    }
    out.truncate(500);
    out
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct General {
    pub language: Lang,
    /// Set once the user picks a language themselves. Older versions saved German as the
    /// default without asking, so a "de" without this flag is read as English.
    pub language_chosen: bool,
    pub show_timestamps: bool,
    #[default(true)]
    pub show_waiting_message: bool,
    pub max_messages: Int<5, 300, 60>,
    pub opacity: Opacity,
    #[default(true)]
    pub hide_from_capture: bool,
    #[default(true)]
    pub restore_focus: bool,
    #[default(true)]
    pub highlight_mentions: bool,
    pub launch_at_startup: bool,
    /// Open the settings window every time the app starts.
    #[default(true)]
    pub open_settings_on_start: bool,
    #[default(true)]
    pub show_platform_icons: bool,
    /// Show how many people watch each live channel (off by default).
    pub show_viewer_count: bool,
    /// Fade messages out after `fade_timeout` seconds (every platform; per platform before 0.9).
    #[default(true)]
    pub fade: bool,
    pub fade_timeout: FadeSecs,
    /// Leave out the badges in front of names (every platform; per platform before 0.9).
    pub hide_badges: bool,
    /// A soft sound when someone mentions you or AutoMod holds a message back (off by default).
    pub sound_alerts: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default)]
pub struct TwitchEvents {
    #[default(true)]
    pub subscriptions: bool,
    #[default(true)]
    pub raids: bool,
    #[default(true)]
    pub announcements: bool,
    #[default(true)]
    pub other: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Twitch {
    pub channel: String,
    #[default(true)]
    pub show_bots: bool,
    pub hide_commands: bool,
    pub blacklist: Names,
    pub events: TwitchEvents,
    #[default(true)]
    pub redemptions: bool,
    /// Show messages AutoMod holds back (broadcaster and moderators) with allow / deny.
    #[default(true)]
    pub automod: bool,
}

/// Settings of every source but Twitch. YouTube's `channel` is a channel or video link.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    pub channel: String,
    pub blacklist: Names,
    /// Subs, raids, donations and the like.
    #[default(true)]
    pub events: bool,
}

/// Discord: the channel picked in the settings (by id), with the names to show for it. The
/// bot's token is not kept here but encrypted in its own file (see `platforms::discord`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Discord {
    #[serde(flatten)]
    pub base: Source,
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

    /// Ids from a pasted channel link, or the picked channel with its server; else nothing.
    fn normalized(mut self) -> Self {
        let ids = parse_discord_link(&self.base.channel).or_else(|| Some((snowflake(&self.guild)?, snowflake(&self.base.channel)?)));
        let Some((guild, channel)) = ids else { return Discord { base: Source { channel: String::new(), ..self.base }, ..Discord::default() } };
        self.guild = guild;
        self.base.channel = channel;
        self
    }
}

/// A Discord channel link → (server id, channel id). Takes the link Discord copies for a
/// channel ("discord.com/channels/<server>/<channel>", also from the PTB and Canary apps) and
/// Streamkit's chat overlay link ("streamkit.discord.com/overlay/chat/<server>/<channel>").
pub fn parse_discord_link(v: &str) -> Option<(String, String)> {
    static RE: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|[/.])(?:discord(?:app)?\.com/channels|streamkit\.discord\.com/overlay/chat)/(\d{5,25})/(\d{5,25})(?:[/?#]|$)"));
    let c = RE.captures(v.trim())?;
    Some((c.get(1)?.as_str().into(), c.get(2)?.as_str().into()))
}

/// A Discord id (snowflake): digits only.
fn snowflake(v: &str) -> Option<String> {
    let v = v.trim();
    (!v.is_empty() && v.len() <= 25 && v.chars().all(|c| c.is_ascii_digit())).then(|| v.into())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
#[serde(default)]
pub struct CustomSource {
    pub enabled: bool,
    pub url: String,
}

/// Overlay position and size in physical pixels, so the overlay comes back to the exact
/// same spot when monitors use different scaling.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Bounds {
    /// Sizes and positions no monitor setup has are dropped (the overlay then starts in its
    /// default place).
    fn plausible(self) -> Option<Self> {
        let ok = (150..=20_000).contains(&self.width) && (80..=20_000).contains(&self.height) && self.x.abs() <= 100_000 && self.y.abs() <= 100_000;
        ok.then_some(self)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default)]
pub struct Overlay {
    #[serde(deserialize_with = "or_none")]
    pub bounds: Option<Bounds>,
    #[default(true)]
    pub visible: bool,
}

fn or_none<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Hotkeys {
    /// One hand on the left side of the keyboard, the other stays on the mouse.
    #[default("Control+Shift+Space")]
    pub reply: String,
    /// (Ctrl+Shift+O, the default before 0.9, is the bookmark manager in Chrome and Edge.)
    #[default("Control+Shift+F8")]
    pub toggle_overlay: String,
    #[default("Control+Shift+L")]
    pub edit_mode: String,
    #[default("Control+Shift+H")]
    pub history: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default)]
pub struct Providers {
    #[default(true)]
    pub seventv: bool,
    #[default(true)]
    pub bttv: bool,
    #[default(true)]
    pub ffz: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, SmartDefault, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub client_id: String,
    /// The first-run setup was finished or skipped; it opens by itself only until then.
    pub setup_done: bool,
    pub general: General,
    pub twitch: Twitch,
    pub youtube: Source,
    pub kick: Source,
    pub chzzk: Source,
    pub soop: Source,
    pub bilibili: Source,
    pub discord: Discord,
    pub custom_source: CustomSource,
    #[default("default")]
    pub theme: String,
    #[serde(deserialize_with = "themes::deserialize_list")]
    pub themes: Vec<Theme>,
    pub overlay: Overlay,
    pub hotkeys: Hotkeys,
    pub providers: Providers,
    /// Emotes (by name) and emoji (by character) on the first tab of the reply box's picker,
    /// in the order they were added.
    #[serde(deserialize_with = "favorites")]
    pub favorite_emotes: Vec<String>,
}

/// The most favorites kept, and the longest name (emote names are short; this only stops junk).
const MAX_FAVORITES: usize = 200;
const MAX_FAVORITE_LEN: usize = 100;

/// A name the favorites can hold (trimmed already).
fn favorite_fits(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_FAVORITE_LEN
}

/// `list` with `name` added last (the oldest making room when it is full) or taken out.
/// `None` for a name the favorites cannot hold: it changes nothing, and costs no old favorite.
pub fn toggled_favorite(list: &[String], name: &str, on: bool) -> Option<Vec<String>> {
    let name = name.trim();
    if !favorite_fits(name) {
        return None;
    }
    let mut out: Vec<String> = list.iter().filter(|n| *n != name).cloned().collect();
    if on {
        out.push(name.into());
        let over = out.len().saturating_sub(MAX_FAVORITES);
        out.drain(..over);
    }
    Some(out)
}

/// Unique non-empty names from a list; anything else is left out. Emote names are
/// case-sensitive ("Kappa" is not "kappa"), so unlike `Names` they are kept as they are.
/// Too many: the newest (last) stay, as when the reply box adds one.
fn favorites<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let v = Value::deserialize(d)?;
    let mut out: Vec<String> = vec![];
    for name in v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim) {
        if favorite_fits(name) && !out.iter().any(|n| n == name) {
            out.push(name.into());
        }
    }
    let over = out.len().saturating_sub(MAX_FAVORITES);
    out.drain(..over);
    Ok(out)
}

/// Normalise a channel name: strip "#", "@", URLs and whitespace.
pub fn normalize_channel(v: &str, host: &str) -> String {
    static OK: LazyLock<Regex> = LazyLock::new(|| re(r"^[a-z0-9_-]{1,30}$"));
    let c = v.trim().to_lowercase();
    // A link: the name is what follows "twitch.tv/" (or "twitch.tv/popout/").
    let linked = c.split_once(&format!("{host}/")).map(|(_, rest)| {
        let rest = rest.strip_prefix("popout/").unwrap_or(rest);
        rest.chars().take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '-').collect::<String>()
    });
    let c = linked.filter(|n| !n.is_empty()).unwrap_or(c);
    let c = c.trim_start_matches(['#', '@']);
    if OK.is_match(c) { c.into() } else { String::new() }
}

/// A CHZZK channel is a 32-character hex ID, as in "chzzk.naver.com/live/<id>".
pub fn normalize_chzzk(v: &str) -> String {
    static ID: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|[^0-9a-f])([0-9a-f]{32})(?:[^0-9a-f]|$)"));
    ID.captures(&v.trim().to_lowercase()).and_then(|c| Some(c.get(1)?.as_str().to_string())).unwrap_or_default()
}

/// A SOOP streamer ID, also from links like "play.sooplive.co.kr/<id>/<broadcast>" or the
/// old AfreecaTV addresses.
pub fn normalize_soop(v: &str) -> String {
    let lower = v.trim().to_lowercase();
    let host = ["sooplive.co.kr", "sooplive.com", "afreecatv.com"].into_iter().find(|h| lower.contains(&format!("{h}/"))).unwrap_or("sooplive.co.kr");
    // "ch.sooplive.co.kr/station/<id>" is the old station link.
    normalize_channel(&lower.replacen("/station/", "/", 1), host)
}

/// A Bilibili live room number, also from "live.bilibili.com/<room>".
pub fn normalize_bilibili(v: &str) -> String {
    let v = v.trim();
    let rest = v.split_once("live.bilibili.com/").map_or(v, |(_, r)| r);
    let rest = rest.strip_prefix("h5/").unwrap_or(rest);
    let room: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let whole = room.len() == rest.len() || v.contains("bilibili.com/");
    let ok = whole && room.len() <= 12 && !room.trim_start_matches('0').is_empty();
    if ok { room } else { String::new() }
}

pub fn sanitize_url(v: &str) -> String {
    url::Url::parse(v.trim()).ok().filter(|u| matches!(u.scheme(), "https" | "http")).map(String::from).unwrap_or_default()
}

/// Keep what `input` has where its JSON kind fits the default's; numbers, lists and
/// unknown shapes are left to the field types, which read them leniently.
fn repair(input: &Value, default: &Value) -> Value {
    match (input, default) {
        (Value::Object(i), Value::Object(d)) => {
            let mut out = i.clone();
            for (k, dv) in d {
                out.insert(k.clone(), i.get(k).map_or_else(|| dv.clone(), |iv| repair(iv, dv)));
            }
            Value::Object(out)
        }
        (i, Value::Bool(_)) if !i.is_boolean() => default.clone(),
        (i, Value::String(_)) if !i.is_string() => default.clone(),
        (_, Value::Object(_)) => default.clone(),
        _ => input.clone(),
    }
}

/// Read `T` from any JSON value, falling back to the default field by field.
pub fn lenient<T: Default + Serialize + DeserializeOwned>(input: &Value) -> T {
    let default = serde_json::to_value(T::default()).unwrap_or(Value::Null);
    serde_json::from_value(repair(input, &default)).unwrap_or_else(|e| {
        log::warn!("settings: {e}");
        T::default()
    })
}

/// Build settings from any JSON value, falling back to defaults field by field.
pub fn sanitize(input: &Value) -> Settings {
    let mut input = input.clone();
    // Fading and badges were set per platform before 0.9. The first platform that is in use
    // decides for all (Twitch first); every platform was saved with its values, also unused ones.
    if let Some(obj) = input.as_object_mut() {
        let in_use = |p: &Value| ["channel", "source"].iter().any(|k| p.get(k).and_then(Value::as_str).is_some_and(|c| !c.trim().is_empty()));
        let from = ["twitch", "youtube", "kick", "chzzk", "soop", "bilibili", "discord"]
            .iter()
            .filter_map(|k| obj.get(*k))
            .find(|p| in_use(p))
            .or_else(|| obj.get("twitch"))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(general) = obj.entry("general").or_insert_with(|| json!({})).as_object_mut() {
            for key in ["fade", "fadeTimeout", "hideBadges"] {
                if let Some(old) = from.get(key).filter(|_| !general.contains_key(key)) {
                    general.insert(key.into(), old.clone());
                }
            }
        }
    }
    // YouTube's channel was saved as "source" before 0.8.
    if let Some(yt) = input.get_mut("youtube").and_then(Value::as_object_mut) {
        if let Some(old) = yt.remove("source") {
            yt.entry("channel").or_insert(old);
        }
    }
    let mut s: Settings = lenient(&input);
    s.client_id = s.client_id.chars().filter(char::is_ascii_alphanumeric).take(64).collect();
    if s.general.language == Lang::De && !s.general.language_chosen {
        s.general.language = Lang::En;
    }
    s.twitch.channel = normalize_channel(&s.twitch.channel, "twitch.tv");
    s.youtube.channel = s.youtube.channel.chars().take(300).collect();
    s.kick.channel = normalize_channel(&s.kick.channel, "kick.com");
    s.chzzk.channel = normalize_chzzk(&s.chzzk.channel);
    s.soop.channel = normalize_soop(&s.soop.channel);
    s.bilibili.channel = normalize_bilibili(&s.bilibili.channel);
    s.discord = s.discord.normalized();
    s.custom_source.url = sanitize_url(&s.custom_source.url);
    s.overlay.bounds = s.overlay.bounds.and_then(Bounds::plausible);
    if s.theme.trim().is_empty() {
        s.theme = "default".into();
    }
    s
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

/// The Twitch client ID release builds ship with (`IMMERSIVE_CHAT_TWITCH_CLIENT_ID` at build
/// time), so logging in is one click. The device code flow has no client secret: a public
/// client ID is meant to be shipped in desktop apps. Builds without it ask for one.
pub const BUILT_IN_CLIENT_ID: Option<&str> = option_env!("IMMERSIVE_CHAT_TWITCH_CLIENT_ID");

/// This build has a client ID of its own (see [`BUILT_IN_CLIENT_ID`]).
pub fn has_built_in_client_id() -> bool {
    BUILT_IN_CLIENT_ID.is_some_and(|c| !c.trim().is_empty())
}

impl Settings {
    /// The client ID to log in with: the one typed in the settings, else the built-in one.
    pub fn twitch_client_id(&self) -> String {
        if self.client_id.is_empty() { BUILT_IN_CLIENT_ID.unwrap_or_default().trim().to_string() } else { self.client_id.clone() }
    }

    /// The settings of every source but Twitch.
    pub fn source(&self, p: Platform) -> Option<&Source> {
        match p {
            Platform::Twitch => None,
            Platform::Youtube => Some(&self.youtube),
            Platform::Kick => Some(&self.kick),
            Platform::Chzzk => Some(&self.chzzk),
            Platform::Soop => Some(&self.soop),
            Platform::Bilibili => Some(&self.bilibili),
            Platform::Discord => Some(&self.discord.base),
        }
    }

    /// The channel set for a source (empty = off).
    pub fn channel(&self, p: Platform) -> &str {
        self.source(p).map_or(&self.twitch.channel, |s| &s.channel)
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }

    /// Apply a partial JSON patch from the UI.
    #[must_use]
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
        let Ok(text) = std::fs::read_to_string(&self.path) else { return Settings::default() };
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
                Settings::default()
            }
        }
    }

    pub fn save(&self, s: &Settings) {
        let tmp = self.path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(s).unwrap_or_default();
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, &self.path)) {
            log::error!("settings could not be saved: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A settings file written by 0.7.0 reads back the same (only youtube.source is now channel;
    /// the expected file was checked against what 0.7.0 itself made of it).
    #[test]
    fn reads_0_7_0_files() {
        let old: Value = serde_json::from_str(include_str!("../testdata/settings-0.7.0.json")).unwrap();
        let want: Value = serde_json::from_str(include_str!("../testdata/settings-0.7.0-sanitized.json")).unwrap();
        assert_eq!(sanitize(&old).to_value(), want);
    }

    #[test]
    fn defaults() {
        let s = Settings::default();
        assert_eq!(s.general.language, Lang::En);
        assert_eq!(s.general.fade_timeout.0, 30);
        assert!(s.general.fade && !s.general.hide_badges && !s.general.sound_alerts);
        assert_eq!(s.hotkeys.reply, "Control+Shift+Space");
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
        let s = sanitize(&json!({ "general": { "opacity": 5, "maxMessages": "x", "language": "fr", "fadeTimeout": 9999 }, "twitch": { "channel": "https://www.twitch.tv/SnakeTech" },"overlay": { "bounds": { "x": 1, "y": 2, "width": 10, "height": 10 } } }));
        assert!((s.general.opacity.0 - 1.0).abs() < f64::EPSILON);
        assert_eq!(s.general.max_messages.0, 60);
        assert_eq!(s.general.language, Lang::En);
        assert_eq!(s.general.fade_timeout.0, 3600);
        assert_eq!(s.twitch.channel, "snaketech");
        assert_eq!(s.overlay.bounds, None);
    }

    #[test]
    fn per_platform_fading_becomes_global() {
        let s = sanitize(&json!({ "twitch": { "fade": false, "fadeTimeout": 90, "hideBadges": true }, "kick": { "fade": true } }));
        assert!(!s.general.fade && s.general.hide_badges);
        assert_eq!(s.general.fade_timeout.0, 90);
        // Once saved globally, the old Twitch values no longer win.
        let s = sanitize(&json!({ "general": { "fade": true }, "twitch": { "fade": false } }));
        assert!(s.general.fade);
        assert!(!s.to_value()["twitch"].as_object().unwrap().contains_key("fade"));
        // A YouTube-only streamer keeps YouTube's choice, not the untouched Twitch defaults.
        let s = sanitize(&json!({
            "twitch": { "channel": "", "fade": true, "fadeTimeout": 30, "hideBadges": false },
            "youtube": { "channel": "@me", "fade": false, "fadeTimeout": 45, "hideBadges": true },
        }));
        assert!(!s.general.fade && s.general.hide_badges);
        assert_eq!(s.general.fade_timeout.0, 45);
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
        assert_eq!(parse_list(&json!("Nightbot, @Foo  foo;bar")), vec!["nightbot", "foo", "bar"]);
        assert_eq!(sanitize_url("javascript:alert(1)"), "");
        assert_eq!(sanitize_url("https://example.com/x"), "https://example.com/x");
    }

    #[test]
    fn favorite_emotes_are_read_leniently() {
        let s = sanitize(&json!({ "favoriteEmotes": ["Kappa", " kappa ", 5, "", "Kappa", "😀", "x".repeat(101)] }));
        assert_eq!(s.favorite_emotes, vec!["Kappa", "kappa", "😀"]);
        // Not a list: no favorites, and nothing else is lost.
        let s = sanitize(&json!({ "favoriteEmotes": "Kappa", "twitch": { "channel": "foo" } }));
        assert_eq!(s.favorite_emotes, Vec::<String>::new());
        assert_eq!(s.twitch.channel, "foo");
        let many: Vec<String> = (0..MAX_FAVORITES + 5).map(|i| format!("e{i}")).collect();
        let kept = sanitize(&json!({ "favoriteEmotes": many })).favorite_emotes;
        assert_eq!(kept.len(), MAX_FAVORITES);
        assert_eq!((kept[0].as_str(), kept[MAX_FAVORITES - 1].as_str()), ("e5", "e204"), "the newest stay");
    }

    #[test]
    fn toggling_favorites() {
        let list = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
        let start = list(&["Kappa", "😀"]);
        assert_eq!(toggled_favorite(&start, " LUL ", true), Some(list(&["Kappa", "😀", "LUL"])));
        // Again: it moves to the end, once.
        assert_eq!(toggled_favorite(&start, "Kappa", true), Some(list(&["😀", "Kappa"])));
        assert_eq!(toggled_favorite(&start, "Kappa", false), Some(list(&["😀"])));
        assert_eq!(toggled_favorite(&start, "LUL", false), Some(start.clone()));
        assert_eq!(toggled_favorite(&start, "  ", true), None);
        // Full: the oldest makes room, but never for a name that cannot be kept.
        let full: Vec<String> = (0..MAX_FAVORITES).map(|i| format!("e{i}")).collect();
        let added = toggled_favorite(&full, "new", true).unwrap();
        assert_eq!((added.len(), added[0].as_str(), added[MAX_FAVORITES - 1].as_str()), (MAX_FAVORITES, "e1", "new"));
        assert_eq!(toggled_favorite(&full, &"x".repeat(MAX_FAVORITE_LEN + 1), true), None);
    }

    #[test]
    fn patch_round_trip() {
        let s = Settings::default();
        let p = s.patched(&json!({ "twitch": { "events": { "raids": false } }, "general": { "language": "de" } }));
        assert!(!p.twitch.events.raids);
        assert!(p.twitch.events.subscriptions);
        assert_eq!(p.general.language, Lang::De);
        assert!(p.general.language_chosen);
        assert_eq!(sanitize(&p.to_value()), p);
    }

    #[test]
    fn german_saved_as_the_old_default_becomes_english() {
        // Written by older versions, which defaulted to German without asking.
        assert_eq!(sanitize(&json!({ "general": { "language": "de" } })).general.language, Lang::En);
        // Picked by the user: stays German, also after saving and loading.
        let s = sanitize(&json!({ "general": { "language": "de", "languageChosen": true } }));
        assert_eq!(s.general.language, Lang::De);
        assert_eq!(sanitize(&s.to_value()).general.language, Lang::De);
    }

    #[test]
    fn keeps_every_app_language() {
        for l in ["zh-CN", "ja", "ko"] {
            let s = Settings::default().patched(&json!({ "general": { "language": l } }));
            assert_eq!(s.general.language.code(), l);
            assert_eq!(sanitize(&s.to_value()).general.language.code(), l);
        }
        assert_eq!(sanitize(&json!({ "general": { "language": "zh", "languageChosen": true } })).general.language, Lang::En);
        // One broken field falls back alone; YouTube's old "source" key still reads.
        let s = sanitize(&json!({ "general": { "showTimestamps": "yes", "opacity": "0.5" }, "youtube": { "source": "@chan" }, "kick": "nonsense" }));
        assert!(!s.general.show_timestamps && (s.general.opacity.0 - 0.5).abs() < 1e-9);
        assert_eq!(s.youtube.channel, "@chan");
        assert_eq!(s.kick, Source::default());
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

