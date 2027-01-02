//! `CookieStore` trait with platform implementations.
//! Linux/dev: `<data_dir>/auth/cookies.json`, mode 0600.
//! Windows: `%LOCALAPPDATA%\Kordwin\auth\cookies.bin`, DPAPI-encrypted
//! (`CryptProtectData`/`CryptUnprotectData`) — not Credential Manager (its
//! 2560-byte single-entry limit cannot hold a full jar).

use crate::cookie::CookieJar;
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

/// Persistence abstraction for the cookie jar. Implementations must never log
/// secret values or file contents.
pub trait CookieStore: Send + Sync {
    fn save(&self, jar: &CookieJar) -> Result<()>;
    fn load(&self) -> Result<CookieJar>;
    fn clear(&self) -> Result<()>;
    /// Filesystem path (redacted from logs by caller). Used by tests to check mode.
    fn path(&self) -> &Path;
}

// ---------------------------------------------------------------------------
// Linux / dev: plain JSON with 0600.
// ---------------------------------------------------------------------------
pub struct LinuxCookieStore {
    path: PathBuf,
}

impl LinuxCookieStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("auth").join("cookies.json"),
        }
    }
}

impl CookieStore for LinuxCookieStore {
    fn save(&self, jar: &CookieJar) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = jar.to_json()?;
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o600)
                .open(&self.path)?;
            f.write_all(bytes.as_bytes())?;
            f.sync_all()?;
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&self.path, bytes.as_bytes())?;
        }
        Ok(())
    }

    fn load(&self) -> Result<CookieJar> {
        match std::fs::read_to_string(&self.path) {
            Ok(s) => Ok(CookieJar::from_json(&s)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(CookieJar::new()),
            Err(e) => Err(anyhow!("read cookies.json failed: {e}")),
        }
    }

    fn clear(&self) -> Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(anyhow!("remove cookies.json failed: {e}")),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

// ---------------------------------------------------------------------------
// Windows: DPAPI-encrypted blob file.
// ---------------------------------------------------------------------------
#[cfg(windows)]
pub struct WindowsDpapiStore {
    path: PathBuf,
}

#[cfg(windows)]
impl WindowsDpapiStore {
    /// `%LOCALAPPDATA%\Kordwin\auth\cookies.bin`
    pub fn new() -> Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("LOCALAPPDATA not set"))?;
        Ok(Self {
            path: base.join("Kordwin").join("auth").join("cookies.bin"),
        })
    }

    /// Allow an explicit path (tests / portable mode).
    pub fn with_path(path: PathBuf) -> Self {
        Self { path }
    }
}

#[cfg(windows)]
impl CookieStore for WindowsDpapiStore {
    fn save(&self, jar: &CookieJar) -> Result<()> {
        let plaintext = jar.to_json()?;
        let blob = dpapi_protect(plaintext.as_bytes())?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, &blob)?;
        Ok(())
    }

    fn load(&self) -> Result<CookieJar> {
        match std::fs::read(&self.path) {
            Ok(blob) => {
                let plain = dpapi_unprotect(&blob)?;
                let s = String::from_utf8(plain)?;
                Ok(CookieJar::from_json(&s)?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(CookieJar::new()),
            Err(e) => Err(anyhow!("read cookies.bin failed: {e}")),
        }
    }

    fn clear(&self) -> Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(anyhow!("remove cookies.bin failed: {e}")),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(windows)]
fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(anyhow!("CryptProtectData failed"));
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        windows_sys::Win32::Foundation::LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Ok(bytes)
}

#[cfg(windows)]
fn dpapi_unprotect(blob: &[u8]) -> Result<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB {
        cbData: blob.len() as u32,
        pbData: blob.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(anyhow!(
            "CryptUnprotectData failed (blob bound to another user/machine?)"
        ));
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        windows_sys::Win32::Foundation::LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Ok(bytes)
}

/// Construct the default store for the current platform at a given data dir.
/// On Windows this is `<data_dir>/auth/cookies.bin` (DPAPI-protected). With the
/// default data dir that is `%LOCALAPPDATA%\Kordwin\auth\cookies.bin`; honoring
/// an explicit `KORDWIN_DATA_DIR` keeps tests/portable runs isolated.
pub fn default_store(data_dir: &Path) -> Result<Box<dyn CookieStore>> {
    #[cfg(windows)]
    {
        Ok(Box::new(WindowsDpapiStore::with_path(
            data_dir.join("auth").join("cookies.bin"),
        )))
    }
    #[cfg(not(windows))]
    {
        Ok(Box::new(LinuxCookieStore::new(data_dir)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-authstore-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn linux_roundtrip_and_clear() {
        let dir = temp_dir("rt");
        let store = LinuxCookieStore::new(&dir);
        let mut jar = CookieJar::new();
        jar.merge_set_cookie(
            concat!("SAPISID", "=alpha; Domain=.youtube.com; Path=/"),
            1000,
        );
        store.save(&jar).unwrap();
        let back = store.load().unwrap();
        assert_eq!(back.value("youtube.com", "SAPISID"), Some("alpha"));
        store.clear().unwrap();
        assert!(store.load().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn linux_file_mode_is_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("mode");
        let store = LinuxCookieStore::new(&dir);
        store.save(&CookieJar::new()).unwrap();
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
