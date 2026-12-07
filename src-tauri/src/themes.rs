//! Overlay themes. Built-ins are read-only; users duplicate one to edit it and can
//! export/import themes as JSON files.

use crate::text::re;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;
use ts_rs::TS;

/// How many own themes are kept.
pub const MAX_THEMES: usize = 50;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub built_in: bool,
    pub font_family: String,
    pub font_size: f64,
    pub line_height: f64,
    pub message_background: String,
    pub message_padding: f64,
    pub message_radius: f64,
    pub message_spacing: f64,
    pub text_color: String,
    pub text_weight: f64,
    pub text_shadow: bool,
    pub top_to_bottom: bool,
    pub name_weight: f64,
    pub name_colon: bool,
    pub badge_size: f64,
    pub emote_size: f64,
    pub avatars: bool,
    pub avatar_size: f64,
    pub border_color: String,
    pub border_width: f64,
    pub accent_bar: bool,
    pub glow: bool,
    pub text_outline: bool,
    pub name_on_own_line: bool,
    pub name_pill: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            id: "default".into(),
            name: "Default".into(),
            built_in: true,
            font_family: "Segoe UI".into(),
            font_size: 15.0,
            line_height: 1.45,
            message_background: "rgba(14, 14, 16, 0.35)".into(),
            message_padding: 4.0,
            message_radius: 6.0,
            message_spacing: 3.0,
            text_color: "#f4f4f5".into(),
            text_weight: 400.0,
            text_shadow: true,
            top_to_bottom: false,
            name_weight: 700.0,
            name_colon: true,
            badge_size: 18.0,
            emote_size: 28.0,
            avatars: false,
            avatar_size: 22.0,
            border_color: "rgba(255, 255, 255, 0)".into(),
            border_width: 0.0,
            accent_bar: false,
            glow: false,
            text_outline: false,
            name_on_own_line: false,
            name_pill: false,
        }
    }
}

/// The number fields with their range; the theme editor reads these too.
const RANGES: [(&str, f64, f64); 11] = [
    ("fontSize", 9.0, 48.0),
    ("lineHeight", 1.0, 2.5),
    ("messagePadding", 0.0, 30.0),
    ("messageRadius", 0.0, 30.0),
    ("messageSpacing", 0.0, 30.0),
    ("textWeight", 100.0, 900.0),
    ("nameWeight", 100.0, 900.0),
    ("badgeSize", 8.0, 48.0),
    ("emoteSize", 12.0, 112.0),
    ("avatarSize", 12.0, 64.0),
    ("borderWidth", 0.0, 6.0),
];
const COLORS: [&str; 3] = ["messageBackground", "textColor", "borderColor"];
/// Not editable as theme fields.
const META: [&str; 3] = ["id", "name", "builtIn"];

/// Field metadata for the theme editor in the settings page.
pub fn fields_json() -> Value {
    let Value::Object(defaults) = json!(Theme::default()) else { return json!({}) };
    let fields = defaults.into_iter().filter(|(k, _)| !META.contains(&k.as_str())).map(|(k, d)| {
        let ty = match &d {
            Value::Bool(_) => json!({ "type": "boolean" }),
            Value::Number(_) => RANGES.iter().find(|r| r.0 == k).map_or(json!({ "type": "number" }), |(_, min, max)| json!({ "type": "number", "min": min, "max": max })),
            _ if COLORS.contains(&k.as_str()) => json!({ "type": "color" }),
            _ => json!({ "type": "string" }),
        };
        let mut f = ty;
        f["default"] = d;
        (k, f)
    });
    Value::Object(fields.collect::<Map<_, _>>())
}

fn built_in(id: &str, name: &str, overrides: &Value) -> Theme {
    let mut v = json!(Theme::default());
    crate::settings::deep_merge(&mut v, overrides);
    v["id"] = json!(id);
    v["name"] = json!(name);
    serde_json::from_value(v).unwrap_or_default()
}

