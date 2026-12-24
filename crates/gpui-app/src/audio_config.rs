//! Reads existing Kordwin data dir: proxy.config, cookie store, credentials.
//! Secrets (cookie values, SAPISID, proxy address/credentials, tokens) are never logged.

use anyhow::{anyhow, Context, Result};
use kordwin_core::cred::CredStore;
use kordwin_proxy::config::ProxyConfigDoc;
use kordwin_proxy::relay::UpstreamProxy;
use kordwin_proxy::system_proxy::SystemProxySnapshot;
use kordwin_ytm_auth::CookieStore;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::path::Path;

pub const PROXY_CONFIG_KEY: &str = "proxy.config";

#[derive(Clone, Default)]
pub struct SessionInfo {
    pub cookie_header: String,
    pub sapisid: Option<String>,
    pub cookie_count: usize,
    pub source: &'static str,
}

impl SessionInfo {
    /// Credentials are structurally usable for a signed request. This does NOT
    /// mean they have been server-validated (Services owns that state machine).
    pub fn is_usable(&self) -> bool {
        !self.cookie_header.is_empty()
            && self
                .sapisid
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
    }
}

impl std::fmt::Debug for SessionInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionInfo")
            .field("cookie_header", &"<redacted>")
            .field("sapisid", &"<redacted>")
            .field("cookie_count", &self.cookie_count)
            .field("source", &self.source)
            .finish()
    }
}

pub fn read_proxy_doc(data_dir: &Path) -> ProxyConfigDoc {
    let db = data_dir.join("kordwin.db");
    if db.exists() {
        if let Ok(Some(raw)) = read_proxy_raw(&db) {
            match serde_json::from_str::<ProxyConfigDoc>(&raw) {
                Ok(doc) => return doc,
                Err(e) => log::warn!("proxy.config parse failed: {e}"),
            }
        }
    }
    let file = data_dir.join("proxy.config");
    if let Ok(raw) = std::fs::read_to_string(&file) {
        if let Ok(doc) = serde_json::from_str::<ProxyConfigDoc>(&raw) {
            return doc;
        }
    }
    ProxyConfigDoc::new(Default::default())
}

fn read_proxy_raw(db: &Path) -> Result<Option<String>> {
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context("open kordwin.db read-only")?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [PROXY_CONFIG_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw)
}

/// Resolve upstream from proxy.config + credentials (never prints the proxy URL).
pub fn resolve_upstream(data_dir: &Path, doc: &ProxyConfigDoc) -> Result<Option<UpstreamProxy>> {
    let creds = SpikeCreds::new(data_dir);
    let system = SystemProxySnapshot::from_env();
    UpstreamProxy::resolve(&doc.proxy, &creds, &system)
}

/// Load cookies from the same stores the CMP app uses; never logs values.
pub fn load_session(data_dir: &Path) -> SessionInfo {
    let mut jar = kordwin_ytm_auth::CookieJar::new();
    let mut source = "none";
    let mut used = false;

    let json_path = data_dir.join("auth").join("cookies.json");
    if json_path.exists() {
        let store = kordwin_ytm_auth::LinuxCookieStore::new(data_dir);
        match store.load() {
            Ok(j) if !j.is_empty() => {
                jar = j;
                source = "auth/cookies.json";
                used = true;
            }
            Ok(_) => {}
            Err(e) => log::warn!("cookie json load failed: {e:#}"),
        }
    }

    #[cfg(windows)]
    if !used {
        let bin_path = data_dir.join("auth").join("cookies.bin");
        if bin_path.exists() {
            let store = kordwin_ytm_auth::WindowsDpapiStore::with_path(bin_path);
            match store.load() {
                Ok(j) if !j.is_empty() => {
                    jar = j;
                    source = "auth/cookies.bin(dpapi)";
                    used = true;
                }
                Ok(_) => {}
                Err(e) => log::warn!("cookie dpapi load failed: {e:#}"),
            }
        }
    }

    if !used {
        for rel in ["cookies.sqlite", "auth/cookies.sqlite"] {
            let p = data_dir.join(rel);
            if p.exists() {
                if let Some(j) = load_sqlite_cookies(&p) {
                    if !j.is_empty() {
                        jar = j;
                        source = "cookies.sqlite";
                        break;
                    }
                }
            }
        }
    }

    // P9-R4: expired cookies never count as a login, and a lone SAPISID
    // without a companion session cookie is treated as incomplete/unsigned.
    jar.remove_expired(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
    );
    let complete = kordwin_ytm_auth::has_complete_youtube_auth(&jar);
    let cookie_header = if complete {
        jar.export_for_domain("music.youtube.com")
    } else {
        String::new()
    };
    let sapisid = if complete {
        jar.value("music.youtube.com", "SAPISID")
            .map(|s| s.to_string())
    } else {
        None
    };
    SessionInfo {
        cookie_header,
        sapisid,
        cookie_count: jar.len(),
        source,
    }
}

