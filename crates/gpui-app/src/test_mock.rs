//! Test-only loopback mock InnerTube/HTTP server for login/playback integration
//! tests. Compiled only under `cfg(test)`; never included in release builds.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const AUDIO_FIXTURE: &[u8] = include_bytes!("../fixtures/short.m4a");
pub const FRAG_AUDIO_FIXTURE: &[u8] = include_bytes!("../fixtures/frag_short.m4a");

/// Build a ~2.4 MiB MP4 by inserting a trailing `free` box before `moov`.
/// `mdat` offsets stay valid, `moov` stays at EOF, and slow-mock tests can delay
/// everything after the first 64 KiB chunk to prove streaming first-audio.
pub fn audio_bytes() -> Vec<u8> {
    // ftyp(28) + free(8) + mdat(13207) = 13243, then moov(1047).
    let mdat_end = 13243usize.min(AUDIO_FIXTURE.len());
    let pad_payload = 2_500_000usize;
    let pad_size = (pad_payload + 8) as u32;
    let mut out = Vec::with_capacity(AUDIO_FIXTURE.len() + pad_size as usize);
    out.extend_from_slice(&AUDIO_FIXTURE[..mdat_end]);
    out.extend_from_slice(&pad_size.to_be_bytes());
    out.extend_from_slice(b"free");
    out.resize(out.len() + pad_payload, 0);
    out.extend_from_slice(&AUDIO_FIXTURE[mdat_end..]);
    out
}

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
    /// Test-only: delay responses after the first 8 KiB of /audio (ms).
    pub audio_delay_ms: u64,
    /// Test-only: serve fragmented MP4 (moov front + moof/mdat) fixture.
    pub fragmented_audio: bool,
    /// R16 like mutation fixture: fail with 500 when true.
    pub like_fail: bool,
    pub liked_ids: Vec<String>,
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
            audio_delay_ms: 0,
            fragmented_audio: false,
            like_fail: false,
            liked_ids: Vec::new(),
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

static MOCK_SERVER_LOCK: Mutex<()> = Mutex::new(());

pub struct MockServer {
    pub base: String,
    pub state: Arc<Mutex<MockState>>,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
    _serial: MutexGuard<'static, ()>,
}

impl MockServer {
    pub fn start() -> Self {
        let serial = MOCK_SERVER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
                        let _ = stream.set_nodelay(true);
                        // On Windows an accepted socket may inherit nonblocking
                        // mode from the nonblocking listener; force blocking so
                        // a read that races the incoming request waits for it
                        // instead of failing with WSAEWOULDBLOCK (10035).
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                        let st = state_t.clone();
                        let b = base_t.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = handle(stream, &st, &b) {
                                eprintln!("[mock] handler error: {e}");
                            }
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => {
                        // On Windows a nonblocking accept can surface a transient
                        // connection-aborted error for a reset pending client.
                        // Never tear down the listener for that; keep serving.
                        eprintln!("[mock] accept transient error: {e}");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        });
        Self {
            base,
            state,
            stop,
            join: Some(join),
            _serial: serial,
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
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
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
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        let resp = route(&mut st, method, &path, &headers, &body, base);
        st.requests.push(Req {
            path: path.clone(),
            headers: headers.clone(),
            body: body.clone(),
        });
        resp
    };
    if path == "/audio" {
        let (range_start, range_end) = headers
            .get("range")
            .and_then(|r| r.strip_prefix("bytes="))
            .and_then(|r| r.split_once('-'))
            .map(|(a, b)| {
                (
                    if a.is_empty() {
                        0
                    } else {
                        a.parse::<u64>().unwrap_or(0)
                    },
                    b.parse::<u64>().ok(),
                )
            })
            .unwrap_or((0, None));
        let total = if state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fragmented_audio
        {
            FRAG_AUDIO_FIXTURE.len() as u64
        } else {
            audio_bytes().len() as u64
        };
        // Slow body chunks (to prove streaming first-audio) but never delay the tail
        // moov probe range or the first 64 KiB chunk.
        let is_tail_probe = range_end.map(|e| e + 1 >= total).unwrap_or(false)
            || range_start == 0 && range_end.is_none();
        let delay = state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .audio_delay_ms;
        if delay > 0 && range_start >= 65536 && !is_tail_probe {
            std::thread::sleep(Duration::from_millis(delay));
        }
    }
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        403 => "Forbidden",
        206 => "Partial Content",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp_body.len()
    );
    let mut wire = Vec::with_capacity(head.len() + resp_body.len());
    wire.extend_from_slice(head.as_bytes());
    wire.extend_from_slice(&resp_body);
    stream.write_all(&wire)?;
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
    if path.starts_with("/youtubei/v1/like/") {
        if st.like_fail {
            return (
                500,
                "application/json",
                b"{\"error\":{\"code\":500}}".to_vec(),
            );
        }
        let v: serde_json::Value = serde_json::from_str(_body).unwrap_or_default();
        let vid = v
            .get("target")
            .and_then(|t| t.get("videoId"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if path.ends_with("like/like") {
            if !st.liked_ids.contains(&vid) {
                st.liked_ids.push(vid);
            }
        } else if path.ends_with("like/removelike") {
            st.liked_ids.retain(|x| x != &vid);
        }
        return json(&serde_json::json!({"status": "SUCCESS"}));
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
        let (len, extra) = if st.fragmented_audio {
            (
                FRAG_AUDIO_FIXTURE.len().to_string(),
                serde_json::json!({"initRange": {"start": "0", "end": "728"}, "indexRange": {"start": "729", "end": "1356"}}),
            )
        } else {
            (audio_bytes().len().to_string(), serde_json::json!({}))
        };
        let mut fmt = serde_json::json!({
            "itag": 140,
            "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
            "bitrate": 96000,
            "contentLength": len,
            "approxDurationMs": "1500",
            "audioQuality": "AUDIO_QUALITY_MEDIUM",
            "url": format!("{base}/audio")
        });
        if let (Some(obj), Some(extra_obj)) = (fmt.as_object_mut(), extra.as_object()) {
            for (k, v) in extra_obj {
                obj.insert(k.clone(), v.clone());
            }
        }
        let v = serde_json::json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {"adaptiveFormats": [fmt]}
        });
        return json(&v);
    }
    if path == "/audio" {
        let audio = if st.fragmented_audio {
            FRAG_AUDIO_FIXTURE.to_vec()
        } else {
            audio_bytes()
        };
        let total = audio.len();
        if let Some(range) = headers.get("range") {
            if let Some(rest) = range.strip_prefix("bytes=") {
                if let Some((a, b)) = rest.split_once('-') {
                    let (start, end) = if a.is_empty() {
                        let n = b.parse::<usize>().unwrap_or(total);
                        (total.saturating_sub(n), total.saturating_sub(1))
                    } else {
                        let s = a.parse::<usize>().unwrap_or(0);
                        let e = if b.is_empty() {
                            total.saturating_sub(1)
                        } else {
                            b.parse::<usize>().unwrap_or(total.saturating_sub(1))
                        };
                        (s.min(total), e.min(total.saturating_sub(1)))
                    };
                    if start <= end && start < total {
                        let body = audio[start..=end].to_vec();
                        return (206, "audio/mp4", body);
                    }
                }
            }
        }
        return (200, "audio/mp4", audio);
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
