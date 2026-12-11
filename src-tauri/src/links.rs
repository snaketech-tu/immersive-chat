//! Links that leave the app: which ones may open in the browser, and the bug report link.

use crate::app::REPO;

/// Windows refuses to open longer links (ShellExecute limit), so bug reports stay below it.
pub(crate) const MAX_LINK: usize = 2000;

/// A link for the browser: https on one of the sites the app itself links to.
pub(crate) fn safe_link(raw: &str) -> Option<url::Url> {
    let u = url::Url::parse(raw).ok()?;
    let host = u.host_str()?;
    let known = ["twitch.tv", "github.com", "youtube.com", "kick.com", "chzzk.naver.com", "sooplive.co.kr", "bilibili.com", "discord.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")));
    (u.scheme() == "https" && known).then_some(u)
}

/// The "new issue" link for a bug report. Windows cannot open very long links, so the
/// diagnostics are cut from the top (oldest log lines first) until it fits.
pub(crate) fn issue_link(title: &str, text: &str, diagnostics: &str) -> String {
    let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    let title: String = title.chars().take(120).collect();
    let mut text: String = text.chars().take(1500).collect();
    let mut lines: Vec<&str> = diagnostics.lines().collect();
    loop {
        let body = if lines.is_empty() { text.clone() } else { format!("{text}\n\n<details><summary>Diagnostics</summary>\n\n```\n{}\n```\n</details>", lines.join("\n")) };
        let link = format!("https://github.com/{REPO}/issues/new?title={}&body={}", enc(&title), enc(&body));
        if link.len() <= MAX_LINK {
            return link;
        }
        if lines.len() > 5 {
            lines.remove(5); // keep the five summary lines, drop the oldest log line
        } else if !lines.is_empty() {
            lines.clear();
        } else if text.chars().count() > 20 {
            text = text.chars().take(text.chars().count() * 3 / 4).collect();
        } else {
            return link;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_for_the_browser() {
        assert!(safe_link("https://github.com/snaketech-tu/immersive-chat/releases/tag/v1").is_some());
        assert!(safe_link("https://dev.twitch.tv/console/apps/create").is_some());
        assert!(safe_link("http://github.com/x").is_none());
        assert!(safe_link("https://github.com.evil.example/x").is_none());
        assert!(safe_link("file:///C:/Windows/System32/calc.exe").is_none());
        assert!(safe_link("javascript:alert(1)").is_none());
    }

    #[test]
    fn bug_report_link_fits_windows() {
        let log: Vec<String> = (0..40).map(|i| format!("12:00:{i:02} WARN  something went wrong with a rather long line #{i}")).collect();
        let diag = format!("Immersive Chat 0.2.0\nTwitch: connected\nYouTube: off\nKick: off\nCapture protection: true\n--- Log ---\n{}", log.join("\n"));
        let link = issue_link("Overlay ist weg", "Was ist passiert?\nNichts mehr zu sehen.", &diag);
        assert!(link.len() <= MAX_LINK, "{}", link.len());
        assert!(link.starts_with("https://github.com/snaketech-tu/immersive-chat/issues/new?title=Overlay"));
        assert!(link.contains("Immersive+Chat+0.2.0"), "summary lines are kept");
        assert!(link.contains("%2339"), "newest log line is kept");
        assert!(!link.contains("%230%0A"), "oldest log line is dropped first");
        // Even an endless description still gives a link that opens.
        assert!(issue_link("t", &"äö ".repeat(5000), &diag).len() <= MAX_LINK);
        assert!(!issue_link("t", "short", "").contains("Diagnostics"));
    }
}
