//! P3-B bridge **child-process** mode: `kordwin --bridge-window` runs the wry
//! window on the process main thread (the only mode WebKitGTK builds reliably
//! in this sandbox — same pattern as the P2 login window), talking to the
//! parent over stdio:
//!
//! - parent → child (stdin, one JSON per line): `{"op":"load","video_id":…}` / play / pause / seek / set_volume / stop
//! - child → parent (stdout, one JSON per line): `{"type":"state",…}` every 500ms + `{"type":"bridge_ready"}`
//!
//! Page traffic goes through the local relay via `wry ProxyConfig::Socks5`
//! (WebKitGTK network proxy settings) — direct page egress is prohibited.
//! Window: `visible(false)`, skips taskbar, does not steal focus.

#[cfg(any(test, feature = "dev-fixtures"))]
use crate::bridge_protocol::fixture_bridge_html;
use crate::bridge_protocol::{classify_blocked_page, BridgeCmd, BridgeState};
use crate::queue::QueueState;
use anyhow::{anyhow, Context, Result};
use serde_json::json;
use std::fs::OpenOptions;
#[cfg(any(test, feature = "dev-fixtures"))]
use std::io::Read;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
#[cfg(any(test, feature = "dev-fixtures"))]
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Configuration for the child bridge process (also used by the parent).
#[derive(Clone, Debug)]
pub struct BridgeConfig {
    /// Final page URL. When `fixture=true` this is ignored and a local server
    /// serves the stand-in page.
    pub url: Option<String>,
    /// Use the local fixture stand-in page (sandbox path).
    pub fixture: bool,
    /// Local relay address; page traffic MUST be proxied through it.
    pub relay_addr: SocketAddr,
    /// Show the window (debug only; production is hidden).
    pub visible: bool,
    /// Shared persistent WebView2 profile directory (login window + bridge).
    /// `None` falls back to the per-user default under data_dir.
    pub profile_dir: Option<PathBuf>,
}

/// Shared persistent WebView2 profile directory.
/// Windows: `%LOCALAPPDATA%\Kordwin\webview2` (fixed per spec);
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

/// Windows-only WebView2 additional browser arguments.
///
/// wry replaces its own default arguments when `with_additional_browser_args`
/// is used, so we re-add the wry defaults (`--disable-features=...`) and the
/// relay proxy flag explicitly. Never add `--no-proxy-server` or
/// `--ignore-certificate-errors`: every page request must stay on the local
/// relay.
pub fn bridge_browser_args(relay_addr: SocketAddr) -> String {
    format!(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
--autoplay-policy=no-user-gesture-required \
--disable-background-timer-throttling \
--disable-backgrounding-occluded-windows \
--disable-renderer-backgrounding \
--proxy-server=socks5://{}:{}",
        relay_addr.ip(),
        relay_addr.port()
    )
}

/// Child-process log path: `<profile_dir parent>/logs/bridge.log`.
/// Windows profile is `%LOCALAPPDATA%\Kordwin\webview2` → `%LOCALAPPDATA%\Kordwin\logs\bridge.log`;
/// non-Windows `<data_dir>/webview2` → `<data_dir>/logs/bridge.log`.
pub fn bridge_log_path(profile_dir: &Path) -> PathBuf {
    let raw = profile_dir.to_string_lossy();
    let sep = if raw.contains('\\') && !raw.contains('/') {
        '\\'
    } else {
        '/'
    };
    let parent = raw
        .rsplit_once(sep)
        .map(|(p, _)| p.to_string())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| raw.to_string());
    if sep == '\\' {
        PathBuf::from(format!("{parent}\\logs\\bridge.log"))
    } else {
        PathBuf::from(parent).join("logs").join("bridge.log")
    }
}

/// Serializes every bridge.log append in this process and writes one complete
/// line in a single write_all (P7-F1d: prevents interleaved `[[ts]` lines when
/// the IPC callback and event loop log concurrently). The parent calls
/// `append_bridge_log` for watchdog events; one small O_APPEND write is atomic.
static BRIDGE_LOG_WRITE_LOCK: Mutex<()> = Mutex::new(());

fn write_bridge_log_path(path: &Path, line: &str) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let text = format!("[{ts}] {}\n", short_log(line));
    let guard = BRIDGE_LOG_WRITE_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(text.as_bytes());
        let _ = f.flush();
    }
    drop(guard);
}

/// Append one sanitized line to `<profile_dir parent>/logs/bridge.log`.
pub fn append_bridge_log(profile_dir: &Path, line: &str) {
    let path = bridge_log_path(profile_dir);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    write_bridge_log_path(&path, line);
}

#[derive(Clone)]
struct BridgeLogger {
    path: PathBuf,
}

impl BridgeLogger {
    fn new(profile_dir: &Path) -> Self {
        let path = bridge_log_path(profile_dir);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Self { path }
    }

    fn log(&self, line: &str) {
        write_bridge_log_path(&self.path, line);
    }
}

