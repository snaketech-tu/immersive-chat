//! Twitch login via the OAuth Device Code Grant Flow for public clients: no client secret,
//! no local web server. The user confirms a code on twitch.tv while the app polls.

use crate::http::client;
use crate::i18n::t;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

pub const SCOPES: &[&str] = &["chat:read", "chat:edit", "user:read:emotes", "channel:read:redemptions", super::AUTOMOD_SCOPE, super::BAN_SCOPE, super::CLEAR_SCOPE];
const ID_BASE: &str = "https://id.twitch.tv/oauth2";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    /// The client ID the login was made with. Refreshing only works with exactly this one,
    /// whatever the settings say by now. (Empty in token files from before 0.3.2.)
    #[serde(default)]
    pub client_id: String,
}

/// Never print the tokens themselves, not even by accident in a log line.
impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tokens(…)")
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub login: String,
    pub user_id: String,
    pub scopes: Vec<String>,
    /// The client ID the token was issued for (Helix needs exactly this one).
    pub client_id: String,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

async fn post_form(url: &str, form: &[(&str, &str)]) -> Result<(u16, Value), String> {
    let res = client().post(url).form(form).send().await.map_err(crate::http::describe)?;
    let status = res.status().as_u16();
    let body = res.json::<Value>().await.unwrap_or(Value::Null);
    Ok((status, body))
}

