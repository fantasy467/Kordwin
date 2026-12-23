#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Kordwin sidecar backend: stdio NDJSON JSON-RPC 2.0 for the Compose UI.
//!
//! The same binary also hosts the hidden playback bridge child
//! (`--bridge-window --bridge-url ... --bridge-relay ...`). Arg classification
//! is pure (`kordwin_app::sidecar_cli`) and bridge mode must NEVER enter
//! `sidecar::run` or touch `kordwin-cmp.lock`.
//!
//! stdout is reserved exclusively for JSON-RPC frames in sidecar mode (and the
//! bridge protocol in bridge child mode). All logs go to the rolling log file;
//! panics go to stderr + crash log and exit non-zero.

use std::path::Path;

fn install_crash_guard(data_dir: &Path) {
    // Any panic (including request threads) writes stderr and exits non-zero;
    // crash::install wraps this hook so the crash file/log is written first.
    std::panic::set_hook(Box::new(|info| {
        eprintln!("kordwin-sidecar panic: {info}");
        std::process::exit(101);
    }));
    kordwin_app::crash::install(data_dir);
}

fn main() {
    // Must run before any monitor/DPI query or window creation (Windows):
    // PerMonitorV2 keeps the bridge/login child window crisp on high-DPI displays.
    kordwin_platform_win::init_dpi_awareness();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match kordwin_app::sidecar_cli::classify_args(&args) {
        kordwin_app::sidecar_cli::Invocation::Help => {
            println!(
                "Usage: kordwin-sidecar [--data-dir <path>] [--bridge-window --bridge-url <url> --bridge-relay <host:port> [--bridge-profile <path>] [--bridge-visible]]"
            );
        }
        kordwin_app::sidecar_cli::Invocation::Invalid(msg) => {
            eprintln!("kordwin-sidecar: {msg}");
            std::process::exit(2);
        }
        kordwin_app::sidecar_cli::Invocation::Bridge(bridge) => {
            let data_dir = kordwin_core::paths::data_dir();
            install_crash_guard(&data_dir);
            let bridge_args = bridge.into_bridge_args();
            if let Err(e) = kordwin_engine::bridge_process::run_bridge_process(&bridge_args) {
                eprintln!("kordwin-sidecar: {e:#}");
                std::process::exit(1);
            }
        }
        kordwin_app::sidecar_cli::Invocation::Sidecar {
            data_dir: data_dir_arg,
        } => {
            if let Some(dir) = data_dir_arg {
                std::env::set_var("KORDWIN_DATA_DIR", dir);
            }
            let data_dir = kordwin_core::paths::data_dir();
            install_crash_guard(&data_dir);
            if let Err(e) = kordwin_app::sidecar::run(data_dir) {
                eprintln!("kordwin-sidecar: {e:#}");
                std::process::exit(1);
            }
        }
    }
}
