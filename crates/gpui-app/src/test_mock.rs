//! Test-only loopback mock InnerTube/HTTP server for login/playback integration
//! tests. Compiled only under `cfg(test)`; never included in release builds.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Req {
    /// Path only (query stripped).
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

pub struct MockState {
    pub requests: Vec<Req>,
    pub account_require_auth: bool,
    pub account_signed_in: bool,
    pub player_requires_login: bool,
    pub player_require_auth: bool,
    pub player_expected_origin: String,
}

impl Default for MockState {
    fn default() -> Self {
        Self {
            requests: Vec::new(),
            account_require_auth: true,
            account_signed_in: true,
            player_requires_login: false,
            player_require_auth: true,
            player_expected_origin: "https://music.youtube.com".into(),
        }
    }
}

/// Verify the Cookie + SAPISIDHASH pair the same way a signed-in web endpoint
/// would: the cookie must carry the fresh SAPISID/SID and the hash must be the
/// SHA1 of `ts SAPISID origin` for the request's real Origin header.
pub fn auth_ok(headers: &HashMap<String, String>, expected_origin: &str) -> bool {
    let Some(cookie) = headers.get("cookie") else {
        return false;
    };
    if !cookie.split(';').any(|c| c.trim() == "SAPISID=fresh_sap")
        || !cookie.split(';').any(|c| c.trim() == "SID=fresh_sid")
    {
        return false;
    }
    let origin = headers.get("origin").map(String::as_str).unwrap_or("");
    if origin != expected_origin {
        return false;
    }
    let Some(auth) = headers.get("authorization") else {
        return false;
    };
    let Some(rest) = auth.strip_prefix("SAPISIDHASH ") else {
        return false;
    };
    let Some((ts, _)) = rest.split_once('_') else {
        return false;
    };
    let Ok(ts_i) = ts.parse::<i64>() else {
        return false;
    };
    kordwin_ytm_auth::sapisidhash_at("fresh_sap", origin, ts_i)
        .map(|expected| expected == rest)
        .unwrap_or(false)
}

pub struct MockServer {
    pub base: String,
    pub state: Arc<Mutex<MockState>>,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl MockServer {
    pub fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind mock listener");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let state = Arc::new(Mutex::new(MockState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let state_t = state.clone();
        let stop_t = stop.clone();
        let base_t = base.clone();
        let join = std::thread::spawn(move || {
            while !stop_t.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let st = state_t.clone();
                        let b = base_t.clone();
                        std::thread::spawn(move || {
                            let _ = handle(stream, &st, &b);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base,
            state,
            stop,
            join: Some(join),
        }
    }

    pub fn requests(&self) -> Vec<Req> {
        self.state.lock().unwrap().requests.clone()
    }

    pub fn count_path(&self, path_prefix: &str) -> usize {
        self.requests()
            .iter()
            .filter(|r| r.path.starts_with(path_prefix))
            .count()
    }

    pub fn reset_requests(&self) {
        self.state.lock().unwrap().requests.clear();
    }

    pub fn with_state<R>(&self, f: impl FnOnce(&mut MockState) -> R) -> R {
        let mut g = self.state.lock().unwrap();
        f(&mut g)
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn handle(mut stream: TcpStream, state: &Arc<Mutex<MockState>>, base: &str) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 64 * 1024 {
            return Ok(());
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/").to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let cl = headers
        .get("content-length")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body_bytes = buf[header_end..].to_vec();
    while body_bytes.len() < cl {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&tmp[..n]);
    }
    let body = String::from_utf8_lossy(&body_bytes).to_string();
    let (status, ctype, resp_body) = {
        let mut st = state.lock().unwrap();
        let resp = route(&mut st, method, &path, &headers, &body, base);
        st.requests.push(Req {
            path: path.clone(),
            headers: headers.clone(),
            body: body.clone(),
        });
        resp
    };
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        403 => "Forbidden",
        206 => "Partial Content",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp_body.len()
    );
    stream.write_all(resp.as_bytes())?;
    stream.write_all(&resp_body)?;
    stream.flush()
}

fn route(
    st: &mut MockState,
    _method: &str,
    path: &str,
    headers: &HashMap<String, String>,
    _body: &str,
    base: &str,
) -> (u16, &'static str, Vec<u8>) {
    let json = |v: &serde_json::Value| {
        (
            200u16,
            "application/json",
            serde_json::to_vec(v).unwrap_or_default(),
        )
    };
    if path == "/" {
        let html = "<html><script>window.ytcfg={\"VISITOR_DATA\":\"mockvisitor123\",\"STS\":20100};</script></html>";
        return (200, "text/html; charset=utf-8", html.as_bytes().to_vec());
    }
    if path.starts_with("/youtubei/v1/account/account_menu") {
        if st.account_require_auth && !auth_ok(headers, "https://music.youtube.com") {
            return (
                401,
                "application/json",
                b"{\"error\":{\"code\":401}}".to_vec(),
            );
        }
        if st.account_signed_in {
            let v = serde_json::json!({
                "contents": {"accountItemSectionRenderer": {"contents": [{
                    "accountItem": {
                        "accountName": {"runs": [{"text": "Mock Listener"}]},
                        "email": {"runs": [{"text": "mock@example.invalid"}]}
                    }
                }]}}
            });
            return json(&v);
        }
        return json(&serde_json::json!({"contents": {}}));
    }
    if path.starts_with("/youtubei/v1/browse") {
        return json(&serde_json::json!({}));
    }
    if path.starts_with("/youtubei/v1/player") {
        let authed = auth_ok(headers, &st.player_expected_origin);
        if st.player_requires_login || (st.player_require_auth && !authed) {
            let v = serde_json::json!({
                "playabilityStatus": {
                    "status": "ERROR",
                    "reason": "Sign in to confirm you're not a bot"
                }
            });
            return json(&v);
        }
        let v = serde_json::json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {"adaptiveFormats": [{
                "itag": 140,
                "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                "bitrate": 128000,
                "contentLength": "2048",
                "approxDurationMs": "3000",
                "audioQuality": "AUDIO_QUALITY_MEDIUM",
                "url": format!("{base}/audio")
            }]}
        });
        return json(&v);
    }
    if path == "/audio" {
        return (200, "audio/mp4", vec![0u8; 2048]);
    }
    (
        404,
        "application/json",
        b"{\"error\":{\"code\":404}}".to_vec(),
    )
}

/// Serialize tests that temporarily set `KORDWIN_TEST_HTTP_BASE`.
static ENV_LOCK: Mutex<()> = Mutex::new(());

pub struct EnvGuard {
    _guard: MutexGuard<'static, ()>,
    old: Option<std::ffi::OsString>,
}

impl EnvGuard {
    pub fn set_base(base: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::env::var_os("KORDWIN_TEST_HTTP_BASE");
        std::env::set_var("KORDWIN_TEST_HTTP_BASE", base);
        Self { _guard: guard, old }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match self.old.take() {
            Some(v) => std::env::set_var("KORDWIN_TEST_HTTP_BASE", v),
            None => std::env::remove_var("KORDWIN_TEST_HTTP_BASE"),
        }
    }
}
