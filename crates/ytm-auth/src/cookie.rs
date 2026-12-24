//! Cookie jar: domain/name keyed cookie store with `Set-Cookie` merge and
//! per-domain export. Cookie values are secrets: `Debug`/`Display` are redacted
//! and no method logs them (D18 global constraint).

use std::collections::BTreeMap;

/// A single cookie. `value` is secret and never printed via Debug.
/// Serialization is required for persistence (store layer enforces 0600/DPAPI).
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// Unix seconds; `None` = session cookie.
    pub expires: Option<i64>,
    pub secure: bool,
    pub http_only: bool,
}

impl std::fmt::Debug for Cookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cookie")
            .field("name", &self.name)
            .field("domain", &self.domain)
            .field("path", &self.path)
            .field("value", &"<redacted>")
            .finish()
    }
}

/// Domain/name keyed cookie jar. Key is `(domain, name)`; path is preserved on
/// the value but not part of the key (YouTube Music uses `/` for all auth cookies).
#[derive(Clone, Default)]
pub struct CookieJar {
    cookies: BTreeMap<(String, String), Cookie>,
}

impl std::fmt::Debug for CookieJar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CookieJar")
            .field("count", &self.cookies.len())
            .field("domains", &self.domains())
            .finish()
    }
}

impl CookieJar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or replace a cookie.
    pub fn insert(&mut self, cookie: Cookie) {
        self.cookies
            .insert((cookie.domain.clone(), cookie.name.clone()), cookie);
    }

    pub fn get(&self, domain: &str, name: &str) -> Option<&Cookie> {
        self.cookies.get(&(domain.to_string(), name.to_string()))
    }

    pub fn value(&self, domain: &str, name: &str) -> Option<&str> {
        self.get_any(domain, name).map(|c| c.value.as_str())
    }

    /// Cookie lookup honouring RFC 6265 domain-match: an exact host match
    /// wins, otherwise a cookie set for a parent domain (`.youtube.com`)
    /// applies to `music.youtube.com`.
    fn get_any(&self, domain: &str, name: &str) -> Option<&Cookie> {
        if let Some(c) = self.cookies.get(&(domain.to_string(), name.to_string())) {
            return Some(c);
        }
        for ((dom, nm), c) in &self.cookies {
            if nm == name && domain.ends_with(&format!(".{dom}")) {
                return Some(c);
            }
        }
        None
    }

    pub fn len(&self) -> usize {
        self.cookies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cookies.is_empty()
    }

    pub fn domains(&self) -> Vec<String> {
        let mut d: Vec<String> = self.cookies.keys().map(|(dom, _)| dom.clone()).collect();
        d.sort();
        d.dedup();
        d
    }

    /// Merge a `Set-Cookie` header value. Handles `Expires=`/`Max-Age=`,
    /// `Domain=`, `Path=`, `Secure`, `HttpOnly`, and drops expired cookies.
    pub fn merge_set_cookie(&mut self, header: &str, now: i64) {
        let mut name_val: Option<(String, String)> = None;
        let mut domain = String::new();
        let mut path = "/".to_string();
        let mut expires: Option<i64> = None;
        let mut secure = false;
        let mut http_only = false;

        for part in header.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                match k.to_ascii_lowercase().as_str() {
                    "domain" => domain = v.trim_start_matches('.').to_ascii_lowercase(),
                    "path" => path = v.to_string(),
                    "expires" => {
                        if let Some(ts) = parse_http_date(v) {
                            expires = Some(ts);
                        }
                    }
                    "max-age" => {
                        if let Ok(secs) = v.parse::<i64>() {
                            expires = Some(now + secs);
                        }
                    }
                    _ => {
                        if name_val.is_none() {
                            name_val = Some((k.to_string(), v.to_string()));
                        }
                    }
                }
            } else {
                match part.to_ascii_lowercase().as_str() {
                    "secure" => secure = true,
                    "httponly" => http_only = true,
                    _ => {}
                }
            }
        }

        if let Some((name, value)) = name_val {
            if value.is_empty() {
                // Deletion cookie.
                self.cookies.remove(&(domain.clone(), name));
                return;
            }
            if let Some(exp) = expires {
                if exp <= now {
                    self.cookies.remove(&(domain.clone(), name));
                    return;
                }
            }
            self.insert(Cookie {
                name,
                value,
                domain,
                path,
                expires,
                secure,
                http_only,
            });
        }
    }

    /// Export cookies for a domain as a `Cookie:` header value
    /// (`name=value; ...`). Domain-match: cookies for the host itself or a
    /// parent domain (`.youtube.com`) apply. Does not log values.
    pub fn export_for_domain(&self, domain: &str) -> String {
        let mut parts = Vec::new();
        for ((dom, _), c) in &self.cookies {
            let applies = dom == domain
                || (dom.starts_with('.') && domain.ends_with(dom.as_str()))
                || domain.ends_with(&format!(".{dom}"));
            if applies && is_alive(c, now_secs()) {
                parts.push(format!("{}={}", c.name, c.value));
            }
        }
        parts.sort();
        parts.join("; ")
    }

    /// All cookies (domain-scoped) for persistence.
    pub fn all(&self) -> Vec<Cookie> {
        self.cookies.values().cloned().collect()
    }

    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(&Persisted {
            version: 1,
            cookies: self.all(),
        })
    }

    pub fn from_json(s: &str) -> serde_json::Result<Self> {
        let p: Persisted = serde_json::from_str(s)?;
        let mut jar = Self::new();
        for c in p.cookies {
            jar.insert(c);
        }
        Ok(jar)
    }

    /// Remove cookies whose expiry has passed.
    pub fn prune_expired(&mut self) {
        self.remove_expired(now_secs());
    }

    /// Remove cookies whose expiry is at or before `now` (unix seconds).
    pub fn remove_expired(&mut self, now: i64) {
        self.cookies.retain(|_, c| is_alive(c, now));
    }
}

