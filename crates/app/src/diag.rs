//! P5-C local diagnostics bundle export.
//!
//! Builds a local zip (`<data_dir>/diag-exports/kordwin-diag-<ts>.zip` or an
//! explicit path) containing:
//!   - `logs/kordwin.log*` (rotated logs, tail-capped, **sanitized**)
//!   - `logs/crash-*.txt` (latest crash reports, **sanitized**)
//!   - `logs/perf-report.txt` (latest perf smoke report, if present)
//!   - `logs/cmp-ui.log*` & `logs/sidecar-stderr.log*` (Compose UI + sidecar stderr and their
//!     rotated `.1` backups, tail-capped, sanitized)
//!   - `system.txt` (OS / CPU / memory / GPU adapter / build version)
//!   - `MANIFEST.txt` (included + excluded list, zero-telemetry note)
//!
//! **Never included** (whitelist design — the exporter only reads the names
//! above; nothing else from the data dir is ever opened): `kordwin.db` (+wal/shm),
//! `auth/` (cookies.bin / cookies.json), proxy config / credentials / proxy
//! addresses, covers/image cache, instance.lock. All text passes through
//! [`crate::crash::sanitize`] so cookie / SAPISID / password / URL / proxy
//! secrets cannot leak even if a log line contained one. Zero telemetry: the
//! bundle is only written to disk and never transmitted.

use crate::crash;
use kordwin_core::zip::ZipWriter;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Categories that are explicitly excluded from every diagnostics bundle.
pub const EXCLUDED: &[&str] = &[
    "kordwin.db / kordwin.db-wal / kordwin.db-shm (database, never copied)",
    "auth/ (cookies.bin, cookies.json, any cookie jar)",
    "proxy config / credentials / passwords / proxy addresses (not copied; logs sanitized)",
    "covers/ & image cache, instance.lock, demo/test data, unrelated files",
];

const MAX_LOG_BYTES: usize = 128 * 1024;
const MAX_LOG_FILES: usize = 10;
fn rotated_log_index(name: &str, base: &str) -> Option<u32> {
    let suffix = name.strip_prefix(base)?.strip_prefix('.')?;
    if suffix.is_empty() || !suffix.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    suffix.parse::<u32>().ok()
}

const MAX_CRASH_FILES: usize = 4;

/// Result of a diagnostics bundle export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagSummary {
    pub zip_path: PathBuf,
    pub bytes: u64,
    /// Included files: `(name_in_zip, uncompressed_bytes)`.
    pub files: Vec<(String, u64)>,
}

