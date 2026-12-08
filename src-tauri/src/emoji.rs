//! Emoji list for the picker and `:shortcode:` replacement (data in emoji.json).

use crate::pages::Emoji;
use std::sync::LazyLock;

#[derive(serde::Deserialize)]
struct File {
    emoji: Vec<Emoji>,
}

/// The picker's emoji, in the order and groups they are shown in.
#[expect(clippy::expect_used, reason = "built-in file, checked by the tests")]
pub static DATA: LazyLock<Vec<Emoji>> = LazyLock::new(|| serde_json::from_str::<File>(include_str!("emoji.json")).expect("emoji.json").emoji);

/// Replace complete shortcodes like ":joy:" with their emoji. Unknown codes stay untouched.
pub fn replace_shortcodes(text: &str) -> String {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| crate::text::re(r"(?i):([a-z0-9_+-]{1,32}):"));
    RE.replace_all(text, |c: &regex::Captures| {
        let name = c[1].to_lowercase();
        DATA.iter().find(|e| e.name == name).map_or_else(|| c[0].to_string(), |e| e.char.clone())
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcodes() {
        assert_eq!(super::replace_shortcodes("hi :joy: :nope: :JOY:"), "hi 😂 :nope: 😂");
        assert!(super::DATA.len() > 100);
    }
}
