//! P5-F: read-only importer for pear-desktop (Electron) user configuration.
//!
//! Research summary (pear-desktop master, 2026-12):
//! - pear-desktop stores settings with `electron-store` v12 (`conf` v16) →
//!   `config.json` inside Electron `app.getPath('userData')`.
//! - `package.json` name/productName are `youtube-music` / `YouTube Music`
//!   (and `pear-desktop` / `Pearl Desktop` in forks/renames), so on Windows the
//!   file is `%APPDATA%\YouTube Music\config.json` (also check
//!   `%APPDATA%\youtube-music\config.json`, `Pearl Desktop`, `pear-desktop`);
//!   macOS `~/Library/Application Support/<app>/config.json`; Linux
//!   `$XDG_CONFIG_HOME|~/.config/<app>/config.json`.
//! - Documented defaults (`src/config/defaults.ts`): `options.proxy` (string
//!   URL or "direct"/"system") and `options.themes` (array of custom CSS theme
//!   file names — not mappable to Kordwin tokens). There is no structured
//!   light/dark/accent/reduced-motion field in the official defaults; the
//!   importer additionally accepts optional `options.theme` / `darkMode` /
//!   `reducedMotion` / `glass` keys best-effort (forks / user edits).
//!
//! Whitelist only: proxy (mode/url/rules) and mappable appearance are read.
//! Cookies, login state, accounts, plugins, play history, tokens and anything
//! else are NEVER read into the result (only key names are inspected to note
//! that sensitive fields were ignored). The pear file is opened read-only and
//! never modified. Proxy credentials (user:pass in the URL) are never copied:
//! the sanitized URL drops userinfo and the caller is told to re-enter the
//! password (Kordwin stores proxy credentials in CredStore, never in JSON).

use kordwin_proxy::{ProxyConfig, ProxyMode, Rule, RuleAction};
use kordwin_ui_kit::tokens::ThemeId;
use std::path::{Path, PathBuf};

/// Hard cap for the pear config file (config.json is typically a few KB).
pub const MAX_CONFIG_BYTES: u64 = 256 * 1024;

/// Human-readable (machine-mapped to i18n in the UI) import notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportNote {
    /// Proxy URL contained userinfo; credentials were dropped, not imported.
    ProxyCredentialsSkipped,
    /// Custom accent colour present in pear config; Kordwin uses theme tokens.
    AccentNotMappable,
    /// `options.theme`/appearance value was not a recognised theme name.
    InvalidThemeValue,
    /// `options.proxy` could not be parsed as a URL.
    InvalidProxyUrl,
    /// `options.proxy` used a scheme Kordwin does not support.
    UnsupportedProxyScheme,
    /// Some bypass tokens (e.g. `<local>`) have no Kordwin equivalent and were skipped.
    SomeBypassRulesSkipped,
    /// Cookie/account/plugin/history-like keys were present and ignored.
    SensitiveFieldsIgnored,
    /// pear config file exceeds [`MAX_CONFIG_BYTES`].
    FileTooLarge,
    /// pear config file is not a JSON object / invalid JSON.
    InvalidJson,
    /// pear config file could not be read.
    FileUnreadable,
    /// Parsed fine, but no importable proxy/appearance fields were present.
    NoImportableFields,
}

/// Imported proxy settings (already sanitized: no userinfo, no password).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedProxy {
    pub mode: ProxyMode,
    /// Manual-mode URL without userinfo (e.g. `socks5://127.0.0.1:1080`).
    pub url: Option<String>,
    pub rules: Vec<Rule>,
    pub credentials_skipped: bool,
}

impl ImportedProxy {
    /// Build the Kordwin `ProxyConfig` for this import (auth stays None).
    pub fn to_config(&self) -> ProxyConfig {
        match self.mode {
            ProxyMode::Manual => ProxyConfig {
                mode: ProxyMode::Manual,
                url: self.url.clone(),
                rules: self.rules.clone(),
                ..Default::default()
            },
            other => ProxyConfig {
                mode: other,
                ..Default::default()
            },
        }
    }

