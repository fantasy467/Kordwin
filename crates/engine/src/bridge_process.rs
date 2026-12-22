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
use crate::bridge_protocol::{BridgeCmd, BridgeState};
use anyhow::{anyhow, Context, Result};
use serde_json::json;
#[cfg(any(test, feature = "dev-fixtures"))]
use std::io::Read;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
#[cfg(any(test, feature = "dev-fixtures"))]
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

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
                                *shared_r.lock().unwrap() = st;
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
    // Linux/X11: the GdkWindow must be REALIZED to provide a raw window
    // handle for wry (P0 spike pattern) — build visible, then hide. A hidden
    // window never steals focus.
    // Windows: build already hidden (visible=false, not focusable) so the
    // WebView2 bridge never steals focus or shows a taskbar button. Linux/X11:
    // the GdkWindow must be REALIZED first to provide a raw handle for wry,
    // then hidden immediately.
    let realize_visible = cfg.visible || !cfg!(windows);
    let window = WindowBuilder::new()
        .with_title("Kordwin Bridge")
        .with_visible(realize_visible)
        .with_focused(cfg.visible)
        .with_focusable(cfg.visible)
        .with_inner_size(tao::dpi::LogicalSize::new(960.0, 540.0))
        .build(&event_loop)
        .context("build bridge window")?;
    if !cfg.visible {
        #[cfg(windows)]
        {
            use tao::platform::windows::WindowExtWindows;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetWindowLongPtrW, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE, SW_HIDE,
                WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            };
            let hwnd = window.hwnd() as windows_sys::Win32::Foundation::HWND;
            unsafe {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as isize;
                let next = (ex | WS_EX_NOACTIVATE as isize | WS_EX_TOOLWINDOW as isize)
                    & !(WS_EX_APPWINDOW as isize);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as _);
                ShowWindow(hwnd, SW_HIDE);
            }
            let _ = window.set_skip_taskbar(true);
        }
        #[cfg(not(windows))]
        {
            window.set_visible(false);
        }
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
                                if page_ready.load(Ordering::Relaxed) {
                                    if cmd_tx.send(cmd).is_err() {
                                        return;
                                    }
                                } else {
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
    let profile_dir = cfg
        .profile_dir
        .clone()
        .unwrap_or_else(|| webview_profile_dir(&kordwin_core::paths::data_dir()));
    let _ = std::fs::create_dir_all(&profile_dir);
    let mut web_context = WebContext::new(Some(profile_dir));

    // IPC → parent stdout (state snapshots) + in-child shared for the ticker.
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_visible(cfg.visible)
        .with_initialization_script(crate::bridge_protocol::bridge_init_script())
        .with_ipc_handler({
            let page_ready = page_ready.clone();
            let backlog = backlog.clone();
            let cmd_tx = cmd_tx.clone();
            move |req: wry::http::Request<String>| {
                let payload = req.body();

                // Child → parent: forward raw IPC JSON lines.
                emit_raw_line(payload);
                // First IPC message = page scripts have run: flush the backlog
                // ONCE (swap prevents re-entry; single drain sends everything).
                if !page_ready.swap(true, Ordering::Relaxed) {
                    let pending: Vec<BridgeCmd> = backlog.lock().unwrap().drain(..).collect();
                    for cmd in pending {
                        let _ = cmd_tx.send(cmd);
                    }
                }
            }
        })
        .with_url(&url);

    // Page traffic through the local relay (P3-B hard requirement).
    let builder = builder.with_proxy_config(wry::ProxyConfig::Socks5(wry::ProxyEndpoint {
        host: cfg.relay_addr.ip().to_string(),
        port: cfg.relay_addr.port().to_string(),
    }));

    let webview = builder.build(&window).context("build bridge webview")?;
    let _keep = (webview, web_context);
    emit_line(&json!({"type":"ready"}));

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        // Drain commands → JS evals on EVERY loop iteration (closure top —
        // works regardless of which tao event variant arrives). recv_timeout
        // keeps the pump CPU-friendly; timeout (3s) is judged by the PARENT.
        while let Ok(cmd) = cmd_rx.recv_timeout(Duration::from_millis(100)) {
            let label = cmd_label(&cmd).to_string();
            let js = cmd_to_js(&cmd);
            if let Err(e) = _keep.0.evaluate_script(&js) {
                emit_line(&json!({"type":"cmd_timeout","cmd":label,"error":format!("{e}")}));
            }
        }
        if cmd_rx.try_recv().is_err() && (matches!(event, tao::event::Event::LoopDestroyed)) {
            // channel closed → child exits with the loop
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
