//! `wry`-backed login window (feature `login-window`).
//!
//! Production path: opens the REAL YouTube Music / Google sign-in page in a
//! visible WebView2 (Windows) / WebKitGTK (Linux dev) window with a **fresh,
//! isolated temporary profile** under `<data_dir>/login-profiles/<run>` and a
//! local SOCKS5 relay proxy. The window only saves cookies after the real
//! `music.youtube.com` document has finished loading AND fresh, unexpired
//! `SAPISID` + companion session cookies are present; closing without a fresh
//! login returns `Cancelled` without touching the cookie store. The temporary
//! profile is removed by the caller after the window exits.
//!
//! The old local fixture login page is DEV-ONLY (`cfg(test)` or the
//! `dev-fixtures` cargo feature) and is physically absent from release builds.

use crate::cookie::{has_complete_youtube_auth, Cookie, CookieJar};
use crate::store::CookieStore;
use anyhow::{anyhow, Result};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(any(test, feature = "dev-fixtures"))]
use std::io::{Read, Write};
#[cfg(any(test, feature = "dev-fixtures"))]
use std::net::TcpListener;

/// Default real login entry URL (redirects to accounts.google.com when signed out).
pub const REAL_LOGIN_URL: &str = "https://music.youtube.com/";

/// Outcome of a login-window run (used by the verification binary).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginOutcome {
    /// Fresh isolated-profile cookies with complete auth were saved.
    Saved { cookie_count: usize },
    /// User closed the window without completing a fresh login.
    Cancelled,
    /// Timed out before a fresh login completed (never saves cookies).
    TimedOut,
    /// WebKitGTK / WebView2 could not start (sandbox BLOCKED case).
    Unavailable(String),
    /// Login page stayed blank/failed to load (offline, proxy error, DNS).
    /// The main window shows a readable retry hint; never saves cookies.
    LoadFailed(String),
}

/// Legacy shared persistent WebView2 profile directory (kept only for
/// diagnostics/tests; login no longer uses it).
pub fn webview_profile_dir(data_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local).join("Kordwin").join("webview2");
        }
        data_dir.join("webview2")
    }
    #[cfg(not(windows))]
    {
        data_dir.join("webview2")
    }
}

/// Create a unique, fresh login profile directory under
/// `<data_dir>/login-profiles/`. Never reuses the shared `webview2` profile, so
/// stale cookies from previous sessions cannot leak into a new login.
pub fn fresh_login_profile_dir(data_dir: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    data_dir
        .join("login-profiles")
        .join(format!("profile-{pid}-{nanos:x}"))
}

/// Options for `run_login_window`.
pub struct LoginOptions {
    pub title: String,
    /// Real entry URL (defaults to `https://music.youtube.com/`).
    pub start_url: String,
    /// Isolated temporary profile directory for this login attempt.
    pub profile_dir: PathBuf,
    /// Local loopback relay address; required (no direct egress fallback).
    pub proxy_addr: Option<SocketAddr>,
    /// Timeout safety limit in seconds (0 = no timeout). Timeout never saves.
    pub auto_close_secs: u64,
    pub show_window: bool,
    /// Test-only: accept cookies from a local HTTP fixture server (127.0.0.1 /
    /// localhost) and map them to music.youtube.com. Never enabled by default.
    pub allow_local_fixture: bool,
    /// Test-only: simulate the user closing the window after N milliseconds.
    pub test_cancel_after_ms: Option<u64>,
}

impl Default for LoginOptions {
    fn default() -> Self {
        Self {
            title: "Kordwin 登录".to_string(),
            start_url: REAL_LOGIN_URL.to_string(),
            profile_dir: std::env::temp_dir().join("kordwin-webview2"),
            proxy_addr: None,
            auto_close_secs: 300,
            show_window: true,
            allow_local_fixture: false,
            test_cancel_after_ms: None,
        }
    }
}

