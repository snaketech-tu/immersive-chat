//! Updates. Releases from 0.3.1 on carry a signed `latest.json`: once the user agrees, the
//! app downloads the new version, checks its signature and installs it. When that file is missing
//! (older releases) or cannot be read, it falls back to a hint that opens the release page.

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct Update {
    pub version: String,
    /// The release page (shown when the update cannot be installed in place).
    pub url: String,
    /// True when it can be installed in place (signed update found).
    pub installable: bool,
    /// True while it is being downloaded and installed.
    pub installing: bool,
}

/// "1.2.3" style comparison; true when `a` is newer than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    let parse = |s: &str| s.trim_start_matches('v').split(['.', '-']).map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (pa, pb) = (parse(a), parse(b));
    for i in 0..pa.len().max(pb.len()) {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

fn release_page(repo: &str, version: &str) -> String {
    format!("https://github.com/{repo}/releases/tag/v{}", version.trim_start_matches('v'))
}

/// Looks for a newer version. Returns the hint plus, when it can be installed in place,
/// the signed update.
pub async fn check(app: &AppHandle, repo: &str, current: &str) -> Option<(Update, Option<tauri_plugin_updater::Update>)> {
    match app.updater() {
        Ok(updater) => match updater.check().await {
            Ok(Some(u)) => {
                let hint = Update { version: u.version.clone(), url: release_page(repo, &u.version), installable: true, installing: false };
                return Some((hint, Some(u)));
            }
            Ok(None) => return None,
            Err(e) => log::info!("updater: {e}, falling back to the release list"),
        },
        Err(e) => log::warn!("updater: {e}"),
    }
    latest_release(repo, current).await.map(|u| (u, None))
}

/// Downloads, verifies and installs the update. The caller restarts the app afterwards
/// (on Windows the installer closes it by itself).
pub async fn install(u: tauri_plugin_updater::Update) -> Result<(), String> {
    u.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())
}

async fn latest_release(repo: &str, current: &str) -> Option<Update> {
    let res = crate::http::client().get(format!("https://api.github.com/repos/{repo}/releases/latest")).header("Accept", "application/vnd.github+json").send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let j: serde_json::Value = res.json().await.ok()?;
    let tag = j["tag_name"].as_str()?;
    newer(tag, current).then(|| Update {
        version: tag.trim_start_matches('v').into(),
        url: j["html_url"].as_str().unwrap_or_default().into(),
        installable: false,
        installing: false,
    })
}

/// Release notes (Markdown, as on the release page) → a few plain lines for the update dialog:
/// the bullets of the "What's new" section (the whole notes when there is none), each cut to its
/// bold title when it has one ("**Themes:** full gallery…" → "• Themes").
pub fn dialog_notes(body: &str) -> String {
    const MAX: usize = 8;
    let lines: Vec<&str> = body.lines().map(str::trim).collect();
    let is_heading = |l: &str| l.starts_with('#');
    let section = lines.iter().position(|l| is_heading(l) && { let l = l.to_lowercase(); l.contains("new") || l.contains("changed") });
    let from = section.map_or(0, |i| i + 1);
    let mut bullets = vec![];
    for l in lines.iter().skip(from).take_while(|l| !is_heading(l)) {
        let Some(item) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) else { continue };
        // GitHub's generated notes end each item with " by @user in https://…".
        let item = item.split(" by @").next().unwrap_or(item);
        let title = item.strip_prefix("**").and_then(|rest| rest.split_once("**")).map_or(item, |(t, _)| t);
        let text = plain(title).trim().trim_end_matches(':').trim().to_owned();
        if !text.is_empty() {
            bullets.push(format!("• {}", shorten(&text, 90)));
        }
    }
    if bullets.len() > MAX {
        bullets.truncate(MAX);
        bullets.push("• …".into());
    }
    bullets.join("\n")
}

/// Markdown marks out: `**`, backticks, `<kbd>`, and links reduced to their text.
fn plain(s: &str) -> String {
    let s = s.replace("**", "").replace('`', "").replace("<kbd>", "").replace("</kbd>", "");
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(open) = rest.find('[') {
        out.push_str(rest.get(..open).unwrap_or_default());
        let inner = rest.get(open + 1..).unwrap_or_default();
        // "[text](url)": this bracket's own "]" must be followed by "(".
        let link = inner.find(']').and_then(|close| {
            let url = inner.get(close + 1..)?.strip_prefix('(')?;
            Some((inner.get(..close)?, url.get(url.find(')')? + 1..)?))
        });
        if let Some((text, after)) = link {
            out.push_str(text);
            rest = after;
        } else {
            out.push('[');
            rest = inner;
        }
    }
    out.push_str(rest);
    out
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end())
}

#[cfg(test)]
mod tests {
    #[test]
    fn compares() {
        assert!(super::newer("v1.10.0", "1.9.9"));
        assert!(!super::newer("1.0", "1.0.0"));
        assert!(!super::newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn notes_for_the_dialog() {
        use super::dialog_notes;
        let written = "Immersive Chat 0.9.0: lots.\n\n## What's new\n- **One-click Twitch login:** no more creating your own app.\n- **Hotkeys:** <kbd>Ctrl</kbd> works.\n\nIf something breaks, open an issue.\n\n## Download\n- **Windows:** `setup.exe`\n";
        assert_eq!(dialog_notes(written), "• One-click Twitch login\n• Hotkeys");
        let generated = "## What's Changed\n* Write the log to a file by @someone in https://github.com/o/r/pull/59\n* Use [the keychain](https://x.y) for `tokens` by @someone in https://github.com/o/r/pull/62\n\n**Full Changelog**: https://github.com/o/r/compare/v1...v2";
        assert_eq!(dialog_notes(generated), "• Write the log to a file\n• Use the keychain for tokens");
        assert_eq!(dialog_notes("See the release page for what is new."), "", "no bullets, no notes");
        let many = (0..12).map(|i| format!("- item {i}")).collect::<Vec<_>>().join("\n");
        let n = dialog_notes(&many);
        assert_eq!(n.lines().count(), 9);
        assert!(n.ends_with("• …"));
        assert!(dialog_notes(&format!("- {}", "x".repeat(200))).chars().count() < 95);
        assert_eq!(super::plain("a [b] c [d](e) f"), "a [b] c d f");
    }
}
