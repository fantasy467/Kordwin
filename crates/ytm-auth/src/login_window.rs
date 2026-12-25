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
    /// The helper shows an in-window error page (retry/close) instead of
    /// silently disappearing; never saves cookies unless a retry succeeds.
    LoadFailed(String),
    /// The parent Kordwin process disappeared while the login window was open.
    ParentGone,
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
    /// Safe enum label shown on the in-window error page (`direct`/`system`/`manual`).
    pub proxy_mode_label: String,
    /// Parent process to watch; if it disappears the helper exits and cleans up.
    pub parent_pid: Option<u32>,
    /// Grace period before a blank/error navigation counts as a load failure.
    pub failure_grace: Duration,
    /// Automatic reload attempts before showing the visible error page.
    pub auto_retries: u32,
    /// Test-only: invoke the same retry action after the error page is shown.
    pub test_retry_after_error_ms: Option<u64>,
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
            proxy_mode_label: "direct".to_string(),
            parent_pid: None,
            failure_grace: Duration::from_secs(10),
            auto_retries: 1,
            test_retry_after_error_ms: None,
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
#[cfg(not(windows))]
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
#[cfg(not(windows))]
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
/// Cookie snapshot delivered asynchronously from WebView2's CookieManager.
/// Avoids wry's synchronous `WebView::cookies()` (which nests a message pump
/// inside the tao callback and can deadlock the login window event loop).
#[cfg(windows)]
#[derive(Clone)]
struct WinCookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    expires: Option<i64>,
    secure: bool,
    http_only: bool,
}

#[cfg(windows)]
fn take_pwstr(ptr: windows::core::PWSTR) -> String {
    unsafe { ptr.to_string().unwrap_or_default() }
}

