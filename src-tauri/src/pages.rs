//! What the pages get from the app: the answers to their requests and the events they
//! listen to. Every type here is exported to TypeScript (`src-ui/bindings`), so both sides
//! agree on the shape.

use crate::model::{Badge, DeliveryUpdate, Emote, HeldUpdate, Message, PerPlatform, Platform, Removal, SourceStatus};
use crate::settings::Settings;
use crate::themes::Theme;
use crate::updates::Update;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct User {
    pub login: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeState {
    pub logged_in: bool,
    pub account: String,
    pub can_send: bool,
}

/// The Discord bot as the pages see it: never the token itself.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DiscordBot {
    pub name: String,
    pub app_id: String,
    /// The Message Content intent was on when the token was checked.
    pub intent: bool,
    pub invite_url: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DiscordState {
    pub bot: Option<DiscordBot>,
    pub can_send: bool,
    pub channel: String,
}

/// The longest message each platform the reply box writes to takes.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct MaxLength {
    pub twitch: u32,
    pub youtube: u32,
    pub discord: u32,
}

/// The connections and logins, for the overlay's status line, the reply box and the settings.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ChatState {
    pub platforms: PerPlatform<SourceStatus>,
    pub user: Option<User>,
    pub can_send: bool,
    pub twitch_channel: String,
    pub active_count: u32,
    pub youtube: YoutubeState,
    pub discord: DiscordState,
    pub max_length: MaxLength,
    #[ts(as = "PerPlatform<Option<u32>>")]
    pub viewers: PerPlatform<Option<u64>>,
}

/// The settings and the theme they choose.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct View {
    pub settings: Settings,
    pub theme: Theme,
}

/// How the theme editor shows a field.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ThemeField {
    Boolean,
    Number { min: f64, max: f64 },
    Color,
    Text,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ThemeInfo {
    pub built_in: Vec<Theme>,
    pub fields: BTreeMap<String, ThemeField>,
    pub max: u32,
}

/// Everything a page needs when it starts.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Init {
    pub settings: Settings,
    pub theme: Theme,
    pub state: ChatState,
    pub recent: Vec<Message>,
    pub edit_mode: bool,
    /// The focus helper works (Windows only).
    pub focus_helper: bool,
    pub windows: bool,
    pub version: String,
    /// language code → key → text
    pub strings: BTreeMap<String, BTreeMap<String, String>>,
    pub themes: ThemeInfo,
    pub sample_badges: BTreeMap<String, Badge>,
    pub update: Option<Update>,
    pub config_path: String,
    /// This build has a Twitch client ID of its own: logging in needs no setup.
    pub built_in_client_id: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Emoji {
    pub char: String,
    pub name: String,
    pub group: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct EmoteList {
    pub emotes: Vec<Emote>,
    pub emoji: Vec<Emoji>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    pub user_code: String,
}

/// A hotkey another program already holds.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct BusyHotkey {
    pub name: String,
    pub accel: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSaved {
    pub settings: Settings,
    pub hotkey_errors: Vec<BusyHotkey>,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DiscordChannels {
    pub channels: Vec<crate::platforms::discord::Channel>,
    pub discord: DiscordState,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum AuthStatus {
    Success { login: String },
    Error { message: String },
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct ReplyOpen {
    pub targets: Vec<Message>,
    pub held: Vec<Message>,
    pub state: ChatState,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
pub struct Avatar {
    pub platform: Platform,
    pub login: String,
    pub url: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub active: bool,
    /// The reply box takes over: the overlay stays where it is.
    pub keep_view: bool,
}

/// Everything the app tells the pages, as `{ event, payload }`.
#[derive(Clone, Debug, Serialize, TS)]
#[ts(export)]
#[serde(tag = "event", content = "payload")]
#[expect(clippy::large_enum_variant, reason = "short-lived, serialized right away")]
pub enum Event {
    #[serde(rename = "settings:changed")]
    SettingsChanged(View),
    #[serde(rename = "settings:tab")]
    SettingsTab(String),
    #[serde(rename = "chat:state")]
    State(ChatState),
    #[serde(rename = "chat:message")]
    Message(Message),
    #[serde(rename = "chat:remove")]
    Remove(Removal),
    #[serde(rename = "chat:delivery")]
    Delivery(DeliveryUpdate),
    #[serde(rename = "chat:held")]
    Held(HeldUpdate),
    #[serde(rename = "chat:avatar")]
    Avatar(Avatar),
    #[serde(rename = "chat:emotes")]
    Emotes,
    #[serde(rename = "overlay:edit-mode")]
    EditMode(bool),
    #[serde(rename = "overlay:scroll")]
    Scroll(crate::ipc::Scroll),
    #[serde(rename = "overlay:history")]
    History(History),
    #[serde(rename = "overlay:reply-mode")]
    ReplyMode(bool),
    #[serde(rename = "overlay:reply-target")]
    ReplyTarget(Option<String>),
    #[serde(rename = "reply:open")]
    ReplyOpen(ReplyOpen),
    #[serde(rename = "reply:closed")]
    ReplyClosed,
    #[serde(rename = "auth:status")]
    AuthStatus(AuthStatus),
    #[serde(rename = "youtube:login")]
    YoutubeLogin,
    #[serde(rename = "app:update")]
    Update(Option<Update>),
}

impl Event {
    /// The event name and its payload, as Tauri sends them.
    pub fn split(&self) -> (String, serde_json::Value) {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        let name = v["event"].as_str().unwrap_or_default().to_string();
        (name, v["payload"].take())
    }
}