fn short_log(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect::<String>()
}

/// Host + path only (never query string / credentials) for diagnostics.
fn safe_url_host_path(u: &str) -> (String, String) {
    let rest = u.split("://").nth(1).unwrap_or(u);
    let host = rest.split('/').next().unwrap_or("").to_string();
    let path = rest
        .split_once('/')
        .map(|(_, p)| format!("/{}", p.split('?').next().unwrap_or("")))
        .unwrap_or_default();
    (host, path)
}

fn ipc_summary(payload: &str) -> Option<(String, bool)> {
    let v: serde_json::Value = serde_json::from_str(payload).ok()?;
    match v.get("type").and_then(|x| x.as_str())? {
        "state" => {
            let state = v.get("state").and_then(|x| x.as_str()).unwrap_or("");
            let paused = v.get("paused").and_then(|x| x.as_bool()).unwrap_or(false);
            let ready = v.get("readyState").and_then(|x| x.as_u64()).unwrap_or(0);
            let found = v
                .get("videoFound")
                .and_then(|x| x.as_bool())
                .unwrap_or(false);
            let vis = v.get("visibility").and_then(|x| x.as_str()).unwrap_or("");
            let err = v.get("errorCode").and_then(|x| x.as_str()).unwrap_or("");
            let ended = v.get("ended").and_then(|x| x.as_bool()).unwrap_or(false);
            let pos = v.get("position").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let dur = v.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0);
            Some((
                format!(
                    "state={state} paused={paused} readyState={ready} videoFound={found} visibility={vis} errorCode={err} ended={ended} pos={pos:.2} duration={dur:.2}"
                ),
                false,
            ))
        }
        "log" => {
            let event = v.get("event").and_then(|x| x.as_str()).unwrap_or("");
            let host = v.get("host").and_then(|x| x.as_str()).unwrap_or("");
            let path = v
                .get("path")
                .and_then(|x| x.as_str().map(|p| p.split('?').next().unwrap_or("")))
                .unwrap_or("");
            let code = v.get("code").and_then(|x| x.as_str()).unwrap_or("");
            let vid = v.get("vid").and_then(|x| x.as_str()).unwrap_or("");
            if let Some(kind) = classify_blocked_page(host, path) {
                return Some((
                    format!("page_event event={kind}_blocked host={host} path={path}"),
                    true,
                ));
            }
            Some((
                format!("page_event event={event} host={host} path={path} code={code} vid={vid}"),
                true,
            ))
        }
        "bridge_ready" => Some(("bridge_ready".to_string(), true)),
        other => Some((format!("ipc type={other}"), true)),
    }
}

impl BridgeConfig {
    /// CLI serialization (parent → child argv).
    pub fn to_args(&self) -> Vec<String> {
        let mut a = vec![
            "--bridge-window".to_string(),
            "--bridge-relay".to_string(),
            format!("{}:{}", self.relay_addr.ip(), self.relay_addr.port()),
        ];
        #[cfg(feature = "dev-fixtures")]
        if self.fixture {
            a.push("--bridge-fixture".to_string());
        }
        if !self.fixture || cfg!(feature = "dev-fixtures") {
            if let Some(u) = &self.url {
                a.push("--bridge-url".to_string());
                a.push(u.clone());
            }
        }
        if let Some(profile) = &self.profile_dir {
            a.push("--bridge-profile".to_string());
            a.push(profile.to_string_lossy().to_string());
        }
        if self.visible {
            a.push("--bridge-visible".to_string());
        }
        a
    }

    /// Parse from CLI args (child side).
    pub fn from_args(args: &BridgeArgs) -> Self {
        Self {
            url: args.url.clone(),
            fixture: args.fixture,
            relay_addr: args.relay_addr,
            visible: args.visible,
            profile_dir: args.profile.clone(),
        }
    }
}

/// Parsed bridge CLI args (child process side).
#[derive(Clone, Debug)]
pub struct BridgeArgs {
    pub url: Option<String>,
    pub fixture: bool,
    pub relay_addr: SocketAddr,
    pub visible: bool,
    pub profile: Option<PathBuf>,
}

/// Handles for the controller side.
pub struct BridgeHandles {
    pub cmd_tx: mpsc::Sender<BridgeCmd>,
    pub shared: Arc<Mutex<BridgeState>>,
    pub timeouts: Arc<AtomicU64>,
    /// `Some(port)` when the fixture server is running (child side reports it
    /// via stdout `{"type":"fixture","port":N}`; parent fills it in).
    pub fixture_port: Arc<AtomicU64>,
    pub child: Mutex<std::process::Child>,
}

