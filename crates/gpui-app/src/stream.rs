//! Pure player-response parsing / stream URL helpers (no network, no secrets logged).
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, PartialEq, Eq)]
pub struct StreamFormat {
    pub itag: u64,
    pub mime: String,
    pub bitrate: u64,
    pub content_length: Option<u64>,
    pub duration_ms: Option<u64>,
    pub audio_quality: Option<String>,
    pub url: Option<String>,
    pub signature_cipher: Option<String>,
    pub init_range: Option<(u64, u64)>,
    pub index_range: Option<(u64, u64)>,
    /// Key names present on this adaptiveFormats entry (for safe diagnostics; values never logged).
    pub field_keys: Vec<String>,
}

impl std::fmt::Debug for StreamFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamFormat")
            .field("itag", &self.itag)
            .field("mime", &self.mime)
            .field("bitrate", &self.bitrate)
            .field("content_length", &self.content_length)
            .field("duration_ms", &self.duration_ms)
            .field("audio_quality", &self.audio_quality)
            .field("has_url", &self.url.is_some())
            .field("has_cipher", &self.signature_cipher.is_some())
            .field("field_keys", &self.field_keys)
            .finish()
    }
}

impl StreamFormat {
    pub fn is_aac_mp4(&self) -> bool {
        self.mime.contains("audio/mp4") && self.mime.contains("mp4a")
    }
    pub fn is_opus(&self) -> bool {
        self.mime.contains("audio/webm") && self.mime.contains("opus")
    }
    pub fn decodable_with_symphonia(&self) -> bool {
        self.is_aac_mp4()
    }
    pub fn audio_bytes_per_sec(&self) -> f64 {
        (self.bitrate as f64 / 8.0).max(1.0)
    }
    pub fn duration_secs(&self) -> Option<f64> {
        self.duration_ms.map(|ms| ms as f64 / 1000.0)
    }
}

