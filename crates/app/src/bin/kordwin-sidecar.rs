#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Kordwin sidecar backend: stdio NDJSON JSON-RPC 2.0 for the Compose UI.
//!
//! stdout is reserved exclusively for JSON-RPC frames. All logs go to the
//! existing rolling log file; panics go to stderr + crash log and exit non-zero.

fn main() {
    // Optional --data-dir override (must run before sidecar::run resolves paths).
    let mut args = std::env::args().skip(1);
    let mut data_dir_arg: Option<std::path::PathBuf> = None;
    while let Some(a) = args.next() {
        if a == "--data-dir" {
            if let Some(v) = args.next() {
                data_dir_arg = Some(std::path::PathBuf::from(v));
            }
        } else if let Some(v) = a.strip_prefix("--data-dir=") {
            data_dir_arg = Some(std::path::PathBuf::from(v));
        }
    }
    if let Some(dir) = data_dir_arg {
        std::env::set_var("KORDWIN_DATA_DIR", dir);
    }
    let data_dir = kordwin_core::paths::data_dir();
    // Any panic (including request threads) writes stderr and exits non-zero;
    // crash::install wraps this hook so the crash file/log is written first.
    std::panic::set_hook(Box::new(|info| {
        eprintln!("kordwin-sidecar panic: {info}");
        std::process::exit(101);
    }));
    kordwin_app::crash::install(&data_dir);
    if let Err(e) = kordwin_app::sidecar::run(data_dir) {
        eprintln!("kordwin-sidecar: {e:#}");
        std::process::exit(1);
    }
}
