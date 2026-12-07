//! The chat sources besides Twitch: YouTube and Kick, and the read-only sources that share
//! one reconnect loop (`Runner`): CHZZK, SOOP and Bilibili. Discord goes through the user's own bot.

pub mod bilibili;
pub mod chzzk;
pub mod discord;
pub mod discordkit;
pub mod kick;
pub mod soop;
pub mod youtube;

#[cfg(test)]
mod live_tests;

use crate::hub::Ctx;
use crate::i18n::t;
use crate::model::SourceState;
use crate::model::Platform;
use std::future::Future;
use std::marker::PhantomData;
use parking_lot::Mutex;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::task::JoinHandle;

/// Why a chat connection ended.
#[derive(Debug, PartialEq)]
pub enum End {
    /// Closed or broken: try again after a pause.
    Lost,
    /// The PC woke from sleep: reconnect right away.
    Woke,
    /// The chat moved (a new broadcast got a new chat): look it up again right away.
    Moved,
}

/// A read-only chat that `Runner` keeps connected.
pub trait Source: Send + Sync + 'static {
    const PLATFORM: Platform;
    /// The name in notices, the same in every language.
    const NAME: &'static str;
    /// What the lookup found out about the channel, needed to connect.
    type Info: Send + Sync + 'static;
    /// Find the chat of `channel`. The error is a sentence for the user.
    fn lookup(channel: &str) -> impl Future<Output = Result<Self::Info, String>> + Send;
    /// One connection, until it ends. Sets `connected` once the chat has accepted it.
    fn session(ctx: &Ctx, channel: &str, info: &Self::Info, connected: &mut bool, wake: &mut Receiver<()>) -> impl Future<Output = End> + Send;
}

/// Tell the UI that a source is connected (once per connection).
pub fn report_connected<S: Source>(ctx: &Ctx, channel: &str, connected: &mut bool) {
    if !*connected {
        *connected = true;
        ctx.status(S::PLATFORM, SourceState::Connected, "", channel);
        ctx.system(S::PLATFORM, t("source.connected", &[("platform", S::NAME), ("channel", channel)]));
    }
}

/// Keeps one source connected: look up, connect, and on any problem try again with a
/// growing pause (2 s up to a minute).
pub struct Runner<S: Source> {
    task: Mutex<Option<JoinHandle<()>>>,
    _source: PhantomData<fn() -> S>,
}

impl<S: Source> Default for Runner<S> {
    fn default() -> Self {
        Runner { task: Mutex::new(None), _source: PhantomData }
    }
}

impl<S: Source> Runner<S> {
    pub fn stop(&self) {
        if let Some(t) = self.task.lock().take() {
            t.abort();
        }
    }

    pub fn start(&self, ctx: Ctx) {
        self.stop();
        let p = S::PLATFORM;
        let channel = ctx.read(|s| s.channel(p).to_string());
        if channel.is_empty() {
            ctx.status(p, SourceState::Off, "", "");
            return;
        }
        let t = tokio::spawn(async move {
            let mut retries = 0u32;
            let mut wake = crate::power::subscribe();
            // The last problem shown in the overlay, so it appears once and not on every retry.
            let mut shown = String::new();
            loop {
                if shown.is_empty() {
                    ctx.status(p, SourceState::Connecting, "", channel.clone());
                }
                let mut end = End::Lost;
                match S::lookup(&channel).await {
                    Ok(info) => {
                        shown.clear();
                        let mut connected = false;
                        end = S::session(&ctx, &channel, &info, &mut connected, &mut wake).await;
                        if connected {
                            retries = 0;
                        }
                        if end == End::Lost {
                            ctx.status(p, SourceState::Disconnected, "", channel.clone());
                        }
                    }
                    Err(e) => {
                        ctx.status(p, SourceState::Error, e.clone(), channel.clone());
                        if shown != e {
                            ctx.system(p, t("source.error", &[("platform", S::NAME), ("error", &e)]));
                            shown = e;
                        }
                    }
                }
                if end != End::Lost {
                    retries = 0;
                    continue;
                }
                let delay = Duration::from_millis((2000u64 << retries.min(5)).min(60_000));
                retries += 1;
                tokio::select! {
                    () = tokio::time::sleep(delay) => {}
                    Ok(()) = wake.recv() => retries = 0,
                }
            }
        });
        *self.task.lock() = Some(t);
    }
}

/// GET JSON for a lookup, with the HTTP status as a readable error.
pub async fn fetch_json(url: &str, platform: &str) -> Result<serde_json::Value, String> {
    let res = crate::http::client().get(url).header("Accept", "application/json").send().await.map_err(crate::http::describe)?;
    let status = res.status().as_u16();
    if !res.status().is_success() {
        return Err(t("source.http", &[("platform", platform), ("status", &status.to_string())]));
    }
    res.json().await.map_err(|e| e.to_string())
}
