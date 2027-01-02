//! Application services: SQLite store, proxy Egress, YTM client, covers, diagnostics,
//! auth session and persisted preferences. No secrets are logged.

use crate::audio_config::{self, SessionInfo};
use crate::engine::QueueItem;
use anyhow::{Context, Result};
use kordwin_proxy::config::{ProxyConfigDoc, ProxyMode, Rule, RuleAction};
use kordwin_proxy::system_proxy::SystemProxySnapshot;
use kordwin_proxy::Egress;
use kordwin_store::Store;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ytm_api::image_cache::{ImageCache, ThumbSize};
use ytm_api::{
    AlbumDetail, ArtistDetail, ClientConfig, HomePage, LibraryPage, PlaylistDetail, SearchFilter,
    SearchResults, TrackItem, YtmClient,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}
impl ThemePref {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowPrefs {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

/// Session state machine. Only `Authenticated` (server-validated) is shown as
/// logged in. `LoggingIn` covers either an open login helper or pending server
/// validation after fresh cookies were saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    Anonymous,
    LoggingIn,
    Authenticated,
    Expired,
}

impl SessionStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Anonymous => "未登录（匿名模式）",
            Self::LoggingIn => "登录中…",
            Self::Authenticated => "已登录",
            Self::Expired => "登录已过期，请重新登录",
        }
    }
}

#[derive(Clone)]
struct SessionRuntime {
    /// Credentials loaded from disk for a pending/active login attempt.
    candidate: SessionInfo,
    /// Server-validated credentials; the only ones exposed to API/audio engine.
    active: SessionInfo,
    status: SessionStatus,
    error: Option<String>,
    /// State to restore if the user cancels or times out a re-login.
    pre_login: Option<(SessionStatus, SessionInfo)>,
    busy: bool,
}

enum ValidationOutcome {
    Valid,
    Invalid,
    Indeterminate,
}

#[derive(Clone, Debug, Default)]
pub struct UiContext {
    pub ui_font: String,
    pub source: String,
    pub source_key: String,
    pub dpi_scale: f32,
    pub requested_face: String,
    pub base_weight: u16,
    pub actual_family: String,
    pub installed: bool,
    pub mode: String,
    pub ladder_probe: String,
    pub render_mode: String,
}

struct ValidationRecord {
    outcome: String,
    context: String,
    unix: u64,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

static COVER_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Default)]
pub struct CoverCounters {
    pub requests: std::sync::atomic::AtomicU64,
    pub hits: std::sync::atomic::AtomicU64,
    pub failures: std::sync::atomic::AtomicU64,
}
pub static COVER_STATS: CoverCounters = CoverCounters {
    requests: std::sync::atomic::AtomicU64::new(0),
    hits: std::sync::atomic::AtomicU64::new(0),
    failures: std::sync::atomic::AtomicU64::new(0),
};

/// Unique-temp atomic write with PNG signature validation after write.
pub fn save_png_atomic(buf: &image::RgbaImage, path: &std::path::Path) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent)?;
    let seq = COVER_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".cover-{}-{seq}.tmp.png", std::process::id()));
    let res = (|| -> std::io::Result<()> {
        buf.save_with_format(&tmp, image::ImageFormat::Png)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let bytes = std::fs::read(&tmp)?;
        if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(std::io::Error::other("invalid png signature"));
        }
        let decoded =
            image::load_from_memory(&bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
        if decoded.width() == 0 || decoded.height() == 0 {
            return Err(std::io::Error::other("empty png"));
        }
        // Atomic replace where supported; Windows rename fails if target exists.
        #[cfg(windows)]
        {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
        }
        std::fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

type CoverGate = Arc<(Mutex<Option<Option<PathBuf>>>, std::sync::Condvar)>;

pub struct Services {
    cover_inflight: Mutex<HashMap<String, CoverGate>>,
    pub data_dir: PathBuf,
    pub store: Arc<Store>,
    runtime: Option<tokio::runtime::Runtime>,
    client: Arc<tokio::sync::Mutex<YtmClient>>,
    egress: Arc<tokio::sync::Mutex<Arc<Egress>>>,
    pub image_cache: ImageCache,
    pub proxy_doc: Mutex<ProxyConfigDoc>,
    session: Mutex<SessionRuntime>,
    session_epoch: AtomicU64,
    cover_dir: PathBuf,
    login_helper_job: Mutex<Option<isize>>,
    login_helper_pid: Mutex<Option<u32>>,
    last_validation: Mutex<ValidationRecord>,
    ui_context: Mutex<UiContext>,
    client_base_url: Option<String>,
    lyrics_mem: Mutex<HashMap<String, crate::lyrics::LyricsDoc>>,
}

#[cfg(windows)]
fn create_kill_on_close_job() -> Option<isize> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            CloseHandle(job);
            return None;
        }
        Some(job as isize)
    }
}

#[cfg(windows)]
fn assign_child_to_job(job: isize, child: &std::process::Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
    unsafe { AssignProcessToJobObject(job as HANDLE, child.as_raw_handle() as HANDLE) != 0 }
}

#[cfg(windows)]
fn close_job_handle(job: isize) {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    unsafe {
        CloseHandle(job as HANDLE);
    }
}

#[cfg(windows)]
fn terminate_job_tree(job: isize) {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::TerminateJobObject;
    unsafe {
        TerminateJobObject(job as HANDLE, 1);
        close_job_handle(job);
    }
}

