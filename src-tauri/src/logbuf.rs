//! Logger that prints to stderr, keeps the last lines for the diagnostics page and writes
//! them to a log file, so a crash still leaves a trace after the app is gone.
//!
//! The release build aborts on a panic (`panic = "abort"`), which ends the process before
//! anything else can run: the panic hook below is the one place to record it. Each start
//! moves the last session's log aside (`immersive-chat.prev.log`), and a clean exit ends the
//! log with [`CLEAN_EXIT`], so the next start can tell whether the last one crashed, also
//! when the crash was not a panic (the WebView or the OS ending the process).

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static FILE: Mutex<Option<LogFile>> = Mutex::new(None);
/// What the previous session's log says about how it ended (read once at start).
static PREVIOUS: Mutex<Option<String>> = Mutex::new(None);
const KEEP: usize = 300;
/// The log starts over once it is this big (the newest lines matter most).
const MAX_FILE: u64 = 2 << 20;
const LOG_NAME: &str = "immersive-chat.log";
const PREV_NAME: &str = "immersive-chat.prev.log";
/// Last line of a session that ended normally.
pub const CLEAN_EXIT: &str = "--- clean exit ---";
/// Start of the lines the panic hook writes.
const PANIC_MARK: &str = "PANIC";

struct LogFile {
    file: File,
    path: PathBuf,
    written: u64,
}

impl LogFile {
    fn write(&mut self, line: &str) {
        if self.written > MAX_FILE {
            if let Ok(f) = File::create(&self.path) {
                self.file = f;
                self.written = 0;
                let _ = writeln!(self.file, "--- log restarted (it reached {} MB) ---", MAX_FILE >> 20);
            }
        }
        // Unbuffered on purpose: whatever was logged must be on disk when the process dies.
        if writeln!(self.file, "{line}").is_ok() {
            self.written += line.len() as u64 + 1;
        }
    }
}

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info || m.target().starts_with("immersive_chat")
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) || !(r.target().starts_with("immersive_chat") || r.level() <= log::Level::Warn) {
            return;
        }
        push(&format!("{} {:<5} {}", chrono::Local::now().format("%H:%M:%S"), r.level(), r.args()));
    }
    fn flush(&self) {}
}

fn push(line: &str) {
    #[expect(clippy::print_stderr, reason = "the log goes to the terminal too")]
    {
        eprintln!("{line}");
    }
    {
        let mut l = LINES.lock();
        l.push_back(line.to_owned());
        while l.len() > KEEP {
            l.pop_front();
        }
    }
    if let Some(f) = FILE.lock().as_mut() {
        f.write(line);
    }
}

pub fn install() {
    if log::set_logger(&Logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let place = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let line = format!("{} {PANIC_MARK} in thread '{}'{place}: {msg}", chrono::Local::now().format("%H:%M:%S"), thread.name().unwrap_or("unnamed"));
        // try_lock: the panic may have happened while this very thread held a lock here.
        if let Some(mut l) = LINES.try_lock() {
            l.push_back(line.clone());
        }
        if let Some(mut f) = FILE.try_lock() {
            if let Some(f) = f.as_mut() {
                f.write(&line);
            }
        }
        default_hook(info);
    }));
}

/// Starts the log file in `dir`: the last session's log is kept as `immersive-chat.prev.log`
/// and what was logged before this call is written to the new file first.
pub fn attach_file(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let (path, prev) = (dir.join(LOG_NAME), dir.join(PREV_NAME));
    if path.exists() {
        let _ = std::fs::rename(&path, &prev);
    }
    *PREVIOUS.lock() = std::fs::read_to_string(&prev).ok().and_then(|text| previous_session(&text));
    match OpenOptions::new().create(true).write(true).truncate(true).open(&path) {
        Ok(file) => {
            let mut f = LogFile { file, path, written: 0 };
            f.write(&format!("--- Immersive Chat {} started {} ---", env!("CARGO_PKG_VERSION"), chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
            for line in LINES.lock().iter() {
                f.write(line);
            }
            *FILE.lock() = Some(f);
        }
        Err(e) => log::warn!("log file {}: {e}", path.display()),
    }
}

/// Ends the log file with the clean exit mark.
pub fn clean_exit() {
    if let Some(f) = FILE.lock().as_mut() {
        f.write(CLEAN_EXIT);
    }
}

/// Lines about the previous session for the diagnostics, when it did not end cleanly.
pub fn previous() -> Option<String> {
    PREVIOUS.lock().clone()
}

/// The previous session's log → a short report when it crashed or did not exit cleanly.
fn previous_session(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() || lines.last().is_some_and(|l| *l == CLEAN_EXIT) {
        return None;
    }
    let head = match lines.iter().rev().find(|l| l.contains(PANIC_MARK)) {
        Some(panic) => format!("The previous session crashed: {panic}"),
        None => "The previous session did not exit cleanly (crash, killed, or the PC shut down).".to_owned(),
    };
    let tail = &lines[lines.len().saturating_sub(15)..];
    Some(format!("{head}\nIts last log lines:\n{}", tail.join("\n")))
}

pub fn lines(n: usize) -> Vec<String> {
    let l = LINES.lock();
    l.iter().skip(l.len().saturating_sub(n)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_session_report() {
        assert_eq!(previous_session(""), None);
        assert_eq!(previous_session(&format!("--- started ---\n12:00:00 INFO  hi\n{CLEAN_EXIT}\n")), None, "clean exit says nothing");
        let crashed = previous_session("--- started ---\n12:00:00 INFO  hi\n12:00:01 PANIC in thread 'main' at src/x.rs:1: boom\n").unwrap_or_default();
        assert!(crashed.starts_with("The previous session crashed: 12:00:01 PANIC"), "{crashed}");
        assert!(crashed.contains("INFO  hi"));
        let killed = previous_session("--- started ---\n12:00:00 INFO  hi\n").unwrap_or_default();
        assert!(killed.starts_with("The previous session did not exit cleanly"), "{killed}");
        let long = (0..100).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let report = previous_session(&long).unwrap_or_default();
        assert!(report.contains("line 99") && !report.contains("line 84\n"), "only the last lines: {report}");
    }

    #[test]
    fn file_keeps_previous_session() {
        let dir = std::env::temp_dir().join(format!("ic-logtest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_default();
        std::fs::write(dir.join(LOG_NAME), "old session\n12:00:00 INFO  last words\n").unwrap_or_default();
        attach_file(&dir);
        push("new line");
        clean_exit();
        let prev = std::fs::read_to_string(dir.join(PREV_NAME)).unwrap_or_default();
        assert!(prev.contains("last words"));
        assert!(previous().is_some_and(|p| p.contains("did not exit cleanly")));
        let now = std::fs::read_to_string(dir.join(LOG_NAME)).unwrap_or_default();
        assert!(now.trim_end().ends_with(CLEAN_EXIT), "{now}");
        *FILE.lock() = None;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
