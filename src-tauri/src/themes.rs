//! Overlay themes. Built-ins are read-only; users duplicate one to edit it and can
//! export/import themes as JSON files.

use regex::Regex;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub enum FieldType {
    Str,
    Num(f64, f64),
    Bool,
    Color,
}

pub struct Field {
    pub key: &'static str,
    pub ty: FieldType,
    pub default: fn() -> Value,
}

macro_rules! field {
    ($k:literal, $t:expr, $d:expr) => {
        Field { key: $k, ty: $t, default: || json!($d) }
    };
}

pub static FIELDS: LazyLock<Vec<Field>> = LazyLock::new(|| {
    use FieldType::*;
    vec![
        field!("fontFamily", Str, "Segoe UI"),
        field!("fontSize", Num(9.0, 48.0), 15),
        field!("lineHeight", Num(1.0, 2.5), 1.45),
        field!("messageBackground", Color, "rgba(14, 14, 16, 0.35)"),
        field!("messagePadding", Num(0.0, 30.0), 4),
        field!("messageRadius", Num(0.0, 30.0), 6),
        field!("messageSpacing", Num(0.0, 30.0), 3),
        field!("textColor", Color, "#f4f4f5"),
        field!("textWeight", Num(100.0, 900.0), 400),
        field!("textShadow", Bool, true),
        field!("topToBottom", Bool, false),
        field!("nameWeight", Num(100.0, 900.0), 700),
        field!("nameColon", Bool, true),
        field!("badgeSize", Num(8.0, 48.0), 18),
        field!("emoteSize", Num(12.0, 112.0), 28),
        field!("avatars", Bool, false),
        field!("avatarSize", Num(12.0, 64.0), 22),
        field!("borderColor", Color, "rgba(255, 255, 255, 0)"),
        field!("borderWidth", Num(0.0, 6.0), 0),
        field!("accentBar", Bool, false),
        field!("glow", Bool, false),
        field!("textOutline", Bool, false),
        field!("nameOnOwnLine", Bool, false),
        field!("namePill", Bool, false),
    ]
});

/// Field metadata for the theme editor in the settings page.
pub fn fields_json() -> Value {
    let mut m = Map::new();
    for f in FIELDS.iter() {
        let v = match f.ty {
            FieldType::Str => json!({ "type": "string", "default": (f.default)() }),
            FieldType::Bool => json!({ "type": "boolean", "default": (f.default)() }),
            FieldType::Color => json!({ "type": "color", "default": (f.default)() }),
            FieldType::Num(min, max) => json!({ "type": "number", "min": min, "max": max, "default": (f.default)() }),
        };
        m.insert(f.key.into(), v);
    }
    Value::Object(m)
}

fn base() -> Map<String, Value> {
    FIELDS.iter().map(|f| (f.key.to_string(), (f.default)())).collect()
}

fn built_in(id: &str, name: &str, overrides: Value) -> Value {
    let mut m = base();
    m.insert("id".into(), json!(id));
    m.insert("name".into(), json!(name));
    m.insert("builtIn".into(), json!(true));
    if let Value::Object(o) = overrides {
        m.extend(o);
    }
    Value::Object(m)
}

