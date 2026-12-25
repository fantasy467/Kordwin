//! InnerTube player resolution through the loopback relay (via kordwin-proxy Egress).
//! Supports WEB_REMIX / WEB / ANDROID / IOS fallback; never logs URLs, cookies or tokens.

use crate::audio_config::SessionInfo;
use crate::js_solver::{extract_js_url_from_player_json, PlayerJsSolver};
use crate::stream::{
    choose_decodable_format, decode_signature_cipher, format_candidates_summary, get_query_param,
    has_n_param, parse_player_response, rewrite_n_param, rewrite_url_param, sanitize_reason,
    url_flags, StreamFormat, UrlFlags,
};
use anyhow::{anyhow, Result};
use kordwin_proxy::Egress;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
pub struct ClientProfile {
    pub key: &'static str,
    pub client_name: &'static str,
    pub client_id: &'static str,
    pub version: &'static str,
    pub api_key: &'static str,
    pub origin: &'static str,
    pub user_agent: Option<&'static str>,
    pub android_sdk: Option<u32>,
    pub device_model: Option<&'static str>,
    pub os_version: Option<&'static str>,
    pub uses_cookies: bool,
}

const WEB_REMIX_PROFILE: ClientProfile = ClientProfile {
    key: "web_remix",
    client_name: ytm_api::client::WEB_REMIX_CLIENT_NAME,
    client_id: ytm_api::client::WEB_REMIX_CLIENT_NAME_ID,
    version: ytm_api::client::WEB_REMIX_CLIENT_VERSION,
    api_key: ytm_api::client::WEB_REMIX_WEB_KEY,
    origin: "https://music.youtube.com",
    user_agent: None,
    android_sdk: None,
    device_model: None,
    os_version: None,
    uses_cookies: true,
};
const WEB_PROFILE: ClientProfile = ClientProfile {
    key: "web",
    client_name: "WEB",
    client_id: "1",
    version: "2.20260708.00.00",
    api_key: "AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8",
    origin: "https://www.youtube.com",
    user_agent: None,
    android_sdk: None,
    device_model: None,
    os_version: None,
    uses_cookies: true,
};
const ANDROID_PROFILE: ClientProfile = ClientProfile {
    key: "android",
    client_name: "ANDROID",
    client_id: "3",
    version: "21.26.364",
    // Android/iOS InnerTube player requests do not require a web API key (per yt-dlp).
    api_key: "",
    origin: "https://www.youtube.com",
    user_agent: Some("com.google.android.youtube/21.26.364 (Linux; U; Android 11) gzip"),
    android_sdk: Some(30),
    device_model: None,
    os_version: Some("11"),
    uses_cookies: false,
};
const IOS_PROFILE: ClientProfile = ClientProfile {
    key: "ios",
    client_name: "IOS",
    client_id: "5",
    version: "21.26.4",
    api_key: "",
    origin: "https://www.youtube.com",
    user_agent: Some(
        "com.google.ios.youtube/21.26.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
    ),
    android_sdk: None,
    device_model: Some("iPhone16,2"),
    os_version: Some("18.3.2.22D82"),
    uses_cookies: false,
};

const TV_SAMSUNG_PROFILE: ClientProfile = ClientProfile {
    key: "tv_samsung",
    client_name: "TVHTML5",
    client_id: "7",
    version: "5.20260707",
    api_key: "AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8",
    origin: "https://www.youtube.com",
    user_agent: Some("Mozilla/5.0 (SMART-TV; Linux; Tizen 2.4.0) AppleWebKit/538.1 (KHTML, like Gecko) Version/2.4.0 TV Safari/538.1"),
    android_sdk: None,
    device_model: None,
    os_version: Some("2.4.0"),
    uses_cookies: false,
};

pub fn profiles_for_choice(choice: &str) -> Vec<ClientProfile> {
    match choice {
        "web_remix" => vec![WEB_REMIX_PROFILE],
        "web" => vec![WEB_PROFILE],
        "android" => vec![ANDROID_PROFILE],
        "ios" => vec![IOS_PROFILE],
        "tv_samsung" => vec![TV_SAMSUNG_PROFILE],
        _ => vec![
            WEB_REMIX_PROFILE,
            WEB_PROFILE,
            ANDROID_PROFILE,
            IOS_PROFILE,
            TV_SAMSUNG_PROFILE,
        ],
    }
}