fn parse_range_pair(v: Option<&Value>) -> Option<(u64, u64)> {
    let v = v?;
    let num = |x: Option<&Value>| -> Option<u64> {
        x.and_then(|k| {
            k.as_u64()
                .or_else(|| k.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        })
    };
    let s = num(v.get("start"))?;
    let e = num(v.get("end"))?;
    if e >= s {
        Some((s, e))
    } else {
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParsedPlayer {
    pub playability: String,
    pub reason: String,
    pub expires_secs: Option<u64>,
    pub formats: Vec<StreamFormat>,
    /// Number of audio formats recognized by the existing ytm-api parser (reuse check).
    pub ytm_api_audio_count: usize,
}

impl ParsedPlayer {
    pub fn is_ok(&self) -> bool {
        self.playability == "OK"
    }
    pub fn summary(&self) -> String {
        let fmts: Vec<String> = self
            .formats
            .iter()
            .map(|f| {
                format!(
                    "{}:{}k:{}ms:{}B",
                    f.itag,
                    f.bitrate / 1000,
                    f.duration_ms.unwrap_or(0),
                    f.content_length.unwrap_or(0)
                )
            })
            .collect();
        format!(
            "playability={} reason={} expires_s={} formats=[{}] ytm_api_parsed={}",
            self.playability,
            sanitize_reason(&self.reason),
            self.expires_secs
                .map(|v| v.to_string())
                .unwrap_or_else(|| "none".into()),
            fmts.join(","),
            self.ytm_api_audio_count
        )
    }
}

pub fn parse_player_response(v: &Value) -> ParsedPlayer {
    // Reuse existing ytm-api parser for playability/reason/expires/audio recognition.
    let existing = ytm_api::parse::parse_player(v);
    let mut formats = Vec::new();
    if let Some(arr) = v
        .pointer("/streamingData/adaptiveFormats")
        .and_then(|x| x.as_array())
    {
        for f in arr {
            let mime = f.get("mimeType").and_then(|x| x.as_str()).unwrap_or("");
            if !mime.starts_with("audio/") {
                continue;
            }
            formats.push(StreamFormat {
                itag: f.get("itag").and_then(|x| x.as_u64()).unwrap_or(0),
                mime: mime.to_string(),
                bitrate: f.get("bitrate").and_then(|x| x.as_u64()).unwrap_or(0),
                content_length: f
                    .get("contentLength")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse().ok())
                    .or_else(|| f.get("contentLength").and_then(|x| x.as_u64())),
                duration_ms: f
                    .get("approxDurationMs")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse().ok())
                    .or_else(|| f.get("approxDurationMs").and_then(|x| x.as_u64())),
                audio_quality: f
                    .get("audioQuality")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                url: f.get("url").and_then(|x| x.as_str()).map(str::to_string),
                signature_cipher: f
                    .get("signatureCipher")
                    .or_else(|| f.get("cipher"))
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                init_range: parse_range_pair(f.get("initRange")),
                index_range: parse_range_pair(f.get("indexRange")),
                field_keys: f
                    .as_object()
                    .map(|o| {
                        let mut keys: Vec<String> = o.keys().cloned().collect();
                        keys.sort();
                        keys
                    })
                    .unwrap_or_default(),
            });
        }
    }
    ParsedPlayer {
        playability: existing.playability,
        reason: existing.reason,
        expires_secs: existing.expires_secs,
        formats,
        ytm_api_audio_count: existing.audio_formats.len(),
    }
}

/// Pick the best format we can actually decode (AAC-in-MP4 via symphonia).
/// Opus 251/250 are reported but skipped when a decodable AAC exists.
pub fn choose_decodable_format(p: &ParsedPlayer) -> Option<(usize, &StreamFormat)> {
    let mut best: Option<(usize, &StreamFormat)> = None;
    for (i, f) in p.formats.iter().enumerate() {
        if !f.decodable_with_symphonia() {
            continue;
        }
        let has_url = f.url.is_some() || f.signature_cipher.is_some();
        if !has_url {
            continue;
        }
        let rank = |f: &StreamFormat| -> (i64, u64) {
            let itag_rank = match f.itag {
                140 => 3000,
                141 => 2500,
                139 => 2000,
                _ => 1000,
            };
            (itag_rank, f.bitrate)
        };
        if best.map(|(_, b)| rank(f) > rank(b)).unwrap_or(true) {
            best = Some((i, f));
        }
    }
    best
}

pub fn format_candidates_summary(p: &ParsedPlayer) -> String {
    p.formats
        .iter()
        .map(|f| {
            let (has_url, has_cipher) = (f.url.is_some(), f.signature_cipher.is_some());
            let flags = f.url.as_deref().map(url_flags).unwrap_or_default();
            format!(
                "{}:{}:{}kbps:len={}:dur_ms={}:url={}:cipher={}:n={}:sig={}:decodable={}:keys=[{}]",
                f.itag,
                f.mime,
                f.bitrate / 1000,
                f.content_length.unwrap_or(0),
                f.duration_ms.unwrap_or(0),
                has_url,
                has_cipher,
                flags.has_n,
                flags.has_sig,
                f.decodable_with_symphonia(),
                f.field_keys.join(",")
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UrlFlags {
    pub has_n: bool,
    pub has_sig: bool,
    pub has_expire: bool,
    pub expire_ts: Option<u64>,
}

/// Inspect URL query flags without ever emitting the URL/query itself.
pub fn url_flags(raw: &str) -> UrlFlags {
    let Ok(u) = url::Url::parse(raw) else {
        return UrlFlags::default();
    };
    let mut flags = UrlFlags::default();
    for (k, v) in u.query_pairs() {
        match k.as_ref() {
            "n" => flags.has_n = !v.is_empty(),
            "sig" | "lsig" => flags.has_sig = !v.is_empty(),
            "expire" => {
                flags.has_expire = true;
                flags.expire_ts = v.parse::<u64>().ok();
            }
            _ => {}
        }
    }
    flags
}

#[derive(Clone, PartialEq, Eq)]
pub struct CipherParts {
    pub url: String,
    pub sig: String,
    pub sp: String,
}

impl std::fmt::Debug for CipherParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CipherParts")
            .field("url", &"<redacted>")
            .field("sig_len", &self.sig.len())
            .field("sp", &self.sp)
            .finish()
    }
}

/// Decode `signatureCipher=s=...&sp=sig&url=...` into parts (pure, testable).
pub fn decode_signature_cipher(cipher: &str) -> Result<CipherParts> {
    let mut s = None;
    let mut sp = "sig".to_string();
    let mut url_raw = None;
    for pair in cipher.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let val = percent_decode(v);
        match k {
            "s" => s = Some(val),
            "sp" => sp = val,
            "url" => url_raw = Some(val),
            _ => {}
        }
    }
    let url = url_raw.ok_or_else(|| anyhow!("signatureCipher missing url"))?;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(anyhow!("signatureCipher url must be http(s)"));
    }
    let s = s.ok_or_else(|| anyhow!("signatureCipher missing s"))?;
    if s.is_empty() {
        return Err(anyhow!("signatureCipher empty signature"));
    }
    Ok(CipherParts { url, sig: s, sp })
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        if b[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(b[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Rewrite/insert a query parameter while preserving other params (never logged).
pub fn rewrite_url_param(raw: &str, key: &str, value: &str) -> Result<String> {
    let mut u = url::Url::parse(raw).map_err(|_| anyhow!("invalid stream url"))?;
    let existing: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k.as_ref() != key)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    {
        let mut q = u.query_pairs_mut();
        q.clear();
        for (k, v) in existing {
            q.append_pair(&k, &v);
        }
        q.append_pair(key, value);
    }
    Ok(u.to_string())
}

pub fn has_n_param(raw: &str) -> bool {
    url_flags(raw).has_n
}

/// Read one query parameter without logging the URL or value.
pub fn get_query_param(raw: &str, key: &str) -> Option<String> {
    let u = url::Url::parse(raw).ok()?;
    u.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

/// Apply a solver-produced n value; no-op transformation is caller's responsibility and logged.
pub fn rewrite_n_param(raw: &str, transformed: &str) -> Result<String> {
    rewrite_url_param(raw, "n", transformed)
}

/// Remove URLs / query strings from remote reason text before logging.
pub fn sanitize_reason(reason: &str) -> String {
    let mut parts = Vec::new();
    for tok in reason.split_whitespace() {
        let low = tok.to_ascii_lowercase();
        if low.starts_with("http://") || low.starts_with("https://") || tok.contains("?") {
            continue;
        }
        let cleaned = tok.trim_matches(|c: char| c == ':' || c == '-');
        if !cleaned.is_empty() {
            parts.push(cleaned);
        }
    }
    let joined = parts.join(" ");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        "(none)".to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

pub fn expiry_unix(expires_secs: Option<u64>, now_secs: u64) -> Option<u64> {
    expires_secs.map(|s| now_secs.saturating_add(s))
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Bytes needed to cover `secs` of audio at `bitrate_bps` plus a small tail.
pub fn bytes_for_secs(bitrate_bps: u64, secs: f64) -> u64 {
    let bps = (bitrate_bps as f64 / 8.0).max(1.0);
    ((bps * secs.max(0.0)) as u64).saturating_add(16 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture_and_prefers_decodable_aac_140() {
        let raw: Value =
            serde_json::from_str(include_str!("../tests/fixtures/player_web_remix.json")).unwrap();
        let p = parse_player_response(&raw);
        assert_eq!(p.playability, "OK");
        assert_eq!(p.expires_secs, Some(21600));
        // 4 audio formats; video 137 ignored; existing ytm-api parser also sees 4 audio.
        assert_eq!(p.formats.len(), 4);
        assert_eq!(p.ytm_api_audio_count, 4);
        let (idx, f) = choose_decodable_format(&p).unwrap();
        assert_eq!(f.itag, 140);
        assert_eq!(idx, 2);
        assert_eq!(f.bitrate, 129_999);
        assert_eq!(f.content_length, Some(3_900_000));
        assert_eq!(f.duration_secs(), Some(240.0));
        assert!(f.is_aac_mp4());
        let opus = p.formats.iter().find(|f| f.itag == 251).unwrap();
        assert!(opus.is_opus());
        assert!(!opus.decodable_with_symphonia());
        let flags = url_flags(opus.url.as_deref().unwrap());
        assert!(flags.has_n);
        assert!(flags.has_expire);
        assert_eq!(flags.expire_ts, Some(1_799_999_999));
        assert!(!(flags.has_sig));
        // Summary/debug must never contain stream URL query values.
        let s = format!("{} {}", p.summary(), format_candidates_summary(&p));
        let dbg = format!("{opus:?}");
        for needle in [
            "rr1.googlevideo",
            "n=abcDEF",
            "expire=1799",
            "videoplayback",
        ] {
            assert!(!s.contains(needle), "summary leak {needle}: {s}");
            assert!(!dbg.contains(needle), "debug leak {needle}: {dbg}");
        }
        assert!(s.contains("140:audio/mp4"));
        assert!(s.contains("251:audio/webm"));
    }

    #[test]
    fn signature_cipher_decodes_and_rewrites_without_logging() {
        let raw: Value =
            serde_json::from_str(include_str!("../tests/fixtures/player_web_remix.json")).unwrap();
        let p = parse_player_response(&raw);
        let f139 = p.formats.iter().find(|f| f.itag == 139).unwrap();
        let parts = decode_signature_cipher(f139.signature_cipher.as_deref().unwrap()).unwrap();
        assert_eq!(parts.sig, "AQ==");
        assert_eq!(parts.sp, "sig");
        assert!(parts
            .url
            .starts_with("https://rr3.googlevideo.com/videoplayback"));
        let dbg = format!("{parts:?}");
        assert!(!dbg.contains("rr3.googlevideo"));
        assert!(!dbg.contains("AQ=="));
        let rewritten = rewrite_url_param(&parts.url, &parts.sp, &parts.sig).unwrap();
        assert!(url_flags(&rewritten).has_sig);
        assert!(rewritten.contains("sig=AQ%3D%3D") || rewritten.contains("sig=AQ=="));
        // Rewriting n replaces old value and keeps expire.
        let with_n = rewrite_n_param(&parts.url, "freshN").unwrap();
        let flags = url_flags(&with_n);
        assert!(flags.has_n);
        assert_eq!(flags.expire_ts, Some(1_799_999_999));
        assert!(!with_n.contains("freshN=unused"));
        let f140 = p.formats.iter().find(|f| f.itag == 140).unwrap();
        assert_eq!(
            get_query_param(f140.url.as_deref().unwrap(), "n").as_deref(),
            Some("abcDEF123")
        );
        assert_eq!(get_query_param(&rewritten, "sig").as_deref(), Some("AQ=="));
        assert_eq!(get_query_param(&rewritten, "missing"), None);
    }

    #[test]
    fn bad_cipher_and_sanitize_reason_are_safe() {
        assert!(decode_signature_cipher("s=&sp=sig&url=https%3A%2F%2Fx").is_err());
        assert!(decode_signature_cipher("s=abc&sp=sig&url=javascript%3Aalert(1)").is_err());
        assert!(decode_signature_cipher("url=https%3A%2F%2Fx").is_err());
        let clean = sanitize_reason(
            "Sign in to confirm https://example.test/watch?v=secret_token&x=1 later",
        );
        assert!(!clean.contains("secret_token"));
        assert!(!clean.contains("http"));
        assert!(clean.contains("Sign in"));
        assert_eq!(sanitize_reason(""), "(none)");
    }

    #[test]
    fn expiry_and_range_estimates() {
        assert_eq!(expiry_unix(Some(3600), 1000), Some(4600));
        assert_eq!(expiry_unix(None, 1000), None);
        let bytes = bytes_for_secs(128_000, 10.0);
        assert_eq!(bytes, 160_000 + 16 * 1024);
        let min = bytes_for_secs(128_000, 0.0);
        assert_eq!(min, 16 * 1024);
    }
}
