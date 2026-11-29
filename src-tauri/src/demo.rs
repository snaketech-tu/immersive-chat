//! Demo messages for trying out layouts and themes without a live chat.
//! Enabled with the environment variable IMMERSIVE_CHAT_DEMO=1.

use crate::hub::Ctx;
use crate::model::{Badge, Delivery, Kind, Message, Part, Platform};
use crate::text::readable;
use std::time::Duration;

const KAPPA: &str = "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0";

fn line(i: usize) -> (Platform, &'static str, &'static str, Vec<Part>) {
    let kappa = Part::Emote { name: "Kappa".into(), url: KAPPA.into(), url2x: String::new(), provider: "twitch".into(), zero_width: false };
    match i % 5 {
        0 => (Platform::Twitch, "Gamer42", "#FF7F50", vec![Part::text("Was für ein Clutch!! "), kappa]),
        1 => (Platform::Youtube, "Mia", "#2BA640", vec![Part::text("Hallo aus YouTube 👋")]),
        2 => (Platform::Kick, "Lena", "#53FC18", vec![Part::text("Kick-Chat ist auch da 🔥")]),
        3 => (Platform::Twitch, "NightOwl", "#8A2BE2", vec![Part::Mention { text: "@SnakeTech".into(), login: "snaketech".into() }, Part::text(" welche Maus benutzt du?")]),
        _ => (Platform::Twitch, "Pixel", "#1E90FF", vec![Part::text("GG, nächste Runde!")]),
    }
}

pub fn start(ctx: Ctx) {
    tokio::spawn(async move {
        let mut i: usize = 0;
        loop {
            let (p, name, color, parts) = line(i);
            let mut m = Message::new(p, Kind::Chat, format!("demo-{i}"));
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
            m.can_reply = p == Platform::Twitch;
            ctx.msg(m);
            if i == 5 {
                let mut e = Message::new(Platform::Twitch, Kind::Event, "demo-sub");
                e.login = "gamer42".into();
                e.display_name = "Gamer42".into();
                e.system = "Gamer42 hat für 12 Monate abonniert!".into();
                e.event_category = Some("subscriptions".into());
                ctx.msg(e);
                // An own message that Twitch refuses, to show the marking.
                let mut own = Message::new(Platform::Twitch, Kind::Chat, "demo-self");
                own.login = "du".into();
                own.display_name = "Du".into();
                own.color = readable("#A970FF", "du");
                own.is_self = true;
                own.text = "GG".into();
                own.parts = vec![Part::text("GG")];
                own.delivery = Some("pending".into());
                ctx.msg(own);
                let c = ctx.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    c.emit(crate::hub::Ev::Delivery(Delivery {
                        id: "demo-self".into(),
                        new_id: None,
                        state: "rejected".into(),
                        reason: Some(crate::twitch::safety::refusal_reason("msg_duplicate", "")),
                    }));
                });
            }
            tokio::time::sleep(Duration::from_millis(if i < 6 { 50 } else { 4000 })).await;
            i += 1;
        }
    });
}
