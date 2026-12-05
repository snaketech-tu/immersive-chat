//! Event bus between the chat sources and the UI, plus the list of recent messages.

use crate::filters::{fade_after, should_show};
use crate::model::{Delivery, HeldUpdate, Kind, Message, Platform, Removal, SourceStatus};
use crate::settings::Settings;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::mpsc::UnboundedSender;

#[allow(clippy::large_enum_variant)] // chat messages are the common case
pub enum Ev {
    Status(Platform, SourceStatus),
    Msg(Message),
    Remove(Removal),
    /// Twitch accepted or refused an own message.
    Delivery(Delivery),
    /// A held message was allowed, denied or expired.
    Held(HeldUpdate),
    Avatar { platform: Platform, login: String, url: String },
    Emotes,
    /// Twitch refused the login: the app refreshes the token and restarts Twitch.
    TwitchAuthFailed,
}

/// What every source gets: a way to report events and read the current settings.
#[derive(Clone)]
pub struct Ctx {
    pub tx: UnboundedSender<Ev>,
    pub settings: Arc<RwLock<Settings>>,
}

impl Ctx {
    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }
    /// Look at the settings without copying all of them (for code that runs per message).
    pub fn read<R>(&self, f: impl FnOnce(&Settings) -> R) -> R {
        f(&self.settings.read().unwrap())
    }
    pub fn emit(&self, ev: Ev) {
        let _ = self.tx.send(ev);
    }
    pub fn msg(&self, m: Message) {
        self.emit(Ev::Msg(m));
    }
    pub fn system(&self, p: Platform, text: impl Into<String>) {
        self.msg(Message::system(p, text));
    }
    pub fn status(&self, p: Platform, state: &str, detail: impl Into<String>, channel: impl Into<String>) {
        self.emit(Ev::Status(p, SourceStatus { state: state.into(), detail: detail.into(), channel: channel.into() }));
    }
}

/// As many as the overlay may show at most ("Maximum messages" in the settings).
const RECENT_LIMIT: usize = 300;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Platforms {
    pub twitch: SourceStatus,
    pub youtube: SourceStatus,
    pub kick: SourceStatus,
    pub chzzk: SourceStatus,
    pub soop: SourceStatus,
    pub bilibili: SourceStatus,
    pub discord: SourceStatus,
}

impl Platforms {
    /// Every source with its name, in the order the app shows them.
    pub fn named(&self) -> [(&'static str, &SourceStatus); 7] {
        [("Twitch", &self.twitch), ("YouTube", &self.youtube), ("Kick", &self.kick), ("CHZZK", &self.chzzk), ("SOOP", &self.soop), ("Bilibili", &self.bilibili), ("Discord", &self.discord)]
    }
}

pub struct Hub {
    pub recent: Mutex<VecDeque<Message>>,
    pub status: Mutex<Platforms>,
    /// The last viewer counts (empty while the counter is off).
    pub viewers: Mutex<crate::viewers::Counts>,
}

impl Default for Hub {
    fn default() -> Self {
        Hub {
            recent: Mutex::new(VecDeque::new()),
            status: Mutex::new(Platforms {
                twitch: SourceStatus::off(),
                youtube: SourceStatus::off(),
                kick: SourceStatus::off(),
                chzzk: SourceStatus::off(),
                soop: SourceStatus::off(),
                bilibili: SourceStatus::off(),
                discord: SourceStatus::off(),
            }),
            viewers: Mutex::default(),
        }
    }
}

impl Hub {
    pub fn set_status(&self, p: Platform, s: SourceStatus) {
        let mut st = self.status.lock().unwrap();
        match p {
            Platform::Twitch => st.twitch = s,
            Platform::Youtube => st.youtube = s,
            Platform::Kick => st.kick = s,
            Platform::Chzzk => st.chzzk = s,
            Platform::Soop => st.soop = s,
            Platform::Bilibili => st.bilibili = s,
            Platform::Discord => st.discord = s,
        }
    }

