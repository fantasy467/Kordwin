use anyhow::{anyhow, Result};
use kordwin_core::cred::CredStore;
use kordwin_core::redact::redact_url_userinfo;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const DEFAULT_TIMEOUT_MS: u64 = 8000;
pub const DEFAULT_CRED_TARGET: &str = "Kordwin/proxy";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    Direct,
    System,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleAction {
    Direct,
    Proxy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub pattern: String,
    pub action: RuleAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRef {
    pub kind: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthRef>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub allow_direct_fallback: bool,
}

fn default_timeout_ms() -> u64 {
    DEFAULT_TIMEOUT_MS
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            mode: ProxyMode::Direct,
            url: None,
            auth: None,
            rules: Vec::new(),
            timeout_ms: DEFAULT_TIMEOUT_MS,
            allow_direct_fallback: false,
        }
    }
}

/// Persisted JSON shape: `{"proxy": {mode, url, auth, rules, timeoutMs, allowDirectFallback}}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfigDoc {
    pub proxy: ProxyConfig,
}

impl ProxyConfigDoc {
    pub fn new(proxy: ProxyConfig) -> Self {
        Self { proxy }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    UrlRequired,
    InvalidUrl,
    UnsupportedScheme(String),
    MissingHost,
    InvalidTimeout,
    EmptyRulePattern,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::UrlRequired => write!(f, "手动模式需要填写代理地址"),
            ConfigError::InvalidUrl => write!(f, "代理地址格式无效"),
            ConfigError::UnsupportedScheme(s) => write!(f, "不支持的代理协议: {s}"),
            ConfigError::MissingHost => write!(f, "代理地址缺少主机名"),
            ConfigError::InvalidTimeout => write!(f, "超时时间必须在 100..=120000 ms 之间"),
            ConfigError::EmptyRulePattern => write!(f, "分流规则不能为空"),
        }
    }
}

impl std::error::Error for ConfigError {}

pub const SUPPORTED_SCHEMES: [&str; 4] = ["http", "https", "socks5", "socks5h"];

impl ProxyConfig {
    pub fn validate(&self) -> std::result::Result<(), ConfigError> {
        if !(100..=120_000).contains(&self.timeout_ms) {
            return Err(ConfigError::InvalidTimeout);
        }
        for rule in &self.rules {
            if rule.pattern.trim().is_empty() {
                return Err(ConfigError::EmptyRulePattern);
            }
        }
        if self.mode == ProxyMode::Manual {
            let raw = self.url.as_deref().unwrap_or("").trim();
            if raw.is_empty() {
                return Err(ConfigError::UrlRequired);
            }
            let parsed = url::Url::parse(raw).map_err(|_| ConfigError::InvalidUrl)?;
            if !SUPPORTED_SCHEMES.contains(&parsed.scheme()) {
                return Err(ConfigError::UnsupportedScheme(parsed.scheme().to_string()));
            }
            if parsed.host_str().filter(|h| !h.is_empty()).is_none() {
                return Err(ConfigError::MissingHost);
            }
        }
        Ok(())
    }

    pub fn has_direct_rule(&self) -> bool {
        self.rules.iter().any(|r| r.action == RuleAction::Direct)
    }

    /// Safe one-line description for logs (never contains credentials).
    pub fn redacted_summary(&self) -> String {
        let mode = match self.mode {
            ProxyMode::Direct => "direct",
            ProxyMode::System => "system",
            ProxyMode::Manual => "manual",
        };
        let url = self
            .url
            .as_deref()
            .map(redact_url_userinfo)
            .unwrap_or_else(|| "(none)".to_string());
        format!(
            "mode={mode} url={url} auth={} rules={} timeoutMs={} allowDirectFallback={}",
            self.auth
                .as_ref()
                .map(|a| a.target.as_str())
                .unwrap_or("(none)"),
            self.rules.len(),
            self.timeout_ms,
            self.allow_direct_fallback
        )
    }
}