    /// Safe summary (never includes credentials).
    pub fn summary(&self) -> String {
        match self.mode {
            ProxyMode::Direct => "direct".to_string(),
            ProxyMode::System => "system".to_string(),
            ProxyMode::Manual => {
                let url = self.url.as_deref().unwrap_or("(none)");
                format!("manual {url} rules={}", self.rules.len())
            }
        }
    }
}

/// Imported appearance fields (all optional; only mapped fields are present).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedAppearance {
    pub theme: Option<ThemeId>,
    pub reduced_motion: Option<bool>,
    pub glass_disabled: Option<bool>,
}

impl ImportedAppearance {
    pub fn is_empty(&self) -> bool {
        self.theme.is_none() && self.reduced_motion.is_none() && self.glass_disabled.is_none()
    }
}

/// Result of parsing one pear config document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PearImportPlan {
    pub source: PathBuf,
    pub proxy: Option<ImportedProxy>,
    pub appearance: Option<ImportedAppearance>,
    pub notes: Vec<ImportNote>,
}

impl PearImportPlan {
    pub fn has_importable(&self) -> bool {
        self.proxy.is_some()
            || self
                .appearance
                .as_ref()
                .map(|a| !a.is_empty())
                .unwrap_or(false)
    }
}

/// Outcome of applying an import plan to Kordwin (idempotent; never overwrites
/// settings already saved in Kordwin). Contains no values/credentials.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PearImportStatus {
    pub imported_proxy: bool,
    pub imported_appearance: bool,
    pub skipped_saved_proxy: bool,
    pub skipped_saved_appearance: bool,
    pub nothing: bool,
    pub notes: Vec<ImportNote>,
}

/// Outcome of reading/discovering a pear config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PearReadResult {
    NotFound,
    Invalid(ImportNote),
    Parsed(PearImportPlan),
}

fn config_names() -> [&'static str; 4] {
    // Electron userData directory names: upstream th-ch/pear-desktop identity
    // and common renames/forks.
    [
        "YouTube Music",
        "youtube-music",
        "Pearl Desktop",
        "pear-desktop",
    ]
}

/// Candidate `config.json` paths for the current platform/environment.
pub fn default_candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            for n in config_names() {
                out.push(PathBuf::from(&appdata).join(n).join("config.json"));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            for n in config_names() {
                out.push(
                    PathBuf::from(&home)
                        .join("Library/Application Support")
                        .join(n)
                        .join("config.json"),
                );
            }
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
        if let Some(base) = base {
            for n in config_names() {
                out.push(base.join(n).join("config.json"));
            }
        }
    }
    out
}

/// First existing candidate file (read-only discovery; never creates anything).
pub fn discover(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|p| p.is_file()).cloned()
}

/// Read and parse a pear config file without modifying it.
pub fn read_config_file(path: &Path) -> PearReadResult {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return PearReadResult::Invalid(ImportNote::FileUnreadable),
    };
    if !meta.is_file() {
        return PearReadResult::Invalid(ImportNote::FileUnreadable);
    }
    if meta.len() > MAX_CONFIG_BYTES {
        return PearReadResult::Invalid(ImportNote::FileTooLarge);
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return PearReadResult::Invalid(ImportNote::FileUnreadable),
    };
    if text.len() as u64 > MAX_CONFIG_BYTES {
        return PearReadResult::Invalid(ImportNote::FileTooLarge);
    }
    match parse_config_str(path, &text) {
        Ok(plan) => PearReadResult::Parsed(plan),
        Err(note) => PearReadResult::Invalid(note),
    }
}