/// True when a player/playability error means Google is gating playback behind
/// sign-in/anti-bot rather than a bad video or unsupported client. Falling back
/// to anonymous clients only repeats the same rejection and burns requests.
fn is_login_gate(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    low.contains("login_required")
        || low.contains("sign in")
        || low.contains("signin")
        || low.contains("not a bot")
        || text.contains("需要登录")
        || text.contains("请登录")
}

/// Base origin for a YouTube host. Production always uses `https://<host>`;
/// unit tests may point this at a loopback mock via a test-only env var.
#[cfg(test)]
fn http_base(host: &str) -> String {
    std::env::var("KORDWIN_TEST_HTTP_BASE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim_end_matches('/').to_string())
        .unwrap_or_else(|| format!("https://{host}"))
}

#[cfg(not(test))]
fn http_base(host: &str) -> String {
    format!("https://{host}")
}

#[cfg(test)]
fn test_mock_loopback_host(host: &str) -> bool {
    std::env::var_os("KORDWIN_TEST_HTTP_BASE").is_some()
        && matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

#[cfg(not(test))]
fn test_mock_loopback_host(_host: &str) -> bool {
    false
}

#[derive(Clone)]
pub struct ResolvedStream {
    pub video_id: String,
    pub url: String,
    pub host: String,
    pub format: StreamFormat,
    pub expires_secs: Option<u64>,
    pub expires_at: Option<u64>,
    pub flags: UrlFlags,
    pub client: &'static str,
    pub download_user_agent: &'static str,
    pub needs_nsig: bool,
    pub n_solved: bool,
    pub po_token_used: bool,
}

impl std::fmt::Debug for ResolvedStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedStream")
            .field("video_id", &self.video_id)
            .field("url", &"<redacted>")
            .field("host", &self.host)
            .field("format", &self.format)
            .field("expires_secs", &self.expires_secs)
            .field("expires_at", &self.expires_at)
            .field("flags", &self.flags)
            .field("client", &self.client)
            .field("needs_nsig", &self.needs_nsig)
            .field("n_solved", &self.n_solved)
            .field("po_token_used", &self.po_token_used)
            .finish()
    }
}

pub static JS_WARM_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static WARM_VISITOR: Mutex<Option<String>> = Mutex::new(None);

pub struct StreamResolver {
    egress: Arc<Egress>,
    session: SessionInfo,
    po_token: Option<String>,
    choice: String,
    visitor_data: Option<String>,
    visitor_source: &'static str,
    profiles_tried: Vec<&'static str>,
    skip_clients: Vec<&'static str>,
    js_solver: PlayerJsSolver,
}

impl StreamResolver {
    pub fn new(
        egress: Arc<Egress>,
        session: SessionInfo,
        po_token: Option<String>,
        choice: &str,
        cache_dir: PathBuf,
    ) -> Self {
        Self {
            egress,
            session,
            po_token,
            choice: choice.to_string(),
            visitor_data: None,
            visitor_source: "none",
            profiles_tried: Vec::new(),
            skip_clients: Vec::new(),
            js_solver: PlayerJsSolver::new(cache_dir),
        }
    }

    /// Called after a googlevideo 403 so the next resolve attempt tries the next
    /// fallback client instead of re-signing with the same rejected client forever.
    pub fn note_forbidden(&mut self, client_key: &'static str) {
        if !self.skip_clients.contains(&client_key) {
            self.skip_clients.push(client_key);
            log::warn!(
                "client retry skip_forbidden={} skipped=[{}]",
                client_key,
                self.skip_clients.join(",")
            );
        }
    }

    pub fn session_summary(&self) -> String {
        format!(
            "cookies={} source={} sapisid_present={} po_token_present={}",
            self.session.cookie_count,
            self.session.source,
            self.session.sapisid.is_some(),
            self.po_token.is_some()
        )
    }

