//! Kordwin sidecar service (P8-R1): stdio NDJSON JSON-RPC 2.0 backend for the
//! Compose Multiplatform UI.
//!
//! stdout is reserved exclusively for JSON-RPC frames (UTF-8, one JSON object
//! per LF-terminated line). Diagnostics/logs go through the existing rolling
//! log file; stderr is owned by the parent UI launcher (sidecar-stderr.log).
//! The service reuses existing boot/store/proxy/ytm-api/ytm-auth/engine/Rust
//! player bridge logic — no mock/fixture fallback exists in production.

use crate::player::RealBridgeBackend;
use kordwin_core::cred::CredStore;
use kordwin_core::events::EventBus;
use kordwin_engine::controller::PlayerController;
use kordwin_engine::queue::{QueueOp, QueueState, RepeatMode, TrackRef};
use kordwin_proxy::runtime::ProxyRuntime;
use kordwin_proxy::{Egress, EgressManager, ProxyConfig, ProxyMode};
use kordwin_store::Store;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use ytm_api::image_cache::{cache_key, url_host_for_log, ImageCache, ThumbSize};
use ytm_api::{ApiError, ClientConfig, LibraryPage, SearchResults, TrackItem, YtmClient};

pub const PROTOCOL_VERSION: &str = "1.0";
const STATE_NOTIFY_INTERVAL: Duration = Duration::from_millis(200);

pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// JSON-RPC protocol frame writer. stdout is shared behind a mutex so
/// notifications and responses never interleave within a line.
pub struct ProtocolWriter {
    sink: Mutex<Sink>,
}

enum Sink {
    Stdout,
    Buffer(Vec<u8>),
}

impl ProtocolWriter {
    pub fn stdout() -> Self {
        Self {
            sink: Mutex::new(Sink::Stdout),
        }
    }

    pub fn buffer() -> Self {
        Self {
            sink: Mutex::new(Sink::Buffer(Vec::new())),
        }
    }

    pub fn buffered(&self) -> String {
        let g = self.sink.lock().unwrap();
        match &*g {
            Sink::Buffer(b) => String::from_utf8_lossy(b).to_string(),
            Sink::Stdout => String::new(),
        }
    }

    pub fn send(&self, value: &Value) -> anyhow::Result<()> {
        let mut g = self
            .sink
            .lock()
            .map_err(|_| anyhow::anyhow!("writer mutex poisoned"))?;
        match &mut *g {
            Sink::Stdout => {
                let mut out = std::io::stdout().lock();
                serde_json::to_writer(&mut out, value)?;
                out.write_all(b"\n")?;
                out.flush()?;
            }
            Sink::Buffer(buf) => {
                serde_json::to_writer(&mut *buf, value)?;
                buf.push(b'\n');
            }
        }
        Ok(())
    }

    pub fn send_response_ok(&self, id: &Value, result: Value) {
        let _ = self.send(&json!({"jsonrpc":"2.0","id":id,"result":result}));
    }

    pub fn send_response_err(&self, id: &Value, err: RpcError) {
        let _ = self.send(&json!({
            "jsonrpc":"2.0","id":id,
            "error":{"code":err.code,"message":err.message}
        }));
    }

    pub fn notify(&self, method: &str, params: Value) {
        let _ = self.send(&json!({"jsonrpc":"2.0","method":method,"params":params}));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AuthState {
    Anonymous,
    Authenticated,
    Expired,
}

impl AuthState {
    fn as_str(self) -> &'static str {
        match self {
            AuthState::Anonymous => "anonymous",
            AuthState::Authenticated => "authenticated",
            AuthState::Expired => "expired",
        }
    }
}

struct Session {
    state: AuthState,
    cookie_header: Option<String>,
    sapisid: Option<String>,
}

pub struct SidecarService {
    pub data_dir: PathBuf,
    pub log_path: Option<PathBuf>,
    writer: Arc<ProtocolWriter>,
    // Keep the single-instance lock and process runtime alive for the whole
    // sidecar lifetime. Fields are dropped top-to-bottom: player first so the
    // hidden WebView2 bridge is killed before the proxy runtime stops.
    player: Mutex<PlayerController>,
    _runtime: Option<ProxyRuntime>,
    handle: tokio::runtime::Handle,
    manager: Arc<EgressManager>,
    store: Option<Arc<Store>>,
    image_cache: Option<ImageCache>,
    session: Mutex<Session>,
    visitor_data: Mutex<Option<String>>,
    library_cache: Mutex<Option<LibraryPage>>,
    library_refresh_inflight: AtomicBool,
    volume: Mutex<f32>,
    muted: AtomicBool,
    login_open: AtomicBool,
    _instance_lock: Option<kordwin_core::instance::InstanceLock>,
    _creds: Arc<dyn CredStore>,
}

impl SidecarService {
    pub fn new(data_dir: PathBuf) -> anyhow::Result<Arc<Self>> {
        let writer = Arc::new(ProtocolWriter::stdout());
        Self::new_with_writer(data_dir, writer)
    }

