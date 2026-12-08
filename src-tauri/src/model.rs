//! Data sent to the web UI. Field names are camelCase to match the JavaScript side.

use serde::{Deserialize, Serialize};
use std::ops::{Index, IndexMut};
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Part {
    Text {
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    Emote {
        name: String,
        url: String,
        #[serde(rename = "url2x")]
        url2x: String,
        provider: String,
        zero_width: bool,
    },
    Mention {
        text: String,
        login: String,
    },
}

impl Part {
    pub fn text(s: impl Into<String>) -> Self {
        Part::Text { text: s.into() }
    }

    /// What the part reads as in plain text.
    pub fn plain(&self) -> &str {
        match self {
            Part::Text { text } | Part::Mention { text, .. } => text,
            Part::Emote { name, .. } => name,
        }
    }
}

#[derive(Clone, Debug, Serialize, Default, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    pub set: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
    #[serde(rename = "url2x", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url2x: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
}

impl Badge {
    pub fn text_only(set: &str, title: &str) -> Self {
        Badge { set: set.into(), title: Some(title.into()), ..Default::default() }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ReplyInfo {
    pub parent_id: String,
    pub parent_login: String,
    pub parent_display_name: String,
    pub parent_body: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    Twitch,
    Youtube,
    Kick,
    Chzzk,
    Soop,
    Bilibili,
    Discord,
}

impl Platform {
    /// Every source, in the order the app shows them.
    pub const ALL: [Platform; 7] = [Self::Twitch, Self::Youtube, Self::Kick, Self::Chzzk, Self::Soop, Self::Bilibili, Self::Discord];

    /// The key in the settings and on the pages.
    pub fn key(self) -> &'static str {
        match self {
            Self::Twitch => "twitch",
            Self::Youtube => "youtube",
            Self::Kick => "kick",
            Self::Chzzk => "chzzk",
            Self::Soop => "soop",
            Self::Bilibili => "bilibili",
            Self::Discord => "discord",
        }
    }

    /// The name in notices, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Twitch => "Twitch",
            Self::Youtube => "YouTube",
            Self::Kick => "Kick",
            Self::Chzzk => "CHZZK",
            Self::Soop => "SOOP",
            Self::Bilibili => "Bilibili",
            Self::Discord => "Discord",
        }
    }
}

/// One value per platform, indexed by `Platform`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct PerPlatform<T> {
    pub twitch: T,
    pub youtube: T,
    pub kick: T,
    pub chzzk: T,
    pub soop: T,
    pub bilibili: T,
    pub discord: T,
}

impl<T> PerPlatform<T> {
    pub fn iter(&self) -> impl Iterator<Item = (Platform, &T)> {
        Platform::ALL.into_iter().map(|p| (p, &self[p]))
    }
}

impl<T> Index<Platform> for PerPlatform<T> {
    type Output = T;
    fn index(&self, p: Platform) -> &T {
        match p {
            Platform::Twitch => &self.twitch,
            Platform::Youtube => &self.youtube,
            Platform::Kick => &self.kick,
            Platform::Chzzk => &self.chzzk,
            Platform::Soop => &self.soop,
            Platform::Bilibili => &self.bilibili,
            Platform::Discord => &self.discord,
        }
    }
}

impl<T> IndexMut<Platform> for PerPlatform<T> {
    fn index_mut(&mut self, p: Platform) -> &mut T {
        match p {
            Platform::Twitch => &mut self.twitch,
            Platform::Youtube => &mut self.youtube,
            Platform::Kick => &mut self.kick,
            Platform::Chzzk => &mut self.chzzk,
            Platform::Soop => &mut self.soop,
            Platform::Bilibili => &mut self.bilibili,
            Platform::Discord => &mut self.discord,
        }
    }
}

/// Which event toggle in the Twitch settings a USERNOTICE belongs to.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum EventCategory {
    Subscriptions,
    Raids,
    Announcements,
    Other,
}

/// What a message is. Serialized flat into the message as `kind` plus its own fields.
#[derive(Clone, Debug, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Kind {
    Chat,
    Event { event_category: EventCategory },
    System,
    Redemption,
    Superchat { amount: String },
}

impl Kind {
    /// An event outside Twitch's categories (Kick subs, CHZZK donations, Discord joins).
    pub const EVENT: Kind = Kind::Event { event_category: EventCategory::Other };

    /// Subs, raids, donations: everything a source's "events" toggle hides.
    pub fn is_event(&self) -> bool {
        matches!(self, Kind::Event { .. } | Kind::Superchat { .. })
    }
}

/// An own message on its way: shown at once, confirmed or refused by the chat later.
#[derive(Clone, Debug, Default, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(tag = "delivery", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Delivery {
    #[default]
    Delivered,
    Pending,
    Rejected { delivery_note: Option<String> },
}