#[cfg(windows)]
fn terminate_pid_fallback(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

fn friendly(err: impl std::fmt::Display) -> String {
    let s = err.to_string().to_lowercase();
    if s.contains("403") || s.contains("forbidden") {
        "访问被暂时限制，请稍后重试或切换代理".into()
    } else if s.contains("timeout") || s.contains("timed out") {
        "请求超时，请检查网络或代理设置".into()
    } else if s.contains("dns") || s.contains("connect") || s.contains("transport") {
        "网络连接失败，请检查网络或代理设置".into()
    } else if s.contains("login") || s.contains("401") {
        "需要登录后才能查看此内容".into()
    } else if s.contains("json") || s.contains("parse") {
        "内容解析失败，请稍后重试".into()
    } else {
        "加载失败，请稍后重试".into()
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        if let Some(rt) = self.runtime.take() {
            // Never block or panic when the last Arc<Services> is dropped on a
            // runtime/UI thread during app shutdown.
            rt.shutdown_background();
        }
    }
}

impl Services {
    fn rt(&self) -> &tokio::runtime::Runtime {
        self.runtime.as_ref().expect("services runtime")
    }

    pub fn new(data_dir: PathBuf) -> Result<Arc<Self>> {
        Self::new_with_bootstrap(data_dir, true)
    }

    pub(crate) fn new_with_bootstrap(
        data_dir: PathBuf,
        spawn_bootstrap: bool,
    ) -> Result<Arc<Self>> {
        Self::new_with_client_base(data_dir, spawn_bootstrap, None)
    }

    /// Test-only constructor that points the API client at a loopback mock
    /// InnerTube server. Production always passes `None`.
    #[cfg(test)]
    fn new_test_with_base(data_dir: PathBuf, base_url: Option<String>) -> Result<Arc<Self>> {
        Self::new_with_client_base(data_dir, false, base_url)
    }

    fn new_with_client_base(
        data_dir: PathBuf,
        spawn_bootstrap: bool,
        base_url: Option<String>,
    ) -> Result<Arc<Self>> {
        let _ = kordwin_core::logging::init_gpui(&data_dir);
        let store = Arc::new(Store::open(&data_dir.join("kordwin.db"))?);
        let proxy_doc = read_proxy_doc(&data_dir, &store);
        let creds = kordwin_platform_win::default_cred_store(&data_dir);
        let egress = Arc::new(
            Egress::build(
                proxy_doc.proxy.clone(),
                &*creds,
                kordwin_platform_win::system_proxy_snapshot(),
                1,
            )
            .unwrap_or_else(|_| {
                Egress::build(
                    kordwin_proxy::ProxyConfig::default(),
                    &*creds,
                    SystemProxySnapshot::default(),
                    1,
                )
                .unwrap()
            }),
        );
        let session = load_session(&data_dir);
        let mut client = YtmClient::new(
            egress.clone(),
            ClientConfig {
                visitor_data: store.get_meta("visitor_data").ok().flatten(),
                base_url: base_url.clone(),
                ..Default::default()
            },
        );
        if session.is_usable() {
            client.set_session(ytm_api::client::Session {
                cookie_header: session.cookie_header.clone(),
                sapisid: session.sapisid.clone().unwrap_or_default(),
            });
        } else {
            client.clear_session();
        }
        let initial_status = if session.is_usable() {
            SessionStatus::LoggingIn
        } else {
            SessionStatus::Anonymous
        };
        let session_runtime = SessionRuntime {
            candidate: session,
            active: SessionInfo::default(),
            status: initial_status,
            error: None,
            pre_login: None,
            busy: false,
        };
        let cover_dir = data_dir.join("cache").join("covers_ui");
        std::fs::create_dir_all(&cover_dir).ok();
        let image_cache = ImageCache::new(
            egress.clone(),
            store.clone(),
            data_dir.join("cache").join("images"),
        )
        .with_limits(2 * 1024 * 1024, 64 * 1024 * 1024);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let svc = Arc::new(Self {
            cover_inflight: Mutex::new(HashMap::new()),
            data_dir,
            store,
            runtime: Some(runtime),
            client: Arc::new(tokio::sync::Mutex::new(client)),
            egress: Arc::new(tokio::sync::Mutex::new(egress)),
            image_cache,
            proxy_doc: Mutex::new(proxy_doc),
            session: Mutex::new(session_runtime),
            session_epoch: AtomicU64::new(0),
            cover_dir,
            login_helper_job: Mutex::new(None),
            login_helper_pid: Mutex::new(None),
            last_validation: Mutex::new(ValidationRecord {
                outcome: "not_attempted".into(),
                context: "none".into(),
                unix: 0,
            }),
            ui_context: Mutex::new(UiContext::default()),
            client_base_url: base_url,
            lyrics_mem: Mutex::new(HashMap::new()),
        });
        if spawn_bootstrap {
            svc.bootstrap_async();
        }
        Ok(svc)
    }

    fn bootstrap_async(self: &Arc<Self>) {
        let svc = self.clone();
        let epoch = self.session_epoch.load(Ordering::SeqCst);
        self.rt().spawn(async move {
            let mut c = svc.client.lock().await;
            if c.visitor_data().is_none() {
                if let Ok(v) = c.bootstrap_visitor().await {
                    let _ = svc.store.set_meta("visitor_data", &v);
                    log::info!("visitor bootstrap ok");
                }
            }
            let usable = svc.session.lock().unwrap().candidate.is_usable();
            if !usable {
                return;
            }
            let outcome = validate_with_timeout(&c, "startup").await;
            drop(c);
            svc.apply_validation_outcome(outcome, epoch, "startup");
        });
    }

    pub fn rebuild_network(&self) -> Result<()> {
        let doc = self.proxy_doc.lock().unwrap().clone();
        let creds = kordwin_platform_win::default_cred_store(&self.data_dir);
        let egress = Arc::new(Egress::build(
            doc.proxy.clone(),
            &*creds,
            kordwin_platform_win::system_proxy_snapshot(),
            2,
        )?);
        let mut client = YtmClient::new(
            egress.clone(),
            ClientConfig {
                visitor_data: self.store.get_meta("visitor_data").ok().flatten(),
                base_url: self.client_base_url.clone(),
                ..Default::default()
            },
        );
        let active = {
            let rt = self.session.lock().unwrap();
            if rt.active.is_usable() {
                rt.active.clone()
            } else if rt.status == SessionStatus::LoggingIn {
                rt.candidate.clone()
            } else {
                SessionInfo::default()
            }
        };
        if active.is_usable() {
            client.set_session(ytm_api::client::Session {
                cookie_header: active.cookie_header.clone(),
                sapisid: active.sapisid.clone().unwrap_or_default(),
            });
        } else {
            client.clear_session();
        }
        // If a background bootstrap is holding the client lock, queue the swap so
        // saving proxy settings never fails with a transient "busy" error.
        match self.client.try_lock() {
            Ok(mut current) => *current = client,
            Err(_) => {
                let slot = self.client.clone();
                self.rt().spawn(async move {
                    *slot.lock().await = client;
                });
            }
        }
        match self.egress.try_lock() {
            Ok(mut eg) => *eg = egress,
            Err(_) => {
                let slot = self.egress.clone();
                self.rt().spawn(async move {
                    *slot.lock().await = egress;
                });
            }
        }
        Ok(())
    }

    pub fn save_proxy(&self, proxy: kordwin_proxy::ProxyConfig) -> Result<()> {
        let doc = ProxyConfigDoc::new(proxy);
        self.store
            .set("proxy.config", &serde_json::to_string(&doc)?)?;
        let _ = std::fs::write(
            self.data_dir.join("proxy.config"),
            serde_json::to_string(&doc)?,
        );
        *self.proxy_doc.lock().unwrap() = doc;
        self.rebuild_network()
    }

    pub fn theme_pref(&self) -> ThemePref {
        self.store
            .get("theme")
            .ok()
            .flatten()
            .map(|s| ThemePref::parse(&s))
            .unwrap_or(ThemePref::System)
    }
    pub fn set_theme_pref(&self, t: ThemePref) {
        let _ = self.store.set("theme", t.as_str());
    }
    pub fn window_prefs(&self) -> WindowPrefs {
        let raw = self
            .store
            .get("window.geometry")
            .ok()
            .flatten()
            .unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
        WindowPrefs {
            x: v["x"].as_f64().unwrap_or(0.0) as f32,
            y: v["y"].as_f64().unwrap_or(0.0) as f32,
            width: v["width"].as_f64().unwrap_or(1120.0) as f32,
            height: v["height"].as_f64().unwrap_or(720.0) as f32,
            maximized: v["maximized"].as_bool().unwrap_or(false),
        }
    }
    pub fn save_window_prefs(&self, w: WindowPrefs) {
        let v = serde_json::json!({"x": w.x, "y": w.y, "width": w.width, "height": w.height, "maximized": w.maximized});
        let _ = self.store.set("window.geometry", &v.to_string());
    }

    pub fn session_status(&self) -> SessionStatus {
        self.session
            .lock()
            .map(|r| r.status)
            .unwrap_or(SessionStatus::Anonymous)
    }

    pub fn is_logged_in(&self) -> bool {
        self.session_status() == SessionStatus::Authenticated
    }

    pub fn is_logging_in(&self) -> bool {
        self.session_status() == SessionStatus::LoggingIn
    }

    pub fn login_message(&self) -> Option<String> {
        self.session.lock().ok().and_then(|r| r.error.clone())
    }

    pub fn session_summary(&self) -> String {
        self.session
            .lock()
            .map(|r| r.status.label().to_string())
            .unwrap_or_else(|_| "未登录（匿名模式）".into())
    }

    /// Only server-validated credentials are exposed to the audio engine.
    pub fn active_session(&self) -> SessionInfo {
        self.session
            .lock()
            .map(|r| r.active.clone())
            .unwrap_or_default()
    }

    fn apply_client_session(&self, s: &SessionInfo) {
        let client = self.client.clone();
        let sess = if s.is_usable() {
            Some(ytm_api::client::Session {
                cookie_header: s.cookie_header.clone(),
                sapisid: s.sapisid.clone().unwrap_or_default(),
            })
        } else {
            None
        };
        self.rt().block_on(async {
            let mut c = client.lock().await;
            match sess {
                Some(sess) => c.set_session(sess),
                None => c.clear_session(),
            }
        });
    }

    /// Reload cookies from disk and always synchronize the API client (empty
    /// session clears stale client credentials). Does not mark the session
    /// authenticated; server validation is separate.
    pub fn refresh_session(&self) {
        let s = load_session(&self.data_dir);
        self.apply_client_session(&s);
        let mut rt = self.session.lock().unwrap();
        rt.candidate = s;
    }

    fn clear_cookie_store(&self) {
        if let Ok(store) = kordwin_ytm_auth::default_store(&self.data_dir) {
            let _ = store.clear();
        }
        let _ = std::fs::remove_file(self.data_dir.join("auth").join("cookies.json"));
    }

    fn record_validation(&self, outcome: &str, context: &str) {
        if let Ok(mut rec) = self.last_validation.lock() {
            rec.outcome = outcome.to_string();
            rec.context = context.to_string();
            rec.unix = unix_now();
        }
    }

    fn expire_session(&self, message: &str, clear_store: bool, context: &str) {
        if clear_store {
            self.clear_cookie_store();
        }
        self.apply_client_session(&SessionInfo::default());
        let mut rt = self.session.lock().unwrap();
        if clear_store {
            rt.candidate = SessionInfo::default();
        }
        rt.active = SessionInfo::default();
        rt.status = SessionStatus::Expired;
        rt.error = Some(message.to_string());
        rt.pre_login = None;
        drop(rt);
        log::info!(
            "session state=expired context={} cleared={} redacted=true",
            context,
            clear_store
        );
    }

    fn apply_validation_outcome(&self, outcome: ValidationOutcome, epoch: u64, context: &str) {
        if self.session_epoch.load(Ordering::SeqCst) != epoch {
            log::info!("session validation ignored stale epoch context={context}");
            return;
        }
        match outcome {
            ValidationOutcome::Valid => {
                self.record_validation("valid", context);
                let mut rt = self.session.lock().unwrap();
                if rt.status != SessionStatus::LoggingIn {
                    return;
                }
                rt.active = rt.candidate.clone();
                rt.status = SessionStatus::Authenticated;
                rt.error = None;
                rt.pre_login = None;
                rt.busy = false;
                drop(rt);
                log::info!(
                    "session validated context={} valid=true status=authenticated",
                    context
                );
            }
            ValidationOutcome::Invalid => {
                self.record_validation("invalid", context);
                self.expire_session(
                    "登录未完成或登录已过期，请重试",
                    true,
                    &format!("{context}_invalid"),
                );
            }
            ValidationOutcome::Indeterminate => {
                self.record_validation("indeterminate", context);
                self.expire_session(
                    "无法验证登录状态，请检查网络或代理后重试",
                    false,
                    &format!("{context}_indeterminate"),
                );
            }
        }
    }

    fn restore_after_aborted_login(&self, message: &str, code_label: &str) {
        let mut rt = self.session.lock().unwrap();
        let pre = rt.pre_login.take();
        rt.busy = false;
        if let Some((status, active)) = pre {
            // A pending startup validation is invalidated by the new login epoch;
            // never fall back to an indefinite LoggingIn state.
            let restored = match status {
                SessionStatus::Authenticated => SessionStatus::Authenticated,
                SessionStatus::Expired => SessionStatus::Expired,
                SessionStatus::Anonymous | SessionStatus::LoggingIn => SessionStatus::Anonymous,
            };
            let active = if restored == SessionStatus::Authenticated {
                active
            } else {
                SessionInfo::default()
            };
            rt.status = restored;
            rt.active = active.clone();
            drop(rt);
            self.apply_client_session(&active);
        } else {
            rt.status = SessionStatus::Anonymous;
            rt.active = SessionInfo::default();
            drop(rt);
            self.apply_client_session(&SessionInfo::default());
        }
        self.record_validation(code_label, "helper");
        let mut rt = self.session.lock().unwrap();
        rt.error = Some(message.to_string());
        log::info!(
            "login helper aborted result={} saved=false restored_previous={}",
            code_label,
            rt.status == SessionStatus::Authenticated
        );
    }

    pub fn logout(&self) -> Result<()> {
        self.session_epoch.fetch_add(1, Ordering::SeqCst);
        self.clear_cookie_store();
        self.apply_client_session(&SessionInfo::default());
        let mut rt = self.session.lock().unwrap();
        rt.candidate = SessionInfo::default();
        rt.active = SessionInfo::default();
        rt.status = SessionStatus::Anonymous;
        rt.error = None;
        rt.pre_login = None;
        rt.busy = false;
        drop(rt);
        log::info!("logout complete session_cleared=true client_cleared=true");
        Ok(())
    }

    /// Explicitly terminate the active login helper (tray quit, close-to-tray,
    /// app exit) and invalidate its waiter so it cannot overwrite state later.
    pub fn terminate_login_helper(&self, message: &str, label: &str) -> bool {
        let busy = self.session.lock().map(|r| r.busy).unwrap_or(false);
        if !busy {
            return false;
        }
        self.session_epoch.fetch_add(1, Ordering::SeqCst);
        #[cfg(windows)]
        {
            let job = self.login_helper_job.lock().unwrap().take();
            if let Some(j) = job {
                terminate_job_tree(j);
            }
            let pid = self.login_helper_pid.lock().unwrap().take();
            if job.is_none() {
                if let Some(pid) = pid {
                    terminate_pid_fallback(pid);
                }
            }
        }
        self.restore_after_aborted_login(message, label);
        log::info!("login helper terminated_explicit=true reason={label}");
        true
    }

    #[cfg(windows)]
    fn close_login_helper_job(&self) {
        let job = self.login_helper_job.lock().unwrap().take();
        if let Some(j) = job {
            close_job_handle(j);
            log::info!("login helper job_closed=true");
        }
        self.login_helper_pid.lock().unwrap().take();
    }

    pub fn start_login_helper(self: &Arc<Self>) -> Result<()> {
        {
            let mut rt = self.session.lock().unwrap();
            if rt.busy {
                anyhow::bail!("登录窗口已打开，请完成登录或关闭窗口");
            }
            rt.busy = true;
            rt.pre_login = Some((rt.status, rt.active.clone()));
            rt.status = SessionStatus::LoggingIn;
            rt.error = Some("已打开登录窗口，完成登录后关闭窗口即可。".into());
        }
        // Sweep stale helper/profile state from an older generation before
        // spawning; an in-process active helper is already refused above.
        #[cfg(windows)]
        {
            let _ = kordwin_ytm_auth::login_window::cleanup_orphan_login_state(&self.data_dir);
        }
        let epoch = self.session_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => {
                self.restore_after_aborted_login("无法启动登录窗口，请重试", "spawn_failed");
                return Err(e).context("定位登录组件失败");
            }
        };
        let mut child = match std::process::Command::new(exe)
            .arg("--login-helper")
            .arg("--parent-pid")
            .arg(std::process::id().to_string())
            .env("KORDWIN_DATA_DIR", &self.data_dir)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                self.restore_after_aborted_login(
                    "无法打开登录窗口，请检查网络或代理后重试",
                    "spawn_failed",
                );
                return Err(e).context("启动登录组件失败");
            }
        };
        let pid = child.id();
        #[cfg(windows)]
        {
            if let Some(job) = create_kill_on_close_job() {
                if assign_child_to_job(job, &child) {
                    *self.login_helper_job.lock().unwrap() = Some(job);
                    log::info!("login helper job_assigned=true kill_on_job_close=true");
                } else {
                    close_job_handle(job);
                    log::warn!("login helper job_assign=false fallback=parent_pid_watch");
                }
            }
            *self.login_helper_pid.lock().unwrap() = Some(pid);
        }
        log::info!("login helper started pid={pid}");
        let svc = self.clone();
        let profiles_root = self.data_dir.join("login-profiles");
        std::thread::spawn(move || {
            let status = child.wait();
            #[cfg(windows)]
            svc.close_login_helper_job();
            let code = status.ok().and_then(|s| s.code()).unwrap_or(4);
            // Sweep any temporary profiles left behind by the exited helper/WebView2.
            for _ in 0..10 {
                if !profiles_root.exists() {
                    break;
                }
                let _ = std::fs::remove_dir_all(&profiles_root);
                if !profiles_root.exists() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            svc.complete_login_helper(code, epoch);
        });
        Ok(())
    }

    fn complete_login_helper(self: &Arc<Self>, code: i32, epoch: u64) {
        if self.session_epoch.load(Ordering::SeqCst) != epoch {
            log::info!("login helper result ignored stale epoch code={code}");
            return;
        }
        log::info!("login helper exited code={code}; validating fresh session");
        if code != 0 {
            let (msg, label) = match code {
                2 => ("登录已取消，未保存新的登录状态", "cancelled"),
                3 => ("登录超时，请重新尝试登录", "timeout"),
                5 => (
                    "登录页加载失败，请检查设置→网络与代理是否可用",
                    "load_failed",
                ),
                6 => ("登录窗口已关闭，请重试", "cancelled"),
                7 => ("已有登录窗口正在运行，请先关闭后重试", "helper_duplicate"),
                101 => ("登录组件异常退出，请重试", "helper_crashed"),
                _ => ("登录组件异常退出，请重试", "helper_crashed"),
            };
            self.restore_after_aborted_login(msg, label);
            return;
        }
        let cand = load_session(&self.data_dir);
        self.apply_client_session(&cand);
        {
            let mut rt = self.session.lock().unwrap();
            rt.candidate = cand.clone();
            rt.busy = false;
            if !cand.is_usable() {
                rt.status = SessionStatus::LoggingIn;
                rt.error = Some("登录未完成，请重试".into());
            } else {
                rt.status = SessionStatus::LoggingIn;
                rt.error = Some("正在验证登录状态…".into());
            }
        }
        if !cand.is_usable() {
            self.expire_session("登录未完成，请重试", true, "helper_incomplete");
            return;
        }
        let outcome = self.rt().block_on(async {
            let c = self.client.lock().await;
            validate_with_timeout(&c, "helper").await
        });
        self.apply_validation_outcome(outcome, epoch, "helper");
    }

    pub fn load_home(&self) -> Result<HomePage, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.browse_home().await.map_err(friendly)
        })
    }
    pub fn load_home_more(&self, continuation: &str) -> Result<HomePage, String> {
        let client = self.client.clone();
        let token = continuation.to_string();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.browse_home_continuation(&token).await.map_err(friendly)
        })
    }
    pub fn load_search(&self, q: &str, filter: SearchFilter) -> Result<SearchResults, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.search_with(q, filter).await.map_err(friendly)
        })
    }
    /// R16: real like / unlike. Optimistic UI lives in App; this is the real
    /// network mutation (InnerTube like/like or like/removelike).
    pub fn rate_song(&self, video_id: &str, liked: bool) -> Result<(), String> {
        if !self.is_logged_in() {
            return Err("请先登录后再喜欢歌曲".into());
        }
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.rate_song(
                video_id,
                if liked {
                    ytm_api::LikeRating::Like
                } else {
                    ytm_api::LikeRating::Indifferent
                },
            )
            .await
            .map_err(friendly)
        })
    }
    pub fn load_library(&self) -> Result<LibraryPage, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.library().await.map_err(friendly)
        })
    }
    pub fn load_playlist(&self, id: &str) -> Result<PlaylistDetail, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.playlist(id).await.map_err(friendly)
        })
    }
    pub fn load_album(&self, id: &str) -> Result<AlbumDetail, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.album(id).await.map_err(friendly)
        })
    }
    pub fn load_artist(&self, id: &str) -> Result<ArtistDetail, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.artist(id).await.map_err(friendly)
        })
    }

    pub fn cover_ready_path(&self, base: &str, size: ThumbSize) -> Option<PathBuf> {
        let url = self.image_cache.tiered(base, size);
        let key = ytm_api::image_cache::cache_key(&url);
        let path = self.cover_dir.join(format!("{key}.png"));
        if path.exists() {
            Some(path)
        } else {
            None
        }
    }

    /// R13 unified cover loader: single-flight per `(url, target size)`,
    /// persistent PNG cache written atomically with a unique temp name and
    /// post-write PNG validation, plus fallback to the next smaller thumbnail
    /// tier when the requested tier is unavailable.
    pub fn load_cover(&self, base: &str, size: ThumbSize) -> Option<PathBuf> {
        let url = self.image_cache.tiered(base, size);
        let key = ytm_api::image_cache::cache_key(&url);
        let path = self.cover_dir.join(format!("{key}.png"));
        if path.exists() {
            COVER_STATS.hits.fetch_add(1, Ordering::Relaxed);
            return Some(path);
        }
        COVER_STATS.requests.fetch_add(1, Ordering::Relaxed);
        // Global single-flight keyed by resolved URL. `r:` / `c:` UI keys
        // may request the same URL+size concurrently; only one worker writes.
        let gate = {
            let mut map = self
                .cover_inflight
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(g) = map.get(&url) {
                (g.clone(), false)
            } else {
                let g = Arc::new((
                    Mutex::new(None::<Option<PathBuf>>),
                    std::sync::Condvar::new(),
                ));
                map.insert(url.clone(), g.clone());
                (g, true)
            }
        };
        let (gate_arc, leader) = gate;
        if !leader {
            let (lock, cv) = &*gate_arc;
            let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
            while done.is_none() {
                done = cv.wait(done).unwrap_or_else(|e| e.into_inner());
            }
            return done.clone().flatten();
        }
        let mut result: Option<PathBuf> = None;
        if path.exists() {
            result = Some(path.clone());
        } else {
            let mut candidates = vec![(url.clone(), path.clone())];
            let smaller: Vec<ThumbSize> = match size {
                ThumbSize::W544 => vec![ThumbSize::W226, ThumbSize::W60],
                ThumbSize::W226 => vec![ThumbSize::W60],
                ThumbSize::W60 => Vec::new(),
            };
            for s in smaller {
                let u = self.image_cache.tiered(base, s);
                if u == url {
                    continue;
                }
                let k = ytm_api::image_cache::cache_key(&u);
                let p = self.cover_dir.join(format!("{k}.png"));
                if p.exists() {
                    result = Some(p);
                    break;
                }
                candidates.push((u, p));
            }
            for (u, p) in &candidates {
                if result.is_some() {
                    break;
                }
                let loaded = self.rt().block_on(self.image_cache.load(u));
                let Ok(img) = loaded else { continue };
                let Some(buf) =
                    image::RgbaImage::from_raw(img.width, img.height, img.rgba.as_ref().clone())
                else {
                    continue;
                };
                // UI renders covers from the PNG file; do not retain a second
                // decoded RGBA copy in ImageCache's memory LRU.
                self.image_cache.remove_memory(u);
                if save_png_atomic(&buf, p).is_ok() {
                    result = Some(p.clone());
                }
            }
        }
        if result.is_none() {
            COVER_STATS.failures.fetch_add(1, Ordering::Relaxed);
        }
        {
            let (lock, cv) = &*gate_arc;
            let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
            *done = Some(result.clone());
            cv.notify_all();
        }
        let mut map = self
            .cover_inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.remove(&url);
        result
    }

    pub fn clear_cover_failures(&self) {
        COVER_STATS.failures.store(0, Ordering::Relaxed);
    }

    pub fn cover_for(&self, base: &str, size: ThumbSize) -> Option<PathBuf> {
        self.cover_ready_path(base, size)
    }

    pub fn queue_from_items(items: &[TrackItem], start_video: &str) -> (Vec<QueueItem>, usize) {
        let mut out = Vec::new();
        for it in items {
            if let Some(vid) = it
                .video_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.push(QueueItem {
                    video_id: vid.to_string(),
                    title: it.title.clone(),
                    artist: it.subtitle_text(),
                    album: it.album.clone(),
                    duration_secs: it.duration_secs,
                    thumbnail_url: it.best_thumbnail().map(|t| t.url.clone()),
                });
            }
        }
        let idx = out
            .iter()
            .position(|q| q.video_id == start_video)
            .unwrap_or(0);
        (out, idx)
    }

    pub fn save_proxy_from_form(
        &self,
        mode: ProxyMode,
        scheme: &str,
        host: &str,
        port: &str,
        username: &str,
        password: &str,
        rules: Vec<kordwin_proxy::Rule>,
    ) -> Result<()> {
        let prev = self.proxy_doc.lock().unwrap().proxy.clone();
        let mut cfg = match mode {
            ProxyMode::Manual => {
                let port_num: u16 = port
                    .trim()
                    .parse()
                    .map_err(|_| anyhow::anyhow!("端口必须在 1..=65535 之间"))?;
                let creds = kordwin_platform_win::default_cred_store(&self.data_dir);
                let user = username.trim();
                if user.is_empty() && password.trim().is_empty() {
                    // No new credentials entered: keep the previously stored credential reference.
                    let mut c = kordwin_proxy::config::manual_config_from_parts(
                        scheme, host, port_num, None, None, &*creds,
                    )?;
                    c.auth = prev.auth.clone();
                    c.validate().map_err(|e| anyhow::anyhow!(e.to_string()))?;
                    c
                } else {
                    kordwin_proxy::config::manual_config_from_parts(
                        scheme,
                        host,
                        port_num,
                        Some(user),
                        Some(password),
                        &*creds,
                    )?
                }
            }
            _ => {
                let mut c = prev.clone();
                c.mode = mode;
                c
            }
        };
        cfg.rules = rules;
        self.save_proxy(cfg)
    }

    pub fn load_explore(&self) -> Result<HomePage, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.browse_explore().await.map_err(friendly)
        })
    }

    pub fn browse_explore(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<HomePage, String> {
        let client = self.client.clone();
        let bid = browse_id.to_string();
        let p = params.map(|s| s.to_string());
        self.rt().block_on(async {
            let c = client.lock().await;
            c.explore_browse(&bid, p.as_deref()).await.map_err(friendly)
        })
    }

    /// R21: real lyrics pipeline. Tries YTM first with a short timeout (previous
    /// builds blocked/fell through silently), then public NetEase lyric v1
    /// (LRC/YRC + translation + romanization), then LRCLIB (synced/plain).
    /// Results are cached in memory and on disk; logs never include song queries.
    pub fn load_lyrics_doc(
        &self,
        video_id: &str,
        title: &str,
        artist: &str,
        duration_secs: f64,
    ) -> Result<crate::lyrics::LyricsDoc, String> {
        let cache_key = video_id.trim().to_string();
        if let Some(hit) = self
            .lyrics_mem
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&cache_key)
            .cloned()
        {
            return Ok(hit);
        }
        let cache_path = self.lyrics_cache_path(&cache_key);
        if let Some(doc) = cache_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<crate::lyrics::LyricsDoc>(&t).ok())
        {
            if doc.status == "ok" && !doc.is_empty() {
                self.lyrics_mem
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(cache_key.clone(), doc.clone());
                log::info!(
                    "lyrics_fetch cache=hit source={} status={}",
                    doc.source,
                    doc.status
                );
                return Ok(doc);
            }
        }
        let client = self.client.clone();
        let eg = self.update_egress();
        let vid = cache_key.clone();
        let title_owned = title.to_string();
        let artist_owned = artist.to_string();
        let doc = self.rt().block_on(async move {
            // 1) YTM lyrics tab. Bounded so a stuck/empty `next` response cannot
            // keep the full-screen player on an endless spinner.
            let ytm_fut = async {
                let c = client.lock().await;
                c.lyrics(&vid).await
            };
            match tokio::time::timeout(Duration::from_secs(4), ytm_fut).await {
                Ok(Ok(Some(l))) if !l.text.trim().is_empty() => {
                    let parsed = crate::lyrics::parse_track_meta(&l.text);
                    if parsed.0 > 0 || parsed.1 {
                        log::info!("lyrics_fetch ytm=ok lines={} timed={}", parsed.0, parsed.1);
                        return Ok(crate::lyrics::LyricsDoc {
                            source: "ytm".into(),
                            status: "ok".into(),
                            original: l.text,
                            provider_id: Some(vid.clone()),
                            ..Default::default()
                        });
                    }
                    log::info!("lyrics_fetch ytm=metadata_only");
                }
                Ok(Ok(_)) => log::info!("lyrics_fetch ytm=no_lyrics_tab"),
                Ok(Err(_)) => log::info!("lyrics_fetch ytm=request_failed"),
                Err(_) => log::info!("lyrics_fetch ytm=timeout"),
            }
            // 2) Public NetEase lyric v1 (LRC/YRC + tlyric + romalrc).
            match fetch_netease_lyrics(&eg, &title_owned, &artist_owned, duration_secs).await {
                Ok(Some(doc)) => {
                    log::info!(
                        "lyrics_fetch netease=ok source={} status={}",
                        doc.source,
                        doc.status
                    );
                    return Ok(doc);
                }
                Ok(None) => log::info!("lyrics_fetch netease=no_match"),
                Err(e) => log::info!("lyrics_fetch netease=failed kind={e}"),
            }
            // 3) LRCLIB synced/plain fallback.
            match fetch_lrclib_lyrics(&eg, &title_owned, &artist_owned, duration_secs).await {
                Ok(Some(doc)) => {
                    log::info!(
                        "lyrics_fetch lrclib=ok source={} status={}",
                        doc.source,
                        doc.status
                    );
                    return Ok(doc);
                }
                Ok(None) => log::info!("lyrics_fetch lrclib=no_match"),
                Err(e) => log::info!("lyrics_fetch lrclib=failed kind={e}"),
            }
            Err("未找到可用歌词".to_string())
        });
        if let Ok(doc) = &doc {
            if doc.status == "ok" && !doc.is_empty() {
                if let Some(path) = &cache_path {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Ok(json) = serde_json::to_string(doc) {
                        let _ = std::fs::write(path, json);
                    }
                }
                self.lyrics_mem
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(cache_key, doc.clone());
            }
        }
        doc
    }

    fn lyrics_cache_path(&self, video_id: &str) -> Option<PathBuf> {
        let clean: String = video_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(64)
            .collect();
        if clean.is_empty() {
            return None;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&video_id, &mut h);
        Some(
            self.data_dir
                .join("cache")
                .join("lyrics")
                .join(format!("{clean}-{:x}.json", std::hash::Hasher::finish(&h))),
        )
    }

    pub fn update_egress(&self) -> Arc<Egress> {
        self.rt()
            .block_on(async { self.egress.lock().await.clone() })
    }

    pub fn check_update(
        &self,
        feed_url: &str,
        pubkey_hex: &str,
    ) -> std::result::Result<crate::update::UpdateCheckOutcome, crate::update::UpdateFailure> {
        let eg = self.update_egress();
        self.rt()
            .block_on(crate::update::check_update_feed_with_key(
                &eg,
                feed_url,
                pubkey_hex,
                env!("CARGO_PKG_VERSION"),
            ))
    }

    pub fn download_update(
        &self,
        manifest: &kordwin_core::update::UpdateManifest,
    ) -> std::result::Result<PathBuf, crate::update::UpdateFailure> {
        let eg = self.update_egress();
        let out = self.data_dir.join("updates");
        self.rt()
            .block_on(crate::update::download_update_to(&eg, manifest, &out))
    }

    pub fn test_connection(&self) -> String {
        let egress = self.egress.clone();
        self.rt().block_on(async {
            let eg: Arc<kordwin_proxy::Egress> = egress.lock().await.clone();
            match eg.get("https://www.youtube.com/generate_204").await {
                Ok(r) if r.status().is_success() || r.status().is_redirection() => {
                    "连接正常（出口可达）".into()
                }
                Ok(r) => format!("连接异常（HTTP {}），请检查代理设置", r.status().as_u16()),
                Err(_) => "连接失败，请检查代理设置或网络".into(),
            }
        })
    }

    /// Release decoded image memory; disk covers remain and can be re-read.
    pub fn trim_transient_caches(&self) {
        self.image_cache.clear_memory();
        log::info!("transient caches trimmed image_memory_bytes=0");
    }

    pub fn set_ui_context(&self, ui_font: &str, source: &str, source_key: &str, dpi_scale: f32) {
        if let Ok(mut ctx) = self.ui_context.lock() {
            ctx.ui_font = ui_font.to_string();
            ctx.actual_family = ui_font.to_string();
            ctx.source = source.to_string();
            ctx.source_key = source_key.to_string();
            ctx.dpi_scale = dpi_scale;
            if ctx.requested_face.is_empty() {
                ctx.requested_face = ui_font.to_string();
            }
            if ctx.base_weight == 0 {
                ctx.base_weight = 400;
            }
            if ctx.mode.is_empty() {
                ctx.mode = "system".to_string();
            }
            if ctx.ladder_probe.is_empty() {
                ctx.ladder_probe = "none".to_string();
            }
            if ctx.render_mode.is_empty() {
                ctx.render_mode = "platform_default".to_string();
            }
            if !ctx.installed {
                ctx.installed = true;
            }
        }
    }

    pub fn set_ui_font_details(&self, res: &crate::fonts::SystemFontResolution, dpi_scale: f32) {
        if let Ok(mut ctx) = self.ui_context.lock() {
            let family = res
                .injected_family()
                .unwrap_or(crate::fonts::APP_DEFAULT_FONT_FAMILY)
                .to_string();
            ctx.ui_font = family.clone();
            ctx.source = "system_font".into();
            ctx.source_key = res.font_source.to_string();
            ctx.dpi_scale = dpi_scale;
            ctx.requested_face = if res.raw_logfont_face.is_empty() {
                family.clone()
            } else {
                res.raw_logfont_face.clone()
            };
            ctx.base_weight = res.resolved_weight;
            ctx.actual_family = family;
            ctx.installed = !res.fallback_used;
            ctx.mode = res.resolve_method.to_string();
            ctx.ladder_probe = res.ladder_probe.clone();
            ctx.render_mode = res.render_mode.to_string();
        }
    }

    pub fn ui_context(&self) -> UiContext {
        self.ui_context
            .lock()
            .map(|c| c.clone())
            .unwrap_or_default()
    }

    /// User-facing login & environment self-check text. Never includes
    /// cookies, account identifiers, proxy addresses, passwords or paths.
    pub fn self_check_report(&self) -> String {
        let status = self.session_status();
        let active_usable = self.active_session().is_usable();
        let (last_outcome, last_context, last_unix) = self
            .last_validation
            .lock()
            .map(|r| (r.outcome.clone(), r.context.clone(), r.unix))
            .unwrap_or_else(|_| ("unknown".into(), "none".into(), 0));
        let proxy_mode = format!("{:?}", self.proxy_doc.lock().unwrap().proxy.mode);
        let ui = self.ui_context();
        let clean_font: String = ui
            .ui_font
            .chars()
            .filter(|c| !c.is_control() && *c != '\n' && *c != '\r')
            .take(80)
            .collect();
        let validation_label = match last_outcome.as_str() {
            "not_attempted" => "未验证",
            "valid" => "验证成功",
            "invalid" => "验证失败",
            "indeterminate" => "无法判定",
            "cancelled" => "登录已取消",
            "timeout" => "登录超时",
            "load_failed" => "登录页加载失败",
            "helper_error" => "登录组件错误",
            "spawn_failed" => "登录组件启动失败",
            _ => "其他失败",
        };
        let theme_preset = self
            .store
            .get("theme_preset")
            .ok()
            .flatten()
            .unwrap_or_else(|| "cloud_blue".into());
        format!(
            "app=kordwin\nstage={}\nversion={}\nsession_status={:?}\nsession_status_label={}\nlogged_in={}\nengine_session_usable={}\nlast_validation={}\nlast_validation_label={}\nlast_validation_context={}\nlast_validation_unix={}\nproxy_mode={}\ntheme_preset={}\nui_font_source={}\nui_font_source_key={}\nui_font_family={}\nui_font_mode={}\nui_font_requested_face={}\nui_font_base_weight={}\nui_font_actual_family={}\nui_font_installed={}\ndpi_scale={:.2}\nlast_crash={}\nlast_play_click_to_audio_ms={}\nlast_play_bytes_before_first_audio={}\nlast_play_underruns_before_first_audio={}\nlast_play_transport={}\nself_check=ok\n",
            env!("APP_STAGE"),
            env!("CARGO_PKG_VERSION"),
            status,
            status.label(),
            self.is_logged_in(),
            active_usable,
            last_outcome,
            validation_label,
            last_context,
            last_unix,
            proxy_mode,
            theme_preset,
            if ui.source.is_empty() { "unknown" } else { &ui.source },
            if ui.source_key.is_empty() { "unknown" } else { &ui.source_key },
            if clean_font.is_empty() { "unknown" } else { &clean_font },
            if ui.mode.is_empty() { "system" } else { &ui.mode },
            if ui.requested_face.is_empty() { "unknown" } else { &ui.requested_face },
            if ui.base_weight == 0 { 400 } else { ui.base_weight },
            if ui.actual_family.is_empty() { "unknown" } else { &ui.actual_family },
            if ui.installed || ui.mode.is_empty() { "true" } else { "false" },
            ui.dpi_scale,
            crate::crash::last_crash_summary(&self.data_dir).unwrap_or_else(|| "none".into()),
            { let t = crate::engine::last_play_timeline(); t.total_click_to_audio_ms },
            { let t = crate::engine::last_play_timeline(); t.bytes_before_first_audio },
            { let t = crate::engine::last_play_timeline(); t.underruns_before_first_audio },
            { let t = crate::engine::last_play_timeline(); if t.transport.is_empty() { "idle".to_string() } else { t.transport } }
        )
    }

    pub fn export_diagnostics(&self) -> Result<PathBuf> {
        self.export_diagnostics_to(None)
    }

    pub fn export_diagnostics_to(&self, target_dir: Option<&Path>) -> Result<PathBuf> {
        self.export_diagnostics_with_env(target_dir, None, 0.0)
    }

    pub fn export_diagnostics_with_env(
        &self,
        target_dir: Option<&Path>,
        ui_font: Option<&str>,
        dpi_scale: f32,
    ) -> Result<PathBuf> {
        let proxy_mode = format!("{:?}", self.proxy_doc.lock().unwrap().proxy.mode);
        let ui = self.ui_context();
        let (last_outcome, last_context, last_unix) = self
            .last_validation
            .lock()
            .map(|r| (r.outcome.clone(), r.context.clone(), r.unix))
            .unwrap_or_else(|_| ("unknown".into(), "none".into(), 0));
        let env = DiagEnv {
            logged_in: self.is_logged_in(),
            engine_session_usable: self.active_session().is_usable(),
            last_validation_unix: last_unix,
            ui_font: ui_font.map(str::to_string).or(Some(ui.ui_font)),
            ui_font_requested_face: Some(ui.requested_face),
            ui_font_base_weight: ui.base_weight,
            ui_font_actual_family: Some(ui.actual_family),
            ui_font_installed: ui.installed,
            ui_font_mode: Some(ui.mode),
            dpi_scale: if dpi_scale > 0.0 {
                dpi_scale
            } else {
                ui.dpi_scale
            },
            proxy_mode,
            ui_font_source: Some(ui.source),
            ui_font_source_key: Some(ui.source_key),
            ui_font_ladder_probe: Some(ui.ladder_probe),
            ui_font_render_mode: Some(ui.render_mode),
            session_status: format!("{:?}", self.session_status()),
            last_validation: last_outcome,
            last_validation_context: last_context,
        };
        export_diagnostics_bundle(&self.data_dir, target_dir, &env)
    }
}

