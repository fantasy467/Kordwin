//! Pearl app library: shell model, boot, network form and UI (testable via kittest).

pub mod boot;
pub mod form;
pub mod glass;
pub mod shell;
pub mod ui;

/// Current development stage shown in the sidebar / About (D23-3①).
pub const APP_STAGE: &str = "P4-R1";

/// Build label: `v0.1.0 · P4-R1 · <short-hash>`.
pub fn version_label() -> String {
    format!(
        "v{} · {} · {}",
        env!("CARGO_PKG_VERSION"),
        APP_STAGE,
        env!("PEARL_BUILD_ID")
    )
}