pub static BUILT_IN: LazyLock<Vec<Value>> = LazyLock::new(|| {
    vec![
        built_in("default", "Default", json!({})),
        built_in(
            "compact",
            "Compact",
            json!({ "fontSize": 13, "lineHeight": 1.3, "messageBackground": "rgba(0, 0, 0, 0)", "messagePadding": 1,
                    "messageRadius": 0, "messageSpacing": 1, "badgeSize": 14, "emoteSize": 22 }),
        ),
        built_in(
            "bubble",
            "Bubble",
            json!({ "fontSize": 15, "messageBackground": "rgba(24, 24, 32, 0.72)", "messagePadding": 9, "messageRadius": 16,
                    "messageSpacing": 6, "textShadow": false, "avatars": true, "avatarSize": 26, "nameColon": false, "emoteSize": 30 }),
        ),
        // Close to Twitch's own dark chat: Inter at 13 px, flat rows, no shadow.
        built_in(
            "twitch",
            "Twitch",
            json!({ "fontFamily": "Inter", "fontSize": 13, "lineHeight": 1.55, "messageBackground": "rgba(24, 24, 27, 0.88)",
                    "messagePadding": 3, "messageRadius": 0, "messageSpacing": 0, "textColor": "#efeff1", "textShadow": false,
                    "badgeSize": 18, "emoteSize": 28 }),
        ),
        built_in(
            "glass",
            "Glass",
            json!({ "messageBackground": "rgba(255, 255, 255, 0.12)", "borderColor": "rgba(255, 255, 255, 0.28)", "borderWidth": 1,
                    "messagePadding": 7, "messageRadius": 12, "messageSpacing": 5, "textColor": "#ffffff" }),
        ),
        built_in(
            "cards",
            "Cards",
            json!({ "messageBackground": "rgba(18, 18, 24, 0.8)", "messagePadding": 7, "messageRadius": 8, "messageSpacing": 6,
                    "textShadow": false, "accentBar": true, "nameOnOwnLine": true, "nameColon": false, "avatars": true, "avatarSize": 22 }),
        ),
        built_in(
            "pill",
            "Name Tags",
            json!({ "messageBackground": "rgba(14, 14, 18, 0.62)", "messagePadding": 6, "messageRadius": 14, "messageSpacing": 5,
                    "textShadow": false, "namePill": true, "nameColon": false }),
        ),
        built_in(
            "outline",
            "Outline",
            json!({ "fontSize": 16, "messageBackground": "rgba(0, 0, 0, 0)", "messagePadding": 1, "messageRadius": 0,
                    "messageSpacing": 2, "textWeight": 600, "nameWeight": 800, "textShadow": false, "textOutline": true }),
        ),
        built_in(
            "neon",
            "Neon",
            json!({ "messageBackground": "rgba(10, 6, 24, 0.78)", "borderColor": "rgba(255, 255, 255, 0.12)", "borderWidth": 1,
                    "messagePadding": 6, "messageRadius": 10, "messageSpacing": 6, "textShadow": false, "glow": true }),
        ),
        built_in(
            "terminal",
            "Terminal",
            json!({ "fontFamily": "Consolas", "fontSize": 14, "lineHeight": 1.4, "messageBackground": "rgba(0, 0, 0, 0.78)",
                    "messagePadding": 2, "messageRadius": 0, "messageSpacing": 0, "textColor": "#4ade80", "textShadow": false,
                    "nameWeight": 700, "badgeSize": 16, "emoteSize": 24 }),
        ),
        built_in(
            "large",
            "Large",
            json!({ "fontSize": 21, "lineHeight": 1.4, "messageBackground": "rgba(14, 14, 16, 0.55)", "messagePadding": 6,
                    "messageRadius": 8, "messageSpacing": 5, "textWeight": 500, "badgeSize": 24, "emoteSize": 40 }),
        ),
    ]
});

static COLOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(#[0-9a-f]{3,8}|rgba?\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*(,\s*(0|1|0?\.\d+)\s*)?\))$").unwrap()
});
static FONT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[\w \-'"]{1,60}$"#).unwrap());
static ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{1,40}$").unwrap());

/// Clean up a user theme: clamp numbers, reject anything that could smuggle CSS.
pub fn sanitize_theme(v: &Value) -> Value {
    let src = v.as_object().cloned().unwrap_or_default();
    let mut id = src.get("id").and_then(Value::as_str).filter(|s| ID_RE.is_match(s)).map(String::from).unwrap_or_else(new_id);
    if BUILT_IN.iter().any(|b| b["id"] == json!(id)) {
        id = format!("custom-{}-{}", id, fastrand::u32(..));
    }
    let name = src.get("name").and_then(Value::as_str).map(|s| s.trim().chars().take(40).collect::<String>()).filter(|s| !s.is_empty()).unwrap_or_else(|| crate::i18n::t("theme.defaultName", &[]));
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("name".into(), json!(name));
    out.insert("builtIn".into(), json!(false));
    for f in FIELDS.iter() {
        let val = src.get(f.key);
        let clean = match f.ty {
            FieldType::Num(min, max) => val.and_then(Value::as_f64).map(|n| json!(n.clamp(min, max))),
            FieldType::Bool => val.and_then(Value::as_bool).map(|b| json!(b)),
            FieldType::Color => val.and_then(Value::as_str).map(str::trim).filter(|s| COLOR_RE.is_match(s)).map(|s| json!(s)),
            FieldType::Str => val
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| FONT_RE.is_match(s))
                .map(|s| json!(s.replace(['\'', '"'], ""))),
        };
        out.insert(f.key.into(), clean.unwrap_or_else(f.default));
    }
    Value::Object(out)
}

pub fn new_id() -> String {
    format!("custom-{:x}{:x}", chrono::Utc::now().timestamp_millis(), fastrand::u16(..))
}

