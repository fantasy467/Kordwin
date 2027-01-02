//! P9-R3 automatic update (shared core::update verifier) (verified feed): check → verify Ed25519 signature →
//! compare version → user-confirmed download → SHA-256 verify → launch
//! installer. Zero telemetry: the only outbound request is a plain GET of the
//! configured manifest with no user/device identifiers, always via `Egress`.
//!
//! Trust anchor: [`UPDATE_PUBLIC_KEY_HEX`] is embedded in the binary; the
//! signing private key never lives in the repository (sandbox-only, chmod 600).

use kordwin_core::update::{
    decide_version, sha256_hex, verify_manifest_with_key, UpdateError, UpdateManifest,
    VersionDecision,
};
use kordwin_proxy::Egress;
use std::path::{Path, PathBuf};

/// Ed25519 public key (32 bytes hex) embedded as the update trust anchor.
pub const UPDATE_PUBLIC_KEY_HEX: &str =
    "eb6b87e3f4bb08b3ab68276db1c6aa541def4fdf32f26247aae2d6aee4fcb51f";
/// SHA-256 fingerprint of the raw public key bytes (informational only).
pub const UPDATE_PUBLIC_KEY_FINGERPRINT: &str =
    "85abfc05a7d83b905bc2ba42d6676ef5bbad3697c80c4f3f0bf734620e129418";

/// Environment variable overriding the feed URL (highest precedence).
pub const FEED_URL_ENV: &str = "KORDWIN_UPDATE_FEED_URL";
/// Store kv key holding a user-configured feed URL.
pub const KV_FEED_URL: &str = "update.feed_url";
/// Store kv key for the "auto check on startup" switch ("1" = on; default off).
pub const KV_AUTO_CHECK: &str = "update.auto_check";
/// Hard cap for the manifest JSON (bytes).
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// Hard cap for the downloaded installer (bytes).
pub const MAX_INSTALLER_BYTES: u64 = 80 * 1024 * 1024;

/// Error categories mapped to localized "what happened + next step" copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateErrorKind {
    NotConfigured,
    InvalidFeedUrl,
    Network,
    HttpStatus(u16),
    InvalidManifest,
    MissingSignature,
    InvalidSignature,
    HashMismatch,
    InstallerTooLarge,
    Io,
}

/// Detailed update failure; `kind()` feeds UI copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateFailure {
    NotConfigured,
    InvalidFeedUrl,
    Network(String),
    HttpStatus(u16),
    InvalidManifest,
    MissingSignature,
    InvalidSignature,
    HashMismatch { expected: String, actual: String },
    InstallerTooLarge(u64),
    Io(String),
}

impl UpdateFailure {
    pub fn kind(&self) -> UpdateErrorKind {
        match self {
            UpdateFailure::NotConfigured => UpdateErrorKind::NotConfigured,
            UpdateFailure::InvalidFeedUrl => UpdateErrorKind::InvalidFeedUrl,
            UpdateFailure::Network(_) => UpdateErrorKind::Network,
            UpdateFailure::HttpStatus(c) => UpdateErrorKind::HttpStatus(*c),
            UpdateFailure::InvalidManifest => UpdateErrorKind::InvalidManifest,
            UpdateFailure::MissingSignature => UpdateErrorKind::MissingSignature,
            UpdateFailure::InvalidSignature => UpdateErrorKind::InvalidSignature,
            UpdateFailure::HashMismatch { .. } => UpdateErrorKind::HashMismatch,
            UpdateFailure::InstallerTooLarge(_) => UpdateErrorKind::InstallerTooLarge,
            UpdateFailure::Io(_) => UpdateErrorKind::Io,
        }
    }

    /// Short diagnostic detail (never contains secrets; URLs are stripped by
    /// callers before construction).
    pub fn detail(&self) -> String {
        match self {
            UpdateFailure::NotConfigured => "feed url not configured".into(),
            UpdateFailure::InvalidFeedUrl => {
                "feed url must be https:// (or http://127.0.0.1|localhost for fixtures)".into()
            }
            UpdateFailure::Network(e) => format!("network error: {e}"),
            UpdateFailure::HttpStatus(c) => format!("manifest HTTP status {c}"),
            UpdateFailure::InvalidManifest => "manifest JSON/fields invalid".into(),
            UpdateFailure::MissingSignature => "manifest signature missing".into(),
            UpdateFailure::InvalidSignature => "manifest signature verification failed".into(),
            UpdateFailure::HashMismatch { expected, actual } => {
                format!("sha256 mismatch: expected {expected}, got {actual}")
            }
            UpdateFailure::InstallerTooLarge(n) => format!("installer {n} bytes exceeds cap"),
            UpdateFailure::Io(e) => format!("io error: {e}"),
        }
    }
}