/// Spawn the bridge child process (`current_exe --bridge-window …`).
/// Non-blocking: returns handles immediately; the child runs until killed or
/// its stdin closes.
pub fn spawn_bridge_process(cfg: &BridgeConfig) -> Result<BridgeHandles> {
    // Tests/CI point KORDWIN_BRIDGE_EXE at the real `kordwin` binary (the test
    // harness binary itself does not understand --bridge-window).
    let exe = match std::env::var_os("KORDWIN_BRIDGE_EXE") {
        Some(p) if !p.is_empty() => std::path::PathBuf::from(p),
        _ => std::env::current_exe().context("resolve current exe for bridge child")?,
    };
    let mut child = std::process::Command::new(exe)
        .args(cfg.to_args())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .context("spawn bridge child process")?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("bridge child stdout missing"))?;

    let shared = Arc::new(Mutex::new(BridgeState::default()));
    let timeouts = Arc::new(AtomicU64::new(0));
    let fixture_port = Arc::new(AtomicU64::new(0));
    // The child reports its TCP command port on stdout; connect on first use.
    let cmd_stream: Arc<Mutex<Option<std::net::TcpStream>>> = Arc::new(Mutex::new(None));

    // Reader thread: child stdout lines → parse → shared snapshot.
    let shared_r = shared.clone();
    let timeouts_r = timeouts.clone();
    let fixture_port_r = fixture_port.clone();
    let cmd_stream_r = cmd_stream.clone();
    std::thread::Builder::new()
        .name("kordwin-bridge-reader".into())
        .spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if line.is_empty() {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                    match v.get("type").and_then(|x| x.as_str()) {
                        Some("state") => {
                            if let Some(st) = BridgeState::parse_ipc(&line) {
                                if st.error_code.is_some() || st.state == Some(QueueState::Error) {
                                    log::warn!(
                                        "bridge state error code={} state={:?} ready={:?} paused={:?} found={:?}",
                                        st.error_code.as_deref().unwrap_or(""),
                                        st.state,
                                        st.ready_state,
                                        st.paused,
                                        st.video_found
                                    );
                                }
                                let mut guard = shared_r.lock().unwrap();
                                if st.is_google_sorry() && !guard.is_google_sorry() {
                                    log::warn!(
                                        "page_event event=google_sorry_blocked host={} path={}",
                                        st.host.as_deref().unwrap_or(""),
                                        st.path.as_deref().unwrap_or("")
                                    );
                                }
                                *guard = st;
                            }
                        }
                        Some("log") => {
                            let event = v.get("event").and_then(|x| x.as_str()).unwrap_or("");
                            let host = v.get("host").and_then(|x| x.as_str()).unwrap_or("");
                            let path = v
                                .get("path")
                                .and_then(|x| x.as_str().map(|p| p.split('?').next().unwrap_or("")))
                                .unwrap_or("");
                            let code = v.get("code").and_then(|x| x.as_str()).unwrap_or("");
                            let vid = v.get("vid").and_then(|x| x.as_str()).unwrap_or("");
                            if let Some(kind) = classify_blocked_page(host, path) {
                                log::warn!(
                                    "page_event event={kind}_blocked host={host} path={path}"
                                );
                                let mut guard = shared_r.lock().unwrap();
                                guard.host = Some(host.to_string());
                                guard.path = Some(path.to_string());
                            } else {
                                log::info!("bridge page event event={event} host={host} path={path} code={code} vid={vid}");
                            }
                        }
                        Some("fixture") => {
                            if let Some(p) = v.get("port").and_then(|x| x.as_u64()) {
                                fixture_port_r.store(p, Ordering::Relaxed);
                            }
                        }
                        Some("cmd_port") => {
                            if let Some(p) = v.get("port").and_then(|x| x.as_u64()) {
                                match std::net::TcpStream::connect(("127.0.0.1", p as u16)) {
                                    Ok(s) => {
                                        let _ = s.set_nodelay(true);
                                        *cmd_stream_r.lock().unwrap() = Some(s);
                                    }
                                    Err(e) => log::warn!("bridge cmd port connect failed: {e}"),
                                }
                            }
                        }
                        Some("ready") => {
                            log::info!("bridge child ready");
                        }
                        Some("cmd_timeout") => {
                            timeouts_r.fetch_add(1, Ordering::Relaxed);
                            log::warn!(
                                "bridge child cmd eval failed cmd={} error={}",
                                v.get("cmd").and_then(|x| x.as_str()).unwrap_or(""),
                                v.get("error").and_then(|x| x.as_str()).unwrap_or("")
                            );
                        }
                        _ => {}
                    }
                }
            }
        })?;

    let (cmd_tx, cmd_rx) = mpsc::channel::<BridgeCmd>();
    // Forwarder thread: parent command channel → child TCP command port.
    std::thread::Builder::new()
        .name("kordwin-bridge-writer".into())
        .spawn(move || {
            for cmd in cmd_rx {
                let label = cmd_label(&cmd);
                log::info!("bridge cmd tx label={label}");
                let line = match &cmd {
                    BridgeCmd::Load { video_id } => json!({"op":"load","video_id":video_id}),
                    BridgeCmd::Play => json!({"op":"play"}),
                    BridgeCmd::Pause => json!({"op":"pause"}),
                    BridgeCmd::Seek { secs } => json!({"op":"seek","secs":secs}),
                    BridgeCmd::SetVolume { volume } => json!({"op":"set_volume","volume":volume}),
                    BridgeCmd::SetMuted { muted } => json!({"op":"set_muted","muted":muted}),
                    BridgeCmd::Stop => json!({"op":"stop"}),
                };
                let mut guard = cmd_stream.lock().unwrap();
                // Child startup takes a few seconds (gtk + webview) before it
                // reports the command port; wait for it (max 10s) instead of
                // dropping the command.
                let waited = Instant::now();
                while guard.is_none() && waited.elapsed() < Duration::from_secs(10) {
                    drop(guard);
                    std::thread::sleep(Duration::from_millis(100));
                    guard = cmd_stream.lock().unwrap();
                }
                match guard.as_mut() {
                    Some(w) => {
                        if writeln!(w, "{line}").is_err() {
                            log::warn!("bridge cmd tx failed: cmd port closed");
                            break;
                        }
                        let _ = w.flush();
                    }
                    None => {
                        log::warn!("bridge command dropped: cmd port never became available");
                        break;
                    }
                }
            }
        })?;

    Ok(BridgeHandles {
        cmd_tx,
        shared,
        timeouts,
        fixture_port,
        child: Mutex::new(child),
    })
}

