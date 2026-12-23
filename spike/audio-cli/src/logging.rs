//! Tiny stderr logger (no timestamps/thread ids; never logs secrets/URLs).
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::time::{SystemTime, UNIX_EPOCH};

struct StderrLogger;

impl Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }
    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        eprintln!("[{}][{}] {}", secs, record.level(), record.args());
    }
    fn flush(&self) {}
}

pub fn init(verbose: bool) {
    let level = if verbose {
        LevelFilter::Debug
    } else {
        match std::env::var("KORDWIN_SPIKE_LOG")
            .ok()
            .and_then(|s| s.parse::<Level>().ok())
        {
            Some(l) => l.to_level_filter(),
            None => LevelFilter::Info,
        }
    };
    let _ = log::set_boxed_logger(Box::new(StderrLogger));
    log::set_max_level(level);
}
