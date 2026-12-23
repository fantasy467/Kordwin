//! Kordwin app library: shell model, boot, network form and UI (testable via kittest).

pub mod boot;
pub mod crash;
pub mod diag;
pub mod form;
pub mod pear_import;
pub mod player;
pub mod queue_store;
pub mod self_test;
pub mod shell;
pub mod sidecar;
pub mod sidecar_cli;
pub mod ui;
pub mod update;

/// Current development stage shown in the sidebar / About (D23-3①).
/// Single source of truth: root `APP_STAGE` file, baked by `build.rs`.
pub const APP_STAGE: &str = env!("KORDWIN_APP_STAGE");

/// Real build identifier baked in by `build.rs` (short git hash or
/// `KORDWIN_BUILD_ID` override at build time; never the snapshot pin).
pub fn build_id() -> String {
    env!("KORDWIN_BUILD_ID").to_string()
}

/// Build label: `Kordwin v0.1.0 · P7-F1 · <short-hash>`.
///
/// The short hash is baked in by `build.rs` (reruns on every commit via the
/// branch ref watch). `KORDWIN_SNAPSHOT_BUILD_ID` is a test-only override used
/// by the `#[ignore]` image-snapshot tests so committed PNGs do not churn on
/// every commit; it is never set by the app itself.
pub fn version_label() -> String {
    let build = std::env::var("KORDWIN_SNAPSHOT_BUILD_ID")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| env!("KORDWIN_BUILD_ID").to_string());
    format!(
        "Kordwin v{} · {} · {build}",
        env!("CARGO_PKG_VERSION"),
        APP_STAGE
    )
}