/// Best effort plaintext cookies from a Chromium/WebView `cookies` table.
/// Encrypted `encrypted_value` rows are not decrypted here (no bypass/secret logging).
fn load_sqlite_cookies(path: &Path) -> Option<kordwin_ytm_auth::CookieJar> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let mut stmt = conn
        .prepare("SELECT host_key, name, value, path, expires_utc, is_secure, is_httponly FROM cookies WHERE host_key LIKE '%youtube%'")
        .ok()?;
    let mut jar = kordwin_ytm_auth::CookieJar::new();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?.unwrap_or_else(|| "/".into()),
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        })
        .ok()?;
    let mut rows_seen = 0usize;
    for row in rows.flatten() {
        rows_seen += 1;
        let (host, name, value, path, expires, secure, http_only) = row;
        if value.is_empty() {
            continue;
        }
        // Chromium stores Unix microseconds in expires_utc (0 => session).
        let expires_unix = expires.and_then(|e| {
            if e > 0 {
                Some(e / 1_000_000 - 11_644_473_600)
            } else {
                None
            }
        });
        jar.insert(kordwin_ytm_auth::Cookie {
            name,
            value,
            domain: host.trim_start_matches('.').to_ascii_lowercase(),
            path,
            expires: expires_unix,
            secure: secure.unwrap_or(0) != 0,
            http_only: http_only.unwrap_or(0) != 0,
        });
    }
    if rows_seen > 0 && jar.is_empty() {
        log::warn!("cookies.sqlite rows={rows_seen} plaintext=0 (encrypted values unsupported)");
    }
    Some(jar)
}

pub fn load_po_token(data_dir: &Path) -> Option<String> {
    if let Ok(v) = std::env::var("KORDWIN_PO_TOKEN") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Some(v);
        }
    }
    let path = data_dir.join("auth").join("po-token");
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Credentials: Linux 0600 file / Windows Credential Manager (same target Kordwin/proxy).
pub struct SpikeCreds {
    data_dir: std::path::PathBuf,
}

impl SpikeCreds {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
        }
    }
}

impl CredStore for SpikeCreds {
    fn set(&self, _target: &str, _secret: &str) -> Result<()> {
        Err(anyhow!("spike credential store is read-only"))
    }
    fn get(&self, target: &str) -> Result<Option<String>> {
        get_cred(&self.data_dir, target)
    }
    fn delete(&self, _target: &str) -> Result<()> {
        Err(anyhow!("spike credential store is read-only"))
    }
}

#[cfg(not(windows))]
fn get_cred(data_dir: &Path, target: &str) -> Result<Option<String>> {
    kordwin_core::cred::LinuxFileStore::new(data_dir).get(target)
}

