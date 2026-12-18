//! SQLite settings store for Pearl (`<data_dir>/pearl.db`, rusqlite bundled).
//!
//! Schema (user_version = 1):
//!   settings(key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL)

use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA_VERSION: i32 = 1;

pub struct Store {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl Store {
    /// Open (creating if needed) the SQLite database and run migrations.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create data dir {}", parent.display()))?;
        }
        let conn =
            Connection::open(path).with_context(|| format!("open sqlite db {}", path.display()))?;
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .unwrap_or_default();
        let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS settings (
                     key TEXT PRIMARY KEY,
                     value TEXT NOT NULL,
                     updated_at INTEGER NOT NULL
                 );
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        } else if version > SCHEMA_VERSION {
            return Err(anyhow!(
                "database schema version {version} is newer than supported {SCHEMA_VERSION}"
            ));
        }
        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn schema_version(&self) -> Result<i32> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    pub fn get(&self, key: &str) -> Result<Option<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let v = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(v)
    }

    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        conn.execute(
            "INSERT INTO settings(key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now],
        )
        .with_context(|| format!("write setting '{key}'"))?;
        Ok(())
    }

    pub fn delete(&self, key: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        conn.execute("DELETE FROM settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub fn keys(&self) -> Result<Vec<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let mut stmt = conn.prepare("SELECT key FROM settings ORDER BY key")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "pearl-store-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn migrates_schema_and_roundtrips_settings() {
        let dir = temp_dir("rt");
        let db = dir.join("pearl.db");
        let store = Store::open(&db).unwrap();
        assert_eq!(store.schema_version().unwrap(), 1);
        assert_eq!(store.get("proxy.config").unwrap(), None);
        store
            .set("proxy.config", r#"{"proxy":{"mode":"direct"}}"#)
            .unwrap();
        assert_eq!(
            store.get("proxy.config").unwrap().as_deref(),
            Some(r#"{"proxy":{"mode":"direct"}}"#)
        );
        store
            .set("proxy.config", r#"{"proxy":{"mode":"manual"}}"#)
            .unwrap();
        assert_eq!(
            store.get("proxy.config").unwrap().as_deref(),
            Some(r#"{"proxy":{"mode":"manual"}}"#)
        );
        assert_eq!(store.keys().unwrap(), vec!["proxy.config".to_string()]);
        store.delete("proxy.config").unwrap();
        assert_eq!(store.get("proxy.config").unwrap(), None);
        drop(store);
        // Reopen: schema version persists and data remains accessible.
        let store2 = Store::open(&db).unwrap();
        assert_eq!(store2.schema_version().unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_failure_surfaces_error_when_parent_is_a_file() {
        let dir = temp_dir("bad");
        let file = dir.join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let db = file.join("pearl.db");
        let err = Store::open(&db)
            .err()
            .expect("opening under a file must fail");
        let msg = format!("{err:#}");
        assert!(msg.contains("pearl.db") || msg.contains("data dir") || msg.contains("sqlite"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persists_across_reopen() {
        let dir = temp_dir("persist");
        let db = dir.join("pearl.db");
        {
            let store = Store::open(&db).unwrap();
            store.set("theme", "dark").unwrap();
        }
        let store = Store::open(&db).unwrap();
        assert_eq!(store.get("theme").unwrap().as_deref(), Some("dark"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
