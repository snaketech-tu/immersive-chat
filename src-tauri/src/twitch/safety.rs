//! Twitch send safety: stay under the chat rate limit, block repeats Twitch would drop anyway,
//! and match Twitch's answer (USERSTATE = accepted, NOTICE msg_* = refused) to the sent message.

use crate::i18n::t;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Twitch: 20 messages per 30 s for normal users, 100 for broadcaster, moderators and VIPs.
pub const LIMIT_NORMAL: usize = 20;
pub const LIMIT_PRIVILEGED: usize = 100;
/// Slightly longer than Twitch's 30 s so clock differences never push us over.
const WINDOW: Duration = Duration::from_secs(31);
const DUPLICATE_WINDOW: Duration = Duration::from_secs(30);
/// No answer from Twitch after this long: stop waiting and treat the message as sent.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Default)]
pub struct Safety {
    sent: VecDeque<Instant>,
    last_body: Option<(String, Instant)>,
    pending: VecDeque<(String, Instant)>,
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    /// local id, Twitch's id when it gave one
    Accepted(String, Option<String>),
    /// local id, reason for the user
    Refused(String, String),
}

impl Safety {
    /// Checks whether a message may go out now. On success the send is counted.
    pub fn check(&mut self, body: &str, privileged: bool, now: Instant) -> Result<(), String> {
        while self.sent.front().is_some_and(|t| now.duration_since(*t) >= WINDOW) {
            self.sent.pop_front();
        }
        let limit = if privileged { LIMIT_PRIVILEGED } else { LIMIT_NORMAL };
        if self.sent.len() >= limit {
            let wait = ceil_secs(WINDOW.saturating_sub(now.duration_since(self.sent[0])));
            return Err(t("safety.limit", &[("limit", &limit.to_string()), ("wait", &wait.to_string())]));
        }
        if !privileged {
            if let Some((last, at)) = &self.last_body {
                if last == body && now.duration_since(*at) < DUPLICATE_WINDOW {
                    let wait = ceil_secs(DUPLICATE_WINDOW.saturating_sub(now.duration_since(*at)));
                    return Err(t("safety.duplicate", &[("wait", &wait.to_string())]));
                }
            }
        }
        self.sent.push_back(now);
        self.last_body = Some((body.to_string(), now));
        Ok(())
    }

    /// Remember a message that went out, to match Twitch's answer to it.
    pub fn sent(&mut self, local_id: &str, now: Instant) {
        self.pending.push_back((local_id.to_string(), now));
    }

    /// Twitch sends a channel USERSTATE after every accepted message (with the message id).
    pub fn on_userstate(&mut self, twitch_id: &str, now: Instant) -> Option<Answer> {
        self.drop_stale(now);
        let (id, _) = self.pending.pop_front()?;
        Some(Answer::Accepted(id, Some(twitch_id.to_string()).filter(|s| !s.is_empty())))
    }

    /// A NOTICE whose msg-id says the last message was refused.
    pub fn on_notice(&mut self, msg_id: &str, text: &str, now: Instant) -> Option<Answer> {
        if !is_refusal(msg_id) {
            return None;
        }
        self.drop_stale(now);
        let (id, _) = self.pending.pop_front()?;
        if msg_id == "msg_duplicate" {
            // Twitch's own limit won; remember so the next identical try is blocked locally.
            self.last_body = self.last_body.take().map(|(b, _)| (b, now));
        }
        Some(Answer::Refused(id, refusal_reason(msg_id, text)))
    }

    /// Messages Twitch never answered: treat them as sent.
    pub fn sweep(&mut self, now: Instant) -> Vec<Answer> {
        let mut out = vec![];
        while self.pending.front().is_some_and(|(_, t)| now.duration_since(*t) >= ANSWER_TIMEOUT) {
            let Some((id, _)) = self.pending.pop_front() else { break };
            out.push(Answer::Accepted(id, None));
        }
        out
    }

    fn drop_stale(&mut self, now: Instant) {
        while self.pending.front().is_some_and(|(_, t)| now.duration_since(*t) >= ANSWER_TIMEOUT) {
            self.pending.pop_front();
        }
    }

    /// After a reconnect nothing in flight will be answered any more.
    pub fn reset_pending(&mut self) -> Vec<Answer> {
        self.pending.drain(..).map(|(id, _)| Answer::Refused(id, t("safety.lost", &[]))).collect()
    }
}

fn ceil_secs(d: Duration) -> u64 {
    (d.as_millis() as u64).div_ceil(1000).max(1)
}

/// NOTICE ids Twitch uses when it drops a PRIVMSG.
pub fn is_refusal(msg_id: &str) -> bool {
    msg_id.starts_with("msg_") || msg_id == "unrecognized_cmd"
}

pub fn refusal_reason(msg_id: &str, text: &str) -> String {
    let key = match msg_id {
        "msg_followersonly_followed" | "msg_followersonly_zero" => "msg_followersonly",
        "msg_rejected_mandatory" => "msg_rejected",
        other => other,
    };
    let key = format!("refusal.{key}");
    if crate::i18n::strings()["de"].get(&key).is_some() {
        t(&key, &[])
    } else if text.is_empty() {
        t("refusal.generic", &[])
    } else {
        t("refusal.genericText", &[("text", text)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_window() {
        let mut s = Safety::default();
        let t0 = Instant::now();
        for i in 0..20 {
            assert!(s.check(&format!("m{i}"), false, t0).is_ok());
        }
        let err = s.check("m20", false, t0 + Duration::from_secs(10)).unwrap_err();
        assert!(err.contains("21 s"), "{err}");
        assert!(s.check("m20", false, t0 + Duration::from_secs(31)).is_ok());
        // privileged users get 100
        let mut p = Safety::default();
        for i in 0..100 {
            assert!(p.check(&format!("m{i}"), true, t0).is_ok());
        }
        assert!(p.check("x", true, t0).is_err());
    }

    #[test]
    fn duplicates_blocked_for_normal_users() {
        let mut s = Safety::default();
        let t0 = Instant::now();
        s.check("hi", false, t0).unwrap();
        assert!(s.check("hi", false, t0 + Duration::from_secs(5)).is_err());
        assert!(s.check("hi", false, t0 + Duration::from_secs(31)).is_ok());
        let mut m = Safety::default();
        m.check("hi", true, t0).unwrap();
        assert!(m.check("hi", true, t0).is_ok());
    }

    #[test]
    fn matches_answers_in_order() {
        let mut s = Safety::default();
        let t0 = Instant::now();
        s.sent("self-1", t0);
        s.sent("self-2", t0);
        assert_eq!(s.on_notice("msg_duplicate", "", t0), Some(Answer::Refused("self-1".into(), refusal_reason("msg_duplicate", ""))));
        assert_eq!(s.on_notice("host_on", "", t0), None);
        assert_eq!(s.on_userstate("abc", t0), Some(Answer::Accepted("self-2".into(), Some("abc".into()))));
        assert_eq!(s.on_userstate("", t0), None);
        s.sent("self-3", t0);
        assert!(s.sweep(t0 + Duration::from_secs(1)).is_empty());
        assert_eq!(s.sweep(t0 + Duration::from_secs(9)), vec![Answer::Accepted("self-3".into(), None)]);
        assert!(refusal_reason("msg_whatever", "Nope").contains("Nope"));
        assert_eq!(refusal_reason("msg_followersonly_zero", "x"), refusal_reason("msg_followersonly", ""));
        assert!(!refusal_reason("msg_slowmode", "").starts_with("refusal."));
    }
}