/// Child-process entry: run the bridge window on the caller thread (must be
/// the process main thread). Stdio protocol per module docs.
pub fn run_bridge_process(args: &BridgeArgs) -> Result<()> {
    let cfg = BridgeConfig::from_args(args);
    #[cfg(target_os = "linux")]
    {
        if gtk::init().is_err() {
            return Err(anyhow!("gtk::init failed (bridge child)"));
        }
    }

    use tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };
    use wry::{WebContext, WebViewBuilder};

    #[cfg(feature = "dev-fixtures")]
    let fixture_port = if cfg.fixture {
        let p = start_fixture_server()?;
        emit_line(&json!({"type":"fixture","port":p}));
        Some(p)
    } else {
        None
    };
    #[cfg(not(feature = "dev-fixtures"))]
    if cfg.fixture {
        return Err(anyhow!("bridge fixture is disabled in production builds"));
    }

    #[cfg(feature = "dev-fixtures")]
    let url = match (&cfg.url, fixture_port) {
        (_, Some(port)) => format!("http://127.0.0.1:{port}/bridge.html"),
        (Some(u), _) => u.clone(),
        (None, None) => return Err(anyhow!("bridge needs a --bridge-url in production")),
    };
    #[cfg(not(feature = "dev-fixtures"))]
    let url = match &cfg.url {
        Some(u) => u.clone(),
        None => return Err(anyhow!("bridge needs a --bridge-url in production")),
    };

    let event_loop = EventLoop::new();
    let profile_dir_for_log = cfg
        .profile_dir
        .clone()
        .unwrap_or_else(|| webview_profile_dir(&kordwin_core::paths::data_dir()));
    let logger = BridgeLogger::new(&profile_dir_for_log);
    let (log_host, log_path) = safe_url_host_path(&url);
    logger.log(&format!(
        "bridge child start url_host={log_host} url_path={log_path} visible={} fixture={} log_path_rel=logs/bridge.log",
        cfg.visible, cfg.fixture
    ));
    // Windows: keep the window SHOWN off-screen (-32000,-32000), no-activate,
    // toolwindow + skip-taskbar. A hidden window / hidden WebView2 makes
    // document.visibilityState='hidden' and lets Chromium throttle timers and
    // pause media; off-screen visible keeps visibilityState='visible'.
    // Linux/X11: the GdkWindow must be REALIZED to provide a raw window handle
    // for wry (P0 spike pattern) — build visible, then hide.
    let realize_visible = cfg.visible || !cfg!(windows);
    let mut wb = WindowBuilder::new()
        .with_title("Kordwin Bridge")
        .with_visible(realize_visible)
        .with_focused(cfg.visible)
        .with_focusable(cfg.visible)
        .with_inner_size(tao::dpi::LogicalSize::new(960.0, 540.0));
    if cfg!(windows) && !cfg.visible {
        wb = wb.with_position(tao::dpi::PhysicalPosition::new(-32000i32, -32000i32));
    }
    let window = wb.build(&event_loop).context("build bridge window")?;
    if !cfg.visible {
        #[cfg(windows)]
        {
            use tao::platform::windows::WindowExtWindows;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE,
                SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
                SW_SHOWNOACTIVATE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            };
            let hwnd = window.hwnd() as windows_sys::Win32::Foundation::HWND;
            unsafe {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as isize;
                let next = (ex | WS_EX_NOACTIVATE as isize | WS_EX_TOOLWINDOW as isize)
                    & !(WS_EX_APPWINDOW as isize);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as _);
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    -32000,
                    -32000,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            let _ = window.set_skip_taskbar(true);
            logger.log(
                "window_mode=offscreen-visible-noactivate x=-32000 y=-32000 skip_taskbar=true",
            );
        }
        #[cfg(not(windows))]
        {
            window.set_visible(false);
            logger.log("window_mode=hidden");
        }
    } else {
        logger.log("window_mode=visible-debug");
    }
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        let _ = window.set_skip_taskbar(true);
    }
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        let _ = window.set_skip_taskbar(true);
    }

    // Page-readiness gate (shared between the IPC handler and the command port).
    let (cmd_tx, cmd_rx) = mpsc::channel::<BridgeCmd>();
    let page_ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let backlog: Arc<Mutex<Vec<BridgeCmd>>> = Arc::new(Mutex::new(Vec::new()));

    // TCP loopback command port (loopback only; the parent connects here).
    let cmd_listener =
        std::net::TcpListener::bind(("127.0.0.1", 0)).context("bind bridge command port")?;
    let cmd_port = cmd_listener.local_addr()?.port();
    emit_line(&json!({"type":"cmd_port","port":cmd_port}));

    // Command-port accept loop: parent JSON lines → page-ready gate → channel.
    {
        let cmd_tx = cmd_tx.clone();
        let page_ready = page_ready.clone();
        let backlog = backlog.clone();
        let logger = logger.clone();
        std::thread::Builder::new()
            .name("kordwin-bridge-child-cmdport".into())
            .spawn(move || {
                for stream in cmd_listener.incoming() {
                    let Ok(stream) = stream else { continue };
                    let mut reader = std::io::BufReader::new(stream);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        match reader.read_line(&mut line) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {
                                let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim())
                                else {
                                    continue;
                                };
                                let op = v.get("op").and_then(|x| x.as_str()).unwrap_or("");
                                let cmd = match op {
                                    "load" => BridgeCmd::Load {
                                        video_id: v
                                            .get("video_id")
                                            .and_then(|x| x.as_str())
                                            .unwrap_or_default()
                                            .to_string(),
                                    },
                                    "play" => BridgeCmd::Play,
                                    "pause" => BridgeCmd::Pause,
                                    "seek" => BridgeCmd::Seek {
                                        secs: v.get("secs").and_then(|x| x.as_f64()).unwrap_or(0.0),
                                    },
                                    "set_volume" => BridgeCmd::SetVolume {
                                        volume: v
                                            .get("volume")
                                            .and_then(|x| x.as_f64())
                                            .unwrap_or(1.0)
                                            as f32,
                                    },
                                    "set_muted" => BridgeCmd::SetMuted {
                                        muted: v
                                            .get("muted")
                                            .and_then(|x| x.as_bool())
                                            .unwrap_or(false),
                                    },
                                    "stop" => BridgeCmd::Stop,
                                    _ => continue,
                                };
                                let label = cmd_label(&cmd);
                                let detail = match &cmd {
                                    BridgeCmd::Load { video_id } => format!(" videoId={video_id}"),
                                    BridgeCmd::Seek { secs } => format!(" secs={secs:.2}"),
                                    BridgeCmd::SetVolume { volume } => {
                                        format!(" volume={volume:.2}")
                                    }
                                    BridgeCmd::SetMuted { muted } => format!(" muted={muted}"),
                                    _ => String::new(),
                                };
                                let ready_now = page_ready.load(Ordering::Relaxed);
                                logger.log(&format!(
                                    "cmd recv label={label}{detail} page_ready={ready_now}"
                                ));
                                if ready_now {
                                    if cmd_tx.send(cmd).is_err() {
                                        return;
                                    }
                                } else {
                                    log::info!("bridge cmd queued label={label} page_ready=false");
                                    backlog.lock().unwrap().push(cmd);
                                }
                            }
                        }
                    }
                }
            })?;
    }

    // Shared persistent WebView2 profile (same directory as the real login
    // window) so sign-in cookies/storage are available to the playback page.
    let profile_dir = profile_dir_for_log;
    let _ = std::fs::create_dir_all(&profile_dir);
    logger.log("profile_ready_dir=true");
    let mut web_context = WebContext::new(Some(profile_dir));

    // IPC → parent stdout (state snapshots) + in-child shared for the ticker.
    // WebView2 must stay visible=true even though its tao window is off-screen,
    // otherwise the controller hides the page (visibilityState='hidden').
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_visible(cfg.visible || cfg!(windows))
        .with_initialization_script(crate::bridge_protocol::bridge_init_script())
        .with_navigation_handler({
            let logger = logger.clone();
            move |url: String| -> bool {
                let (host, path) = safe_url_host_path(&url);
                logger.log(&format!("nav_start host={host} path={path}"));
                true
            }
        })
        .with_ipc_handler({
            let page_ready = page_ready.clone();
            let backlog = backlog.clone();
            let cmd_tx = cmd_tx.clone();
            let logger = logger.clone();
            let last_ipc = Arc::new(Mutex::new(String::new()));
            move |req: wry::http::Request<String>| {
                let payload = req.body();

                if let Some((summary, force)) = ipc_summary(payload) {
                    let mut last = last_ipc.lock().unwrap();
                    let core = summary
                        .split(" pos=")
                        .next()
                        .unwrap_or(&summary)
                        .to_string();
                    if force || core != *last {
                        logger.log(&summary);
                        *last = core;
                    }
                }
                // Child → parent: forward raw IPC JSON lines.
                emit_raw_line(payload);
                // First IPC message = page scripts have run: flush the backlog
                // ONCE (swap prevents re-entry; single drain sends everything).
                if !page_ready.swap(true, Ordering::Relaxed) {
                    let pending: Vec<BridgeCmd> = backlog.lock().unwrap().drain(..).collect();
                    logger.log(&format!(
                        "page_ready first_ipc=true backlog_flushed={}",
                        pending.len()
                    ));
                    for cmd in pending {
                        let _ = cmd_tx.send(cmd);
                    }
                }
            }
        })
        .with_url(&url);

    // Page traffic through the local relay (P3-B hard requirement).
    // On Windows with_additional_browser_args replaces wry's defaults, so the
    // proxy flag is included in bridge_browser_args (socks5://relay).
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_additional_browser_args(bridge_browser_args(cfg.relay_addr))
    };
    #[cfg(windows)]
    logger.log(&format!(
        "webview2_args configured=true autoplay=true background_throttling=disabled proxy=socks5 proxy_embedded=true"
    ));
    let builder = builder.with_proxy_config(wry::ProxyConfig::Socks5(wry::ProxyEndpoint {
        host: cfg.relay_addr.ip().to_string(),
        port: cfg.relay_addr.port().to_string(),
    }));

    let webview = builder.build(&window).context("build bridge webview")?;
    let _keep = (webview, web_context);
    logger.log(&format!(
        "webview built url_host={log_host} url_path={log_path}"
    ));
    emit_line(&json!({"type":"ready"}));
    log::info!("bridge child webview built");
    let loop_logger = logger.clone();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        // Drain commands → JS evals on EVERY loop iteration (closure top —
        // works regardless of which tao event variant arrives). recv_timeout
        // keeps the pump CPU-friendly; timeout (3s) is judged by the PARENT.
        while let Ok(cmd) = cmd_rx.recv_timeout(Duration::from_millis(100)) {
            let label = cmd_label(&cmd).to_string();
            match bridge_command_plan(&cmd) {
                BridgeCommandPlan::Navigate { video_id, url, js } => {
                    loop_logger.log("cmd eval label=load");
                    // The old document may already be gone (that is exactly the
                    // failure this path replaces). Persisting desired state on
                    // it is best-effort; host navigation must still happen.
                    if let Err(e) = _keep.0.evaluate_script(&js) {
                        let err = short_log(&format!("{e}"));
                        loop_logger.log(&format!(
                            "cmd eval_error label=load error={err} action=continue_host_load"
                        ));
                    }
                    // P7-F1d: host-driven navigation (no in-page location.assign).
                    // The old document just persisted desired {vid, playing=true,
                    // pos=0}; the new document init script replays it.
                    loop_logger.log(&format!(
                        "nav_start reason=host_load_url video_id={video_id}"
                    ));
                    if let Err(e) = _keep.0.load_url(&url) {
                        let err = short_log(&format!("{e}"));
                        loop_logger.log(&format!("nav_error via=webview.load_url error={err}"));
                        emit_line(&json!({"type":"cmd_timeout","cmd":label,"error":err}));
                    } else {
                        loop_logger.log("nav_requested via=webview.load_url");
                    }
                }
                BridgeCommandPlan::Eval(js) => {
                    loop_logger.log(&format!("cmd eval label={label}"));
                    if let Err(e) = _keep.0.evaluate_script(&js) {
                        let err = short_log(&format!("{e}"));
                        loop_logger.log(&format!("cmd eval_error label={label} error={err}"));
                        emit_line(&json!({"type":"cmd_timeout","cmd":label,"error":err}));
                    }
                }
            }
        }
        if let tao::event::Event::LoopDestroyed = event {
            loop_logger.log("event_loop destroyed exit");
        }
        #[cfg(target_os = "linux")]
        {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    })
}

