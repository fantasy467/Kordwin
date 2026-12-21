use crate::boot::{Boot, WELCOME_DONE_KEY};
use crate::form::{FieldError, FormField, ManualKind, NetworkForm};
use crate::shell::{DetailKind, Route, SettingsTab, ShellState};
use eframe::egui;
use pearl_core::cred::CredStore;
use pearl_core::events::EventBus;
use pearl_core::state::{NetworkState, NetworkStatus, StatusReason};
use pearl_engine::backend::MockBackend;
use pearl_engine::dual::DualChannel;
use pearl_engine::native::NativeBackend;
use pearl_engine::queue::{QueueOp, QueueState, TrackRef};
use pearl_engine::PlayerController;
use pearl_proxy::{
    DiagnosisReport, Egress, EgressManager, ProxyConfig, ProxyConfigDoc, ProxyMode, RuleAction,
};
use pearl_store::Store;
use pearl_ui_kit::i18n::{state_tip, status_label, t, Key};
use pearl_ui_kit::tokens::{palette, palette_ctx, Tokens};
use pearl_ui_kit::widgets::{status_capsule, surface_frame};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;
use ytm_api::{ClientConfig, HomePage, TrackItem, YtmClient};

use pearl_ytm_auth::SessionState;
use ytm_api::image_cache::{DecodedImage, ThumbSize};
use ytm_api::{AlbumDetail, ArtistDetail, LibraryPage, PlaylistDetail, SearchResults};

/// Successful home load: (page, fetched_at_unix_secs, visitor_data).
type HomeLoadOk = (HomePage, i64, Option<String>);
/// Failed home load: (user-facing error, visitor_data recovered from response).
type HomeLoadErr = (String, Option<String>);

/// Detail payload for album / playlist / artist pages.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum DetailData {
    Album(AlbumDetail),
    Playlist(PlaylistDetail),
    Artist(ArtistDetail),
}

/// Explore page state (P2-D).
#[derive(Default)]
pub struct ExploreState {
    pub page: Option<HomePage>,
    pub fetched_at: Option<i64>,
    pub loading: bool,
    pub error: Option<String>,
    pub from_cache: bool,
}

/// Search page state (P2-D).
#[derive(Default)]
pub struct SearchState {
    pub input: String,
    pub active_query: String,
    pub results: Option<SearchResults>,
    pub loading: bool,
    pub error: Option<String>,
    pub history: Vec<String>,
    pub debounce_at: Option<Instant>,
}

/// Detail page state (P2-D).
#[derive(Default)]
pub struct DetailState {
    pub kind: Option<crate::shell::DetailKind>,
    pub id: String,
    pub data: Option<DetailData>,
    pub fetched_at: Option<i64>,
    pub loading: bool,
    pub error: Option<String>,
    pub from_cache: bool,
}

/// One decoded texture resident on the UI thread, tracked by byte size.
struct TextureEntry {
    handle: egui::TextureHandle,
    bytes: usize,
    last_used: u64,
}

enum BgMsg {
    Saved(Result<ProxyConfig, String>),
    Diagnostics(DiagnosisReport),
    Home(Result<HomeLoadOk, HomeLoadErr>),
    Explore(Result<(HomePage, i64, bool), String>),
    SearchDone {
        query: String,
        result: Result<SearchResults, String>,
    },
    Detail(Result<(DetailData, i64, bool), String>),
    /// Personal library load. Err: (message, is_auth_error).
    Library(Result<LibraryPage, (String, bool)>),
    /// Lyrics load for a video id: Ok(Some(text)) / Ok(None)=no lyrics.
    LyricsDone {
        video_id: String,
        result: Result<Option<String>, String>,
    },
    Image {
        key: String,
        result: Result<DecodedImage, ()>,
    },
}

/// All UI state and drawing for Pearl (P1 Round 2). Used by the eframe shell and by
/// egui_kittest interaction tests.
pub struct PearlUi {
    pub state: ShellState,
    pub network: NetworkState,
    pub form: NetworkForm,
    pub current_config: ProxyConfig,
    pub diagnostics: Option<DiagnosisReport>,
    pub copied_hint: bool,
    pub show_welcome: bool,
    pub store_error: Option<String>,
    pub save_status: Option<String>,
    pub pending_save: bool,
    pub pending_probe: bool,
    pub frames: u64,
    pub last_probe_frames: Option<u64>,
    pub last_probe_ms: Option<u128>,
    pub search_text: String,
    pub store: Option<Arc<Store>>,
    pub creds: Arc<dyn CredStore>,
    pub manager: Arc<EgressManager>,
    pub runtime: Option<pearl_proxy::runtime::ProxyRuntime>,
    handle: Option<tokio::runtime::Handle>,
    tx: Sender<BgMsg>,
    rx: Receiver<BgMsg>,
    probe_frames_start: Option<u64>,
    probe_started_at: Option<Instant>,
    pub data_dir: PathBuf,
    pub log_path: Option<PathBuf>,
    pub t_db_open_ms: f64,
    pub t_proxy_init_ms: f64,
    pub t_first_frame_ms: Option<f64>,
    pub t_interactive_ms: Option<f64>,
    pub t_home_content_ms: Option<f64>,
    pub home_page: Option<HomePage>,
    pub home_fetched_at: Option<i64>,
    pub home_loading: bool,
    pub home_offline: bool,
    pub home_from_cache: bool,
    pub home_error: Option<String>,
    pub visitor_data: Option<String>,
    // P2-R2 pages & cover cache
    pub explore: ExploreState,
    pub search: SearchState,
    pub detail: DetailState,
    /// P3-A player core (queue state machine + backend on a channel).
    pub player: PlayerController,
    /// Queue drawer visibility (playback bar).
    pub queue_open: bool,
    /// P3-G lyrics for the current track (None = none/hidden).
    pub lyrics: Option<String>,
    pub lyrics_loading: bool,
    /// video_id the current lyrics were fetched for (dedup).
    pub lyrics_requested: Option<String>,
    /// P2-G session state (Anonymous / Authenticated / Expired).
    pub session: SessionState,
    /// Cookie header for music.youtube.com (secret; never logged).
    pub cookie_header: Option<String>,
    /// SAPISID for SAPISIDHASH (secret; never logged).
    pub sapisid: Option<String>,
    /// Personal library (playlists + liked songs) — cache-backed, offline-safe.
    pub library: Option<LibraryPage>,
    pub library_loading: bool,
    pub library_error: Option<String>,
    pub image_cache: Option<ytm_api::image_cache::ImageCache>,
    textures: std::collections::HashMap<String, TextureEntry>,
    texture_seq: u64,
    texture_bytes: usize,
    texture_requests: std::collections::HashSet<String>,
    /// Page-switch perf: navigation → first content frame, cached vs network.
    pub t_page_cached_ms: Option<f64>,
    pub t_page_network_ms: Option<f64>,
    /// Last virtualized list frame cost (update+layout), milliseconds.
    pub last_list_frame_ms: Option<f64>,
    page_nav_at: Option<Instant>,
    page_from_cache: bool,
    last_route: Route,
    process_start: Instant,
}

impl PearlUi {
    /// App entry: constructs UI state and starts the home load in the background.
    pub fn new(boot: Boot, process_start: Instant) -> Self {
        let mut ui = Self::new_inner(boot, process_start);
        ui.start_home_load();
        ui
    }

    /// Headless/tests entry: same UI state without auto-starting network work.
    pub fn new_headless(boot: Boot, process_start: Instant) -> Self {
        Self::new_inner(boot, process_start)
    }

    fn new_inner(boot: Boot, process_start: Instant) -> Self {
        let creds: Arc<dyn CredStore> =
            Arc::from(pearl_platform_win::default_cred_store(&boot.data_dir));
        let runtime = pearl_proxy::runtime::ProxyRuntime::new(2).ok();
        let handle = runtime.as_ref().map(|r| r.handle());
        let system = pearl_platform_win::system_proxy_snapshot();

        let t_proxy = Instant::now();
        let initial_cfg = boot.proxy_doc.proxy.clone();
        let egress = Egress::build(initial_cfg.clone(), creds.as_ref(), system.clone(), 1)
            .unwrap_or_else(|e| {
                log::warn!("initial egress build failed ({e}); falling back to direct");
                Egress::build(ProxyConfig::default(), creds.as_ref(), system.clone(), 1)
                    .expect("direct egress must build")
            });
        let manager = Arc::new(EgressManager::new(egress, system));
        if initial_cfg.mode != ProxyMode::Direct {
            if let Some(h) = &handle {
                let _guard = h.enter();
                if let Err(e) = manager.apply(initial_cfg.clone(), creds.as_ref()) {
                    log::warn!("initial proxy apply failed: {e}");
                } else {
                    manager.set_state(NetworkState::local(StatusReason::NotProbed));
                }
            }
        }
        let t_proxy_init_ms = t_proxy.elapsed().as_secs_f64() * 1000.0;
        // P2-F: cover cache needs a stable Egress snapshot + Store + disk dir.
        let image_cache = boot.store.as_ref().map(|s| {
            ytm_api::image_cache::ImageCache::new(
                manager.snapshot(),
                s.clone(),
                boot.data_dir.join("images"),
            )
        });
        if let Some(c) = &image_cache {
            let c2 = c.clone();
            let _ = std::thread::spawn(move || {
                let removed = c2.cleanup_disk();
                if removed > 0 {
                    log::info!("image disk LRU cleanup removed {removed} files");
                }
            });
        }
        let form = NetworkForm::from_config(&initial_cfg, creds.as_ref());
        let (tx, rx) = mpsc::channel();
        let show_welcome = !boot.welcome_done;
        let (cached_page, cached_at) = match boot.cached_home {
            Some((page, ts)) => (Some(page), Some(ts)),
            None => (None, None),
        };
        let visitor_data = boot.visitor_data.clone();
        Self {
            state: ShellState::default(),
            network: NetworkState::local(StatusReason::NotProbed),
            form,
            current_config: initial_cfg,
            diagnostics: None,
            copied_hint: false,
            show_welcome,
            store_error: boot.store_error.clone(),
            save_status: None,
            pending_save: false,
            pending_probe: false,
            frames: 0,
            last_probe_frames: None,
            last_probe_ms: None,
            search_text: String::new(),
            store: boot.store.clone(),
            creds,
            manager,
            runtime,
            handle,
            tx,
            rx,
            probe_frames_start: None,
            probe_started_at: None,
            data_dir: boot.data_dir,
            log_path: boot.log_path,
            t_db_open_ms: boot.t_db_open_ms,
            t_proxy_init_ms,
            t_first_frame_ms: None,
            t_interactive_ms: None,
            t_home_content_ms: None,
            home_page: cached_page,
            home_fetched_at: cached_at,
            home_loading: false,
            home_offline: false,
            home_from_cache: cached_at.is_some(),
            home_error: None,
            visitor_data,
            explore: ExploreState::default(),
            search: SearchState::default(),
            detail: DetailState::default(),
            session: if boot.session_sapisid.is_some() {
                SessionState::Authenticated
            } else {
                SessionState::Anonymous
            },
            // P3-E dual channel: native-first, bridge fallback. The sandbox
            // resolver has no signed-in player access → every load falls back
            // to the demo bridge backend (stand-in口径; the REAL bridge child
            // spawn is wired at G2 on Windows, same DualChannel shape).
            player: PlayerController::new(
                Box::new(DualChannel::new(
                    Box::new(NativeBackend::new_unconfigured()),
                    Box::new(MockBackend::demo()),
                )),
                EventBus::new(),
            ),
            queue_open: false,
            lyrics: None,
            lyrics_loading: false,
            lyrics_requested: None,
            cookie_header: boot.session_cookie_header.clone(),
            sapisid: boot.session_sapisid.clone(),
            library: boot.cached_library.clone().map(|(p, _)| p),
            library_loading: false,
            library_error: None,
            image_cache,
            textures: std::collections::HashMap::new(),
            texture_seq: 0,
            texture_bytes: 0,
            texture_requests: std::collections::HashSet::new(),
            t_page_cached_ms: None,
            t_page_network_ms: None,
            last_list_frame_ms: None,
            page_nav_at: None,
            page_from_cache: false,
            last_route: Route::Home,
            process_start,
        }
    }

