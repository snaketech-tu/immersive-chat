//! Notices when the PC wakes from sleep or hibernation, so every chat source can reconnect
//! right away instead of waiting for a dead socket to time out.
//!
//! Works by watching the wall clock: a 5 s tick that sees the clock jump by much more than
//! 5 s means the machine was suspended. This needs no Windows message loop and also catches
//! hibernation and lid close. A manual clock change can trigger it too, which only costs a
//! harmless reconnect.

use std::sync::OnceLock;
use std::time::{Duration, SystemTime};
use tokio::sync::broadcast;

const TICK: Duration = Duration::from_secs(5);
/// Clock jump that counts as "was asleep".
const GAP: Duration = Duration::from_secs(20);

fn channel() -> &'static broadcast::Sender<()> {
    static TX: OnceLock<broadcast::Sender<()>> = OnceLock::new();
    TX.get_or_init(|| broadcast::channel(4).0)
}

/// Receives one `()` per wake-up.
pub fn subscribe() -> broadcast::Receiver<()> {
    channel().subscribe()
}

/// True when the wall clock moved much further than the tick we slept.
pub fn woke_up(before: SystemTime, after: SystemTime, slept: Duration) -> bool {
    after.duration_since(before).is_ok_and(|d| d > slept + GAP)
}

/// Start the watchdog once at app start. `on_wake` runs after each wake-up (log, system message).
pub fn spawn_watchdog(on_wake: impl Fn() + Send + 'static) {
    tokio::spawn(async move {
        let mut last = SystemTime::now();
        loop {
            tokio::time::sleep(TICK).await;
            let now = SystemTime::now();
            if woke_up(last, now, TICK) {
                log::info!("PC aufgewacht ({} s Pause), Chats verbinden neu", now.duration_since(last).map(|d| d.as_secs()).unwrap_or(0));
                // Give Wi-Fi/LAN a moment to come back before everyone reconnects.
                tokio::time::sleep(Duration::from_secs(2)).await;
                let _ = channel().send(());
                on_wake();
            }
            last = SystemTime::now();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_clock_jump() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        assert!(!woke_up(t, t + Duration::from_secs(6), TICK));
        assert!(woke_up(t, t + Duration::from_secs(600), TICK));
        assert!(!woke_up(t + Duration::from_secs(10), t, TICK)); // clock went back
    }
}