impl std::fmt::Display for UpdateFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.detail())
    }
}

impl UpdateFailure {
    /// Chinese, user-readable message with a concrete next step.
    pub fn zh_message(&self) -> String {
        match self.kind() {
            UpdateErrorKind::NotConfigured => "暂无可用更新（当前未配置更新源）".into(),
            UpdateErrorKind::InvalidFeedUrl => {
                "更新源地址无效：请检查设置中的更新源（仅支持 https 或本机测试地址）".into()
            }
            UpdateErrorKind::Network => "网络连接失败：请检查网络或代理设置后重试".into(),
            UpdateErrorKind::HttpStatus(code) => {
                format!("更新源返回 HTTP {code}：请稍后重试或检查更新源")
            }
            UpdateErrorKind::InvalidManifest => "更新清单格式无效：请联系发布者或稍后重试".into(),
            UpdateErrorKind::MissingSignature => {
                "更新清单缺少签名：已拒绝该更新，请联系发布者".into()
            }
            UpdateErrorKind::InvalidSignature => {
                "更新验签失败：清单签名无效，已拒绝该更新，请联系发布者".into()
            }
            UpdateErrorKind::HashMismatch => {
                "安装包校验失败：SHA-256 不匹配，已删除下载文件，请重试".into()
            }
            UpdateErrorKind::InstallerTooLarge => {
                "安装包超过大小限制：已拒绝下载，请联系发布者".into()
            }
            UpdateErrorKind::Io => "写入更新文件失败：请检查磁盘空间与目录权限后重试".into(),
        }
    }
}

/// Outcome of a verified feed check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate { latest: String },
    Available { manifest: UpdateManifest },
    RemoteOlder { remote: String },
}

/// UI state machine for the About · Software Update section.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateUiState {
    Idle,
    NotConfigured,
    Checking,
    UpToDate {
        version: String,
    },
    Available {
        manifest: UpdateManifest,
    },
    Downloading {
        version: String,
    },
    Downloaded {
        version: String,
        path: PathBuf,
    },
    Installing {
        version: String,
    },
    Failed {
        kind: UpdateErrorKind,
        detail: String,
    },
}

/// Feed URL resolution: environment variable overrides the kv value; blank
/// values count as unset. Pure so it is unit-testable without touching env.
pub fn resolve_feed_url_with(kv: Option<&str>, env: Option<&str>) -> Option<String> {
    let pick = |s: &str| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    };
    env.and_then(pick).or_else(|| kv.and_then(pick))
}

/// Resolve the effective feed URL (`KORDWIN_UPDATE_FEED_URL` > `update.feed_url`).
pub fn resolve_feed_url(kv: Option<&str>) -> Option<String> {
    let env = std::env::var(FEED_URL_ENV).ok();
    resolve_feed_url_with(kv, env.as_deref())
}

/// Feed / manifest URLs: HTTPS only, or plain HTTP on loopback for local
/// fixtures/tests (mirrors the core manifest URL policy).
pub fn is_allowed_update_url(url: &str) -> bool {
    let u = url.trim();
    if u.starts_with("https://") && u.len() > "https://".len() {
        return true;
    }
    let rest = match u.strip_prefix("http://") {
        Some(r) => r,
        None => return false,
    };
    let host = rest.split(['/', ':']).next().unwrap_or("");
    matches!(host, "127.0.0.1" | "localhost") && rest.len() > host.len()
}

/// Extract the manifest URL for the canonical signed payload verification.
pub fn map_core_error(e: UpdateError) -> UpdateFailure {
    match e {
        UpdateError::InvalidJson(_) => UpdateFailure::InvalidManifest,
        UpdateError::MissingSignature => UpdateFailure::MissingSignature,
        UpdateError::InvalidSignature => UpdateFailure::InvalidSignature,
        UpdateError::InvalidPublicKey => UpdateFailure::InvalidManifest,
        UpdateError::BadField(_) => UpdateFailure::InvalidManifest,
    }
}

