//! A soft chime when someone mentions you or AutoMod holds a message back (Settings → General,
//! off by default), so a faded-out overlay does not hide what needs you. The sound is made in
//! code, so the app ships no sound file.

use crate::model::{HeldState, Message};
use parking_lot::Mutex;
use std::time::{Duration, Instant};

/// At most one chime this often, so a wave of mentions is not a drum roll.
const GAP: Duration = Duration::from_secs(3);

/// The message deserves a chime: someone else mentions you, or AutoMod holds it back.
pub fn wanted(m: &Message) -> bool {
    !m.is_self && (m.mention || m.held.as_ref().is_some_and(|h| h.state == HeldState::Pending))
}

pub fn play() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock();
        if last.is_some_and(|t| t.elapsed() < GAP) {
            return;
        }
        *last = Some(Instant::now());
    }
    imp::play();
}

/// Two short rising tones with a soft decay, as a 16-bit mono WAV file.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows plays it from memory"))]
fn chime() -> Vec<u8> {
    const RATE: u32 = 22_050;
    let mut samples: Vec<i16> = vec![];
    for (freq, ms) in [(880.0_f64, 70.0_f64), (1318.5, 130.0)] {
        let n = (f64::from(RATE) * ms / 1000.0) as usize;
        for i in 0..n {
            let t = i as f64 / f64::from(RATE);
            // A quick fade in (no click), then an exponential decay.
            let env = (t * 400.0).min(1.0) * (-t * 28.0).exp();
            samples.push((0.22 * env * (std::f64::consts::TAU * freq * t).sin() * f64::from(i16::MAX)) as i16);
        }
    }
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes()); // bytes per second
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "one Win32 call")]
mod imp {
    use std::sync::LazyLock;
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    /// Made once and kept: with SND_MEMORY Windows plays straight from this buffer.
    static WAV: LazyLock<Vec<u8>> = LazyLock::new(super::chime);

    pub fn play() {
        // SAFETY: with SND_MEMORY the "name" points to a whole WAV file in memory, which lives
        // as long as the app (a static), so the asynchronous playback never outlives it.
        unsafe {
            let _ = PlaySoundW(PCWSTR(WAV.as_ptr().cast()), None, SND_ASYNC | SND_MEMORY | SND_NODEFAULT);
        }
    }
}

/// Plays with a small helper program and waits for it on a thread of its own, so it doesn't
/// linger as a finished ("zombie") process until the app quits.
#[cfg(unix)]
fn run(program: &str, args: &[&str]) {
    use std::process::{Command, Stdio};
    if let Ok(mut child) = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub fn play() {
        super::run("afplay", &["-v", "0.5", "/System/Library/Sounds/Tink.aiff"]);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    /// The desktop's own "new message" sound, where libcanberra is installed.
    pub fn play() {
        super::run("canberra-gtk-play", &["--id", "message-new-instant"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chime_is_a_wav_file() {
        let w = chime();
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes([w[4], w[5], w[6], w[7]]) as usize, w.len() - 8);
        assert!(w.len() > 4000 && w.len() < 20_000, "short: {} bytes", w.len());
    }
}
