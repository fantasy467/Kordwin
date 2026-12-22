use anyhow::Result;
use fs2::FileExt;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

/// Legacy egui single-instance lock file name (kept for old-UI compatibility).
pub const DEFAULT_LOCK_NAME: &str = "instance.lock";
/// P8-R2a: Compose sidecar uses a separate lock file so an old egui instance
/// still running in the tray cannot block the CMP UI while both share data_dir.
pub const CMP_LOCK_NAME: &str = "kordwin-cmp.lock";

/// Exclusive per-data-dir file lock backing single-instance behaviour.
pub struct InstanceLock {
    _file: File,
    path: PathBuf,
}

impl InstanceLock {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Try to acquire `<data_dir>/instance.lock` (legacy egui default).
/// Returns `Ok(None)` when another instance already holds the lock.
pub fn acquire(data_dir: &Path) -> Result<Option<InstanceLock>> {
    acquire_named(data_dir, DEFAULT_LOCK_NAME)
}

/// Try to acquire `<data_dir>/<lock_name>`.
/// Returns `Ok(None)` when another instance already holds the lock.
pub fn acquire_named(data_dir: &Path, lock_name: &str) -> Result<Option<InstanceLock>> {
    if lock_name.is_empty() || lock_name.contains(['/', '\\']) {
        anyhow::bail!("invalid lock file name");
    }
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join(lock_name);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)?;
    match file.try_lock_exclusive() {
        Ok(()) => Ok(Some(InstanceLock { _file: file, path })),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => {
            // Some platforms surface EWOULDBLOCK/EAGAIN without WouldBlock mapping.
            if let Some(code) = e.raw_os_error() {
                if code == 11 || code == 35 || code == 33 {
                    return Ok(None);
                }
            }
            Err(e.into())
        }
    }
}

/// Diagnostic helper: true when another process currently holds `<data_dir>/<lock_name>`.
/// Never leaves the lock held by this process.
pub fn is_locked_by_other(data_dir: &Path, lock_name: &str) -> bool {
    let path = data_dir.join(lock_name);
    let Ok(file) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
    else {
        return false;
    };
    match file.try_lock_exclusive() {
        Ok(()) => {
            let _ = FileExt::unlock(&file);
            false
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => true,
        Err(e) => matches!(e.raw_os_error(), Some(11 | 35 | 33)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_fails_until_first_drops() {
        let dir = std::env::temp_dir().join(format!("kordwin-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = acquire(&dir).unwrap();
        assert!(first.is_some(), "first lock should succeed");
        let second = acquire(&dir).unwrap();
        assert!(
            second.is_none(),
            "second lock must be refused while first is held"
        );
        drop(first);
        let third = acquire(&dir).unwrap();
        assert!(third.is_some(), "lock should be acquirable after release");
        drop(third);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn named_locks_are_independent_and_detect_other_holder() {
        let dir = std::env::temp_dir().join(format!("kordwin-lock-named-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = acquire(&dir).unwrap().expect("legacy lock");
        assert!(is_locked_by_other(&dir, DEFAULT_LOCK_NAME));
        assert!(!is_locked_by_other(&dir, CMP_LOCK_NAME));
        let cmp = acquire_named(&dir, CMP_LOCK_NAME)
            .unwrap()
            .expect("cmp lock");
        assert!(is_locked_by_other(&dir, CMP_LOCK_NAME));
        let second = acquire_named(&dir, CMP_LOCK_NAME).unwrap();
        assert!(second.is_none(), "second CMP instance must be refused");
        drop(cmp);
        assert!(!is_locked_by_other(&dir, CMP_LOCK_NAME));
        let again = acquire_named(&dir, CMP_LOCK_NAME).unwrap();
        assert!(again.is_some(), "CMP lock released on drop");
        drop(legacy);
        drop(again);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