async fn validate_with_timeout(c: &YtmClient, context: &str) -> ValidationOutcome {
    let res = tokio::time::timeout(std::time::Duration::from_secs(20), c.validate_session()).await;
    match res {
        Ok(Ok(true)) => ValidationOutcome::Valid,
        Ok(Ok(false)) => {
            log::warn!("session validation context={context} signed_in=false");
            ValidationOutcome::Invalid
        }
        Ok(Err(ytm_api::error::ApiError::Auth))
        | Ok(Err(ytm_api::error::ApiError::SessionExpired)) => {
            log::warn!("session validation context={context} auth_error=true");
            ValidationOutcome::Invalid
        }
        Ok(Err(ytm_api::error::ApiError::Http(code @ (401 | 403)))) => {
            log::warn!("session validation context={context} http_status={code}");
            ValidationOutcome::Invalid
        }
        Ok(Err(e)) => {
            log::warn!(
                "session validation context={context} indeterminate=true error_kind={}",
                match e {
                    ytm_api::error::ApiError::Network(_) => "network",
                    ytm_api::error::ApiError::Http(_) => "http",
                    ytm_api::error::ApiError::Parse(_) => "parse",
                    _ => "other",
                }
            );
            ValidationOutcome::Indeterminate
        }
        Err(_) => {
            log::warn!("session validation context={context} indeterminate=true timeout=true");
            ValidationOutcome::Indeterminate
        }
    }
}

