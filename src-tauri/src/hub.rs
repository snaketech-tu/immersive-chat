//! Event bus between the chat sources and the UI, plus the list of recent messages.

use crate::filters::{fade_after, should_show};
use crate::model::{Delivery, DeliveryUpdate, HeldState, HeldUpdate, Kind, Message, PerPlatform, Platform, Removal, SourceState, SourceStatus};
use crate::settings::Settings;
use parking_lot::{Mutex, RwLock};
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;

#[expect(clippy::large_enum_variant, reason = "chat messages are the common case")]
pub enum Ev {
    Status(Platform, SourceStatus),
    Msg(Message),
    Remove(Removal),
    /// A chat accepted or refused an own message.
    Delivery(DeliveryUpdate),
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
        self.settings.read().clone()
    }
    /// Look at the settings without copying all of them (for code that runs per message).
    pub fn read<R>(&self, f: impl FnOnce(&Settings) -> R) -> R {
        f(&self.settings.read())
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
    pub fn status(&self, p: Platform, state: SourceState, detail: impl Into<String>, channel: impl Into<String>) {
        self.emit(Ev::Status(p, SourceStatus { state, detail: detail.into(), channel: channel.into() }));
    }
}

/// As many as the overlay may show at most ("Maximum messages" in the settings).
const RECENT_LIMIT: usize = 300;

#[derive(Default)]
pub struct Hub {
    pub recent: Mutex<VecDeque<Message>>,
    pub status: Mutex<PerPlatform<SourceStatus>>,
    /// The last viewer counts (empty while the counter is off).
    pub viewers: Mutex<crate::viewers::Counts>,
}

/// The newest `n` of `items`, oldest first.
fn last<T>(mut items: Vec<T>, n: usize) -> Vec<T> {
    items.drain(..items.len().saturating_sub(n));
    items
}

impl Hub {
    pub fn set_status(&self, p: Platform, s: SourceStatus) {
        self.status.lock()[p] = s;
    }

    pub fn state(&self, p: Platform) -> SourceState {
        self.status.lock()[p].state
    }

    /// Filter + fade time. Returns the message to show, or None when filtered out.
    pub fn accept(&self, mut m: Message, s: &Settings) -> Option<Message> {
        if !should_show(&m, s) {
            return None;
        }
        m.fade_after = fade_after(&m, s);
        // Notices are kept too: one that comes before the overlay page has loaded (login
        // expired, a hotkey in use) would otherwise never be seen.
        let mut r = self.recent.lock();
        // A source that reconnects replays its last messages (YouTube does): show each once.
        if !m.id.is_empty() && r.iter().any(|o| o.platform == m.platform && o.id == m.id) {
            return None;
        }
        r.push_back(m.clone());
        let extra = r.len().saturating_sub(RECENT_LIMIT);
        r.drain(..extra);
        Some(m)
    }

    pub fn remove(&self, r: &Removal) {
        self.recent.lock().retain(|m| !r.hits(m));
    }

    /// Apply a chat's answer to an own message: take over the real id or mark it refused.
    pub fn delivery(&self, d: &DeliveryUpdate) {
        let mut r = self.recent.lock();
        let Some(m) = r.iter_mut().find(|m| m.id == d.id()) else { return };
        match d {
            DeliveryUpdate::Rejected { reason, .. } => {
                m.delivery = Delivery::Rejected { delivery_note: reason.clone() };
                m.can_reply = false;
            }
            DeliveryUpdate::Sent { new_id, .. } => {
                m.delivery = Delivery::Delivered;
                if let Some(n) = new_id {
                    m.id.clone_from(n);
                }
            }
        }
    }

    /// Apply a decision about a held message. An allowed one is removed: Twitch now sends it
    /// to chat like any other message. Returns false when the message is not known (any more).
    pub fn held(&self, u: &HeldUpdate) -> bool {
        let mut r = self.recent.lock();
        if u.state == HeldState::Approved {
            let before = r.len();
            r.retain(|m| m.id != u.id);
            return r.len() != before;
        }
        let Some(h) = r.iter_mut().find(|m| m.id == u.id).and_then(|m| m.held.as_mut()) else { return false };
        if h.state == u.state {
            return false;
        }
        h.state = u.state;
        h.by.clone_from(&u.by);
        true
    }