/// How the child executes one command: `Load` persists desired state via JS
/// and then asks the host WebView to navigate (`load_url`); all other
/// commands are plain JS evaluations.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeCommandPlan {
    Navigate {
        video_id: String,
        url: String,
        js: String,
    },
    Eval(String),
}

pub fn bridge_command_plan(cmd: &BridgeCmd) -> BridgeCommandPlan {
    match cmd {
        BridgeCmd::Load { video_id } => BridgeCommandPlan::Navigate {
            video_id: video_id.clone(),
            url: crate::bridge_protocol::watch_url(video_id),
            js: cmd_to_js(cmd),
        },
        _ => BridgeCommandPlan::Eval(cmd_to_js(cmd)),
    }
}

fn cmd_label(cmd: &BridgeCmd) -> &'static str {
    match cmd {
        BridgeCmd::Load { .. } => "load",
        BridgeCmd::Play => "play",
        BridgeCmd::Pause => "pause",
        BridgeCmd::Seek { .. } => "seek",
        BridgeCmd::SetVolume { .. } => "set_volume",
        BridgeCmd::SetMuted { .. } => "set_muted",
        BridgeCmd::Stop => "stop",
    }
}

/// Map a command to the injected `__kordwin` JS call. `Stop` = pause + seek 0
/// (the wire protocol has no explicit stop method, per task spec).
fn cmd_to_js(cmd: &BridgeCmd) -> String {
    match cmd {
        BridgeCmd::Load { video_id } => {
            format!("window.__kordwin.load('{}');", escape_js(video_id))
        }
        BridgeCmd::Play => "window.__kordwin.play();".into(),
        BridgeCmd::Pause => "window.__kordwin.pause();".into(),
        BridgeCmd::Seek { secs } => format!("window.__kordwin.seek({});", secs.max(0.0)),
        BridgeCmd::SetVolume { volume } => {
            format!("window.__kordwin.setVolume({});", volume.clamp(0.0, 1.0))
        }
        BridgeCmd::SetMuted { muted } => {
            format!("window.__kordwin.setMuted({muted});")
        }
        BridgeCmd::Stop => "window.__kordwin.pause(); window.__kordwin.seek(0);".into(),
    }
}

