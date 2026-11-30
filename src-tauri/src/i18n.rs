//! Texts in every app language. German and English live in i18n.json, the other languages
//! in one file each (i18n-<code>.json), so adding a language never touches the others.
//! The pages get the whole table; the Rust side uses `t` for everything it shows itself:
//! tray, overlay notices and error messages.

use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::LazyLock;

/// The app languages, as saved in the settings. The first one is the default.
pub const LANGUAGES: [&str; 5] = ["en", "de", "zh-CN", "ja", "ko"];

static STRINGS: LazyLock<Value> = LazyLock::new(|| {
    let mut all: Value = serde_json::from_str(include_str!("i18n.json")).expect("i18n.json");
    let more = [("zh-CN", include_str!("i18n-zh-CN.json")), ("ja", include_str!("i18n-ja.json")), ("ko", include_str!("i18n-ko.json"))];
    for (code, text) in more {
        all[code] = serde_json::from_str(text).expect(code);
    }
    all
});
/// The language chosen in the settings, as an index into `LANGUAGES`. English is the default.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn strings() -> &'static Value {
    &STRINGS
}

pub fn is_supported(lang: &str) -> bool {
    LANGUAGES.contains(&lang)
}

pub fn set_lang(lang: &str) {
    CURRENT.store(LANGUAGES.iter().position(|l| *l == lang).unwrap_or(0), Ordering::Relaxed);
}

pub fn lang() -> &'static str {
    LANGUAGES[CURRENT.load(Ordering::Relaxed)]
}

/// The Accept-Language header for web pages loaded in the current language.
pub fn accept_language() -> &'static str {
    accept_language_for(lang())
}

fn accept_language_for(lang: &str) -> &'static str {
    match lang {
        "de" => "de-DE,de;q=0.9,en;q=0.8",
        "zh-CN" => "zh-CN,zh;q=0.9,en;q=0.8",
        "ja" => "ja-JP,ja;q=0.9,en;q=0.8",
        "ko" => "ko-KR,ko;q=0.9,en;q=0.8",
        _ => "en-US,en;q=0.9",
    }
}

/// The text for `key` in the current language, with `{name}` placeholders filled in.
pub fn t(key: &str, vars: &[(&str, &str)]) -> String {
    t_in(lang(), key, vars)
}

pub fn t_in(lang: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let s = STRINGS[lang][key].as_str().or_else(|| STRINGS["en"][key].as_str()).unwrap_or(key).to_string();
    vars.iter().fold(s, |acc, (k, v)| acc.replace(&format!("{{{k}}}"), v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_the_same_keys() {
        let keys = |l: &str| STRINGS[l].as_object().unwrap_or_else(|| panic!("no texts for {l}")).keys().cloned().collect::<Vec<_>>();
        for l in LANGUAGES {
            assert_eq!(keys(l), keys("en"), "keys of {l}");
        }
    }

    #[test]
    fn every_language_keeps_the_placeholders() {
        let names = |s: &str| {
            let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string())).collect();
            v.sort();
            v
        };
        for l in LANGUAGES {
            for (k, en) in STRINGS["en"].as_object().unwrap() {
                assert_eq!(names(STRINGS[l][k].as_str().unwrap()), names(en.as_str().unwrap()), "{l} {k}");
            }
        }
    }

    #[test]
    fn knows_the_languages() {
        assert!(is_supported("zh-CN") && is_supported("ja") && is_supported("ko") && !is_supported("zh"));
        assert!(accept_language_for("ja").starts_with("ja-JP"));
        assert!(accept_language_for("xx").starts_with("en-US"));
    }

    #[test]
    fn fills_placeholders_and_falls_back() {
        assert_eq!(t_in("en", "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed gifted 2 subs");
        assert_eq!(t_in("de", "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed hat 2 Abos verschenkt");
        assert_eq!(t_in("ko", "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed 님이 구독 2개를 선물했습니다");
        assert_eq!(t_in("fr", "send.empty", &[]), "Empty message.");
        assert_eq!(t_in("en", "no.such.key", &[]), "no.such.key");
    }
}
