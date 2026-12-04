//! Data sent to the web UI. Field names are camelCase to match the JavaScript side.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Part {
    Text {
        text: String,
    },
    Emote {
        name: String,
        url: String,
        #[serde(rename = "url2x")]
        url2x: String,
        provider: String,
        #[serde(rename = "zeroWidth")]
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
}

#[derive(Clone, Debug, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    pub set: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(rename = "url2x", skip_serializing_if = "Option::is_none")]
    pub url2x: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Badge {
    pub fn text_only(set: &str, title: &str) -> Self {
        Badge { set: set.into(), title: Some(title.into()), ..Default::default() }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplyInfo {
    pub parent_id: String,
    pub parent_login: String,
    pub parent_display_name: String,
    pub parent_body: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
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
    pub fn key(self) -> &'static str {
        match self {
            Platform::Twitch => "twitch",
            Platform::Youtube => "youtube",
            Platform::Kick => "kick",
            Platform::Chzzk => "chzzk",
            Platform::Soop => "soop",
            Platform::Bilibili => "bilibili",
            Platform::Discord => "discord",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Chat,
    Event,
    System,
    Redemption,
    Superchat,
}

/// One message as the overlay renders it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub platform: Platform,
    pub kind: Kind,
    pub id: String,
    pub login: String,
    pub display_name: String,
    pub color: String,
    pub badges: Vec<Badge>,
    pub parts: Vec<Part>,
    pub text: String,
    pub action: bool,
    pub timestamp: i64,
    pub is_self: bool,
    pub mention: bool,
    pub first_message: bool,
    pub highlighted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyInfo>,
    pub system: String,
    pub avatar: String,
    pub can_reply: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<String>,
    /// Twitch USERNOTICE category for the event filters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_category: Option<String>,
    /// Seconds until the overlay fades the message out (0 = never). Set by the hub.
    pub fade_after: u32,
    /// Own sent messages: "pending" until Twitch confirms, "rejected" when Twitch refused it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    /// Why Twitch refused the message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_note: Option<String>,
    /// Set when AutoMod (or a blocked term) holds the message back for the moderators.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<Held>,
}

/// A chat message AutoMod is holding back until a moderator allows or denies it.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// Twitch's id of the held message, needed to allow or deny it.
    pub msg_id: String,
    /// Why it was held, ready to show ("AutoMod: swearing, level 4").
    pub reason: String,
    /// pending | approved | denied | expired
    pub state: String,
    /// The moderator who decided, once someone did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// A moderator (or Twitch, by timing out) decided about a held message.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HeldUpdate {
    /// The overlay id of the held message (`held-<msg_id>`).
    pub id: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// The overlay id for a held message. It differs from the chat message's id, so the message
/// Twitch sends to chat once it is allowed is not taken for a replay of the held one.
pub fn held_id(msg_id: &str) -> String {
    format!("held-{msg_id}")
}

/// Delivery result for one own message. `new_id` is Twitch's real id once confirmed,
/// so moderation (CLEARMSG) and replies work on own messages too.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_id: Option<String>,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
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
            amount: None,
            event_category: None,
            fade_after: 0,
            delivery: None,
            delivery_note: None,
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

/// Remove messages from the overlay (deleted message, ban, chat cleared).
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    pub platform: Option<Platform>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub state: String, // off | connecting | connected | disconnected | error
    pub detail: String,
    pub channel: String,
}

impl SourceStatus {
    pub fn off() -> Self {
        SourceStatus { state: "off".into(), detail: String::new(), channel: String::new() }
    }
}

/// An emote for the reply picker / autocomplete.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Emote {
    pub name: String,
    pub id: String,
    pub url: String,
    #[serde(rename = "url2x")]
    pub url2x: String,
    pub provider: String,
    pub zero_width: bool,
    pub scope: String, // channel | global | other
}

impl Emote {
    pub fn part(&self) -> Part {
        Part::Emote {
            name: self.name.clone(),
            url: self.url.clone(),
            url2x: self.url2x.clone(),
            provider: self.provider.clone(),
            zero_width: self.zero_width,
        }
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn unique_id(prefix: &str) -> String {
    format!("{}-{}-{:x}", prefix, now_ms(), fastrand::u32(..))
}
