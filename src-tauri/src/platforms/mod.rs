//! Every chat source but Twitch, each kept connected by one `Runner`: YouTube, Kick, CHZZK,
//! SOOP, Bilibili, and Discord (through the user's own bot, or else Discord's Streamkit).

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
use crate::model::{Platform, SourceState};
use parking_lot::Mutex;
use std::convert::Infallible;
use std::future::Future;
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;

/// Why a chat connection ended, and so what to do next.
#[derive(Debug, PartialEq)]
pub enum End {
    /// Closed or broken: try again after a growing pause.
    Lost,
    /// Woke from sleep, or the chat moved: connect again right away.
    Now,
    /// A problem to show (once): try again after a growing pause.
    Failed(String),
    /// A problem only the user can fix (a refused bot, a missing permission): show it, and
    /// look again after a while, in case it was fixed elsewhere.
    Fatal(String),
}

/// A session only ever ends, so it returns `Err(End)`; `?` ends it early.
pub type Session = Result<Infallible, End>;

/// What a source connects to, and the name that the status line and the notices show.
pub struct Target {
    pub id: String,
    pub label: String,
}

impl Target {
    pub fn same(id: String) -> Target {
        Target { label: id.clone(), id }
    }
}

/// A chat that `Runner` keeps connected.
pub trait Source: Send + Sync + 'static {
    const PLATFORM: Platform;
    /// The name in notices, the same in every language.
    const NAME: &'static str;
    /// The first pause after a failure; it doubles up to a minute (or itself, if longer).
    const RETRY: Duration = Duration::from_secs(2);
    /// The notice for a problem, with `{platform}` and `{error}`.
    const ERROR_TEXT: &'static str = "source.error";
    /// What the lookup found out, needed to connect.
    type Info: Send + Sync + 'static;
    /// What to connect to; None leaves the source off. By default the channel in the settings.
    /// Asked when the source is (re)started, which clears its chat, and not before a reconnect.
    fn target(&self, ctx: &Ctx) -> Option<Target> {
        let channel = ctx.read(|s| s.channel(Self::PLATFORM).to_string());
        (!channel.is_empty()).then(|| Target::same(channel))
    }
    /// Find the chat. The error is a sentence for the user.
    fn lookup(&self, id: &str) -> impl Future<Output = Result<Self::Info, String>> + Send;
    /// One connection, until it ends. Calls `connected` once the chat has accepted it.
    fn session(&self, ctx: &Ctx, target: &Target, info: &Self::Info, connected: &mut bool) -> impl Future<Output = Session> + Send;
}

/// Tell the UI that a source is connected (once per connection).
pub fn report_connected(ctx: &Ctx, p: Platform, name: &str, label: &str, connected: &mut bool) {
    if !*connected {
        *connected = true;
        ctx.status(p, SourceState::Connected, "", label);
        ctx.system(p, t("source.connected", &[("platform", name), ("channel", label)]));
    }
}

/// Show a problem in the status line, and once in the overlay; returns `wait`.
fn report<S: Source>(ctx: &Ctx, label: &str, e: String, shown: &mut String, wait: Duration) -> Duration {
    ctx.status(S::PLATFORM, SourceState::Error, e.clone(), label);
    if *shown != e {
        ctx.system(S::PLATFORM, t(S::ERROR_TEXT, &[("platform", S::NAME), ("error", &e)]));
        *shown = e;
    }
    wait
}

/// Keeps one source connected: look up, connect, and on any problem try again.
pub struct Runner<S: Source> {
    source: Arc<S>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl<S: Source> Deref for Runner<S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.source
    }
}

impl<S: Source> Runner<S> {
    pub fn new(source: S) -> Self {
        Runner { source: Arc::new(source), task: Mutex::new(None) }
    }

    pub fn stop(&self) {
        if let Some(t) = self.task.lock().take() {
            t.abort();
        }
    }

    pub fn start(&self, ctx: Ctx) {
        self.stop();
        let Some(target) = self.source.target(&ctx) else {
            ctx.status(S::PLATFORM, SourceState::Off, "", "");
            return;
        };
        let source = Arc::clone(&self.source);
        *self.task.lock() = Some(tokio::spawn(run(source, ctx, target)));
    }
}

async fn run<S: Source>(source: Arc<S>, ctx: Ctx, target: Target) {
    let p = S::PLATFORM;
    let label = target.label.clone();
    let mut wake = crate::power::subscribe();
    let mut pause = S::RETRY;
    // The last problem shown in the overlay, so it appears once and not on every retry.
    let mut shown = String::new();
    loop {
        if shown.is_empty() {
            ctx.status(p, SourceState::Connecting, "", label.clone());
        }
        let end = match source.lookup(&target.id).await {
            Ok(info) => {
                let mut connected = false;
                let Err(end) = source.session(&ctx, &target, &info, &mut connected).await;
                if connected {
                    pause = S::RETRY;
                    shown.clear();
                }
                end
            }
            Err(e) => End::Failed(e),
        };
        let wait = match end {
            End::Now => {
                pause = S::RETRY;
                continue;
            }
            End::Lost => {
                ctx.status(p, SourceState::Disconnected, "", label.clone());
                pause
            }
            End::Failed(e) => report::<S>(&ctx, &label, e, &mut shown, pause),
            End::Fatal(e) => report::<S>(&ctx, &label, e, &mut shown, Duration::from_secs(120)),
        };
        pause = (pause * 2).min(S::RETRY.max(Duration::from_secs(60)));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            Ok(()) = wake.recv() => pause = S::RETRY,
        }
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