fn msg(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

pub async fn start_device_flow(client_id: &str) -> Result<Device, String> {
    if client_id.is_empty() {
        return Err(t("auth.noClientId", &[]));
    }
    let scopes = SCOPES.join(" ");
    let (status, b) = post_form(&format!("{ID_BASE}/device"), &[("client_id", client_id), ("scopes", &scopes)]).await?;
    if !(200..300).contains(&status) {
        return Err(if msg(&b) == "invalid client" {
            t("auth.unknownClient", &[])
        } else {
            t("auth.failed", &[("detail", &if msg(&b).is_empty() { status.to_string() } else { msg(&b) })])
        });
    }
    Ok(Device {
        device_code: b["device_code"].as_str().unwrap_or_default().into(),
        user_code: b["user_code"].as_str().unwrap_or_default().into(),
        verification_uri: safe_verification_uri(b["verification_uri"].as_str().unwrap_or_default()),
        expires_in: b["expires_in"].as_u64().unwrap_or(1800).min(3600),
        interval: b["interval"].as_u64().unwrap_or(5).clamp(1, 60),
    })
}

/// The page the browser opens for the login. Anything that is not an https page on twitch.tv
/// is replaced by Twitch's normal activation page.
pub fn safe_verification_uri(raw: &str) -> String {
    const FALLBACK: &str = "https://www.twitch.tv/activate";
    match url::Url::parse(raw) {
        Ok(u) if u.scheme() == "https" && u.host_str().is_some_and(|h| h == "twitch.tv" || h.ends_with(".twitch.tv")) => u.to_string(),
        _ => FALLBACK.into(),
    }
}

/// Poll until the user confirmed the code (or it expired / was denied).
pub async fn poll_device_token(client_id: &str, device: &Device) -> Result<Tokens, String> {
    let scopes = SCOPES.join(" ");
    let mut interval = device.interval;
    let deadline = std::time::Instant::now() + Duration::from_secs(device.expires_in);
    let mut failures = 0;
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        let answer = post_form(
            &format!("{ID_BASE}/token"),
            &[
                ("client_id", client_id),
                ("scopes", &scopes),
                ("device_code", &device.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )
        .await;
        // The user may take minutes to confirm: a short network hiccup must not end the login.
        let (status, b) = match answer {
            Ok(v) => v,
            Err(e) => {
                failures += 1;
                if failures >= 6 {
                    return Err(e);
                }
                continue;
            }
        };
        failures = 0;
        if (200..300).contains(&status) {
            let mut tokens = to_tokens(&b);
            tokens.client_id = client_id.into();
            if tokens.access_token.is_empty() {
                return Err(t("auth.failed", &[("detail", "no token")]));
            }
            return Ok(tokens);
        }
        let m = msg(&b).to_lowercase();
        if m.contains("authorization_pending") {
            continue;
        }
        if m.contains("slow_down") {
            interval += 5;
            continue;
        }
        if m.contains("invalid device code") || m.contains("expired") {
            break;
        }
        if m.contains("denied") {
            return Err(t("auth.denied", &[]));
        }
        return Err(t("auth.failed", &[("detail", &if msg(&b).is_empty() { status.to_string() } else { msg(&b) })]));
    }
    Err(t("auth.codeExpired", &[]))
}

fn to_tokens(b: &Value) -> Tokens {
    Tokens {
        access_token: b["access_token"].as_str().unwrap_or_default().into(),
        refresh_token: b["refresh_token"].as_str().unwrap_or_default().into(),
        client_id: String::new(),
    }
}

/// Public clients refresh without a secret. Refresh tokens are single-use.
/// Ok(None) = Twitch refused the refresh token (the login is gone); Err = try again later.
pub async fn refresh(client_id: &str, refresh_token: &str) -> Result<Option<Tokens>, String> {
    let (status, b) = post_form(
        &format!("{ID_BASE}/token"),
        &[("client_id", client_id), ("grant_type", "refresh_token"), ("refresh_token", refresh_token)],
    )
    .await?;
    Ok(refresh_outcome(status, &b)?.map(|t| Tokens { client_id: client_id.into(), ..t }))
}

/// Only a clear "no" from Twitch (400/401) ends the login. Server errors and rate limits
/// must not log the user out.
pub fn refresh_outcome(status: u16, body: &Value) -> Result<Option<Tokens>, String> {
    match status {
        200..=299 => {
            let t = to_tokens(body);
            if t.access_token.is_empty() {
                Err("token refresh: empty answer".into())
            } else {
                Ok(Some(t))
            }
        }
        400 | 401 => Ok(None),
        s => Err(format!("token refresh: HTTP {s}")),
    }
}

/// Ok(None) = token invalid.
pub async fn validate(access_token: &str) -> Result<Option<User>, String> {
    let res = client()
        .get(format!("{ID_BASE}/validate"))
        .header("Authorization", format!("OAuth {access_token}"))
        .send()
        .await
        .map_err(crate::http::describe)?;
    if res.status().as_u16() == 401 {
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(format!("token check: HTTP {}", res.status().as_u16()));
    }
    let b: Value = res.json().await.map_err(|e| e.to_string())?;
    Ok(Some(User {
        login: b["login"].as_str().unwrap_or_default().into(),
        user_id: b["user_id"].as_str().unwrap_or_default().into(),
        scopes: b["scopes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default(),
        client_id: b["client_id"].as_str().unwrap_or_default().into(),
    }))
}

pub async fn revoke(client_id: &str, token: &str) {
    let _ = post_form(&format!("{ID_BASE}/revoke"), &[("client_id", client_id), ("token", token)]).await;
}

/// Validate the saved tokens, refreshing them when needed.
/// Ok(Some) = the (possibly new) tokens and the user, Ok(None) = the login is gone,
/// Err = network problem (keep the login and try again later).
///
/// `on_refresh` runs as soon as Twitch hands out new tokens. The old refresh token is used up
/// at that moment, so the new pair has to be stored even if the check after it fails.
///
/// `client_id` is the one from the settings; it is only used for logins saved before the
/// client ID was stored with the tokens.
pub async fn ensure_valid(client_id: &str, tokens: &Tokens, on_refresh: &(dyn Fn(&Tokens) + Send + Sync)) -> Result<Option<(Tokens, User)>, String> {
    if let Some(user) = validate(&tokens.access_token).await? {
        let mut tokens = tokens.clone();
        if !user.client_id.is_empty() {
            tokens.client_id.clone_from(&user.client_id);
        }
        return Ok(Some((tokens, user)));
    }
    let client_id = if tokens.client_id.is_empty() { client_id } else { &tokens.client_id };
    if tokens.refresh_token.is_empty() || client_id.is_empty() {
        return Ok(None);
    }
    let Some(fresh) = refresh(client_id, &tokens.refresh_token).await? else { return Ok(None) };
    on_refresh(&fresh);
    Ok(validate(&fresh.access_token).await?.map(|u| (fresh, u)))
}

// ------------------------------------------------------------------ token file (encrypted)

pub struct TokenFile {
    pub path: PathBuf,
}

impl TokenFile {
    pub fn load(&self) -> Option<Tokens> {
        let data = std::fs::read(&self.path).ok()?;
        let plain = crate::secret::unprotect(&data)?;
        serde_json::from_slice(&plain).ok()
    }

    pub fn save(&self, t: Option<&Tokens>) {
        match t {
            None => {
                let _ = std::fs::remove_file(&self.path);
            }
            Some(t) => {
                let json = serde_json::to_vec(t).unwrap_or_default();
                let Some(data) = crate::secret::protect(&json) else {
                    log::error!("Twitch login could not be encrypted, it is not saved");
                    return;
                };
                // Write next to the file and swap, so a crash never leaves half a token file.
                let tmp = self.path.with_extension("bin.tmp");
                let written = std::fs::write(&tmp, data).and_then(|()| {
                    crate::secret::owner_only(&tmp);
                    std::fs::rename(&tmp, &self.path)
                });
                if let Err(e) = written {
                    log::error!("Twitch login could not be saved: {e}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refresh_only_ends_the_login_on_a_clear_no() {
        assert!(matches!(refresh_outcome(200, &json!({ "access_token": "a", "refresh_token": "r" })), Ok(Some(t)) if t.refresh_token == "r"));
        assert!(matches!(refresh_outcome(400, &json!({ "message": "Invalid refresh token" })), Ok(None)));
        assert!(matches!(refresh_outcome(401, &Value::Null), Ok(None)));
        assert!(refresh_outcome(503, &Value::Null).is_err());
        assert!(refresh_outcome(429, &Value::Null).is_err());
        assert!(refresh_outcome(200, &json!({})).is_err());
    }

    #[test]
    fn login_page_must_be_twitch() {
        assert_eq!(safe_verification_uri("https://www.twitch.tv/activate?device-code=ABC"), "https://www.twitch.tv/activate?device-code=ABC");
        assert_eq!(safe_verification_uri("https://evil.example/twitch.tv"), "https://www.twitch.tv/activate");
        assert_eq!(safe_verification_uri("http://www.twitch.tv/activate"), "https://www.twitch.tv/activate");
        assert_eq!(safe_verification_uri("file:///C:/x.exe"), "https://www.twitch.tv/activate");
        assert_eq!(safe_verification_uri(""), "https://www.twitch.tv/activate");
    }

    #[test]
    fn tokens_are_not_printed_and_round_trip() {
        let t = Tokens { access_token: "secret-a".into(), refresh_token: "secret-r".into(), client_id: "cid".into() };
        assert!(!format!("{t:?}").contains("secret"));
        let dir = std::env::temp_dir().join(format!("ic-test-{}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let f = TokenFile { path: dir.join("twitch-token.bin") };
        f.save(Some(&t));
        assert_eq!(f.load().unwrap().refresh_token, "secret-r");
        assert_eq!(f.load().unwrap().client_id, "cid");
        // A token file from an older version has no client ID: it still loads.
        let old = crate::secret::protect(br#"{"accessToken":"a","refreshToken":"r"}"#).unwrap();
        std::fs::write(&f.path, old).unwrap();
        assert_eq!(f.load().unwrap().client_id, "");
        f.save(None);
        assert!(f.load().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
