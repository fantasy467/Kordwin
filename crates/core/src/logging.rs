use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const DEFAULT_MAX_BYTES: u64 = 1_000_000;
const DEFAULT_KEEP: usize = 3;

/// Current GPUI application log file name. Never mixed with legacy `kordwin.log`.
pub const GPUI_LOG_FILE: &str = "kordwin-gpui.log";
/// Single-file cap for the GPUI log (2 MiB) with one backup (`kordwin-gpui.log.1`).
pub const GPUI_MAX_BYTES: u64 = 2 * 1024 * 1024;
pub const GPUI_KEEP: usize = 1;

/// Small rolling file logger: `<log_dir>/kordwin.log`, rotated by size, keep N backups.
pub struct RollingLogger {
    log_dir: PathBuf,
    file_name: String,
    max_bytes: u64,
    keep: usize,
    filter: LevelFilter,
    quiet_third_party: bool,
    state: Mutex<FileState>,
}

struct FileState {
    file: File,
    size: u64,
}

impl RollingLogger {
    pub fn new(
        log_dir: &Path,
        file_name: &str,
        max_bytes: u64,
        keep: usize,
        filter: LevelFilter,
    ) -> std::io::Result<Self> {
        std::fs::create_dir_all(log_dir)?;
        let path = log_dir.join(file_name);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Self {
            log_dir: log_dir.to_path_buf(),
            file_name: file_name.to_string(),
            max_bytes: max_bytes.max(64),
            keep: keep.max(1),
            filter,
            quiet_third_party: false,
            state: Mutex::new(FileState { file, size }),
        })
    }

    pub fn default_in(log_dir: &Path, filter: LevelFilter) -> std::io::Result<Self> {
        Self::new(
            log_dir,
            "kordwin.log",
            DEFAULT_MAX_BYTES,
            DEFAULT_KEEP,
            filter,
        )
    }

    pub fn log_path(&self) -> PathBuf {
        self.log_dir.join(&self.file_name)
    }

    fn rotate_locked(&self, st: &mut FileState) {
        // kordwin.log -> .1 -> .2 ... keep N backups
        let base = self.log_dir.join(&self.file_name);
        let backup = |i: usize| self.log_dir.join(format!("{}.{}", self.file_name, i));
        let _ = std::fs::remove_file(backup(self.keep));
        for i in (1..self.keep).rev() {
            let _ = std::fs::rename(backup(i), backup(i + 1));
        }
        let _ = std::fs::rename(&base, backup(1));
        if let Ok(f) = OpenOptions::new().create(true).append(true).open(&base) {
            st.file = f;
            st.size = 0;
        }
    }

    pub fn write_line(&self, level: Level, target: &str, msg: &str) {
        if !self.target_enabled(level, target) {
            return;
        }
        let line = format!(
            "{} {:<5} {:<28} {}\n",
            utc_timestamp_now(),
            level.as_str(),
            target,
            msg
        );
        let mut st = match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let bytes = line.as_bytes();
        if st.size + bytes.len() as u64 > self.max_bytes {
            self.rotate_locked(&mut st);
        }
        if st.file.write_all(bytes).is_ok() {
            let _ = st.file.flush();
            st.size += bytes.len() as u64;
        }
    }
}

impl RollingLogger {
    /// When `RUST_LOG` is not set, keep our own crates at Info but only show Error
    /// for third-party crates so startup logs stay readable.
    pub fn quiet_third_party(mut self, quiet: bool) -> Self {
        self.quiet_third_party = quiet;
        self
    }

    fn target_enabled(&self, level: Level, target: &str) -> bool {
        // First-party crates keep their normal level; `ytm_api` is also
        // first-party (network/parse/image cache diagnostics such as cover
        // fetch/decode failures must be visible without RUST_LOG overrides).
        let first_party =
            target.starts_with("kordwin") || target == "ytm_api" || target.starts_with("ytm_api::");
        if self.quiet_third_party && !first_party {
            level <= Level::Error
        } else {
            level <= self.filter
        }
    }
}