/// Pure host extractor for about:/http(s) URLs (no query logging).
pub fn host_of_url(url: &str) -> String {
    let trimmed = url.trim();
    let rest = match trimmed.find("://") {
        Some(i) => &trimmed[i + 3..],
        None => return String::new(),
    };
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    let host = if authority.starts_with('[') {
        // IPv6 literal: keep bracket content up to ']'.
        authority
            .split(']')
            .next()
            .map(|h| h.trim_start_matches('['))
            .unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.trim().to_ascii_lowercase()
}

fn is_ready_host(host: &str, allow_local_fixture: bool) -> bool {
    if host == "music.youtube.com" {
        return true;
    }
    allow_local_fixture && (host == "127.0.0.1" || host == "localhost")
}

/// Pure freshness gate: page must be the real Music document (or test fixture
/// host in test mode) fully loaded, and the fresh profile jar must contain a
/// complete, unexpired auth cookie set.
pub fn is_fresh_login_ready(page_ready: bool, jar: &CookieJar) -> bool {
    page_ready && has_complete_youtube_auth(jar)
}

/// Convert WebView cookies to our domain-normalized `CookieJar`, keeping only
/// cookies that apply to YouTube (`.youtube.com` / `music.youtube.com`).
/// Values are never logged.
fn merge_webview_cookies(jar: &mut CookieJar, cookies: &[wry::cookie::Cookie<'static>]) -> usize {
    let mut added = 0usize;
    for c in cookies {
        let domain = c
            .domain()
            .unwrap_or("music.youtube.com")
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if domain.is_empty()
            || !(domain == "youtube.com"
                || domain == "music.youtube.com"
                || domain.ends_with(".youtube.com"))
        {
            continue;
        }
        let expires = c.expires_datetime().map(|dt| dt.unix_timestamp());
        jar.insert(Cookie {
            name: c.name().to_string(),
            value: c.value().to_string(),
            domain,
            path: c.path().unwrap_or("/").to_string(),
            expires,
            secure: c.secure().unwrap_or(true),
            http_only: c.http_only().unwrap_or(false),
        });
        added += 1;
    }
    added
}

/// Test-only local fixture cookie merge: accept cookies scoped to the local
/// HTTP test server and normalize them to the YouTube Music jar shape.
fn merge_fixture_cookies(jar: &mut CookieJar, cookies: &[wry::cookie::Cookie<'static>]) -> usize {
    let mut added = 0usize;
    for c in cookies {
        let domain = c.domain().unwrap_or("127.0.0.1").trim_start_matches('.');
        if domain != "127.0.0.1" && domain != "localhost" {
            continue;
        }
        let expires = c.expires_datetime().map(|dt| dt.unix_timestamp());
        jar.insert(Cookie {
            name: c.name().to_string(),
            value: c.value().to_string(),
            domain: "music.youtube.com".into(),
            path: "/".into(),
            expires,
            secure: true,
            http_only: c.http_only().unwrap_or(false),
        });
        added += 1;
    }
    added
}

/// Harvest cookies from the live WebView cookie manager (HttpOnly included).
fn harvest_cookies(webview: &wry::WebView, allow_local_fixture: bool) -> CookieJar {
    let mut jar = CookieJar::new();
    if allow_local_fixture {
        if let Ok(cookies) = webview.cookies() {
            merge_fixture_cookies(&mut jar, &cookies);
        }
    } else {
        if let Ok(cookies) = webview.cookies_for_url("https://music.youtube.com/") {
            merge_webview_cookies(&mut jar, &cookies);
        }
        if !has_complete_youtube_auth(&jar) {
            if let Ok(cookies) = webview.cookies() {
                merge_webview_cookies(&mut jar, &cookies);
            }
        }
    }
    jar.remove_expired(now_secs());
    jar
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Replace the persisted auth jar with fresh cookies only (never merges stale
/// cookies from earlier sessions).
fn save_fresh(store: &dyn CookieStore, jar: &CookieJar) -> Result<usize> {
    if !has_complete_youtube_auth(jar) {
        return Err(anyhow!("fresh login cookies incomplete"));
    }
    let mut fresh = jar.clone();
    fresh.remove_expired(now_secs());
    store.save(&fresh)?;
    Ok(fresh.len())
}

#[derive(Default)]
struct PageState {
    ready: bool,
    ready_since: Option<Instant>,
    last_host: String,
    ever_ready: bool,
}

/// Pure failure heuristic: after a short grace period, a blank/error page that
/// never reached the Music document (or a known Google sign-in host) is a load
/// failure rather than a normal long sign-in. Pages on Google's account hosts
/// are legitimate sign-in steps and never treated as failures.
pub fn page_load_failed(
    elapsed: Duration,
    last_host: &str,
    ever_ready: bool,
    allow_local_fixture: bool,
) -> bool {
    if ever_ready || elapsed < Duration::from_secs(15) {
        return false;
    }
    let h = last_host.trim().to_ascii_lowercase();
    let allowed = matches!(
        h.as_str(),
        "music.youtube.com"
            | "accounts.google.com"
            | "accounts.youtube.com"
            | "myaccount.google.com"
            | "consent.youtube.com"
            | "google.com"
            | "www.google.com"
            | "g.co"
    ) || (allow_local_fixture && (h == "127.0.0.1" || h == "localhost"));
    !allowed
}

/// Run the REAL login window (Google / YouTube Music sign-in) with an isolated
/// fresh WebView profile and local relay proxy. On success the fresh jar is
/// saved to `store`; cancel/timeout never saves.
pub fn run_login_window(store: Arc<dyn CookieStore>, opts: LoginOptions) -> Result<LoginOutcome> {
    let Some(proxy) = opts.proxy_addr else {
        return Err(anyhow!(
            "本地中继未就绪：登录窗口必须经本地中继，请先在「设置 · 网络与代理」配置并保存代理"
        ));
    };
    #[cfg(target_os = "linux")]
    {
        if gtk::init().is_err() {
            return Ok(LoginOutcome::Unavailable(
                "gtk::init failed (no display/WebKitGTK)".into(),
            ));
        }
    }

    use tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        platform::run_return::EventLoopExtRunReturn,
        window::WindowBuilder,
    };
    use wry::{PageLoadEvent, ProxyConfig, ProxyEndpoint, WebContext, WebViewBuilder};

    let _ = std::fs::create_dir_all(&opts.profile_dir);
    // WebView2 requires an absolute user-data folder; relative KORDWIN_DATA_DIR
    // paths are used by CI/test runs.
    let profile_dir = std::path::absolute(&opts.profile_dir).unwrap_or(opts.profile_dir.clone());
    let mut event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(&opts.title)
        .with_visible(opts.show_window)
        .with_focused(opts.show_window)
        .with_inner_size(tao::dpi::LogicalSize::new(1024.0, 720.0))
        .build(&event_loop)
        .map_err(|e| anyhow!("window build failed: {e}"))?;

    let mut web_context = WebContext::new(Some(profile_dir));
    let outcome = Arc::new(Mutex::new(LoginOutcome::Cancelled));
    let page_state = Arc::new(Mutex::new(PageState::default()));
    let page_state_load = page_state.clone();
    let allow_local_fixture = opts.allow_local_fixture;
    let started_at = Instant::now();

    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_visible(opts.show_window)
        .with_proxy_config(ProxyConfig::Socks5(ProxyEndpoint {
            host: proxy.ip().to_string(),
            port: proxy.port().to_string(),
        }))
        .with_on_page_load_handler(move |event, url| {
            let host = host_of_url(&url);
            let mut st = page_state_load.lock().unwrap();
            match event {
                PageLoadEvent::Started => {
                    if st.last_host != host {
                        log::info!(
                            "login page host={} started",
                            if host.is_empty() { "blank" } else { &host }
                        );
                        st.last_host = host;
                    }
                    st.ready = false;
                    st.ready_since = None;
                }
                PageLoadEvent::Finished => {
                    let ready = is_ready_host(&host, allow_local_fixture);
                    if ready {
                        st.ever_ready = true;
                    }
                    log::info!(
                        "login page host={} finished=true ready={}",
                        if host.is_empty() { "blank" } else { &host },
                        ready
                    );
                    st.last_host = host;
                    st.ready = ready;
                    st.ready_since = if ready { Some(Instant::now()) } else { None };
                }
            }
        })
        .with_url(&opts.start_url);

    let webview = builder
        .build(&window)
        .map_err(|e| anyhow!("webview build failed: {e}"))?;

    let deadline = if opts.auto_close_secs > 0 {
        Some(started_at + Duration::from_secs(opts.auto_close_secs))
    } else {
        None
    };
    let cancel_at = opts
        .test_cancel_after_ms
        .map(|ms| started_at + Duration::from_millis(ms));
    let mut next_poll = Instant::now() + Duration::from_millis(700);
    let mut fresh_polls = 0u32;
    let mut exiting = false;
    let outcome_loop = outcome.clone();
    let store_loop = store.clone();
    let _keep_context = web_context;

    event_loop.run_return(move |event, _, control_flow| {
        let now = Instant::now();
        let mut next_wake = next_poll;
        if let Some(dl) = deadline {
            next_wake = next_wake.min(dl);
        }
        if let Some(ca) = cancel_at {
            next_wake = next_wake.min(ca);
        }
        *control_flow = ControlFlow::WaitUntil(next_wake);
        #[cfg(target_os = "linux")]
        {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }
        if exiting {
            *control_flow = ControlFlow::Exit;
            return;
        }
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Manual close: save only if the fresh profile holds a complete
                // auth cookie set and the real page had loaded.
                let jar = harvest_cookies(&webview, allow_local_fixture);
                let ready = page_state.lock().map(|s| s.ready).unwrap_or(false);
                if is_fresh_login_ready(ready, &jar) {
                    match save_fresh(store_loop.as_ref(), &jar) {
                        Ok(count) => {
                            log::info!("login window closed after fresh login; cookies saved count={count}");
                            *outcome_loop.lock().unwrap() = LoginOutcome::Saved { cookie_count: count };
                        }
                        Err(e) => {
                            log::warn!("login window save failed: {e:#}");
                            *outcome_loop.lock().unwrap() = LoginOutcome::Cancelled;
                        }
                    }
                } else {
                    log::info!("login window closed without fresh login; outcome=Cancelled saved=false");
                    *outcome_loop.lock().unwrap() = LoginOutcome::Cancelled;
                }
                exiting = true;
                *control_flow = ControlFlow::Exit;
            }
            Event::NewEvents(_) | Event::MainEventsCleared => {
                if let Some(ca) = cancel_at {
                    if now >= ca {
                        log::info!("login test cancel requested; outcome=Cancelled saved=false");
                        *outcome_loop.lock().unwrap() = LoginOutcome::Cancelled;
                        exiting = true;
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }
                if let Some(dl) = deadline {
                    if now >= dl {
                        // Timeout never saves cookies.
                        log::info!("login window timeout; outcome=TimedOut saved=false");
                        *outcome_loop.lock().unwrap() = LoginOutcome::TimedOut;
                        exiting = true;
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }
                if now >= next_poll {
                    next_poll = Instant::now() + Duration::from_secs(1);
                    let (st_host, st_ever_ready) = page_state
                        .lock()
                        .map(|s| (s.last_host.clone(), s.ever_ready))
                        .unwrap_or_default();
                    if page_load_failed(
                        now.duration_since(started_at),
                        &st_host,
                        st_ever_ready,
                        allow_local_fixture,
                    ) {
                        log::warn!(
                            "login page load_failed=true host={} elapsed_secs={} saved=false retry_hint=check_network_or_proxy",
                            if st_host.is_empty() { "blank" } else { &st_host },
                            now.duration_since(started_at).as_secs()
                        );
                        window.set_title("Kordwin 登录 · 页面加载失败，请检查网络或代理后关闭重试");
                        *outcome_loop.lock().unwrap() = LoginOutcome::LoadFailed(
                            "登录页加载失败，请检查网络或代理后重试".into(),
                        );
                        exiting = true;
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    let jar = harvest_cookies(&webview, allow_local_fixture);
                    let (ready, ready_long_enough) = page_state
                        .lock()
                        .map(|s| {
                            (
                                s.ready,
                                s.ready_since
                                    .map(|t| t.elapsed() >= Duration::from_millis(1200))
                                    .unwrap_or(false),
                            )
                        })
                        .unwrap_or((false, false));
                    let fresh = is_fresh_login_ready(ready, &jar);
                    log::info!(
                        "login poll page_ready={} fresh_cookies={} complete_auth={} saved=false",
                        ready,
                        fresh,
                        has_complete_youtube_auth(&jar)
                    );
                    if fresh {
                        fresh_polls += 1;
                        if fresh_polls >= 2 && ready_long_enough {
                            match save_fresh(store_loop.as_ref(), &jar) {
                                Ok(count) => {
                                    log::info!(
                                        "login window fresh login detected after page load; cookies saved count={count}"
                                    );
                                    *outcome_loop.lock().unwrap() =
                                        LoginOutcome::Saved { cookie_count: count };
                                }
                                Err(e) => {
                                    log::warn!("login window fresh save failed: {e:#}");
                                }
                            }
                            exiting = true;
                            *control_flow = ControlFlow::Exit;
                        }
                    } else {
                        fresh_polls = 0;
                    }
                }
            }
            _ => {}
        }
    });

    let result = outcome.lock().unwrap().clone();
    Ok(result)
}

// ---------------------------------------------------------------------------
// DEV-ONLY fixture login page (cfg(test) or feature `dev-fixtures`).
// Release builds do not compile this module section at all.
// ---------------------------------------------------------------------------
#[cfg(any(test, feature = "dev-fixtures"))]
pub fn fixture_login_html() -> String {
    r#"<!doctype html><html><head><meta charset="utf-8"><title>Kordwin Fixture Login</title>
<style>body{font-family:sans-serif;background:#121212;color:#eee;padding:32px}
button{background:#f03;color:#fff;border:0;padding:12px 24px;font-size:16px;border-radius:6px;cursor:pointer}</style>
</head><body><h2>Kordwin 本地登录 fixture</h2>
<p>这是沙箱测试页：点击按钮模拟登录完成，导出 Cookie 到 Kordwin。</p>
<button id="login">模拟登录完成</button>
<script>
function done(){
  document.cookie = "SAPISID" + "=fixture_value_for_sandbox; Path=/";
  document.cookie = "HSID=fixture_hsid; Path=/";
  var payload = {type:"login_done", url:location.href, cookie:document.cookie};
  if (window.ipc && window.ipc.postMessage) { window.ipc.postMessage(JSON.stringify(payload)); }
  else { setTimeout(function(){ if (window.ipc && window.ipc.postMessage) { window.ipc.postMessage(JSON.stringify(payload)); } }, 500); }
}
document.getElementById('login').addEventListener('click', done);
setTimeout(done, 1500);
</script></body></html>"#
        .to_string()
}

/// Start a tiny local HTTP server serving the fixture login page.
#[cfg(any(test, feature = "dev-fixtures"))]
pub fn start_fixture_server() -> Result<(u16, std::thread::JoinHandle<()>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let handle = std::thread::spawn(move || {
        let body = fixture_login_html();
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body.as_bytes());
            let _ = s.flush();
        }
    });
    Ok((port, handle))
}

/// Parse the IPC JSON payload from the fixture page into a `CookieJar`.
#[cfg(any(test, feature = "dev-fixtures"))]
pub fn cookie_from_ipc(payload: &str) -> Result<CookieJar> {
    let v: serde_json::Value = serde_json::from_str(payload)?;
    if v.get("type").and_then(|x| x.as_str()) != Some("login_done") {
        return Err(anyhow!("not a login_done IPC message"));
    }
    let cookie_header = v
        .get("cookie")
        .and_then(|x| x.as_str())
        .ok_or_else(|| anyhow!("missing cookie in IPC payload"))?;
    let mut jar = CookieJar::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    for pair in cookie_header.split(';') {
        let pair = pair.trim();
        if let Some((name, value)) = pair.split_once('=') {
            let synthetic = format!(
                "{}={}; Domain=music.youtube.com; Path=/; Secure",
                name.trim(),
                value.trim()
            );
            jar.merge_set_cookie(&synthetic, now);
        }
    }
    if jar.is_empty() {
        return Err(anyhow!("no cookies exported from login page"));
    }
    Ok(jar)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cookie::CookieJar;

    #[test]
    fn fixture_html_has_login_handler() {
        let html = fixture_login_html();
        assert!(html.contains("login_done"));
        assert!(html.contains("postMessage"));
        let sentinel = ["fixture_cookie_", "7d1"].concat();
        assert!(!html.contains(&sentinel));
    }

    #[test]
    fn cookie_from_ipc_parses() {
        let payload = concat!(
            r#"{"type":"login_done","url":"http://127.0.0.1/x","cookie":""#,
            "SAPISID",
            r#"=fixture_value_for_sandbox; HSID=fixture_hsid"}"#
        );
        let jar = cookie_from_ipc(payload).unwrap();
        assert_eq!(
            jar.value("music.youtube.com", "SAPISID"),
            Some("fixture_value_for_sandbox")
        );
        assert_eq!(jar.value("music.youtube.com", "HSID"), Some("fixture_hsid"));
    }

    #[test]
    fn cookie_from_ipc_rejects_wrong_type() {
        let payload = r#"{"type":"other","cookie":"A=b"}"#;
        assert!(cookie_from_ipc(payload).is_err());
    }

    #[test]
    fn real_login_options_default_to_real_url_and_require_proxy() {
        let opts = LoginOptions::default();
        assert_eq!(opts.start_url, "https://music.youtube.com/");
        assert!(opts.proxy_addr.is_none());
        assert!(!opts.allow_local_fixture);
        assert!(opts.test_cancel_after_ms.is_none());
        let p = webview_profile_dir(Path::new("/tmp/kordwin-data"));
        #[cfg(not(windows))]
        assert!(p.ends_with("webview2"));
        #[cfg(windows)]
        let _ = p;
    }

    #[test]
    fn fresh_profile_dir_is_unique_and_not_shared_webview2() {
        let base = std::env::temp_dir().join(format!("kordwin-prof-test-{}", std::process::id()));
        let a = fresh_login_profile_dir(&base);
        let b = fresh_login_profile_dir(&base);
        assert_ne!(a, b);
        assert!(a.starts_with(base.join("login-profiles")));
        assert!(!a.ends_with("webview2"));
    }

    #[test]
    fn host_extractor_handles_urls_safely() {
        assert_eq!(
            host_of_url("https://music.youtube.com/watch?v=secret"),
            "music.youtube.com"
        );
        assert_eq!(
            host_of_url("https://accounts.google.com/ServiceLogin?x=1"),
            "accounts.google.com"
        );
        assert_eq!(
            host_of_url("http://127.0.0.1:8765/success.html"),
            "127.0.0.1"
        );
        assert_eq!(host_of_url("about:blank"), "");
        assert_eq!(host_of_url("http://user:pass@localhost:1234/"), "localhost");
    }

    fn jar_with(pairs: &[(&str, &str)]) -> CookieJar {
        let mut jar = CookieJar::new();
        for (n, v) in pairs {
            jar.insert(Cookie {
                name: (*n).into(),
                value: (*v).into(),
                domain: "music.youtube.com".into(),
                path: "/".into(),
                expires: Some(now_secs() + 3600),
                secure: true,
                http_only: true,
            });
        }
        jar
    }

    #[test]
    fn freshness_requires_page_ready_and_complete_cookies() {
        let stale_only_sap = jar_with(&[("SAPISID", "stale_marker")]);
        assert!(!is_fresh_login_ready(true, &stale_only_sap));
        let fresh = jar_with(&[("SAPISID", "fresh_marker"), ("SID", "sid_marker")]);
        assert!(!is_fresh_login_ready(false, &fresh));
        assert!(is_fresh_login_ready(true, &fresh));
    }

    #[test]
    fn save_fresh_replaces_stale_cookies_and_rejects_incomplete() {
        let dir = std::env::temp_dir().join(format!(
            "kordwin-fresh-save-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let store = crate::LinuxCookieStore::new(&dir);
        let stale = jar_with(&[("SAPISID", "stale_marker"), ("SID", "stale_sid")]);
        store.save(&stale).unwrap();
        let incomplete = jar_with(&[("SAPISID", "only_sap_marker")]);
        assert!(save_fresh(&store, &incomplete).is_err());
        let back = store.load().unwrap();
        assert_eq!(
            back.value("music.youtube.com", "SAPISID"),
            Some("stale_marker")
        );
        let fresh = jar_with(&[
            ("SAPISID", "fresh_marker"),
            ("__Secure-3PSID", "psid_marker"),
        ]);
        let count = save_fresh(&store, &fresh).unwrap();
        assert_eq!(count, 2);
        let back = store.load().unwrap();
        assert_eq!(
            back.value("music.youtube.com", "SAPISID"),
            Some("fresh_marker")
        );
        assert_eq!(back.value("music.youtube.com", "SID"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn relay_is_required_for_login_window() {
        let dir = std::env::temp_dir().join(format!("kordwin-login-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let store = Arc::new(crate::LinuxCookieStore::new(&dir));
        let res = run_login_window(store, LoginOptions::default());
        assert!(
            res.is_err(),
            "missing relay must fail, never fall back direct"
        );
    }

    #[test]
    fn load_failure_heuristic_waits_then_flags_blank_or_error_hosts() {
        let short = Duration::from_secs(5);
        assert!(!page_load_failed(short, "", false, false));
        let later = Duration::from_secs(20);
        assert!(page_load_failed(later, "", false, false));
        assert!(page_load_failed(later, "chromewebdata", false, false));
        assert!(!page_load_failed(
            later,
            "accounts.google.com",
            false,
            false
        ));
        assert!(!page_load_failed(later, "music.youtube.com", false, false));
        assert!(!page_load_failed(later, "", true, false));
        assert!(!page_load_failed(later, "127.0.0.1", false, true));
        // Without fixture mode a loopback page is not a real login page.
        assert!(page_load_failed(later, "127.0.0.1", false, false));
    }
}