impl DiagSummary {
    pub fn file_names(&self) -> Vec<&str> {
        self.files.iter().map(|(n, _)| n.as_str()).collect()
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Default output path: `<data_dir>/diag-exports/kordwin-diag-<UTC>.zip`.
pub fn default_export_path(data_dir: &Path) -> PathBuf {
    data_dir.join("diag-exports").join(format!(
        "kordwin-diag-{}.zip",
        crash::compact_utc(unix_now())
    ))
}

/// Last `max` bytes of `text` on a UTF-8 char boundary.
pub fn tail_bytes(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let mut start = text.len() - max;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    (text[start..].to_string(), true)
}

fn read_text_lossy(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn os_description() -> String {
    #[cfg(windows)]
    {
        let arch = std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_default();
        format!("Windows ({} / arch {arch})", std::env::consts::ARCH)
    }
    #[cfg(not(windows))]
    {
        let pretty = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|s| {
                s.lines().find(|l| l.starts_with("PRETTY_NAME=")).map(|l| {
                    l.trim_start_matches("PRETTY_NAME=")
                        .trim_matches('"')
                        .to_string()
                })
            })
            .unwrap_or_else(|| std::env::consts::OS.to_string());
        format!("{pretty} / arch {}", std::env::consts::ARCH)
    }
}

fn cpu_description() -> String {
    #[cfg(windows)]
    let env_cpu = std::env::var("PROCESSOR_IDENTIFIER").ok();
    #[cfg(not(windows))]
    let env_cpu: Option<String> = None;
    if let Some(c) = env_cpu.filter(|s| !s.trim().is_empty()) {
        return c;
    }
    if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
        if let Some(model) = info
            .lines()
            .find(|l| l.starts_with("model name"))
            .and_then(|l| l.split(':').nth(1))
        {
            return model.trim().to_string();
        }
    }
    format!("unknown ({})", std::env::consts::ARCH)
}

fn memory_total_mb() -> Option<u64> {
    if let Some(mb) = kordwin_platform_win::memory_total_mb() {
        return Some(mb);
    }
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = info
        .lines()
        .find(|l| l.starts_with("MemTotal:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some(kb / 1024)
}

/// System info text (redacted; no usernames / paths beyond OS strings).
pub fn system_info_text(gpu_adapter: Option<&str>) -> String {
    let b = crash::build_info();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    let mem = memory_total_mb()
        .map(|mb| format!("{mb} MB"))
        .unwrap_or_else(|| "unknown".to_string());
    let gpu = gpu_adapter
        .map(|s| crash::sanitize_line(s, true))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "unknown (no wgpu adapter recorded)".to_string());
    format!(
        "Kordwin system info (local export, zero telemetry)\n\
         time_utc: {}\n\
         version: {}\n\
         stage: {}\n\
         build_id: {}\n\
         os: {}\n\
         cpu: {}\n\
         logical_threads: {threads}\n\
         memory_total: {mem}\n\
         gpu_adapter: {gpu}\n",
        crash::format_utc(unix_now()),
        b.version,
        b.stage,
        b.build_id,
        crash::sanitize_line(&os_description(), false),
        crash::sanitize_line(&cpu_description(), false),
    )
}

fn push_text(
    w: &mut ZipWriter,
    files: &mut Vec<(String, u64)>,
    zip_name: &str,
    text: &str,
    long_tokens: bool,
) {
    let clean = crash::sanitize(text, long_tokens);
    w.add_file(zip_name, clean.as_bytes());
    files.push((zip_name.to_string(), clean.len() as u64));
}

/// Export a local diagnostics zip from `data_dir` to `out_zip`.
pub fn export_diagnostics(
    data_dir: &Path,
    out_zip: &Path,
    gpu_adapter: Option<&str>,
) -> anyhow::Result<DiagSummary> {
    let now = unix_now();
    let mut w = ZipWriter::new(now);
    w.add_dir("logs");
    let mut files: Vec<(String, u64)> = Vec::new();

    // --- logs: rotated kordwin.log* (tail-capped, sanitized) ---
    let log_dir = data_dir.join("logs");
    let mut log_names: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&log_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let is_log = name == "kordwin.log"
                || name == "bridge.log"
                || name == "self-test-report.txt"
                || name == "cmp-ui.log"
                || name == "sidecar-stderr.log"
                || rotated_log_index(&name, "kordwin.log").is_some()
                || rotated_log_index(&name, "cmp-ui.log").is_some()
                || rotated_log_index(&name, "sidecar-stderr.log").is_some();
            if is_log && e.path().is_file() {
                log_names.push(name);
            }
        }
    }
    // Current log first, then .1, .2 … backups; keep at most MAX_LOG_FILES.
    log_names.sort_by_key(|n| {
        if n == "kordwin.log" {
            (0u8, 0u32)
        } else if n == "bridge.log" {
            (1, 0)
        } else if n == "self-test-report.txt" {
            (2, 0)
        } else if n == "cmp-ui.log" {
            (3, 0)
        } else if n == "sidecar-stderr.log" {
            (4, 0)
        } else if let Some(idx) = rotated_log_index(n, "cmp-ui.log") {
            (3, idx)
        } else if let Some(idx) = rotated_log_index(n, "sidecar-stderr.log") {
            (4, idx)
        } else if let Some(idx) = rotated_log_index(n, "kordwin.log") {
            (0, idx)
        } else {
            (9, 0)
        }
    });
    log_names.truncate(MAX_LOG_FILES);
    for name in &log_names {
        if let Some(text) = read_text_lossy(&log_dir.join(name)) {
            let (tail, cut) = tail_bytes(&text, MAX_LOG_BYTES);
            let body = if cut {
                format!("… (truncated to last {MAX_LOG_BYTES} bytes)\n{tail}")
            } else {
                tail
            };
            push_text(&mut w, &mut files, &format!("logs/{name}"), &body, true);
        }
    }

