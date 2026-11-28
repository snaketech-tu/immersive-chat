//! Minimal parser for Twitch IRC (RFC 1459 + IRCv3 message tags).

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct IrcMessage {
    pub tags: HashMap<String, String>,
    pub prefix: Option<String>,
    pub nick: Option<String>,
    pub command: String,
    pub params: Vec<String>,
}

impl IrcMessage {
    pub fn tag(&self, k: &str) -> &str {
        self.tags.get(k).map(String::as_str).unwrap_or("")
    }
    pub fn param(&self, i: usize) -> &str {
        self.params.get(i).map(String::as_str).unwrap_or("")
    }
}

pub fn unescape_tag(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            None => break, // lone trailing backslash is dropped
            Some(':') => out.push(';'),
            Some('s') => out.push(' '),
            Some('\\') => out.push('\\'),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some(o) => out.push(o),
        }
    }
    out
}

pub fn escape_tag(v: &str) -> String {
    v.replace('\\', "\\\\").replace(';', "\\:").replace(' ', "\\s").replace('\r', "\\r").replace('\n', "\\n")
}

pub fn parse_line(line: &str) -> Option<IrcMessage> {
    let mut rest = line;
    let mut tags = HashMap::new();
    if let Some(r) = rest.strip_prefix('@') {
        let (raw, after) = r.split_once(' ')?;
        for part in raw.split(';').filter(|p| !p.is_empty()) {
            match part.split_once('=') {
                Some((k, v)) => tags.insert(k.to_string(), unescape_tag(v)),
                None => tags.insert(part.to_string(), String::new()),
            };
        }
        rest = after;
    }
    rest = rest.trim_start_matches(' ');
    let mut prefix = None;
    let mut nick = None;
    if let Some(r) = rest.strip_prefix(':') {
        let (p, after) = r.split_once(' ')?;
        nick = match p.split_once('!') {
            Some((n, _)) => Some(n.to_string()),
            None if !p.contains('.') => Some(p.to_string()),
            None => None,
        };
        prefix = Some(p.to_string());
        rest = after;
    }
    rest = rest.trim_start_matches(' ');
    let (command, mut rest) = match rest.split_once(' ') {
        Some((c, r)) => (c, r),
        None => (rest, ""),
    };
    if command.is_empty() {
        return None;
    }
    let mut params = vec![];
    loop {
        rest = rest.trim_start_matches(' ');
        if rest.is_empty() {
            break;
        }
        if let Some(trailing) = rest.strip_prefix(':') {
            params.push(trailing.to_string());
            break;
        }
        match rest.split_once(' ') {
            Some((p, r)) => {
                params.push(p.to_string());
                rest = r;
            }
            None => {
                params.push(rest.to_string());
                break;
            }
        }
    }
    Some(IrcMessage { tags, prefix, nick, command: command.to_ascii_uppercase(), params })
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmoteRange {
    pub id: String,
    pub start: usize,
    pub end: usize,
}

/// "25:0-4,12-16/1902:6-10" → ranges sorted by start. Indices are Unicode code points.
pub fn parse_emotes_tag(tag: &str) -> Vec<EmoteRange> {
    let mut out = vec![];
    for group in tag.split('/') {
        let Some((id, ranges)) = group.split_once(':') else { continue };
        for r in ranges.split(',') {
            if let Some((a, b)) = r.split_once('-') {
                if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    if b >= a {
                        out.push(EmoteRange { id: id.to_string(), start: a, end: b });
                    }
                }
            }
        }
    }
    out.sort_by_key(|r| r.start);
    out
}

/// "broadcaster/1,subscriber/12" → [(set, version)]
pub fn parse_badges_tag(tag: &str) -> Vec<(String, String)> {
    tag.split(',')
        .filter(|b| !b.is_empty())
        .map(|b| match b.split_once('/') {
            Some((s, v)) => (s.to_string(), v.to_string()),
            None => (b.to_string(), String::new()),
        })
        .collect()
}

/// Strip the CTCP ACTION wrapper used by /me.
pub fn parse_action(text: &str) -> (bool, String) {
    if let Some(r) = text.strip_prefix("\u{1}ACTION ") {
        return (true, r.strip_suffix('\u{1}').unwrap_or(r).to_string());
    }
    (false, text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privmsg_with_tags() {
        let m = parse_line("@badge-info=;badges=broadcaster/1;display-name=Snake;emotes=25:0-4 :snake!snake@snake.tmi.twitch.tv PRIVMSG #chan :Kappa hello world").unwrap();
        assert_eq!(m.command, "PRIVMSG");
        assert_eq!(m.nick.as_deref(), Some("snake"));
        assert_eq!(m.params, vec!["#chan", "Kappa hello world"]);
        assert_eq!(m.tag("display-name"), "Snake");
        assert_eq!(m.tag("badge-info"), "");
    }

    #[test]
    fn ping_and_server_prefix() {
        assert_eq!(parse_line("PING :tmi.twitch.tv").unwrap().params, vec!["tmi.twitch.tv"]);
        let m = parse_line(":tmi.twitch.tv 001 justinfan1 :Welcome").unwrap();
        assert_eq!(m.nick, None);
        assert_eq!(m.command, "001");
    }

    #[test]
    fn tag_escaping() {
        let raw = "a;b c\\d\r\n";
        assert_eq!(unescape_tag(&escape_tag(raw)), raw);
        assert_eq!(unescape_tag("trailing\\"), "trailing");
        assert_eq!(unescape_tag("x\\y"), "xy");
    }

    #[test]
    fn emotes_badges_action() {
        let r = parse_emotes_tag("25:6-10/1902:0-4");
        assert_eq!(r[0], EmoteRange { id: "1902".into(), start: 0, end: 4 });
        assert!(parse_emotes_tag("25:5-2").is_empty());
        assert_eq!(parse_badges_tag("subscriber/12"), vec![("subscriber".into(), "12".into())]);
        assert_eq!(parse_action("\u{1}ACTION waves\u{1}"), (true, "waves".into()));
        assert_eq!(parse_action("hi"), (false, "hi".into()));
    }
}