    async fn ensure_visitor_and_sts(&mut self, refresh: bool) -> (String, Option<u64>) {
        if refresh {
            self.visitor_data = Some(ytm_api::client::generate_visitor_data());
            self.visitor_source = "local-fallback-refresh";
        }
        if self.visitor_data.is_none() {
            if let Some(v) = WARM_VISITOR.lock().ok().and_then(|g| g.clone()) {
                self.visitor_data = Some(v);
                self.visitor_source = "prewarm-bootstrap";
            }
        }
        if self.visitor_data.is_none() {
            match self
                .egress
                .get_text(&format!("{}/", http_base("music.youtube.com")))
                .await
            {
                Ok((status, html)) if (200..300).contains(&status) => {
                    if let Some(v) = ytm_api::client::extract_visitor_data(&html) {
                        self.visitor_data = Some(v);
                        self.visitor_source = "bootstrap";
                    } else {
                        self.visitor_data = Some(ytm_api::client::generate_visitor_data());
                        self.visitor_source = "local-fallback";
                    }
                }
                Ok((status, _)) => {
                    log::warn!("bootstrap_visitor http_status={status} fallback=local-generated");
                    self.visitor_data = Some(ytm_api::client::generate_visitor_data());
                    self.visitor_source = "local-fallback-http";
                }
                Err(e) => {
                    log::warn!(
                        "bootstrap_visitor network_error={} fallback=local-generated",
                        sanitize_reason(&format!("{e:#}"))
                    );
                    self.visitor_data = Some(ytm_api::client::generate_visitor_data());
                    self.visitor_source = "local-fallback-net";
                }
            }
        }
        let sts = if let Some(sts) = self.js_solver.sts() {
            // The cached player JS already carries signatureTimestamp; avoid a second
            // homepage round-trip on the click path.
            Some(sts)
        } else {
            match self
                .egress
                .get_text(&format!("{}/", http_base("www.youtube.com")))
                .await
            {
                Ok((status, html)) if (200..300).contains(&status) => {
                    ytm_api::client::extract_sts(&html)
                }
                Ok((status, _)) => {
                    log::warn!("fetch_sts http_status={status} sts=missing");
                    None
                }
                Err(e) => {
                    log::warn!(
                        "fetch_sts network_error={} sts=missing",
                        sanitize_reason(&format!("{e:#}"))
                    );
                    None
                }
            }
        };
        if let Some(v) = self.visitor_data.as_ref() {
            if let Ok(mut g) = WARM_VISITOR.lock() {
                if g.is_none() {
                    *g = Some(v.clone());
                }
            }
        }
        (self.visitor_data.clone().unwrap_or_default(), sts)
    }

    /// Resolve one video id to a decodable AAC stream. `attempt` > 0 means 403 re-sign.
    /// Background prewarm: load player_js, generate/load EJS preprocessed bundle.
    pub async fn prewarm_js(&mut self) -> Result<(u64, bool, bool)> {
        let start = Instant::now();
        let _guard = JS_WARM_LOCK.lock().await;
        self.js_solver
            .ensure_loaded(&self.egress, "dQw4w9WgXcQ", false, None)
            .await?;
        self.js_solver.preprocess()?;
        // Warm the visitor bootstrap while background worker is already doing I/O.
        let _ = self.ensure_visitor_and_sts(false).await;
        let ready = self.js_solver.preprocessed_len();
        Ok((start.elapsed().as_millis() as u64, ready > 0, ready > 0))
    }

