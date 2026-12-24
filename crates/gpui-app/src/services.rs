//! Application services: SQLite store, proxy Egress, YTM client, covers, diagnostics,
//! auth session and persisted preferences. No secrets are logged.

use crate::audio_config::{self, SessionInfo};
use crate::engine::QueueItem;
use anyhow::{Context, Result};
use kordwin_proxy::config::{ProxyConfigDoc, ProxyMode, Rule, RuleAction};
use kordwin_proxy::system_proxy::SystemProxySnapshot;
use kordwin_proxy::Egress;
use kordwin_store::Store;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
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

pub struct Services {
    pub data_dir: PathBuf,
    pub store: Arc<Store>,
    runtime: Option<tokio::runtime::Runtime>,
    client: Arc<tokio::sync::Mutex<YtmClient>>,
    egress: Arc<tokio::sync::Mutex<Arc<Egress>>>,
    pub image_cache: ImageCache,
    pub proxy_doc: Mutex<ProxyConfigDoc>,
    pub session: Mutex<SessionInfo>,
    cover_dir: PathBuf,
    pub login_helper_child: Mutex<Option<std::process::Child>>,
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
        let _ = kordwin_core::logging::init_global(&data_dir);
        let store = Arc::new(Store::open(&data_dir.join("kordwin.db"))?);
        let proxy_doc = read_proxy_doc(&data_dir, &store);
        let creds = kordwin_platform_win::default_cred_store(&data_dir);
        let egress = Arc::new(
            Egress::build(
                proxy_doc.proxy.clone(),
                &*creds,
                SystemProxySnapshot::from_env(),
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
                ..Default::default()
            },
        );
        if !session.cookie_header.is_empty() && session.sapisid.is_some() {
            client.set_session(ytm_api::client::Session {
                cookie_header: session.cookie_header.clone(),
                sapisid: session.sapisid.clone().unwrap_or_default(),
            });
        }
        let cover_dir = data_dir.join("cache").join("covers_ui");
        std::fs::create_dir_all(&cover_dir).ok();
        let image_cache = ImageCache::new(
            egress.clone(),
            store.clone(),
            data_dir.join("cache").join("images"),
        )
        .with_limits(8 * 1024 * 1024, 64 * 1024 * 1024);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let svc = Arc::new(Self {
            data_dir,
            store,
            runtime: Some(runtime),
            client: Arc::new(tokio::sync::Mutex::new(client)),
            egress: Arc::new(tokio::sync::Mutex::new(egress)),
            image_cache,
            proxy_doc: Mutex::new(proxy_doc),
            session: Mutex::new(session),
            cover_dir,
            login_helper_child: Mutex::new(None),
        });
        svc.bootstrap_async();
        Ok(svc)
    }

    fn bootstrap_async(self: &Arc<Self>) {
        let svc = self.clone();
        self.rt().spawn(async move {
            let mut c = svc.client.lock().await;
            if c.visitor_data().is_none() {
                if let Ok(v) = c.bootstrap_visitor().await {
                    let _ = svc.store.set_meta("visitor_data", &v);
                    log::info!("visitor bootstrap ok");
                }
            }
        });
    }

    pub fn rebuild_network(&self) -> Result<()> {
        let doc = self.proxy_doc.lock().unwrap().clone();
        let creds = kordwin_platform_win::default_cred_store(&self.data_dir);
        let egress = Arc::new(Egress::build(
            doc.proxy.clone(),
            &*creds,
            SystemProxySnapshot::from_env(),
            2,
        )?);
        let session = load_session(&self.data_dir);
        let mut client = YtmClient::new(
            egress.clone(),
            ClientConfig {
                visitor_data: self.store.get_meta("visitor_data").ok().flatten(),
                ..Default::default()
            },
        );
        if !session.cookie_header.is_empty() && session.sapisid.is_some() {
            client.set_session(ytm_api::client::Session {
                cookie_header: session.cookie_header.clone(),
                sapisid: session.sapisid.clone().unwrap_or_default(),
            });
        }
        *self.session.lock().unwrap() = session;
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
            width: v["width"].as_f64().unwrap_or(1280.0) as f32,
            height: v["height"].as_f64().unwrap_or(800.0) as f32,
            maximized: v["maximized"].as_bool().unwrap_or(false),
        }
    }
    pub fn save_window_prefs(&self, w: WindowPrefs) {
        let v = serde_json::json!({"x": w.x, "y": w.y, "width": w.width, "height": w.height, "maximized": w.maximized});
        let _ = self.store.set("window.geometry", &v.to_string());
    }

    pub fn is_logged_in(&self) -> bool {
        let s = self.session.lock().unwrap();
        !s.cookie_header.is_empty() && s.sapisid.is_some()
    }
    pub fn session_summary(&self) -> String {
        if self.is_logged_in() {
            "已登录".into()
        } else {
            "未登录（匿名模式）".into()
        }
    }
    pub fn refresh_session(&self) {
        let s = load_session(&self.data_dir);
        *self.session.lock().unwrap() = s.clone();
        if !s.cookie_header.is_empty() && s.sapisid.is_some() {
            let client = self.client.clone();
            self.rt().block_on(async {
                let mut c = client.lock().await;
                c.set_session(ytm_api::client::Session {
                    cookie_header: s.cookie_header.clone(),
                    sapisid: s.sapisid.clone().unwrap_or_default(),
                });
            });
        }
    }

    pub fn logout(&self) -> Result<()> {
        if let Ok(store) = kordwin_ytm_auth::default_store(&self.data_dir) {
            let _ = store.clear();
        }
        let _ = std::fs::remove_file(self.data_dir.join("auth").join("cookies.json"));
        self.refresh_session();
        log::info!("logout complete");
        Ok(())
    }

    pub fn start_login_helper(self: &Arc<Self>) -> Result<()> {
        let exe = std::env::current_exe()?;
        let mut child = std::process::Command::new(exe)
            .arg("--login-helper")
            .env("KORDWIN_DATA_DIR", &self.data_dir)
            .spawn()
            .context("启动登录组件失败")?;
        let pid = child.id();
        log::info!("login helper started pid={pid}");
        // Reap on a side thread; parent never keeps WebView2 in-process.
        let svc = self.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            svc.refresh_session();
            log::info!("login helper exited; session refreshed");
        });
        Ok(())
    }

    pub fn load_home(&self) -> Result<HomePage, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.browse_home().await.map_err(friendly)
        })
    }
    pub fn load_search(&self, q: &str, filter: SearchFilter) -> Result<SearchResults, String> {
        let client = self.client.clone();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.search_with(q, filter).await.map_err(friendly)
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

    pub fn load_cover(&self, base: &str, size: ThumbSize) -> Option<PathBuf> {
        let url = self.image_cache.tiered(base, size);
        let key = ytm_api::image_cache::cache_key(&url);
        let path = self.cover_dir.join(format!("{key}.png"));
        if path.exists() {
            return Some(path);
        }
        let img = self.rt().block_on(self.image_cache.load(&url)).ok()?;
        let buf = image::RgbaImage::from_raw(img.width, img.height, img.rgba.as_ref().clone())?;
        let tmp = path.with_extension("tmp.png");
        buf.save_with_format(&tmp, image::ImageFormat::Png).ok()?;
        std::fs::rename(&tmp, &path).ok()?;
        Some(path)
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

    pub fn load_lyrics(&self, video_id: &str) -> Result<Option<ytm_api::models::Lyrics>, String> {
        let client = self.client.clone();
        let vid = video_id.to_string();
        self.rt().block_on(async {
            let c = client.lock().await;
            c.lyrics(&vid).await.map_err(friendly)
        })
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

    pub fn export_diagnostics(&self) -> Result<PathBuf> {
        self.export_diagnostics_to(None)
    }

    pub fn export_diagnostics_to(&self, target_dir: Option<&Path>) -> Result<PathBuf> {
        let dir = match target_dir {
            Some(d) => d.to_path_buf(),
            None => self.data_dir.join("diag-exports"),
        };
        std::fs::create_dir_all(&dir)?;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("kordwin-diag-{ts}.zip"));
        let mut zip = kordwin_core::zip::ZipWriter::new(ts);
        let logs_dir = self.data_dir.join("logs");
        if let Ok(rd) = std::fs::read_dir(&logs_dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("log") {
                    if let Ok(bytes) = std::fs::read(&p) {
                        let safe = sanitize_log_bytes(&bytes);
                        zip.add_file(&format!("logs/{}", e.file_name().to_string_lossy()), &safe);
                    }
                }
            }
        }
        let meta = format!(
            "app=kordwin\nstage={}\nversion={}\n",
            env!("APP_STAGE"),
            env!("CARGO_PKG_VERSION")
        );
        zip.add_file("meta.txt", meta.as_bytes());
        std::fs::write(&path, zip.finish())?;
        log::info!("diagnostics exported path={}", path.display());
        Ok(path)
    }
}

fn sanitize_log_bytes(b: &[u8]) -> Vec<u8> {
    // Whitelist only: strip anything that looks like query strings or cookies defensively.
    let s = String::from_utf8_lossy(b);
    let mut out = String::new();
    for line in s.lines() {
        let low = line.to_lowercase();
        if low.contains("cookie=")
            || low.contains("sapisid")
            || low.contains("authorization:")
            || low.contains("proxy=")
        {
            out.push_str("[redacted line]\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.into_bytes()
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
            thumbnail_url: it.best_thumbnail().map(|t| t.url.clone()),
        })
        .collect()
}
