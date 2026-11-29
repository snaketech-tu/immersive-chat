//! One shared HTTP client with a normal browser user agent and a cookie store
//! (YouTube's consent cookie is pre-set so EU users don't get the consent page).

use reqwest::cookie::Jar;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let jar = Arc::new(Jar::default());
    let yt: url::Url = "https://www.youtube.com".parse().unwrap();
    jar.add_cookie_str("SOCS=CAI; Domain=.youtube.com; Path=/; Secure", &yt);
    jar.add_cookie_str("CONSENT=YES+1; Domain=.youtube.com; Path=/; Secure", &yt);
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .cookie_provider(jar)
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .expect("http client")
});

pub fn client() -> &'static reqwest::Client {
    &CLIENT
}

/// GET JSON. Ok(None) for 404 (e.g. a channel without emotes on that service).
pub async fn get_json(url: &str) -> Result<Option<serde_json::Value>, String> {
    let res = client().get(url).header("Accept", "application/json").send().await.map_err(|e| e.to_string())?;
    if res.status().as_u16() == 404 {
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(format!("{url} → {}", res.status().as_u16()));
    }
    res.json().await.map(Some).map_err(|e| e.to_string())
}
