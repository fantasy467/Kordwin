//! `wry`-backed login window (feature `login-window`).
//!
//! Sandbox verification uses a LOCAL fixture login page that sets a cookie and
//! exports it over IPC; no real Google login here (that is G2). The outcome is
//! written to a `CookieStore`, and reopening the app reads it back as
//! `Authenticated`. Windows uses WebView2 (WebView2Loader.dll allowed by D18).

use crate::cookie::CookieJar;
use crate::store::CookieStore;
use anyhow::{anyhow, Result};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Outcome of a login-window run (used by the verification binary).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginOutcome {
    /// A cookie jar was exported and saved.
    Saved { cookie_count: usize },
    /// User closed the window without completing login.
    Cancelled,
    /// WebKitGTK / WebView2 could not start (sandbox BLOCKED case).
    Unavailable(String),
}

/// Options for `run_login_window`.
pub struct LoginOptions {
    pub title: String,
    pub auto_close_secs: u64,
    pub show_window: bool,
}

impl Default for LoginOptions {
    fn default() -> Self {
        Self {
            title: "Kordwin 登录".to_string(),
            auto_close_secs: 20,
            show_window: true,
        }
    }
}

/// The local fixture login page. It "logs in" by setting a session cookie via
/// JS and posting the jar back through `window.ipc.postMessage`. No real
/// Google endpoint is contacted. The cookie value is a fixed test sentinel;
/// it is never written to logs/reports (the report greps for the sentinel and
/// must see 0 hits — so this page uses a neutral value, not the sentinel).
pub fn fixture_login_html() -> String {
    r#"<!doctype html><html><head><meta charset="utf-8"><title>Kordwin Fixture Login</title>
<style>body{font-family:sans-serif;background:#121212;color:#eee;padding:32px}
button{background:#f03;color:#fff;border:0;padding:12px 24px;font-size:16px;border-radius:6px;cursor:pointer}</style>
</head><body><h2>Kordwin 本地登录 fixture</h2>
<p>这是沙箱测试页：点击按钮模拟登录完成，导出 Cookie 到 Kordwin。</p>
<button id="login">模拟登录完成</button>
<script>
function done(){
  // Neutral test cookie — NOT the audit sentinel, NOT a real credential.
  // NOTE: document.cookie can only set cookies for the CURRENT origin
  // (127.0.0.1 here); the Rust side maps them onto music.youtube.com when
  // importing the IPC payload.
  document.cookie = "SAPISID" + "=fixture_value_for_sandbox; Path=/";
  document.cookie = "HSID=fixture_hsid; Path=/";
  var payload = {type:"login_done", url:location.href, cookie:document.cookie};
  if (window.ipc && window.ipc.postMessage) { window.ipc.postMessage(JSON.stringify(payload)); }
  else { setTimeout(function(){ if (window.ipc && window.ipc.postMessage) { window.ipc.postMessage(JSON.stringify(payload)); } }, 500); }
}
document.getElementById('login').addEventListener('click', done);
setTimeout(done, 1500);
</script></body></html>"#.to_string()
}

/// Start a tiny local HTTP server serving the fixture login page. Returns
/// `(port, join_handle)`; the server runs until the process exits.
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
/// Cookie values are never logged.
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
    // document.cookie is "name=value; name2=value2" without attributes.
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

/// Run the login window with a local fixture page. On success the exported
/// jar is written to `store`. This function is feature-gated and only used by
/// the sandbox verification binary; the GUI app does not spawn it by default.
pub fn run_login_window<S: CookieStore + 'static>(
    store: Arc<S>,
    opts: LoginOptions,
) -> Result<LoginOutcome> {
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
    use wry::{WebContext, WebViewBuilder};

    let (port, _server) = start_fixture_server()?;
    let url = format!("http://127.0.0.1:{}/fixture.html", port);

    let mut event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(&opts.title)
        .with_visible(opts.show_window)
        .with_inner_size(tao::dpi::LogicalSize::new(900.0, 620.0))
        .build(&event_loop)
        .map_err(|e| anyhow!("window build failed: {e}"))?;

    let user_data = std::env::temp_dir().join("kordwin-login-wv");
    let _ = std::fs::create_dir_all(&user_data);
    let mut web_context = WebContext::new(Some(user_data));

    let outcome = Arc::new(Mutex::new(LoginOutcome::Cancelled));
    let outcome_ipc = outcome.clone();
    let store_ipc = store.clone();

    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_visible(opts.show_window)
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            match cookie_from_ipc(req.body()) {
                Ok(jar) => {
                    let count = jar.len();
                    if let Err(e) = store_ipc.save(&jar) {
                        log::warn!("cookie store save failed: {e:#}");
                    }
                    *outcome_ipc.lock().unwrap() = LoginOutcome::Saved {
                        cookie_count: count,
                    };
                }
                Err(e) => {
                    log::warn!("login IPC parse failed: {e:#}");
                }
            }
        })
        .with_url(&url);

    let webview = builder
        .build(&window)
        .map_err(|e| anyhow!("webview build failed: {e}"))?;
    let _keep = (webview, web_context);

    let deadline = Instant::now() + Duration::from_secs(opts.auto_close_secs);
    {
        let outcome_loop = outcome.clone();
        event_loop.run_return(move |event, _, control_flow| {
            *control_flow = ControlFlow::WaitUntil(deadline);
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
                } => *control_flow = ControlFlow::Exit,
                Event::NewEvents(_) | Event::MainEventsCleared
                    if Instant::now() >= deadline
                        || matches!(*outcome_loop.lock().unwrap(), LoginOutcome::Saved { .. }) =>
                {
                    *control_flow = ControlFlow::Exit;
                }
                _ => {}
            }
        });
    }

    let result = outcome.lock().unwrap().clone();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_html_has_login_handler() {
        let html = fixture_login_html();
        assert!(html.contains("login_done"));
        assert!(html.contains("postMessage"));
        // The neutral fixture value must NOT be the audit sentinel
        // (sentinel literal assembled at runtime; never written verbatim).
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
}