    pub fn new_with_writer(
        data_dir: PathBuf,
        writer: Arc<ProtocolWriter>,
    ) -> anyhow::Result<Arc<Self>> {
        // Keep log initialization in boot(); stdout is never used for logging.
        let boot = crate::boot::boot(data_dir.clone());
        if boot.instance_lock.is_none() {
            anyhow::bail!("another Kordwin instance is already running");
        }
        let creds: Arc<dyn CredStore> =
            Arc::from(kordwin_platform_win::default_cred_store(&data_dir));
        let runtime = ProxyRuntime::new(2)?;
        let handle = runtime.handle();
        let system = kordwin_platform_win::system_proxy_snapshot();
        let initial_cfg = boot.proxy_doc.proxy.clone();
        let egress = Egress::build(initial_cfg.clone(), creds.as_ref(), system.clone(), 1)
            .unwrap_or_else(|e| {
                log::warn!(
                    "sidecar initial egress build failed ({e}); using default direct egress"
                );
                Egress::build(ProxyConfig::default(), creds.as_ref(), system.clone(), 1)
                    .expect("default egress must build")
            });
        let manager = Arc::new(EgressManager::new(egress, system));
        if initial_cfg.mode != ProxyMode::Direct {
            let _guard = handle.enter();
            if let Err(e) = manager.apply(initial_cfg.clone(), creds.as_ref()) {
                log::warn!("sidecar initial proxy apply failed: {e}");
            }
        }
        let store = boot.store.clone();
        let image_cache = store
            .as_ref()
            .map(|s| ImageCache::new(manager.snapshot(), s.clone(), data_dir.join("images")));
        let (session_state, cookie_header, sapisid) =
            if boot.session_sapisid.is_some() && boot.session_cookie_header.is_some() {
                (
                    AuthState::Authenticated,
                    boot.session_cookie_header.clone(),
                    boot.session_sapisid.clone(),
                )
            } else {
                (
                    AuthState::Anonymous,
                    boot.session_cookie_header.clone(),
                    boot.session_sapisid.clone(),
                )
            };
        let player = {
            let manager_for_backend = manager.clone();
            let data_dir_for_backend = data_dir.clone();
            PlayerController::new(
                Box::new(RealBridgeBackend::new(
                    manager_for_backend,
                    &data_dir_for_backend,
                )),
                EventBus::new(),
            )
        };
        let library_cache = Mutex::new(boot.cached_library.map(|(p, _)| p));
        let visitor_data = Mutex::new(boot.visitor_data.clone());
        let svc = Arc::new(Self {
            data_dir,
            log_path: boot.log_path,
            writer,
            player: Mutex::new(player),
            _runtime: Some(runtime),
            handle,
            manager,
            store,
            image_cache,
            session: Mutex::new(Session {
                state: session_state,
                cookie_header,
                sapisid,
            }),
            visitor_data,
            library_cache,
            library_refresh_inflight: AtomicBool::new(false),
            volume: Mutex::new(0.8),
            muted: AtomicBool::new(false),
            login_open: AtomicBool::new(false),
            _instance_lock: boot.instance_lock,
            _creds: creds,
        });
        // Start from a clean queue volume matching the existing UI default.
        if let Ok(mut p) = svc.player.lock() {
            p.set_volume(0.8);
        }
        // P7-F1d behavior: after session restore, refresh stale/missing library.
        let needs_refresh = {
            let state = svc.auth_state();
            let cache = svc.library_cache.lock().unwrap().clone();
            state == AuthState::Authenticated
                && cache
                    .as_ref()
                    .map(crate::boot::library_cache_needs_refresh)
                    .unwrap_or(true)
        };
        if needs_refresh {
            svc.spawn_library_refresh();
        }
        Ok(svc)
    }

    pub fn writer(&self) -> Arc<ProtocolWriter> {
        self.writer.clone()
    }

    fn auth_state(&self) -> AuthState {
        self.session.lock().unwrap().state
    }

    fn set_auth_state(&self, state: AuthState) {
        let mut s = self.session.lock().unwrap();
        s.state = state;
        if state != AuthState::Authenticated {
            s.cookie_header = None;
            s.sapisid = None;
        }
    }

    fn notify_auth_changed(&self) {
        let state = self.auth_state().as_str();
        self.writer.notify("auth.changed", json!({"state": state}));
    }

    /// Reload cookies from the platform cookie store and update auth state.
    fn reload_session_from_store(&self) -> AuthState {
        let previous = self.auth_state();
        let loaded = kordwin_ytm_auth::default_store(&self.data_dir)
            .ok()
            .and_then(|cs| cs.load().ok());
        let Some(jar) = loaded else {
            return previous;
        };
        let header = jar.export_for_domain("music.youtube.com");
        let sapisid = jar
            .value("music.youtube.com", "SAPISID")
            .map(|s| s.to_string());
        if !header.is_empty() && sapisid.is_some() {
            let mut s = self.session.lock().unwrap();
            s.state = AuthState::Authenticated;
            s.cookie_header = Some(header);
            s.sapisid = sapisid;
            AuthState::Authenticated
        } else {
            let next = if previous == AuthState::Expired {
                AuthState::Expired
            } else {
                AuthState::Anonymous
            };
            let mut s = self.session.lock().unwrap();
            s.state = next;
            s.cookie_header = None;
            s.sapisid = None;
            next
        }
    }

    fn make_client(&self) -> YtmClient {
        let egress = self.manager.snapshot();
        let cfg = ClientConfig {
            visitor_data: self.visitor_data.lock().unwrap().clone(),
            ..Default::default()
        };
        let mut client = YtmClient::new(egress, cfg);
        let sess = self.session.lock().unwrap();
        if sess.state == AuthState::Authenticated {
            if let (Some(cookie), Some(sapisid)) =
                (sess.cookie_header.clone(), sess.sapisid.clone())
            {
                client.set_session(ytm_api::client::Session {
                    cookie_header: cookie,
                    sapisid,
                });
            }
        }
        client
    }

    async fn ensure_visitor(&self, client: &mut YtmClient) -> bool {
        if client.visitor_data().is_some() {
            return true;
        }
        match client.bootstrap_visitor().await {
            Ok(v) => {
                *self.visitor_data.lock().unwrap() = Some(v.clone());
                if let Some(s) = &self.store {
                    let _ = s.set_meta("visitor_data", &v);
                }
                true
            }
            Err(e) => {
                log::warn!("sidecar visitor bootstrap failed kind={}", api_err_kind(&e));
                false
            }
        }
    }

    fn remote_library(&self) -> Result<LibraryPage, ApiError> {
        let client = self.make_client();
        self.handle.block_on(async {
            let mut client = client;
            self.ensure_visitor(&mut client).await;
            client.library().await
        })
    }

    fn handle_library_auth_error(&self, e: &ApiError) -> bool {
        if matches!(e, ApiError::Auth | ApiError::SessionExpired) {
            self.set_auth_state(AuthState::Expired);
            self.notify_auth_changed();
            true
        } else {
            false
        }
    }