fn escape_js(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\'' | '\\' => format!("\\{c}"),
            _ => c.to_string(),
        })
        .collect()
}

fn emit_line(v: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn emit_raw_line(s: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{s}");
    let _ = out.flush();
}

/// Local fixture server for the stand-in bridge page (loopback only).
#[cfg(any(test, feature = "dev-fixtures"))]
pub fn start_fixture_server() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        let body = fixture_bridge_html();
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
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_to_js_maps_all_commands() {
        assert_eq!(
            cmd_to_js(&BridgeCmd::Load {
                video_id: "abc".into()
            }),
            "window.__kordwin.load('abc');"
        );
        assert_eq!(cmd_to_js(&BridgeCmd::Play), "window.__kordwin.play();");
        assert_eq!(cmd_to_js(&BridgeCmd::Pause), "window.__kordwin.pause();");
        assert_eq!(
            cmd_to_js(&BridgeCmd::Seek { secs: -5.0 }),
            "window.__kordwin.seek(0);"
        );
        assert_eq!(
            cmd_to_js(&BridgeCmd::SetVolume { volume: 1.5 }),
            "window.__kordwin.setVolume(1);"
        );
        assert_eq!(
            cmd_to_js(&BridgeCmd::SetMuted { muted: true }),
            "window.__kordwin.setMuted(true);"
        );
        assert_eq!(
            cmd_to_js(&BridgeCmd::Stop),
            "window.__kordwin.pause(); window.__kordwin.seek(0);"
        );
    }

    #[test]
    fn load_command_uses_host_webview_load_url() {
        let plan = bridge_command_plan(&BridgeCmd::Load {
            video_id: "dcYJg5gGHC0".into(),
        });
        match plan {
            BridgeCommandPlan::Navigate { video_id, url, js } => {
                assert_eq!(video_id, "dcYJg5gGHC0");
                assert_eq!(url, "https://music.youtube.com/watch?v=dcYJg5gGHC0");
                assert_eq!(js, "window.__kordwin.load('dcYJg5gGHC0');");
                assert!(!js.contains("location.assign"));
            }
            other => panic!("load must plan host navigation, got {other:?}"),
        }
        assert_eq!(
            bridge_command_plan(&BridgeCmd::Play),
            BridgeCommandPlan::Eval("window.__kordwin.play();".into())
        );
        let init = crate::bridge_protocol::bridge_init_script();
        assert!(
            !init.contains("location.assign"),
            "in-page navigation must be removed from the bridge script"
        );
        println!(
            "HOST_LOAD_URL url=https://music.youtube.com/watch?v=... js_desired_only=true PASS"
        );
    }

    #[test]
    fn bridge_log_append_is_single_line_under_concurrency() {
        let dir = std::env::temp_dir().join(format!(
            "kordwin-blog-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let profile = dir.join("webview2");
        let mut handles = Vec::new();
        for t in 0..8 {
            let p = profile.clone();
            handles.push(std::thread::spawn(move || {
                for i in 0..20 {
                    append_bridge_log(
                        &p,
                        &format!("nav_watchdog fired action=restart_bridge thread={t} i={i}"),
                    );
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let log = std::fs::read_to_string(bridge_log_path(&profile)).unwrap();
        let lines: Vec<_> = log.lines().collect();
        assert_eq!(lines.len(), 160);
        assert!(lines.iter().all(|l| l.starts_with('[')
            && l.matches('[').count() == 1
            && l.contains("nav_watchdog fired")));
        let _ = std::fs::remove_dir_all(&dir);
        println!("BRIDGE_LOG mutex=true lines=160 intact=true PASS");
    }

    #[test]
    fn escape_js_quotes_backslashes() {
        assert_eq!(escape_js("a'b"), "a\\'b");
        assert_eq!(escape_js("a\\b"), "a\\\\b");
    }

    #[test]
    fn config_args_roundtrip() {
        let cfg = BridgeConfig {
            url: Some("https://music.youtube.com/watch?v=vid123".to_string()),
            fixture: false,
            relay_addr: "127.0.0.1:12345".parse().unwrap(),
            visible: false,
            profile_dir: Some(PathBuf::from("/tmp/kordwin-webview2")),
        };
        let args = cfg.to_args();
        assert!(args.contains(&"--bridge-url".to_string()));
        assert!(args.contains(&"https://music.youtube.com/watch?v=vid123".to_string()));
        assert!(args.contains(&"--bridge-profile".to_string()));
        assert!(args.contains(&"127.0.0.1:12345".to_string()));
        let parsed = BridgeArgs {
            url: cfg.url.clone(),
            fixture: false,
            relay_addr: cfg.relay_addr,
            visible: false,
            profile: cfg.profile_dir.clone(),
        };
        let back = BridgeConfig::from_args(&parsed);
        assert_eq!(back.url, cfg.url);
        assert_eq!(back.profile_dir, cfg.profile_dir);
    }

    #[test]
    fn browser_args_keep_proxy_and_enable_autoplay_no_throttle() {
        let a = bridge_browser_args("127.0.0.1:45678".parse().unwrap());
        for tok in [
            "--autoplay-policy=no-user-gesture-required",
            "--disable-background-timer-throttling",
            "--disable-backgrounding-occluded-windows",
            "--disable-renderer-backgrounding",
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion",
            "--proxy-server=socks5://127.0.0.1:45678",
        ] {
            assert!(a.contains(tok), "missing {tok} in {a}");
        }
        assert!(
            !a.contains("--no-proxy-server"),
            "proxy must never be bypassed"
        );
        assert!(!a.contains("--ignore-certificate-errors"));
        println!("BRIDGE_ARGS proxy_kept=true autoplay=true throttle_disabled=true PASS");
    }

    #[test]
    fn bridge_log_path_is_sibling_logs_dir() {
        let p = bridge_log_path(Path::new("/tmp/kordwin-data/webview2"));
        assert_eq!(p, PathBuf::from("/tmp/kordwin-data/logs/bridge.log"));
        let win = bridge_log_path(Path::new(r"C:\Users\a\AppData\Local\Kordwin\webview2"));
        assert_eq!(
            win,
            PathBuf::from(r"C:\Users\a\AppData\Local\Kordwin\logs\bridge.log")
        );
    }

    #[test]
    fn ipc_summary_omits_secrets_and_query_strings() {
        let state = r#"{"type":"state","state":"error","position":1.0,"duration":10,"error":"cookie=SAPISID secret","errorCode":"PlayRejected","readyState":2,"paused":true,"videoFound":true,"visibility":"visible"}"#;
        let (summary, force) = ipc_summary(state).unwrap();
        assert!(!force);
        assert!(summary.contains("errorCode=PlayRejected"));
        assert!(summary.contains("visibility=visible"));
        assert!(!summary.contains("SAPISID"));
        let log = r#"{"type":"log","event":"page_loaded","host":"music.youtube.com","path":"/watch","code":"","vid":"abc"}"#;
        let (ls, force2) = ipc_summary(log).unwrap();
        assert!(force2);
        assert!(ls.contains("page_loaded"));
        assert!(ls.contains("music.youtube.com"));
        assert!(!ls.contains("?"));
        let google = r#"{"type":"log","event":"script_init","host":"www.google.com","path":"/sorry/index?continue=x","visibility":"visible"}"#;
        let (gs, force3) = ipc_summary(google).unwrap();
        assert!(force3);
        assert_eq!(
            gs,
            "page_event event=google_sorry_blocked host=www.google.com path=/sorry/index"
        );
        assert!(!gs.contains('?'));
        println!("IPC_SUMMARY secrets_redacted=true google_sorry=true PASS");
    }

    #[cfg(feature = "dev-fixtures")]
    #[test]
    fn fixture_config_args_contain_fixture_flag() {
        let cfg = BridgeConfig {
            url: None,
            fixture: true,
            relay_addr: "127.0.0.1:12345".parse().unwrap(),
            visible: false,
            profile_dir: None,
        };
        assert!(cfg.to_args().contains(&"--bridge-fixture".to_string()));
    }
}
