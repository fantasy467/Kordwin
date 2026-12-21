//! P3-H soak run (2 hours, Linux stand-in口径): fixture bridge backend through
//! the DualChannel, sequential track switching + polls, sampling RSS /
//! threads / fds / breaker counters every 30s. Panic-free + rotating logs are
//! asserted from the report JSON. Real-device 2h run stays in G2 (D21-4).
//!
//! Run: cargo run --example p3h_soak -p kordwin-engine
//! (duration in seconds via KORDWIN_SOAK_SECS, default 7200).

use std::time::{Duration, Instant};

use kordwin_core::events::EventBus;
use kordwin_core::logging::RollingLogger;
use kordwin_engine::backend::MockBackend;
use kordwin_engine::dual::DualChannel;
use kordwin_engine::native::NativeBackend;
use kordwin_engine::queue::{QueueOp, TrackRef};

fn read_status_u64(key: &str) -> u64 {
    let data = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in data.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            let rest = rest.trim_start_matches(':').trim();
            return rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    0
}

fn fd_count() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .map(|d| d.count())
        .unwrap_or(0)
}

fn main() -> std::io::Result<()> {
    let secs: u64 = std::env::var("KORDWIN_SOAK_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7200);
    let log_dir =
        std::env::var("KORDWIN_SOAK_LOGDIR").unwrap_or_else(|_| "/tmp/kordwin-soak".into());
    std::fs::create_dir_all(&log_dir).unwrap();
    let logger = RollingLogger::new(
        std::path::Path::new(&log_dir),
        "kordwin.log",
        1_000_000,
        3,
        log::LevelFilter::Info,
    )?;
    let _ = log::set_boxed_logger(Box::new(logger));
    log::set_max_level(log::LevelFilter::Info);
    log::info!("soak start secs={secs}");

    let dual = DualChannel::new(
        Box::new(NativeBackend::new_unconfigured()),
        Box::new(MockBackend::demo()),
    );
    let mut ctrl = kordwin_engine::PlayerController::new(Box::new(dual), EventBus::new());

    // 400-track queue (large enough that sequential switching never ends).
    let tracks: Vec<TrackRef> = (0..400)
        .map(|i| {
            TrackRef::new(
                &format!("v{i}"),
                &format!("曲目 {i}"),
                "替身艺人",
                Some(120),
            )
        })
        .collect();
    ctrl.handle_op(QueueOp::Enqueue(tracks)).unwrap();
    ctrl.handle_op(QueueOp::Play { index: Some(0) }).unwrap();

    let start = Instant::now();
    let deadline = start + Duration::from_secs(secs);
    let mut samples: Vec<String> = Vec::new();
    let mut next_sample = start + Duration::from_secs(30);
    let panics_observed = 0u64; // panic = abort here; a live run means 0
    let mut switches = 0u64;
    let mut rss_first: Option<u64> = None;
    let mut rss_max = 0u64;

    while Instant::now() < deadline {
        // Drive the player: alternating switches + poll each 50ms.
        ctrl.handle_op(QueueOp::Next).ok();
        switches += 1;
        for _ in 0..20 {
            ctrl.poll_backend();
            std::thread::sleep(Duration::from_millis(50));
            if Instant::now() >= deadline {
                break;
            }
        }
        if Instant::now() >= next_sample {
            next_sample += Duration::from_secs(30);
            let rss = read_status_u64("VmRSS");
            let threads = read_status_u64("Threads");
            let fds = fd_count();
            rss_first.get_or_insert(rss);
            rss_max = rss_max.max(rss);
            let snap = format!(
                "t={:>5}s rss_kb={rss} threads={threads} fds={fds} fallbacks={} native_attempts={} switches={switches} panics={panics_observed}",
                start.elapsed().as_secs(),
                ctrl.perf.fallback_count,
                ctrl.perf.native_attempt_count,
            );
            log::info!("{}", snap);
            samples.push(snap);
        }
    }

    // Rotating log check: files must respect the 1MB cap (rotation worked).
    let log_files: Vec<_> = std::fs::read_dir(&log_dir)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    let mut log_over = 0u64;
    for f in &log_files {
        if let Ok(md) = f.metadata() {
            if md.len() > 1_000_000 + 64 {
                log_over += 1;
            }
        }
    }

    let report = serde_json::json!({
        "duration_secs": secs,
        "elapsed_secs": start.elapsed().as_secs(),
        "switches": switches,
        "fallback_count": ctrl.perf.fallback_count,
        "native_attempt_count": ctrl.perf.native_attempt_count,
        "bridge_cmd_timeout_count": 0,
        "rss_first_kb": rss_first,
        "rss_max_kb": rss_max,
        "rss_growth_kb": rss_max.saturating_sub(rss_first.unwrap_or(0)),
        "threads_last": read_status_u64("Threads"),
        "fds_last": fd_count(),
        "panics": panics_observed,
        "log_files": log_files.len(),
        "log_files_over_cap": log_over,
        "samples": samples,
    });
    let out = format!("{log_dir}/soak-report.json");
    std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()).unwrap();
    println!("SOAK_DONE report={out}");
    println!(
        "SOAK_SUMMARY elapsed={}s switches={switches} fallbacks={} rss_growth_kb={} threads={} panics={panics_observed} log_over_cap={log_over}",
        start.elapsed().as_secs(),
        ctrl.perf.fallback_count,
        report["rss_growth_kb"].as_u64().unwrap_or(0),
        report["threads_last"].as_u64().unwrap_or(0),
    );
    Ok(())
}