/// Non-sensitive environment summary included in diagnostics `meta.txt`.
#[derive(Clone, Debug, Default)]
pub struct DiagEnv {
    pub ui_font: Option<String>,
    pub ui_font_requested_face: Option<String>,
    pub ui_font_base_weight: u16,
    pub ui_font_actual_family: Option<String>,
    pub ui_font_installed: bool,
    pub ui_font_mode: Option<String>,
    pub dpi_scale: f32,
    pub proxy_mode: String,
    pub ui_font_source: Option<String>,
    pub ui_font_source_key: Option<String>,
    pub ui_font_ladder_probe: Option<String>,
    pub ui_font_render_mode: Option<String>,
    pub session_status: String,
    pub last_validation: String,
    pub last_validation_context: String,
    pub logged_in: bool,
    pub engine_session_usable: bool,
    pub last_validation_unix: u64,
}

pub const DIAG_MAX_BUNDLE_BYTES: usize = 5 * 1024 * 1024;
const DIAG_LOG_MAX_LINE_CHARS: usize = 2000;

/// Sanitize one log line: strip control characters, redact personal user
/// profile paths and truncate overly long lines.
pub fn sanitize_log_line(line: &str) -> String {
    let cleaned: String = line
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect();
    let redacted = redact_user_paths(&cleaned);
    if redacted.chars().count() > DIAG_LOG_MAX_LINE_CHARS {
        let cut: String = redacted
            .chars()
            .take(DIAG_LOG_MAX_LINE_CHARS - 12)
            .collect();
        format!("{cut} [truncated]")
    } else {
        redacted
    }
}

