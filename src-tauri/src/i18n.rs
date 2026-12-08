//! Texts in every app language. German and English live in i18n.json, the other languages
//! in one file each (i18n-<code>.json), so adding a language never touches the others.
//! The pages get the whole table; the Rust side uses `t` for everything it shows itself:
//! tray, overlay notices and error messages.

use parking_lot::RwLock;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use ts_rs::TS;

/// The app languages. The first one is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub enum Lang {
    #[default]
    #[serde(rename = "en")]
    En,
    #[serde(rename = "de")]
    De,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "ko")]
    Ko,
}

impl Lang {
    pub const ALL: [Lang; 5] = [Lang::En, Lang::De, Lang::ZhCn, Lang::Ja, Lang::Ko];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
            Lang::ZhCn => "zh-CN",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.code() == code)
    }

    /// The Accept-Language header for web pages loaded in this language.
    pub fn accept_language(self) -> &'static str {
        match self {
            Lang::En => "en-US,en;q=0.9",
            Lang::De => "de-DE,de;q=0.9,en;q=0.8",
            Lang::ZhCn => "zh-CN,zh;q=0.9,en;q=0.8",
            Lang::Ja => "ja-JP,ja;q=0.9,en;q=0.8",
            Lang::Ko => "ko-KR,ko;q=0.9,en;q=0.8",
        }
    }
}

/// Unknown codes read as English, so an old or hand-edited settings file still loads.
impl<'de> Deserialize<'de> for Lang {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Value::deserialize(d)?.as_str().and_then(Lang::from_code).unwrap_or_default())
    }
}

/// language code → key → text, for the app and every page.
pub type Strings = BTreeMap<String, BTreeMap<String, String>>;

static STRINGS: LazyLock<Strings> = LazyLock::new(|| {
    let files = [
        (Lang::En, include_str!("../i18n/en.json")),
        (Lang::De, include_str!("../i18n/de.json")),
        (Lang::ZhCn, include_str!("../i18n/zh-CN.json")),
        (Lang::Ja, include_str!("../i18n/ja.json")),
        (Lang::Ko, include_str!("../i18n/ko.json")),
    ];
    let parse = |(lang, text): (Lang, &str)| match serde_json::from_str(text) {
        Ok(table) => Some((lang.code().to_string(), table)),
        Err(e) => {
            log::error!("texts for {}: {e}", lang.code());
            None
        }
    };
    files.into_iter().filter_map(parse).collect()
});
/// The language chosen in the settings.
static CURRENT: RwLock<Lang> = RwLock::new(Lang::En);

pub fn strings() -> &'static Strings {
    &STRINGS
}

pub fn set_lang(lang: Lang) {
    *CURRENT.write() = lang;
}

pub fn lang() -> Lang {
    *CURRENT.read()
}

/// The text for `key` in the current language, with `{name}` placeholders filled in.
pub fn t(key: &str, vars: &[(&str, &str)]) -> String {
    t_in(lang(), key, vars)
}

pub fn t_in(lang: Lang, key: &str, vars: &[(&str, &str)]) -> String {
    let find = |l: Lang| STRINGS.get(l.code()).and_then(|t| t.get(key));
    let s = find(lang).or_else(|| find(Lang::En)).map_or(key, String::as_str).to_string();
    vars.iter().fold(s, |acc, (k, v)| acc.replace(&format!("{{{k}}}"), v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_the_same_keys() {
        let keys = |l: &str| STRINGS[l].keys().cloned().collect::<Vec<_>>();
        for l in Lang::ALL.map(Lang::code) {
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
        for l in Lang::ALL.map(Lang::code) {
            for (k, en) in &STRINGS["en"] {
                assert_eq!(names(&STRINGS[l][k]), names(en), "{l} {k}");
            }
        }
    }

    #[test]
    fn knows_the_languages() {
        assert_eq!(Lang::from_code("zh-CN"), Some(Lang::ZhCn));
        assert_eq!(Lang::from_code("zh"), None);
        assert!(Lang::Ja.accept_language().starts_with("ja-JP"));
    }

    #[test]
    fn fills_placeholders_and_falls_back() {
        assert_eq!(t_in(Lang::En, "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed gifted 2 subs");
        assert_eq!(t_in(Lang::De, "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed hat 2 Abos verschenkt");
        assert_eq!(t_in(Lang::Ko, "kick.giftedN", &[("user", "Zed"), ("n", "2")]), "Zed 님이 구독 2개를 선물했습니다");
        assert_eq!(t_in(Lang::En, "no.such.key", &[]), "no.such.key");
    }
}