#[cfg(windows)]
fn request_win_cookies(
    webview: &wry::WebView,
    url: Option<&str>,
    tx: std::sync::mpsc::Sender<Result<Vec<WinCookie>, String>>,
) -> Result<()> {
    use webview2_com::GetCookiesCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Cookie, ICoreWebView2_2};
    use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
    use wry::WebViewExtWindows;

    let wv = webview
        .webview()
        .cast::<ICoreWebView2_2>()
        .map_err(|e| anyhow!("ICoreWebView2_2: {e}"))?;
    let manager = unsafe { wv.CookieManager() }.map_err(|e| anyhow!("CookieManager: {e}"))?;
    let handler = GetCookiesCompletedHandler::create(Box::new(move |error_code, cookies| {
        let result = (move || -> std::result::Result<Vec<WinCookie>, webview2_com::Error> {
            error_code?;
            let mut out = Vec::new();
            if let Some(cookies) = cookies {
                let mut count = 0u32;
                unsafe { cookies.Count(&mut count) }?;
                for idx in 0..count {
                    let c: ICoreWebView2Cookie = unsafe { cookies.GetValueAtIndex(idx) }?;
                    let (name, value, domain, path, http_only, secure, session, exp) = unsafe {
                        let mut name = PWSTR::null();
                        c.Name(&mut name)?;
                        let mut value = PWSTR::null();
                        c.Value(&mut value)?;
                        let mut domain = PWSTR::null();
                        c.Domain(&mut domain)?;
                        let mut path = PWSTR::null();
                        c.Path(&mut path)?;
                        let mut http_only = windows::core::BOOL(0);
                        c.IsHttpOnly(&mut http_only)?;
                        let mut secure = windows::core::BOOL(0);
                        c.IsSecure(&mut secure)?;
                        let mut session = windows::core::BOOL(0);
                        c.IsSession(&mut session)?;
                        let mut exp = 0.0f64;
                        c.Expires(&mut exp)?;
                        (name, value, domain, path, http_only, secure, session, exp)
                    };
                    let expires = if session.as_bool() || exp == -1.0 {
                        None
                    } else if exp >= 0.0 {
                        Some(exp as i64)
                    } else {
                        None
                    };
                    out.push(WinCookie {
                        name: take_pwstr(name),
                        value: take_pwstr(value),
                        domain: take_pwstr(domain),
                        path: take_pwstr(path),
                        expires,
                        secure: secure.as_bool(),
                        http_only: http_only.as_bool(),
                    });
                }
            }
            Ok(out)
        })();
        let _ = tx.send(result.map_err(|e| e.to_string()));
        Ok(())
    }));
    let uri = url.map(HSTRING::from);
    let ptr = uri
        .as_ref()
        .map(|s| PCWSTR::from_raw(s.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe { manager.GetCookies(ptr, &handler) }.map_err(|e| anyhow!("GetCookies: {e}"))?;
    Ok(())
}

#[cfg(windows)]
fn merge_win_cookies(
    jar: &mut CookieJar,
    cookies: &[WinCookie],
    allow_local_fixture: bool,
) -> usize {
    let mut added = 0usize;
    for c in cookies {
        if allow_local_fixture {
            let domain = c.domain.trim_start_matches('.');
            if domain != "127.0.0.1" && domain != "localhost" {
                continue;
            }
            jar.insert(Cookie {
                name: c.name.clone(),
                value: c.value.clone(),
                domain: "music.youtube.com".into(),
                path: "/".into(),
                expires: c.expires,
                secure: c.secure,
                http_only: c.http_only,
            });
            added += 1;
        } else {
            let domain = c.domain.trim_start_matches('.').to_ascii_lowercase();
            if domain.is_empty()
                || !(domain == "youtube.com"
                    || domain == "music.youtube.com"
                    || domain.ends_with(".youtube.com"))
            {
                continue;
            }
            jar.insert(Cookie {
                name: c.name.clone(),
                value: c.value.clone(),
                domain,
                path: if c.path.is_empty() {
                    "/".into()
                } else {
                    c.path.clone()
                },
                expires: c.expires,
                secure: c.secure,
                http_only: c.http_only,
            });
            added += 1;
        }
    }
    added
}

#[cfg(not(windows))]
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
    page_load_failed_with_grace(
        elapsed,
        last_host,
        ever_ready,
        allow_local_fixture,
        Duration::from_secs(15),
    )
}

pub fn page_load_failed_with_grace(
    elapsed: Duration,
    last_host: &str,
    ever_ready: bool,
    allow_local_fixture: bool,
    grace: Duration,
) -> bool {
    if ever_ready || elapsed < grace {
        return false;
    }
    let h = last_host.trim().to_ascii_lowercase();
    let allowed = h == "google.com"
        || h.ends_with(".google.com")
        || h == "youtube.com"
        || h.ends_with(".youtube.com")
        || h == "g.co"
        || (allow_local_fixture && (h == "127.0.0.1" || h == "localhost"));
    !allowed
}

