//! Windows platform adapters for Pearl. On non-Windows development hosts the
//! `default_cred_store` falls back to the 0600 file store so the app runs on Linux.

use pearl_core::cred::CredStore;
use std::path::Path;

pub mod cred;
pub mod media_session;
pub mod native_shell;

/// Pick the platform credential store: Windows Credential Manager on Windows,
/// Linux 0600 JSON file for development/testing elsewhere.
pub fn default_cred_store(data_dir: &Path) -> Box<dyn CredStore> {
    cred::default_cred_store(data_dir)
}

pub mod system_proxy;

/// Snapshot of the OS system proxy (Windows registry + PAC; env on dev hosts).
pub fn system_proxy_snapshot() -> pearl_proxy::SystemProxySnapshot {
    system_proxy::platform_snapshot()
}
