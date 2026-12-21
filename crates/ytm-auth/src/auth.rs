//! `SAPISIDHASH` auth header and session state machine.
//! Never logs SAPISID or the derived hash.

use sha1::{Digest, Sha1};

pub const YTM_ORIGIN: &str = "https://music.youtube.com";

/// Compute the `SAPISIDHASH <ts>_<sha1("ts SAPISID origin")>` value for a
/// timestamp. Returns `None` when SAPISID is empty (anonymous session).
pub fn sapisidhash_at(sapisid: &str, origin: &str, ts: i64) -> Option<String> {
    if sapisid.trim().is_empty() {
        return None;
    }
    let material = format!("{} {} {}", ts, sapisid, origin);
    let mut h = Sha1::new();
    h.update(material.as_bytes());
    let hex = hex_encode(&h.finalize());
    Some(format!("{}_{}", ts, hex))
}

/// Compute with the current wall-clock timestamp.
pub fn sapisidhash(sapisid: &str) -> Option<String> {
    sapisidhash_at(sapisid, YTM_ORIGIN, now_secs())
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn hex_encode(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 0xf) as usize] as char);
    }
    s
}

/// The Authorization header value, or `None` when anonymous.
#[derive(Clone, PartialEq, Eq)]
pub enum AuthHeader {
    None,
    SapisidHash(String),
}

impl AuthHeader {
    pub fn from_sapisid(sapisid: &str) -> Self {
        match sapisidhash(sapisid) {
            Some(h) => AuthHeader::SapisidHash(format!("SAPISIDHASH {}", h)),
            None => AuthHeader::None,
        }
    }

    /// Header value ready for `Authorization:` (never logged by callers).
    pub fn value(&self) -> Option<&str> {
        match self {
            AuthHeader::None => None,
            AuthHeader::SapisidHash(v) => Some(v),
        }
    }

    pub fn is_authenticated(&self) -> bool {
        matches!(self, AuthHeader::SapisidHash(_))
    }
}

impl std::fmt::Debug for AuthHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthHeader::None => f.write_str("AuthHeader::None"),
            AuthHeader::SapisidHash(_) => f.write_str("AuthHeader::SapisidHash(<redacted>)"),
        }
    }
}

/// Session state. `Expired` keeps cached data readable and shows an inline
/// banner; it never auto-retries or pops a modal (D18 / task spec).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Anonymous,
    Authenticated,
    Expired,
}

impl SessionState {
    pub fn is_authenticated(self) -> bool {
        self == SessionState::Authenticated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sapisidhash_fixed_vector() {
        // ts=1700000000, SAPISID_FIXTURE=test_sapisid_vector, origin=music.youtube.com
        // sha1("1700000000 test_sapisid_vector https://music.youtube.com")
        let got = sapisidhash_at("test_sapisid_vector", YTM_ORIGIN, 1_700_000_000).unwrap();
        assert_eq!(got, "1700000000_2d964043ca62109a87de1dc413edbfb4a823c508");
    }

    #[test]
    fn sapisidhash_empty_is_none() {
        assert_eq!(sapisidhash_at("", YTM_ORIGIN, 1), None);
    }

    #[test]
    fn auth_header_redacted_and_value() {
        let h = AuthHeader::from_sapisid("test_sapisid_vector");
        assert!(h.is_authenticated());
        assert!(h.value().unwrap().starts_with("SAPISIDHASH "));
        assert!(!format!("{:?}", h).contains("test_sapisid_vector"));
    }

    #[test]
    fn session_state_transitions() {
        assert!(!SessionState::Anonymous.is_authenticated());
        assert!(SessionState::Authenticated.is_authenticated());
        assert!(!SessionState::Expired.is_authenticated());
    }
}