/// Match a host against ordered rules. `*.example.com` matches subdomains (and apex),
/// exact patterns match the host only. Returns `None` when no rule matches (default: proxy).
pub fn match_rule(host: &str, rules: &[Rule]) -> Option<RuleAction> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    for rule in rules {
        let pat = rule
            .pattern
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if pat.is_empty() {
            continue;
        }
        let matched = if let Some(suffix) = pat.strip_prefix("*.") {
            host == suffix || host.ends_with(&format!(".{suffix}"))
        } else {
            host == pat
        };
        if matched {
            return Some(rule.action);
        }
    }
    None
}

/// Build a manual-mode config from a user-supplied proxy URL, splitting any userinfo
/// into the CredStore. The returned config never contains username/password.
pub fn manual_config_from_url(raw_url: &str, creds: &dyn CredStore) -> Result<ProxyConfig> {
    let raw_url = raw_url.trim();
    let mut parsed = url::Url::parse(raw_url).map_err(|_| anyhow!("代理地址格式无效"))?;
    if !SUPPORTED_SCHEMES.contains(&parsed.scheme()) {
        return Err(anyhow!("不支持的代理协议: {}", parsed.scheme()));
    }
    let user = parsed.username().to_string();
    let pass = parsed.password().map(|s| s.to_string());
    let has_creds = !user.is_empty() || pass.is_some();
    let mut auth = None;
    if has_creds {
        let secret = serde_json::json!({
            "username": user,
            "password": pass.unwrap_or_default(),
        })
        .to_string();
        creds.set(DEFAULT_CRED_TARGET, &secret)?;
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        auth = Some(AuthRef {
            kind: "credstore".to_string(),
            target: DEFAULT_CRED_TARGET.to_string(),
        });
    }
    let cfg = ProxyConfig {
        mode: ProxyMode::Manual,
        url: Some(parsed.to_string()),
        auth,
        rules: Vec::new(),
        timeout_ms: DEFAULT_TIMEOUT_MS,
        allow_direct_fallback: false,
    };
    cfg.validate().map_err(|e| anyhow!(e.to_string()))?;
    Ok(cfg)
}