    pub fn handle(&self) -> Option<tokio::runtime::Handle> {
        self.handle.clone()
    }

    fn persist_welcome_done(&self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        if let Some(h) = &self.handle {
            h.spawn_blocking(move || {
                let _ = store.set(WELCOME_DONE_KEY, "1");
            });
        }
    }

    pub fn start_home_load(&mut self) {
        if self.home_loading {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.home_loading = true;
        if self.home_page.is_none() {
            self.home_error = None;
        }
        let egress = self.manager.snapshot();
        let cfg = ClientConfig {
            visitor_data: self.visitor_data.clone(),
            ..Default::default()
        };
        let store = self.store.clone();
        let tx = self.tx.clone();
        handle.spawn(async move {
            let mut client = YtmClient::new(egress, cfg);
            let mut visitor = client.visitor_data().map(String::from);
            if visitor.is_none() {
                if let Ok(v) = client.bootstrap_visitor().await {
                    visitor = Some(v.clone());
                    if let Some(s) = &store {
                        let s2 = s.clone();
                        let v2 = v.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            let _ = s2.set_meta("visitor_data", &v2);
                        })
                        .await;
                    }
                }
            }
            match client.browse_home().await {
                Ok(page) => {
                    let mut ts = now_secs();
                    if let Some(s) = &store {
                        if let Ok(json) = serde_json::to_string(&page) {
                            let s2 = s.clone();
                            if let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || {
                                s2.set_page(crate::boot::HOME_CACHE_KEY, &json, None)
                            })
                            .await
                            {
                                ts = stored;
                            }
                        }
                    }
                    log::info!(
                        "home loaded: sections={} items={} skipped={}",
                        page.sections.len(),
                        page.total_items(),
                        page.skipped_renderers
                    );
                    let _ = tx.send(BgMsg::Home(Ok((page, ts, visitor))));
                }
                Err(e) => {
                    let (reason, suggestion) = ytm_api::error::explain_error(&e);
                    log::warn!("home load failed: {e}");
                    let _ = tx.send(BgMsg::Home(Err((
                        format!("{reason} {suggestion}"),
                        visitor,
                    ))));
                }
            }
        });
    }

    pub fn home_notice_text(&self, now: i64) -> Option<String> {
        self.home_page.as_ref()?;
        if self.home_offline {
            return Some(t(Key::HomeOfflineCache).to_string());
        }
        if self.home_from_cache {
            let ts = self.home_fetched_at.unwrap_or(now);
            let mins = (now - ts).max(0) / 60;
            return Some(format!(
                "{}{}{}",
                t(Key::HomeCachePrefix),
                mins,
                t(Key::HomeCacheSuffix)
            ));
        }
        None
    }

    fn open_item(&mut self, item: &TrackItem) {
        if let Some(id) = &item.browse_id {
            let kind = match item.page_type.as_deref() {
                Some(p) if p.contains("ALBUM") => DetailKind::Album,
                Some(p) if p.contains("ARTIST") => DetailKind::Artist,
                _ => DetailKind::Playlist,
            };
            self.state.navigate(Route::Detail(kind, id.clone()));
        } else if let Some(vid) = &item.video_id {
            // P3: a playable track → enqueue + play (queue state machine).
            let thumb = item.best_thumbnail().map(|t| t.url.clone());
            self.play_track_now(
                TrackRef::new(
                    vid,
                    &item.title,
                    &item.artists.join(", "),
                    item.duration_secs,
                )
                .with_thumb(thumb),
            );
            self.state.navigate(Route::NowPlaying);
        }
    }

    /// Enqueue a track at the end and start playing it immediately.
    fn play_track_now(&mut self, track: TrackRef) {
        let idx = self.player.core().queue.len();
        let _ = self.player.handle_op(QueueOp::Enqueue(vec![track.clone()]));
        let _ = self.player.handle_op(QueueOp::Play { index: Some(idx) });
        self.start_lyrics_load(&track.video_id);
    }

    /// Fetch lyrics for a video id (dedup by id; hidden when unavailable).
    fn start_lyrics_load(&mut self, video_id: &str) {
        if self.lyrics_requested.as_deref() == Some(video_id) || self.lyrics_loading {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.lyrics_loading = true;
        let client = self.make_client_with_session();
        let tx = self.tx.clone();
        let vid = video_id.to_string();
        handle.spawn(async move {
            let result = match client.lyrics(&vid).await {
                Ok(opt) => Ok(opt.map(|l| l.text)),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(BgMsg::LyricsDone {
                video_id: vid,
                result,
            });
        });
    }

    // ---------------- P2-R2: page perf, cover textures, page loads ----------------

    fn record_page_perf(&mut self, from_cache: bool) {
        if let Some(t0) = self.page_nav_at.take() {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            if from_cache {
                self.t_page_cached_ms = Some(ms);
            } else {
                self.t_page_network_ms = Some(ms);
            }
        }
    }

    /// Evict least-recently-used egui textures until under 64 MB.
    fn evict_textures(&mut self) {
        while self.texture_bytes > 64 * 1024 * 1024 && !self.textures.is_empty() {
            let victim = self
                .textures
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            let Some(k) = victim else { break };
            if let Some(e) = self.textures.remove(&k) {
                self.texture_bytes = self.texture_bytes.saturating_sub(e.bytes);
            }
        }
    }

    /// Touch a texture as recently used (call from render). Returns its handle.
    fn use_texture(&mut self, key: &str) -> Option<egui::TextureHandle> {
        self.texture_seq += 1;
        let seq = self.texture_seq;
        let e = self.textures.get_mut(key)?;
        e.last_used = seq;
        Some(e.handle.clone())
    }

    /// Ensure a cover is loading: texture resident → no-op; already requested → no-op;
    /// otherwise spawn a background Egress fetch (never on the UI thread).
    fn request_cover(&mut self, base: &str, size: ThumbSize) {
        let Some(cache) = self.image_cache.clone() else {
            return;
        };
        let url = cache.tiered(base, size);
        let key = ytm_api::image_cache::cache_key(&url);
        if self.textures.contains_key(&key) || self.texture_requests.contains(&key) {
            return;
        }
        self.texture_requests.insert(key.clone());
        let Some(handle) = self.handle.clone() else {
            self.texture_requests.remove(&key);
            return;
        };
        let tx = self.tx.clone();
        handle.spawn(async move {
            let result = cache.load(&url).await.map_err(|_| ());
            let _ = tx.send(BgMsg::Image { key, result });
        });
    }

    /// Draw a cover: image texture if ready, otherwise a placeholder + kick off load.
    fn cover_ui(&mut self, ui: &mut egui::Ui, base: Option<&str>, size: ThumbSize, dim: f32) {
        let Some(base) = base.filter(|s| !s.is_empty()) else {
            placeholder_box(ui, dim);
            return;
        };
        let cache = self.image_cache.clone();
        let maybe_key = cache
            .as_ref()
            .map(|c| ytm_api::image_cache::cache_key(&c.tiered(base, size)));
        if let Some(ref key) = maybe_key {
            if let Some(handle) = self.use_texture(key) {
                ui.image((handle.id(), egui::vec2(dim, dim)));
                return;
            }
            self.request_cover(base, size);
        }
        placeholder_box(ui, dim);
    }

    fn on_route_enter(&mut self, route: &Route) {
        match route {
            Route::Home => {
                self.page_nav_at = Some(Instant::now());
                self.page_from_cache = self.home_page.is_some();
            }
            Route::Explore => self.start_explore_load(),
            Route::Detail(kind, id) => self.start_detail_load(*kind, id.clone()),
            Route::Library => {
                if self.session.is_authenticated() && self.library.is_none() {
                    self.start_library_load();
                }
            }
            Route::Search | Route::Settings(_) | Route::NowPlaying => {}
        }
    }

    fn maybe_start_search(&mut self, ctx: &egui::Context) {
        let due = self
            .search
            .debounce_at
            .map(|t| Instant::now() >= t)
            .unwrap_or(false);
        if due {
            self.search.debounce_at = None;
            let q = self.search.input.trim().to_string();
            if q.is_empty() {
                self.search.results = None;
                self.search.error = None;
                self.search.loading = false;
                return;
            }
            self.start_search_load(q);
        }
        let _ = ctx;
    }

    /// Build a client with the current session attached (if any).
    fn make_client_with_session(&self) -> YtmClient {
        let egress = self.manager.snapshot();
        let cfg = ClientConfig {
            visitor_data: self.visitor_data.clone(),
            ..Default::default()
        };
        let mut client = YtmClient::new(egress, cfg);
        if let (Some(cookie), Some(sapisid)) = (self.cookie_header.clone(), self.sapisid.clone()) {
            client.set_session(ytm_api::client::Session {
                cookie_header: cookie,
                sapisid,
            });
        }
        client
    }

    /// Signed-in personal library load. 401 → `Expired` (inline banner),
    /// other errors keep cached data visible. Values are never logged.
    fn start_library_load(&mut self) {
        if self.library_loading {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.library_loading = true;
        self.library_error = None;
        let client = self.make_client_with_session();
        let store = self.store.clone();
        let tx = self.tx.clone();
        handle.spawn(async move {
            match client.library().await {
                Ok(page) => {
                    if let Some(s) = &store {
                        // Only the structural model is persisted (no signed-in
                        // response bodies), TTL handled by set_page.
                        if let Ok(json) = serde_json::to_string(&page) {
                            let s2 = s.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                s2.set_page(crate::boot::LIBRARY_CACHE_KEY, &json, None)
                            })
                            .await;
                        }
                    }
                    log::info!(
                        "library loaded: playlists={} liked={} skipped={}",
                        page.playlists.len(),
                        page.liked_songs.len(),
                        page.skipped_renderers
                    );
                    let _ = tx.send(BgMsg::Library(Ok(page)));
                }
                Err(e) => {
                    let is_auth = matches!(e, ytm_api::ApiError::Auth);
                    log::warn!("library load failed: {e} auth={is_auth}");
                    let _ = tx.send(BgMsg::Library(Err((e.to_string(), is_auth))));
                }
            }
        });
    }

    /// Open the login window as a child process (`pearl --login-window`).
    /// A separate process avoids tao/eframe event-loop conflicts; after the
    /// window closes the cookie store is re-read (restores `Authenticated`
    /// when a SAPISID was exported). Real Google login is verified at G2.
    fn spawn_login_window(&mut self) {
        // Tests/CI disable the child-process window (current_exe is the test
        // binary there); relogin state machine is covered via attempt_relogin.
        if std::env::var("PEARL_DISABLE_LOGIN_WINDOW").ok().as_deref() == Some("1") {
            log::info!("login window disabled by PEARL_DISABLE_LOGIN_WINDOW");
            self.attempt_relogin();
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        log::info!("opening login window (child process)");
        let dir = self.data_dir.clone();
        let child = std::process::Command::new(exe)
            .arg("--login-window")
            .arg("--data-dir")
            .arg(&dir)
            .status();
        match child {
            Ok(st) => {
                log::info!("login window closed exit={}", st.code().unwrap_or(-1));
                self.attempt_relogin();
            }
            Err(e) => {
                log::warn!("login window spawn failed: {e}");
            }
        }
    }

    /// Re-read the cookie store after a (re)login; restores `Authenticated`
    /// when a SAPISID is present. Never logs cookie values.
    pub fn attempt_relogin(&mut self) {
        let cs = match pearl_ytm_auth::default_store(&self.data_dir) {
            Ok(cs) => cs,
            Err(_) => return,
        };
        let jar = match cs.load() {
            Ok(j) => j,
            Err(_) => return,
        };
        let header = jar.export_for_domain("music.youtube.com");
        let sapisid = jar
            .value("music.youtube.com", "SAPISID")
            .map(|s| s.to_string());
        match (header.is_empty(), sapisid.is_some()) {
            (false, true) => {
                self.cookie_header = Some(header);
                self.sapisid = sapisid;
                self.session = SessionState::Authenticated;
                self.library_error = None;
                log::info!("session restored after relogin");
                self.start_library_load();
            }
            _ => {
                log::info!("relogin attempt found no usable session");
            }
        }
    }

    fn start_explore_load(&mut self) {
        self.page_nav_at = Some(Instant::now());
        if self.explore.page.is_some() {
            // Cache hit: content is already resident.
            self.page_from_cache = true;
            self.record_page_perf(true);
            return;
        }
        self.page_from_cache = false;
        self.explore.loading = true;
        self.explore.error = None;
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let egress = self.manager.snapshot();
        let store = self.store.clone();
        let tx = self.tx.clone();
        handle.spawn(async move {
            // Prefer cached page (30-min TTL handled in UI notice); refresh network in background.
            if let Some(s) = &store {
                if let Ok(Some(p)) = s.get_page(crate::boot::EXPLORE_CACHE_KEY) {
                    if let Ok(page) = serde_json::from_str::<HomePage>(&p.json) {
                        let _ = tx.send(BgMsg::Explore(Ok((page, p.fetched_at, true))));
                    }
                }
            }
            let cfg = ClientConfig {
                ..Default::default()
            };
            let client = YtmClient::new(egress, cfg);
            match client.browse_explore().await {
                Ok(page) => {
                    let mut ts = now_secs();
                    if let Some(s) = &store {
                        if let Ok(json) = serde_json::to_string(&page) {
                            let s2 = s.clone();
                            if let Ok(Ok(v)) = tokio::task::spawn_blocking(move || {
                                s2.set_page(crate::boot::EXPLORE_CACHE_KEY, &json, None)
                            })
                            .await
                            {
                                ts = v;
                            }
                        }
                    }
                    let _ = tx.send(BgMsg::Explore(Ok((page, ts, false))));
                }
                Err(e) => {
                    let (reason, suggestion) = ytm_api::error::explain_error(&e);
                    let _ = tx.send(BgMsg::Explore(Err(format!("{reason} {suggestion}"))));
                }
            }
        });
    }

    fn start_search_load(&mut self, query: String) {
        self.search.active_query = query.clone();
        self.search.loading = true;
        self.search.error = None;
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let egress = self.manager.snapshot();
        let cfg = ClientConfig {
            visitor_data: self.visitor_data.clone(),
            ..Default::default()
        };
        let tx = self.tx.clone();
        let q2 = query.clone();
        handle.spawn(async move {
            let client = YtmClient::new(egress, cfg);
            let result = match client.search(&q2).await {
                Ok(r) => Ok(r),
                Err(e) => {
                    let (reason, suggestion) = ytm_api::error::explain_error(&e);
                    Err(format!("{reason} {suggestion}"))
                }
            };
            let _ = tx.send(BgMsg::SearchDone { query, result });
        });
    }

    fn start_detail_load(&mut self, kind: crate::shell::DetailKind, id: String) {
        self.page_nav_at = Some(Instant::now());
        // Reuse detail data if same id.
        if self.detail.id == id && self.detail.data.is_some() {
            self.page_from_cache = true;
            self.record_page_perf(true);
            return;
        }
        self.page_from_cache = false;
        self.detail.kind = Some(kind);
        self.detail.id = id.clone();
        self.detail.data = None;
        self.detail.loading = true;
        self.detail.error = None;
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let egress = self.manager.snapshot();
        let store = self.store.clone();
        let tx = self.tx.clone();
        let cache_key = format!("detail:{}:{}", kind.as_str(), id);
        handle.spawn(async move {
            if let Some(s) = &store {
                if let Ok(Some(p)) = s.get_page(&cache_key) {
                    if let Ok(data) = serde_json::from_str::<DetailData>(&p.json) {
                        let _ = tx.send(BgMsg::Detail(Ok((data, p.fetched_at, true))));
                    }
                }
            }
            let cfg = ClientConfig {
                ..Default::default()
            };
            let client = YtmClient::new(egress, cfg);
            let result = match kind {
                crate::shell::DetailKind::Album => client.album(&id).await.map(DetailData::Album),
                crate::shell::DetailKind::Playlist => {
                    client.playlist(&id).await.map(DetailData::Playlist)
                }
                crate::shell::DetailKind::Artist => {
                    client.artist(&id).await.map(DetailData::Artist)
                }
                crate::shell::DetailKind::Track => Err(ytm_api::ApiError::Parse(
                    "track detail deferred to P3".into(),
                )),
            };
            match result {
                Ok(data) => {
                    let mut ts = now_secs();
                    if let (Some(s), Ok(json)) = (&store, serde_json::to_string(&data)) {
                        let s2 = s.clone();
                        if let Ok(Ok(v)) = tokio::task::spawn_blocking(move || {
                            s2.set_page(&cache_key, &json, None)
                        })
                        .await
                        {
                            ts = v;
                        }
                    }
                    let _ = tx.send(BgMsg::Detail(Ok((data, ts, false))));
                }
                Err(e) => {
                    let (reason, suggestion) = ytm_api::error::explain_error(&e);
                    let _ = tx.send(BgMsg::Detail(Err(format!("{reason} {suggestion}"))));
                }
            }
        });
    }

    fn start_probe_only(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.pending_probe = true;
        self.probe_started_at = Some(Instant::now());
        self.probe_frames_start = Some(self.frames);
        self.network = NetworkState::probing();
        self.manager.set_state(NetworkState::probing());
        let manager = self.manager.clone();
        let tx = self.tx.clone();
        let timeout = self.current_config.timeout_ms;
        handle.spawn(async move {
            let report = manager.run_diagnostics(timeout).await;
            let _ = tx.send(BgMsg::Diagnostics(report));
        });
    }

    fn spawn_save(&mut self) {
        let errs = self.form.validate();
        if !errs.is_empty() {
            self.form.errors = errs;
            self.save_status = None;
            return;
        }
        let Some(store) = self.store.clone() else {
            self.form.errors = vec![FieldError::new(FormField::General, t(Key::ErrNoStore))];
            return;
        };
        let Some(handle) = self.handle.clone() else {
            self.form.errors = vec![FieldError::new(FormField::General, t(Key::ErrSaveFailed))];
            return;
        };
        self.form.errors.clear();
        self.save_status = None;
        self.pending_save = true;
        self.pending_probe = true;
        self.probe_started_at = Some(Instant::now());
        self.probe_frames_start = Some(self.frames);
        self.network = NetworkState::probing();
        self.manager.set_state(NetworkState::probing());

        let form = self.form.clone();
        let creds = self.creds.clone();
        let manager = self.manager.clone();
        let tx = self.tx.clone();
        let existing_auth = self.current_config.auth.clone();
        let h2 = handle.clone();
        let mgr_block = manager.clone();
        handle.spawn(async move {
            let join = tokio::task::spawn_blocking(move || -> Result<ProxyConfig, String> {
                let _guard = h2.enter();
                let cfg = form
                    .build_config(existing_auth, creds.as_ref())
                    .map_err(|e| e.message)?;
                let doc = ProxyConfigDoc::new(cfg.clone());
                let json = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
                store
                    .set(crate::boot::PROXY_CONFIG_KEY, &json)
                    .map_err(|e| format!("{e:#}"))?;
                log::info!("proxy config saved: {}", cfg.redacted_summary());
                mgr_block
                    .apply(cfg.clone(), creds.as_ref())
                    .map_err(|e| format!("{e:#}"))?;
                Ok(cfg)
            });
            match join.await {
                Ok(Ok(cfg)) => {
                    let timeout = cfg.timeout_ms;
                    let _ = tx.send(BgMsg::Saved(Ok(cfg)));
                    let report = manager.run_diagnostics(timeout).await;
                    let _ = tx.send(BgMsg::Diagnostics(report));
                }
                Ok(Err(e)) => {
                    let _ = tx.send(BgMsg::Saved(Err(e)));
                }
                Err(e) => {
                    let _ = tx.send(BgMsg::Saved(Err(format!("后台任务失败: {e}"))));
                }
            }
        });
    }

    fn spawn_retest(&mut self) {
        if self.pending_probe {
            return;
        }
        self.save_status = None;
        self.start_probe_only();
    }

    /// Drain background results (called at the start of every UI frame).
    pub fn poll_background(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMsg::Saved(Ok(cfg)) => {
                    self.pending_save = false;
                    self.current_config = cfg;
                    let preserve_rules = self.form.rules.clone();
                    self.form = NetworkForm::from_config(&self.current_config, self.creds.as_ref());
                    if preserve_rules == self.current_config.rules {
                        self.form.rules = preserve_rules;
                    }
                    self.form.errors.clear();
                    self.save_status = Some(t(Key::SaveOk).to_string());
                    self.network = self.manager.state();
                }
                BgMsg::Saved(Err(e)) => {
                    self.pending_save = false;
                    self.pending_probe = false;
                    let msg = format!("{}{}", t(Key::SaveFailedPrefix), e);
                    self.form.errors = vec![FieldError::new(FormField::General, msg.clone())];
                    self.save_status = Some(msg);
                    self.network = self.manager.state();
                }
                BgMsg::Diagnostics(rep) => {
                    self.pending_probe = false;
                    self.last_probe_frames = self
                        .probe_frames_start
                        .map(|s| self.frames.saturating_sub(s));
                    self.last_probe_ms = self
                        .probe_started_at
                        .take()
                        .map(|t0| t0.elapsed().as_millis());
                    self.network = self.manager.state();
                    if self.network.status == NetworkStatus::Online {
                        self.show_welcome = false;
                    }
                    self.diagnostics = Some(rep);
                    self.copied_hint = false;
                }
                BgMsg::Home(Ok((page, ts, visitor))) => {
                    self.home_loading = false;
                    self.home_page = Some(page);
                    self.home_fetched_at = Some(ts);
                    self.home_offline = false;
                    self.home_from_cache = false;
                    self.home_error = None;
                    if visitor.is_some() {
                        self.visitor_data = visitor;
                    }
                    self.network = NetworkState::online(None);
                    self.manager.set_state(NetworkState::online(None));
                }
                BgMsg::Home(Err((err, visitor))) => {
                    self.home_loading = false;
                    if visitor.is_some() {
                        self.visitor_data = visitor;
                    }
                    self.home_offline = true;
                    if self.home_page.is_some() {
                        self.home_error = None;
                        self.home_from_cache = true;
                    } else {
                        self.home_error = Some(err);
                    }
                    self.network = NetworkState::local(StatusReason::AllProbesFailed);
                    self.manager
                        .set_state(NetworkState::local(StatusReason::AllProbesFailed));
                }
                BgMsg::Explore(Ok((page, ts, from_cache))) => {
                    self.explore.loading = false;
                    self.explore.page = Some(page);
                    self.explore.fetched_at = Some(ts);
                    self.explore.from_cache = from_cache;
                    self.explore.error = None;
                    self.record_page_perf(from_cache);
                }
                BgMsg::Explore(Err(e)) => {
                    self.explore.loading = false;
                    self.explore.error = Some(e);
                }
                BgMsg::SearchDone { query, result } => {
                    if query != self.search.active_query {
                        continue; // stale result from a debounced-away query
                    }
                    self.search.loading = false;
                    match result {
                        Ok(res) => {
                            self.search.results = Some(res);
                            self.search.error = None;
                            if let Some(s) = &self.store {
                                let s2 = s.clone();
                                let q2 = query.clone();
                                if let Some(h) = &self.handle {
                                    h.spawn_blocking(move || {
                                        let _ = s2.record_search(&q2);
                                    });
                                }
                            }
                            self.search.history = self
                                .store
                                .as_ref()
                                .and_then(|s| s.search_history().ok())
                                .unwrap_or_default();
                        }
                        Err(e) => self.search.error = Some(e),
                    }
                }
                BgMsg::Detail(Ok((data, ts, from_cache))) => {
                    self.detail.loading = false;
                    self.detail.data = Some(data);
                    self.detail.fetched_at = Some(ts);
                    self.detail.from_cache = from_cache;
                    self.detail.error = None;
                    self.record_page_perf(from_cache);
                }
                BgMsg::Detail(Err(e)) => {
                    self.detail.loading = false;
                    self.detail.error = Some(e);
                }
                BgMsg::Library(Ok(page)) => {
                    self.library_loading = false;
                    self.library_error = None;
                    self.library = Some(page);
                }
                BgMsg::Library(Err((msg, is_auth))) => {
                    self.library_loading = false;
                    if is_auth {
                        // Session expired: inline banner, cached library stays.
                        self.session = SessionState::Expired;
                        self.library_error = None;
                    } else {
                        self.library_error = Some(msg);
                    }
                }
                BgMsg::LyricsDone { video_id, result } => {
                    self.lyrics_loading = false;
                    self.lyrics_requested = Some(video_id);
                    match result {
                        Ok(text) => self.lyrics = text.filter(|t| !t.trim().is_empty()),
                        Err(e) => {
                            log::warn!("lyrics load failed: {e}");
                            self.lyrics = None;
                        }
                    }
                }
                BgMsg::Image { key, result } => {
                    self.texture_requests.remove(&key);
                    if let Ok(img) = result {
                        // Build the GPU texture on the UI thread; no IO or decode here.
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [img.width as usize, img.height as usize],
                            &img.rgba,
                        );
                        let tex = ctx.load_texture(
                            format!("cover_{key}"),
                            color,
                            egui::TextureOptions::LINEAR,
                        );
                        self.texture_seq += 1;
                        let bytes = img.rgba.len();
                        if let Some(old) = self.textures.insert(
                            key.clone(),
                            TextureEntry {
                                handle: tex,
                                bytes,
                                last_used: self.texture_seq,
                            },
                        ) {
                            self.texture_bytes = self.texture_bytes.saturating_sub(old.bytes);
                        }
                        self.texture_bytes += bytes;
                        self.evict_textures();
                        ctx.request_repaint();
                    }
                }
            }
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        self.poll_background(ctx);
        if self.t_first_frame_ms.is_none() {
            self.t_first_frame_ms = Some(self.process_start.elapsed().as_secs_f64() * 1000.0);
        }
        // P2-R2: react to navigation changes and debounced search input.
        let route = self.state.route();
        if route != self.last_route {
            self.on_route_enter(&route);
            self.last_route = route;
        }
        self.maybe_start_search(ctx);
        self.handle_shortcuts(ctx);
        self.poll_player();
        self.top_bar(ctx);
        self.side_bar(ctx);
        self.bottom_bar(ctx);
        self.render_queue_drawer(ctx);
        self.central(ctx);
        self.render_playback_bar(ctx);
        if self.t_interactive_ms.is_none() {
            self.t_interactive_ms = Some(self.process_start.elapsed().as_secs_f64() * 1000.0);
        }
        if self.player.state() == QueueState::Playing
            || self.player.state() == QueueState::Buffering
            || self.home_loading
            || self.pending_save
            || self.pending_probe
            || self.explore.loading
            || self.search.loading
            || self.detail.loading
            || self.search.debounce_at.is_some()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();
        let (mut ctrl_k, mut ctrl_comma, mut back, mut forward) = (false, false, false, false);
        ctx.input_mut(|i| {
            ctrl_k = i.consume_key(egui::Modifiers::COMMAND, egui::Key::K);
            ctrl_comma = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma);
            back = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft);
            forward = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight);
            if !wants_kb && i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) {
                back = true;
            }
        });
        if ctrl_k {
            self.state.on_ctrl_k();
        }
        if ctrl_comma {
            self.state.on_ctrl_comma();
        }
        if back {
            self.state.back();
        }
        if forward {
            self.state.forward();
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("pearl_top")
            .exact_height(56.0)
            .frame(
                egui::Frame::new()
                    .fill(palette_ctx(ctx).surface)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new(t(Key::AppTitle))
                            .size(20.0)
                            .strong()
                            .color(palette_ctx(ctx).text),
                    );
                    ui.add_space(16.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_text)
                            .id(egui::Id::new("pearl_search_box"))
                            .hint_text(t(Key::SearchPlaceholder))
                            .desired_width(380.0),
                    );
                    if self.state.take_search_focus() {
                        resp.request_focus();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let capsule = status_capsule(ui, &self.network);
                        if capsule.clicked() {
                            self.state.on_status_capsule_click();
                        }
                    });
                });
            });
    }

    fn side_bar(&mut self, ctx: &egui::Context) {
        let width = if self.state.sidebar_collapsed {
            Tokens::SIDEBAR_COLLAPSED
        } else {
            Tokens::SIDEBAR_WIDTH
        };
        egui::SidePanel::left("pearl_nav")
            .resizable(false)
            .exact_width(width)
            .frame(
                egui::Frame::new()
                    .fill(palette_ctx(ctx).surface)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    if self.state.sidebar_collapsed {
                        ui.label(
                            egui::RichText::new("P")
                                .size(20.0)
                                .strong()
                                .color(palette_ctx(ctx).accent),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(t(Key::AppTitle))
                                .size(18.0)
                                .strong()
                                .color(palette_ctx(ctx).text),
                        );
                        ui.add_space(6.0);
                    }
                    let routes = [
                        Route::Home,
                        Route::Explore,
                        Route::Library,
                        Route::Search,
                        Route::Settings(SettingsTab::Account),
                    ];
                    for r in routes {
                        let selected = match (&self.state.route(), &r) {
                            (Route::Settings(_), Route::Settings(_)) => true,
                            (a, b) => a == b,
                        };
                        let label = if self.state.sidebar_collapsed {
                            t(r.nav_label_key())
                                .chars()
                                .next()
                                .unwrap_or('?')
                                .to_string()
                        } else {
                            t(r.nav_label_key()).to_string()
                        };
                        let resp = ui.add_sized(
                            [ui.available_width(), 32.0],
                            egui::Button::new(egui::RichText::new(label).color(if selected {
                                palette_ctx(ctx).text
                            } else {
                                palette_ctx(ctx).text_secondary
                            }))
                            .fill(if selected {
                                palette_ctx(ctx).overlay
                            } else {
                                palette_ctx(ctx).surface
                            })
                            .corner_radius(10),
                        );
                        if resp.clicked() {
                            match r {
                                Route::Settings(_) => {
                                    self.state.navigate(Route::Settings(SettingsTab::Network))
                                }
                                other => self.state.navigate(other),
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                        let toggle = if self.state.sidebar_collapsed {
                            t(Key::SidebarExpand)
                        } else {
                            t(Key::SidebarCollapse)
                        };
                        if ui.button(toggle).clicked() {
                            self.state.toggle_sidebar();
                        }
                        ui.label(
                            egui::RichText::new("v0.1.0 · P1")
                                .size(11.0)
                                .color(palette_ctx(ctx).text_secondary),
                        );
                    });
                });
            });
    }

    fn bottom_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("pearl_playback")
            .exact_height(Tokens::BOTTOM_BAR_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(palette_ctx(ctx).overlay)
                    .stroke(egui::Stroke::new(1.0_f32, palette_ctx(ctx).glass_stroke))
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new("  ")
                            .size(40.0)
                            .background_color(palette_ctx(ctx).surface),
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(t(Key::PlaybackPlaceholder))
                                .color(palette_ctx(ctx).text),
                        );
                        ui.label(
                            egui::RichText::new("— / —")
                                .size(12.0)
                                .color(palette_ctx(ctx).text_secondary),
                        );
                    });
                });
            });
    }

    fn central(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette_ctx(ctx).background)
                    .inner_margin(egui::Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                if self.store_error.is_some() {
                    egui::Frame::new()
                        .fill(palette_ctx(ctx).warning.linear_multiply(0.15))
                        .corner_radius(10)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(t(Key::StoreErrorBanner))
                                    .color(palette_ctx(ctx).warning),
                            );
                        });
                    ui.add_space(8.0);
                }
                if self.state.route() == Route::Home && self.show_welcome {
                    self.welcome_page(ui);
                } else {
                    match self.state.route() {
                        Route::Home => self.render_home(ui),
                        Route::Detail(_, _) => self.render_detail(ui),
                        Route::Explore => self.render_explore(ui),
                        Route::Library => self.render_library(ui),
                        Route::Search => self.render_search(ui),
                        Route::Settings(tab) => self.settings_page(ui, tab),
                        Route::NowPlaying => self.render_now_playing(ui),
                    }
                }
            });
    }

    fn render_home(&mut self, ui: &mut egui::Ui) {
        let now = now_secs();
        let notice = self.home_notice_text(now);
        ui.horizontal(|ui| {
            ui.heading(t(Key::PageHomeTitle));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t(Key::HomeRetry)).clicked() && !self.home_loading {
                    self.start_home_load();
                }
                if let Some(n) = &notice {
                    let color = if self.home_offline {
                        palette(ui).warning
                    } else {
                        palette(ui).text_secondary
                    };
                    ui.label(egui::RichText::new(n).color(color).size(12.0));
                }
                if self.home_loading && self.home_page.is_some() {
                    ui.label(
                        egui::RichText::new(t(Key::HomeLoading))
                            .size(12.0)
                            .color(palette(ui).text_secondary),
                    );
                }
            });
        });
        ui.add_space(10.0);

        if let Some(err) = self.home_error.clone() {
            surface_frame(ui.ctx()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new(t(Key::HomeErrorTitle))
                        .strong()
                        .color(palette(ui).warning),
                );
                ui.label(egui::RichText::new(err).color(palette(ui).text_secondary));
                ui.label(
                    egui::RichText::new(t(Key::HomeEmptyCache)).color(palette(ui).text_secondary),
                );
            });
            ui.add_space(8.0);
        }

        if let Some(page) = self.home_page.clone() {
            for (idx, sec) in page.sections.iter().enumerate() {
                let title = if sec.title.trim().is_empty() {
                    t(Key::HomeShelfFallback).to_string()
                } else {
                    sec.title.clone()
                };
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(title)
                        .strong()
                        .size(16.0)
                        .color(palette(ui).text),
                );
                let mut clicked_item: Option<TrackItem> = None;
                egui::ScrollArea::horizontal()
                    .id_salt(("home_shelf", idx))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for item in &sec.items {
                                ui.vertical(|ui| {
                                    ui.set_width(150.0);
                                    self.cover_ui(
                                        ui,
                                        item.thumbnails.first().map(|t| t.url.as_str()),
                                        ThumbSize::W226,
                                        130.0,
                                    );
                                    if ui.button(truncate_chars(&item.title, 18)).clicked() {
                                        clicked_item = Some(item.clone());
                                    }
                                    ui.label(
                                        egui::RichText::new(truncate_chars(
                                            &item.subtitle_text(),
                                            20,
                                        ))
                                        .size(11.0)
                                        .color(palette(ui).text_secondary),
                                    );
                                });
                            }
                        });
                    });
                if let Some(item) = clicked_item {
                    self.open_item(&item);
                    ui.ctx().request_repaint();
                }
                ui.add_space(8.0);
            }
            if self.t_home_content_ms.is_none() {
                self.t_home_content_ms = Some(self.process_start.elapsed().as_secs_f64() * 1000.0);
            }
        } else if self.home_loading {
            home_skeleton(ui);
        } else if self.home_error.is_none() {
            surface_frame(ui.ctx()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new(t(Key::HomeEmptyCache)).color(palette(ui).text_secondary),
                );
            });
        }
    }

    fn welcome_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(24.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.set_min_width(560.0_f32.min(ui.available_width()));
            ui.heading(t(Key::WelcomeTitle));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(t(Key::WelcomeBody)).color(palette(ui).text_secondary));
            ui.add_space(14.0);
            let mut action: Option<u8> = None;
            ui.horizontal(|ui| {
                if ui.button(t(Key::WelcomeRetry)).clicked() {
                    action = Some(0);
                }
                if ui.button(t(Key::WelcomeSetProxy)).clicked() {
                    action = Some(1);
                }
                if ui.button(t(Key::WelcomeBrowseCache)).clicked() {
                    action = Some(2);
                }
            });
            match action {
                Some(0) => {
                    self.start_probe_only();
                    ui.ctx().request_repaint();
                }
                Some(1) => {
                    self.show_welcome = false;
                    self.state.navigate(Route::Settings(SettingsTab::Network));
                    self.persist_welcome_done();
                    ui.ctx().request_repaint();
                }
                Some(2) => {
                    self.show_welcome = false;
                    self.state.navigate(Route::Home);
                    self.persist_welcome_done();
                    ui.ctx().request_repaint();
                }
                _ => {}
            }
        });
    }

    fn error_for(&self, field: FormField) -> Option<&str> {
        self.form
            .errors
            .iter()
            .find(|e| e.field == field)
            .map(|e| e.message.as_str())
    }

    fn settings_page(&mut self, ui: &mut egui::Ui, tab: SettingsTab) {
        ui.heading(t(Key::SettingsTitle));
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(140.0);
                for t_ in SettingsTab::ALL {
                    if ui.selectable_label(tab == t_, t(t_.label_key())).clicked() {
                        self.state.navigate(Route::Settings(t_));
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_min_width(600.0_f32.min(ui.available_width()));
                if tab == SettingsTab::Network {
                    self.network_page(ui);
                } else if tab == SettingsTab::About {
                    surface_frame(ui.ctx()).show(ui, |ui| {
                        ui.label("Pearl 0.1.0 · P1 · MIT");
                        ui.label(
                            egui::RichText::new(format!("数据目录：{}", self.data_dir.display()))
                                .color(palette(ui).text_secondary),
                        );
                    });
                } else {
                    surface_frame(ui.ctx()).show(ui, |ui| {
                        ui.label(t(Key::SettingsPlaceholder));
                    });
                }
            });
        });
    }

    fn status_line_text(&self) -> String {
        let mut s = format!(
            "{}{}",
            t(Key::StatusLinePrefix),
            status_label(self.network.status)
        );
        match self.network.status {
            NetworkStatus::Probing => s.push_str(&format!(" · {}", t(Key::ProbingEllipsis))),
            NetworkStatus::Local if self.network.reason == StatusReason::NotProbed => {
                s = format!("{}{}", t(Key::StatusLinePrefix), t(Key::LocalWaiting));
            }
            _ => {}
        }
        if let Some(ip) = &self.network.egress_ip {
            if !ip.is_empty() {
                s.push_str(&format!(" · {}{}", t(Key::ExitIpPrefix), ip));
            }
        } else if self.network.status != NetworkStatus::Probing {
            s.push_str(&format!(" · {}", state_tip(&self.network)));
        }
        s
    }

    fn network_page(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new(self.status_line_text()).color(palette(ui).text_secondary));
        ui.add_space(6.0);

        // Mode segment
        ui.horizontal(|ui| {
            for (m, key) in [
                (ProxyMode::Direct, Key::ModeDirect),
                (ProxyMode::System, Key::ModeSystem),
                (ProxyMode::Manual, Key::ModeManual),
            ] {
                if ui.selectable_label(self.form.mode == m, t(key)).clicked() {
                    self.form.mode = m;
                    self.form.errors.clear();
                }
            }
        });

        if self.form.mode == ProxyMode::Manual {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for k in ManualKind::ALL {
                    let lab = match k {
                        ManualKind::Socks5 => t(Key::ManualKindSocks5),
                        ManualKind::Http => t(Key::ManualKindHttp),
                        ManualKind::Https => t(Key::ManualKindHttps),
                    };
                    if ui.selectable_label(self.form.kind == k, lab).clicked() {
                        self.form.kind = k;
                        self.form.errors.clear();
                    }
                }
            });
            ui.horizontal(|ui| {
                let lab = ui.label(t(Key::FieldAddress));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.host)
                        .hint_text("127.0.0.1")
                        .desired_width(180.0),
                )
                .labelled_by(lab.id);
                let plab = ui.label(t(Key::FieldPort));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.port)
                        .hint_text("1080")
                        .desired_width(70.0),
                )
                .labelled_by(plab.id);
            });
            if let Some(e) = self.error_for(FormField::Address) {
                ui.label(egui::RichText::new(e).color(palette(ui).warning));
            }
            if let Some(e) = self.error_for(FormField::Port) {
                ui.label(egui::RichText::new(e).color(palette(ui).warning));
            }
            ui.checkbox(&mut self.form.auth_on, t(Key::AuthToggle));
            if self.form.auth_on {
                ui.horizontal(|ui| {
                    let ulab = ui.label(t(Key::FieldUsername));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form.username)
                            .hint_text("user")
                            .desired_width(140.0),
                    )
                    .labelled_by(ulab.id);
                    let pwlab = ui.label(t(Key::FieldPassword));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form.password)
                            .password(true)
                            .desired_width(140.0),
                    )
                    .labelled_by(pwlab.id);
                });
                if self.form.has_saved_credential {
                    ui.label(
                        egui::RichText::new(t(Key::SavedCredHint))
                            .color(palette(ui).success)
                            .size(12.0),
                    );
                }
                if let Some(e) = self.error_for(FormField::Username) {
                    ui.label(egui::RichText::new(e).color(palette(ui).warning));
                }
            }
        }

        if let Some(e) = self.error_for(FormField::General) {
            ui.label(egui::RichText::new(e).color(palette(ui).warning));
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let save_btn = ui.add_enabled(
                !self.pending_save,
                egui::Button::new(egui::RichText::new(t(Key::BtnSaveApply)).strong()),
            );
            if save_btn.clicked() {
                self.spawn_save();
            }
            if ui.button(t(Key::BtnRetest)).clicked() {
                if self.pending_save {
                    // wait until save finishes
                } else {
                    self.spawn_retest();
                }
            }
            if let Some(st) = &self.save_status {
                let color = if st.starts_with(t(Key::SaveOk)) {
                    palette(ui).success
                } else {
                    palette(ui).warning
                };
                ui.label(egui::RichText::new(st).color(color));
            }
        });

        ui.add_space(8.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t(Key::DiagTitle)).strong());
                if self.diagnostics.is_some() {
                    if ui.button(t(Key::BtnCopyDiag)).clicked() {
                        if let Some(rep) = &self.diagnostics {
                            let text = rep.copy_text(&self.current_config);
                            ui.ctx().copy_text(text);
                        }
                        self.copied_hint = true;
                    }
                    if self.copied_hint {
                        ui.label(
                            egui::RichText::new(t(Key::CopiedHint)).color(palette(ui).success),
                        );
                    }
                }
            });
            match &self.diagnostics {
                Some(rep) => {
                    for tgt in &rep.targets {
                        let status_word = if tgt.ok {
                            t(Key::DiagOk)
                        } else {
                            t(Key::DiagFail)
                        };
                        let code = tgt.failure.map(|f| f.code()).unwrap_or("ok");
                        ui.label(format!(
                            "{} · {} · {} · HTTP {} · {} ms",
                            tgt.name,
                            status_word,
                            code,
                            tgt.http_status
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| "-".into()),
                            tgt.total_ms
                        ));
                        ui.label(
                            egui::RichText::new(format!(
                                "  {}{}  {}{}",
                                t(Key::DiagReasonPrefix),
                                tgt.reason_zh,
                                t(Key::DiagSuggestPrefix),
                                tgt.suggestion_zh
                            ))
                            .size(12.0)
                            .color(palette(ui).text_secondary),
                        );
                    }
                }
                None => {
                    ui.label(
                        egui::RichText::new(t(Key::DiagEmpty)).color(palette(ui).text_secondary),
                    );
                }
            }
        });

        ui.add_space(8.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t(Key::RulesTitle)).strong());
                ui.label(
                    egui::RichText::new(t(Key::RulesDefaultNote)).color(palette(ui).text_secondary),
                );
            });
            if self.form.has_direct_rule() {
                ui.label(
                    egui::RichText::new(t(Key::DirectRuleRisk))
                        .color(palette(ui).warning)
                        .strong(),
                );
            }
            let mut remove_idx = None;
            for (i, rule) in self.form.rules.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(&rule.pattern);
                    let action = if rule.action == RuleAction::Direct {
                        t(Key::RuleDirect)
                    } else {
                        t(Key::RuleProxy)
                    };
                    ui.label(egui::RichText::new(action).color(palette(ui).text_secondary));
                    if ui.small_button(t(Key::RuleDelete)).clicked() {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                self.form.rules.remove(i);
            }
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.rule_input)
                        .hint_text(t(Key::RulePatternHint))
                        .desired_width(180.0),
                );
                ui.selectable_value(
                    &mut self.form.rule_action,
                    RuleAction::Proxy,
                    t(Key::RuleProxy),
                );
                ui.selectable_value(
                    &mut self.form.rule_action,
                    RuleAction::Direct,
                    t(Key::RuleDirect),
                );
                if ui.button(t(Key::RuleAdd)).clicked() {
                    self.form.add_rule();
                }
            });
        });

        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(t(Key::NetworkBottomNote))
                .size(12.0)
                .color(palette(ui).text_secondary),
        );
    }

    // ---------------- P2-R2: page renderers (Explore / Search / Detail / Library) ----------------

    fn render_explore(&mut self, ui: &mut egui::Ui) {
        ui.heading(t(Key::PageExploreTitle));
        ui.add_space(8.0);
        if self.explore.error.is_some() {
            self.render_page_error(ui, self.explore.error.as_deref().unwrap_or(""));
            return;
        }
        let Some(page) = self.explore.page.clone() else {
            if self.explore.loading {
                home_skeleton(ui);
            } else {
                ui.label(t(Key::HomeEmptyCache));
            }
            return;
        };
        if self.explore.from_cache {
            ui.label(
                egui::RichText::new(t(Key::CacheStale))
                    .size(12.0)
                    .color(palette(ui).text_secondary),
            );
        }
        // Moods/genres grid first (Grid shelf), then new/charts carousels.
        for sec in &page.sections {
            ui.add_space(6.0);
            let title = if sec.title.is_empty() {
                t(Key::HomeShelfFallback)
            } else {
                &sec.title
            };
            ui.label(
                egui::RichText::new(title)
                    .strong()
                    .size(16.0)
                    .color(palette(ui).text),
            );
            match sec.shelf_kind {
                ytm_api::ShelfKind::Grid => {
                    egui::Grid::new(format!("explore_grid_{}", sec.title))
                        .num_columns(5)
                        .show(ui, |ui| {
                            for (i, item) in sec.items.iter().enumerate() {
                                self.cover_ui(
                                    ui,
                                    item.thumbnails.first().map(|t| t.url.as_str()),
                                    ThumbSize::W60,
                                    72.0,
                                );
                                if ui.button(truncate_chars(&item.title, 12)).clicked() {
                                    self.open_item(item);
                                }
                                if i % 5 == 4 {
                                    ui.end_row();
                                }
                            }
                        });
                }
                _ => {
                    self.render_shelf(ui, &sec.title, &sec.items);
                }
            }
        }
    }

    fn render_shelf(&mut self, ui: &mut egui::Ui, title: &str, items: &[TrackItem]) {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(title)
                .strong()
                .size(14.0)
                .color(palette(ui).text_secondary),
        );
        egui::ScrollArea::horizontal()
            .id_salt(("shelf", title))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for item in items {
                        ui.vertical(|ui| {
                            ui.set_width(150.0);
                            self.cover_ui(
                                ui,
                                item.thumbnails.first().map(|x| x.url.as_str()),
                                ThumbSize::W226,
                                130.0,
                            );
                            if ui.button(truncate_chars(&item.title, 18)).clicked() {
                                self.open_item(item);
                            }
                            ui.label(
                                egui::RichText::new(truncate_chars(&item.subtitle_text(), 20))
                                    .size(11.0)
                                    .color(palette(ui).text_secondary),
                            );
                        });
                    }
                });
            });
    }

    fn render_search(&mut self, ui: &mut egui::Ui) {
        ui.heading(t(Key::SearchPlaceholder));
        ui.add_space(8.0);
        let resp = ui.text_edit_singleline(&mut self.search.input);
        if resp.gained_focus() {
            // focus is tracked by egui; nothing else needed
        }
        if resp.changed() {
            let q = self.search.input.trim().to_string();
            self.search.debounce_at = if q.is_empty() {
                None
            } else {
                Some(Instant::now() + std::time::Duration::from_millis(300))
            };
        }
        if self.state.search_focus_pending {
            resp.request_focus();
            self.state.take_search_focus();
        }
        ui.add_space(6.0);

        // Search history (recent 10), clickable + clear.
        if !self.search.history.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(t(Key::SearchHistory))
                        .size(12.0)
                        .color(palette(ui).text_secondary),
                );
                for q in self.search.history.clone() {
                    if ui.button(&q).clicked() {
                        self.search.input = q.clone();
                        self.search.debounce_at = Some(Instant::now());
                    }
                }
                if ui.button(t(Key::SearchClearHistory)).clicked() {
                    if let Some(s) = &self.store {
                        let _ = s.clear_search_history();
                    }
                    self.search.history.clear();
                }
            });
            ui.add_space(6.0);
        }

        if self.search.loading {
            ui.label(t(Key::HomeLoading));
            return;
        }
        if let Some(err) = &self.search.error {
            self.render_page_error(ui, err);
            return;
        }
        let Some(res) = self.search.results.clone() else {
            ui.label(
                egui::RichText::new(t(Key::SearchHint))
                    .size(13.0)
                    .color(palette(ui).text_secondary),
            );
            return;
        };
        if res.total() == 0 && res.top_result.is_none() {
            ui.label(t(Key::SearchNoResults));
            return;
        }
        if let Some(top) = &res.top_result {
            ui.label(
                egui::RichText::new(&top.title)
                    .strong()
                    .size(18.0)
                    .color(palette(ui).text),
            );
            ui.add_space(4.0);
        }
        self.render_search_section(ui, t(Key::SongsSection), &res.songs);
        self.render_search_section(ui, t(Key::VideosSection), &res.videos);
        self.render_search_section(ui, t(Key::AlbumsSection), &res.albums);
        self.render_search_section(ui, t(Key::ArtistsSection), &res.artists);
        self.render_search_section(ui, t(Key::PlaylistsSection), &res.playlists);
    }

    fn render_search_section(&mut self, ui: &mut egui::Ui, title: &str, items: &[TrackItem]) {
        if items.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(title)
                .strong()
                .size(15.0)
                .color(palette(ui).text),
        );
        let shown = items.len().min(4);
        for item in &items[..shown] {
            ui.horizontal(|ui| {
                self.cover_ui(
                    ui,
                    item.thumbnails.first().map(|x| x.url.as_str()),
                    ThumbSize::W60,
                    40.0,
                );
                if ui.button(&item.title).clicked() {
                    self.open_item(item);
                }
                ui.label(
                    egui::RichText::new(truncate_chars(&item.subtitle_text(), 28))
                        .size(11.0)
                        .color(palette(ui).text_secondary),
                );
            });
        }
        if items.len() > shown {
            ui.label(
                egui::RichText::new(format!("{} ({})", t(Key::ViewAll), items.len()))
                    .size(11.0)
                    .color(palette(ui).text_secondary),
            );
        }
    }

    fn render_detail(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.detail.error {
            self.render_page_error(ui, err);
            return;
        }
        let Some(data) = self.detail.data.clone() else {
            if self.detail.loading {
                home_skeleton(ui);
            } else {
                ui.label(t(Key::HomeEmptyCache));
            }
            return;
        };
        match data {
            DetailData::Album(a) => {
                ui.heading(&a.title);
                ui.horizontal(|ui| {
                    self.cover_ui(
                        ui,
                        a.thumbnails.first().map(|x| x.url.as_str()),
                        ThumbSize::W544,
                        200.0,
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(&a.subtitle).color(palette(ui).text_secondary),
                        );
                        ui.label(format!("{} · {}", a.artist, a.track_count));
                    });
                });
                ui.add_space(8.0);
                ui.label(t(Key::DetailTracks));
                self.render_virtual_tracks(ui, &a.tracks);
            }
            DetailData::Playlist(p) => {
                ui.heading(&p.title);
                ui.horizontal(|ui| {
                    self.cover_ui(
                        ui,
                        p.thumbnails.first().map(|x| x.url.as_str()),
                        ThumbSize::W544,
                        200.0,
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(&p.subtitle).color(palette(ui).text_secondary),
                        );
                        ui.label(format!("{} 首", p.track_count));
                    });
                });
                ui.add_space(8.0);
                ui.label(t(Key::DetailTracks));
                self.render_virtual_tracks(ui, &p.tracks);
            }
            DetailData::Artist(a) => {
                ui.heading(&a.name);
                ui.add_space(6.0);
                ui.label(t(Key::DetailArtistTop));
                self.render_virtual_tracks(ui, &a.top_songs);
                ui.label(t(Key::DetailAlbums));
                self.render_inline_shelf(ui, &a.albums);
                ui.label(t(Key::DetailSingles));
                self.render_inline_shelf(ui, &a.singles);
            }
        }
    }

    fn render_inline_shelf(&mut self, ui: &mut egui::Ui, items: &[TrackItem]) {
        ui.horizontal_wrapped(|ui| {
            for item in items.iter().take(10) {
                if ui.button(truncate_chars(&item.title, 16)).clicked() {
                    self.open_item(item);
                }
            }
        });
    }

    /// P2-E: virtualized track list using show_rows (only visible rows are built).
    fn render_virtual_tracks(&mut self, ui: &mut egui::Ui, tracks: &[TrackItem]) {
        if tracks.is_empty() {
            return;
        }
        let frame_start = Instant::now();
        let row_h = 44.0;
        let n = tracks.len();
        egui::ScrollArea::vertical()
            .id_salt(("tracks", n))
            .max_height(420.0)
            .show_rows(ui, row_h, n, |ui, row_range| {
                for i in row_range {
                    let t = &tracks[i];
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{:>2}", i + 1))
                                .size(11.0)
                                .color(palette(ui).text_secondary),
                        );
                        self.cover_ui(
                            ui,
                            t.thumbnails.first().map(|x| x.url.as_str()),
                            ThumbSize::W60,
                            32.0,
                        );
                        ui.label(truncate_chars(&t.title, 32));
                        ui.label(
                            egui::RichText::new(truncate_chars(&t.subtitle_text(), 24))
                                .size(11.0)
                                .color(palette(ui).text_secondary),
                        );
                        if let Some(d) = t.duration_secs {
                            ui.label(
                                egui::RichText::new(format!("{}:{:02}", d / 60, d % 60))
                                    .size(11.0)
                                    .color(palette(ui).text_secondary),
                            );
                        }
                    });
                }
            });
        let ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        self.last_list_frame_ms = Some(ms);
    }

    fn render_library(&mut self, ui: &mut egui::Ui) {
        ui.heading(t(Key::PageLibraryTitle));
        ui.add_space(16.0);

        match self.session {
            SessionState::Anonymous => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().clamp(360.0, 520.0));
                    ui.heading(t(Key::LibraryLoginTitle));
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(t(Key::LibraryLoginBody))
                            .color(palette(ui).text_secondary),
                    );
                    ui.add_space(12.0);
                    if ui.button(t(Key::LibraryLoginBtn)).clicked() {
                        self.spawn_login_window();
                    }
                });
            }
            SessionState::Expired => {
                // Inline banner; cached library stays readable; no modal, no auto retry.
                egui::Frame::new()
                    .fill(palette(ui).surface)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(t(Key::SessionExpiredBar))
                                    .color(palette(ui).text_secondary),
                            );
                            if ui.button(t(Key::ReloginBtn)).clicked() {
                                self.spawn_login_window();
                            }
                        });
                    });
                ui.add_space(10.0);
                self.render_library_cache(ui);
            }
            SessionState::Authenticated => {
                if self.library_loading && self.library.is_none() {
                    ui.label(t(Key::HomeLoading));
                    return;
                }
                let cached = self.library.clone();
                match cached {
                    Some(page) => {
                        self.render_library_page(ui, &page);
                    }
                    None => {
                        if let Some(err) = &self.library_error {
                            self.render_page_error(ui, err);
                        } else {
                            ui.label(
                                egui::RichText::new(t(Key::LibraryEmpty))
                                    .color(palette(ui).text_secondary),
                            );
                        }
                    }
                }
            }
        }
    }

    /// Cached-only library view (used while `Expired`).
    fn render_library_cache(&mut self, ui: &mut egui::Ui) {
        let cached = self.library.clone();
        match cached {
            Some(page) => self.render_library_page(ui, &page),
            None => {
                ui.label(
                    egui::RichText::new(t(Key::HomeEmptyCache)).color(palette(ui).text_secondary),
                );
            }
        }
    }

    fn render_library_page(&mut self, ui: &mut egui::Ui, page: &LibraryPage) {
        if page.playlists.is_empty() && page.liked_songs.is_empty() {
            ui.label(egui::RichText::new(t(Key::LibraryEmpty)).color(palette(ui).text_secondary));
            return;
        }
        // Clone rows out of `self` so click handlers can mutate the shell.
        let playlists = page.playlists.clone();
        let liked = page.liked_songs.clone();
        if !playlists.is_empty() {
            ui.add_space(4.0);
            ui.heading(t(Key::LibraryPlaylistsTitle));
            ui.add_space(6.0);
            let rows = playlists.len();
            egui::ScrollArea::vertical()
                .id_salt("library_playlists")
                .max_height(180.0)
                .show_rows(ui, 26.0, rows, |ui, range| {
                    for i in range {
                        let it = &playlists[i];
                        let label = format!("♪ {} · {}", it.title, it.subtitle_text());
                        if ui.button(label).clicked() {
                            if let Some(bid) = it.browse_id.clone() {
                                self.state.navigate(Route::Detail(
                                    crate::shell::DetailKind::Playlist,
                                    bid,
                                ));
                            }
                        }
                    }
                });
        }
        if !liked.is_empty() {
            ui.add_space(10.0);
            ui.heading(t(Key::LibraryLikedTitle));
            ui.add_space(6.0);
            let rows = liked.len();
            egui::ScrollArea::vertical()
                .id_salt("library_liked")
                .max_height(320.0)
                .show_rows(ui, 26.0, rows, |ui, range| {
                    for i in range {
                        let it = &liked[i];
                        let artists = it.artists.join(", ");
                        let label = format!("♥ {} — {}", it.title, artists);
                        if ui.button(label).clicked() {
                            if let Some(vid) = it.video_id.clone() {
                                self.state
                                    .navigate(Route::Detail(crate::shell::DetailKind::Track, vid));
                            }
                        }
                    }
                });
        }
    }

    // ---------------- P3-C: playback bar, queue drawer, now-playing page ----------------

    /// Poll the player backend once per frame (auto-tick / bridge events).
    /// No IO on the UI thread: bridge commands are channel sends.
    fn poll_player(&mut self) {
        self.player.poll_backend();
    }

    /// Bottom playback bar: prev / play-pause / next, progress, volume, queue.
    fn render_playback_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("playback_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            let (state, _pos, dur, title) = {
                let core = self.player.core();
                (
                    core.state,
                    if core.queue.current().is_some() {
                        core.queue.pos
                    } else {
                        None
                    },
                    core.queue
                        .current()
                        .and_then(|t| t.duration_secs.map(f64::from)),
                    core.queue
                        .current()
                        .map(|t| format!("{} — {}", t.title, t.artists))
                        .unwrap_or_default(),
                )
            };
            ui.horizontal(|ui| {
                if ui.button(t(Key::PlayerPrev)).clicked() {
                    let _ = self.player.handle_op(QueueOp::Prev);
                }
                let pp_label = match state {
                    QueueState::Playing => "⏸",
                    _ => "▶",
                };
                if ui.button(pp_label).clicked() {
                    let _ = self.player.handle_op(QueueOp::PlayPause);
                }
                if ui.button(t(Key::PlayerNext)).clicked() {
                    let _ = self.player.handle_op(QueueOp::Next);
                }
                // Progress + title (read-only here; seek handled on drag end).
                if let (Some(p), Some(d)) = (self.player.backend_position(), dur) {
                    if d > 0.0 {
                        let frac = (p / d).clamp(0.0, 1.0) as f32;
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .text(format!("{} / {}", fmt_secs(p), fmt_secs(d)))
                                .desired_width(220.0),
                        );
                    }
                }
                ui.label(
                    egui::RichText::new(title)
                        .size(12.0)
                        .color(palette(ui).text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t(Key::PlayerQueue)).clicked() {
                        self.queue_open = !self.queue_open;
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    /// Right-side queue drawer (list + jump).
    fn render_queue_drawer(&mut self, ctx: &egui::Context) {
        if !self.queue_open {
            return;
        }
        egui::SidePanel::right("queue_drawer").show(ctx, |ui| {
            ui.heading(t(Key::QueueDrawerTitle));
            ui.add_space(6.0);
            let (items, cur) = {
                let core = self.player.core();
                (core.queue.items.clone(), core.queue.pos)
            };
            if items.is_empty() {
                ui.label(t(Key::QueueEmpty));
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("queue_drawer_list")
                .show_rows(ui, 24.0, items.len(), |ui, range| {
                    for i in range {
                        let it = &items[i];
                        let marker = if Some(i) == cur { "▶ " } else { "" };
                        let label = format!("{marker}{} · {}", it.title, it.artists);
                        if ui.button(label).clicked() {
                            let _ = self.player.handle_op(QueueOp::Play { index: Some(i) });
                        }
                    }
                });
        });
    }

    /// Minimal now-playing page (cover / title / artists / progress) with the
    /// three required states: loading, playing, failure.
    fn render_now_playing(&mut self, ui: &mut egui::Ui) {
        ui.heading(t(Key::PageNowPlayingTitle));
        ui.add_space(12.0);
        let core = self.player.core().clone();
        let state = core.state;
        let (_title, artists, dur) = match core.queue.current() {
            Some(t) => (
                t.title.clone(),
                t.artists.clone(),
                t.duration_secs.map(f64::from),
            ),
            None => (String::new(), String::new(), None),
        };

        match state {
            QueueState::Idle | QueueState::Stopped => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().clamp(360.0, 520.0));
                    ui.label(t(Key::QueueEmpty));
                });
            }
            QueueState::Loading | QueueState::Buffering => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().clamp(360.0, 520.0));
                    ui.add(egui::ProgressBar::new(0.0).text(t(Key::PlaybackLoading)));
                    if let Some(track) = core.queue.current() {
                        ui.add_space(8.0);
                        self.cover_ui(ui, track.thumb_url.as_deref(), ThumbSize::W226, 226.0);
                        ui.heading(&track.title);
                        ui.label(
                            egui::RichText::new(&track.artists).color(palette(ui).text_secondary),
                        );
                    }
                });
            }
            QueueState::Error => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().clamp(360.0, 520.0));
                    ui.heading(t(Key::PlaybackFailedTitle));
                    ui.add_space(6.0);
                    if let Some(err) = core.last_error() {
                        ui.label(egui::RichText::new(err).color(palette(ui).text_secondary));
                    } else {
                        ui.label(
                            egui::RichText::new(t(Key::PageLoadFailed))
                                .color(palette(ui).text_secondary),
                        );
                    }
                    ui.add_space(4.0);
                    ui.label(t(Key::PlaybackFailedHint));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(t(Key::PlaybackRetry)).clicked() {
                            let _ = self.player.core_mut().retry();
                            self.push_backend_started();
                        }
                        if ui.button(t(Key::PlaybackOpenNetSettings)).clicked() {
                            self.state
                                .navigate(Route::Settings(crate::shell::SettingsTab::Network));
                        }
                    });
                });
            }
            QueueState::Playing | QueueState::Paused => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().clamp(360.0, 520.0));
                    if let Some(track) = core.queue.current() {
                        self.cover_ui(ui, track.thumb_url.as_deref(), ThumbSize::W226, 226.0);
                        ui.add_space(6.0);
                        ui.heading(&track.title);
                        ui.label(egui::RichText::new(&artists).color(palette(ui).text_secondary));
                    }
                    ui.add_space(8.0);
                    let (p, d) = self.player.backend_position_dur(dur);
                    ui.add(
                        egui::ProgressBar::new(if d > 0.0 {
                            ((p / d).clamp(0.0, 1.0)) as f32
                        } else {
                            0.0
                        })
                        .text(format!(
                            "{} / {}",
                            fmt_secs(p),
                            fmt_secs(d)
                        )),
                    );
                    ui.add_space(8.0);
                    // P3-G lyrics area: visible only when lyrics exist
                    // (no dead button/placeholder when unavailable).
                    if self.lyrics_loading {
                        ui.label(
                            egui::RichText::new(t(Key::LyricsLoading))
                                .size(12.0)
                                .color(palette(ui).text_secondary),
                        );
                    } else if let Some(text) = &self.lyrics.clone() {
                        ui.label(egui::RichText::new(t(Key::LyricsTitle)).strong().size(12.0));
                        egui::ScrollArea::vertical()
                            .id_salt("now_playing_lyrics")
                            .max_height(140.0)
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(text).size(12.0));
                            });
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(t(Key::PlayerPrev)).clicked() {
                            let _ = self.player.handle_op(QueueOp::Prev);
                        }
                        if ui.button(t(Key::PlayerPlayPause)).clicked() {
                            let _ = self.player.handle_op(QueueOp::PlayPause);
                        }
                        if ui.button(t(Key::PlayerNext)).clicked() {
                            let _ = self.player.handle_op(QueueOp::Next);
                        }
                    });
                });
            }
        }
    }

    /// Push the current track to the backend (retry path).
    fn push_backend_started(&mut self) {
        if let Some(track) = self.player.core().queue.current().cloned() {
            self.player.backend_load_and_play(&track);
        }
    }

    fn render_page_error(&self, ui: &mut egui::Ui, err: &str) {
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.label(
                egui::RichText::new(t(Key::PageLoadFailed))
                    .strong()
                    .color(palette(ui).warning),
            );
            ui.label(egui::RichText::new(err).color(palette(ui).text_secondary));
            if ui.button(t(Key::HomeRetry)).clicked() {
                // handled by caller via re-entry; placeholder button for parity
            }
        });
    }
}

fn placeholder_box(ui: &mut egui::Ui, dim: f32) {
    egui::Frame::new()
        .fill(palette(ui).surface)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(dim, dim),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.add(egui::Label::new(
                        egui::RichText::new(t(Key::ImagePlaceholder))
                            .size(11.0)
                            .color(palette(ui).text_secondary),
                    ));
                },
            );
        });
}

/// Seconds → m:ss (progress display).
fn fmt_secs(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn home_skeleton(ui: &mut egui::Ui) {
    ui.label(
        egui::RichText::new(t(Key::HomeLoading))
            .size(12.0)
            .color(palette(ui).text_secondary),
    );
    for _ in 0..2 {
        ui.add_space(6.0);
        let (bar, _) = ui.allocate_exact_size(egui::vec2(140.0, 18.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 6.0, palette(ui).surface);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for _ in 0..4 {
                let (r, _) = ui.allocate_exact_size(egui::vec2(226.0, 226.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 14.0, palette(ui).surface);
            }
        });
    }
}