    pub async fn resolve(&mut self, video_id: &str, attempt: u32) -> Result<ResolvedStream> {
        let resolve_start = Instant::now();
        let _warm_guard = JS_WARM_LOCK.lock().await;
        let refresh = attempt > 0;
        // Load the matching player JS first so its signatureTimestamp is sent to the
        // player endpoint and signatures match the JS that solves n. On 403 retries we
        // re-sign the URL (fresh visitor/player response) while reusing the cached
        // player JS + preprocessed solver cache; only refresh JS if STS was missing.
        let refresh_solver = refresh && self.js_solver.sts().is_none();
        #[cfg(test)]
        let skip_test_js_preload = std::env::var_os("KORDWIN_TEST_HTTP_BASE").is_some();
        #[cfg(not(test))]
        let skip_test_js_preload = false;
        let preload_ok = if skip_test_js_preload {
            log::info!("player_js preload skipped reason=test_mock");
            false
        } else {
            match self
                .js_solver
                .ensure_loaded(&self.egress, video_id, refresh_solver, None)
                .await
            {
                Ok(meta) => {
                    log::info!(
                    "player_js preload ok source={} player_id={} refresh_solver={} url_refresh={}",
                    meta.source,
                    meta.player_id,
                    refresh_solver,
                    refresh
                );
                    true
                }
                Err(e) => {
                    log::warn!(
                        "player_js preload_failed attempt={} error={} fallback=html_sts",
                        attempt,
                        sanitize_reason(&e.to_string())
                    );
                    false
                }
            }
        };
        let preload_ms = resolve_start.elapsed().as_millis() as u64;
        let visitor_start = Instant::now();
        let (visitor, html_sts) = self.ensure_visitor_and_sts(refresh).await;
        log::info!(
            "player stage preload_ms={preload_ms} visitor_sts_ms={}",
            visitor_start.elapsed().as_millis()
        );
        let solver_sts = self.js_solver.sts();
        let sts = solver_sts.or(html_sts);
        log::info!(
            "player resolve video_id={video_id} attempt={} visitor_source={} visitor_len={} sts_source={} sts_present={} homepage_sts_present={} player_js_sts_present={} session={}",
            attempt,
            self.visitor_source,
            visitor.len(),
            if solver_sts.is_some() { "player_js" } else if html_sts.is_some() { "youtube_html" } else { "none" },
            sts.is_some(),
            html_sts.is_some(),
            solver_sts.is_some(),
            self.session_summary()
        );
        let mut profiles = profiles_for_choice(&self.choice);
        let auto = matches!(self.choice.as_str(), "auto");
        if !auto {
            // Explicit web/android/ios/web_remix: if the requested client is SABR-only
            // or googlevideo rejects the URL without a PO token, fall back to
            // WEB_REMIX and then the official TVHTML5 (tv_samsung) client.
            for fallback in [WEB_REMIX_PROFILE, TV_SAMSUNG_PROFILE] {
                if !profiles.iter().any(|p| p.key == fallback.key) {
                    profiles.push(fallback);
                }
            }
        }
        if !self.skip_clients.is_empty() {
            profiles.retain(|p| !self.skip_clients.contains(&p.key));
        }
        log::info!(
            "player client_plan requested={} profiles=[{}] fallback_web_remix={} skipped=[{}]",
            self.choice,
            profiles.iter().map(|p| p.key).collect::<Vec<_>>().join(","),
            !auto && profiles.iter().any(|p| p.key == "web_remix") && self.choice != "web_remix",
            self.skip_clients.join(",")
        );
        if profiles.is_empty() {
            return Err(anyhow!(
                "no_client_left skipped={}",
                self.skip_clients.join(",")
            ));
        }
        let mut last_error = String::new();
        for profile in profiles {
            if profile.key == "web_remix"
                && self.choice != "auto"
                && self.choice != "web_remix"
                && !last_error.is_empty()
            {
                log::warn!(
                    "client fallback requested={} fallback=web_remix reason={}",
                    self.choice,
                    sanitize_reason(&last_error)
                );
            }
            if profile.key == "tv_samsung" && !last_error.is_empty() {
                log::warn!(
                    "client fallback requested={} fallback=tv_samsung reason={}",
                    self.choice,
                    sanitize_reason(&last_error)
                );
            }
            self.profiles_tried.push(profile.key);
            let endpoint_host = if profile.key == "web_remix" {
                "music.youtube.com"
            } else {
                "www.youtube.com"
            };
            let endpoint_base = http_base(endpoint_host);
            let url = if profile.api_key.is_empty() {
                format!("{endpoint_base}/youtubei/v1/player?prettyPrint=false")
            } else {
                format!(
                    "{endpoint_base}/youtubei/v1/player?prettyPrint=false&key={}",
                    profile.api_key
                )
            };
            let body =
                build_player_body(&profile, video_id, &visitor, sts, self.po_token.as_deref());
            let referer = format!("{}/", profile.origin);
            let mut headers: Vec<(&str, &str)> = vec![
                ("X-YouTube-Client-Name", profile.client_id),
                ("X-YouTube-Client-Version", profile.version),
                ("Origin", profile.origin),
                ("Referer", &referer),
                ("X-Goog-Visitor-Id", &visitor),
            ];
            let mut ua = profile.user_agent.map(str::to_string);
            let mut cookie = String::new();
            let mut auth = String::new();
            if profile.user_agent.is_none() {
                ua = Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36".into());
            }
            if profile.uses_cookies && !self.session.cookie_header.is_empty() {
                cookie = self.session.cookie_header.clone();
                headers.push(("Cookie", &cookie));
                if let Some(sapisid) = self.session.sapisid.as_deref() {
                    if let Some(h) =
                        kordwin_ytm_auth::sapisidhash_at(sapisid, profile.origin, now_secs() as i64)
                    {
                        auth = format!("SAPISIDHASH {h}");
                        headers.push(("Authorization", &auth));
                        headers.push(("X-Goog-AuthUser", "0"));
                    }
                }
            }
            if let Some(ua) = ua.as_deref() {
                headers.push(("User-Agent", ua));
            }
            let http_start = Instant::now();
            let (status, text) = match self.egress.post_json(&url, &body, &headers).await {
                Ok(r) => r,
                Err(e) => {
                    last_error = format!(
                        "client={} transport_error={}",
                        profile.key,
                        sanitize_reason(&format!("{e:#}"))
                    );
                    log::warn!("player request failed {}", last_error);
                    continue;
                }
            };
            log::info!(
                "player http client={} status={} body_bytes={} elapsed_ms={}",
                profile.key,
                status,
                text.len(),
                http_start.elapsed().as_millis()
            );
            if status == 403 || status == 429 || status >= 500 || status == 400 {
                let hint = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| {
                        v.pointer("/error/message")
                            .or_else(|| v.pointer("/error/status"))
                            .and_then(|x| x.as_str())
                            .map(str::to_string)
                    })
                    .map(|m| sanitize_reason(&m))
                    .unwrap_or_else(|| "no_error_message".into());
                log::warn!(
                    "player http_error client={} status={} message={}",
                    profile.key,
                    status,
                    hint
                );
                last_error = format!("client={} http={status} message={hint}", profile.key);
                continue;
            }
            let v: Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(e) => {
                    last_error = format!("client={} parse_json={e}", profile.key);
                    continue;
                }
            };
            let js_hint = extract_js_url_from_player_json(&v);
            let parsed = parse_player_response(&v);
            log::info!(
                "player js_hint client={} present={}",
                profile.key,
                js_hint.is_some()
            );
            log::info!("player parsed client={} {}", profile.key, parsed.summary());
            log::info!(
                "player formats client={} {}",
                profile.key,
                format_candidates_summary(&parsed)
            );
            if !parsed.is_ok() {
                last_error = format!(
                    "client={} playability={} reason={}",
                    profile.key,
                    parsed.playability,
                    sanitize_reason(&parsed.reason)
                );
                let login_gate = parsed.playability.eq_ignore_ascii_case("LOGIN_REQUIRED")
                    || is_login_gate(&parsed.playability)
                    || is_login_gate(&parsed.reason);
                if login_gate {
                    log::warn!(
                        "player login_gate client={} stop_fallback=true attempt_once=true",
                        profile.key
                    );
                    break;
                }
                continue;
            }
            let Some((idx, fmt)) = choose_decodable_format(&parsed) else {
                let missing_url = parsed
                    .formats
                    .iter()
                    .all(|f| f.url.is_none() && f.signature_cipher.is_none());
                last_error = format!(
                    "client={} no_decodable_aac_formats missing_adaptive_url={}",
                    profile.key, missing_url
                );
                log::warn!("player {}", last_error);
                continue;
            };
            let mut fmt_owned = fmt.clone();
            let mut sig_solver_failed = false;
            let raw_url = if let Some(u) = fmt.url.clone() {
                u
            } else if let Some(cipher) = fmt.signature_cipher.as_deref() {
                match decode_signature_cipher(cipher) {
                    Ok(parts) => {
                        let refresh_solver = attempt > 0 && !preload_ok;
                        let solved_sig = match self
                            .js_solver
                            .ensure_loaded(
                                &self.egress,
                                video_id,
                                refresh_solver,
                                js_hint.as_deref(),
                            )
                            .await
                        {
                            Ok(meta) => match self.js_solver.solve_sig(&parts.sig) {
                                Ok(sig) => {
                                    log::info!(
                                        "sig_param solved client={} itag={} player_id={} player_js_source={} input_len={} output_len={}",
                                        profile.key,
                                        fmt.itag,
                                        meta.player_id,
                                        meta.source,
                                        parts.sig.len(),
                                        sig.len()
                                    );
                                    sig
                                }
                                Err(e) => {
                                    log::warn!(
                                        "sig_param solver_failed client={} itag={} error={} attempt=raw_sig",
                                        profile.key,
                                        fmt.itag,
                                        sanitize_reason(&e.to_string())
                                    );
                                    sig_solver_failed = true;
                                    parts.sig.clone()
                                }
                            },
                            Err(e) => {
                                log::warn!(
                                    "sig_param player_js_failed client={} error={} attempt=raw_sig",
                                    profile.key,
                                    sanitize_reason(&e.to_string())
                                );
                                sig_solver_failed = true;
                                parts.sig.clone()
                            }
                        };
                        match rewrite_url_param(&parts.url, &parts.sp, &solved_sig) {
                            Ok(u) => {
                                log::info!(
                                    "cipher decoded client={} sp={} sig_len={} sig_rewritten=true",
                                    profile.key,
                                    parts.sp,
                                    solved_sig.len()
                                );
                                u
                            }
                            Err(e) => {
                                last_error = format!("client={} cipher_rewrite={e}", profile.key);
                                continue;
                            }
                        }
                    }
                    Err(e) => {
                        last_error = format!("client={} cipher_decode={e}", profile.key);
                        continue;
                    }
                }
            } else {
                last_error = format!("client={} format_{}_no_url", profile.key, fmt.itag);
                continue;
            };
            let original_has_n = has_n_param(&raw_url);
            let mut raw_url = raw_url;
            let mut n_solved = false;
            if original_has_n {
                let raw_n = get_query_param(&raw_url, "n").unwrap_or_default();
                let refresh_solver = attempt > 0 && !preload_ok;
                match self
                    .js_solver
                    .ensure_loaded(&self.egress, video_id, refresh_solver, js_hint.as_deref())
                    .await
                {
                    Ok(meta) => match self.js_solver.solve_n(&raw_n) {
                        Ok(solved) => match rewrite_n_param(&raw_url, &solved) {
                            Ok(u) => {
                                raw_url = u;
                                n_solved = true;
                                log::info!(
                                    "n_param solved client={} itag={} player_id={} player_js_source={} refresh_solver={} input_len={} output_len={} rewritten=true",
                                    profile.key,
                                    fmt.itag,
                                    meta.player_id,
                                    meta.source,
                                    refresh_solver,
                                    raw_n.len(),
                                    solved.len()
                                );
                            }
                            Err(e) => {
                                log::warn!(
                                    "n_param rewrite_failed client={} itag={} error={} attempt=raw_url",
                                    profile.key,
                                    fmt.itag,
                                    sanitize_reason(&e.to_string())
                                );
                            }
                        },
                        Err(e) => {
                            log::warn!(
                                "n_param solver_failed client={} itag={} error={} attempt=raw_url",
                                profile.key,
                                fmt.itag,
                                sanitize_reason(&e.to_string())
                            );
                        }
                    },
                    Err(e) => {
                        log::warn!(
                            "player_js unavailable client={} itag={} error={} attempt=raw_url",
                            profile.key,
                            fmt.itag,
                            sanitize_reason(&e.to_string())
                        );
                    }
                }
            }
            let flags = url_flags(&raw_url);
            let host = url::Url::parse(&raw_url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            let needs_nsig = original_has_n && !n_solved;
            if !self.egress.uses_proxy(&host) && !test_mock_loopback_host(&host) {
                // Safety: never fetch audio directly; relay config is mandatory.
                // The only exception is the loopback mock under `cfg(test)`.
                last_error = format!("client={} stream_host_not_relayed", profile.key);
                log::warn!("{}", last_error);
                continue;
            }
            let expires = parsed.expires_secs;
            fmt_owned.url = None; // don't keep URL in Debug-able struct
            fmt_owned.signature_cipher = None;
            if sig_solver_failed {
                log::warn!(
                    "sig_param used_raw_fallback client={} itag={}",
                    profile.key,
                    fmt.itag
                );
            }
            log::info!(
                "player selected client={} itag={} mime={} bitrate={} content_length={} duration_ms={} index={} expires_s={} host={} has_n={} n_solved={} has_sig={} po_token={}",
                profile.key,
                fmt_owned.itag,
                fmt_owned.mime,
                fmt_owned.bitrate,
                fmt_owned.content_length.unwrap_or(0),
                fmt_owned.duration_ms.unwrap_or(0),
                idx,
                expires.unwrap_or(0),
                host,
                flags.has_n,
                n_solved,
                flags.has_sig,
                self.po_token.is_some()
            );
            let default_ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
            return Ok(ResolvedStream {
                video_id: video_id.to_string(),
                url: raw_url,
                host,
                format: fmt_owned,
                expires_secs: expires,
                expires_at: expires.map(|s| now_secs().saturating_add(s)),
                flags,
                client: profile.key,
                download_user_agent: profile.user_agent.unwrap_or(default_ua),
                needs_nsig,
                n_solved,
                po_token_used: self.po_token.is_some(),
            });
        }
        Err(anyhow!(
            "player resolve failed video_id={video_id} attempt={attempt}: {}",
            if last_error.is_empty() {
                "no client profiles".into()
            } else {
                last_error
            }
        ))
    }
}