/// Build a manual-mode config from discrete form fields, storing credentials in CredStore.
/// `username = None` means no authentication.
pub fn manual_config_from_parts(
    scheme: &str,
    host: &str,
    port: u16,
    username: Option<&str>,
    password: Option<&str>,
    creds: &dyn CredStore,
) -> Result<ProxyConfig> {
    let scheme = scheme.trim().to_ascii_lowercase();
    if !SUPPORTED_SCHEMES.contains(&scheme.as_str()) {
        return Err(anyhow!("不支持的代理协议: {scheme}"));
    }
    let host = host.trim();
    if host.is_empty() {
        return Err(anyhow!("代理地址不能为空"));
    }
    if port == 0 {
        return Err(anyhow!("端口必须在 1..=65535 之间"));
    }
    let parsed = url::Url::parse(&format!("{scheme}://{host}:{port}"))
        .map_err(|_| anyhow!("代理地址格式无效"))?;
    let mut auth = None;
    if let Some(u) = username.filter(|u| !u.is_empty()) {
        let secret = serde_json::json!({
            "username": u,
            "password": password.unwrap_or(""),
        })
        .to_string();
        creds.set(DEFAULT_CRED_TARGET, &secret)?;
        auth = Some(AuthRef {
            kind: "credstore".to_string(),
            target: DEFAULT_CRED_TARGET.to_string(),
        });
    }
    let cfg = ProxyConfig {
        mode: ProxyMode::Manual,
        url: Some(parsed.to_string()),
        auth,
        rules: Vec::new(),
        timeout_ms: DEFAULT_TIMEOUT_MS,
        allow_direct_fallback: false,
    };
    cfg.validate().map_err(|e| anyhow!(e.to_string()))?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(p: &str, a: RuleAction) -> Rule {
        Rule {
            pattern: p.into(),
            action: a,
        }
    }

    #[test]
    fn default_is_direct_no_fallback() {
        let c = ProxyConfig::default();
        assert_eq!(c.mode, ProxyMode::Direct);
        assert!(!c.allow_direct_fallback);
        assert_eq!(c.timeout_ms, 8000);
    }

    #[test]
    fn serde_shape_matches_plan() {
        let doc = ProxyConfigDoc::new(ProxyConfig {
            mode: ProxyMode::Manual,
            url: Some("socks5://127.0.0.1:1080".into()),
            auth: Some(AuthRef {
                kind: "credstore".into(),
                target: DEFAULT_CRED_TARGET.into(),
            }),
            rules: vec![rule("*.example.com", RuleAction::Direct)],
            timeout_ms: 8000,
            allow_direct_fallback: false,
        });
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains(r#""mode":"manual""#));
        assert!(json.contains(r#""timeoutMs":8000"#));
        assert!(json.contains(r#""allowDirectFallback":false"#));
        assert!(json.contains(r#""kind":"credstore""#));
        assert!(json.contains(r#""target":"Kordwin/proxy""#));
        let back: ProxyConfigDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(back, doc);
    }

    #[test]
    fn rule_matching_suffix_and_exact() {
        let rules = vec![
            rule("*.example.com", RuleAction::Direct),
            rule("music.youtube.com", RuleAction::Direct),
            rule("*.googlevideo.com", RuleAction::Proxy),
        ];
        assert_eq!(
            match_rule("a.example.com", &rules),
            Some(RuleAction::Direct)
        );
        assert_eq!(match_rule("example.com", &rules), Some(RuleAction::Direct));
        assert_eq!(match_rule("notexample.com", &rules), None);
        assert_eq!(
            match_rule("music.youtube.com", &rules),
            Some(RuleAction::Direct)
        );
        assert_eq!(match_rule("www.youtube.com", &rules), None);
        assert_eq!(
            match_rule("rr1.googlevideo.com", &rules),
            Some(RuleAction::Proxy)
        );
        assert_eq!(
            match_rule("A.EXAMPLE.COM.", &rules),
            Some(RuleAction::Direct)
        );
    }

    #[test]
    fn validation_rejects_bad_manual_configs() {
        let mut c = ProxyConfig {
            mode: ProxyMode::Manual,
            ..Default::default()
        };
        assert_eq!(c.validate(), Err(ConfigError::UrlRequired));
        c.url = Some("ftp://1.2.3.4:21".into());
        assert_eq!(
            c.validate(),
            Err(ConfigError::UnsupportedScheme("ftp".into()))
        );
        c.url = Some("http://127.0.0.1:8080".into());
        assert!(c.validate().is_ok());
        for scheme in ["http", "https", "socks5", "socks5h"] {
            c.url = Some(format!("{scheme}://127.0.0.1:1080"));
            assert!(c.validate().is_ok(), "scheme {scheme}");
        }
        c.timeout_ms = 50;
        assert_eq!(c.validate(), Err(ConfigError::InvalidTimeout));
    }

    #[test]
    fn direct_rule_risk_detected() {
        let c = ProxyConfig {
            rules: vec![rule("*.example.com", RuleAction::Direct)],
            ..Default::default()
        };
        assert!(c.has_direct_rule());
        let c2 = ProxyConfig {
            rules: vec![rule("*.example.com", RuleAction::Proxy)],
            ..Default::default()
        };
        assert!(!c2.has_direct_rule());
    }

    #[test]
    fn manual_from_url_splits_credentials() {
        let dir = std::env::temp_dir().join(format!("kordwin-proxy-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = kordwin_core::cred::LinuxFileStore::new(&dir);
        let cfg =
            manual_config_from_url("socks5://alice:SecretSentinel_123@127.0.0.1:1080", &store)
                .unwrap();
        let json = serde_json::to_string(&ProxyConfigDoc::new(cfg.clone())).unwrap();
        assert!(!json.contains("alice"));
        assert!(!json.contains("SecretSentinel_123"));
        assert_eq!(cfg.url.as_deref(), Some("socks5://127.0.0.1:1080"));
        assert_eq!(cfg.auth.as_ref().unwrap().target, DEFAULT_CRED_TARGET);
        let stored = store.get(DEFAULT_CRED_TARGET).unwrap().unwrap();
        assert!(stored.contains("alice"));
        assert!(stored.contains("SecretSentinel_123"));
        assert!(!cfg.redacted_summary().contains("SecretSentinel"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