/// A usable signed-in YouTube Music session needs a non-empty, unexpired
/// `SAPISID` plus at least one companion session cookie (`SID`,
/// `__Secure-3PSID`, `__Secure-1PSID` or `HSID`). Callers should prune expired
/// cookies first; this helper still checks expiry defensively.
pub fn has_complete_youtube_auth(jar: &CookieJar) -> bool {
    let now = now_secs();
    let alive_nonempty = |name: &str| -> bool {
        jar.get_any("music.youtube.com", name)
            .map(|c| !c.value.trim().is_empty() && is_alive(c, now))
            .unwrap_or(false)
    };
    if !alive_nonempty("SAPISID") {
        return false;
    }
    ["SID", "__Secure-3PSID", "__Secure-1PSID", "HSID"]
        .iter()
        .any(|n| alive_nonempty(n))
}

#[cfg(test)]
mod auth_tests_p9r4 {
    use super::*;

    fn jar_with(cookies: &[(&str, &str, Option<i64>)]) -> CookieJar {
        let mut jar = CookieJar::new();
        let now = now_secs();
        for (name, value, expires) in cookies {
            jar.insert(Cookie {
                name: (*name).into(),
                value: (*value).into(),
                domain: "music.youtube.com".into(),
                path: "/".into(),
                expires: expires.map(|d| now + d),
                secure: true,
                http_only: true,
            });
        }
        jar
    }

    #[test]
    fn expired_cookies_are_pruned_and_not_complete_auth() {
        let mut jar = jar_with(&[
            ("SAPISID", "old", Some(-60)),
            ("SID", "old", Some(-60)),
            ("HSID", "old", Some(-3600)),
        ]);
        jar.remove_expired(now_secs());
        assert!(jar.is_empty());
        assert!(!has_complete_youtube_auth(&jar));
    }

    #[test]
    fn sapisid_alone_or_zero_expiry_is_not_complete_auth() {
        let only_sap = jar_with(&[("SAPISID", "abc", Some(3600))]);
        assert!(!has_complete_youtube_auth(&only_sap));
        let expired = jar_with(&[("SAPISID", "abc", Some(-5)), ("SID", "s", Some(3600))]);
        assert!(!has_complete_youtube_auth(&expired));
        let empty_sid = jar_with(&[("SAPISID", "abc", Some(3600)), ("SID", "  ", Some(3600))]);
        assert!(!has_complete_youtube_auth(&empty_sid));
    }