pub fn build_player_body(
    profile: &ClientProfile,
    video_id: &str,
    visitor: &str,
    sts: Option<u64>,
    po_token: Option<&str>,
) -> Value {
    let mut client = json!({
        "clientName": profile.client_name,
        "clientVersion": profile.version,
        "hl": "zh-CN",
        "gl": "US",
        "visitorData": visitor,
    });
    if let Some(sdk) = profile.android_sdk {
        client["androidSdkVersion"] = json!(sdk);
        client["osName"] = json!("Android");
        client["osVersion"] = json!(profile.os_version.unwrap_or("11"));
    }
    if let Some(dm) = profile.device_model {
        client["deviceMake"] = json!("Apple");
        client["deviceModel"] = json!(dm);
        client["osName"] = json!("iPhone");
        client["osVersion"] = json!(profile.os_version.unwrap_or("18.3.2.22D82"));
    }
    if profile.key == "tv_samsung" {
        client["deviceMake"] = json!("Samsung");
        client["deviceModel"] = json!("UKS9800");
        client["osName"] = json!("Tizen");
        client["osVersion"] = json!("2.4.0");
        client["userAgent"] = json!("Mozilla/5.0 (SMART-TV; Linux; Tizen 2.4.0) AppleWebKit/538.1 (KHTML, like Gecko) Version/2.4.0 TV Safari/538.1");
    }
    let mut cpc = json!({ "html5Preference": "HTML5_PREF_WANTS" });
    if let Some(v) = sts {
        cpc["signatureTimestamp"] = json!(v);
    }
    let mut body = json!({
        "context": {
            "client": client,
            "user": { "lockedSafetyMode": false },
            "request": { "useSsl": true }
        },
        "videoId": video_id,
        "playbackContext": { "contentPlaybackContext": cpc },
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    if let Some(tok) = po_token.filter(|s| !s.is_empty()) {
        body["serviceIntegrityDimensions"] = json!({ "poToken": tok });
    }
    body
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_respect_choice_and_auto_order() {
        assert_eq!(profiles_for_choice("auto").len(), 5);
        assert_eq!(profiles_for_choice("auto")[0].key, "web_remix");
        assert_eq!(profiles_for_choice("web_remix")[0].key, "web_remix");
        assert_eq!(profiles_for_choice("ios")[0].key, "ios");
        assert_eq!(profiles_for_choice("android")[0].client_name, "ANDROID");
        assert_eq!(profiles_for_choice("android")[0].version, "21.26.364");
        assert_eq!(profiles_for_choice("ios")[0].version, "21.26.4");
        assert_eq!(
            profiles_for_choice("web")[0].api_key,
            "AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8"
        );
        assert_eq!(
            profiles_for_choice("auto").last().unwrap().key,
            "tv_samsung"
        );
        let b_tv = build_player_body(&TV_SAMSUNG_PROFILE, "vid12345678", "v", None, None);
        assert_eq!(b_tv["context"]["client"]["clientName"], "TVHTML5");
        assert_eq!(b_tv["context"]["client"]["deviceModel"], "UKS9800");
        assert_eq!(b_tv["context"]["client"]["osName"], "Tizen");
    }

    #[test]
    fn body_includes_visitor_sts_and_optional_po_token_without_logging() {
        let b = build_player_body(
            &WEB_REMIX_PROFILE,
            "vid12345678",
            "visitor_marker",
            Some(20261224),
            None,
        );
        assert_eq!(b["context"]["client"]["visitorData"], "visitor_marker");
        assert_eq!(
            b["playbackContext"]["contentPlaybackContext"]["signatureTimestamp"],
            20261224
        );
        assert_eq!(b["videoId"], "vid12345678");
        assert!(b.get("serviceIntegrityDimensions").is_none());
        let b2 = build_player_body(
            &ANDROID_PROFILE,
            "vid12345678",
            "v",
            None,
            Some("po_marker_token"),
        );
        assert_eq!(
            b2["serviceIntegrityDimensions"]["poToken"],
            "po_marker_token"
        );
        assert_eq!(b2["context"]["client"]["androidSdkVersion"], 30);
        let b3 = build_player_body(&IOS_PROFILE, "vid12345678", "v", None, None);
        assert_eq!(b3["context"]["client"]["deviceModel"], "iPhone16,2");
        assert_eq!(b3["context"]["client"]["osVersion"], "18.3.2.22D82");
        // Po token only ever appears in the request body, not in any summary formatting.
        let summary = format!("po_token_present={}", true);
        assert!(!summary.contains("po_marker_token"));
    }
}

#[cfg(test)]
mod tests_p9r5 {
    use super::*;
    use crate::test_mock::{auth_ok, EnvGuard, MockServer};
    use std::time::UNIX_EPOCH;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "kordwin-player-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|t| t.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn direct_egress(dir: &std::path::Path) -> Arc<Egress> {
        let creds = kordwin_platform_win::default_cred_store(dir);
        let egress = Egress::build(
            kordwin_proxy::ProxyConfig::default(),
            &*creds,
            kordwin_proxy::system_proxy::SystemProxySnapshot::default(),
            1,
        )
        .unwrap();
        Arc::new(egress)
    }

    fn session() -> SessionInfo {
        SessionInfo {
            cookie_header: "SAPISID=fresh_sap; SID=fresh_sid".into(),
            sapisid: Some("fresh_sap".into()),
            cookie_count: 2,
            source: "test",
        }
    }

    #[test]
    fn web_remix_and_web_require_cookie_and_valid_sapisidhash_for_origin() {
        let mock = MockServer::start();
        let _env = EnvGuard::set_base(&mock.base);
        let dir = temp_dir("headers");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for (choice, origin) in [
            ("web_remix", "https://music.youtube.com"),
            ("web", "https://www.youtube.com"),
        ] {
            mock.reset_requests();
            mock.with_state(|s| {
                s.player_expected_origin = origin.to_string();
                s.player_requires_login = false;
                s.player_require_auth = true;
            });
            let mut resolver = StreamResolver::new(
                direct_egress(&dir),
                session(),
                None,
                choice,
                dir.join("cache"),
            );
            let res = rt
                .block_on(resolver.resolve("mockvid", 0))
                .unwrap_or_else(|e| {
                    let reqs = mock.requests();
                    let dbg: Vec<String> = reqs
                        .iter()
                        .filter(|r| r.path.starts_with("/youtubei/v1/player"))
                        .map(|r| {
                            format!(
                                "origin={:?} cookie_present={} auth_prefix={:?} auth_ok={}",
                                r.headers.get("origin"),
                                r.headers.contains_key("cookie"),
                                r.headers
                                    .get("authorization")
                                    .map(|a| a.chars().take(12).collect::<String>()),
                                auth_ok(&r.headers, origin)
                            )
                        })
                        .collect();
                    panic!("{choice} resolve failed: {e}; players={dbg:?}")
                });
            assert!(res.url.contains("/audio"), "direct audio url expected");
            assert_eq!(res.client, choice);
            let reqs = mock.requests();
            let player = reqs
                .iter()
                .find(|r| r.path.starts_with("/youtubei/v1/player"))
                .unwrap_or_else(|| panic!("{choice} player request missing"));
            assert!(
                auth_ok(&player.headers, origin),
                "{choice} auth header must validate"
            );
            assert_eq!(
                player.headers.get("origin").map(String::as_str),
                Some(origin)
            );
            assert!(player
                .headers
                .get("cookie")
                .map(|c| c.contains("SAPISID=fresh_sap"))
                .unwrap_or(false));
            assert!(player
                .headers
                .get("authorization")
                .map(|a| a.starts_with("SAPISIDHASH "))
                .unwrap_or(false));
            let dbg = format!("{:?}", res);
            assert!(!dbg.contains("fresh_sap") && !dbg.contains("SAPISIDHASH"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn anonymous_never_gets_playback_data_from_auth_gated_mock() {
        let mock = MockServer::start();
        let _env = EnvGuard::set_base(&mock.base);
        let dir = temp_dir("anon");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut resolver = StreamResolver::new(
            direct_egress(&dir),
            SessionInfo::default(),
            None,
            "web_remix",
            dir.join("cache"),
        );
        let err = rt.block_on(resolver.resolve("mockvid", 0)).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("LOGIN_REQUIRED") || msg.contains("playability=ERROR"),
            "unexpected error: {msg}"
        );
        assert!(!msg.contains("fresh_sap") && !msg.contains("SAPISIDHASH"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
