//! Updates. Releases from 0.3.1 on carry a signed `latest.json`: the app downloads the new
//! version, checks its signature and installs it by itself. When that file is missing
//! (older releases) or cannot be read, it falls back to a hint that opens the release page.

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[derive(Clone, Debug, Serialize)]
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
    // Test build: never replace itself with a release.
    if crate::lab::TEST_BUILD {
        return None;
    }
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

#[cfg(test)]
mod tests {
    #[test]
    fn compares() {
        assert!(super::newer("v1.10.0", "1.9.9"));
        assert!(!super::newer("1.0", "1.0.0"));
        assert!(!super::newer("0.1.9", "0.2.0"));
    }
}
