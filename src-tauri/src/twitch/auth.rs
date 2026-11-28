//! Twitch login via the OAuth Device Code Grant Flow for public clients: no client secret,
//! no local web server. The user confirms a code on twitch.tv while the app polls.

use crate::http::client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

pub const SCOPES: &[&str] = &["chat:read", "chat:edit", "user:read:emotes", "channel:read:redemptions"];
const ID_BASE: &str = "https://id.twitch.tv/oauth2";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub login: String,
    pub user_id: String,
    pub scopes: Vec<String>,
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
    let res = client().post(url).form(form).send().await.map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    let body = res.json::<Value>().await.unwrap_or(Value::Null);
    Ok((status, body))
}

fn msg(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

pub async fn start_device_flow(client_id: &str) -> Result<Device, String> {
    if client_id.is_empty() {
        return Err("Keine Client-ID eingetragen.".into());
    }
    let scopes = SCOPES.join(" ");
    let (status, b) = post_form(&format!("{ID_BASE}/device"), &[("client_id", client_id), ("scopes", &scopes)]).await?;
    if !(200..300).contains(&status) {
        return Err(if msg(&b) == "invalid client" {
            "Twitch kennt diese Client-ID nicht. Bitte prüfen (und als Client-Typ „Öffentlich“ anlegen).".into()
        } else {
            format!("Twitch-Login fehlgeschlagen: {}", if msg(&b).is_empty() { status.to_string() } else { msg(&b) })
        });
    }
    Ok(Device {
        device_code: b["device_code"].as_str().unwrap_or_default().into(),
        user_code: b["user_code"].as_str().unwrap_or_default().into(),
        verification_uri: b["verification_uri"].as_str().unwrap_or("https://www.twitch.tv/activate").into(),
        expires_in: b["expires_in"].as_u64().unwrap_or(1800),
        interval: b["interval"].as_u64().unwrap_or(5).max(1),
    })
}

/// Poll until the user confirmed the code (or it expired / was denied).
pub async fn poll_device_token(client_id: &str, device: &Device) -> Result<Tokens, String> {
    let scopes = SCOPES.join(" ");
    let mut interval = device.interval;
    let deadline = std::time::Instant::now() + Duration::from_secs(device.expires_in);
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        let (status, b) = post_form(
            &format!("{ID_BASE}/token"),
            &[
                ("client_id", client_id),
                ("scopes", &scopes),
                ("device_code", &device.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )
        .await?;
        if (200..300).contains(&status) {
            return Ok(to_tokens(&b));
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
            return Err("Anmeldung auf Twitch abgelehnt.".into());
        }
        return Err(format!("Twitch-Login fehlgeschlagen: {}", msg(&b)));
    }
    Err("Der Code ist abgelaufen. Bitte erneut anmelden.".into())
}

fn to_tokens(b: &Value) -> Tokens {
    Tokens {
        access_token: b["access_token"].as_str().unwrap_or_default().into(),
        refresh_token: b["refresh_token"].as_str().unwrap_or_default().into(),
    }
}

/// Public clients refresh without a secret. Refresh tokens are single-use.
pub async fn refresh(client_id: &str, refresh_token: &str) -> Result<Tokens, String> {
    let (status, b) = post_form(
        &format!("{ID_BASE}/token"),
        &[("client_id", client_id), ("grant_type", "refresh_token"), ("refresh_token", refresh_token)],
    )
    .await?;
    if !(200..300).contains(&status) {
        return Err("Sitzung abgelaufen. Bitte erneut mit Twitch anmelden.".into());
    }
    Ok(to_tokens(&b))
}

/// Ok(None) = token invalid.
pub async fn validate(access_token: &str) -> Result<Option<User>, String> {
    let res = client()
        .get(format!("{ID_BASE}/validate"))
        .header("Authorization", format!("OAuth {access_token}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if res.status().as_u16() == 401 {
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(format!("Token-Prüfung fehlgeschlagen ({})", res.status()));
    }
    let b: Value = res.json().await.map_err(|e| e.to_string())?;
    Ok(Some(User {
        login: b["login"].as_str().unwrap_or_default().into(),
        user_id: b["user_id"].as_str().unwrap_or_default().into(),
        scopes: b["scopes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default(),
    }))
}

pub async fn revoke(client_id: &str, token: &str) {
    let _ = post_form(&format!("{ID_BASE}/revoke"), &[("client_id", client_id), ("token", token)]).await;
}

/// Validate the saved tokens, refreshing them when needed.
/// Ok(Some) = the (possibly new) tokens and the user, Ok(None) = the login is gone,
/// Err = network problem (keep the login and try again later).
pub async fn ensure_valid(client_id: &str, tokens: &Tokens) -> Result<Option<(Tokens, User)>, String> {
    if let Some(user) = validate(&tokens.access_token).await? {
        return Ok(Some((tokens.clone(), user)));
    }
    if tokens.refresh_token.is_empty() || client_id.is_empty() {
        return Ok(None);
    }
    let fresh = match refresh(client_id, &tokens.refresh_token).await {
        Ok(f) => f,
        Err(e) if e.starts_with("Sitzung abgelaufen") => return Ok(None),
        Err(e) => return Err(e),
    };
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
                if let Some(data) = crate::secret::protect(&json) {
                    let _ = std::fs::write(&self.path, data);
                }
            }
        }
    }
}