impl Log for RollingLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.target_enabled(metadata.level(), metadata.target())
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            self.write_line(record.level(), record.target(), &record.args().to_string());
        }
    }

    fn flush(&self) {
        if let Ok(mut st) = self.state.lock() {
            let _ = st.file.flush();
        }
    }
}

/// Parse a simple RUST_LOG-ish spec (`info`, `debug`, `kordwin_proxy=debug`, default `info`).
pub fn parse_level_filter(spec: Option<&str>) -> LevelFilter {
    let Some(spec) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return LevelFilter::Info;
    };
    // No per-module filtering yet: pick the most verbose recognized directive.
    let mut best: Option<LevelFilter> = None;
    for part in spec.split(',') {
        let token = part
            .rsplit('=')
            .next()
            .unwrap_or(part)
            .trim()
            .to_ascii_lowercase();
        let level = match token.as_str() {
            "off" => LevelFilter::Off,
            "error" => LevelFilter::Error,
            "warn" => LevelFilter::Warn,
            "info" => LevelFilter::Info,
            "debug" => LevelFilter::Debug,
            "trace" => LevelFilter::Trace,
            _ => continue,
        };
        best = Some(match best {
            Some(b) => b.max(level),
            None => level,
        });
    }
    best.unwrap_or(LevelFilter::Info)
}

/// Rotate the current log to `.1` at startup so each process starts a fresh
/// current file (keeping exactly `keep` backups). Never touches other legacy logs.
pub fn rotate_log_on_start(log_dir: &Path, file_name: &str, keep: usize) {
    let _ = std::fs::create_dir_all(log_dir);
    let base = log_dir.join(file_name);
    if !base.exists() {
        return;
    }
    let backup = |i: usize| log_dir.join(format!("{file_name}.{i}"));
    for i in (1..=keep).rev() {
        let _ = std::fs::remove_file(backup(i));
    }
    for i in (1..keep).rev() {
        let _ = std::fs::rename(backup(i), backup(i + 1));
    }
    let _ = std::fs::rename(&base, backup(1));
}

/// Initialize the dedicated GPUI application logger (`logs/kordwin-gpui.log`,
/// <=2 MiB, one backup). Rotates on startup and is idempotent; legacy
/// `kordwin.log` / bridge / cmp-ui logs are never opened or mixed in.
pub fn init_gpui(data_dir: &Path) -> std::io::Result<PathBuf> {
    let log_dir = data_dir.join("logs");
    let spec = std::env::var("RUST_LOG").ok();
    let filter = parse_level_filter(spec.as_deref());
    static INIT: std::sync::Once = std::sync::Once::new();
    let logger = {
        let log_dir_init = log_dir.clone();
        let mut created = None;
        INIT.call_once(|| {
            rotate_log_on_start(&log_dir_init, GPUI_LOG_FILE, GPUI_KEEP);
            if let Ok(logger) = RollingLogger::new(
                &log_dir_init,
                GPUI_LOG_FILE,
                GPUI_MAX_BYTES,
                GPUI_KEEP,
                filter,
            ) {
                created = Some(logger.quiet_third_party(spec.is_none()));
            }
        });
        created
    };
    if let Some(logger) = logger {
        if log::set_boxed_logger(Box::new(logger)).is_ok() {
            log::set_max_level(filter);
        }
    }
    Ok(log_dir.join(GPUI_LOG_FILE))
}

/// Initialize the global logger once (idempotent; second call is a no-op).
pub fn init_global(data_dir: &Path) -> std::io::Result<PathBuf> {
    let log_dir = data_dir.join("logs");
    let spec = std::env::var("RUST_LOG").ok();
    let filter = parse_level_filter(spec.as_deref());
    let logger = RollingLogger::default_in(&log_dir, filter)?.quiet_third_party(spec.is_none());
    let path = logger.log_path();
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        if log::set_boxed_logger(Box::new(logger)).is_ok() {
            log::set_max_level(filter);
        }
    });
    Ok(path)
}

fn utc_timestamp_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_utc(secs)
}