    /// Filter + fade time. Returns the message to show, or None when filtered out.
    pub fn accept(&self, mut m: Message, s: &Settings) -> Option<Message> {
        if !should_show(&m, s) {
            return None;
        }
        m.fade_after = fade_after(&m, s);
        // Notices are kept too: one that comes before the overlay page has loaded (login
        // expired, a hotkey in use) would otherwise never be seen.
        let mut r = self.recent.lock().unwrap();
        // A source that reconnects replays its last messages (YouTube does): show each once.
        if !m.id.is_empty() && r.iter().any(|o| o.platform == m.platform && o.id == m.id) {
            return None;
        }
        r.push_back(m.clone());
        while r.len() > RECENT_LIMIT {
            r.pop_front();
        }
        Some(m)
    }

    pub fn remove(&self, r: &Removal) {
        self.recent.lock().unwrap().retain(|m| {
            let same = r.platform.is_none_or(|p| p == m.platform);
            // Clearing a chat leaves the app's own notices, like the overlay does.
            let hit = same
                && ((r.all && m.kind != Kind::System)
                    || r.login.as_deref().is_some_and(|l| l == m.login)
                    || r.ids.as_ref().is_some_and(|ids| ids.contains(&m.id)));
            !hit
        });
    }

    /// Apply Twitch's answer to an own message: take over the real id or mark it refused.
    pub fn delivery(&self, d: &Delivery) {
        let mut r = self.recent.lock().unwrap();
        let Some(m) = r.iter_mut().find(|m| m.id == d.id) else { return };
        if d.state == "rejected" {
            m.delivery = Some("rejected".into());
            m.delivery_note = d.reason.clone();
            m.can_reply = false;
        } else {
            m.delivery = None;
            if let Some(n) = &d.new_id {
                m.id = n.clone();
            }
        }
    }

    /// Apply a decision about a held message. An allowed one is removed: Twitch now sends it
    /// to chat like any other message. Returns false when the message is not known (any more).
    pub fn held(&self, u: &HeldUpdate) -> bool {
        let mut r = self.recent.lock().unwrap();
        if u.state == "approved" {
            let before = r.len();
            r.retain(|m| m.id != u.id);
            return r.len() != before;
        }
        let Some(h) = r.iter_mut().find(|m| m.id == u.id).and_then(|m| m.held.as_mut()) else { return false };
        if h.state == u.state {
            return false;
        }
        h.state = u.state.clone();
        h.by = u.by.clone();
        true
    }

    /// Held messages still waiting for a decision (newest last), for the reply box.
    pub fn held_pending(&self) -> Vec<Message> {
        let r = self.recent.lock().unwrap();
        let v: Vec<Message> = r.iter().filter(|m| m.held.as_ref().is_some_and(|h| h.state == "pending")).cloned().collect();
        v[v.len().saturating_sub(20)..].to_vec()
    }

    pub fn recent(&self, n: usize) -> Vec<Message> {
        let r = self.recent.lock().unwrap();
        r.iter().skip(r.len().saturating_sub(n)).cloned().collect()
    }

    /// Recent Twitch messages the user can answer (newest last).
    pub fn reply_targets(&self) -> Vec<Message> {
        let r = self.recent.lock().unwrap();
        let v: Vec<Message> = r.iter().filter(|m| m.can_reply && m.kind == Kind::Chat && !m.is_self).cloned().collect();
        v[v.len().saturating_sub(30)..].to_vec()
    }

