//! P5-C crash recording: panic hook writing a redacted local report to
//! `<data_dir>/logs/crash-<timestamp>.txt`.
//!
//! Privacy: crash files are local only (zero telemetry) and never contain
//! cookies, SAPISID, passwords, tokens or proxy addresses/credentials —
//! [`sanitize_line`] redacts sensitive lines/URLs/credentials before writing.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Build identity embedded in crash reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    pub version: String,
    pub stage: &'static str,
    pub build_id: String,
}

pub fn build_info() -> BuildInfo {
    BuildInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        stage: crate::APP_STAGE,
        build_id: crate::build_id(),
    }
}

/// One captured panic (already plain data so it can be unit-tested).
#[derive(Clone, Debug)]
pub struct CrashRecord {
    pub time_utc: String,
    pub version: String,
    pub stage: String,
    pub build_id: String,
    pub thread: String,
    pub message: String,
    pub location: Option<String>,
    pub backtrace: String,
}

impl CrashRecord {
    /// Build a record for a panic on the current thread at `unix_secs`.
    pub fn capture(message: &str, location: Option<String>, unix_secs: u64) -> Self {
        let b = build_info();
        let thread = std::thread::current()
            .name()
            .unwrap_or("<unnamed>")
            .to_string();
        Self {
            time_utc: format_utc(unix_secs),
            version: b.version,
            stage: b.stage.to_string(),
            build_id: b.build_id,
            thread,
            message: message.to_string(),
            location,
            backtrace: String::new(),
        }
    }
}

const SENSITIVE_WORDS: &[&str] = &[
    "cookie",
    "sapisid",
    "__secure-",
    "authorization",
    "password",
    "passwd",
    "secret",
    "set-cookie",
    "token=",
    "apikey",
];

const PROXY_KEYS: &[&str] = &[
    "host",
    "port",
    "user",
    "pass",
    "password",
    "addr",
    "address",
    "server",
    "proxy",
    "proxy_host",
    "proxy_port",
    "proxy_user",
    "proxy_pass",
    "proxy_addr",
    "proxy_url",
];

/// True for long random-looking tokens (base64/hex-like, mixed letters+digits).
fn looks_like_long_token(tok: &str) -> bool {
    let trimmed = tok.trim_matches(|c: char| {
        !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '='))
    });
    if trimmed.len() < 28 {
        return false;
    }
    let has_digit = trimmed.bytes().any(|b| b.is_ascii_digit());
    let has_alpha = trimmed.bytes().any(|b| b.is_ascii_alphabetic());
    has_digit
        && has_alpha
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '='))
}