/// Format unix seconds as `YYYY-MM-DDTHH:MM:SSZ` (UTC, no external dependency).
pub fn format_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-log-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn writes_and_rotates_keeping_three() {
        let dir = temp_dir("rot");
        let logger = RollingLogger::new(&dir, "kordwin.log", 200, 3, LevelFilter::Trace).unwrap();
        for i in 0..60 {
            logger.write_line(
                Level::Info,
                "kordwin_test",
                &format!("line-{i:03} padding-padding-padding"),
            );
        }
        assert!(dir.join("kordwin.log").exists());
        assert!(dir.join("kordwin.log.1").exists());
        assert!(dir.join("kordwin.log.2").exists());
        assert!(dir.join("kordwin.log.3").exists());
        assert!(!dir.join("kordwin.log.4").exists());
        let current = std::fs::read_to_string(dir.join("kordwin.log")).unwrap();
        assert!(current.len() <= 200 + 80);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filter_parsing_handles_directives() {
        assert_eq!(parse_level_filter(None), LevelFilter::Info);
        assert_eq!(parse_level_filter(Some("debug")), LevelFilter::Debug);
        assert_eq!(
            parse_level_filter(Some("kordwin_proxy=warn")),
            LevelFilter::Warn
        );
        assert_eq!(
            parse_level_filter(Some("kordwin_proxy=trace,info")),
            LevelFilter::Trace
        );
        assert_eq!(parse_level_filter(Some("off")), LevelFilter::Off);
    }

    #[test]
    fn quiet_third_party_allows_ytm_api_but_quiets_hyper_and_want() {
        let dir = temp_dir("ytmapi");
        let logger = RollingLogger::new(&dir, "kordwin.log", 4096, 2, LevelFilter::Info)
            .unwrap()
            .quiet_third_party(true);
        logger.write_line(
            Level::Warn,
            "ytm_api::image_cache",
            "cover fetch failed host=www.gstatic.com reason=http status=404",
        );
        logger.write_line(
            Level::Warn,
            "hyper::proto",
            "third party warn must stay quiet",
        );
        logger.write_line(Level::Warn, "want", "third party warn must stay quiet");
        logger.write_line(Level::Error, "hyper::client", "third party error is kept");
        let text = std::fs::read_to_string(dir.join("kordwin.log")).unwrap();
        assert!(
            text.contains("WARN  ytm_api::image_cache"),
            "ytm_api warn missing: {text}"
        );
        assert!(text.contains("cover fetch failed host=www.gstatic.com reason=http status=404"));
        assert!(!text.contains("third party warn must stay quiet"));
        assert!(text.contains("ERROR hyper::client"));
        println!(
            "LOG_FILTER ytm_api_warn=kept hyper_warn=dropped want_warn=dropped third_party_error=kept PASS"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timestamp_is_iso_like() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_797_625_500), "2026-12-18T20:25:00Z");
    }
    #[test]
    fn gpui_start_rotation_isolates_legacy_logs_and_keeps_one_backup() {
        let dir = temp_dir("gpuirot");
        std::fs::write(dir.join("kordwin.log"), "legacy old version line\n").unwrap();
        std::fs::write(dir.join("bridge.log"), "old bridge line\n").unwrap();
        std::fs::write(dir.join("kordwin-gpui.log"), "previous gpui run\n").unwrap();
        std::fs::write(dir.join("kordwin-gpui.log.1"), "older gpui run\n").unwrap();
        rotate_log_on_start(&dir, GPUI_LOG_FILE, GPUI_KEEP);
        assert_eq!(
            std::fs::read_to_string(dir.join("kordwin-gpui.log.1")).unwrap(),
            "previous gpui run\n"
        );
        assert!(!dir.join("kordwin-gpui.log").exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("kordwin.log")).unwrap(),
            "legacy old version line\n"
        );
        let logger = RollingLogger::new(
            &dir,
            GPUI_LOG_FILE,
            GPUI_MAX_BYTES,
            GPUI_KEEP,
            LevelFilter::Info,
        )
        .unwrap();
        logger.write_line(Level::Info, "kordwin", "fresh gpui line");
        let text = std::fs::read_to_string(dir.join("kordwin-gpui.log")).unwrap();
        assert!(text.contains("fresh gpui line"));
        assert!(!text.contains("legacy old version"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