/// GET the manifest via `Egress` with a hard byte cap (streamed).
async fn fetch_manifest_bytes(egress: &Egress, url: &str) -> Result<Vec<u8>, UpdateFailure> {
    let resp = egress
        .get(url)
        .await
        .map_err(|e| UpdateFailure::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(UpdateFailure::HttpStatus(status));
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_MANIFEST_BYTES {
            return Err(UpdateFailure::InvalidManifest);
        }
    }
    let mut buf: Vec<u8> = Vec::new();
    let mut resp = resp;
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if buf.len() + chunk.len() > MAX_MANIFEST_BYTES {
                    return Err(UpdateFailure::InvalidManifest);
                }
                buf.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => return Err(UpdateFailure::Network(e.to_string())),
        }
    }
    Ok(buf)
}

/// Full verified feed check: fetch → Ed25519 verify → version compare.
/// `pubkey_hex` is injectable so tests can use ephemeral key pairs.
pub async fn check_update_feed_with_key(
    egress: &Egress,
    feed_url: &str,
    pubkey_hex: &str,
    current_version: &str,
) -> Result<UpdateCheckOutcome, UpdateFailure> {
    if feed_url.trim().is_empty() {
        return Err(UpdateFailure::NotConfigured);
    }
    if !is_allowed_update_url(feed_url) {
        return Err(UpdateFailure::InvalidFeedUrl);
    }
    let raw = fetch_manifest_bytes(egress, feed_url.trim()).await?;
    let manifest = verify_manifest_with_key(pubkey_hex, &raw).map_err(map_core_error)?;
    Ok(match decide_version(&manifest, current_version) {
        VersionDecision::UpdateAvailable => UpdateCheckOutcome::Available { manifest },
        VersionDecision::UpToDate => UpdateCheckOutcome::UpToDate {
            latest: manifest.version.clone(),
        },
        VersionDecision::RemoteOlder => UpdateCheckOutcome::RemoteOlder {
            remote: manifest.version.clone(),
        },
    })
}

/// Check against the embedded public key.
pub async fn check_update_feed(
    egress: &Egress,
    feed_url: &str,
    current_version: &str,
) -> Result<UpdateCheckOutcome, UpdateFailure> {
    check_update_feed_with_key(egress, feed_url, UPDATE_PUBLIC_KEY_HEX, current_version).await
}

/// Safe installer file name derived from the manifest version (no path chars).
pub fn installer_file_name(version: &str) -> String {
    // Whitelist [A-Za-z0-9._-]; collapse/forbid ".." and leading separators so
    // a hostile manifest version can never escape the updates directory.
    let mut safe = String::new();
    for c in version.chars() {
        if safe.len() >= 32 {
            break;
        }
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
            safe.push(c);
        } else if c == '.' && !safe.is_empty() && !safe.ends_with('.') {
            safe.push('.');
        }
    }
    let safe = safe.trim_end_matches('.').to_string();
    let safe = if safe.is_empty() {
        "unknown".to_string()
    } else {
        safe
    };
    format!("kordwin-setup-{safe}.exe")
}

