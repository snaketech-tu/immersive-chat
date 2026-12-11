//! Text helpers: username colours, emote tokenizing, mentions.

use crate::irc::EmoteRange;
use crate::model::{EmoteScope, Emote, Part};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

/// A regex from a literal pattern. Every pattern is used by some test, so a broken one
/// cannot ship.
#[expect(clippy::expect_used, reason = "literal patterns, all covered by tests")]
pub fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect(pattern)
}

/// Colours Twitch assigns to users that never picked one.
const DEFAULT_COLORS: [&str; 15] = [
    "#FF0000", "#0000FF", "#008000", "#B22222", "#FF7F50", "#9ACD32", "#FF4500", "#2E8B57", "#DAA520", "#D2691E",
    "#5F9EA0", "#1E90FF", "#FF69B4", "#8A2BE2", "#00FF7F",
];

pub fn default_color_for(login: &str) -> &'static str {
    let mut h: u32 = 0;
    for c in login.chars() {
        h = h.wrapping_mul(31).wrapping_add(c as u32);
    }
    DEFAULT_COLORS[(h as usize) % DEFAULT_COLORS.len()]
}

fn hex_to_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let h = hex.trim().trim_start_matches('#');
    let h = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => h.to_string(),
        _ => return None,
    };
    let n = u32::from_str_radix(&h, 16).ok()?;
    Some((f64::from((n >> 16) & 255) / 255.0, f64::from((n >> 8) & 255) / 255.0, f64::from(n & 255) / 255.0))
}

fn rgb_to_hsl((r, g, b): (f64, f64, f64)) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = f64::midpoint(max, min);
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    #[expect(clippy::float_cmp, reason = "max is one of r, g, b exactly")]
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_to_hex((h, s, l): (f64, f64, f64)) -> String {
    fn hue(p: f64, q: f64, mut t: f64) -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    }
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        (hue(p, q, h + 1.0 / 3.0), hue(p, q, h), hue(p, q, h - 1.0 / 3.0))
    };
    let to = |x: f64| (x * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", to(r), to(g), to(b))
}

/// WCAG relative luminance of an sRGB colour (0 black … 1 white).
fn luminance((r, g, b): (f64, f64, f64)) -> f64 {
    let lin = |c: f64| if c <= 0.039_28 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// The lowest luminance a name may have: 4.5:1 contrast (WCAG AA) against the dark message
/// backgrounds. HSL lightness alone is not enough, since pure blue at 55 % lightness is
/// still darker than yellow at 30 %.
const MIN_LUMINANCE: f64 = 0.2;

/// A username colour that stays readable on a dark, see-through background: as light as
/// `min_lightness` at least, and lighter still until it has enough contrast.
pub fn readable_color(color: &str, login: &str, min_lightness: f64) -> String {
    let rgb = hex_to_rgb(color).or_else(|| hex_to_rgb(default_color_for(login))).unwrap_or((0.5, 0.5, 0.5));
    let (h, s, mut l) = rgb_to_hsl(rgb);
    if l < min_lightness {
        l = min_lightness;
    }
    while l < 0.97 && luminance(hex_to_rgb(&hsl_to_hex((h, s, l))).unwrap_or(rgb)) < MIN_LUMINANCE {
        l += 0.01;
    }
    hsl_to_hex((h, s, l))
}

pub fn readable(color: &str, login: &str) -> String {
    readable_color(color, login, 0.55)
}

// ------------------------------------------------------------------ emotes / tokenizing

pub fn twitch_emote_url(id: &str, scale: &str) -> String {
    format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/{scale}")
}

pub fn twitch_emote(id: &str, name: &str, scope: EmoteScope) -> Emote {
    Emote {
        name: name.to_string(),
        id: id.to_string(),
        url: twitch_emote_url(id, "1.0"),
        url2x: twitch_emote_url(id, "2.0"),
        provider: "twitch".into(),
        zero_width: false,
        scope,
    }
}

static MENTION_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^@([A-Za-z0-9_]{2,25})([,.:!?]*)$"));

/// Turn chat text into parts. `ranges` come from the Twitch `emotes` tag (code point indices),
/// `named` resolves emotes by exact word (7TV/BTTV/FFZ, or Twitch emotes for own messages).
pub fn tokenize(text: &str, ranges: &[EmoteRange], named: &HashMap<String, Emote>) -> Vec<Part> {
    let chars: Vec<char> = text.chars().collect();
    let mut parts = vec![];
    let mut cursor = 0;
    for r in ranges {
        if r.start < cursor || r.end >= chars.len() {
            continue;
        }
        if r.start > cursor {
            push_words(&mut parts, &chars[cursor..r.start].iter().collect::<String>(), named);
        }
        let name: String = chars[r.start..=r.end].iter().collect();
        parts.push(twitch_emote(&r.id, &name, EmoteScope::Global).part());
        cursor = r.end + 1;
    }
    if cursor < chars.len() {
        push_words(&mut parts, &chars[cursor..].iter().collect::<String>(), named);
    }
    merge_text(parts)
}

fn push_words(parts: &mut Vec<Part>, segment: &str, named: &HashMap<String, Emote>) {
    // Split while keeping whitespace runs so spacing survives.
    let mut word = String::new();
    let mut space = String::new();
    let flush_word = |parts: &mut Vec<Part>, w: &mut String| {
        if w.is_empty() {
            return;
        }
        if let Some(e) = named.get(w.as_str()) {
            parts.push(e.part());
        } else if let Some(c) = MENTION_RE.captures(w) {
            parts.push(Part::Mention { text: format!("@{}", &c[1]), login: c[1].to_lowercase() });
            if !c[2].is_empty() {
                parts.push(Part::text(&c[2]));
            }
        } else {
            parts.push(Part::text(w.clone()));
        }
        w.clear();
    };
    for ch in segment.chars() {
        if ch.is_whitespace() {
            flush_word(parts, &mut word);
            space.push(ch);
        } else {
            if !space.is_empty() {
                parts.push(Part::text(std::mem::take(&mut space)));
            }
            word.push(ch);
        }
    }
    flush_word(parts, &mut word);
    if !space.is_empty() {
        parts.push(Part::text(space));
    }
}

fn merge_text(parts: Vec<Part>) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::with_capacity(parts.len());
    for p in parts {
        if let (Part::Text { text }, Some(Part::Text { text: last })) = (&p, out.last_mut()) {
            last.push_str(text);
            continue;
        }
        out.push(p);
    }
    out
}