/// Visible in-window error page. Never includes proxy address/credentials or
/// personal paths; only the safe proxy mode enum and retry/close actions.
pub fn error_page_html(proxy_mode: &str, detail: &str) -> String {
    let safe_mode: String = proxy_mode
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(24)
        .collect();
    let safe_detail: String = detail
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    r#"<!doctype html><html><head><meta charset="utf-8"><title>Kordwin 登录 · 页面加载失败</title>
<style>
body{font-family:"Microsoft YaHei UI","Segoe UI",sans-serif;background:#111214;color:#f2f3f5;margin:0;padding:48px;}
.card{max-width:760px;margin:40px auto;background:#1b1d21;border:1px solid #33363c;border-radius:18px;padding:32px;}
h1{font-size:26px;margin:0 0 14px;}
p{font-size:15px;line-height:1.7;color:#c9cdd4;margin:8px 0;}
.mode{display:inline-block;margin-top:10px;padding:4px 10px;border-radius:10px;background:#2a2d33;color:#ff9a9a;font-size:13px;}
.actions{display:flex;gap:12px;margin-top:26px;}
button{font-size:15px;padding:11px 22px;border-radius:22px;border:0;cursor:pointer;}
#retry{background:#ff5c5c;color:#fff;} #close{background:#2a2d33;color:#e6e8eb;}
.hint{font-size:12px;color:#8b9099;margin-top:18px;}
</style></head><body><div class="card">
<h1>登录页加载失败</h1>
<p>页面加载失败，请检查设置→网络与代理是否可用。</p>
<p>__DETAIL__</p>
<p class="mode">代理模式：__MODE__（不显示地址与凭据）</p>
<div class="actions">
<button id="retry" onclick="doRetry()">重试</button>
<button id="close" onclick="doClose()">关闭</button>
</div>
<p class="hint">按 F5 也可以重试；关闭后可在主窗口重新打开登录。</p>
</div>
<script>
function doRetry(){ try{ if(window.ipc && window.ipc.postMessage){ window.ipc.postMessage('retry'); return; } }catch(e){} location.href='https://music.youtube.com/'; }
function doClose(){ try{ if(window.ipc && window.ipc.postMessage){ window.ipc.postMessage('close'); return; } }catch(e){} window.close(); }
document.addEventListener('keydown', function(e){ if(e.key==='F5'){ e.preventDefault(); doRetry(); } }, true);
</script></body></html>"#
    .to_string()
    .replace("__DETAIL__", &safe_detail)
    .replace("__MODE__", &safe_mode)
}

/// Initialization script injected into every login page: F5 triggers the same
/// retry IPC action, and `target=_blank`/`window.open` links navigate in this
/// same login window (Google sign-in popups otherwise have no visible effect).
pub fn login_init_script() -> &'static str {
    r#"(function(){
try {
  window.open = function(u){ if (u) { window.location.href = String(u); } return window; };
  document.addEventListener('keydown', function(e){
    if (e.key === 'F5') { e.preventDefault(); try { window.ipc && window.ipc.postMessage('retry'); } catch(_){} }
  }, true);
  document.addEventListener('click', function(e){
    var a = e.target && e.target.closest ? e.target.closest('a[target="_blank"]') : null;
    if (a && a.href) { e.preventDefault(); window.location.href = a.href; }
  }, true);
  function reportPage(){
    try {
      var b = (document.body && document.body.innerText) ? document.body.innerText.slice(0, 500) : '';
      window.ipc && window.ipc.postMessage('page|' + b + ' | ' + (document.title || ''));
    } catch (_) {}
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', function(){ setTimeout(reportPage, 120); }, true);
  } else { setTimeout(reportPage, 120); }
  window.addEventListener('load', function(){ setTimeout(reportPage, 250); });
} catch (_) {}
})();"#
}

/// Check whether the parent process is still alive (used as a fallback when
/// Windows Job Objects are unavailable, and for direct helper tests).
#[cfg(windows)]
pub fn parent_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    if pid == 0 {
        return true;
    }
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let rc = WaitForSingleObject(h, 0);
        CloseHandle(h);
        rc == WAIT_TIMEOUT
    }
}

#[cfg(not(windows))]
pub fn parent_alive(pid: u32) -> bool {
    if pid == 0 {
        return true;
    }
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(windows)]
fn terminate_pid_tree(pid: u32) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