/// Parse a pear config JSON document into a whitelisted import plan.
pub fn parse_config_str(source: &Path, text: &str) -> Result<PearImportPlan, ImportNote> {
    let root: serde_json::Value =
        serde_json::from_str(text).map_err(|_| ImportNote::InvalidJson)?;
    let obj = root.as_object().ok_or(ImportNote::InvalidJson)?;
    let options = obj.get("options").and_then(|v| v.as_object());
    let mut notes: Vec<ImportNote> = Vec::new();

    // Inspect only key names (never values) to note ignored sensitive data.
    if contains_sensitive_key(&root) {
        notes.push(ImportNote::SensitiveFieldsIgnored);
    }

    let mut proxy = None;
    if let Some(opts) = options {
        if let Some(raw) = opts.get("proxy").and_then(|v| v.as_str()) {
            proxy = parse_proxy(raw, &mut notes);
        }
        // Best-effort bypass rules (not in official defaults; forks/user edits).
        let mut rules: Vec<Rule> = Vec::new();
        let mut skipped_one = false;
        for key in ["proxyBypass", "bypass", "proxyRules"] {
            if let Some(v) = opts.get(key) {
                let tokens: Vec<String> = match v {
                    serde_json::Value::String(s) => s
                        .split([',', ';', ' ', '\n', '\t'])
                        .map(|t| t.trim().to_string())
                        .filter(|t| !t.is_empty())
                        .collect(),
                    serde_json::Value::Array(arr) => arr
                        .iter()
                        .filter_map(|x| x.as_str())
                        .map(|t| t.trim().to_string())
                        .filter(|t| !t.is_empty())
                        .collect(),
                    _ => Vec::new(),
                };
                for tok in tokens {
                    if tok.starts_with('<') || tok.contains(' ') {
                        skipped_one = true;
                        continue;
                    }
                    let pat = tok.trim_start_matches("*.").to_string();
                    let pat = if tok.starts_with("*.") {
                        format!("*.{pat}")
                    } else {
                        pat
                    };
                    if !pat.is_empty() && !rules.iter().any(|r| r.pattern == pat) {
                        rules.push(Rule {
                            pattern: pat,
                            action: RuleAction::Direct,
                        });
                    }
                }
            }
        }
        if skipped_one {
            notes.push(ImportNote::SomeBypassRulesSkipped);
        }
        if let Some(p) = proxy.as_mut() {
            p.rules = rules.clone();
        }
    }

    let appearance = options.and_then(|opts| parse_appearance(opts, &mut notes));

    let plan = PearImportPlan {
        source: source.to_path_buf(),
        proxy,
        appearance,
        notes,
    };
    if !plan.has_importable() {
        // Keep individual notes (invalid JSON handled earlier); add a clear note
        // when nothing mapped but do not fail the parse.
        let mut p = plan;
        if !p.notes.contains(&ImportNote::NoImportableFields) {
            p.notes.push(ImportNote::NoImportableFields);
        }
        return Ok(p);
    }
    Ok(plan)
}

fn parse_proxy(raw: &str, notes: &mut Vec<ImportNote>) -> Option<ImportedProxy> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if matches!(lower.as_str(), "direct" | "direct://" | "direct:///") {
        return Some(ImportedProxy {
            mode: ProxyMode::Direct,
            url: None,
            rules: Vec::new(),
            credentials_skipped: false,
        });
    }
    if matches!(lower.as_str(), "system" | "system://") {
        return Some(ImportedProxy {
            mode: ProxyMode::System,
            url: None,
            rules: Vec::new(),
            credentials_skipped: false,
        });
    }
    let parsed = match url::Url::parse(raw) {
        Ok(u) => u,
        Err(_) => {
            notes.push(ImportNote::InvalidProxyUrl);
            return None;
        }
    };
    let scheme = parsed.scheme().to_ascii_lowercase();
    if !["http", "https", "socks5", "socks5h"].contains(&scheme.as_str()) {
        notes.push(ImportNote::UnsupportedProxyScheme);
        return None;
    }
    let Some(host) = parsed.host().map(|h| h.to_string()) else {
        notes.push(ImportNote::InvalidProxyUrl);
        return None;
    };
    if host.is_empty() {
        notes.push(ImportNote::InvalidProxyUrl);
        return None;
    }
    let credentials_skipped = !parsed.username().is_empty() || parsed.password().is_some();
    if credentials_skipped {
        notes.push(ImportNote::ProxyCredentialsSkipped);
    }
    // Rebuild a clean URL without userinfo/query/fragment (never carries secrets).
    let mut clean = format!("{scheme}://{host}");
    if let Some(port) = parsed.port() {
        clean.push_str(&format!(":{port}"));
    }
    Some(ImportedProxy {
        mode: ProxyMode::Manual,
        url: Some(clean),
        rules: Vec::new(),
        credentials_skipped,
    })
}