/// Redact one line of free text. `long_tokens` also masks long random tokens
/// (used for log lines; disabled for backtraces to keep symbol names readable).
pub fn sanitize_line(line: &str, long_tokens: bool) -> String {
    let lower = line.to_ascii_lowercase();
    if SENSITIVE_WORDS.iter().any(|w| lower.contains(w)) {
        return "<redacted: sensitive line>".to_string();
    }
    let proxy_ctx = lower.contains("proxy");
    let mut parts: Vec<String> = Vec::new();
    for tok in line.split(' ') {
        if tok.contains("://") {
            parts.push("<redacted-url>".to_string());
            continue;
        }
        let key = tok
            .split(['=', ':'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if proxy_ctx
            && PROXY_KEYS.contains(&key.as_str())
            && (tok.contains('=') || tok.contains(':'))
        {
            parts.push(format!("{}=<redacted>", key));
            continue;
        }
        if long_tokens && looks_like_long_token(tok) {
            parts.push("<redacted-token>".to_string());
            continue;
        }
        parts.push(tok.to_string());
    }
    parts.join(" ")
}

/// Redact multi-line text (logs / manifest / crash payloads).
pub fn sanitize(text: &str, long_tokens: bool) -> String {
    text.lines()
        .map(|l| sanitize_line(l, long_tokens))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `YYYY-MM-DDTHH:MM:SSZ` from unix seconds (no external deps).
pub fn format_utc(unix_secs: u64) -> String {
    kordwin_core::logging::format_utc(unix_secs)
}

/// `YYYYMMDD-HHMMSS` (UTC) for file names.
pub fn compact_utc(unix_secs: u64) -> String {
    let s = format_utc(unix_secs);
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 14 {
        format!("{}-{}", &digits[0..8], &digits[8..14])
    } else {
        "00000000-000000".to_string()
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Truncate a backtrace to a bounded summary (first 48 lines / 12 KB).
pub fn backtrace_summary(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines().take(48) {
        let l = sanitize_line(line, false);
        if out.len() + l.len() + 1 > 12_000 {
            out.push_str("… (truncated)\n");
            break;
        }
        out.push_str(&l);
        out.push('\n');
    }
    let trimmed = out.trim_end().to_string();
    if trimmed.is_empty() {
        "(backtrace unavailable)".to_string()
    } else {
        trimmed
    }
}

/// Render the crash report text (redacted, local only).
pub fn format_report(rec: &CrashRecord) -> String {
    let msg = sanitize_line(&rec.message.replace('\n', " "), true);
    let loc = rec
        .location
        .as_deref()
        .map(|l| sanitize_line(l, true))
        .unwrap_or_else(|| "(unknown location)".to_string());
    format!(
        "Kordwin crash report — local only, redacted, zero telemetry\n\
         time_utc: {}\n\
         version: {}\n\
         stage: {}\n\
         build_id: {}\n\
         thread: {}\n\
         panic: {msg}\n\
         location: {loc}\n\
         backtrace_summary:\n{}\n",
        rec.time_utc,
        rec.version,
        rec.stage,
        rec.build_id,
        sanitize_line(&rec.thread, false),
        backtrace_summary(&rec.backtrace),
    )
}

/// Write `crash-<YYYYMMDD-HHMMSS>.txt` under `log_dir`; returns the path.
pub fn write_crash_file(log_dir: &Path, rec: &CrashRecord) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(log_dir)?;
    let stamp = compact_utc_iso(&rec.time_utc);
    let mut path = log_dir.join(format!("crash-{stamp}.txt"));
    let mut n = 2;
    while path.exists() {
        path = log_dir.join(format!("crash-{stamp}-{n}.txt"));
        n += 1;
    }
    let mut f = std::fs::File::create(&path)?;
    f.write_all(format_report(rec).as_bytes())?;
    f.flush()?;
    Ok(path)
}

fn compact_utc_iso(iso: &str) -> String {
    let digits: String = iso.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 14 {
        format!("{}-{}", &digits[0..8], &digits[8..14])
    } else {
        "00000000-000000".to_string()
    }
}

static CRASH_LOG_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Install the global panic hook: writes a redacted crash report to
/// `<data_dir>/logs/` then chains the previous hook. Idempotent.
pub fn install(data_dir: &Path) {
    let _ = CRASH_LOG_DIR.set(data_dir.join("logs"));
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let payload = info.payload();
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "<non-string panic payload>".to_string()
            };
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
            let mut rec = CrashRecord::capture(&msg, location, unix_now());
            rec.backtrace = std::backtrace::Backtrace::force_capture().to_string();
            if let Some(dir) = CRASH_LOG_DIR.get() {
                match write_crash_file(dir, &rec) {
                    Ok(p) => log::error!("crash report written: {}", p.display()),
                    Err(e) => log::error!("crash report write failed: {e}"),
                }
            }
            prev(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizer_redacts_cookies_tokens_urls_proxy() {
        // Sensitive keyword lines are dropped entirely.
        assert_eq!(
            sanitize_line(concat!("Cookie: SID=abc; ", "SAPISID", "=xyz"), true),
            "<redacted: sensitive line>"
        );
        assert_eq!(
            sanitize_line("Authorization: Bearer abc", true),
            "<redacted: sensitive line>"
        );
        assert_eq!(
            sanitize_line("password=hunter2", true),
            "<redacted: sensitive line>"
        );
        // URLs (with or without userinfo) are removed, including proxy addresses.
        let r = sanitize("dialing socks5://alice:s3cret@127.0.0.1:7890 now", true);
        assert!(!r.contains("alice") && !r.contains("s3cret") && !r.contains("127.0.0.1"));
        assert!(r.contains("<redacted-url>"));
        // Proxy key/value context masks host/port/user/pass.
        let r = sanitize(
            "proxy host=127.0.0.1 port=7890 user=alice pass=s3cret ok",
            true,
        );
        for secret in ["127.0.0.1", "7890", "alice", "s3cret"] {
            assert!(!r.contains(secret), "leaked {secret} in {r}");
        }
        // Long random tokens (e.g. cookie/session values without keyword) are masked.
        let token = "AbCdEf0123456789GhIjKlMnOpQrStUvWx";
        let r = sanitize_line(&format!("value {token} end"), true);
        assert!(!r.contains(token), "long token leaked: {r}");
        assert!(r.contains("<redacted-token>"));
        // Normal log/backtrace lines survive.
        let keep = sanitize_line("INFO  kordwin_app::ui  page loaded in 12ms", true);
        assert_eq!(keep, "INFO  kordwin_app::ui  page loaded in 12ms");
        println!("CRASH sanitizer cookie/sapisid/password/url/proxy/token redaction=PASS");
    }

    #[test]
    fn crash_report_format_and_file_are_redacted() {
        let b = build_info();
        assert_eq!(b.stage, crate::APP_STAGE);
        assert!(!b.build_id.is_empty());
        let mut rec = CrashRecord::capture(
            "boom at Cookie: SID=fake_cookie_marker_1",
            Some("crates/app/src/main.rs:10:5".into()),
            1_797_868_800,
        );
        rec.backtrace = "0: kordwin_app::ui::render\n1: socks5://u:pw@10.0.0.2:1080\n".into();
        let text = format_report(&rec);
        assert!(text.starts_with("Kordwin crash report — local only"));
        assert!(text.contains("stage: "));
        assert!(text.contains(&format!("build_id: {}", crate::build_id())));
        assert!(text.contains("thread: "));
        assert!(text.contains("location: crates/app/src/main.rs:10:5"));
        assert!(text.contains("backtrace_summary:"));
        assert!(!text.contains("fake_cookie_marker_1"), "cookie leaked");
        assert!(!text.contains("u:pw@10.0.0.2"), "proxy url leaked");
        assert!(text.len() < 16_000, "report bounded");
        let dir = std::env::temp_dir().join(format!("kordwin-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = write_crash_file(&dir, &rec).unwrap();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("crash-2026122"), "name={name}");
        assert!(name.ends_with(".txt"));
        let on_disk = std::fs::read_to_string(&p).unwrap();
        assert!(!on_disk.contains("fake_cookie_marker_1"));
        // Second crash in the same second gets a numeric suffix.
        let p2 = write_crash_file(&dir, &rec).unwrap();
        assert_ne!(p, p2);
        let _ = std::fs::remove_dir_all(&dir);
        println!("CRASH report_fields+redaction+file={name} PASS");
    }

    #[test]
    fn panic_hook_writes_crash_file_for_real_panic() {
        let dir = std::env::temp_dir().join(format!("kordwin-hook-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        install(&dir);
        let r = std::panic::catch_unwind(|| {
            panic!("hook smoke plain failure");
        });
        assert!(r.is_err());
        let logs = dir.join("logs");
        let crashes: Vec<_> = std::fs::read_dir(&logs)
            .unwrap()
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                n.starts_with("crash-") && n.ends_with(".txt")
            })
            .collect();
        assert_eq!(crashes.len(), 1, "one crash file expected");
        let text = std::fs::read_to_string(crashes[0].path()).unwrap();
        assert!(text.contains("Kordwin crash report"));
        assert!(text.contains("hook smoke plain failure"));
        assert!(text.contains("thread: "));
        assert!(text.contains("stage: "));
        assert!(text.contains("backtrace_summary:"));
        assert!(text.contains("crash.rs"));
        println!("CRASH panic_hook file=logs/crash-*.txt redacted=PASS");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