/// Download the installer referenced by a verified manifest into `out_dir`
/// (streamed, capped, SHA-256 verified). A mismatching/oversized download is
/// deleted so a bad file is never left for the installer step.
pub async fn download_update_to(
    egress: &Egress,
    manifest: &UpdateManifest,
    out_dir: &Path,
) -> Result<PathBuf, UpdateFailure> {
    use sha2::{Digest, Sha256};
    if !is_allowed_update_url(&manifest.url) {
        return Err(UpdateFailure::InvalidFeedUrl);
    }
    let expected = manifest.sha256.trim().to_ascii_lowercase();
    let resp = egress
        .get(manifest.url.trim())
        .await
        .map_err(|e| UpdateFailure::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(UpdateFailure::HttpStatus(status));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_INSTALLER_BYTES {
            return Err(UpdateFailure::InstallerTooLarge(len));
        }
    }
    std::fs::create_dir_all(out_dir).map_err(|e| UpdateFailure::Io(e.to_string()))?;
    let dest = out_dir.join(installer_file_name(&manifest.version));
    let tmp = out_dir.join(format!("{}.part", installer_file_name(&manifest.version)));
    let mut file = std::fs::File::create(&tmp).map_err(|e| UpdateFailure::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut resp = resp;
    let read_result: Result<(), UpdateFailure> = async {
        loop {
            match resp.chunk().await {
                Ok(Some(chunk)) => {
                    total += chunk.len() as u64;
                    if total > MAX_INSTALLER_BYTES {
                        return Err(UpdateFailure::InstallerTooLarge(total));
                    }
                    hasher.update(&chunk);
                    std::io::Write::write_all(&mut file, &chunk)
                        .map_err(|e| UpdateFailure::Io(e.to_string()))?;
                }
                Ok(None) => break,
                Err(e) => return Err(UpdateFailure::Network(e.to_string())),
            }
        }
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = read_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let actual = kordwin_core::update::encode_hex(&hasher.finalize());
    if actual != expected {
        let _ = std::fs::remove_file(&tmp);
        return Err(UpdateFailure::HashMismatch { expected, actual });
    }
    if let Err(e) = std::fs::rename(&tmp, &dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(UpdateFailure::Io(e.to_string()));
    }
    log::info!(
        "update downloaded version={} bytes={total} sha256_ok=1",
        manifest.version
    );
    Ok(dest)
}

/// Installer arguments for silent per-user install (used by `/S` G3 scripts).
pub const INSTALLER_SILENT_ARGS: [&str; 1] = ["/S"];

/// Launch an installer with an injectable spawn function (pure-testable).
pub fn launch_installer_with(
    path: &Path,
    launcher: impl FnOnce(&Path, &[&str]) -> Result<(), String>,
) -> Result<(), UpdateFailure> {
    if !path.is_file() {
        return Err(UpdateFailure::Io(format!(
            "installer file missing: {}",
            path.display()
        )));
    }
    launcher(path, &INSTALLER_SILENT_ARGS).map_err(UpdateFailure::Io)
}

/// Launch the downloaded installer (`/S` silent per-user install).
#[cfg(windows)]
pub fn launch_installer(path: &Path) -> Result<(), UpdateFailure> {
    launch_installer_with(path, |p, args| {
        std::process::Command::new(p)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

/// Non-Windows builds cannot execute a Windows installer; callers see a
/// localized error ("next step: run on Windows / check permissions").
#[cfg(not(windows))]
pub fn launch_installer(path: &Path) -> Result<(), UpdateFailure> {
    launch_installer_with(path, |_p, _args| {
        Err("installer launch is only supported on Windows".to_string())
    })
}

/// Convenience: compare a manifest's SHA-256 hex against bytes (used by tests).
pub fn sha256_matches(manifest: &UpdateManifest, bytes: &[u8]) -> bool {
    sha256_hex(bytes).eq_ignore_ascii_case(manifest.sha256.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_public_key_is_valid_32_bytes() {
        let pk = kordwin_core::update::decode_hex(UPDATE_PUBLIC_KEY_HEX).unwrap();
        assert_eq!(pk.len(), 32);
        assert_eq!(sha256_hex(&pk), UPDATE_PUBLIC_KEY_FINGERPRINT);
    }

    #[test]
    fn url_policy_and_feed_resolution() {
        assert_eq!(resolve_feed_url_with(None, None), None);
        assert_eq!(resolve_feed_url_with(Some(" "), Some("")), None);
        assert!(is_allowed_update_url("https://updates.example/feed.json"));
        assert!(is_allowed_update_url("http://127.0.0.1:8080/feed.json"));
        assert!(!is_allowed_update_url("http://updates.example/feed.json"));
        assert!(!is_allowed_update_url("file:///etc/passwd"));
    }

    #[test]
    fn sanitized_installer_name_and_chinese_errors() {
        assert_eq!(installer_file_name("0.2.0"), "kordwin-setup-0.2.0.exe");
        assert_eq!(installer_file_name("../../evil"), "kordwin-setup-evil.exe");
        for f in [
            UpdateFailure::NotConfigured,
            UpdateFailure::Network("x".into()),
            UpdateFailure::InvalidSignature,
            UpdateFailure::HashMismatch {
                expected: "a".into(),
                actual: "b".into(),
            },
        ] {
            let msg = f.zh_message();
            assert!(
                msg.chars().any(|c| c >= '\u{4e00}'),
                "expected Chinese message for {f:?}"
            );
            assert!(!msg.is_empty());
        }
    }
}
