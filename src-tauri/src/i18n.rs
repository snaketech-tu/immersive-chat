//! Texts in German and English (i18n.json). The pages get the whole table; the Rust side
//! uses `t` for everything it shows itself: tray, overlay notices and error messages.

use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

static STRINGS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("i18n.json")).expect("i18n.json"));
/// The language chosen in the settings. German is the default, like in the settings.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn strings() -> &'static Value {
    &STRINGS
}

pub fn set_lang(lang: &str) {
    ENGLISH.store(lang == "en", Ordering::Relaxed);
}

pub fn lang() -> &'static str {
    if ENGLISH.load(Ordering::Relaxed) {
        "en"
    } else {
        "de"
    }
}

/// The text for `key` in the current language, with `{name}` placeholders filled in.
pub fn t(key: &str, vars: &[(&str, &str)]) -> String {
    t_in(lang(), key, vars)
}

pub fn t_in(lang: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let s = STRINGS[lang][key].as_str().or_else(|| STRINGS["de"][key].as_str()).unwrap_or(key).to_string();
    vars.iter().fold(s, |acc, (k, v)| acc.replace(&format!("{{{k}}}"), v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_have_the_same_keys() {
        let keys = |l: &str| STRINGS[l].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys("de"), keys("en"));
    }

    #[test]
    fn fills_placeholders_and_falls_back() {
        assert_eq!(t_in("en", "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed gifted 2 subs");
        assert_eq!(t_in("de", "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed hat 2 Abos verschenkt");
        assert_eq!(t_in("fr", "send.empty", &[]), "Leere Nachricht.");
        assert_eq!(t_in("en", "no.such.key", &[]), "no.such.key");
    }
}