    fn store_library(&self, page: LibraryPage) {
        *self.library_cache.lock().unwrap() = Some(page.clone());
        let covers = page
            .playlists
            .iter()
            .filter(|p| !p.thumbnails.is_empty())
            .count();
        log::info!(
            "library loaded: playlists={} liked={} covers={} skipped={}",
            page.playlists.len(),
            page.liked_songs.len(),
            covers,
            page.skipped_renderers
        );
        if let Some(s) = &self.store {
            if let Ok(json) = serde_json::to_string(&page) {
                let _ = s.set_page(crate::boot::LIBRARY_CACHE_KEY, &json, None);
            }
        }
    }

    pub fn spawn_library_refresh(self: &Arc<Self>) {
        if self.library_refresh_inflight.swap(true, Ordering::SeqCst) {
            return;
        }
        let svc = self.clone();
        self.handle.spawn(async move {
            let res = svc.remote_library();
            match res {
                Ok(page) => {
                    svc.store_library(page.clone());
                    svc.writer.notify("library.updated", library_json(&page));
                }
                Err(e) => {
                    log::warn!(
                        "library background refresh failed kind={}",
                        api_err_kind(&e)
                    );
                    if svc.handle_library_auth_error(&e) {
                        log::warn!("library session expired; auth.changed emitted");
                    }
                }
            }
            svc.library_refresh_inflight.store(false, Ordering::SeqCst);
        });
    }

    fn playback_state_json(&self) -> Value {
        let mut player = self.player.lock().unwrap();
        player.poll_backend();
        let core = player.core();
        let track = core.queue.current();
        let state = match core.state {
            QueueState::Idle => "idle",
            QueueState::Loading => "loading",
            QueueState::Playing => "playing",
            QueueState::Paused => "paused",
            QueueState::Buffering => "buffering",
            QueueState::Error => "error",
            QueueState::Stopped => "idle",
        };
        let position_ms = (player.backend_position().unwrap_or(0.0).max(0.0) * 1000.0) as u64;
        let duration_ms = track
            .and_then(|t| t.duration_secs)
            .map(|s| s as u64 * 1000)
            .unwrap_or(0);
        let volume = ((*self.volume.lock().unwrap() as f64) * 1000.0).round() / 1000.0;
        let error = core.last_error().map(|s| {
            s.replace(['\r', '\n'], " ")
                .chars()
                .take(400)
                .collect::<String>()
        });
        json!({
            "state": state,
            "video_id": track.map(|t| t.video_id.clone()),
            "title": track.map(|t| t.title.clone()).unwrap_or_default(),
            "artist": track.map(|t| t.artists.clone()).unwrap_or_default(),
            "cover_url": track.and_then(|t| t.thumb_url.clone()),
            "duration_ms": duration_ms,
            "position_ms": position_ms,
            "volume": volume,
            "muted": self.muted.load(Ordering::Relaxed),
            "error": error,
            "queue_index": core.queue.pos,
            "queue_len": core.queue.len(),
        })
    }

    fn notify_playback_state(&self) {
        let state = self.playback_state_json();
        self.writer.notify("playback.state", state);
    }

    pub fn shutdown(&self) {
        log::info!("sidecar shutdown requested");
        if let Ok(mut p) = self.player.lock() {
            p.shutdown_backend();
        }
    }

    pub fn dispatch(self: &Arc<Self>, req: &Value) -> Value {
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let idle = || Value::Null;
        let method = match req.get("method").and_then(Value::as_str) {
            Some(m) => m,
            None => {
                return error_frame(&id, RpcError::new(-32600, "invalid_request"));
            }
        };
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        if req.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return error_frame(&id, RpcError::new(-32600, "invalid_request"));
        }
        let res = self.handle_method(method, &params);
        match res {
            Ok(result) => json!({
                "jsonrpc":"2.0","id": if id.is_null() { idle() } else { id },"result": result
            }),
            Err(err) => error_frame(&id, err),
        }
    }