fn is_sensitive_log_line(low: &str) -> bool {
    const PATTERNS: &[&str] = &[
        "cookie=",
        "cookie:",
        "set-cookie",
        "sapisid",
        "authorization:",
        "proxy=",
        "password=",
        "passwd=",
        "secret=",
        "token=",
        "search_query=",
        "bearer ",
        "hsid=",
        "sid=",
        "__secure-",
    ];
    PATTERNS.iter().any(|p| low.contains(p))
}

/// Replace `C:\Users\<name>` and slash/JSON-escaped variants with
/// `C:\Users\<redacted>` while preserving the surrounding separator style.
pub fn redact_user_paths(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < s.len() {
        let Some(rel) = lower[i..].find("users") else {
            out.push_str(&s[i..]);
            break;
        };
        let pos = i + rel;
        let prefix = &lower[..pos];
        let is_user_path = prefix.ends_with("c:/")
            || prefix.ends_with("c:\\")
            || prefix.ends_with("c:\\\\")
            || prefix.ends_with("/c:/")
            || prefix.ends_with("/c:/".trim_end_matches('/'));
        if !is_user_path {
            let keep = pos + 5;
            out.push_str(&s[i..keep]);
            i = keep;
            continue;
        }
        let after = pos + 5;
        let mut sep_end = after;
        while sep_end < bytes.len() && (bytes[sep_end] == b'/' || bytes[sep_end] == b'\\') {
            sep_end += 1;
        }
        if sep_end == after {
            let keep = pos + 5;
            out.push_str(&s[i..keep]);
            i = keep;
            continue;
        }
        let mut user_end = sep_end;
        while user_end < bytes.len()
            && !matches!(
                bytes[user_end],
                b'/' | b'\\'
                    | b'"'
                    | b'\''
                    | b' '
                    | b'\t'
                    | b'\r'
                    | b'\n'
                    | b'<'
                    | b'>'
                    | b')'
                    | b']'
                    | b','
                    | b';'
            )
        {
            user_end += 1;
        }
        out.push_str(&s[i..sep_end]);
        if user_end > sep_end {
            out.push_str("<redacted>");
        }
        i = user_end.max(sep_end);
    }
    out
}

/// Whitelist sanitizer for a whitelisted current GPUI log file.
pub fn sanitize_log_bytes(b: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(b);
    let mut out = String::new();
    for line in text.lines() {
        let low = line.to_ascii_lowercase();
        if is_sensitive_log_line(&low) {
            out.push_str("[redacted line]\n");
        } else {
            out.push_str(&sanitize_log_line(line));
            out.push('\n');
        }
    }
    out.into_bytes()
}

/// Build a diagnostics zip containing ONLY the current GPUI logger files
/// (whitelist: `kordwin-gpui.log` + `.1`), `meta.txt` and a redacted env
/// summary. Never walks `logs/`, never includes legacy bridge/cmp/sidecar logs,
/// DB, cookies, credentials, proxy addresses or URL queries.
pub fn export_diagnostics_bundle(
    data_dir: &Path,
    target_dir: Option<&Path>,
    env: &DiagEnv,
) -> Result<PathBuf> {
    let dir = match target_dir {
        Some(d) => d.to_path_buf(),
        None => data_dir.join("diag-exports"),
    };
    std::fs::create_dir_all(&dir)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("kordwin-diag-{ts}.zip"));
    let mut zip = kordwin_core::zip::ZipWriter::new(ts);
    let logs_dir = data_dir.join("logs");
    let whitelist = [
        ("logs/kordwin-gpui.log", "kordwin-gpui.log"),
        ("logs/kordwin-gpui.log.1", "kordwin-gpui.log.1"),
        ("logs/crash.log", "crash.log"),
    ];
    let mut total = 0usize;
    for (zip_name, file_name) in whitelist {
        let p = logs_dir.join(file_name);
        if !p.is_file() {
            continue;
        }
        let raw = match std::fs::read(&p) {
            Ok(b) => b,
            Err(_) => continue,
        };
        let mut safe = sanitize_log_bytes(&raw);
        let remaining = DIAG_MAX_BUNDLE_BYTES.saturating_sub(total + 4096);
        if safe.len() > remaining {
            // Keep the newest tail within the 5 MiB total bundle budget.
            let start = safe.len().saturating_sub(remaining);
            safe = safe[start..].to_vec();
        }
        total += safe.len();
        zip.add_file(zip_name, &safe);
    }
    let safe_font: String = env
        .ui_font
        .as_deref()
        .unwrap_or("unknown")
        .chars()
        .filter(|c| !c.is_control() && *c != '\n' && *c != '\r')
        .take(80)
        .collect();
    let proxy_mode: String = env
        .proxy_mode
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .take(16)
        .collect();
    let safe_token = |v: &str| -> String {
        let s: String = v
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .take(40)
            .collect();
        if s.is_empty() {
            "unknown".to_string()
        } else {
            s
        }
    };
    let font_source = safe_token(env.ui_font_source.as_deref().unwrap_or("unknown"));
    let font_source_key = safe_token(env.ui_font_source_key.as_deref().unwrap_or("unknown"));
    let font_req: String = env
        .ui_font_requested_face
        .as_deref()
        .unwrap_or("unknown")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let font_actual: String = env
        .ui_font_actual_family
        .as_deref()
        .unwrap_or("unknown")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let font_mode = safe_token(env.ui_font_mode.as_deref().unwrap_or("unknown"));
    let font_ladder = safe_token(env.ui_font_ladder_probe.as_deref().unwrap_or("none"));
    let font_render = safe_token(
        env.ui_font_render_mode
            .as_deref()
            .unwrap_or("platform_default"),
    );
    let session_status = safe_token(&env.session_status);
    let last_validation = safe_token(&env.last_validation);
    let last_validation_context = safe_token(&env.last_validation_context);
    let meta = format!(
        "app=kordwin\nstage={}\nversion={}\ncreated_unix={ts}\nos={}\narch={}\nui_font_family={safe_font}\nui_font_mode={font_mode}\nui_font_requested_face={font_req}\nui_font_base_weight={}\nui_font_actual_family={font_actual}\nui_font_installed={}\nui_font_source={font_source}\nui_font_source_key={font_source_key}\nui_font_ladder_probe={font_ladder}\nui_font_render_mode={font_render}\ndpi_scale={:.2}\nproxy_mode={}\nsession_status={session_status}\nlogged_in={}\nengine_session_usable={}\nlast_validation={last_validation}\nlast_validation_context={last_validation_context}\nlast_validation_unix={}\nself_check=ok\nlog_whitelist=kordwin-gpui.log,kordwin-gpui.log.1\n",
        env!("APP_STAGE"),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if env.ui_font_base_weight == 0 { 400 } else { env.ui_font_base_weight },
        if env.ui_font_installed { "true" } else { "false" },
        env.dpi_scale,
        if proxy_mode.is_empty() { "Unknown" } else { &proxy_mode },
        env.logged_in,
        env.engine_session_usable,
        env.last_validation_unix
    );
    zip.add_file("meta.txt", meta.as_bytes());
    std::fs::write(&path, zip.finish())?;
    log::info!(
        "diagnostics exported files_whitelisted=2 bundle_bytes={} redacted=true",
        total
    );
    Ok(path)
}