pub static BUILT_IN: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    vec![
        Theme::default(),
        built_in("compact", "Compact", &json!({ "fontSize": 13, "lineHeight": 1.3, "messageBackground": "rgba(0, 0, 0, 0)", "messagePadding": 1, "messageRadius": 0, "messageSpacing": 1, "badgeSize": 14, "emoteSize": 22 })),
        built_in("bubble", "Bubble", &json!({ "fontSize": 15, "messageBackground": "rgba(24, 24, 32, 0.72)", "messagePadding": 9, "messageRadius": 16, "messageSpacing": 6, "textShadow": false, "avatars": true, "avatarSize": 26, "nameColon": false, "emoteSize": 30 })),
        // Close to Twitch's own dark chat: Inter at 13 px, flat rows, no shadow.
        built_in("twitch", "Twitch", &json!({ "fontFamily": "Inter", "fontSize": 13, "lineHeight": 1.55, "messageBackground": "rgba(24, 24, 27, 0.88)", "messagePadding": 3, "messageRadius": 0, "messageSpacing": 0, "textColor": "#efeff1", "textShadow": false, "badgeSize": 18, "emoteSize": 28 })),
        built_in("glass", "Glass", &json!({ "messageBackground": "rgba(255, 255, 255, 0.12)", "borderColor": "rgba(255, 255, 255, 0.28)", "borderWidth": 1, "messagePadding": 7, "messageRadius": 12, "messageSpacing": 5, "textColor": "#ffffff" })),
        built_in("cards", "Cards", &json!({ "messageBackground": "rgba(18, 18, 24, 0.8)", "messagePadding": 7, "messageRadius": 8, "messageSpacing": 6, "textShadow": false, "accentBar": true, "nameOnOwnLine": true, "nameColon": false, "avatars": true, "avatarSize": 22 })),
        built_in("pill", "Name Tags", &json!({ "messageBackground": "rgba(14, 14, 18, 0.62)", "messagePadding": 6, "messageRadius": 14, "messageSpacing": 5, "textShadow": false, "namePill": true, "nameColon": false })),
        built_in("outline", "Outline", &json!({ "fontSize": 16, "messageBackground": "rgba(0, 0, 0, 0)", "messagePadding": 1, "messageRadius": 0, "messageSpacing": 2, "textWeight": 600, "nameWeight": 800, "textShadow": false, "textOutline": true })),
        built_in("neon", "Neon", &json!({ "messageBackground": "rgba(10, 6, 24, 0.78)", "borderColor": "rgba(255, 255, 255, 0.12)", "borderWidth": 1, "messagePadding": 6, "messageRadius": 10, "messageSpacing": 6, "textShadow": false, "glow": true })),
        built_in("terminal", "Terminal", &json!({ "fontFamily": "Consolas", "fontSize": 14, "lineHeight": 1.4, "messageBackground": "rgba(0, 0, 0, 0.78)", "messagePadding": 2, "messageRadius": 0, "messageSpacing": 0, "textColor": "#4ade80", "textShadow": false, "nameWeight": 700, "badgeSize": 16, "emoteSize": 24 })),
        built_in("large", "Large", &json!({ "fontSize": 21, "lineHeight": 1.4, "messageBackground": "rgba(14, 14, 16, 0.55)", "messagePadding": 6, "messageRadius": 8, "messageSpacing": 5, "textWeight": 500, "badgeSize": 24, "emoteSize": 40 })),
    ]
});

static COLOR_RE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(#[0-9a-f]{3,8}|rgba?\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*(,\s*(0|1|0?\.\d+)\s*)?\))$"));
static FONT_RE: LazyLock<Regex> = LazyLock::new(|| re(r#"^[\w \-'"]{1,60}$"#));
static ID_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z0-9_-]{1,40}$"));

fn matches(re: &Regex, s: &str) -> bool {
    re.is_match(s)
}

/// Clean up a user theme: clamp numbers, reject anything that could smuggle CSS.
pub fn sanitize_theme(v: &Value) -> Theme {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        for (k, min, max) in RANGES {
            if let Some(n) = o.get(k).and_then(Value::as_f64) {
                o.insert(k.into(), json!(n.clamp(min, max)));
            }
        }
        for k in COLORS {
            if !o.get(k).and_then(Value::as_str).is_some_and(|c| matches(&COLOR_RE, c.trim())) {
                o.remove(k);
            }
        }
    }
    let d = Theme::default();
    let mut t: Theme = crate::settings::lenient(&v);
    t.built_in = false;
    t.message_background = t.message_background.trim().into();
    t.text_color = t.text_color.trim().into();
    t.border_color = t.border_color.trim().into();
    t.font_family = Some(t.font_family.trim()).filter(|f| matches(&FONT_RE, f)).map_or(d.font_family, |f| f.replace(['\'', '"'], ""));
    t.name = t.name.trim().chars().take(40).collect();
    if t.name.is_empty() || v.get("name").is_none() {
        t.name = crate::i18n::t("theme.defaultName", &[]);
    }
    let given = v.get("id").and_then(Value::as_str).filter(|id| matches(&ID_RE, id));
    t.id = match given {
        Some(id) if BUILT_IN.iter().any(|b| b.id == id) => format!("custom-{id}-{}", fastrand::u32(..)),
        Some(id) => id.into(),
        None => new_id(),
    };
    t
}

/// Own themes in the settings: each cleaned up, at most `MAX_THEMES`.
pub fn deserialize_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Theme>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(v.as_array().map(|a| a.iter().take(MAX_THEMES).map(sanitize_theme).collect()).unwrap_or_default())
}

