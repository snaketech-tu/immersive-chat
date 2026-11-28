//! Emoji list for the picker and `:shortcode:` replacement (data in emoji.json).

use serde_json::Value;
use std::sync::LazyLock;

pub static DATA: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("emoji.json")).expect("emoji.json"));

/// Replace complete shortcodes like ":joy:" with their emoji. Unknown codes stay untouched.
pub fn replace_shortcodes(text: &str) -> String {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i):([a-z0-9_+-]{1,32}):").unwrap());
    RE.replace_all(text, |c: &regex::Captures| {
        let name = c[1].to_lowercase();
        DATA["emoji"]
            .as_array()
            .and_then(|l| l.iter().find(|e| e["name"] == name.as_str()))
            .and_then(|e| e["char"].as_str())
            .map(String::from)
            .unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcodes() {
        assert_eq!(super::replace_shortcodes("hi :joy: :nope: :JOY:"), "hi 😂 :nope: 😂");
        assert!(super::DATA["groups"].as_array().is_some_and(|g| !g.is_empty()));
    }
}
