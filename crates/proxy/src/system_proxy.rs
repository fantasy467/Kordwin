/// Snapshot of the OS/environment system proxy settings.
///
/// Linux: parsed from `http_proxy / https_proxy / all_proxy / no_proxy` (case-insensitive).
/// Windows: P1 Round 2 wires registry + `WinHttpGetProxyForUrl`; P1 Round 1 uses the same
/// env parsing as a baseline so the model and tests are platform-independent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemProxySnapshot {
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub all_proxy: Option<String>,
    pub no_proxy: Vec<String>,
}

impl SystemProxySnapshot {
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(mut get: impl FnMut(&str) -> Option<String>) -> Self {
        let pick = |get: &mut dyn FnMut(&str) -> Option<String>, names: &[&str]| {
            names.iter().find_map(|n| {
                get(n)
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            })
        };
        let http = pick(
            &mut get,
            &["http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"],
        );
        let https = pick(
            &mut get,
            &["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"],
        );
        let all = pick(&mut get, &["all_proxy", "ALL_PROXY"]);
        let no_proxy_raw = pick(&mut get, &["no_proxy", "NO_PROXY"]).unwrap_or_default();
        let no_proxy = no_proxy_raw
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        Self {
            http_proxy: http,
            https_proxy: https,
            all_proxy: all,
            no_proxy,
        }
    }

    pub fn enabled(&self) -> bool {
        self.http_proxy.is_some() || self.https_proxy.is_some() || self.all_proxy.is_some()
    }

    /// Proxy URL to use for a given target host/scheme (very small NO_PROXY matcher).
    pub fn proxy_for(&self, host: &str, https: bool) -> Option<&str> {
        if self.bypasses(host) {
            return None;
        }
        let chosen = if https {
            self.https_proxy.as_deref().or(self.all_proxy.as_deref())
        } else {
            self.http_proxy.as_deref().or(self.all_proxy.as_deref())
        }?;
        Some(chosen)
    }

    pub fn bypasses(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        for entry in &self.no_proxy {
            if entry == "*" {
                return true;
            }
            let entry = entry.trim_start_matches('.');
            if host == entry || host.ends_with(&format!(".{entry}")) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_and_no_proxy() {
        let snap = SystemProxySnapshot::from_lookup(|k| match k {
            "http_proxy" => Some("http://127.0.0.1:3128".into()),
            "https_proxy" => Some("http://127.0.0.1:3129".into()),
            "no_proxy" => Some("localhost, .internal.example.com,*.local".into()),
            _ => None,
        });
        assert!(snap.enabled());
        assert_eq!(
            snap.proxy_for("music.youtube.com", true),
            Some("http://127.0.0.1:3129")
        );
        assert_eq!(
            snap.proxy_for("example.com", false),
            Some("http://127.0.0.1:3128")
        );
        assert!(snap.bypasses("localhost"));
        assert!(snap.bypasses("a.internal.example.com"));
        assert!(!snap.bypasses("internal.example.com.evil.com"));
        assert_eq!(snap.proxy_for("localhost", true), None);
    }

    #[test]
    fn empty_env_is_disabled() {
        let snap = SystemProxySnapshot::from_lookup(|_| None);
        assert!(!snap.enabled());
        assert_eq!(snap.proxy_for("x.test", false), None);
    }
}