    fn handle_method(self: &Arc<Self>, method: &str, params: &Value) -> Result<Value, RpcError> {
        match method {
            "app.hello" => Ok(json!({
                "protocol_version": PROTOCOL_VERSION,
                "app_version": env!("CARGO_PKG_VERSION"),
                "stage": crate::APP_STAGE,
                "build_id": crate::build_id(),
                "data_dir": self.data_dir.to_string_lossy(),
                "logs": {
                    "kordwin": self.data_dir.join("logs").join("kordwin.log").to_string_lossy(),
                    "bridge": self.data_dir.join("logs").join("bridge.log").to_string_lossy(),
                },
                "capabilities": ["auth","library","cover","search","detail","home","explore","playback","diag","self_test"]
            })),
            "app.ping" => Ok(json!({"ok": true})),
            "auth.status" => Ok(json!({"state": self.auth_state().as_str()})),
            "auth.login_open" => self.method_login_open(),
            "library.get" => self.method_library_get(),
            "media.cover" => self.method_media_cover(params),
            "search.query" => self.method_search(params),
            "detail.get" => self.method_detail(params),
            "home.get" => self.method_home(),
            "explore.get" => self.method_explore(params),
            "playback.play_tracks" => self.method_playback_play_tracks(params),
            "playback.load" => self.method_playback_load(params),
            "playback.play_pause" => self.method_playback_op(QueueOp::PlayPause),
            "playback.next" => self.method_playback_op(QueueOp::Next),
            "playback.prev" => self.method_playback_op(QueueOp::Prev),
            "playback.seek" => {
                let secs = params
                    .get("seconds")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| RpcError::new(-32602, "invalid_params:seconds"))?;
                if !secs.is_finite() || secs < 0.0 {
                    return Err(RpcError::new(-32602, "invalid_params:seconds"));
                }
                self.method_playback_op(QueueOp::Seek(secs))
            }
            "playback.set_volume" => {
                let volume = params
                    .get("volume")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| RpcError::new(-32602, "invalid_params:volume"))?;
                if !volume.is_finite() {
                    return Err(RpcError::new(-32602, "invalid_params:volume"));
                }
                let v = (volume as f32).clamp(0.0, 1.0);
                *self.volume.lock().unwrap() = v;
                self.player.lock().unwrap().set_volume(v);
                Ok(json!({"volume": v}))
            }
            "playback.set_muted" => {
                let muted = params
                    .get("muted")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| RpcError::new(-32602, "invalid_params:muted"))?;
                self.muted.store(muted, Ordering::Relaxed);
                self.player.lock().unwrap().set_muted(muted);
                Ok(json!({"muted": muted}))
            }
            "playback.get_state" => Ok(self.playback_state_json()),
            "diag.export" => self.method_diag_export(),
            other => Err(RpcError::new(-32601, format!("method_not_found:{other}"))),
        }
    }

    fn method_login_open(self: &Arc<Self>) -> Result<Value, RpcError> {
        if self.login_open.swap(true, Ordering::SeqCst) {
            return Err(RpcError::new(-32004, "login_window_already_open"));
        }
        let result = (|| -> Result<Value, RpcError> {
            let Some(relay) = self.manager.relay_addr() else {
                log::warn!("login window not opened: local relay not ready");
                return Err(RpcError::new(
                    -32003,
                    "relay_not_configured: 本地中继未就绪。下一步：设置手动代理并保存后重试。",
                ));
            };
            // Release the hidden bridge's shared WebView2 profile first.
            if let Ok(mut p) = self.player.lock() {
                p.shutdown_backend();
            }
            let store = kordwin_ytm_auth::default_store(&self.data_dir)
                .map_err(|_| RpcError::new(-32004, "cookie_store_unavailable"))?;
            let store: Arc<dyn kordwin_ytm_auth::CookieStore> = Arc::from(store);
            let opts = kordwin_ytm_auth::login_window::LoginOptions {
                profile_dir: kordwin_ytm_auth::login_window::webview_profile_dir(&self.data_dir),
                proxy_addr: Some(relay),
                ..Default::default()
            };
            log::info!("sidecar opening real login window relay_configured=true");
            match kordwin_ytm_auth::login_window::run_login_window(store, opts) {
                Ok(outcome) => {
                    log::info!("sidecar login window closed outcome={outcome:?}");
                    let state = self.reload_session_from_store();
                    self.notify_auth_changed();
                    if state == AuthState::Authenticated {
                        self.spawn_library_refresh();
                    }
                    Ok(json!({"state": state.as_str()}))
                }
                Err(e) => {
                    log::warn!("sidecar login window failed error={e}");
                    let _state = self.reload_session_from_store();
                    self.notify_auth_changed();
                    Err(RpcError::new(
                        -32004,
                        "login_failed: 登录窗未能完成。下一步：检查本地中继与 WebView2 运行时后重试。",
                    ))
                }
            }
        })();
        self.login_open.store(false, Ordering::SeqCst);
        result
    }

    fn method_library_get(self: &Arc<Self>) -> Result<Value, RpcError> {
        match self.auth_state() {
            AuthState::Anonymous => {
                return Err(RpcError::new(-32001, "not_authenticated"));
            }
            AuthState::Expired => {
                return Err(RpcError::new(-32002, "session_expired"));
            }
            AuthState::Authenticated => {}
        }
        let cached = self.library_cache.lock().unwrap().clone();
        if let Some(page) = cached {
            let stale = crate::boot::library_cache_needs_refresh(&page);
            if stale {
                log::info!("sidecar library cache stale -> background refresh");
                self.spawn_library_refresh();
            }
            return Ok(library_json(&page));
        }
        match self.remote_library() {
            Ok(page) => {
                self.store_library(page.clone());
                Ok(library_json(&page))
            }
            Err(e) => {
                log::warn!("sidecar library get failed kind={}", api_err_kind(&e));
                if self.handle_library_auth_error(&e) {
                    Err(RpcError::new(-32002, "session_expired"))
                } else {
                    Err(RpcError::new(-32020, explain_api(&e)))
                }
            }
        }
    }

    fn method_media_cover(&self, params: &Value) -> Result<Value, RpcError> {
        let url = params
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RpcError::new(-32602, "invalid_params:url"))?;
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(RpcError::new(-32602, "invalid_params:url"));
        }
        let size_s = params.get("size").and_then(Value::as_str).unwrap_or("w226");
        let size = match size_s {
            "w226" => ThumbSize::W226,
            "w60" => ThumbSize::W60,
            _ => return Err(RpcError::new(-32602, "invalid_params:size")),
        };
        let host = url_host_for_log(url);
        let Some(cache) = &self.image_cache else {
            return Err(RpcError::new(
                -32010,
                format!("cover_failed host={host} reason=no_store"),
            ));
        };
        let tiered = cache.tiered(url, size);
        let res = self.handle.block_on(async { cache.load(&tiered).await });
        match res {
            Ok(_) => {
                let path = self
                    .store
                    .as_ref()
                    .and_then(|s| s.get_image(&tiered).ok().flatten())
                    .map(|(p, _, _)| PathBuf::from(p))
                    .unwrap_or_else(|| {
                        self.data_dir
                            .join("images")
                            .join(format!("{}.img", cache_key(&tiered)))
                    });
                let canon_data = std::fs::canonicalize(&self.data_dir).map_err(|_| {
                    RpcError::new(-32010, format!("cover_failed host={host} reason=data_dir"))
                })?;
                let canon_path = std::fs::canonicalize(&path).map_err(|_| {
                    RpcError::new(
                        -32010,
                        format!("cover_failed host={host} reason=missing_file"),
                    )
                })?;
                if !canon_path.starts_with(&canon_data) {
                    return Err(RpcError::new(
                        -32010,
                        format!("cover_failed host={host} reason=outside_data_dir"),
                    ));
                }
                Ok(json!({"path": canon_path.to_string_lossy()}))
            }
            Err(e) => {
                log::warn!("sidecar cover load failed host={host} err={e:?}");
                Err(RpcError::new(
                    -32010,
                    format!("cover_failed host={host} reason=placeholder"),
                ))
            }
        }
    }

    fn method_search(self: &Arc<Self>, params: &Value) -> Result<Value, RpcError> {
        let query = params
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .ok_or_else(|| RpcError::new(-32602, "invalid_params:query"))?
            .chars()
            .take(200)
            .collect::<String>();
        let qlog = query
            .chars()
            .take(80)
            .collect::<String>()
            .replace('\n', " ");
        log::info!("sidecar search request query={qlog}");
        let mut client = self.make_client();
        let res = self.handle.block_on(async {
            self.ensure_visitor(&mut client).await;
            client.search(&query).await
        });
        match res {
            Ok(r) => {
                log::info!(
                    "sidecar search loaded query={qlog} results={} albums={} artists={} songs={}",
                    r.total(),
                    r.albums.len(),
                    r.artists.len(),
                    r.songs.len()
                );
                Ok(search_json(&r))
            }
            Err(e) => {
                log::warn!("sidecar search failed kind={}", api_err_kind(&e));
                if self.handle_library_auth_error(&e) {
                    Err(RpcError::new(-32002, "session_expired"))
                } else {
                    Err(RpcError::new(-32020, explain_api(&e)))
                }
            }
        }
    }

    fn method_detail(self: &Arc<Self>, params: &Value) -> Result<Value, RpcError> {
        let kind = params
            .get("kind")
            .and_then(Value::as_str)
            .map(|s| s.to_ascii_lowercase())
            .ok_or_else(|| RpcError::new(-32602, "invalid_params:kind"))?;
        let id = params
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RpcError::new(-32602, "invalid_params:id"))?
            .to_string();
        let id_log = id.chars().take(80).collect::<String>();
        log::info!("sidecar detail request kind={kind} id={id_log}");
        let mut client = self.make_client();
        let res: Result<Value, ApiError> = self.handle.block_on(async {
            self.ensure_visitor(&mut client).await;
            match kind.as_str() {
                "album" => {
                    let a = client.album(&id).await?;
                    if a.tracks.is_empty() {
                        return Err(ApiError::Parse("专辑详情未返回曲目".into()));
                    }
                    Ok(album_json(&a))
                }
                "playlist" => {
                    let p = client.playlist(&id).await?;
                    Ok(playlist_json(&p))
                }
                "artist" => {
                    let a = client.artist(&id).await?;
                    Ok(artist_json(&a))
                }
                "track" => {
                    let t = client.track(&id).await?;
                    Ok(track_detail_json(&t))
                }
                _ => Err(ApiError::Parse("unsupported_detail_kind".into())),
            }
        });
        match res {
            Ok(v) => Ok(v),
            Err(e) => {
                log::warn!(
                    "sidecar detail failed kind={kind} id={id_log} kind_err={}",
                    api_err_kind(&e)
                );
                if matches!(kind.as_str(), "album" | "playlist" | "artist" | "track")
                    && e == ApiError::Parse("unsupported_detail_kind".into())
                {
                    return Err(RpcError::new(-32602, "invalid_params:kind"));
                }
                if self.handle_library_auth_error(&e) {
                    Err(RpcError::new(-32002, "session_expired"))
                } else {
                    Err(RpcError::new(-32020, explain_api(&e)))
                }
            }
        }
    }

    fn method_home(self: &Arc<Self>) -> Result<Value, RpcError> {
        let mut client = self.make_client();
        let res = self.handle.block_on(async {
            self.ensure_visitor(&mut client).await;
            client.browse_home().await
        });
        match res {
            Ok(page) => {
                log::info!(
                    "sidecar home loaded sections={} items={}",
                    page.sections.len(),
                    page.total_items()
                );
                if let Some(s) = &self.store {
                    if let Ok(json) = serde_json::to_string(&page) {
                        let _ = s.set_page(crate::boot::HOME_CACHE_KEY, &json, None);
                    }
                }
                Ok(home_json("首页", None, &page))
            }
            Err(e) => {
                log::warn!("sidecar home failed kind={}", api_err_kind(&e));
                if self.handle_library_auth_error(&e) {
                    Err(RpcError::new(-32002, "session_expired"))
                } else {
                    Err(RpcError::new(-32020, explain_api(&e)))
                }
            }
        }
    }

    fn method_explore(self: &Arc<Self>, params: &Value) -> Result<Value, RpcError> {
        let browse_id = params
            .get("browse_id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let params_enc = params
            .get("params")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let title_in = params
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("探索")
            .to_string();
        let mut client = self.make_client();
        let res = self.handle.block_on(async {
            self.ensure_visitor(&mut client).await;
            match &browse_id {
                Some(b) => client.explore_browse(b, params_enc.as_deref()).await,
                None => client.browse_explore().await,
            }
        });
        match res {
            Ok(page) => {
                log::info!(
                    "sidecar explore loaded browse_id={} sections={} items={}",
                    browse_id.as_deref().unwrap_or("FEmusic_explore"),
                    page.sections.len(),
                    page.total_items()
                );
                Ok(home_json(&title_in, browse_id.as_deref(), &page))
            }
            Err(e) => {
                log::warn!("sidecar explore failed kind={}", api_err_kind(&e));
                if self.handle_library_auth_error(&e) {
                    Err(RpcError::new(-32002, "session_expired"))
                } else {
                    Err(RpcError::new(-32020, explain_api(&e)))
                }
            }
        }
    }

    fn track_from_json(v: &Value) -> Result<TrackRef, RpcError> {
        let video_id = v
            .get("video_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RpcError::new(-32602, "invalid_params:track.video_id"))?
            .to_string();
        let title = v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let artist = v
            .get("artist")
            .or_else(|| v.get("artists"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let duration = v
            .get("duration_s")
            .or_else(|| v.get("duration_secs"))
            .and_then(Value::as_u64)
            .map(|d| d as u32);
        let cover = v
            .get("cover_url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Ok(TrackRef::new(&video_id, &title, &artist, duration).with_thumb(cover))
    }

    fn method_playback_play_tracks(self: &Arc<Self>, params: &Value) -> Result<Value, RpcError> {
        let arr = params
            .get("tracks")
            .and_then(Value::as_array)
            .ok_or_else(|| RpcError::new(-32602, "invalid_params:tracks"))?;
        if arr.is_empty() {
            return Err(RpcError::new(-32602, "invalid_params:tracks"));
        }
        let tracks: Vec<TrackRef> = arr
            .iter()
            .map(Self::track_from_json)
            .collect::<Result<_, _>>()?;
        let start = params
            .get("start_index")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let start = start.min(tracks.len() - 1);
        let vol = *self.volume.lock().unwrap();
        {
            let mut p = self.player.lock().unwrap();
            let _ = p.handle_op(QueueOp::Stop);
            p.core_mut()
                .restore_queue(tracks, None, false, RepeatMode::Off, Some(vol));
            p.handle_op(QueueOp::Play { index: Some(start) })
                .map_err(|e| RpcError::new(-32030, format!("playback_error:{}", e.0)))?;
            if self.muted.load(Ordering::Relaxed) {
                p.set_muted(true);
            }
        }
        Ok(self.playback_state_json())
    }

    fn method_playback_load(self: &Arc<Self>, params: &Value) -> Result<Value, RpcError> {
        let track = Self::track_from_json(params)?;
        let vol = *self.volume.lock().unwrap();
        {
            let mut p = self.player.lock().unwrap();
            let _ = p.handle_op(QueueOp::Stop);
            p.core_mut()
                .restore_queue(vec![track], None, false, RepeatMode::Off, Some(vol));
            p.handle_op(QueueOp::Play { index: Some(0) })
                .map_err(|e| RpcError::new(-32030, format!("playback_error:{}", e.0)))?;
            if self.muted.load(Ordering::Relaxed) {
                p.set_muted(true);
            }
        }
        Ok(self.playback_state_json())
    }

    fn method_playback_op(self: &Arc<Self>, op: QueueOp) -> Result<Value, RpcError> {
        {
            let mut p = self.player.lock().unwrap();
            let st = p.state();
            match op {
                QueueOp::PlayPause
                    if matches!(
                        st,
                        QueueState::Loading
                            | QueueState::Buffering
                            | QueueState::Idle
                            | QueueState::Stopped
                    ) =>
                {
                    // Ignore a toggle while loading/idle: UI only toggles Playing/Paused/Error.
                }
                _ => {
                    p.handle_op(op)
                        .map_err(|e| RpcError::new(-32030, format!("playback_error:{}", e.0)))?;
                }
            }
        }
        Ok(self.playback_state_json())
    }

    fn method_diag_export(&self) -> Result<Value, RpcError> {
        let out = crate::diag::default_export_path(&self.data_dir);
        match crate::diag::export_diagnostics(&self.data_dir, &out, None) {
            Ok(sum) => {
                log::info!(
                    "sidecar diagnostics exported path={} bytes={} files={}",
                    sum.zip_path.display(),
                    sum.bytes,
                    sum.files.len()
                );
                let report = self.data_dir.join("logs").join("self-test-report.txt");
                Ok(json!({
                    "zip_path": sum.zip_path.to_string_lossy(),
                    "report_path": if report.is_file() { Some(report.to_string_lossy().to_string()) } else { None },
                    "bytes": sum.bytes,
                    "files": sum.files.len()
                }))
            }
            Err(e) => {
                log::error!("sidecar diagnostics export failed: {e:#}");
                Err(RpcError::new(-32040, "diagnostics_export_failed"))
            }
        }
    }

    /// Background tick: poll backend events and push throttled playback.state notifications.
    pub fn tick_notifications(&self) {
        self.notify_playback_state();
    }
}

fn error_frame(id: &Value, err: RpcError) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":err.code,"message":err.message}})
}

fn api_err_kind(e: &ApiError) -> &'static str {
    match e {
        ApiError::Network(_) => "network",
        ApiError::Http(_) => "http",
        ApiError::Auth => "auth",
        ApiError::Parse(_) => "parse",
        ApiError::SessionExpired => "session_expired",
    }
}

fn explain_api(e: &ApiError) -> String {
    let (reason, suggestion) = ytm_api::error::explain_error(e);
    format!("{reason} {suggestion}")
}

fn cover_url_of(item: &TrackItem) -> Option<String> {
    item.best_thumbnail().map(|t| t.url.clone())
}

fn classify_item(item: &TrackItem) -> &'static str {
    if let Some(id) = item.browse_id.as_deref() {
        if id.starts_with("FEmusic_") {
            return "explore_category";
        }
        if id.starts_with("MPRE") {
            return "album";
        }
        if id.starts_with("VL") {
            return "playlist";
        }
        if id.starts_with("UC") {
            return "artist";
        }
    }
    let p = item.page_type.as_deref().unwrap_or("");
    if p.contains("MOOD") {
        "explore_category"
    } else if p.contains("ALBUM") {
        "album"
    } else if p.contains("ARTIST") || p.contains("USER_CHANNEL") {
        "artist"
    } else if p.contains("PLAYLIST") {
        "playlist"
    } else if item.video_id.is_some() && item.browse_id.is_none() {
        "track"
    } else if item.browse_id.is_some() {
        "playlist"
    } else {
        "unknown"
    }
}

fn track_json(item: &TrackItem) -> Value {
    let kind = classify_item(item);
    let id = item
        .browse_id
        .as_deref()
        .or(item.video_id.as_deref())
        .unwrap_or("");
    let cover = cover_url_of(item);
    json!({
        "id": id,
        "kind": kind,
        "browse_id": item.browse_id,
        "video_id": item.video_id,
        "title": item.title,
        "subtitle": item.subtitle_text(),
        "artist": item.artists.join(", "),
        "duration_s": item.duration_secs,
        "cover_url": cover,
        "thumbnails": item.thumbnails.iter().map(|t| json!({
            "url": t.url, "width": t.width, "height": t.height
        })).collect::<Vec<_>>(),
        "params": item.params,
        "page_type": item.page_type,
        "icon": item.icon,
    })
}

fn liked_track_json(item: &TrackItem) -> Option<Value> {
    let vid = item.video_id.as_deref()?;
    Some(json!({
        "video_id": vid,
        "title": item.title,
        "artist": if item.artists.is_empty() { item.subtitle_text() } else { item.artists.join(", ") },
        "duration_s": item.duration_secs,
        "cover_url": cover_url_of(item),
        "kind": "track",
        "id": vid,
    }))
}

fn library_json(page: &LibraryPage) -> Value {
    json!({
        "playlists": page.playlists.iter().map(track_json).collect::<Vec<_>>(),
        "liked_songs": page.liked_songs.iter().filter_map(liked_track_json).collect::<Vec<_>>(),
        "albums": page.albums.iter().map(track_json).collect::<Vec<_>>(),
        "artists": page.artists.iter().map(track_json).collect::<Vec<_>>(),
        "songs": page.songs.iter().map(track_json).collect::<Vec<_>>(),
        "skipped_renderers": page.skipped_renderers,
    })
}

fn search_json(r: &SearchResults) -> Value {
    json!({
        "top": r.top_result.as_ref().map(track_json),
        "albums": r.albums.iter().map(track_json).collect::<Vec<_>>(),
        "artists": r.artists.iter().map(track_json).collect::<Vec<_>>(),
        "playlists": r.playlists.iter().map(track_json).collect::<Vec<_>>(),
        "songs": r.songs.iter().map(track_json).collect::<Vec<_>>(),
        "videos": r.videos.iter().map(track_json).collect::<Vec<_>>(),
        "skipped_unknown": r.skipped_unknown,
    })
}

fn home_json(title: &str, browse_id: Option<&str>, page: &ytm_api::HomePage) -> Value {
    json!({
        "title": title,
        "browse_id": browse_id,
        "sections": page.sections.iter().map(|sec| json!({
            "title": sec.title,
            "shelf_kind": format!("{:?}", sec.shelf_kind).to_ascii_lowercase(),
            "items": sec.items.iter().map(track_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "skipped_renderers": page.skipped_renderers,
    })
}

fn album_json(a: &ytm_api::AlbumDetail) -> Value {
    let tracks: Vec<Value> = a.tracks.iter().map(track_json).collect();
    let play_all: Vec<String> = a.tracks.iter().filter_map(|t| t.video_id.clone()).collect();
    json!({
        "kind": "album",
        "id": a.browse_id,
        "title": a.title,
        "subtitle": if a.subtitle.is_empty() { &a.artist } else { &a.subtitle },
        "description": null,
        "cover_url": a.thumbnails.iter().max_by_key(|t| t.width.unwrap_or(0) * t.height.unwrap_or(0)).map(|t| t.url.clone()),
        "track_count": a.track_count,
        "tracks": tracks,
        "play_all_video_ids": play_all,
    })
}

fn playlist_json(p: &ytm_api::PlaylistDetail) -> Value {
    let tracks: Vec<Value> = p.tracks.iter().map(track_json).collect();
    let play_all: Vec<String> = p.tracks.iter().filter_map(|t| t.video_id.clone()).collect();
    json!({
        "kind": "playlist",
        "id": p.browse_id,
        "title": p.title,
        "subtitle": p.subtitle,
        "description": p.description,
        "cover_url": p.thumbnails.iter().max_by_key(|t| t.width.unwrap_or(0) * t.height.unwrap_or(0)).map(|t| t.url.clone()),
        "track_count": p.track_count,
        "tracks": tracks,
        "play_all_video_ids": play_all,
    })
}

fn artist_json(a: &ytm_api::ArtistDetail) -> Value {
    let tracks: Vec<Value> = a.top_songs.iter().map(track_json).collect();
    let play_all: Vec<String> = a
        .top_songs
        .iter()
        .filter_map(|t| t.video_id.clone())
        .collect();
    json!({
        "kind": "artist",
        "id": a.browse_id,
        "title": a.name,
        "subtitle": "艺人",
        "description": null,
        "cover_url": a.thumbnails.iter().max_by_key(|t| t.width.unwrap_or(0) * t.height.unwrap_or(0)).map(|t| t.url.clone()),
        "tracks": tracks,
        "albums": a.albums.iter().map(track_json).collect::<Vec<_>>(),
        "singles": a.singles.iter().map(track_json).collect::<Vec<_>>(),
        "playlists": a.playlists.iter().map(track_json).collect::<Vec<_>>(),
        "play_all_video_ids": play_all,
    })
}

fn track_detail_json(t: &ytm_api::TrackDetail) -> Value {
    let cover = t
        .thumbnails
        .iter()
        .max_by_key(|x| x.width.unwrap_or(0) * x.height.unwrap_or(0))
        .map(|x| x.url.clone());
    let track = json!({
        "id": t.video_id,
        "kind": "track",
        "video_id": t.video_id,
        "title": t.title,
        "artist": t.artists,
        "subtitle": t.artists,
        "duration_s": t.duration_secs,
        "cover_url": cover,
    });
    json!({
        "kind": "track",
        "id": t.video_id,
        "title": t.title,
        "subtitle": t.artists,
        "description": t.album,
        "cover_url": cover,
        "tracks": [track],
        "play_all_video_ids": [t.video_id],
    })
}

/// Start the sidecar: stdin NDJSON requests, stdout NDJSON responses/notifications.
pub fn run(data_dir: PathBuf) -> anyhow::Result<()> {
    let svc = SidecarService::new(data_dir)?;
    log::info!(
        "kordwin-sidecar starting stage={} build={} protocol={}",
        crate::APP_STAGE,
        crate::build_id(),
        PROTOCOL_VERSION
    );
    let stop = Arc::new((Mutex::new(false), Condvar::new()));
    // Ticker thread: poll backend + push playback.state notifications (~200ms).
    {
        let svc_tick = svc.clone();
        let stop_tick = stop.clone();
        std::thread::Builder::new()
            .name("sidecar-ticker".into())
            .spawn(move || loop {
                let (lock, cv) = &*stop_tick;
                let done = *lock.lock().unwrap();
                if done {
                    break;
                }
                svc_tick.tick_notifications();
                let (g, _) = cv
                    .wait_timeout_while(lock.lock().unwrap(), STATE_NOTIFY_INTERVAL, |done| !*done)
                    .unwrap();
                if *g {
                    break;
                }
            })
            .ok();
    }
    let stdin = std::io::stdin();
    let mut reader = std::io::BufReader::new(stdin.lock());
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                let _ = svc.writer().send(&error_frame(
                    &Value::Null,
                    RpcError::new(-32700, "parse_error"),
                ));
                continue;
            }
        };
        if req.get("method").and_then(Value::as_str) == Some("app.shutdown") {
            let id = req.get("id").cloned().unwrap_or(Value::Null);
            svc.writer().send_response_ok(&id, json!({"ok": true}));
            break;
        }
        let svc_req = svc.clone();
        std::thread::Builder::new()
            .name("sidecar-rpc".into())
            .spawn(move || {
                let resp = svc_req.dispatch(&req);
                let _ = svc_req.writer().send(&resp);
            })
            .ok();
    }
    {
        let (lock, cv) = &*stop;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    // Give in-flight response writes a brief moment before tearing down bridge.
    std::thread::sleep(Duration::from_millis(50));
    svc.shutdown();
    log::info!("kordwin-sidecar stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-sidecar-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn svc(tag: &str) -> (Arc<SidecarService>, Arc<ProtocolWriter>, PathBuf) {
        let dir = temp_dir(tag);
        let writer = Arc::new(ProtocolWriter::buffer());
        let service = SidecarService::new_with_writer(dir.clone(), writer.clone()).unwrap();
        (service, writer, dir)
    }

    #[test]
    fn hello_and_auth_and_unknown_method() {
        let (service, writer, dir) = svc("hello");
        let hello =
            service.dispatch(&json!({"jsonrpc":"2.0","id":1,"method":"app.hello","params":{}}));
        assert_eq!(hello["id"], 1);
        assert_eq!(hello["result"]["protocol_version"], "1.0");
        assert_eq!(hello["result"]["stage"], crate::APP_STAGE);
        assert!(hello["result"]["data_dir"]
            .as_str()
            .unwrap()
            .contains("kordwin-sidecar-hello"));
        let auth = service.dispatch(&json!({"jsonrpc":"2.0","id":2,"method":"auth.status"}));
        assert_eq!(auth["result"]["state"], "anonymous");
        let unknown = service.dispatch(&json!({"jsonrpc":"2.0","id":3,"method":"nope"}));
        assert_eq!(unknown["error"]["code"], -32601);
        let bad = service.dispatch(&json!({"jsonrpc":"1.0","id":4,"method":"app.hello"}));
        assert_eq!(bad["error"]["code"], -32600);
        let library = service.dispatch(&json!({"jsonrpc":"2.0","id":5,"method":"library.get"}));
        assert_eq!(library["error"]["code"], -32001);
        let cover = service.dispatch(&json!({"jsonrpc":"2.0","id":6,"method":"media.cover","params":{"url":"https://www.gstatic.com/x.png","size":"w226"}}));
        assert!(cover["error"]["code"] == -32010 || cover["error"]["code"] == -32002);
        let notes = writer.buffered();
        assert!(
            notes.is_empty(),
            "no unsolicited notifications yet: {notes}"
        );
        drop(service);
        let _ = std::fs::remove_dir_all(dir);
        println!(
            "SIDECAR_ROUTER hello=true auth=anonymous unknown=-32601 library_anonymous=-32001 PASS"
        );
    }

    #[test]
    fn playback_state_idle_shape_and_notification() {
        let (service, writer, dir) = svc("playback");
        let st = service.dispatch(&json!({"jsonrpc":"2.0","id":1,"method":"playback.get_state"}));
        assert_eq!(st["result"]["state"], "idle");
        assert_eq!(st["result"]["volume"], 0.8);
        assert_eq!(st["result"]["muted"], false);
        service.tick_notifications();
        let out = writer.buffered();
        let line = out.lines().next().expect("notification line");
        let v: Value = serde_json::from_str(line).unwrap();
        assert_eq!(v["method"], "playback.state");
        assert_eq!(v["params"]["state"], "idle");
        assert!(v.get("id").is_none());
        drop(service);
        let _ = std::fs::remove_dir_all(dir);
        println!("SIDECAR_PLAYBACK state=idle volume=0.8 notification=playback.state PASS");
    }

    #[test]
    fn frame_encoding_always_jsonrpc_and_ids_preserved() {
        let w = ProtocolWriter::buffer();
        w.send_response_ok(&json!("abc"), json!({"k":1}));
        w.send_response_err(&json!(9), RpcError::new(-32601, "nope"));
        w.notify("auth.changed", json!({"state":"anonymous"}));
        let text = w.buffered();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        for l in &lines {
            let v: Value = serde_json::from_str(l).unwrap();
            assert_eq!(v["jsonrpc"], "2.0");
            assert!(l.starts_with('{') && l.ends_with('}'));
        }
        assert_eq!(
            serde_json::from_str::<Value>(lines[0]).unwrap()["id"],
            "abc"
        );
        assert!(serde_json::from_str::<Value>(lines[2])
            .unwrap()
            .get("id")
            .is_none());
        println!("SIDECAR_FRAMES lines=3 all_jsonrpc_2=true ids_preserved=true PASS");
    }

    #[test]
    fn google_size_suffix_host_rule_preserved() {
        assert!(!ytm_api::image_cache::host_supports_google_size_suffix(
            "www.gstatic.com"
        ));
        assert!(ytm_api::image_cache::host_supports_google_size_suffix(
            "lh3.googleusercontent.com"
        ));
        println!("SIDECAR_COVER_HOST gstatic_append=false lh3_append=true PASS");
    }
}
