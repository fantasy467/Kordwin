//! Windows platform adapters for Pearl. On non-Windows development hosts the
//! `default_cred_store` falls back to the 0600 file store so the app runs on Linux.

use pearl_core::cred::CredStore;
use std::path::Path;

pub mod cred;

/// Pick the platform credential store: Windows Credential Manager on Windows,
/// Linux 0600 JSON file for development/testing elsewhere.
pub fn default_cred_store(data_dir: &Path) -> Box<dyn CredStore> {
    cred::default_cred_store(data_dir)
}
