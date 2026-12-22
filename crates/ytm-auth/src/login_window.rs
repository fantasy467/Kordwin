//! `wry`-backed login window (feature `login-window`).
//!
//! Production path: opens the REAL YouTube Music / Google sign-in page in a
//! visible WebView2 (Windows) / WebKitGTK (Linux dev) window with a persistent
//! shared profile (`%LOCALAPPDATA%\Kordwin\webview2` on Windows) and a local
//! SOCKS5 relay proxy. When sign-in produces a `SAPISID` cookie, the WebView's
//! cookie manager is read (including HttpOnly cookies), YouTube-domain cookies
//! are merged into the platform `CookieStore`, and the window closes.
//!
//! The old local fixture login page is DEV-ONLY (`cfg(test)` or the
//! `dev-fixtures` cargo feature) and is physically absent from release builds.

use crate::cookie::{Cookie, CookieJar};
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
    /// A cookie jar with a usable SAPISID was exported and saved.
    Saved { cookie_count: usize },
    /// User closed the window without completing login.
    Cancelled,
    /// WebKitGTK / WebView2 could not start (sandbox BLOCKED case).
    Unavailable(String),
}

/// Shared persistent WebView2 profile directory.
/// Windows: `%LOCALAPPDATA%\Kordwin\webview2` (fixed per product decision);
/// non-Windows: `<data_dir>/webview2`.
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

/// Options for `run_login_window`.
pub struct LoginOptions {
    pub title: String,
    /// Real entry URL (defaults to `https://music.youtube.com/`).
    pub start_url: String,
    /// Persistent WebView profile directory shared with the playback bridge.
    pub profile_dir: PathBuf,
    /// Local loopback relay address; required (no direct egress fallback).
    pub proxy_addr: Option<SocketAddr>,
    /// Auto-close safety timeout in seconds (0 = no timeout).
    pub auto_close_secs: u64,
    pub show_window: bool,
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
        }
    }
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

/// Harvest cookies from the live WebView cookie manager (HttpOnly included).
fn harvest_cookies(webview: &wry::WebView) -> CookieJar {
    let mut jar = CookieJar::new();
    if let Ok(cookies) = webview.cookies_for_url("https://music.youtube.com/") {
        merge_webview_cookies(&mut jar, &cookies);
    }
    if jar.value("music.youtube.com", "SAPISID").is_none() {
        if let Ok(cookies) = webview.cookies() {
            merge_webview_cookies(&mut jar, &cookies);
        }
    }
    jar
}

fn save_merged(store: &dyn CookieStore, jar: &CookieJar) -> Result<usize> {
    if jar.value("music.youtube.com", "SAPISID").is_none() {
        return Err(anyhow!("SAPISID not present yet"));
    }
    // Merge into the existing jar so unrelated non-YouTube entries survive.
    let mut merged = store.load().unwrap_or_default();
    for c in jar.all() {
        merged.insert(c);
    }
    store.save(&merged)?;
    Ok(merged.len())
}

/// Run the REAL login window (Google / YouTube Music sign-in) with a persistent
/// WebView profile and local relay proxy. On success the exported jar is saved
/// to `store`.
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
    use wry::{ProxyConfig, ProxyEndpoint, WebContext, WebViewBuilder};

    let _ = std::fs::create_dir_all(&opts.profile_dir);
    let mut event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(&opts.title)
        .with_visible(opts.show_window)
        .with_focused(opts.show_window)
        .with_inner_size(tao::dpi::LogicalSize::new(1024.0, 720.0))
        .build(&event_loop)
        .map_err(|e| anyhow!("window build failed: {e}"))?;

    let mut web_context = WebContext::new(Some(opts.profile_dir.clone()));
    let outcome = Arc::new(Mutex::new(LoginOutcome::Cancelled));

    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_visible(opts.show_window)
        .with_proxy_config(ProxyConfig::Socks5(ProxyEndpoint {
            host: proxy.ip().to_string(),
            port: proxy.port().to_string(),
        }))
        .with_url(&opts.start_url);

    let webview = builder
        .build(&window)
        .map_err(|e| anyhow!("webview build failed: {e}"))?;

    let deadline = if opts.auto_close_secs > 0 {
        Some(Instant::now() + Duration::from_secs(opts.auto_close_secs))
    } else {
        None
    };
    let mut next_poll = Instant::now() + Duration::from_secs(1);
    let mut sapisid_polls = 0u32;
    let outcome_loop = outcome.clone();
    let store_loop = store.clone();
    let _keep_context = web_context;

    event_loop.run_return(move |event, _, control_flow| {
        let next_wake = match deadline {
            Some(dl) => dl.min(next_poll),
            None => next_poll,
        };
        *control_flow = ControlFlow::WaitUntil(next_wake);
        #[cfg(target_os = "linux")]
        {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let jar = harvest_cookies(&webview);
                if let Ok(count) = save_merged(store_loop.as_ref(), &jar) {
                    *outcome_loop.lock().unwrap() = LoginOutcome::Saved {
                        cookie_count: count,
                    };
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::NewEvents(_) | Event::MainEventsCleared => {
                if let Some(dl) = deadline {
                    if Instant::now() >= dl {
                        let jar = harvest_cookies(&webview);
                        if let Ok(count) = save_merged(store_loop.as_ref(), &jar) {
                            *outcome_loop.lock().unwrap() = LoginOutcome::Saved {
                                cookie_count: count,
                            };
                        }
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }
                if Instant::now() >= next_poll {
                    next_poll = Instant::now() + Duration::from_secs(1);
                    let jar = harvest_cookies(&webview);
                    if jar.value("music.youtube.com", "SAPISID").is_some() {
                        sapisid_polls += 1;
                        if sapisid_polls >= 2 {
                            match save_merged(store_loop.as_ref(), &jar) {
                                Ok(count) => {
                                    log::info!(
                                        "login window: SAPISID detected, cookies saved count={count}"
                                    );
                                    *outcome_loop.lock().unwrap() =
                                        LoginOutcome::Saved { cookie_count: count };
                                }
                                Err(e) => log::warn!("login window: cookie save failed: {e:#}"),
                            }
                            *control_flow = ControlFlow::Exit;
                        }
                    } else {
                        sapisid_polls = 0;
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
        let p = webview_profile_dir(Path::new("/tmp/kordwin-data"));
        #[cfg(not(windows))]
        assert!(p.ends_with("webview2"));
        #[cfg(windows)]
        let _ = p;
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
}