    // --- crash reports: latest up to MAX_CRASH_FILES, sanitized ---
    let mut crash_names: Vec<(u64, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&log_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("crash-") && name.ends_with(".txt") && e.path().is_file() {
                let mtime = e
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                crash_names.push((mtime, name));
            }
        }
    }
    crash_names.sort_by(|a, b| b.cmp(a));
    crash_names.truncate(MAX_CRASH_FILES);
    for (_, name) in &crash_names {
        if let Some(text) = read_text_lossy(&log_dir.join(name)) {
            let (tail, cut) = tail_bytes(&text, MAX_LOG_BYTES);
            let body = if cut {
                format!("… (truncated)\n{tail}")
            } else {
                tail
            };
            push_text(&mut w, &mut files, &format!("logs/{name}"), &body, true);
        }
    }

    // --- perf report (app-maintained logs/perf-report.txt) ---
    if let Some(text) = read_text_lossy(&log_dir.join("perf-report.txt")) {
        let (tail, _) = tail_bytes(&text, 16 * 1024);
        push_text(&mut w, &mut files, "logs/perf-report.txt", &tail, true);
    }

    // --- system info ---
    let sys = system_info_text(gpu_adapter);
    push_text(&mut w, &mut files, "system.txt", &sys, false);

    // --- manifest ---
    let mut manifest = String::new();
    manifest.push_str(
        "Kordwin diagnostics bundle — LOCAL export only, zero telemetry (never uploaded)\n",
    );
    manifest.push_str(&format!("exported_utc: {}\n", crash::format_utc(now)));
    let b = crash::build_info();
    manifest.push_str(&format!(
        "version: {} · {} · {}\n",
        b.version, b.stage, b.build_id
    ));
    manifest.push_str("included (sanitized):\n");
    for (n, sz) in &files {
        manifest.push_str(&format!("  - {n} ({sz} bytes)\n"));
    }
    manifest.push_str("  - MANIFEST.txt (this file)\n");
    manifest.push_str("excluded (never packaged):\n");
    for e in EXCLUDED {
        manifest.push_str(&format!("  - {e}\n"));
    }
    manifest.push_str("privacy: logs/crash files are sanitized (cookies/SAPISID/passwords/URLs/proxy credentials redacted).\n");
    w.add_file("MANIFEST.txt", manifest.as_bytes());
    files.push(("MANIFEST.txt".to_string(), manifest.len() as u64));

    let bytes = w.finish();
    if let Some(parent) = out_zip.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(out_zip, &bytes)?;
    Ok(DiagSummary {
        zip_path: out_zip.to_path_buf(),
        bytes: bytes.len() as u64,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kordwin_core::zip::read_entries;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-diag-{tag}-{}-{}",
            std::process::id(),
            unix_now()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn export_contains_expected_files_and_excludes_secrets() {
        let dir = temp_dir("bundle");
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        // Sentinel secrets placed in every excluded location.
        std::fs::create_dir_all(dir.join("auth")).unwrap();
        std::fs::write(
            dir.join("auth/cookies.bin"),
            b"\x01\x02RAW_COOKIES_BIN fake_cookie_marker_1",
        )
        .unwrap();
        std::fs::write(
            dir.join("auth/cookies.json"),
            br#"{"SAPISID":"fake_sapisid_marker","Cookie":"fake_cookie_marker_1"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("kordwin.db"),
            b"SQLite format 3\0 fake_cookie_marker_1 kordwin-db-secret",
        )
        .unwrap();
        std::fs::write(dir.join("kordwin.db-wal"), b"wal fake_cookie_marker_1").unwrap();
        std::fs::write(
            dir.join("proxy.json"),
            b"{\"host\":\"127.0.0.1\",\"port\":7890,\"password\":\"fake_password_marker\"}",
        )
        .unwrap();
        std::fs::write(dir.join("instance.lock"), b"").unwrap();
        // Logs: one normal line + leaky lines that MUST be sanitized.
        std::fs::write(
            logs.join("kordwin.log"),
            concat!(
                "2026-12-21 INFO kordwin_app start ok\n\
                 Cookie: SID=fake_cookie_marker_1; ",
                "SAPISID",
                "=fake_sapisid_marker\n\
                 dialing http://alice:fake_password_marker@127.0.0.1:7890\n\
                 proxy host=127.0.0.1 port=7890 user=alice pass=fake_password_marker\n\
                 token value AbCdEf0123456789GhIjKlMnOpQrStUvWxZ\n"
            ),
        )
        .unwrap();
        std::fs::write(logs.join("kordwin.log.1"), "old rotated log line\n").unwrap();
        std::fs::write(
            logs.join("bridge.log"),
            "bridge child start url_host=music.youtube.com\nCookie: SID=fake_cookie_marker_1\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("crash-20261221-220000.txt"),
            concat!(
                "Kordwin crash report\npanic: ",
                "SAPISID",
                "=fake_sapisid_marker\n"
            ),
        )
        .unwrap();
        std::fs::write(logs.join("perf-report.txt"), "t_first_frame_ms=400.00\n").unwrap();
        std::fs::write(
            logs.join("cmp-ui.log"),
            "2026-12-23 INFO cmp-ui hello ok\nCookie: SID=fake_cookie_marker_1\nhttp://alice:fake_password_marker@127.0.0.1:7890\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("sidecar-stderr.log"),
            "sidecar stderr line ok\nproxy host=127.0.0.1 port=7890 pass=fake_password_marker\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("cmp-ui.log.1"),
            "old cmp-ui rotated ok\nCookie: SID=fake_cookie_marker_1\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("sidecar-stderr.log.1"),
            "old sidecar stderr rotated ok\nproxy host=127.0.0.1 port=7890 pass=fake_password_marker\n",
        )
        .unwrap();
        // Unrelated file in logs must not be picked up (whitelist).
        std::fs::write(logs.join("secret-note.txt"), "sentinel_not_included_file").unwrap();
        // covers cache
        std::fs::create_dir_all(dir.join("covers")).unwrap();
        std::fs::write(dir.join("covers/a.jpg"), b"\xff\xd8 sentinel_cover").unwrap();

        let out = dir.join("diag-exports/test.zip");
        let sum = export_diagnostics(&dir, &out, Some("llvmpipe | Gl | Cpu")).unwrap();
        let names = sum.file_names();
        for want in [
            "logs/kordwin.log",
            "logs/kordwin.log.1",
            "logs/bridge.log",
            "logs/crash-20261221-220000.txt",
            "logs/perf-report.txt",
            "logs/cmp-ui.log",
            "logs/cmp-ui.log.1",
            "logs/sidecar-stderr.log",
            "logs/sidecar-stderr.log.1",
            "system.txt",
            "MANIFEST.txt",
        ] {
            assert!(names.contains(&want), "missing {want} in {names:?}");
        }
        assert!(
            !names.iter().any(|n| n.contains("secret-note")),
            "unrelated file included"
        );
        assert!(!names.iter().any(|n| n.contains("kordwin.db")
            || n.contains("auth")
            || n.contains("cookies")
            || n.contains("proxy.json")));
        assert_eq!(sum.bytes, std::fs::metadata(&out).unwrap().len());

        // Read back the zip: verify sanitized text and zero sentinel hits.
        let bytes = std::fs::read(&out).unwrap();
        let entries = read_entries(&bytes).unwrap();
        let entry_names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(entry_names.contains(&"logs/"));
        let mut all_text = String::new();
        for e in &entries {
            all_text.push_str(&String::from_utf8_lossy(&e.data));
            all_text.push('\n');
        }
        for secret in [
            "fake_cookie_marker_1",
            "fake_sapisid_marker",
            "fake_password_marker",
            "sentinel_not_included_file",
            "sentinel_cover",
            "127.0.0.1:7890",
            "AbCdEf0123456789GhIjKlMnOpQrStUvWxZ",
        ] {
            assert!(
                !all_text.contains(secret),
                "secret leaked into bundle: {secret}"
            );
        }
        assert!(all_text.contains("start ok"), "normal log line kept");
        assert!(
            all_text.contains("url_host=music.youtube.com"),
            "bridge.log kept"
        );
        assert!(!all_text.contains("SID=fake_cookie_marker_1"));
        assert!(all_text.contains("<redacted: sensitive line>"));
        assert!(all_text.contains("gpu_adapter: llvmpipe | Gl | Cpu"));
        assert!(all_text.contains("zero telemetry"));
        assert!(all_text.contains("kordwin.db"));
        println!(
            "DIAG_BUNDLE files={} bytes={} sentinel_hits=0 excluded_ok=PASS",
            sum.files.len(),
            sum.bytes
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_works_with_empty_data_dir_and_tail_limit() {
        let dir = temp_dir("empty");
        let out = dir.join("out.zip");
        let sum = export_diagnostics(&dir, &out, None).unwrap();
        let names = sum.file_names();
        assert!(names.contains(&"system.txt") && names.contains(&"MANIFEST.txt"));
        assert!(!names.contains(&"logs/perf-report.txt"));
        let (tail, cut) = tail_bytes("abcdefghij", 4);
        assert!(cut);
        assert_eq!(tail, "ghij");
        let (full, cut) = tail_bytes("abc", 10);
        assert!(!cut && full == "abc");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
