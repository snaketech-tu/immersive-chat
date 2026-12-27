//! One shared HTTP client with a normal browser user agent and a cookie store
//! (YouTube's consent cookie is pre-set so EU users don't get the consent page).

use reqwest::cookie::Jar;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/160.0.0.0 Safari/537.36";

#[expect(clippy::unwrap_used, clippy::expect_used, reason = "fixed inputs, checked by every test that fetches")]
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    // reqwest brings no TLS provider of its own. An error means the updater set the same one first.
    #[expect(deprecated, reason = "ring has no post-quantum key exchange; the updater still brings ring, and a second provider would add a large C library")]
    let _ = rustls::crypto::ring::default_provider().install_default();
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

/// A request error as a sentence for the user instead of reqwest's technical text.
pub fn describe(e: reqwest::Error) -> String {
    let host = e.url().and_then(|u| u.host_str()).unwrap_or("server").to_string();
    if e.is_connect() || e.is_timeout() || e.is_request() {
        crate::i18n::t("net.unreachable", &[("host", &host)])
    } else {
        // Without the URL: it is long and says nothing the host does not.
        e.without_url().to_string()
    }
}

/// GET JSON. Ok(None) for 404 (e.g. a channel without emotes on that service).
pub async fn get_json(url: &str) -> Result<Option<serde_json::Value>, String> {
    let res = client().get(url).header("Accept", "application/json").send().await.map_err(describe)?;
    if res.status().as_u16() == 404 {
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(format!("{url} → {}", res.status().as_u16()));
    }
    res.json().await.map(Some).map_err(|e| e.to_string())
}