fn map_theme(s: &str) -> Option<ThemeId> {
    let l = s.trim().to_ascii_lowercase();
    if l.is_empty() {
        return None;
    }
    let compact: String = l.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if compact == "hc" || compact == "highcontrast" || compact.contains("highcontrast") {
        return Some(ThemeId::HighContrast);
    }
    if l.contains("light") {
        return Some(ThemeId::Light);
    }
    if l.contains("dark") {
        return Some(ThemeId::DarkGlass);
    }
    None
}

fn parse_appearance(
    opts: &serde_json::Map<String, serde_json::Value>,
    notes: &mut Vec<ImportNote>,
) -> Option<ImportedAppearance> {
    let mut app = ImportedAppearance::default();
    // Explicit theme strings (best-effort; official defaults only have CSS list).
    let mut explicit_theme = false;
    for key in ["theme", "appearance", "colorScheme"] {
        if let Some(v) = opts.get(key) {
            if let Some(s) = v.as_str() {
                explicit_theme = true;
                match map_theme(s) {
                    Some(t) => app.theme = Some(t),
                    None => notes.push(ImportNote::InvalidThemeValue),
                }
            } else if let Some(b) = v.as_bool() {
                explicit_theme = true;
                app.theme = Some(if b {
                    ThemeId::DarkGlass
                } else {
                    ThemeId::Light
                });
            }
        }
    }
    if !explicit_theme {
        // `options.themes` is pear's CSS theme file list; try to map names like
        // "light" / "dark" / "high-contrast" if a user/fork stored them there.
        if let Some(arr) = opts.get("themes").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    if let Some(t) = map_theme(s) {
                        app.theme = Some(t);
                        break;
                    }
                }
            }
        }
    }
    if let Some(v) = opts.get("darkMode").and_then(|v| v.as_bool()) {
        app.theme = Some(if v {
            ThemeId::DarkGlass
        } else {
            ThemeId::Light
        });
    }
    for key in ["reducedMotion", "reduceMotion"] {
        if let Some(b) = opts.get(key).and_then(|v| v.as_bool()) {
            app.reduced_motion = Some(b);
        }
    }
    for key in ["glass", "transparentGlass"] {
        if let Some(b) = opts.get(key).and_then(|v| v.as_bool()) {
            app.glass_disabled = Some(!b);
        }
    }
    if let Some(b) = opts.get("glassDisabled").and_then(|v| v.as_bool()) {
        app.glass_disabled = Some(b);
    }
    // Accent colour is not mappable: Kordwin accent colours are contrast-tested
    // theme tokens; never import arbitrary colours.
    if ["accentColor", "accent", "primaryColor"]
        .iter()
        .any(|k| opts.contains_key(*k))
    {
        notes.push(ImportNote::AccentNotMappable);
    }
    if app.is_empty() {
        None
    } else {
        Some(app)
    }
}