    fn matching(&self, n: usize, keep: impl Fn(&Message) -> bool) -> Vec<Message> {
        last(self.recent.lock().iter().filter(|m| keep(m)).cloned().collect(), n)
    }

    /// Held messages still waiting for a decision (newest last), for the reply box.
    pub fn held_pending(&self) -> Vec<Message> {
        self.matching(20, |m| m.held.as_ref().is_some_and(|h| h.state == HeldState::Pending))
    }

    pub fn recent(&self, n: usize) -> Vec<Message> {
        self.matching(n, |_| true)
    }

    /// Recent messages the user can answer (newest last).
    pub fn reply_targets(&self) -> Vec<Message> {
        self.matching(30, |m| m.can_reply && m.kind == Kind::Chat && !m.is_self)
    }

    pub fn find(&self, id: &str) -> Option<Message> {
        self.recent.lock().iter().find(|m| m.id == id).cloned()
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
        hub.remove(&Removal::All { platform: Platform::Youtube });
        assert!(hub.accept(mk(Platform::Twitch, "t2", "!cmd", true), &s).is_none());
        assert_eq!(hub.accept(mk(Platform::Kick, "k1", "hey", false), &s).unwrap().fade_after, 0);
        assert_eq!(hub.reply_targets().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["t1"]);
        hub.remove(&Removal::User { platform: Platform::Kick, login: "a".into() });
        assert_eq!(hub.recent(10).len(), 1);
        // Notices are replayed to a page that loads late, and survive a cleared chat.
        assert!(hub.accept(Message::system(Platform::Youtube, "note"), &s).is_some());
        hub.remove(&Removal::All { platform: Platform::Youtube });
        assert_eq!(hub.recent(10).iter().filter(|m| m.kind == Kind::System).count(), 1);
        let mut own = mk(Platform::Twitch, "self-1", "yo", true);
        own.delivery = Delivery::Pending;
        hub.accept(own, &s);
        hub.delivery(&DeliveryUpdate::Sent { id: "self-1".into(), new_id: Some("real".into()) });
        assert!(hub.find("real").is_some_and(|m| m.delivery == Delivery::Delivered));
        hub.delivery(&DeliveryUpdate::Rejected { id: "real".into(), reason: Some("dup".into()) });
        assert_eq!(hub.find("real").unwrap().delivery, Delivery::Rejected { delivery_note: Some("dup".into()) });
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
            m.held = Some(Held { msg_id: msg_id.into(), reason: "AutoMod".into(), state: HeldState::Pending, by: None });
            m
        };
        assert!(hub.accept(held("m1", "bad"), &s).is_some());
        assert!(hub.accept(held("m2", "!bad command"), &s).is_some(), "held commands are still shown to the mods");
        assert_eq!(hub.held_pending().len(), 2);
        assert!(hub.reply_targets().is_empty(), "held messages can't be answered");
        // Allowed: the held entry goes, and the real chat message with Twitch's id is no replay.
        assert!(hub.held(&HeldUpdate { id: held_id("m1"), state: HeldState::Approved, by: Some("Mod".into()) }));
        let mut real = Message::new(Platform::Twitch, Kind::Chat, "m1");
        real.text = "bad".into();
        assert!(hub.accept(real, &s).is_some());
        assert!(hub.held(&HeldUpdate { id: held_id("m2"), state: HeldState::Denied, by: None }));
        assert_eq!(hub.find(&held_id("m2")).unwrap().held.unwrap().state, HeldState::Denied);
        assert!(hub.held_pending().is_empty());
        assert!(!hub.held(&HeldUpdate { id: held_id("gone"), state: HeldState::Denied, by: None }));
        let off = sanitize(&json!({ "twitch": { "automod": false } }));
        assert!(hub.accept(held("m3", "x"), &off).is_none());
    }
}
