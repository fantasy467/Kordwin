//! Fixture sanitizer (P2-B): raw InnerTube JSON never enters the repository.
//! Drops headers-like keys, menu/feedback blobs, avatar URLs, and replaces token
//! fields (`visitorData`, `visitorId`, `clickTrackingParams`, `transactionId`,
//! `continuation`, `trackingParams`) with `REDACTED_TOKEN`.

use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SanitizeStats {
    pub tokens_redacted: usize,
    pub keys_removed: usize,
    pub urls_scrubbed: usize,
    pub strings_scrubbed: usize,
}

const TOKEN_KEYS: [&str; 6] = [
    "visitordata",
    "visitorid",
    "clicktrackingparams",
    "transactionid",
    "continuation",
    "trackingparams",
];

const SCRUB_MARKERS: [&str; 11] = [
    "sapisid",
    "__secure-",
    "hsisd",
    "ssid=",
    "apisid",
    "login_info",
    "sid=",
    "@gmail",
    "@googlemail",
    "consistency=",
    "cookie",
];

fn remove_key(kl: &str) -> bool {
    kl.starts_with("x-goog-")
        || matches!(
            kl,
            "set-cookie"
                | "authorization"
                | "feedbackendpoint"
                | "feedbacktoken"
                | "menu"
                | "email"
                | "channelhandle"
        )
        || kl.contains("avatar")
}

/// Remove security-sensitive / personal / bulky interactive blobs in place.
pub fn sanitize_value(value: &mut Value) -> SanitizeStats {
    let mut stats = SanitizeStats::default();
    visit(value, &mut stats);
    stats
}

fn visit(v: &mut Value, st: &mut SanitizeStats) {
    match v {
        Value::Object(map) => {
            let keys: Vec<String> = map.keys().cloned().collect();
            for k in keys {
                let kl = k.to_ascii_lowercase();
                if remove_key(&kl) {
                    map.remove(&k);
                    st.keys_removed += 1;
                    continue;
                }
                if TOKEN_KEYS.contains(&kl.as_str()) {
                    if let Some(slot) = map.get_mut(&k) {
                        *slot = Value::String("REDACTED_TOKEN".to_string());
                        st.tokens_redacted += 1;
                    }
                    continue;
                }
                if let Some(slot) = map.get_mut(&k) {
                    visit(slot, st);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                visit(item, st);
            }
        }
        Value::String(s) => {
            if let Some(new_s) = scrub_string(s, st) {
                *s = new_s;
            }
        }
        _ => {}
    }
}

fn scrub_string(s: &str, st: &mut SanitizeStats) -> Option<String> {
    let low = s.to_ascii_lowercase();
    if SCRUB_MARKERS.iter().any(|m| low.contains(m)) {
        st.strings_scrubbed += 1;
        return Some("REDACTED".to_string());
    }
    if low.starts_with("https://yt3.googleusercontent.com")
        || low.contains("yt3.googleusercontent.com")
    {
        st.urls_scrubbed += 1;
        return Some("https://sanitized.invalid/avatar.jpg".to_string());
    }
    if s.trim_start().starts_with('@') && s.trim().len() > 1 {
        st.strings_scrubbed += 1;
        return Some("REDACTED_HANDLE".to_string());
    }
    if low.contains("feedback") && low.contains("http") {
        st.urls_scrubbed += 1;
        return Some("https://sanitized.invalid/feedback".to_string());
    }
    None
}

/// Apply `sanitize_value` to a top-level object and return stats (helper for tests).
pub fn sanitize_top(value: &mut Value) -> SanitizeStats {
    sanitize_value(value)
}

/// Cheap summary of remaining potentially-sensitive markers (for self-check).
pub fn sensitive_marker_counts(text: &str) -> BTreeMap<&'static str, usize> {
    let mut out = BTreeMap::new();
    let low = text.to_ascii_lowercase();
    for m in [
        "sapisid",
        "__secure-",
        "hsid",
        "ssid",
        "apisid",
        "login_info",
        "sid=",
        "@gmail",
        "@googlemail",
    ] {
        let c = low.matches(m).count();
        if c > 0 {
            out.insert(m, c);
        }
    }
    out
}