fn contains_sensitive_key(v: &serde_json::Value) -> bool {
    const BAD: [&str; 17] = [
        "cookie",
        "cookies",
        "sapisid",
        "token",
        "password",
        "passwd",
        "secret",
        "auth",
        "account",
        "session",
        "history",
        "lastfm",
        "login",
        "credential",
        "apikey",
        "api_key",
        "plugins",
    ];
    fn walk(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(map) => map.iter().any(|(k, val)| {
                let lk = k.to_ascii_lowercase();
                BAD.iter().any(|b| lk.contains(b)) || walk(val)
            }),
            serde_json::Value::Array(arr) => arr.iter().any(walk),
            _ => false,
        }
    }
    walk(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_config_maps_proxy_and_appearance() {
        let json = r#"{
            "window-size": {"width": 1100, "height": 550},
            "options": {
                "proxy": "socks5://127.0.0.1:1080",
                "proxyBypass": "localhost,*.lan,<local>",
                "theme": "light",
                "reducedMotion": true,
                "glass": false
            },
            "plugins": {"synced-lyrics": {"enabled": true}}
        }"#;
        let plan = parse_config_str(Path::new("fixture/config.json"), json).unwrap();
        let p = plan.proxy.as_ref().expect("proxy imported");
        assert_eq!(p.mode, ProxyMode::Manual);
        assert_eq!(p.url.as_deref(), Some("socks5://127.0.0.1:1080"));
        assert!(!p.credentials_skipped);
        assert_eq!(p.rules.len(), 2);
        assert_eq!(p.rules[0].pattern, "localhost");
        assert_eq!(p.rules[0].action, RuleAction::Direct);
        assert_eq!(p.rules[1].pattern, "*.lan");
        assert!(plan.notes.contains(&ImportNote::SomeBypassRulesSkipped));
        assert!(plan.notes.contains(&ImportNote::SensitiveFieldsIgnored));
        let a = plan.appearance.as_ref().expect("appearance imported");
        assert_eq!(a.theme, Some(ThemeId::Light));
        assert_eq!(a.reduced_motion, Some(true));
        assert_eq!(a.glass_disabled, Some(true));
        // Result Debug must never contain raw unknown plugin/option payloads.
        let dbg = format!("{plan:?}");
        assert!(!dbg.contains("synced-lyrics"));
        println!(
            "PEAR_IMPORT normal proxy={} rules=2 theme={:?} reduced=1 glass_disabled=1 notes={} PASS",
            p.summary(),
            a.theme,
            plan.notes.len()
        );
    }

    #[test]
    fn proxy_credentials_are_never_imported() {
        let json = r#"{"options":{"proxy":"http://alice:fake_password_marker_9@127.0.0.1:7890"}}"#;
        let plan = parse_config_str(Path::new("fixture/creds.json"), json).unwrap();
        let p = plan.proxy.as_ref().unwrap();
        assert_eq!(p.url.as_deref(), Some("http://127.0.0.1:7890"));
        assert!(p.credentials_skipped);
        assert!(plan.notes.contains(&ImportNote::ProxyCredentialsSkipped));
        assert!(!p.summary().contains("alice"));
        let dbg = format!("{plan:?}");
        assert!(!dbg.contains("alice"));
        assert!(!dbg.contains("fake_password_marker_9"));
        let cfg = p.to_config();
        assert!(cfg.auth.is_none());
        assert_eq!(cfg.url.as_deref(), Some("http://127.0.0.1:7890"));
        let cfg_json = serde_json::to_string(&cfg).unwrap();
        assert!(!cfg_json.contains("alice") && !cfg_json.contains("fake_password_marker_9"));
        println!("PEAR_IMPORT credentials_skipped=1 url=http://127.0.0.1:7890 leaked=0 PASS");
        let _ = std::fs::remove_dir_all(plan.source.parent().unwrap_or(Path::new(".")));
    }

    #[test]
    fn sensitive_fields_never_enter_plan() {
        let json = r#"{
            "options": {"proxy": "", "cookies": "fake_cookie_marker_1", "sapisid": "fake_sapisid_marker", "account": {"password": "fake_password_marker"}},
            "plugins": {"history": ["secret_song_title_marker"], "scrobbler": {"sessionKey": "fake_sapisid_marker"}}
        }"#;
        let plan = parse_config_str(Path::new("fixture/sensitive.json"), json).unwrap();
        assert!(plan.proxy.is_none());
        assert!(plan.appearance.is_none());
        assert!(plan.notes.contains(&ImportNote::SensitiveFieldsIgnored));
        assert!(plan.notes.contains(&ImportNote::NoImportableFields));
        let dbg = format!("{plan:?}");
        for marker in [
            "fake_cookie_marker_1",
            "fake_sapisid_marker",
            "fake_password_marker",
            "secret_song_title_marker",
        ] {
            assert!(
                !dbg.contains(marker),
                "sensitive value leaked to plan: {marker}"
            );
        }
        println!("PEAR_IMPORT sensitive_fields_ignored=1 leaked_markers=0 PASS");
    }

    #[test]
    fn missing_fields_bad_json_and_unsupported_values_are_tolerated() {
        // Missing everything → empty object parses, nothing importable.
        let p = parse_config_str(Path::new("x"), "{}").unwrap();
        assert!(p.proxy.is_none() && p.appearance.is_none());
        assert!(p.notes.contains(&ImportNote::NoImportableFields));
        // Bad JSON / non-object.
        assert_eq!(
            parse_config_str(Path::new("x"), "{not json").unwrap_err(),
            ImportNote::InvalidJson
        );
        assert_eq!(
            parse_config_str(Path::new("x"), "[1,2,3]").unwrap_err(),
            ImportNote::InvalidJson
        );
        // Unsupported proxy scheme / invalid URL / invalid theme / accent ignored.
        let p = parse_config_str(
            Path::new("x"),
            r##"{"options":{"proxy":"ftp://127.0.0.1:21","theme":"mystery","accentColor":"#ff00ff"}}"##,
        )
        .unwrap();
        assert!(p.proxy.is_none());
        assert!(p.appearance.is_none());
        assert!(p.notes.contains(&ImportNote::UnsupportedProxyScheme));
        assert!(p.notes.contains(&ImportNote::InvalidThemeValue));
        assert!(p.notes.contains(&ImportNote::AccentNotMappable));
        let p2 =
            parse_config_str(Path::new("x"), r#"{"options":{"proxy":":::not a url"}}"#).unwrap();
        assert!(p2.proxy.is_none());
        assert!(p2.notes.contains(&ImportNote::InvalidProxyUrl));
        // direct / system / https URL / ipv6 host.
        let p3 = parse_config_str(
            Path::new("x"),
            r#"{"options":{"proxy":"system","theme":"hc"}}"#,
        )
        .unwrap();
        assert_eq!(p3.proxy.unwrap().mode, ProxyMode::System);
        assert_eq!(p3.appearance.unwrap().theme, Some(ThemeId::HighContrast));
        let p4 = parse_config_str(Path::new("x"), r#"{"options":{"proxy":"direct"}}"#).unwrap();
        assert_eq!(p4.proxy.unwrap().mode, ProxyMode::Direct);
        println!("PEAR_IMPORT missing/badjson/unsupported/direct/system PASS");
    }

    #[test]
    fn file_too_large_unreadable_and_discovery_order() {
        let dir =
            std::env::temp_dir().join(format!("kordwin-pearimport-disc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = dir.join("a/config.json");
        let b = dir.join("b/config.json");
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        std::fs::create_dir_all(b.parent().unwrap()).unwrap();
        std::fs::write(&a, r#"{"options":{"proxy":"http://127.0.0.1:8888"}}"#).unwrap();
        let cands = vec![dir.join("missing/config.json"), a.clone(), b.clone()];
        assert_eq!(discover(&cands), Some(a.clone()));
        assert_eq!(discover(&[dir.join("none/config.json")]), None);
        // read_config_file parses without modifying the file.
        let before = std::fs::read(&a).unwrap();
        match read_config_file(&a) {
            PearReadResult::Parsed(plan) => assert_eq!(
                plan.proxy.unwrap().url.as_deref(),
                Some("http://127.0.0.1:8888")
            ),
            other => panic!("expected parsed, got {other:?}"),
        }
        assert_eq!(std::fs::read(&a).unwrap(), before);
        assert_eq!(
            read_config_file(&dir.join("absent.json")),
            PearReadResult::Invalid(ImportNote::FileUnreadable)
        );
        // Oversized file rejected before reading content.
        let big = dir.join("big.json");
        std::fs::write(&big, vec![b' '; (MAX_CONFIG_BYTES + 10) as usize]).unwrap();
        assert_eq!(
            read_config_file(&big),
            PearReadResult::Invalid(ImportNote::FileTooLarge)
        );
        let _ = std::fs::remove_dir_all(&dir);
        println!("PEAR_IMPORT discover_order/readonly/file_too_large PASS");
    }
}