    pub fn find(&self, id: &str) -> Option<Message> {
        self.recent.lock().unwrap().iter().find(|m| m.id == id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::sanitize;
    use serde_json::json;

    #[test]
    fn filters_fade_and_targets() {
        let s = sanitize(&json!({ "twitch": { "hideCommands": true, "fadeTimeout": 9 }, "kick": { "fade": false } }));
        let hub = Hub::default();
        let mk = |p, id: &str, text: &str, reply: bool| {
            let mut m = Message::new(p, Kind::Chat, id);
            m.login = "a".into();
            m.text = text.into();
            m.can_reply = reply;
            m
        };
        assert_eq!(hub.accept(mk(Platform::Twitch, "t1", "hello", true), &s).unwrap().fade_after, 9);
        assert!(hub.accept(mk(Platform::Twitch, "t1", "hello", true), &s).is_none(), "same id again is a replay");
        assert!(hub.accept(mk(Platform::Youtube, "t1", "other platform", false), &s).is_some());
        hub.remove(&Removal { platform: Some(Platform::Youtube), all: true, ..Default::default() });
        assert!(hub.accept(mk(Platform::Twitch, "t2", "!cmd", true), &s).is_none());
        assert_eq!(hub.accept(mk(Platform::Kick, "k1", "hey", false), &s).unwrap().fade_after, 0);
        assert_eq!(hub.reply_targets().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["t1"]);
        hub.remove(&Removal { platform: Some(Platform::Kick), login: Some("a".into()), ..Default::default() });
        assert_eq!(hub.recent(10).len(), 1);
        // Notices are replayed to a page that loads late, and survive a cleared chat.
        assert!(hub.accept(Message::system(Platform::Youtube, "note"), &s).is_some());
        hub.remove(&Removal { platform: Some(Platform::Youtube), all: true, ..Default::default() });
        assert_eq!(hub.recent(10).iter().filter(|m| m.kind == Kind::System).count(), 1);
        let mut own = mk(Platform::Twitch, "self-1", "yo", true);
        own.delivery = Some("pending".into());
        hub.accept(own, &s);
        hub.delivery(&Delivery { id: "self-1".into(), new_id: Some("real".into()), state: "sent".into(), reason: None });
        assert!(hub.find("real").is_some_and(|m| m.delivery.is_none()));
        hub.delivery(&Delivery { id: "real".into(), new_id: None, state: "rejected".into(), reason: Some("dup".into()) });
        assert_eq!(hub.find("real").unwrap().delivery.as_deref(), Some("rejected"));
    }

    #[test]
    fn held_messages() {
        use crate::model::{held_id, Held};
        let s = sanitize(&json!({ "twitch": { "hideCommands": true } }));
        let hub = Hub::default();
        let held = |msg_id: &str, text: &str| {
            let mut m = Message::new(Platform::Twitch, Kind::Chat, held_id(msg_id));
            m.login = "a".into();
            m.text = text.into();
            m.held = Some(Held { msg_id: msg_id.into(), reason: "AutoMod".into(), state: "pending".into(), by: None });
            m
        };
        assert!(hub.accept(held("m1", "bad"), &s).is_some());
        assert!(hub.accept(held("m2", "!bad command"), &s).is_some(), "held commands are still shown to the mods");
        assert_eq!(hub.held_pending().len(), 2);
        assert!(hub.reply_targets().is_empty(), "held messages can't be answered");
        // Allowed: the held entry goes, and the real chat message with Twitch's id is no replay.
        assert!(hub.held(&HeldUpdate { id: held_id("m1"), state: "approved".into(), by: Some("Mod".into()) }));
        let mut real = Message::new(Platform::Twitch, Kind::Chat, "m1");
        real.text = "bad".into();
        assert!(hub.accept(real, &s).is_some());
        assert!(hub.held(&HeldUpdate { id: held_id("m2"), state: "denied".into(), by: None }));
        assert_eq!(hub.find(&held_id("m2")).unwrap().held.unwrap().state, "denied");
        assert!(hub.held_pending().is_empty());
        assert!(!hub.held(&HeldUpdate { id: held_id("gone"), state: "denied".into(), by: None }));
        let off = sanitize(&json!({ "twitch": { "automod": false } }));
        assert!(hub.accept(held("m3", "x"), &off).is_none());
    }
}
