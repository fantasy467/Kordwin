//! P5-E update manifest: canonical payload + Ed25519 signature verification
//! (ring, already in the dependency tree via rustls — no new crypto crate).
//!
//! The signing private key never lives in this crate/repo; only the public
//! key is embedded in the app (`kordwin_app::update::UPDATE_PUBLIC_KEY_HEX`).
//! Verification is pure & offline-testable: parse JSON → canonical payload →
//! Ed25519 verify → validate fields. Fetch/下载/SHA-256 checks live in the app.

use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version tag mixed into the canonical payload (bump on format change).
pub const MANIFEST_CANONICAL_TAG: &str = "kordwin-update-manifest-v1";

/// Signed update manifest (JSON on the feed).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    /// Target app version, e.g. `0.2.0` (optional leading `v`).
    pub version: String,
    /// Release notes (plain text, may be empty).
    #[serde(default)]
    pub notes: String,
    /// Installer download URL (https, or http://127.0.0.1|localhost for fixtures).
    pub url: String,
    /// Lowercase hex SHA-256 of the installer bytes (64 chars).
    pub sha256: String,
    /// ISO-8601 publish timestamp (informational).
    pub published_at: String,
    /// Lowercase hex Ed25519 signature (128 chars) over [`canonical_payload`].
    #[serde(default)]
    pub signature: Option<String>,
}

/// Why a manifest was rejected (mapped to localized "what happened + next step" in the app).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    InvalidJson(String),
    MissingSignature,
    InvalidSignature,
    InvalidPublicKey,
    BadField(&'static str),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdateError::InvalidJson(e) => write!(f, "invalid manifest JSON: {e}"),
            UpdateError::MissingSignature => write!(f, "manifest signature missing"),
            UpdateError::InvalidSignature => write!(f, "manifest signature invalid"),
            UpdateError::InvalidPublicKey => write!(f, "embedded public key invalid"),
            UpdateError::BadField(fld) => write!(f, "manifest field invalid: {fld}"),
        }
    }
}

impl std::error::Error for UpdateError {}

pub fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

