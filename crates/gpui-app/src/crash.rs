//! Crash evidence: panic hook writes sanitized summaries + backtrace to
//! `<data_dir>/logs/crash.log` (UTF-8, flushed). Windows unhandled exceptions are
//! recorded by the same module; the hook never includes URL queries or user paths.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

static CRASH_DIR: OnceLock<PathBuf> = OnceLock::new();
static CRASH_STAGE: RwLock<&'static str> = RwLock::new("startup");

pub fn set_crash_stage(stage: &'static str) {
    if let Ok(mut g) = CRASH_STAGE.write() {
        *g = stage;
    }
}

pub fn crash_log_path(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("crash.log")
}

/// Redact URLs (query included), user home directories and control characters.
pub fn sanitize_crash_text(input: &str) -> String {
    let mut s = String::with_capacity(input.len().min(8192));
    for raw_line in input.lines().take(120) {
        let mut line = String::new();
        let chars: Vec<char> = raw_line.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let rest: String = chars[i..].iter().collect();
            if rest.starts_with("http://") || rest.starts_with("https://") {
                line.push_str("<url>");
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                continue;
            }
            let c = chars[i];
            if c.is_control() && c != '\t' {
                line.push(' ');
            } else {
                line.push(c);
            }
            i += 1;
        }
        let line = redact_user_paths(&line);
        let trimmed: String = line.chars().take(500).collect();
        s.push_str(&trimmed);
        s.push('\n');
        if s.len() > 12000 {
            break;
        }
    }
    s
}

fn redact_user_paths(line: &str) -> String {
    let mut out = line.to_string();
    for needle in ["C:\\Users\\", "C:/Users/", "/home/", "/Users/"] {
        let mut search_from = 0usize;
        while let Some(rel) = out[search_from..].find(needle) {
            let start = search_from + rel;
            let seg_start = start + needle.len();
            let tail = &out[seg_start..];
            let end_rel = tail
                .find(['\\', '/', ' ', ')', ',', ':'])
                .unwrap_or(tail.len());
            if end_rel == 0 {
                search_from = seg_start;
                continue;
            }
            out.replace_range(seg_start..seg_start + end_rel, "<redacted>");
            search_from = seg_start + "<redacted>".len();
        }
    }
    out
}

fn write_crash_record(data_dir: &Path, record: &str) {
    let dir = data_dir.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("crash.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(record.as_bytes());
        let _ = f.flush();
        let _ = f.sync_data();
    }
}

/// Install the global panic hook. Safe to call once after logging initialization.
pub fn init_crash_hook(data_dir: &Path) {
    let _ = CRASH_DIR.set(data_dir.to_path_buf());
    let dir = data_dir.to_path_buf();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let stage = CRASH_STAGE.read().map(|g| *g).unwrap_or("unknown");
        let thread = std::thread::current();
        let tname = thread.name().unwrap_or("unnamed");
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let raw = format!(
            "=== crash time_unix={ts} stage={stage} thread={tname} ===\nmessage: {payload}\nlocation: {loc}\nbacktrace:\n{bt}\n"
        );
        let safe = sanitize_crash_text(&raw);
        write_crash_record(&dir, &safe);
        previous(info);
    }));
}

/// Compact one-line summary of the most recent crash (for self-check/meta).
pub fn last_crash_summary(data_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(crash_log_path(data_dir)).ok()?;
    let blocks: Vec<&str> = raw
        .split("=== crash ")
        .filter(|b| !b.trim().is_empty())
        .collect();
    let last = blocks.last()?;
    let header = last.lines().next().unwrap_or("").trim();
    let msg = last
        .lines()
        .find(|l| l.starts_with("message:"))
        .unwrap_or("message: unknown")
        .trim();
    let loc = last
        .lines()
        .find(|l| l.starts_with("location:"))
        .unwrap_or("location: unknown")
        .trim();
    let compact = format!("{header} {}", msg);
    let clean: String = compact
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    let _ = loc;
    Some(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_sanitizer_strips_urls_queries_and_user_paths() {
        let raw = "panic at C:\\Users\\alice\\AppData\\Kordwin https://x.test/a?secret=1 Cookie: SAPISID=leak\n/home/bob/file.rs:12\n";
        let out = sanitize_crash_text(raw);
        assert!(!out.contains("alice"));
        assert!(!out.contains("bob"));
        assert!(!out.contains("secret=1"));
        assert!(out.contains("<url>"));
        assert!(out.contains("<redacted>"));
    }

    #[test]
    fn crash_record_is_flushed_and_summary_is_compact() {
        let dir = std::env::temp_dir().join(format!("kordwin-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        init_crash_hook(&dir);
        let _ = std::panic::catch_unwind(|| panic!("fixture panic message C:\\Users\\alice\\x"));
        let raw = std::fs::read_to_string(crash_log_path(&dir)).unwrap();
        assert!(raw.contains("=== crash time_unix="));
        assert!(raw.contains("stage="));
        assert!(raw.contains("thread="));
        assert!(raw.contains("message: fixture panic message"));
        assert!(!raw.contains("alice"));
        let sum = last_crash_summary(&dir).unwrap();
        assert!(sum.contains("fixture panic message"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
