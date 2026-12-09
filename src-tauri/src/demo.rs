//! Demo messages for trying out layouts and themes without a live chat.
//! Enabled with the environment variable IMMERSIVE_CHAT_DEMO=1.

use crate::hub::Ctx;
use crate::model::{held_id, Badge, Delivery, DeliveryUpdate, EventCategory, Held, HeldState, HeldUpdate, Kind, Message, Part, Platform};
use crate::text::readable;
use std::time::Duration;

const KAPPA: &str = "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0";

fn line(i: usize) -> (Platform, &'static str, &'static str, Vec<Part>) {
    let kappa = Part::Emote { name: "Kappa".into(), url: KAPPA.into(), url2x: String::new(), provider: "twitch".into(), zero_width: false };
    match i % 5 {
        0 => (Platform::Twitch, "Gamer42", "#FF7F50", vec![Part::text("What a clutch!! "), kappa]),
        1 => (Platform::Youtube, "Mia", "#2BA640", vec![Part::text("Hello from YouTube 👋")]),
        2 => (Platform::Kick, "Lena", "#53FC18", vec![Part::text("Kick chat is here too 🔥")]),
        3 => (Platform::Twitch, "NightOwl", "#8A2BE2", vec![Part::Mention { text: "@SnakeTech".into(), login: "snaketech".into() }, Part::text(" which mouse do you use?")]),
        _ => (Platform::Twitch, "Pixel", "#1E90FF", vec![Part::text("GG, next round!")]),
    }
}

/// One sample chat line (the `i`th of a short rotation), with badges and an id of its own.
fn sample(i: usize, id: String) -> Message {
    let (p, name, color, parts) = line(i);
    let mut m = Message::new(p, Kind::Chat, id);
    m.login = name.to_lowercase();
    m.color = readable(color, &m.login);
    m.display_name = name.into();
    if p == Platform::Twitch {
        let fb = |set: &str, ver: &str| crate::twitch::badges::fallback(set, ver).unwrap_or_else(|| Badge::text_only(set, set));
        m.badges = match i % 4 {
            0 => vec![fb("moderator", "1"), fb("subscriber", "12")],
            1 => vec![fb("vip", "1"), fb("premium", "1")],
            2 => vec![fb("subscriber", "3")],
            _ => vec![],
        };
    } else if i % 3 == 2 {
        m.badges = vec![Badge::text_only("moderator", "Moderator")];
    }
    m.mention = parts.iter().any(|p| matches!(p, Part::Mention { .. }));
    m.text = parts.iter().map(|p| match p {
        Part::Text { text } | Part::Mention { text, .. } => text.as_str(),
        Part::Emote { name, .. } => name.as_str(),
    }).collect();
    m.parts = parts;
    m.can_reply = false;
    m
}

/// "Send test messages" in the theme settings: a few sample lines in the live overlay, to judge
/// a theme over the real game. They can't be replied to.
pub fn test_messages(ctx: &Ctx) {
    for i in 0..5 {
        ctx.msg(sample(i, crate::model::unique_id("test")));
    }
}

pub fn start(ctx: Ctx) {
    tokio::spawn(async move {
        let mut i: usize = 0;
        loop {
            let mut m = sample(i, format!("demo-{i}"));
            m.can_reply = m.platform == Platform::Twitch;
            ctx.msg(m);
            if i == 5 {
                let mut e = Message::new(Platform::Twitch, Kind::Event { event_category: EventCategory::Subscriptions }, "demo-sub");
                e.login = "gamer42".into();
                e.display_name = "Gamer42".into();
                e.system = "Gamer42 subscribed for 12 months!".into();
                ctx.msg(e);
                // An own message that Twitch refuses, to show the marking.
                let mut own = Message::new(Platform::Twitch, Kind::Chat, "demo-self");
                own.login = "you".into();
                own.display_name = "You".into();
                own.color = readable("#A970FF", "you");
                own.is_self = true;
                own.text = "GG".into();
                own.parts = vec![Part::text("GG")];
                own.delivery = Delivery::Pending;
                ctx.msg(own);
                let c = ctx.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    let reason = Some(crate::twitch::safety::refusal_reason("msg_duplicate", ""));
                    c.emit(crate::hub::Ev::Delivery(DeliveryUpdate::Rejected { id: "demo-self".into(), reason }));
                });
            }
            if i == 3 {
                // Messages AutoMod holds back: one waits, one gets denied.
                for (id, name, text, reason) in [("demo-held-1", "Troll99", "you are so bad at this game", "AutoMod: bullying, level 2"), ("demo-held-2", "Spammer", "free followers at sketchy.link", "Blocked link")] {
                    let mut h = Message::new(Platform::Twitch, Kind::Chat, held_id(id));
                    h.login = name.to_lowercase();
                    h.display_name = name.into();
                    h.color = readable("", &h.login);
                    h.text = text.into();
                    h.parts = vec![Part::text(text)];
                    h.held = Some(Held { msg_id: id.into(), reason: reason.into(), state: HeldState::Pending, by: None });
                    ctx.msg(h);
                }
                let c = ctx.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    c.emit(crate::hub::Ev::Held(HeldUpdate { id: held_id("demo-held-2"), state: HeldState::Denied, by: Some("ModMarie".into()) }));
                });
            }
            tokio::time::sleep(Duration::from_millis(if i < 6 { 50 } else { 4000 })).await;
            i += 1;
        }
    });
}
