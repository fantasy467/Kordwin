use anyhow::{anyhow, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Minimal credential store abstraction (P0 spike continued; P1-D).
///
/// Implementations must never log secret values. Windows uses Credential Manager
/// (`Kordwin/proxy` target), Linux dev uses `<data_dir>/credentials.json` with 0600.
pub trait CredStore: Send + Sync {
    fn set(&self, target: &str, secret: &str) -> Result<()>;
    fn get(&self, target: &str) -> Result<Option<String>>;
    fn delete(&self, target: &str) -> Result<()>;
}

/// Linux/dev file-backed credential store: single JSON object, mode 0600.
pub struct LinuxFileStore {
    path: PathBuf,
}

impl LinuxFileStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("credentials.json"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(&self) -> Result<BTreeMap<String, String>> {
        match std::fs::read(&self.path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(anyhow!("read credentials failed: {e}")),
        }
    }

    fn save(&self, map: &BTreeMap<String, String>) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(map)?;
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
            f.write_all(&bytes)?;
            f.sync_all()?;
            // Re-assert mode even if the file pre-existed with looser bits.
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&self.path, &bytes)?;
        }
        Ok(())
    }
}

impl CredStore for LinuxFileStore {
    fn set(&self, target: &str, secret: &str) -> Result<()> {
        if target.trim().is_empty() {
            return Err(anyhow!("credential target must not be empty"));
        }
        let mut map = self.load()?;
        map.insert(target.to_string(), secret.to_string());
        self.save(&map)
    }

    fn get(&self, target: &str) -> Result<Option<String>> {
        Ok(self.load()?.get(target).cloned())
    }

    fn delete(&self, target: &str) -> Result<()> {
        let mut map = self.load()?;
        if map.remove(target).is_some() {
            self.save(&map)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-core-{tag}-{}-{}",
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
    fn roundtrip_set_get_delete() {
        let dir = temp_dir("cred");
        let store = LinuxFileStore::new(&dir);
        assert_eq!(store.get("Kordwin/proxy").unwrap(), None);
        store.set("Kordwin/proxy", "user:secret-value").unwrap();
        assert_eq!(
            store.get("Kordwin/proxy").unwrap().as_deref(),
            Some("user:secret-value")
        );
        store.delete("Kordwin/proxy").unwrap();
        assert_eq!(store.get("Kordwin/proxy").unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn file_mode_is_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("credmode");
        let store = LinuxFileStore::new(&dir);
        store.set("Kordwin/proxy", "x").unwrap();
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_empty_target() {
        let dir = temp_dir("credempty");
        let store = LinuxFileStore::new(&dir);
        assert!(store.set("  ", "x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