pub fn encode_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Deterministic bytes covered by the Ed25519 signature:
/// `tag \n` + compact JSON of `{notes, published_at, sha256, url, version}`
/// (BTreeMap → stable key order regardless of input JSON ordering).
pub fn canonical_payload(m: &UpdateManifest) -> Vec<u8> {
    let mut map: BTreeMap<&str, &str> = BTreeMap::new();
    map.insert("version", &m.version);
    map.insert("notes", &m.notes);
    map.insert("url", &m.url);
    map.insert("sha256", &m.sha256);
    map.insert("published_at", &m.published_at);
    let body = serde_json::to_string(&map).unwrap_or_default();
    format!("{MANIFEST_CANONICAL_TAG}\n{body}").into_bytes()
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_allowed_url(s: &str) -> bool {
    s.starts_with("https://")
        || s.starts_with("http://127.0.0.1:")
        || s.starts_with("http://127.0.0.1/")
        || s.starts_with("http://localhost:")
        || s.starts_with("http://localhost/")
}

/// Validate manifest fields (after signature verification).
pub fn validate_manifest(m: &UpdateManifest) -> Result<(), UpdateError> {
    if parse_version(&m.version).is_none() {
        return Err(UpdateError::BadField("version"));
    }
    if !is_allowed_url(&m.url) {
        return Err(UpdateError::BadField("url"));
    }
    if !is_valid_sha256_hex(&m.sha256) {
        return Err(UpdateError::BadField("sha256"));
    }
    if m.published_at.trim().is_empty() {
        return Err(UpdateError::BadField("published_at"));
    }
    Ok(())
}

/// Parse the JSON manifest and verify its Ed25519 signature with `pubkey_hex`.
pub fn verify_manifest_with_key(
    pubkey_hex: &str,
    raw_json: &[u8],
) -> Result<UpdateManifest, UpdateError> {
    let pk = decode_hex(pubkey_hex).ok_or(UpdateError::InvalidPublicKey)?;
    if pk.len() != 32 {
        return Err(UpdateError::InvalidPublicKey);
    }
    let m: UpdateManifest =
        serde_json::from_slice(raw_json).map_err(|e| UpdateError::InvalidJson(e.to_string()))?;
    let sig_hex = m
        .signature
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(UpdateError::MissingSignature)?;
    let sig = decode_hex(sig_hex).ok_or(UpdateError::InvalidSignature)?;
    if sig.len() != 64 {
        return Err(UpdateError::InvalidSignature);
    }
    let payload = canonical_payload(&m);
    UnparsedPublicKey::new(&ED25519, &pk)
        .verify(&payload, &sig)
        .map_err(|_| UpdateError::InvalidSignature)?;
    validate_manifest(&m)?;
    Ok(m)
}

/// `(major, minor, patch)` from `"1.2.3"` / `"v1.2.3"`; pre-release suffixes ignored.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let s = v.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// True when `remote` is strictly newer than `current`.
pub fn is_newer(remote: &str, current: &str) -> bool {
    match (parse_version(remote), parse_version(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

/// Result of comparing a verified manifest against the running version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersionDecision {
    UpdateAvailable,
    UpToDate,
    RemoteOlder,
}

pub fn decide_version(manifest: &UpdateManifest, current: &str) -> VersionDecision {
    match (parse_version(&manifest.version), parse_version(current)) {
        (Some(r), Some(c)) if r > c => VersionDecision::UpdateAvailable,
        (Some(r), Some(c)) if r == c => VersionDecision::UpToDate,
        _ => VersionDecision::RemoteOlder,
    }
}

/// Lowercase SHA-256 hex of bytes (uses `sha2`, already in the tree).
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    encode_hex(&h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn test_keypair() -> (Ed25519KeyPair, String) {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pk_hex = encode_hex(kp.public_key().as_ref());
        (kp, pk_hex)
    }

    fn signed_manifest(kp: &Ed25519KeyPair, version: &str) -> UpdateManifest {
        let mut m = UpdateManifest {
            version: version.into(),
            notes: "R2 test notes".into(),
            url: "https://example.invalid/kordwin-setup.exe".into(),
            sha256: "a".repeat(64),
            published_at: "2026-12-21T00:00:00Z".into(),
            signature: None,
        };
        let sig = kp.sign(&canonical_payload(&m));
        m.signature = Some(encode_hex(sig.as_ref()));
        m
    }

    #[test]
    fn valid_signature_verifies_and_versions_compare() {
        let (kp, pk) = test_keypair();
        assert_eq!(pk.len(), 64);
        let m = signed_manifest(&kp, "0.2.0");
        let raw = serde_json::to_vec(&m).unwrap();
        let got = verify_manifest_with_key(&pk, &raw).unwrap();
        assert_eq!(got, m);
        assert_eq!(
            decide_version(&got, "0.1.0"),
            VersionDecision::UpdateAvailable
        );
        assert_eq!(decide_version(&got, "0.2.0"), VersionDecision::UpToDate);
        assert_eq!(decide_version(&got, "0.3.0"), VersionDecision::RemoteOlder);
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert_eq!(parse_version("v1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_version("abc"), None);
        println!("UPDATE verify valid=PASS version 0.2.0>0.1.0 available / equal up_to_date PASS");
    }

    #[test]
    fn tampered_manifest_is_rejected() {
        let (kp, pk) = test_keypair();
        let m = signed_manifest(&kp, "0.2.0");
        // Tamper notes → signature no longer matches canonical payload.
        let mut bad = m.clone();
        bad.notes = "evil notes".into();
        let raw = serde_json::to_vec(&bad).unwrap();
        assert_eq!(
            verify_manifest_with_key(&pk, &raw).unwrap_err(),
            UpdateError::InvalidSignature
        );
        // Tamper url.
        let mut bad2 = m.clone();
        bad2.url = "https://evil.invalid/x.exe".into();
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&bad2).unwrap()).unwrap_err(),
            UpdateError::InvalidSignature
        );
        // Wrong public key.
        let (_kp2, pk2) = test_keypair();
        assert_eq!(
            verify_manifest_with_key(&pk2, &serde_json::to_vec(&m).unwrap()).unwrap_err(),
            UpdateError::InvalidSignature
        );
        println!("UPDATE reject tampered_notes/tampered_url/wrong_key=InvalidSignature PASS");
    }

    #[test]
    fn missing_or_malformed_signature_is_rejected() {
        let (kp, pk) = test_keypair();
        let m = signed_manifest(&kp, "0.2.0");
        // Missing signature field entirely.
        let mut no_sig = m.clone();
        no_sig.signature = None;
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&no_sig).unwrap()).unwrap_err(),
            UpdateError::MissingSignature
        );
        // Empty signature string.
        let mut empty_sig = m.clone();
        empty_sig.signature = Some("  ".into());
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&empty_sig).unwrap()).unwrap_err(),
            UpdateError::MissingSignature
        );
        // Bad hex / wrong length.
        let mut bad_hex = m.clone();
        bad_hex.signature = Some("zz".into());
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&bad_hex).unwrap()).unwrap_err(),
            UpdateError::InvalidSignature
        );
        let mut short = m.clone();
        short.signature = Some("abcd".into());
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&short).unwrap()).unwrap_err(),
            UpdateError::InvalidSignature
        );
        // Broken JSON.
        assert!(matches!(
            verify_manifest_with_key(&pk, b"{not json").unwrap_err(),
            UpdateError::InvalidJson(_)
        ));
        // Bad embedded public key.
        assert_eq!(
            verify_manifest_with_key("abcd", b"{}").unwrap_err(),
            UpdateError::InvalidPublicKey
        );
        println!("UPDATE reject missing/empty/malformed_signature/bad_json/bad_pubkey PASS");
    }

    #[test]
    fn signed_but_invalid_fields_are_rejected() {
        let (kp, pk) = test_keypair();
        let mut m = signed_manifest(&kp, "0.2.0");
        m.sha256 = "not-a-sha".into();
        m.signature = Some(encode_hex(kp.sign(&canonical_payload(&m)).as_ref()));
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&m).unwrap()).unwrap_err(),
            UpdateError::BadField("sha256")
        );
        m = signed_manifest(&kp, "0.2.0");
        m.url = "http://insecure.example/x.exe".into();
        m.signature = Some(encode_hex(kp.sign(&canonical_payload(&m)).as_ref()));
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&m).unwrap()).unwrap_err(),
            UpdateError::BadField("url")
        );
        m = signed_manifest(&kp, "banana");
        m.signature = Some(encode_hex(kp.sign(&canonical_payload(&m)).as_ref()));
        assert_eq!(
            verify_manifest_with_key(&pk, &serde_json::to_vec(&m).unwrap()).unwrap_err(),
            UpdateError::BadField("version")
        );
        println!("UPDATE signed-but-invalid sha256/url/version=BadField PASS");
    }

    #[test]
    fn sha256_hex_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