/// Clean leftover login profiles and a stale helper PID file from a previous
/// app/helper generation. Called on normal app startup and before spawning a
/// new helper. The lock file itself is left for the OS/fs2 lock to manage.
pub fn cleanup_orphan_login_state(data_dir: &Path) -> bool {
    let mut cleaned = false;
    let pid_file = data_dir.join("login-helper.pid");
    if let Ok(raw) = std::fs::read_to_string(&pid_file) {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            if pid != std::process::id() {
                #[cfg(windows)]
                {
                    if parent_alive(pid) {
                        terminate_pid_tree(pid);
                        log::info!("stale login helper terminated=true");
                    }
                }
                let _ = std::fs::remove_file(&pid_file);
                cleaned = true;
            }
        }
    }
    let profiles = data_dir.join("login-profiles");
    if profiles.exists() {
        for _ in 0..8 {
            let _ = std::fs::remove_dir_all(&profiles);
            if !profiles.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if profiles.exists() {
            if let Ok(rd) = std::fs::read_dir(&profiles) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        cleaned = true;
    }
    cleaned
}

/// Detect Chromium/WebView2 error pages (which may still report the target URL
/// on NavigationCompleted). Uses ASCII markers plus common Chinese error text.
pub fn probe_error_from_text(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    low.contains("err_")
        || low.contains("http error")
        || low.contains("this page isn")
        || text.contains("网页无法访问")
        || text.contains("无法访问此网站")
        || text.contains("连接已中断")
        || text.contains("页面加载失败")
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
    let start_url = opts.start_url.clone();
    let proxy_mode_label = opts.proxy_mode_label.clone();
    let parent_pid = opts.parent_pid;
    let failure_grace = opts.failure_grace.max(Duration::from_millis(400));
    let auto_retries_limit = opts.auto_retries;
    let test_retry_after_error_ms = opts.test_retry_after_error_ms;
    let (ipc_tx, ipc_rx) = std::sync::mpsc::channel::<String>();
    let mut probe_error = false;
    let mut page_confirmed = false;
    let started_at = Instant::now();
    let mut nav_started_at = started_at;
    let proxy_host = proxy.ip().to_string();
    let proxy_port = proxy.port().to_string();

    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_visible(opts.show_window)
        .with_proxy_config(ProxyConfig::Socks5(ProxyEndpoint {
            host: proxy_host.clone(),
            port: proxy_port.clone(),
        }))
        .with_initialization_script(login_init_script())
        .with_ipc_handler(move |msg| {
            let _ = ipc_tx.send(msg.body().clone());
        })
        .with_new_window_req_handler(|_url, _features| wry::NewWindowResponse::Deny)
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
        .with_url(&start_url);

    // Force every login page request (including loopback fixtures) through the
    // explicit local SOCKS5 relay. Direct browser args keep the previous wry
    // defaults while overriding any OS/system proxy settings.
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_additional_browser_args(format!(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
             --proxy-server=socks5://{proxy_host}:{proxy_port} \
             --proxy-bypass-list=<-loopback>"
        ))
    };

    // Skip wry's synchronous controller.MoveFocus during build: when the
    // previous helper window is still tearing down, that COM call can stall
    // the builder after navigation and prevent the event loop from starting.
    // Clicking the page focuses WebView2 naturally.
    let builder = builder.with_focused(false);
    log::info!("login window webview_build_start=true");
    let webview = builder
        .build(&window)
        .map_err(|e| anyhow!("webview build failed: {e}"))?;
    log::info!("login window webview_build_done=true");

    let deadline = if opts.auto_close_secs > 0 {
        Some(started_at + Duration::from_secs(opts.auto_close_secs))
    } else {
        None
    };
    let cancel_at = opts
        .test_cancel_after_ms
        .map(|ms| started_at + Duration::from_millis(ms));
    let mut next_poll = Instant::now() + Duration::from_millis(600);
    let mut next_housekeeping = Instant::now() + Duration::from_millis(150);
    let mut fresh_polls = 0u32;
    let mut exiting = false;
    let mut error_shown = false;
    let mut error_retry_at: Option<Instant> = None;
    let mut auto_retries_left = auto_retries_limit;
    let mut event_loop_seen = false;
    let outcome_loop = outcome.clone();
    let store_loop = store.clone();
    let _keep_context = web_context;
    #[cfg(windows)]
    let (cookie_tx, cookie_rx) = std::sync::mpsc::channel::<Result<Vec<WinCookie>, String>>();
    #[cfg(windows)]
    let mut cookie_pending = false;
    #[cfg(windows)]
    let mut cookie_last_request: Option<Instant> = None;
    #[cfg(windows)]
    let mut cached_jar = CookieJar::new();

    event_loop.run_return(move |event, _, control_flow| {
        if !event_loop_seen {
            event_loop_seen = true;
            log::info!("login window event_loop_started=true");
        }
        let now = Instant::now();
        let mut next_wake = next_poll.min(next_housekeeping);
        if let Some(dl) = deadline {
            next_wake = next_wake.min(dl);
        }
        if let Some(ca) = cancel_at {
            next_wake = next_wake.min(ca);
        }
        if let Some(ra) = error_retry_at {
            next_wake = next_wake.min(ra);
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
                // Never call WebView COM/cookie APIs inside the close handler:
                // synchronous harvest here deadlocked the event loop and made
                // X/Alt+F4 appear unresponsive. Saving only happens in the
                // periodic poll path; closing immediately reports cancel/error.
                log::info!(
                    "login window close_requested immediate=true harvest=false error_page={} saved=false",
                    error_shown
                );
                *outcome_loop.lock().unwrap() = if error_shown {
                    LoginOutcome::LoadFailed(
                        "登录页加载失败，请检查设置→网络与代理是否可用".into(),
                    )
                } else {
                    LoginOutcome::Cancelled
                };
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
                #[cfg(windows)]
                while let Ok(res) = cookie_rx.try_recv() {
                    cookie_pending = false;
                    match res {
                        Ok(list) => {
                            let mut jar = CookieJar::new();
                            merge_win_cookies(&mut jar, &list, allow_local_fixture);
                            jar.remove_expired(now_secs());
                            cached_jar = jar;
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
                            let page_ok = page_confirmed && !probe_error;
                            let fresh = is_fresh_login_ready(ready && page_ok, &cached_jar);
                            log::info!(
                                "login poll page_ready={} fresh_cookies={} complete_auth={} saved=false",
                                ready,
                                fresh,
                                has_complete_youtube_auth(&cached_jar)
                            );
                            if fresh {
                                fresh_polls += 1;
                                if fresh_polls >= 2 && ready_long_enough {
                                    match save_fresh(store_loop.as_ref(), &cached_jar) {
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
                                    return;
                                }
                            } else {
                                fresh_polls = 0;
                            }
                        }
                        Err(e) => log::debug!("login cookies request failed: {e}"),
                    }
                }
                let mut request_retry = false;
                while let Ok(msg) = ipc_rx.try_recv() {
                    let trimmed = msg.trim();
                    if let Some(page_text) = trimmed.strip_prefix("page|") {
                        let was_error = probe_error_from_text(page_text);
                        page_confirmed = true;
                        probe_error = was_error;
                        log::info!(
                            "login page probe confirmed=true error={was_error} saved=false"
                        );
                        continue;
                    }
                    match trimmed {
                        "retry" => {
                            request_retry = true;
                            log::info!("login error_page retry_requested=true source=ipc");
                        }
                        "close" => {
                            log::info!("login error_page close_requested=true");
                            *outcome_loop.lock().unwrap() = LoginOutcome::LoadFailed(
                                "登录页加载失败，请检查设置→网络与代理是否可用".into(),
                            );
                            exiting = true;
                            *control_flow = ControlFlow::Exit;
                            return;
                        }
                        other => {
                            log::debug!("login ipc message ignored len={}", other.len());
                        }
                    }
                }
                if error_shown {
                    if let Some(ra) = error_retry_at {
                        if now >= ra {
                            request_retry = true;
                            error_retry_at = None;
                            log::info!("login error_page retry_requested=true source=test_auto");
                        }
                    }
                }
                if request_retry {
                    log::info!(
                        "login retry action=reload host={} was_error_page={} saved=false",
                        host_of_url(&start_url),
                        error_shown
                    );
                    if let Ok(mut st) = page_state.lock() {
                        *st = PageState::default();
                    }
                    nav_started_at = Instant::now();
                    error_shown = false;
                    error_retry_at = None;
                    fresh_polls = 0;
                    auto_retries_left = auto_retries_limit;
                    probe_error = false;
                    page_confirmed = false;
                    let _ = webview.load_url(&start_url);
                    next_poll = Instant::now() + Duration::from_millis(500);
                    next_housekeeping = Instant::now() + Duration::from_millis(150);
                    window.set_title(&opts.title);
                    return;
                }
                if now >= next_housekeeping {
                    next_housekeeping = Instant::now() + Duration::from_millis(250);
                    if let Some(pid) = parent_pid {
                        if !parent_alive(pid) {
                            log::warn!("login helper parent_gone=true saved=false");
                            *outcome_loop.lock().unwrap() = LoginOutcome::ParentGone;
                            exiting = true;
                            *control_flow = ControlFlow::Exit;
                            return;
                        }
                    }
                }
                if now >= next_poll {
                    next_poll = Instant::now() + Duration::from_secs(1);
                    if !error_shown {
                        let (st_host, st_ever_ready) = page_state
                            .lock()
                            .map(|s| (s.last_host.clone(), s.ever_ready))
                            .unwrap_or_default();
                        let elapsed_nav = now.duration_since(nav_started_at);
                        let host_failed = page_load_failed_with_grace(
                            elapsed_nav,
                            &st_host,
                            st_ever_ready,
                            allow_local_fixture,
                            failure_grace,
                        );
                        // A completed navigation can still be a Chromium error
                        // page carrying the target host (e.g. proxy HTTP 502).
                        // Require the page to prove it rendered via the init
                        // script IPC report, and fail on error markers or a
                        // missing report after the grace period.
                        let probe_failed = st_ever_ready
                            && probe_error
                            && elapsed_nav >= failure_grace;
                        let unconfirmed = st_ever_ready
                            && !page_confirmed
                            && elapsed_nav >= failure_grace;
                        let failed = host_failed || probe_failed || unconfirmed;
                        if failed {
                            let host_shown = if st_host.is_empty() {
                                "blank"
                            } else {
                                &st_host
                            };
                            if auto_retries_left > 0 {
                                auto_retries_left -= 1;
                                log::warn!(
                                    "login page load failure auto_retry=true left={} host={} elapsed_secs={} saved=false",
                                    auto_retries_left,
                                    host_shown,
                                    now.duration_since(nav_started_at).as_secs()
                                );
                                if let Ok(mut st) = page_state.lock() {
                                    *st = PageState::default();
                                }
                                nav_started_at = Instant::now();
                                probe_error = false;
                                page_confirmed = false;
                                let _ = webview.load_url(&start_url);
                            } else {
                                let detail = format!(
                                    "未能加载 {}（可能是代理不可用、DNS 失败或网络变化）。",
                                    host_of_url(&start_url)
                                );
                                let html = error_page_html(&proxy_mode_label, &detail);
                                log::warn!(
                                    "login error_page shown=true host={} elapsed_secs={} proxy_mode={} auto_retries=0 saved=false retry_hint=click_retry_or_f5",
                                    host_shown,
                                    now.duration_since(nav_started_at).as_secs(),
                                    proxy_mode_label
                                );
                                let _ = webview.load_html(&html);
                                error_shown = true;
                                window.set_title("Kordwin 登录 · 页面加载失败，检查网络或代理后点重试");
                                error_retry_at = test_retry_after_error_ms
                                    .map(|ms| Instant::now() + Duration::from_millis(ms));
                                next_poll = Instant::now() + Duration::from_millis(700);
                            }
                        } else {
                            #[cfg(windows)]
                            {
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
                                let page_ok = page_confirmed && !probe_error;
                                let can_request = page_ok
                                    && ready
                                    && !cookie_pending
                                    && cookie_last_request
                                        .map(|t| now.duration_since(t) >= Duration::from_millis(500))
                                        .unwrap_or(true);
                                if can_request {
                                    cookie_pending = true;
                                    cookie_last_request = Some(now);
                                    let target = if allow_local_fixture {
                                        None
                                    } else {
                                        Some("https://music.youtube.com/")
                                    };
                                    if let Err(e) = request_win_cookies(&webview, target, cookie_tx.clone()) {
                                        cookie_pending = false;
                                        log::debug!("login cookies request start failed: {e:#}");
                                    }
                                }
                                let fresh_cached = is_fresh_login_ready(page_ok && ready, &cached_jar);
                                log::info!(
                                    "login poll page_ready={} fresh_cookies={} complete_auth={} requested={} saved=false",
                                    ready,
                                    fresh_cached,
                                    has_complete_youtube_auth(&cached_jar),
                                    can_request || cookie_pending
                                );
                                let _ = ready_long_enough;
                            }
                            #[cfg(not(windows))]
                            {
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
                                let page_ok = page_confirmed && !probe_error;
                                let fresh = is_fresh_login_ready(ready && page_ok, &jar);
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

    #[test]
    fn grace_override_controls_failure_detection_without_shortening_default() {
        assert!(!page_load_failed_with_grace(
            Duration::from_secs(1),
            "",
            false,
            false,
            Duration::from_secs(2)
        ));
        assert!(page_load_failed_with_grace(
            Duration::from_secs(3),
            "",
            false,
            false,
            Duration::from_secs(2)
        ));
        assert!(!page_load_failed(Duration::from_secs(5), "", false, false));
    }

    #[test]
    fn probe_detects_chromium_error_markers_but_not_normal_pages() {
        assert!(probe_error_from_text(
            "ERR_TUNNEL_CONNECTION_FAILED | 127.0.0.1"
        ));
        assert!(probe_error_from_text("网页无法访问 | 127.0.0.1"));
        assert!(probe_error_from_text("HTTP ERROR 502 | kordwin"));
        assert!(!probe_error_from_text("YouTube Music | Listen Now"));
        assert!(!probe_error_from_text("fixture | Kordwin Login Fixture"));
    }

    #[test]
    fn error_page_is_visible_safe_and_has_retry_close() {
        let html = error_page_html("manual", "加载失败 <script>alert(1)</script>");
        assert!(html.contains("登录页加载失败"));
        assert!(html.contains("请检查设置→网络与代理是否可用"));
        assert!(html.contains("代理模式：manual"));
        assert!(html.contains("id=\"retry\""));
        assert!(html.contains("id=\"close\""));
        assert!(html.contains("postMessage('retry')"));
        assert!(html.contains("F5"));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("http://127.0.0.1"));
    }

    #[test]
    fn init_script_handles_popup_links_and_f5() {
        let js = login_init_script();
        assert!(js.contains("a[target=\"_blank\"]"));
        assert!(js.contains("window.open"));
        assert!(js.contains("F5"));
        assert!(js.contains("postMessage('retry')"));
        assert!(js.contains("page|"));
        assert!(js.contains("DOMContentLoaded"));
    }

    #[test]
    fn orphan_cleanup_removes_stale_profile_and_pid_file() {
        let dir = std::env::temp_dir().join(format!(
            "kordwin-orphan-clean-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let profile = dir.join("login-profiles").join("profile-old");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join("stale"), b"x").unwrap();
        std::fs::write(dir.join("login-helper.pid"), b"999999\n").unwrap();
        assert!(cleanup_orphan_login_state(&dir));
        assert!(!dir.join("login-profiles").exists());
        assert!(!dir.join("login-helper.pid").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parent_probe_detects_current_and_missing_pid() {
        assert!(parent_alive(std::process::id()));
        assert!(!parent_alive(u32::MAX - 1));
    }
}