pub fn find_theme(id: &str, user: &[Value]) -> Value {
    BUILT_IN
        .iter()
        .chain(user.iter())
        .find(|t| t["id"] == json!(id))
        .cloned()
        .unwrap_or_else(|| BUILT_IN[0].clone())
}

#[derive(Serialize)]
pub struct ThemeCss {
    pub vars: Map<String, Value>,
    pub classes: Map<String, Value>,
}

/// CSS custom properties + body classes for a theme.
pub fn theme_css(t: &Value) -> ThemeCss {
    let s = |k: &str| t[k].as_str().unwrap_or_default().to_string();
    let n = |k: &str| t[k].as_f64().unwrap_or_default();
    let px = |k: &str| json!(format!("{}px", n(k)));
    let mut vars = Map::new();
    vars.insert("--font".into(), json!(format!("'{}', 'Segoe UI', system-ui, sans-serif", s("fontFamily"))));
    vars.insert("--font-size".into(), px("fontSize"));
    vars.insert("--line-height".into(), json!(n("lineHeight").to_string()));
    vars.insert("--msg-bg".into(), json!(s("messageBackground")));
    vars.insert("--msg-pad".into(), px("messagePadding"));
    vars.insert("--msg-radius".into(), px("messageRadius"));
    vars.insert("--msg-gap".into(), px("messageSpacing"));
    vars.insert("--text".into(), json!(s("textColor")));
    vars.insert("--text-weight".into(), json!(n("textWeight").to_string()));
    vars.insert("--name-weight".into(), json!(n("nameWeight").to_string()));
    vars.insert("--badge-h".into(), px("badgeSize"));
    vars.insert("--emote-h".into(), px("emoteSize"));
    vars.insert("--avatar".into(), px("avatarSize"));
    vars.insert("--msg-border".into(), json!(s("borderColor")));
    vars.insert("--msg-border-w".into(), px("borderWidth"));
    let mut classes = Map::new();
    classes.insert("text-shadow".into(), t["textShadow"].clone());
    classes.insert("top-to-bottom".into(), t["topToBottom"].clone());
    classes.insert("name-colon".into(), t["nameColon"].clone());
    classes.insert("avatars".into(), t["avatars"].clone());
    classes.insert("accent-bar".into(), t["accentBar"].clone());
    classes.insert("glow".into(), t["glow"].clone());
    classes.insert("text-outline".into(), t["textOutline"].clone());
    classes.insert("name-own-line".into(), t["nameOnOwnLine"].clone());
    classes.insert("name-pill".into(), t["namePill"].clone());
    ThemeCss { vars, classes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_rejects_injection_and_clamps() {
        let t = sanitize_theme(&json!({ "name": "X", "fontSize": 999, "messageBackground": "red; background:url(x)", "fontFamily": "Arial", "textShadow": "yes" }));
        assert_eq!(t["fontSize"], json!(48.0));
        assert_eq!(t["messageBackground"], BUILT_IN[0]["messageBackground"]);
        assert_eq!(t["fontFamily"], json!("Arial"));
        assert_eq!(t["textShadow"], json!(true));
        assert_eq!(t["builtIn"], json!(false));
        assert_ne!(sanitize_theme(&json!({ "id": "default" }))["id"], json!("default"));
    }

    #[test]
    fn find_and_css() {
        assert_eq!(find_theme("bubble", &[])["name"], json!("Bubble"));
        assert_eq!(find_theme("missing", &[])["id"], json!("default"));
        let css = theme_css(&find_theme("compact", &[]));
        assert_eq!(css.vars["--font-size"], json!("13px"));
        assert_eq!(css.classes["avatars"], json!(false));
        let cards = theme_css(&find_theme("cards", &[]));
        assert_eq!(cards.classes["name-own-line"], json!(true));
        assert_eq!(cards.vars["--msg-border-w"], json!("0px"));
    }

    #[test]
    fn built_ins_are_complete_and_unique() {
        let mut ids = std::collections::HashSet::new();
        for t in BUILT_IN.iter() {
            assert!(ids.insert(t["id"].as_str().unwrap().to_string()), "duplicate id {}", t["id"]);
            for f in FIELDS.iter() {
                assert!(t.get(f.key).is_some(), "{} misses {}", t["id"], f.key);
            }
            // A built-in must survive its own sanitizer unchanged, or duplicating it would alter it.
            let clean = sanitize_theme(t);
            for f in FIELDS.iter() {
                let (a, b) = (&t[f.key], &clean[f.key]);
                let same = a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(x, y)| x == y);
                assert!(same, "{}.{}: {a} vs {b}", t["id"], f.key);
            }
        }
    }
}
