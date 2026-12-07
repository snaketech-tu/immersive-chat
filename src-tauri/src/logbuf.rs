//! Logger that prints to stderr and keeps the last lines for the diagnostics page.

use std::collections::VecDeque;
use parking_lot::Mutex;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
const KEEP: usize = 300;

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info || m.target().starts_with("immersive_chat")
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) || !(r.target().starts_with("immersive_chat") || r.level() <= log::Level::Warn) {
            return;
        }
        let line = format!("{} {:<5} {}", chrono::Local::now().format("%H:%M:%S"), r.level(), r.args());
        #[expect(clippy::print_stderr, reason = "the log goes to the terminal too")]
        {
            eprintln!("{line}");
        }
        let mut l = LINES.lock();
        l.push_back(line);
        while l.len() > KEEP {
            l.pop_front();
        }
    }
    fn flush(&self) {}
}

pub fn install() {
    if log::set_logger(&Logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

pub fn lines(n: usize) -> Vec<String> {
    let l = LINES.lock();
    l.iter().skip(l.len().saturating_sub(n)).cloned().collect()
}