fn read_proxy_doc(data_dir: &Path, store: &Store) -> ProxyConfigDoc {
    if let Ok(Some(raw)) = store.get("proxy.config") {
        if let Ok(doc) = serde_json::from_str::<ProxyConfigDoc>(&raw) {
            return doc;
        }
    }
    if let Ok(raw) = std::fs::read_to_string(data_dir.join("proxy.config")) {
        if let Ok(doc) = serde_json::from_str::<ProxyConfigDoc>(&raw) {
            return doc;
        }
    }
    ProxyConfigDoc::new(Default::default())
}

pub fn load_session(data_dir: &Path) -> SessionInfo {
    audio_config::load_session(data_dir)
}

pub fn rule_from_input(pattern: &str, action: &str) -> Option<Rule> {
    let p = pattern.trim();
    if p.is_empty() {
        return None;
    }
    Some(Rule {
        pattern: p.to_string(),
        action: if action == "direct" {
            RuleAction::Direct
        } else {
            RuleAction::Proxy
        },
    })
}

pub fn apply_proxy_form(
    prev: &kordwin_proxy::ProxyConfig,
    mode: ProxyMode,
    url: String,
    rules: Vec<Rule>,
) -> kordwin_proxy::ProxyConfig {
    let mut cfg = prev.clone();
    cfg.mode = mode;
    cfg.url = if mode == ProxyMode::Manual && !url.trim().is_empty() {
        Some(url.trim().to_string())
    } else {
        None
    };
    cfg.rules = rules;
    cfg
}

pub fn normalize_thumbnail_url(item: &TrackItem) -> Option<String> {
    item.best_thumbnail().map(|t| t.url.clone())
}

pub fn filter_items_for_play(items: &[TrackItem]) -> Vec<TrackItem> {
    items
        .iter()
        .filter(|i| {
            i.video_id
                .as_deref()
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
        })
        .cloned()
        .collect()
}

pub fn detail_tracks_playable(items: &[TrackItem]) -> Vec<TrackItem> {
    filter_items_for_play(items)
}

pub fn page_title(kind: &str) -> &'static str {
    match kind {
        "home" => "首页",
        "search" => "搜索",
        "library" => "曲库",
        "settings" => "设置",
        "playlist" => "歌单",
        "album" => "专辑",
        "artist" => "艺人",
        _ => "Kordwin",
    }
}

pub fn items_with_cover(
    svc: &Services,
    items: &[TrackItem],
    size: ThumbSize,
) -> Vec<Option<PathBuf>> {
    items
        .iter()
        .filter_map(|it| it.best_thumbnail().map(|t| t.url.clone()))
        .map(|u| svc.cover_for(&u, size))
        .collect()
}

pub fn queue_items_preview(items: &[TrackItem], limit: usize) -> Vec<QueueItem> {
    filter_items_for_play(items)
        .into_iter()
        .take(limit)
        .map(|it| QueueItem {
            video_id: it.video_id.clone().unwrap_or_default(),
            title: it.title.clone(),
            artist: it.subtitle_text(),
            duration_secs: it.duration_secs,
            album: None,
            thumbnail_url: it.best_thumbnail().map(|t| t.url.clone()),
        })
        .collect()
}

#[cfg(test)]
mod diagnostics_tests_p9r4 {
    use super::*;

