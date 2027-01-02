//! SQLite settings store for Kordwin (`<data_dir>/kordwin.db`, rusqlite bundled).
//!
//! Schema (user_version = 2):
//!   settings(key, value, updated_at) — v1
//!   cache_pages(key, json, fetched_at) — v2
//!   search_history(query, searched_at) — v2
//!   image_lru(url, path, bytes, last_used_at) — v2 (logic in R2)
//!   session_meta(key, value) — v2

use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA_VERSION: i32 = 2;

pub struct Store {
    conn: Mutex<Connection>,
    path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachePage {
    pub json: String,
    pub fetched_at: i64,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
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
        let mut version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(anyhow!(
                "database schema version {version} is newer than supported {SCHEMA_VERSION}"
            ));
        }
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
            version = 1;
        }
        if version == 1 {
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE IF NOT EXISTS cache_pages (
                     key TEXT PRIMARY KEY,
                     json TEXT NOT NULL,
                     fetched_at INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS search_history (
                     query TEXT PRIMARY KEY,
                     searched_at INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS image_lru (
                     url TEXT PRIMARY KEY,
                     path TEXT NOT NULL,
                     bytes INTEGER NOT NULL,
                     last_used_at INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS session_meta (
                     key TEXT PRIMARY KEY,
                     value TEXT NOT NULL
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
            version = 2;
        }
        let _ = version;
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

    // ---------- schema v2: cache_pages ----------

    pub fn get_page(&self, key: &str) -> Result<Option<CachePage>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let row = conn
            .query_row(
                "SELECT json, fetched_at FROM cache_pages WHERE key = ?1",
                params![key],
                |r| {
                    Ok(CachePage {
                        json: r.get::<_, String>(0)?,
                        fetched_at: r.get::<_, i64>(1)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Insert or replace a cached page; returns the stored unix timestamp (seconds).
    pub fn set_page(&self, key: &str, json: &str, fetched_at: Option<i64>) -> Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let ts = fetched_at.unwrap_or_else(now_secs);
        conn.execute(
            "INSERT INTO cache_pages(key, json, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET json = excluded.json, fetched_at = excluded.fetched_at",
            params![key, json, ts],
        )?;
        Ok(ts)
    }

    pub fn delete_page(&self, key: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        conn.execute("DELETE FROM cache_pages WHERE key = ?1", params![key])?;
        Ok(())
    }

    // ---------- schema v2: search_history (latest 10) ----------

    pub fn record_search(&self, query: &str) -> Result<()> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(());
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let ts = now_millis();
        conn.execute(
            "INSERT INTO search_history(query, searched_at) VALUES (?1, ?2)
             ON CONFLICT(query) DO UPDATE SET searched_at = excluded.searched_at",
            params![q, ts],
        )?;
        conn.execute(
            "DELETE FROM search_history WHERE query NOT IN (
                 SELECT query FROM search_history ORDER BY searched_at DESC, rowid DESC LIMIT 10
             )",
            [],
        )?;
        Ok(())
    }

    pub fn search_history(&self) -> Result<Vec<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT query FROM search_history ORDER BY searched_at DESC, rowid DESC LIMIT 10",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn clear_search_history(&self) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        conn.execute("DELETE FROM search_history", [])?;
        Ok(())
    }

    // ---------- schema v2: session_meta ----------

    pub fn get_meta(&self, key: &str) -> Result<Option<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let v = conn
            .query_row(
                "SELECT value FROM session_meta WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(v)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        conn.execute(
            "INSERT INTO session_meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // ---------- schema v2: image_lru ----------

    pub fn get_image(&self, url: &str) -> Result<Option<(String, i64, i64)>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let row = conn
            .query_row(
                "SELECT path, bytes, last_used_at FROM image_lru WHERE url = ?1",
                params![url],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Upsert an image_lru row; returns the stored last_used_at timestamp.
    pub fn put_image(&self, url: &str, path: &str, bytes: i64, last_used_at: i64) -> Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        conn.execute(
            "INSERT INTO image_lru(url, path, bytes, last_used_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(url) DO UPDATE SET path = excluded.path, bytes = excluded.bytes, last_used_at = excluded.last_used_at",
            params![url, path, bytes, last_used_at],
        )?;
        Ok(last_used_at)
    }

    pub fn touch_image(&self, url: &str, last_used_at: i64) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        conn.execute(
            "UPDATE image_lru SET last_used_at = ?2 WHERE url = ?1",
            params![url, last_used_at],
        )?;
        Ok(())
    }

    pub fn delete_image(&self, url: &str) -> Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        conn.execute("DELETE FROM image_lru WHERE url = ?1", params![url])?;
        Ok(())
    }

    /// Rows ordered oldest first (by last_used_at then rowid), for LRU eviction.
    pub fn images_oldest_first(&self) -> Result<Vec<(String, String, i64)>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT url, path, bytes FROM image_lru ORDER BY last_used_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn image_dir_total_bytes(&self) -> Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("store mutex poisoned"))?;
        let v: i64 = conn.query_row("SELECT COALESCE(SUM(bytes), 0) FROM image_lru", [], |r| {
            r.get(0)
        })?;
        Ok(v)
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
            "kordwin-store-{tag}-{}-{}",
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
        let db = dir.join("kordwin.db");
        let store = Store::open(&db).unwrap();
        assert_eq!(store.schema_version().unwrap(), 2);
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
        assert_eq!(store2.schema_version().unwrap(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_failure_surfaces_error_when_parent_is_a_file() {
        let dir = temp_dir("bad");
        let file = dir.join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let db = file.join("kordwin.db");
        let err = Store::open(&db)
            .err()
            .expect("opening under a file must fail");
        let msg = format!("{err:#}");
        assert!(msg.contains("kordwin.db") || msg.contains("data dir") || msg.contains("sqlite"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persists_across_reopen() {
        let dir = temp_dir("persist");
        let db = dir.join("kordwin.db");
        {
            let store = Store::open(&db).unwrap();
            store.set("theme", "dark").unwrap();
        }
        let store = Store::open(&db).unwrap();
        assert_eq!(store.get("theme").unwrap().as_deref(), Some("dark"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod v2_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-store-v2-{tag}-{}-{}",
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
    fn migrates_v1_database_to_v2_preserving_settings_idempotently() {
        let dir = temp_dir("migrate");
        let db = dir.join("kordwin.db");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL);
                 INSERT INTO settings VALUES ('proxy.config', '{\"legacy\":true}', 1);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let store = Store::open(&db).unwrap();
        assert_eq!(store.schema_version().unwrap(), 2);
        assert_eq!(
            store.get("proxy.config").unwrap().as_deref(),
            Some("{\"legacy\":true}")
        );
        // v2 tables exist and work on the migrated DB
        store
            .set_page("home", "{\"sections\":[]}", Some(1000))
            .unwrap();
        let page = store.get_page("home").unwrap().unwrap();
        assert_eq!(page.json, "{\"sections\":[]}");
        assert_eq!(page.fetched_at, 1000);
        drop(store);
        // Re-opening is idempotent and keeps data.
        let store2 = Store::open(&db).unwrap();
        assert_eq!(store2.schema_version().unwrap(), 2);
        assert_eq!(
            store2.get("proxy.config").unwrap().as_deref(),
            Some("{\"legacy\":true}")
        );
        assert_eq!(store2.get_page("home").unwrap().unwrap().fetched_at, 1000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_pages_roundtrip_update_delete() {
        let dir = temp_dir("pages");
        let store = Store::open(&dir.join("kordwin.db")).unwrap();
        assert!(store.get_page("home").unwrap().is_none());
        let ts = store.set_page("home", "{\"v\":1}", Some(123)).unwrap();
        assert_eq!(ts, 123);
        assert_eq!(store.get_page("home").unwrap().unwrap().json, "{\"v\":1}");
        let ts2 = store.set_page("home", "{\"v\":2}", Some(456)).unwrap();
        assert_eq!(ts2, 456);
        assert_eq!(store.get_page("home").unwrap().unwrap().json, "{\"v\":2}");
        store.delete_page("home").unwrap();
        assert!(store.get_page("home").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_history_keeps_latest_ten_and_dedupes() {
        let dir = temp_dir("history");
        let store = Store::open(&dir.join("kordwin.db")).unwrap();
        for i in 0..12 {
            store.record_search(&format!("query-{i:02}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let h = store.search_history().unwrap();
        assert_eq!(h.len(), 10);
        assert_eq!(h[0], "query-11");
        assert!(h.contains(&"query-11".to_string()));
        assert!(!h.contains(&"query-00".to_string()));
        assert!(!h.contains(&"query-01".to_string()));
        std::thread::sleep(std::time::Duration::from_millis(2));
        store.record_search("query-05").unwrap();
        let h2 = store.search_history().unwrap();
        assert_eq!(h2.len(), 10);
        assert_eq!(h2[0], "query-05");
        store.record_search("   ").unwrap();
        assert_eq!(store.search_history().unwrap().len(), 10);
        store.clear_search_history().unwrap();
        assert!(store.search_history().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_meta_roundtrip() {
        let dir = temp_dir("meta");
        let store = Store::open(&dir.join("kordwin.db")).unwrap();
        assert_eq!(store.get_meta("visitor_data").unwrap(), None);
        store.set_meta("visitor_data", "CgtTEST").unwrap();
        assert_eq!(
            store.get_meta("visitor_data").unwrap().as_deref(),
            Some("CgtTEST")
        );
        store.set_meta("visitor_data", "CgtNEW").unwrap();
        assert_eq!(
            store.get_meta("visitor_data").unwrap().as_deref(),
            Some("CgtNEW")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