    #[test]
    fn fresh_sapisid_with_companion_is_complete_auth() {
        let jar = jar_with(&[
            ("SAPISID", "abc", Some(3600)),
            ("__Secure-3PSID", "psid", Some(3600)),
        ]);
        assert!(has_complete_youtube_auth(&jar));
        let session_cookie = jar_with(&[("SAPISID", "abc", None), ("HSID", "h", None)]);
        assert!(has_complete_youtube_auth(&session_cookie));
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Persisted {
    version: u32,
    cookies: Vec<Cookie>,
}

fn is_alive(c: &Cookie, now: i64) -> bool {
    match c.expires {
        Some(exp) => exp > now,
        None => true,
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Minimal RFC 1123 date parser for `Expires=` attributes. Supports the
/// common `Wdy, DD Mon YYYY HH:MM:SS GMT` form; returns `None` otherwise.
fn parse_http_date(s: &str) -> Option<i64> {
    let s = s.trim();
    let comma = s.find(',')?;
    let rest = s[comma + 1..].trim();
    let mut it = rest.split_whitespace();
    let day: i64 = it.next()?.parse().ok()?;
    let mon_s = it.next()?;
    let year: i64 = it.next()?.parse().ok()?;
    let time = it.next()?;
    let mon = match mon_s {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let mut ti = time.split(':');
    let h: i64 = ti.next()?.parse().ok()?;
    let m: i64 = ti.next()?.parse().ok()?;
    let sec: i64 = ti.next()?.parse().ok()?;
    let days = days_from_civil(year, mon, day);
    Some(days * 86400 + h * 3600 + m * 60 + sec)
}

/// Days since 1970-01-01 (Howard Hinnant civil calendar algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_and_export_for_domain() {
        let mut jar = CookieJar::new();
        jar.merge_set_cookie(
            concat!(
                "SAPISID",
                "=abc123; Domain=.youtube.com; Path=/; Secure; HttpOnly"
            ),
            1000,
        );
        jar.merge_set_cookie("HSID=xyz; domain=music.youtube.com; path=/", 1000);
        assert_eq!(jar.value("youtube.com", "SAPISID"), Some("abc123"));
        assert_eq!(jar.value("music.youtube.com", "HSID"), Some("xyz"));
        let h = jar.export_for_domain("youtube.com");
        assert!(h.contains(concat!("SAPISID", "=abc123")));
        assert!(!h.contains("HSID"));
    }

    #[test]
    fn set_cookie_overwrite_and_delete() {
        let mut jar = CookieJar::new();
        jar.merge_set_cookie("A=one; Domain=x.test; Path=/", 1000);
        assert_eq!(jar.value("x.test", "A"), Some("one"));
        jar.merge_set_cookie("A=two; Domain=x.test; Path=/", 1000);
        assert_eq!(jar.value("x.test", "A"), Some("two"));
        jar.merge_set_cookie("A=; Domain=x.test; Path=/; Max-Age=0", 1000);
        assert_eq!(jar.value("x.test", "A"), None);
    }

    #[test]
    fn expired_cookie_not_exported() {
        let mut jar = CookieJar::new();
        jar.merge_set_cookie("OLD=v; Domain=x.test; Path=/; Max-Age=1", 1000);
        assert_eq!(jar.value("x.test", "OLD"), Some("v"));
        assert_eq!(jar.export_for_domain("x.test"), ""); // now() >> 1001
    }

    #[test]
    fn json_roundtrip() {
        let mut jar = CookieJar::new();
        jar.merge_set_cookie("SID=keepme; Domain=.youtube.com; Path=/; HttpOnly", 1000);
        let s = jar.to_json().unwrap();
        let back = CookieJar::from_json(&s).unwrap();
        assert_eq!(back.value("youtube.com", "SID"), Some("keepme"));
    }

    #[test]
    fn debug_redacts_value() {
        let mut jar = CookieJar::new();
        jar.merge_set_cookie(
            concat!("SAPISID", "=supersecret; Domain=.youtube.com; Path=/"),
            1000,
        );
        let jar_dbg = format!("{:?}", jar);
        assert!(!jar_dbg.contains("supersecret"));
        let cookie_dbg = format!("{:?}", jar.get("youtube.com", "SAPISID").unwrap());
        assert!(!cookie_dbg.contains("supersecret"));
        assert!(cookie_dbg.contains("redacted"));
    }

    #[test]
    fn http_date_parses() {
        assert_eq!(
            parse_http_date("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(1445412480)
        );
    }
}