#[cfg(windows)]
fn get_cred(_data_dir: &Path, target: &str) -> Result<Option<String>> {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };
    let target_w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    if unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 {
        return Ok(None);
    }
    let cred = unsafe { &*p };
    let bytes = if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize) }
    };
    let out = String::from_utf8_lossy(bytes).to_string();
    unsafe { CredFree(p as *const _) };
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kordwin_proxy::config::{ProxyConfig, ProxyMode};
    use std::io::Write;

    #[test]
    fn reads_proxy_config_from_readonly_sqlite() {
        let dir = temp_plain("proxy");
        let conn = Connection::open(dir.join("kordwin.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL);",
        )
        .unwrap();
        let doc = ProxyConfigDoc::new(ProxyConfig {
            mode: ProxyMode::Manual,
            url: Some("socks5h://127.0.0.1:1080".into()),
            ..Default::default()
        });
        conn.execute(
            "INSERT INTO settings VALUES('proxy.config', ?1, 0)",
            [serde_json::to_string(&doc).unwrap()],
        )
        .unwrap();
        drop(conn);
        let got = read_proxy_doc(&dir);
        assert_eq!(got.proxy.mode, ProxyMode::Manual);
        assert!(got.proxy.url.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_json_cookie_store_without_printing_secrets() {
        let dir = temp_plain("cookies");
        std::fs::create_dir_all(dir.join("auth")).unwrap();
        let mut jar = kordwin_ytm_auth::CookieJar::new();
        jar.insert(kordwin_ytm_auth::Cookie {
            name: "SAPISID".into(),
            value: "sapisid_marker_secret".into(),
            domain: "music.youtube.com".into(),
            path: "/".into(),
            expires: None,
            secure: true,
            http_only: true,
        });
        jar.insert(kordwin_ytm_auth::Cookie {
            name: "HSID".into(),
            value: "hsid_marker_secret".into(),
            domain: ".youtube.com".into(),
            path: "/".into(),
            expires: None,
            secure: true,
            http_only: true,
        });
        jar.insert(kordwin_ytm_auth::Cookie {
            name: "SID".into(),
            value: "sid_marker_secret".into(),
            domain: "music.youtube.com".into(),
            path: "/".into(),
            expires: None,
            secure: true,
            http_only: true,
        });
        let mut f = std::fs::File::create(dir.join("auth/cookies.json")).unwrap();
        f.write_all(jar.to_json().unwrap().as_bytes()).unwrap();
        let info = load_session(&dir);
        assert_eq!(info.cookie_count, 3);
        assert_eq!(info.sapisid.as_deref(), Some("sapisid_marker_secret"));
        assert!(info.cookie_header.contains("HSID="));
        assert!(info.cookie_header.contains("SID="));
        assert!(info.is_usable());
        let dbg = format!("{info:?}");
        assert!(!dbg.contains("sapisid_marker_secret"));
        assert!(!dbg.contains("hsid_marker_secret"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_data_dir_is_anonymous_default_direct() {
        let dir = temp_plain("missing");
        let doc = read_proxy_doc(&dir);
        assert_eq!(doc.proxy.mode, ProxyMode::Direct);
        let info = load_session(&dir);
        assert_eq!(info.cookie_count, 0);
        assert!(info.cookie_header.is_empty());
    }

    #[test]
    fn expired_or_incomplete_cookies_are_not_a_session() {
        let dir = temp_plain("expired");
        std::fs::create_dir_all(dir.join("auth")).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut jar = kordwin_ytm_auth::CookieJar::new();
        jar.insert(kordwin_ytm_auth::Cookie {
            name: "SAPISID".into(),
            value: "expired_sapisid_marker".into(),
            domain: "music.youtube.com".into(),
            path: "/".into(),
            expires: Some(now - 120),
            secure: true,
            http_only: true,
        });
        jar.insert(kordwin_ytm_auth::Cookie {
            name: "SID".into(),
            value: "expired_sid_marker".into(),
            domain: "music.youtube.com".into(),
            path: "/".into(),
            expires: Some(now - 120),
            secure: true,
            http_only: true,
        });
        std::fs::write(dir.join("auth/cookies.json"), jar.to_json().unwrap()).unwrap();
        let info = load_session(&dir);
        assert_eq!(info.cookie_count, 0);
        assert!(info.cookie_header.is_empty());
        assert!(info.sapisid.is_none());
        assert!(!info.is_usable());

        // Fresh SAPISID alone (no SID / __Secure-3PSID / HSID) is incomplete.
        let mut partial = kordwin_ytm_auth::CookieJar::new();
        partial.insert(kordwin_ytm_auth::Cookie {
            name: "SAPISID".into(),
            value: "lonely_sapisid_marker".into(),
            domain: "music.youtube.com".into(),
            path: "/".into(),
            expires: Some(now + 3600),
            secure: true,
            http_only: true,
        });
        std::fs::write(dir.join("auth/cookies.json"), partial.to_json().unwrap()).unwrap();
        let info = load_session(&dir);
        assert!(!info.is_usable());
        assert!(info.cookie_header.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_plain(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-audio-spike-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }
}
