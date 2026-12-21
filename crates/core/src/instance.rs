use anyhow::Result;
use fs2::FileExt;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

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

/// Try to acquire `<data_dir>/instance.lock`.
/// Returns `Ok(None)` when another instance already holds the lock.
pub fn acquire(data_dir: &Path) -> Result<Option<InstanceLock>> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join("instance.lock");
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
                if code == 11 || code == 35 {
                    return Ok(None);
                }
            }
            Err(e.into())
        }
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
}