/// One message as the overlay renders it.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub platform: Platform,
    #[serde(flatten)]
    pub kind: Kind,
    pub id: String,
    pub login: String,
    pub display_name: String,
    pub color: String,
    pub badges: Vec<Badge>,
    pub parts: Vec<Part>,
    pub text: String,
    pub action: bool,
    #[ts(type = "number")]
    pub timestamp: i64,
    pub is_self: bool,
    pub mention: bool,
    pub first_message: bool,
    pub highlighted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reply: Option<ReplyInfo>,
    pub system: String,
    pub avatar: String,
    pub can_reply: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub highlight_color: Option<String>,
    /// Seconds until the overlay fades the message out (0 = never). Set by the hub.
    pub fade_after: u32,
    #[serde(flatten)]
    pub delivery: Delivery,
    /// Set when AutoMod (or a blocked term) holds the message back for the moderators.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub held: Option<Held>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum HeldState {
    Pending,
    Approved,
    Denied,
    Expired,
}

/// A chat message AutoMod is holding back until a moderator allows or denies it.
#[derive(Clone, Debug, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// Twitch's id of the held message, needed to allow or deny it.
    pub msg_id: String,
    /// Why it was held, ready to show ("AutoMod: swearing, level 4").
    pub reason: String,
    pub state: HeldState,
    /// The moderator who decided, once someone did.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by: Option<String>,
}

/// A moderator (or Twitch, by timing out) decided about a held message.
#[derive(Clone, Debug, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct HeldUpdate {
    /// The overlay id of the held message (`held-<msg_id>`).
    pub id: String,
    pub state: HeldState,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by: Option<String>,
}

/// The overlay id for a held message. It differs from the chat message's id, so the message
/// Twitch sends to chat once it is allowed is not taken for a replay of the held one.
pub fn held_id(msg_id: &str) -> String {
    format!("held-{msg_id}")
}

/// The chat's answer to an own message. `Sent` carries the real id once known, so moderation
/// and replies work on own messages too.
#[derive(Clone, Debug, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DeliveryUpdate {
    Sent { id: String, new_id: Option<String> },
    Rejected { id: String, reason: Option<String> },
}

impl DeliveryUpdate {
    pub fn id(&self) -> &str {
        match self {
            Self::Sent { id, .. } | Self::Rejected { id, .. } => id,
        }
    }
}

impl Message {
    pub fn new(platform: Platform, kind: Kind, id: impl Into<String>) -> Self {
        Message {
            platform,
            kind,
            id: id.into(),
            login: String::new(),
            display_name: String::new(),
            color: String::new(),
            badges: vec![],
            parts: vec![],
            text: String::new(),
            action: false,
            timestamp: now_ms(),
            is_self: false,
            mention: false,
            first_message: false,
            highlighted: false,
            reply: None,
            system: String::new(),
            avatar: String::new(),
            can_reply: false,
            highlight_color: None,
            fade_after: 0,
            delivery: Delivery::Delivered,
            held: None,
        }
    }

    pub fn system(platform: Platform, text: impl Into<String>) -> Self {
        let text = text.into();
        let mut m = Message::new(platform, Kind::System, unique_id("sys"));
        m.parts = vec![Part::text(text.clone())];
        m.text = text;
        m
    }
}

/// Which messages to take off the overlay.
#[derive(Clone, Debug, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum Removal {
    /// The chat was cleared (the app's own notices stay).
    All { platform: Platform },
    /// A user was banned or timed out.
    User { platform: Platform, login: String },
    /// Single deleted messages.
    Ids { platform: Platform, ids: Vec<String> },
}

impl Removal {
    pub fn hits(&self, m: &Message) -> bool {
        match self {
            Self::All { platform } => m.platform == *platform && m.kind != Kind::System,
            Self::User { platform, login } => m.platform == *platform && m.login == *login,
            Self::Ids { platform, ids } => m.platform == *platform && ids.contains(&m.id),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum SourceState {
    #[default]
    Off,
    Connecting,
    Connected,
    Disconnected,
    Error,
}

impl SourceState {
    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, TS)]
#[ts(export)]
pub struct SourceStatus {
    pub state: SourceState,
    pub detail: String,
    pub channel: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum EmoteScope {
    Channel,
    Global,
    Other,
}

/// An emote for the reply picker / autocomplete.
#[derive(Clone, Debug, Serialize, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Emote {
    pub name: String,
    pub id: String,
    pub url: String,
    #[serde(rename = "url2x")]
    pub url2x: String,
    pub provider: String,
    pub zero_width: bool,
    pub scope: EmoteScope,
}

impl Emote {
    pub fn part(&self) -> Part {
        Part::Emote { name: self.name.clone(), url: self.url.clone(), url2x: self.url2x.clone(), provider: self.provider.clone(), zero_width: self.zero_width }
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn unique_id(prefix: &str) -> String {
    format!("{}-{}-{:x}", prefix, now_ms(), fastrand::u32(..))
}