pub fn new_id() -> String {
    format!("custom-{:x}{:x}", chrono::Utc::now().timestamp_millis(), fastrand::u16(..))
}

pub fn find_theme(id: &str, user: &[Theme]) -> Theme {
    BUILT_IN.iter().chain(user).find(|t| t.id == id).cloned().unwrap_or_default()
}

#[derive(Serialize)]
pub struct ThemeCss {
    pub vars: Map<String, Value>,
    pub classes: Map<String, Value>,
}

/// CSS custom properties + body classes for a theme.
pub fn theme_css(t: &Theme) -> ThemeCss {
    let px = |n: f64| json!(format!("{n}px"));
    let vars = [
        ("--font", json!(format!("'{}', 'Segoe UI', system-ui, sans-serif", t.font_family))),
        ("--font-size", px(t.font_size)),
        ("--line-height", json!(t.line_height.to_string())),
        ("--msg-bg", json!(t.message_background)),
        ("--msg-pad", px(t.message_padding)),
        ("--msg-radius", px(t.message_radius)),
        ("--msg-gap", px(t.message_spacing)),
        ("--text", json!(t.text_color)),
        ("--text-weight", json!(t.text_weight.to_string())),
        ("--name-weight", json!(t.name_weight.to_string())),
        ("--badge-h", px(t.badge_size)),
        ("--emote-h", px(t.emote_size)),
        ("--avatar", px(t.avatar_size)),
        ("--msg-border", json!(t.border_color)),
        ("--msg-border-w", px(t.border_width)),
    ];
    let classes = [
        ("text-shadow", t.text_shadow),
        ("top-to-bottom", t.top_to_bottom),
        ("name-colon", t.name_colon),
        ("avatars", t.avatars),
        ("accent-bar", t.accent_bar),
        ("glow", t.glow),
        ("text-outline", t.text_outline),
        ("name-own-line", t.name_on_own_line),
        ("name-pill", t.name_pill),
    ];
    ThemeCss { vars: vars.into_iter().map(|(k, v)| (k.into(), v)).collect(), classes: classes.into_iter().map(|(k, v)| (k.into(), json!(v))).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_rejects_injection_and_clamps() {
        let t = sanitize_theme(&json!({ "name": "X", "fontSize": 999, "messageBackground": "red; background:url(x)", "fontFamily": "Arial", "textShadow": "yes" }));
        assert!((t.font_size - 48.0).abs() < f64::EPSILON);
        assert_eq!(t.message_background, BUILT_IN[0].message_background);
        assert_eq!(t.font_family, "Arial");
        assert!(t.text_shadow);
        assert!(!t.built_in);
        assert_ne!(sanitize_theme(&json!({ "id": "default" })).id, "default");
    }

    #[test]
    fn find_and_css() {
        assert_eq!(find_theme("bubble", &[]).name, "Bubble");
        assert_eq!(find_theme("missing", &[]).id, "default");
        let css = theme_css(&find_theme("compact", &[]));
        assert_eq!(css.vars["--font-size"], json!("13px"));
        assert_eq!(css.classes["avatars"], json!(false));
        let cards = theme_css(&find_theme("cards", &[]));
        assert_eq!(cards.classes["name-own-line"], json!(true));
        assert_eq!(cards.vars["--msg-border-w"], json!("0px"));
    }

    #[test]
    fn built_ins_are_unique_and_survive_their_sanitizer() {
        let mut ids = std::collections::HashSet::new();
        for t in BUILT_IN.iter() {
            assert!(ids.insert(t.id.clone()), "duplicate id {}", t.id);
            assert!(t.built_in);
            // Duplicating a built-in must not alter it.
            let clean = sanitize_theme(&json!(t));
            assert_eq!(Theme { id: t.id.clone(), built_in: true, ..clean }, *t, "{}", t.id);
        }
        assert_eq!(fields_json()["fontSize"], json!({ "type": "number", "min": 9.0, "max": 48.0, "default": 15.0 }));
        assert_eq!(fields_json()["textColor"]["type"], json!("color"));
    }
}