/// True when `text` mentions `login` as a whole word (with or without @).
pub fn mentions(text: &str, login: &str) -> bool {
    // Runs for every chat message, so no regex: Twitch logins are ASCII, compare bytes.
    let (hay, needle) = (text.as_bytes(), login.as_bytes());
    if needle.is_empty() || hay.len() < needle.len() {
        return false;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    (0..=hay.len() - needle.len()).any(|i| {
        hay[i..i + needle.len()].eq_ignore_ascii_case(needle) && (i == 0 || !word(hay[i - 1])) && hay.get(i + needle.len()).is_none_or(|b| !word(*b))
    })
}

/// Builds message parts, joining neighbouring text.
#[derive(Default)]
pub struct Parts(Vec<Part>);

impl Parts {
    pub fn text(&mut self, t: &str) {
        if t.is_empty() {
            return;
        }
        if let Some(Part::Text { text }) = self.0.last_mut() {
            text.push_str(t);
        } else {
            self.0.push(Part::text(t));
        }
    }

    pub fn push(&mut self, p: Part) {
        self.0.push(p);
    }

    pub fn done(self) -> Vec<Part> {
        self.0
    }
}

/// Walk `content` through the matches of `re`: `on_match` gets each match, the text between
/// them goes into the parts as it is.
pub fn split_by(content: &str, re: &Regex, mut on_match: impl FnMut(&regex::Captures, &mut Parts)) -> Vec<Part> {
    let mut parts = Parts::default();
    let mut last = 0;
    for c in re.captures_iter(content) {
        let Some(m) = c.get(0) else { continue };
        parts.text(content.get(last..m.start()).unwrap_or_default());
        on_match(&c, &mut parts);
        last = m.end();
    }
    parts.text(content.get(last..).unwrap_or_default());
    parts.done()
}

/// Kick sends emotes inline as "[emote:37226:KEKW]".
pub fn tokenize_kick(content: &str) -> Vec<Part> {
    static RE: LazyLock<Regex> = LazyLock::new(|| re(r"\[emote:(\d+):([^\]]*)\]"));
    split_by(content, &RE, |c, parts| {
        let (id, name) = (c.get(1).map_or("", |m| m.as_str()), c.get(2).map_or("", |m| m.as_str()));
        let name = if name.is_empty() { "emote" } else { name };
        parts.push(Part::Emote { name: name.into(), url: format!("https://files.kick.com/emotes/{id}/fullsize"), url2x: String::new(), provider: "kick".into(), zero_width: false });
    })
}

/// Split `content` at the matches of `re` that `emote` knows: it gets the matched text
/// and returns the emote's name and image URL. Unknown matches stay text.
pub fn tokenize_by(content: &str, re: &Regex, provider: &str, emote: impl Fn(&str) -> Option<(String, String)>) -> Vec<Part> {
    split_by(content, re, |c, parts| {
        let whole = c.get(0).map_or("", |m| m.as_str());
        match emote(whole) {
            Some((name, url)) => parts.push(Part::Emote { name, url, url2x: String::new(), provider: provider.into(), zero_width: false }),
            None => parts.text(whole),
        }
    })
}

/// 12345 → "12,345".
pub fn group_digits(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

pub fn strip_kick_emotes(content: &str) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| re(r"\[emote:\d+:([^\]]*)\]"));
    RE.replace_all(content, "$1").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(p: &[Part]) -> Vec<&'static str> {
        p.iter()
            .map(|x| match x {
                Part::Text { .. } => "text",
                Part::Emote { .. } => "emote",
                Part::Mention { .. } => "mention",
            })
            .collect()
    }

    #[test]
    fn code_point_ranges() {
        let parts = tokenize("😀 Kappa hi", &[EmoteRange { id: "25".into(), start: 2, end: 6 }], &HashMap::new());
        assert_eq!(kinds(&parts), vec!["text", "emote", "text"]);
        assert_eq!(parts[0], Part::text("😀 "));
        assert_eq!(parts[2], Part::text(" hi"));
    }

    #[test]
    fn named_mentions_spacing() {
        let mut named = HashMap::new();
        named.insert("KEKW".to_string(), Emote { name: "KEKW".into(), id: "1".into(), url: "u".into(), url2x: "u2".into(), provider: "7tv".into(), zero_width: false, scope: EmoteScope::Global });
        let parts = tokenize("@Snake_1, KEKW  lol", &[], &named);
        assert_eq!(kinds(&parts), vec!["mention", "text", "emote", "text"]);
        assert_eq!(parts[1], Part::text(", "));
        assert_eq!(parts[3], Part::text("  lol"));
    }

    #[test]
    fn mention_detection() {
        assert!(mentions("hey @SnakeTech!", "snaketech"));
        assert!(mentions("snaketech hi", "snaketech"));
        assert!(!mentions("snaketechfan", "snaketech"));
        assert!(!mentions("xsnaketech", "snaketech"));
        assert!(!mentions("snake_tech", "snake"));
        assert!(mentions("läuft, SNAKETECH?", "snaketech"));
        assert!(mentions("(snaketech)", "snaketech"));
        assert!(!mentions("", "snaketech"));
        assert!(!mentions("hi", ""));
    }

    #[test]
    fn colors() {
        assert_eq!(readable("#FFFFFF", "x"), "#FFFFFF");
        assert_ne!(readable("#000080", "x"), "#000080");
        // Dark blues and purples Twitch allows get light enough to read (4.5:1 on black).
        for dark in ["#0000FF", "#4B0082", "#8A2BE2", "#000080", "#1E1E1E"] {
            let l = luminance(hex_to_rgb(&readable(dark, "x")).unwrap());
            assert!(l >= MIN_LUMINANCE, "{dark} → {} ({l})", readable(dark, "x"));
        }
        // Colours that are already readable keep their look.
        assert_eq!(readable("#FF7F50", "x"), "#FF7F50");
        assert!(readable("", "someone").starts_with('#'));
    }

    #[test]
    fn emotes_by_name() {
        let re = re(r"\{:[^:{}]+:\}");
        let p = tokenize_by("a {:smile:} b {:nope:} c", &re, "chzzk", |m| (m == "{:smile:}").then(|| ("smile".into(), "u".into())));
        assert_eq!(kinds(&p), vec!["text", "emote", "text"]);
        assert_eq!(p[2], Part::text(" b {:nope:} c"));
        assert_eq!(kinds(&tokenize_by("{:smile:}", &re, "chzzk", |_| Some(("s".into(), "u".into())))), vec!["emote"]);
    }

    #[test]
    fn kick_emotes() {
        let p = tokenize_kick("hi [emote:37226:KEKW] there");
        assert_eq!(kinds(&p), vec!["text", "emote", "text"]);
        assert_eq!(strip_kick_emotes("a [emote:1:EZ] b"), "a EZ b");
    }
}
