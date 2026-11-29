//! Looks for a newer GitHub release (only shows a hint, never downloads anything).

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Update {
    pub version: String,
    pub url: String,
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

pub async fn check(repo: &str, current: &str) -> Option<Update> {
    let res = crate::http::client().get(format!("https://api.github.com/repos/{repo}/releases/latest")).header("Accept", "application/vnd.github+json").send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let j: serde_json::Value = res.json().await.ok()?;
    let tag = j["tag_name"].as_str()?;
    newer(tag, current).then(|| Update { version: tag.trim_start_matches('v').into(), url: j["html_url"].as_str().unwrap_or_default().into() })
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