    #[test]
    fn redacts_windows_user_paths_in_all_separator_forms() {
        let a = redact_user_paths(r"D:\a\C:\Users\alice\AppData\Local\Kordwin\logs\x.log ok");
        assert!(!a.contains("alice"));
        assert!(a.contains(r"C:\Users\<redacted>\AppData"));
        let b = redact_user_paths("file:///C:/Users/bob/Data/file.txt");
        assert!(!b.contains("bob"));
        assert!(b.contains("C:/Users/<redacted>/Data"));
        let c = redact_user_paths(r#"{"p":"C:\\Users\\carol\\AppData\\Roaming"}"#);
        assert!(!c.contains("carol"));
        assert!(c.contains("<redacted>"));
    }

    #[test]
    fn sanitizes_sensitive_lines_controls_and_long_lines() {
        let raw = b"2026 INFO normal line\nCookie: SAPISID=supersecret\nAuthorization: SAPISIDHASH 1_abc\nquery https://x/?search_query=private\nlong ";
        let mut input = raw.to_vec();
        input.extend(std::iter::repeat_n(b'x', 5000));
        input.push(b'\n');
        let out = String::from_utf8(sanitize_log_bytes(&input)).unwrap();
        assert!(out.contains("normal line"));
        assert!(!out.contains("supersecret"));
        assert!(!out.contains("SAPISIDHASH"));
        assert!(!out.contains("private"));
        assert_eq!(out.matches("[redacted line]").count(), 3);
        assert!(out.contains("[truncated]"));
    }

    #[test]
    fn diagnostics_bundle_is_whitelist_only_and_redacted() {
        let base = std::env::temp_dir().join(format!(
            "kordwin-diag-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let logs = base.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        // Legacy logs must never be included.
        std::fs::write(logs.join("bridge.log"), "old bridge log\n").unwrap();
        std::fs::write(logs.join("cmp-ui.log"), "old cmp log\n").unwrap();
        std::fs::write(logs.join("sidecar-stderr.log"), "old sidecar\n").unwrap();
        std::fs::write(
            logs.join("kordwin.log"),
            "legacy line C:\\Users\\alice\\secret.txt Cookie: SAPISID=leak\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("kordwin-gpui.log"),
            "2026 INFO kordwin app start stage=P9-R4\npath=C:\\Users\\alice\\AppData\\Local\\Kordwin\nCookie: SAPISID=leak\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("kordwin-gpui.log.1"),
            "2026 INFO previous run path=C:/Users/alice/AppData\n",
        )
        .unwrap();
        // Seed unrelated files that must not be bundled.
        std::fs::write(base.join("kordwin.db"), "not-a-db").unwrap();
        std::fs::write(base.join("proxy.config"), "{\"secret\":\"leak\"}").unwrap();
        let out_dir = base.join("out");
        let env = DiagEnv {
            ui_font: Some("Microsoft YaHei UI".into()),
            dpi_scale: 1.5,
            proxy_mode: "Manual".into(),
            ..Default::default()
        };
        let path = export_diagnostics_bundle(&base, Some(&out_dir), &env).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() <= DIAG_MAX_BUNDLE_BYTES + 64 * 1024);
        let entries = kordwin_core::zip::read_entries(&bytes).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"logs/kordwin-gpui.log"));
        assert!(names.contains(&"logs/kordwin-gpui.log.1"));
        assert!(names.contains(&"meta.txt"));
        for forbidden in [
            "bridge.log",
            "cmp-ui.log",
            "sidecar-stderr.log",
            "logs/kordwin.log",
            "kordwin.db",
            "proxy.config",
        ] {
            assert!(
                !names.iter().any(|n| n.contains(forbidden)),
                "forbidden entry present: {forbidden}"
            );
        }
        let meta_entry = entries.iter().find(|e| e.name == "meta.txt").unwrap();
        let meta_text = String::from_utf8_lossy(&meta_entry.data);
        assert!(meta_text.contains("app=kordwin"));
        assert!(meta_text.contains(&format!("stage={}", env!("APP_STAGE"))));
        assert!(meta_text.contains(&format!("version={}", env!("CARGO_PKG_VERSION"))));
        assert!(meta_text.contains("ui_font_family=Microsoft YaHei UI"));
        assert!(meta_text.contains("proxy_mode=Manual"));
        let cur = entries
            .iter()
            .find(|e| e.name == "logs/kordwin-gpui.log")
            .unwrap();
        let cur_text = String::from_utf8_lossy(&cur.data);
        assert!(cur_text.contains("app start stage="));
        assert!(cur_text.contains("<redacted>"));
        assert!(!cur_text.contains("alice"));
        assert!(!cur_text.contains("leak"));
        let prev = entries
            .iter()
            .find(|e| e.name == "logs/kordwin-gpui.log.1")
            .unwrap();
        let prev_text = String::from_utf8_lossy(&prev.data);
        assert!(!prev_text.contains("alice"));
        assert!(prev_text.contains("<redacted>"));
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod session_tests_p9r4 {
    use super::*;
    use kordwin_ytm_auth::{Cookie, CookieJar};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "kordwin-session-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|t| t.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn seed_valid_cookies(dir: &Path) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|t| t.as_secs() as i64)
            .unwrap_or(0);
        let mut jar = CookieJar::new();
        for (name, value) in [
            ("SAPISID", "fresh_sap"),
            ("SID", "fresh_sid"),
            ("HSID", "h"),
        ] {
            jar.insert(Cookie {
                name: name.into(),
                value: value.into(),
                domain: "music.youtube.com".into(),
                path: "/".into(),
                expires: Some(now + 3600),
                secure: true,
                http_only: true,
            });
        }
        kordwin_ytm_auth::default_store(dir)
            .unwrap()
            .save(&jar)
            .unwrap();
    }

    #[test]
    fn valid_validation_exposes_active_session_and_logout_clears_client_and_store() {
        let dir = temp_dir("logout");
        seed_valid_cookies(&dir);
        let svc = Services::new_with_bootstrap(dir.clone(), false).unwrap();
        // Unvalidated cookies: LoggingIn, never exposed as active/authenticated.
        assert_eq!(svc.session_status(), SessionStatus::LoggingIn);
        assert!(!svc.is_logged_in());
        assert!(!svc.active_session().is_usable());
        let epoch = svc.session_epoch.load(Ordering::SeqCst);
        svc.apply_validation_outcome(ValidationOutcome::Valid, epoch, "test");
        assert_eq!(svc.session_status(), SessionStatus::Authenticated);
        assert!(svc.is_logged_in());
        assert!(svc.active_session().is_usable());
        svc.logout().unwrap();
        assert_eq!(svc.session_status(), SessionStatus::Anonymous);
        assert!(!svc.is_logged_in());
        assert!(!svc.active_session().is_usable());
        let has_client = svc
            .rt()
            .block_on(async { svc.client.lock().await.has_session() });
        assert!(!has_client, "logout must clear API client session");
        let stored = kordwin_ytm_auth::default_store(&dir)
            .unwrap()
            .load()
            .unwrap();
        assert!(
            stored.is_empty(),
            "logout must clear persisted cookie store"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_validation_clears_invalid_login_and_marks_expired() {
        let dir = temp_dir("invalid");
        seed_valid_cookies(&dir);
        let svc = Services::new_with_bootstrap(dir.clone(), false).unwrap();
        let epoch = svc.session_epoch.load(Ordering::SeqCst);
        svc.apply_validation_outcome(ValidationOutcome::Invalid, epoch, "test");
        assert_eq!(svc.session_status(), SessionStatus::Expired);
        assert!(!svc.is_logged_in());
        assert!(!svc.active_session().is_usable());
        assert!(svc.login_message().unwrap().contains("登录"));
        let has_client = svc
            .rt()
            .block_on(async { svc.client.lock().await.has_session() });
        assert!(!has_client);
        let stored = kordwin_ytm_auth::default_store(&dir)
            .unwrap()
            .load()
            .unwrap();
        assert!(stored.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn aborting_login_during_startup_validation_never_sticks_logging_in() {
        let dir = temp_dir("abort");
        let svc = Services::new_with_bootstrap(dir.clone(), false).unwrap();
        {
            let mut rt = svc.session.lock().unwrap();
            rt.status = SessionStatus::LoggingIn;
            rt.pre_login = Some((SessionStatus::LoggingIn, SessionInfo::default()));
            rt.busy = true;
        }
        svc.restore_after_aborted_login("登录已取消，未保存新的登录状态", "cancelled");
        assert_eq!(svc.session_status(), SessionStatus::Anonymous);
        assert!(!svc.is_logged_in());
        assert!(!svc.active_session().is_usable());
        assert!(svc.login_message().unwrap().contains("取消"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn helper_crash_and_duplicate_exit_never_stick_logging_in() {
        let dir = temp_dir("crash");
        let svc = Services::new_with_bootstrap(dir.clone(), false).unwrap();
        for (code, needle) in [(101, "异常退出"), (7, "已有登录窗口"), (6, "已关闭")] {
            svc.session_epoch.fetch_add(1, Ordering::SeqCst);
            {
                let mut rt = svc.session.lock().unwrap();
                rt.status = SessionStatus::LoggingIn;
                rt.pre_login = Some((SessionStatus::Anonymous, SessionInfo::default()));
                rt.busy = true;
            }
            let epoch = svc.session_epoch.load(Ordering::SeqCst);
            svc.complete_login_helper(code, epoch);
            assert_eq!(svc.session_status(), SessionStatus::Anonymous);
            assert!(!svc.is_logging_in());
            assert!(!svc.session.lock().unwrap().busy);
            let msg = svc.login_message().unwrap_or_default();
            assert!(msg.contains(needle), "code={code} msg={msg}");
        }
        {
            let mut rt = svc.session.lock().unwrap();
            rt.status = SessionStatus::LoggingIn;
            rt.pre_login = Some((SessionStatus::Anonymous, SessionInfo::default()));
            rt.busy = true;
        }
        assert!(svc.terminate_login_helper("登录已取消", "cancelled"));
        assert!(!svc.session.lock().unwrap().busy);
        assert_eq!(svc.session_status(), SessionStatus::Anonymous);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_session_clears_stale_client_session_when_store_empty() {
        let dir = temp_dir("refresh");
        let svc = Services::new_with_bootstrap(dir.clone(), false).unwrap();
        svc.rt().block_on(async {
            svc.client
                .lock()
                .await
                .set_session(ytm_api::client::Session {
                    cookie_header: "SAPISID=stale; SID=stale".into(),
                    sapisid: "stale".into(),
                });
        });
        svc.refresh_session();
        let has_client = svc
            .rt()
            .block_on(async { svc.client.lock().await.has_session() });
        assert!(
            !has_client,
            "refresh_session must clear client when no usable cookies"
        );
        assert!(!svc.is_logged_in());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod mock_login_tests_p9r5 {
    use super::*;
    use crate::test_mock::{auth_ok, MockServer};
    use kordwin_ytm_auth::{Cookie, CookieJar};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "kordwin-mock-login-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|t| t.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn seed_cookies(dir: &Path, fresh: bool) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|t| t.as_secs() as i64)
            .unwrap_or(0);
        let mut jar = CookieJar::new();
        for (name, value) in [
            ("SAPISID", "fresh_sap"),
            ("SID", "fresh_sid"),
            ("HSID", "fresh_hsid"),
        ] {
            jar.insert(Cookie {
                name: name.into(),
                value: value.into(),
                domain: "music.youtube.com".into(),
                path: "/".into(),
                expires: Some(if fresh { now + 3600 } else { now - 60 }),
                secure: true,
                http_only: true,
            });
        }
        kordwin_ytm_auth::default_store(dir)
            .unwrap()
            .save(&jar)
            .unwrap();
    }

    #[test]
    fn r16_like_mutation_success_unlike_and_failure_are_real_requests() {
        let dir = temp_dir("r16-like");
        seed_cookies(&dir, true);
        let mock = MockServer::start();
        let svc = Services::new_test_with_base(dir.clone(), Some(mock.base.clone())).unwrap();
        let epoch = svc.session_epoch.load(Ordering::SeqCst);
        svc.complete_login_helper(0, epoch);
        assert_eq!(svc.session_status(), SessionStatus::Authenticated);
        mock.reset_requests();
        assert!(svc.rate_song("mockvid1", true).is_ok());
        assert!(mock.with_state(|s| s.liked_ids.contains(&"mockvid1".to_string())));
        let like_req = mock
            .requests()
            .into_iter()
            .find(|r| r.path.starts_with("/youtubei/v1/like/like"))
            .expect("like/like request");
        assert!(auth_ok(&like_req.headers, "https://music.youtube.com"));
        assert!(like_req.body.contains("mockvid1"));
        assert!(svc.rate_song("mockvid1", false).is_ok());
        assert!(mock.count_path("/youtubei/v1/like/removelike") >= 1);
        assert!(!mock.with_state(|s| s.liked_ids.contains(&"mockvid1".to_string())));
        mock.with_state(|s| s.like_fail = true);
        let err = svc.rate_song("mockvid2", true).unwrap_err();
        assert!(!err.is_empty());
        assert!(mock.count_path("/youtubei/v1/like/like") >= 2);
        // Logout/anonymous must not emit a like request.
        mock.reset_requests();
        let _ = svc.logout();
        assert!(svc.rate_song("mockvid2", true).is_err());
        assert_eq!(mock.count_path("/youtubei/v1/like/"), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_cookie_is_anonymous_and_makes_no_signed_request() {
        let dir = temp_dir("expired");
        seed_cookies(&dir, false);
        let mock = MockServer::start();
        let svc = Services::new_test_with_base(dir.clone(), Some(mock.base.clone())).unwrap();
        assert_eq!(svc.session_status(), SessionStatus::Anonymous);
        assert!(!svc.is_logged_in());
        assert!(!svc.active_session().is_usable());
        assert_eq!(mock.count_path("/youtubei/v1/"), 0);
        let report = svc.self_check_report();
        assert!(report.contains("session_status=Anonymous"));
        assert!(!report.contains("fresh_sap") && !report.contains("fresh_sid"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_cookie_helper_flow_validates_authenticates_library_probes_and_logout_clears() {
        let dir = temp_dir("flow");
        seed_cookies(&dir, true);
        let mock = MockServer::start();
        let svc = Services::new_test_with_base(dir.clone(), Some(mock.base.clone())).unwrap();
        assert_eq!(svc.session_status(), SessionStatus::LoggingIn);
        assert!(
            !svc.active_session().is_usable(),
            "unvalidated never active"
        );
        let epoch = svc.session_epoch.load(Ordering::SeqCst);
        svc.complete_login_helper(0, epoch);
        assert_eq!(svc.session_status(), SessionStatus::Authenticated);
        assert!(svc.is_logged_in());
        assert!(svc.active_session().is_usable());
        let reqs = mock.requests();
        let acct = reqs
            .iter()
            .find(|r| r.path.starts_with("/youtubei/v1/account/account_menu"))
            .expect("account validation request");
        assert!(auth_ok(&acct.headers, "https://music.youtube.com"));
        // Signed-in library probe: five legal browse sections requested.
        // A section request may lose a loopback race under a busy parallel test
        // process; library() degrades to partial success, so retry once before
        // asserting that a clean probe emits all five browse requests.
        mock.reset_requests();
        let mut lib = svc.load_library();
        if mock.count_path("/youtubei/v1/browse") < 5 {
            mock.reset_requests();
            lib = svc.load_library();
        }
        assert!(lib.is_ok(), "mock library should load: {:?}", lib.err());
        assert_eq!(mock.count_path("/youtubei/v1/browse"), 5);
        let report = svc.self_check_report();
        assert!(report.contains("session_status=Authenticated"));
        assert!(report.contains("logged_in=true"));
        assert!(report.contains("last_validation=valid"));
        for secret in [
            "fresh_sap",
            "fresh_sid",
            "fresh_hsid",
            "mock@example.invalid",
        ] {
            assert!(!report.contains(secret), "self-check leaked {secret}");
        }
        // Logout clears persisted store, client session, active credentials.
        svc.logout().unwrap();
        assert_eq!(svc.session_status(), SessionStatus::Anonymous);
        assert!(!svc.is_logged_in());
        assert!(!svc.active_session().is_usable());
        let has_client = svc
            .rt()
            .block_on(async { svc.client.lock().await.has_session() });
        assert!(!has_client);
        let stored = kordwin_ytm_auth::default_store(&dir)
            .unwrap()
            .load()
            .unwrap();
        assert!(stored.is_empty());
        let report_after = svc.self_check_report();
        assert!(report_after.contains("session_status=Anonymous"));
        assert!(report_after.contains("logged_in=false"));
        assert!(!report_after.contains("fresh_sap"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejected_or_incomplete_login_is_expired_with_actionable_message_and_clears_store() {
        let dir = temp_dir("reject");
        seed_cookies(&dir, true);
        let mock = MockServer::start();
        mock.with_state(|s| s.account_signed_in = false);
        let svc = Services::new_test_with_base(dir.clone(), Some(mock.base.clone())).unwrap();
        let epoch = svc.session_epoch.load(Ordering::SeqCst);
        svc.complete_login_helper(0, epoch);
        assert_eq!(svc.session_status(), SessionStatus::Expired);
        assert!(!svc.is_logged_in());
        assert!(!svc.active_session().is_usable());
        let msg = svc.login_message().unwrap_or_default();
        assert!(msg.contains("登录"), "readable login error: {msg}");
        let stored = kordwin_ytm_auth::default_store(&dir)
            .unwrap()
            .load()
            .unwrap();
        assert!(stored.is_empty(), "invalid login clears stale cookies");
        let report = svc.self_check_report();
        assert!(report.contains("session_status=Expired"));
        assert!(report.contains("last_validation=invalid"));
        assert!(!report.contains("fresh_sap"));

        // Login page load failure (helper exit code 5): readable retry hint,
        // status restored to anonymous, not a silent instant close.
        let dir2 = temp_dir("loadfail");
        seed_cookies(&dir2, true);
        let svc2 = Services::new_test_with_base(dir2.clone(), Some(mock.base.clone())).unwrap();
        let epoch2 = svc2.session_epoch.load(Ordering::SeqCst);
        svc2.complete_login_helper(5, epoch2);
        assert_eq!(svc2.session_status(), SessionStatus::Anonymous);
        assert!(!svc2.is_logged_in());
        let msg2 = svc2.login_message().unwrap_or_default();
        assert!(msg2.contains("加载失败"), "load failure hint: {msg2}");
        assert!(!msg2.contains("fresh_sap"));
        let report2 = svc2.self_check_report();
        assert!(report2.contains("last_validation=load_failed"));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn diagnostics_meta_carries_self_check_fields_without_secrets() {
        let dir = temp_dir("diag");
        seed_cookies(&dir, true);
        let mock = MockServer::start();
        let svc = Services::new_test_with_base(dir.clone(), Some(mock.base.clone())).unwrap();
        svc.set_ui_context("Segoe UI", "system_font", "spi", 1.25);
        let epoch = svc.session_epoch.load(Ordering::SeqCst);
        svc.complete_login_helper(0, epoch);
        let out = dir.join("out");
        let path = svc.export_diagnostics_to(Some(&out)).unwrap();
        let entries = kordwin_core::zip::read_entries(&std::fs::read(&path).unwrap()).unwrap();
        let meta = entries
            .iter()
            .find(|e| e.name == "meta.txt")
            .map(|e| String::from_utf8_lossy(&e.data).to_string())
            .unwrap();
        assert!(meta.contains("ui_font_source=system_font"));
        assert!(meta.contains("ui_font_source_key=spi"));
        assert!(meta.contains("session_status=Authenticated"));
        assert!(meta.contains("last_validation=valid"));
        for secret in [
            "fresh_sap",
            "fresh_sid",
            "mock@example.invalid",
            "127.0.0.1",
        ] {
            assert!(!meta.contains(secret), "diagnostics meta leaked {secret}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod p9r13_cover_tests {
    use super::*;

    #[test]
    fn atomic_png_write_validates_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("kordwin-r13-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        let out = dir.join("cover.png");
        save_png_atomic(&img, &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------------------
// R21 lyrics providers (public, key-less APIs; no secrets or song names logged)
// ---------------------------------------------------------------------------

fn lyrics_url_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn lyrics_norm(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn lyrics_score(
    title: &str,
    artist: &str,
    cand_title: &str,
    cand_artist: &str,
    cand_dur: Option<f64>,
    target_dur: f64,
) -> i32 {
    let tt = lyrics_norm(title);
    let ct = lyrics_norm(cand_title);
    let ta = lyrics_norm(artist);
    let ca = lyrics_norm(cand_artist);
    let mut score = 0;
    if !tt.is_empty() && !ct.is_empty() {
        if tt == ct {
            score += 100;
        } else if ct.contains(&tt) || tt.contains(&ct) {
            score += 55;
        } else {
            // partial token overlap
            let common = tt.chars().filter(|c| ct.contains(*c)).count();
            let ratio = common as f32 / tt.chars().count().max(1) as f32;
            if ratio >= 0.75 {
                score += 25;
            }
        }
    }
    if !ta.is_empty() && !ca.is_empty() {
        if ca.contains(&ta) || ta.contains(&ca) {
            score += 45;
        } else {
            let common = ta.chars().filter(|c| ca.contains(*c)).count();
            if common as f32 / ta.chars().count().max(1) as f32 >= 0.6 {
                score += 15;
            }
        }
    }
    if let Some(d) = cand_dur {
        if target_dur > 1.0 && d > 1.0 {
            let diff = (d - target_dur).abs();
            if diff <= 3.0 {
                score += 35;
            } else if diff <= 15.0 {
                score += 12;
            } else if diff > 90.0 {
                score -= 20;
            }
        }
    }
    score
}

fn lyrics_json_string(v: &serde_json::Value, path: &str) -> Option<String> {
    v.pointer(path)
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
}

async fn fetch_netease_lyrics(
    eg: &Egress,
    title: &str,
    artist: &str,
    duration_secs: f64,
) -> Result<Option<crate::lyrics::LyricsDoc>, &'static str> {
    if title.trim().is_empty() {
        return Ok(None);
    }
    let search_url = format!(
        "https://music.163.com/api/search/get/web?s={}&type=1&limit=10",
        lyrics_url_encode(&format!("{} {}", title.trim(), artist.trim()))
    );
    let (status, body) =
        match tokio::time::timeout(Duration::from_secs(7), eg.get_text(&search_url)).await {
            Ok(Ok((st, b))) => (st, b),
            Ok(Err(_)) => return Err("transport"),
            Err(_) => return Err("timeout"),
        };
    if !(200..300).contains(&status) {
        return Err("http");
    }
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|_| "json")?;
    let Some(songs) = v.pointer("/result/songs").and_then(|x| x.as_array()) else {
        return Ok(None);
    };
    if songs.is_empty() {
        return Ok(None);
    }
    let mut best: Option<(i32, i64)> = None;
    for song in songs {
        let Some(id) = song.get("id").and_then(|x| x.as_i64()) else {
            continue;
        };
        let ct = song.get("name").and_then(|x| x.as_str()).unwrap_or("");
        let ca = song
            .get("artists")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.get("name").and_then(|s| s.as_str()))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let dur_ms = song.get("duration").and_then(|x| x.as_i64()).unwrap_or(0);
        let cand_dur = (dur_ms > 0).then_some(dur_ms as f64 / 1000.0);
        let score = lyrics_score(title, artist, ct, &ca, cand_dur, duration_secs);
        if best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, id));
        }
    }
    let Some((best_score, song_id)) = best else {
        return Ok(None);
    };
    if best_score < 25 {
        return Ok(None);
    }
    let lyric_url = format!(
        "https://music.163.com/api/song/lyric/v1?id={song_id}&cp=false&lv=1&kv=1&tv=-1&rv=-1"
    );
    let (st2, body2) =
        match tokio::time::timeout(Duration::from_secs(7), eg.get_text(&lyric_url)).await {
            Ok(Ok((st, b))) => (st, b),
            Ok(Err(_)) => return Err("lyric_transport"),
            Err(_) => return Err("lyric_timeout"),
        };
    if !(200..300).contains(&st2) {
        return Err("lyric_http");
    }
    let lv: serde_json::Value = serde_json::from_str(&body2).map_err(|_| "lyric_json")?;
    if lv.get("nolyric").and_then(|x| x.as_bool()) == Some(true) {
        return Ok(Some(crate::lyrics::LyricsDoc {
            source: "netease".into(),
            status: "instrumental".into(),
            provider_id: Some(song_id.to_string()),
            instrumental: true,
            ..Default::default()
        }));
    }
    let lrc = lyrics_json_string(&lv, "/lrc/lyric");
    let yrc = lyrics_json_string(&lv, "/yrc/lyric");
    let original = match (lrc, yrc) {
        (Some(l), Some(y)) => {
            // Prefer whichever parses into more display lines (YRC usually has word timing).
            let (lc, lt) = crate::lyrics::parse_track_meta(&l);
            let (yc, yt) = crate::lyrics::parse_track_meta(&y);
            if yc >= lc && yc > 0 && (yt || lt) {
                y
            } else {
                l
            }
        }
        (Some(l), None) => l,
        (None, Some(y)) => y,
        (None, None) => return Ok(None),
    };
    let translation = lyrics_json_string(&lv, "/tlyric/lyric")
        .or_else(|| lyrics_json_string(&lv, "/ytlrc/lyric"));
    let romanization = lyrics_json_string(&lv, "/romalrc/lyric")
        .or_else(|| lyrics_json_string(&lv, "/yromalrc/lyric"));
    let (line_count, _had_timing) = crate::lyrics::parse_track_meta(&original);
    if line_count == 0 {
        // Some catalog rows only return credit metadata; fall back to LRCLIB.
        return Ok(None);
    }
    let instrumental = original.contains("纯音乐，请欣赏") && line_count <= 1;
    Ok(Some(crate::lyrics::LyricsDoc {
        source: "netease".into(),
        status: if instrumental {
            "instrumental".into()
        } else {
            "ok".into()
        },
        original,
        translation,
        romanization,
        provider_id: Some(song_id.to_string()),
        instrumental,
        detail: format!("score={best_score}"),
    }))
}

async fn fetch_lrclib_lyrics(
    eg: &Egress,
    title: &str,
    artist: &str,
    duration_secs: f64,
) -> Result<Option<crate::lyrics::LyricsDoc>, &'static str> {
    if title.trim().is_empty() {
        return Ok(None);
    }
    let url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}&limit=8",
        lyrics_url_encode(title.trim()),
        lyrics_url_encode(artist.trim())
    );
    let (status, body) = match tokio::time::timeout(Duration::from_secs(7), eg.get_text(&url)).await
    {
        Ok(Ok((st, b))) => (st, b),
        Ok(Err(_)) => return Err("transport"),
        Err(_) => return Err("timeout"),
    };
    if !(200..300).contains(&status) {
        return Err("http");
    }
    let arr: serde_json::Value = serde_json::from_str(&body).map_err(|_| "json")?;
    let Some(items) = arr.as_array() else {
        return Ok(None);
    };
    let mut best: Option<(i32, &serde_json::Value)> = None;
    for it in items {
        let ct = it.get("trackName").and_then(|x| x.as_str()).unwrap_or("");
        let ca = it.get("artistName").and_then(|x| x.as_str()).unwrap_or("");
        let dur = it.get("duration").and_then(|x| x.as_f64());
        let score = lyrics_score(title, artist, ct, ca, dur, duration_secs);
        if best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, it));
        }
    }
    let Some((best_score, item)) = best else {
        return Ok(None);
    };
    if best_score < 20 {
        return Ok(None);
    }
    let instrumental = item.get("instrumental").and_then(|x| x.as_bool()) == Some(true);
    if instrumental {
        return Ok(Some(crate::lyrics::LyricsDoc {
            source: "lrclib".into(),
            status: "instrumental".into(),
            provider_id: item.get("id").map(|x| x.to_string()),
            instrumental: true,
            ..Default::default()
        }));
    }
    let original = item
        .get("syncedLyrics")
        .and_then(|x| x.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| item.get("plainLyrics").and_then(|x| x.as_str()))
        .map(|s| s.to_string());
    let Some(original) = original else {
        return Ok(None);
    };
    let (line_count, _) = crate::lyrics::parse_track_meta(&original);
    if line_count == 0 {
        return Ok(None);
    }
    Ok(Some(crate::lyrics::LyricsDoc {
        source: "lrclib".into(),
        status: "ok".into(),
        original,
        provider_id: item.get("id").map(|x| x.to_string()),
        detail: format!("score={best_score}"),
        ..Default::default()
    }))
}
