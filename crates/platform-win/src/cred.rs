use kordwin_core::cred::CredStore;
use std::path::Path;

#[cfg(not(windows))]
pub fn default_cred_store(data_dir: &Path) -> Box<dyn CredStore> {
    Box::new(kordwin_core::cred::LinuxFileStore::new(data_dir))
}

#[cfg(windows)]
pub fn default_cred_store(_data_dir: &Path) -> Box<dyn CredStore> {
    Box::new(WindowsCredStore)
}

/// Windows Credential Manager implementation (`CredWriteW` / `CredReadW` / `CredDeleteW`).
#[cfg(windows)]
pub struct WindowsCredStore;

#[cfg(windows)]
mod win {
    use super::*;
    use anyhow::{anyhow, Result};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{GetLastError, FILETIME};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_err(op: &str) -> anyhow::Error {
        let code = unsafe { GetLastError() };
        anyhow!("{op} failed with Win32 error {code}")
    }

    impl CredStore for WindowsCredStore {
        fn set(&self, target: &str, secret: &str) -> Result<()> {
            let mut target_w = wide(target);
            let mut user_w = wide("kordwin");
            let mut blob = secret.as_bytes().to_vec();
            let cred = CREDENTIALW {
                Flags: 0,
                Type: CRED_TYPE_GENERIC,
                TargetName: target_w.as_mut_ptr(),
                Comment: null_mut(),
                LastWritten: FILETIME {
                    dwLowDateTime: 0,
                    dwHighDateTime: 0,
                },
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: if blob.is_empty() {
                    null_mut()
                } else {
                    blob.as_mut_ptr()
                },
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount: 0,
                Attributes: null_mut(),
                TargetAlias: null_mut(),
                UserName: user_w.as_mut_ptr(),
            };
            if unsafe { CredWriteW(&cred, 0) } == 0 {
                return Err(last_err("CredWriteW"));
            }
            Ok(())
        }

        fn get(&self, target: &str) -> Result<Option<String>> {
            let target_w = wide(target);
            let mut p: *mut CREDENTIALW = null_mut();
            if unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 {
                return Ok(None);
            }
            let cred = unsafe { &*p };
            let bytes = if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
                &[][..]
            } else {
                unsafe {
                    std::slice::from_raw_parts(
                        cred.CredentialBlob,
                        cred.CredentialBlobSize as usize,
                    )
                }
            };
            let out = String::from_utf8_lossy(bytes).to_string();
            unsafe { CredFree(p as *const _) };
            Ok(Some(out))
        }

        fn delete(&self, target: &str) -> Result<()> {
            let target_w = wide(target);
            if unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
                // Missing entry is not an error for delete.
                let code = unsafe { GetLastError() };
                if code != 1168 {
                    return Err(anyhow!("CredDeleteW failed with Win32 error {code}"));
                }
            }
            Ok(())
        }
    }
}
