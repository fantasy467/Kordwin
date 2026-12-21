//! Windows platform adapters for Pearl. On non-Windows development hosts the
//! `default_cred_store` falls back to the 0600 file store so the app runs on Linux.

use pearl_core::cred::CredStore;
use std::path::Path;

pub mod cred;
pub mod media_session;
pub mod monitor;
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

/// Desktop equivalent of `prefers-reduced-motion`: true when the OS reports
/// client-area animations disabled (Windows `SPI_GETCLIENTAREAANIMATION`).
/// Non-Windows hosts return None (the app also honours `PEARL_REDUCED_MOTION`).
pub fn system_prefers_reduced_motion() -> Option<bool> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
        };
        let mut anim: i32 = 1;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &mut anim as *mut i32 as *mut core::ffi::c_void,
                0,
            )
        };
        if ok != 0 {
            Some(anim == 0)
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}
