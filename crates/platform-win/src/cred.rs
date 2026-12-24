use kordwin_core::cred::CredStore;
use std::path::Path;

#[cfg(not(windows))]
pub fn default_cred_store(data_dir: &Path) -> Box<dyn CredStore> {
    Box::new(kordwin_core::cred::LinuxFileStore::new(data_dir))
}

#[cfg(windows)]
pub fn default_cred_store(data_dir: &Path) -> Box<dyn CredStore> {
    Box::new(WindowsCredStore {
        data_dir: data_dir.to_path_buf(),
    })
}

/// Windows Credential Manager implementation (`CredWriteW` / `CredReadW` / `CredDeleteW`).
#[cfg(windows)]
pub struct WindowsCredStore {
    data_dir: std::path::PathBuf,
}

#[cfg(windows)]
impl WindowsCredStore {
    fn fallback_path(&self, target: &str) -> std::path::PathBuf {
        let safe: String = target
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.data_dir
            .join("cred-fallback")
            .join(format!("{safe}.dpapi"))
    }
}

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

    fn protect_dpapi(data: &[u8]) -> Result<Vec<u8>> {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &mut input,
                core::ptr::null(),
                core::ptr::null(),
                core::ptr::null_mut(),
                core::ptr::null(),
                0,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(last_err("CryptProtectData"));
        }
        let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe { LocalFree(out.pbData as *mut core::ffi::c_void) };
        Ok(bytes)
    }

    fn unprotect_dpapi(data: &[u8]) -> Result<Vec<u8>> {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &mut input,
                core::ptr::null_mut(),
                core::ptr::null(),
                core::ptr::null_mut(),
                core::ptr::null(),
                0,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(last_err("CryptUnprotectData"));
        }
        let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe { LocalFree(out.pbData as *mut core::ffi::c_void) };
        Ok(bytes)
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
            if unsafe { CredWriteW(&cred, 0) } != 0 {
                let _ = std::fs::remove_file(self.fallback_path(target));
                return Ok(());
            }
            // Hosted/CI sessions may not have an interactive Credential Manager
            // logon. Fall back to a DPAPI current-user encrypted file rather than
            // ever storing plaintext secrets. Production desktops normally keep
            // using Credential Manager above.
            let code = unsafe { GetLastError() };
            let path = self.fallback_path(target);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let cipher = protect_dpapi(secret.as_bytes())
                .map_err(|e| anyhow!("CredWriteW error {code}; DPAPI fallback failed: {e}"))?;
            std::fs::write(&path, cipher)?;
            log::warn!("CredWriteW unavailable code={code}; stored secret via DPAPI file fallback");
            Ok(())
        }

        fn get(&self, target: &str) -> Result<Option<String>> {
            let target_w = wide(target);
            let mut p: *mut CREDENTIALW = null_mut();
            if unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 {
                let path = self.fallback_path(target);
                if !path.exists() {
                    return Ok(None);
                }
                let cipher = std::fs::read(&path)?;
                let plain = unprotect_dpapi(&cipher)?;
                return Ok(Some(String::from_utf8_lossy(&plain).to_string()));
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
            let _ = std::fs::remove_file(self.fallback_path(target));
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
