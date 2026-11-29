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
    let mut classes = Map::new();
    classes.insert("text-shadow".into(), t["textShadow"].clone());
    classes.insert("top-to-bottom".into(), t["topToBottom"].clone());
    classes.insert("name-colon".into(), t["nameColon"].clone());
    classes.insert("avatars".into(), t["avatars"].clone());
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
    }
}
