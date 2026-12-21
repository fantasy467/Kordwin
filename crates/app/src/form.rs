use kordwin_core::cred::CredStore;
use kordwin_proxy::{manual_config_from_parts, AuthRef, ProxyConfig, ProxyMode, Rule, RuleAction};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManualKind {
    Socks5,
    Http,
    Https,
}

impl ManualKind {
    pub const ALL: [ManualKind; 3] = [ManualKind::Socks5, ManualKind::Http, ManualKind::Https];

    pub fn scheme(self) -> &'static str {
        match self {
            ManualKind::Socks5 => "socks5",
            ManualKind::Http => "http",
            ManualKind::Https => "https",
        }
    }

    pub fn from_scheme(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "http" => ManualKind::Http,
            "https" => ManualKind::Https,
            _ => ManualKind::Socks5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormField {
    Address,
    Port,
    Username,
    General,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldError {
    pub field: FormField,
    pub message: String,
}

impl FieldError {
    pub fn new(field: FormField, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

/// UI form model for 设置 · 网络与代理 (pure state, testable without egui).
#[derive(Clone, Debug)]
pub struct NetworkForm {
    pub mode: ProxyMode,
    pub kind: ManualKind,
    pub host: String,
    pub port: String,
    pub auth_on: bool,
    pub username: String,
    pub password: String,
    pub has_saved_credential: bool,
    pub rules: Vec<Rule>,
    pub rule_input: String,
    pub rule_action: RuleAction,
    pub errors: Vec<FieldError>,
}

impl Default for NetworkForm {
    fn default() -> Self {
        Self {
            mode: ProxyMode::Direct,
            kind: ManualKind::Socks5,
            host: String::new(),
            port: "1080".to_string(),
            auth_on: false,
            username: String::new(),
            password: String::new(),
            has_saved_credential: false,
            rules: Vec::new(),
            rule_input: String::new(),
            rule_action: RuleAction::Proxy,
            errors: Vec::new(),
        }
    }
}

impl NetworkForm {
    pub fn from_config(cfg: &ProxyConfig, creds: &dyn CredStore) -> Self {
        let mut f = Self {
            mode: cfg.mode,
            rules: cfg.rules.clone(),
            ..Default::default()
        };
        if let Some(raw) = cfg.url.as_deref() {
            if let Ok(u) = url::Url::parse(raw) {
                f.kind = ManualKind::from_scheme(u.scheme());
                f.host = u.host_str().unwrap_or("").to_string();
                if let Some(p) = u.port() {
                    f.port = p.to_string();
                }
            }
        }
        if let Some(auth) = &cfg.auth {
            f.auth_on = true;
            f.has_saved_credential = true;
            if let Ok(Some(secret)) = creds.get(&auth.target) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&secret) {
                    if let Some(u) = v.get("username").and_then(|x| x.as_str()) {
                        f.username = u.to_string();
                    }
                }
            }
        }
        f
    }

    pub fn validate(&self) -> Vec<FieldError> {
        let mut errs = Vec::new();
        if self.mode == ProxyMode::Manual {
            if self.host.trim().is_empty() {
                errs.push(FieldError::new(
                    FormField::Address,
                    kordwin_ui_kit::t(kordwin_ui_kit::Key::ErrAddressRequired),
                ));
            }
            let port_ok = self
                .port
                .trim()
                .parse::<u32>()
                .map(|p| (1..=65535).contains(&p))
                .unwrap_or(false);
            if !port_ok {
                errs.push(FieldError::new(
                    FormField::Port,
                    kordwin_ui_kit::t(kordwin_ui_kit::Key::ErrPortInvalid),
                ));
            }
            if self.auth_on && self.username.trim().is_empty() {
                errs.push(FieldError::new(
                    FormField::Username,
                    kordwin_ui_kit::t(kordwin_ui_kit::Key::ErrUsernameRequired),
                ));
            }
        }
        errs
    }

    pub fn has_direct_rule(&self) -> bool {
        self.rules.iter().any(|r| r.action == RuleAction::Direct)
    }

    pub fn add_rule(&mut self) -> bool {
        let pattern = self.rule_input.trim().to_string();
        if pattern.is_empty() {
            return false;
        }
        self.rules.push(Rule {
            pattern,
            action: self.rule_action,
        });
        self.rule_input.clear();
        true
    }

    /// Build the config to persist/apply. Assumes `validate()` passed.
    pub fn build_config(
        &self,
        existing_auth: Option<AuthRef>,
        creds: &dyn CredStore,
    ) -> Result<ProxyConfig, FieldError> {
        let errs = self.validate();
        if let Some(e) = errs.into_iter().next() {
            return Err(e);
        }
        match self.mode {
            ProxyMode::Direct | ProxyMode::System => Ok(ProxyConfig {
                mode: self.mode,
                url: None,
                auth: None,
                rules: self.rules.clone(),
                timeout_ms: kordwin_proxy::DEFAULT_TIMEOUT_MS,
                allow_direct_fallback: false,
            }),
            ProxyMode::Manual => {
                let port: u16 = self.port.trim().parse().map_err(|_| {
                    FieldError::new(
                        FormField::Port,
                        kordwin_ui_kit::t(kordwin_ui_kit::Key::ErrPortInvalid),
                    )
                })?;
                let host = self.host.trim();
                if self.auth_on {
                    let reuse_saved = self.has_saved_credential
                        && self.password.is_empty()
                        && existing_auth.is_some();
                    if reuse_saved {
                        let mut cfg = manual_config_from_parts(
                            self.kind.scheme(),
                            host,
                            port,
                            None,
                            None,
                            creds,
                        )
                        .map_err(|e| FieldError::new(FormField::General, e.to_string()))?;
                        cfg.auth = existing_auth;
                        cfg.rules = self.rules.clone();
                        return Ok(cfg);
                    }
                    let mut cfg = manual_config_from_parts(
                        self.kind.scheme(),
                        host,
                        port,
                        Some(self.username.trim()),
                        Some(self.password.as_str()),
                        creds,
                    )
                    .map_err(|e| FieldError::new(FormField::General, e.to_string()))?;
                    cfg.rules = self.rules.clone();
                    Ok(cfg)
                } else {
                    let mut cfg =
                        manual_config_from_parts(self.kind.scheme(), host, port, None, None, creds)
                            .map_err(|e| FieldError::new(FormField::General, e.to_string()))?;
                    cfg.rules = self.rules.clone();
                    Ok(cfg)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kordwin_core::cred::LinuxFileStore;
    use kordwin_proxy::ProxyConfigDoc;

    fn temp_store(tag: &str) -> (std::path::PathBuf, LinuxFileStore) {
        let dir = std::env::temp_dir().join(format!(
            "kordwin-form-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let s = LinuxFileStore::new(&dir);
        (dir, s)
    }

    #[test]
    fn validation_rules() {
        let mut f = NetworkForm {
            mode: ProxyMode::Manual,
            host: "".into(),
            port: "0".into(),
            auth_on: true,
            username: "".into(),
            ..Default::default()
        };
        let errs = f.validate();
        assert_eq!(errs.len(), 3);
        assert_eq!(errs[0].field, FormField::Address);
        assert_eq!(errs[1].field, FormField::Port);
        assert_eq!(errs[2].field, FormField::Username);
        f.host = "127.0.0.1".into();
        f.port = "65535".into();
        f.username = "u".into();
        assert!(f.validate().is_empty());
        f.port = "65536".into();
        assert_eq!(f.validate()[0].field, FormField::Port);
    }

    #[test]
    fn build_manual_with_auth_persists_to_credstore_only() {
        let (dir, creds) = temp_store("auth");
        let mut f = NetworkForm {
            mode: ProxyMode::Manual,
            kind: ManualKind::Socks5,
            host: "127.0.0.1".into(),
            port: "1080".into(),
            auth_on: true,
            username: "alice".into(),
            password: "FormSecret_88".into(),
            ..Default::default()
        };
        f.add_rule_dummy();
        let cfg = f.build_config(None, &creds).unwrap();
        assert_eq!(cfg.mode, ProxyMode::Manual);
        assert_eq!(cfg.url.as_deref(), Some("socks5://127.0.0.1:1080"));
        assert!(cfg.auth.is_some());
        let json = serde_json::to_string(&ProxyConfigDoc::new(cfg.clone())).unwrap();
        assert!(!json.contains("FormSecret_88"));
        let reloaded = NetworkForm::from_config(&cfg, &creds);
        assert!(reloaded.auth_on);
        assert!(reloaded.has_saved_credential);
        assert_eq!(reloaded.username, "alice");
        assert!(reloaded.password.is_empty());
        // Re-saving without typing a new password reuses the stored credential.
        let cfg2 = reloaded.build_config(cfg.auth.clone(), &creds).unwrap();
        assert_eq!(cfg2.url, cfg.url);
        assert!(cfg2.auth.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    impl NetworkForm {
        fn add_rule_dummy(&mut self) {
            self.rule_input = "*.example.com".into();
            self.rule_action = RuleAction::Direct;
            assert!(self.add_rule());
            assert!(self.has_direct_rule());
        }
    }
}
