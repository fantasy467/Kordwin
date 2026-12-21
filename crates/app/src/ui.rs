use crate::boot::{Boot, WELCOME_DONE_KEY};
use crate::form::{FieldError, FormField, ManualKind, NetworkForm};
use crate::shell::{DetailKind, Route, SettingsTab, ShellState};
use eframe::egui;
use kordwin_core::cred::CredStore;
use kordwin_core::events::EventBus;
use kordwin_core::state::{NetworkState, NetworkStatus, StatusReason};
use kordwin_engine::backend::MockBackend;
use kordwin_engine::dual::DualChannel;
use kordwin_engine::native::NativeBackend;
use kordwin_engine::queue::{QueueOp, QueueState, TrackRef};
use kordwin_engine::{PlayerController, PlayerEvent};
use kordwin_platform_win::media_session::{
    command_for_hotkey, command_for_smtc_button, command_for_tray_action, MediaCommand, SmtcButton,
};
use kordwin_platform_win::native_shell::{HotkeyAction, PumpEvent, TrayAction};
use kordwin_proxy::{
    DiagnosisReport, Egress, EgressManager, ProxyConfig, ProxyConfigDoc, ProxyMode, RuleAction,
};
use kordwin_store::Store;
use kordwin_ui_kit::components::{
    button_group, card, expressive_button, floating_toolbar_in, icon_button, wavy_progress,
    ButtonKind, Icon, NavItem,
};
use kordwin_ui_kit::i18n::Lang;
use kordwin_ui_kit::i18n::{lang, set_lang, state_tip, status_label, t, Key};
use kordwin_ui_kit::theme::{roles_ctx, ThemeId, ThemeState};
use kordwin_ui_kit::typography::{font_id, TypeRole};
use kordwin_ui_kit::widgets::{loading_block, status_capsule, surface_frame, StateBlock, Tone};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;
use ytm_api::{ClientConfig, HomePage, TrackItem, YtmClient};

use kordwin_ytm_auth::SessionState;
use ytm_api::image_cache::{DecodedImage, ThumbSize};
use ytm_api::{AlbumDetail, ArtistDetail, LibraryPage, PlaylistDetail, SearchResults};

/// Layout constants for the M3E adaptive navigation.
const SIDEBAR_WIDTH: f32 = 112.0;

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

/// P5-F: first-run onboarding wizard steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardStep {
    /// Welcome + language (zh default / en).
    Welcome,
    /// Proxy preference (direct / system / manual) + optional test.
    Proxy,
    /// Optional read-only import from pear-desktop config.
    PearImport,
}

impl OnboardStep {
    pub const TOTAL: usize = 3;

    pub fn index(self) -> usize {
        match self {
            OnboardStep::Welcome => 1,
            OnboardStep::Proxy => 2,
            OnboardStep::PearImport => 3,
        }
    }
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
    /// P5-C diagnostics bundle export finished (background thread).
    DiagExported(Result<crate::diag::DiagSummary, String>),
    /// P5-E verified feed check finished (signature + version compare).
    UpdateChecked(Result<crate::update::UpdateCheckOutcome, crate::update::UpdateFailure>),
    /// P5-E verified download finished (SHA-256 checked).
    UpdateDownloaded(Result<(String, std::path::PathBuf), crate::update::UpdateFailure>),
}

/// All UI state and drawing for Kordwin (P1 Round 2). Used by the eframe shell and by
/// egui_kittest interaction tests.
pub struct KordwinUi {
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
    pub runtime: Option<kordwin_proxy::runtime::ProxyRuntime>,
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
    /// M3E Explore ButtonGroup filter: 0 = all, 1 = moods/grid, 2 = featured shelves.
    pub explore_filter: usize,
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
    // ---------------- P6: M3E theme ----------------
    /// Active theme (tier + reduced-motion overlay), persisted in Store.
    pub theme: ThemeState,
    /// Decoded-cover seed colours keyed by cover cache key (RGB8).
    cover_seeds: std::collections::HashMap<String, [u8; 3]>,
    /// Last key whose seed was applied to the theme runtime (or default marker).
    last_seed_key: Option<String>,
    // ---------------- P5-C: local diagnostics bundle export ----------------
    /// Background export in progress.
    pub diag_exporting: bool,
    /// Last export status line (done path or error), None before first export.
    pub diag_export_status: Option<String>,
    /// Whether the last export succeeded (colors the status line).
    pub diag_export_ok: bool,
    /// Wgpu adapter description (name | backend | device type), for local diagnostics.
    pub gpu_adapter_desc: Option<String>,
    // ---------------- P4-B: keyboard & overlays ----------------
    /// Shortcut help overlay (`?` or top-bar "?" button).
    pub help_open: bool,
    // ---------------- P4-D: native shell (tray / hotkeys / SMTC) wiring ----------------
    /// Number of "show main window" requests handled from the tray.
    pub native_show_requests: u32,
    /// Number of "quit" requests handled from the tray.
    pub native_quit_requests: u32,
    /// Pixels-per-point observed in the latest frame (DPI / zoom smoke + tests).
    pub last_ppp: f32,
    // ---------------- P5-D R2: queue persistence ----------------
    /// Playback position (seconds) restored from Store at boot.
    pub restored_position_secs: f64,
    /// One-shot seek to apply once the restored track actually starts playing.
    pub pending_restore_seek: Option<(String, f64)>,
    last_queue_persist_at: Option<Instant>,
    last_queue_sig: Option<String>,
    last_persisted_position: f64,
    // ---------------- P5-E: verified auto update ----------------
    /// Feed URL from Store kv `update.feed_url` (env `KORDWIN_UPDATE_FEED_URL` overrides).
    pub update_feed_url: Option<String>,
    /// "Auto check for updates on startup" switch (kv `update.auto_check`, default off).
    pub update_auto_check: bool,
    /// Whether the startup auto-check already ran in this launch.
    pub update_auto_checked: bool,
    /// About · Software Update state machine (check → download → install).
    pub update_state: crate::update::UpdateUiState,
    /// P5-F: current onboarding step (used while `show_welcome` is true).
    pub onboard_step: OnboardStep,
    /// P5-F: discovered pear-desktop config path (read-only; None = not found).
    pub pear_config_path: Option<std::path::PathBuf>,
    /// P5-F: cached read/parse result of the pear config (read at boot, never in a frame).
    pub pear_read: crate::pear_import::PearReadResult,
    /// P5-F: onboarding/About checkbox "import proxy + appearance from pear" (default off).
    pub pear_import_enabled: bool,
    /// P5-F: last import outcome (idempotent, never overwrites saved Kordwin settings).
    pub pear_import_status: Option<crate::pear_import::PearImportStatus>,
    /// Update trust anchor (defaults to embedded [`crate::update::UPDATE_PUBLIC_KEY_HEX`];
    /// injectable in tests with ephemeral key pairs).
    pub update_pubkey_hex: String,
    /// Latest egui context (repaint wake-up from background update tasks).
    ui_ctx: Option<egui::Context>,
}

/// Retry target for unified error state blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RetryAction {
    Explore,
    Search,
    Detail,
    Library,
}

/// Fill `{}` placeholders in a localized template left-to-right.
fn fmt_n(template: &str, args: &[&str]) -> String {
    let mut out = template.to_string();
    for a in args {
        out = out.replacen("{}", a, 1);
    }
    out
}

/// Localized diagnostic cause text by failure kind (mirrors proxy zh text).
fn diag_reason_text(failure: Option<kordwin_proxy::FailureKind>) -> String {
    use kordwin_proxy::FailureKind as F;
    match failure {
        None => t(Key::DiagReasonOk).to_string(),
        Some(F::Timeout) => t(Key::DiagReasonTimeout).to_string(),
        Some(F::AuthFailed) => t(Key::DiagReasonAuthFailed).to_string(),
        Some(F::TlsError) => t(Key::DiagReasonTls).to_string(),
        Some(F::HttpRejected) => t(Key::DiagReasonHttpRejected).to_string(),
        Some(F::DnsError) => t(Key::DiagReasonDns).to_string(),
    }
}

/// Localized diagnostic next-step text by failure kind.
fn diag_suggest_text(failure: Option<kordwin_proxy::FailureKind>) -> String {
    use kordwin_proxy::FailureKind as F;
    match failure {
        None => t(Key::DiagSuggestNone).to_string(),
        Some(F::Timeout) => t(Key::DiagSuggestTimeout).to_string(),
        Some(F::AuthFailed) => t(Key::DiagSuggestAuthFailed).to_string(),
        Some(F::TlsError) => t(Key::DiagSuggestTls).to_string(),
        Some(F::HttpRejected) => t(Key::DiagSuggestHttpRejected).to_string(),
        Some(F::DnsError) => t(Key::DiagSuggestDns).to_string(),
    }
}

impl KordwinUi {
    /// App entry: constructs UI state and starts the home load in the background.
    pub fn new(boot: Boot, process_start: Instant) -> Self {
        let mut ui = Self::new_inner(boot, process_start);
        ui.start_home_load();
        ui
    }

    /// Headless/tests entry: same UI state without auto-starting network work.
    /// Kittest has no wall clock → start with ReducedMotion (end-states render
    /// deterministically; motion tests opt out explicitly).
    pub fn new_headless(boot: Boot, process_start: Instant) -> Self {
        let mut ui = Self::new_inner(boot, process_start);
        ui.theme.reduced_motion = true;
        ui
    }

    fn new_inner(boot: Boot, process_start: Instant) -> Self {
        let creds: Arc<dyn CredStore> =
            Arc::from(kordwin_platform_win::default_cred_store(&boot.data_dir));
        let runtime = kordwin_proxy::runtime::ProxyRuntime::new(2).ok();
        let handle = runtime.as_ref().map(|r| r.handle());
        let system = kordwin_platform_win::system_proxy_snapshot();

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
        let pear_config_path = boot.pear_config_path.clone();
        let pear_read = boot.pear_read.clone();
        let (cached_page, cached_at) = match boot.cached_home {
            Some((page, ts)) => (Some(page), Some(ts)),
            None => (None, None),
        };
        let visitor_data = boot.visitor_data.clone();
        let mut ui = Self {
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
            explore_filter: 0,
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
            theme: boot.theme_state,
            cover_seeds: std::collections::HashMap::new(),
            last_seed_key: None,
            diag_exporting: false,
            diag_export_status: None,
            diag_export_ok: false,
            gpu_adapter_desc: None,
            help_open: false,
            native_show_requests: 0,
            native_quit_requests: 0,
            last_ppp: 1.0,
            restored_position_secs: 0.0,
            pending_restore_seek: None,
            last_queue_persist_at: None,
            last_queue_sig: None,
            last_persisted_position: 0.0,
            update_feed_url: boot.update_feed_url.clone(),
            update_auto_check: boot.update_auto_check,
            update_auto_checked: false,
            update_state: if crate::update::resolve_feed_url(boot.update_feed_url.as_deref())
                .is_some()
            {
                crate::update::UpdateUiState::Idle
            } else {
                crate::update::UpdateUiState::NotConfigured
            },
            update_pubkey_hex: crate::update::UPDATE_PUBLIC_KEY_HEX.to_string(),
            onboard_step: OnboardStep::Welcome,
            pear_config_path,
            pear_read,
            pear_import_enabled: false,
            pear_import_status: None,
            ui_ctx: None,
        };
        // P5-D R2: restore persisted queue (items + current index + position).
        if let Some(raw) = boot.queue_raw.as_deref() {
            ui.restore_persisted_queue(raw);
        }
        if ui.last_queue_sig.is_none() {
            ui.last_queue_sig = Some(Self::queue_signature(ui.player.core()));
        }
        ui
    }

    /// Stable signature of the queue content/order/mode (for change detection).
    fn queue_signature(core: &kordwin_engine::queue::QueueCore) -> String {
        let ids: Vec<&str> = core
            .queue
            .items
            .iter()
            .map(|t| t.video_id.as_str())
            .collect();
        format!(
            "{}|{:?}|{}|{:?}|{:.3}",
            ids.join(","),
            core.queue.pos,
            core.queue.shuffle,
            core.queue.repeat,
            core.volume
        )
    }

    /// Restore queue items + current index + playback position from Store JSON.
    fn restore_persisted_queue(&mut self, raw: &str) {
        let Some(pq) = crate::queue_store::PersistedQueue::decode(raw) else {
            log::warn!("persisted queue payload unreadable; ignoring");
            return;
        };
        if pq.is_empty() {
            self.last_queue_sig = Some(Self::queue_signature(self.player.core()));
            return;
        }
        crate::queue_store::apply_to_core(self.player.core_mut(), &pq);
        self.restored_position_secs = pq.position_secs;
        self.last_persisted_position = pq.position_secs;
        if pq.position_secs > 0.0 {
            if let Some(cur) = self.player.core().queue.current() {
                self.pending_restore_seek = Some((cur.video_id.clone(), pq.position_secs));
            }
        }
        self.last_queue_sig = Some(Self::queue_signature(self.player.core()));
        log::info!(
            "player queue restored items={} current={:?} position={:.1}s",
            pq.items.len(),
            pq.current_index,
            pq.position_secs
        );
    }

    /// Persist queue + current index + playback position to Store kv
    /// (`player.queue`). Saves immediately on queue/mode changes and throttled
    /// (~2s / ≥1s position delta) while playing. Stores structural data only.
    fn maybe_persist_queue(&mut self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let state = self.player.state();
        let backend_pos = self.player.backend_position();
        let core = self.player.core().clone();
        let sig = Self::queue_signature(&core);
        let position = match backend_pos {
            Some(p)
                if matches!(
                    state,
                    QueueState::Playing | QueueState::Paused | QueueState::Buffering
                ) =>
            {
                p
            }
            _ if self.restored_position_secs > 0.0 && state == QueueState::Idle => {
                self.restored_position_secs
            }
            _ => self.last_persisted_position,
        };
        let changed = self.last_queue_sig.as_deref() != Some(sig.as_str());
        let now = Instant::now();
        let pos_due = state == QueueState::Playing
            && (position - self.last_persisted_position).abs() >= 1.0
            && self
                .last_queue_persist_at
                .map(|t| now.duration_since(t).as_millis() >= 2000)
                .unwrap_or(true);
        if !changed && !pos_due {
            return;
        }
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let pq = crate::queue_store::PersistedQueue::capture(&core, position, unix);
        let json = pq.encode();
        let key = crate::queue_store::QUEUE_KEY;
        if let Some(h) = self.handle.clone() {
            h.spawn_blocking(move || {
                if let Err(e) = store.set(key, &json) {
                    log::warn!("queue persist failed: {e}");
                }
            });
        } else if let Err(e) = store.set(key, &json) {
            log::warn!("queue persist failed: {e}");
        }
        self.last_queue_sig = Some(sig);
        self.last_queue_persist_at = Some(now);
        self.last_persisted_position = position;
    }

    // ---------------- P6: album-cover dynamic color (HCT seed → Effect Spring) ----------------

    /// Cache key of the 544px cover for the currently playing track, if any.
    pub fn current_cover_key(&self) -> Option<String> {
        let track = self.player.core().queue.current()?;
        let base = track
            .thumb_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())?;
        let cache = self.image_cache.as_ref()?;
        let url = cache.tiered(base, ThumbSize::W544);
        Some(ytm_api::image_cache::cache_key(&url))
    }

    /// Extract and remember a seed colour from decoded RGBA cover pixels.
    /// Called from the image pipeline after background decode; never does IO.
    pub fn ingest_cover_pixels(&mut self, key: &str, width: u32, height: u32, rgba: &[u8]) {
        let rgb =
            kordwin_ui_kit::color::extract_seed_from_rgba(rgba, width as usize, height as usize);
        self.cover_seeds
            .insert(key.to_owned(), [rgb.red, rgb.green, rgb.blue]);
    }

    /// Apply the current track's cover seed to the theme (or default seed when
    /// no cover exists / loading failed). Switching tracks goes through the
    /// theme runtime's Effect Spring over all color roles.
    pub fn sync_dynamic_seed(&mut self, ctx: &egui::Context) {
        let Some(key) = self.current_cover_key() else {
            if self.last_seed_key.as_deref() != Some("__default__") {
                self.last_seed_key = Some("__default__".to_owned());
                kordwin_ui_kit::theme::set_seed_color(
                    ctx,
                    kordwin_ui_kit::color::tokens::default_seed(),
                );
            }
            return;
        };
        if let Some(rgb) = self.cover_seeds.get(&key).copied() {
            if self.last_seed_key.as_deref() != Some(key.as_str()) {
                self.last_seed_key = Some(key);
                kordwin_ui_kit::theme::set_seed_color(
                    ctx,
                    kordwin_ui_kit::color::tokens::seed_rgb(rgb),
                );
            }
            return;
        }
        // Already failed once for this cover → default seed stays until track changes.
        if self.last_seed_key.as_deref() == Some(key.as_str()) {
            return;
        }
        if let Some(base) = self
            .player
            .core()
            .queue
            .current()
            .and_then(|t| t.thumb_url.clone())
            .filter(|s| !s.is_empty())
        {
            self.request_cover(&base, ThumbSize::W544);
        }
    }

    /// Default seed is active when no cover is available (offline / no artwork).
    pub fn using_default_seed(&self) -> bool {
        self.current_cover_key().is_none()
            || self
                .last_seed_key
                .as_deref()
                .map(|k| k == "__default__")
                .unwrap_or(true)
    }

    // ---------------- P6: theme plumbing ----------------

    /// Push the UI theme into egui memory + visuals whenever it changed.
    pub fn sync_theme(&self, ctx: &egui::Context) {
        let current =
            ctx.data(|m| m.get_temp::<ThemeState>(egui::Id::new("kordwin_theme_state_cache")));
        if current.as_ref() != Some(&self.theme) {
            kordwin_ui_kit::theme::set_theme(ctx, self.theme);
            ctx.data_mut(|m| m.insert_temp(egui::Id::new("kordwin_theme_state_cache"), self.theme));
        }
    }

    /// Change the theme (applies immediately + persists `theme.state`).
    pub fn set_theme_state(&mut self, ctx: &egui::Context, st: ThemeState) {
        if self.theme == st {
            return;
        }
        self.theme = st;
        kordwin_ui_kit::theme::set_theme(ctx, self.theme);
        ctx.data_mut(|m| m.insert_temp(egui::Id::new("kordwin_theme_state_cache"), self.theme));
        self.persist_theme();
    }

    fn persist_theme(&self) {
        let (Some(store), Some(handle)) = (self.store.clone(), self.handle.clone()) else {
            return;
        };
        let st = self.theme;
        handle.spawn_blocking(move || {
            if let Err(e) = crate::boot::save_theme_state(&store, &st) {
                log::warn!("theme state persist failed: {e}");
            }
        });
    }

    /// Persist the UI language (`i18n.lang` kv).
    fn persist_lang(&self, l: Lang) {
        let (Some(store), Some(handle)) = (self.store.clone(), self.handle.clone()) else {
            return;
        };
        handle.spawn_blocking(move || {
            if let Err(e) = store.set(crate::boot::LANG_KEY, l.code()) {
                log::warn!("lang persist failed: {e}");
            }
        });
    }

    pub fn handle(&self) -> Option<tokio::runtime::Handle> {
        self.handle.clone()
    }

    /// Persist onboarding completion: `onboarded=1` (P5-F) + legacy `welcome.done=1`.
    fn persist_onboarded(&self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let write = move |s: &kordwin_store::Store| {
            let _ = s.set(crate::boot::ONBOARDED_KEY, "1");
            let _ = s.set(WELCOME_DONE_KEY, "1");
        };
        if let Some(h) = &self.handle {
            h.spawn_blocking(move || write(&store));
        } else {
            write(&store);
        }
    }

    /// Jump to an onboarding step (screenshots/tests and step buttons).
    pub fn goto_onboard_step(&mut self, step: OnboardStep) {
        self.show_welcome = true;
        self.onboard_step = step;
        if step == OnboardStep::Proxy {
            self.form = self.onboard_proxy_form();
        }
    }

    /// Finish/skip onboarding → Home, persisted so restart never shows it again.
    pub fn skip_onboarding(&mut self) {
        if !self.show_welcome {
            return;
        }
        self.show_welcome = false;
        self.state.navigate(Route::Home);
        self.persist_onboarded();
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

    /// Deterministic offline demo state for screenshots / smoke runs: seeds a
    /// generated 512×512 cover into the image LRU disk index (no network) and
    /// enqueues three demo tracks, then applies the requested playback state.
    pub fn seed_demo(&mut self, state: &str) {
        let base = "https://kordwin.invalid/demo-cover-gradient";
        if state == "loading" {
            // Deterministic Loading state for screenshots: no DualChannel handoff.
            self.player = PlayerController::new(Box::new(MockBackend::new()), EventBus::new());
        }
        if let Some(store) = &self.store {
            let dir = self.data_dir.join("images");
            let _ = std::fs::create_dir_all(&dir);
            let full_url = ytm_api::image_cache::thumb_url(base, ThumbSize::W544);
            let key = ytm_api::image_cache::cache_key(&full_url);
            let path = dir.join(format!("{key}.png"));
            if !path.exists() {
                if let Ok(img) = demo_cover_image(512) {
                    if img.save(&path).is_ok() {
                        let bytes = std::fs::metadata(&path)
                            .map(|m| m.len() as i64)
                            .unwrap_or(0);
                        let _ =
                            store.put_image(&full_url, &path.to_string_lossy(), bytes, now_secs());
                    }
                }
            }
        }
        let tracks = vec![
            TrackRef::new("demo-1", "夜航星图", "Kordwin 演示", Some(214))
                .with_thumb(Some(base.to_string())),
            TrackRef::new("demo-2", "玻璃海", "Kordwin 演示", Some(187)),
            TrackRef::new("demo-3", "石墨晨光", "Kordwin 演示", Some(241)),
        ];
        let _ = self.player.handle_op(QueueOp::Enqueue(tracks));
        let _ = self.player.handle_op(QueueOp::Play { index: Some(0) });
        match state {
            "loading" => {}
            "error" => {
                self.player.handle_event(PlayerEvent::Error {
                    message: t(Key::DemoPlaybackError).to_string(),
                });
            }
            "paused" => {
                self.player.handle_event(PlayerEvent::Playing);
                let _ = self.player.handle_op(QueueOp::PlayPause);
            }
            "lyrics" => {
                self.player.handle_event(PlayerEvent::Playing);
                self.lyrics = Some(demo_lyrics());
            }
            _ => {
                self.player.handle_event(PlayerEvent::Playing);
            }
        }
        self.state.navigate(Route::NowPlaying);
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

    /// Open the login window as a child process (`kordwin --login-window`).
    /// A separate process avoids tao/eframe event-loop conflicts; after the
    /// window closes the cookie store is re-read (restores `Authenticated`
    /// when a SAPISID was exported). Real Google login is verified at G2.
    fn spawn_login_window(&mut self) {
        // Tests/CI disable the child-process window (current_exe is the test
        // binary there); relogin state machine is covered via attempt_relogin.
        if std::env::var("KORDWIN_DISABLE_LOGIN_WINDOW")
            .ok()
            .as_deref()
            == Some("1")
        {
            log::info!("login window disabled by KORDWIN_DISABLE_LOGIN_WINDOW");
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
        let cs = match kordwin_ytm_auth::default_store(&self.data_dir) {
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
                    let _ = tx.send(BgMsg::Saved(Err(fmt_n(
                        t(Key::ErrBgTaskPrefix),
                        &[&e.to_string()],
                    ))));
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
                    // D23-3④: 全部探测失败 = Degraded/离线，不再显示语义冲突的「本地」。
                    self.network = NetworkState::degraded(StatusReason::AllProbesFailed);
                    self.manager
                        .set_state(NetworkState::degraded(StatusReason::AllProbesFailed));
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
                BgMsg::UpdateChecked(res) => self.apply_update_checked(res),
                BgMsg::UpdateDownloaded(res) => self.apply_update_downloaded(res),
                BgMsg::DiagExported(res) => {
                    self.diag_exporting = false;
                    match res {
                        Ok(sum) => {
                            log::info!(
                                "diagnostics bundle exported bytes={} files={}",
                                sum.bytes,
                                sum.files.len()
                            );
                            self.diag_export_status = Some(fmt_n(
                                t(Key::DiagExportDoneFmt),
                                &[&sum.zip_path.display().to_string()],
                            ));
                            self.diag_export_ok = true;
                        }
                        Err(e) => {
                            log::warn!("diagnostics export failed: {e}");
                            self.diag_export_status =
                                Some(format!("{}{}", t(Key::DiagExportFailedPrefix), e));
                            self.diag_export_ok = false;
                        }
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
                    match result {
                        Ok(img) => {
                            // Seed extraction is pure over decoded pixels (no IO on UI thread).
                            self.ingest_cover_pixels(&key, img.width, img.height, &img.rgba);
                            if self.current_cover_key().as_deref() == Some(key.as_str())
                                && self.last_seed_key.as_deref() != Some(key.as_str())
                            {
                                if let Some(rgb) = self.cover_seeds.get(&key).copied() {
                                    self.last_seed_key = Some(key.clone());
                                    kordwin_ui_kit::theme::set_seed_color(
                                        ctx,
                                        kordwin_ui_kit::color::tokens::seed_rgb(rgb),
                                    );
                                }
                            }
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
                        Err(()) => {
                            // Current cover failed (offline / missing artwork) → default seed.
                            if self.current_cover_key().as_deref() == Some(key.as_str())
                                && self.last_seed_key.as_deref() != Some(key.as_str())
                            {
                                self.last_seed_key = Some(key);
                                kordwin_ui_kit::theme::set_seed_color(
                                    ctx,
                                    kordwin_ui_kit::color::tokens::default_seed(),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        // Font registration becomes active on the next egui pass; skip painting
        // one frame instead of painting an unbound named font family.
        if !kordwin_ui_kit::fonts::fonts_active(ctx) {
            kordwin_ui_kit::fonts::install_fonts(ctx);
            ctx.request_repaint();
            return;
        }
        self.frames += 1;
        self.last_ppp = ctx.pixels_per_point();
        self.ui_ctx = Some(ctx.clone());
        self.sync_theme(ctx);
        self.poll_background(ctx);
        // P5-E: opt-in auto check (once per launch; only with a configured feed).
        if !self.update_auto_checked && self.update_auto_check {
            self.update_auto_checked = true;
            if matches!(self.update_state, crate::update::UpdateUiState::Idle)
                && self.effective_update_feed().is_some()
            {
                self.start_update_check();
            }
        }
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
        self.sync_dynamic_seed(ctx);
        // P5-D R2: apply the restored playback position once the restored
        // track actually starts playing, then persist queue/position changes.
        if let Some((vid, pos)) = self.pending_restore_seek.clone() {
            let cur = self
                .player
                .core()
                .queue
                .current()
                .map(|t| t.video_id.clone());
            if cur.as_deref() == Some(vid.as_str())
                && matches!(
                    self.player.state(),
                    QueueState::Playing | QueueState::Paused | QueueState::Buffering
                )
            {
                let _ = self.player.handle_op(QueueOp::Seek(pos));
                self.pending_restore_seek = None;
            }
        }
        self.maybe_persist_queue();
        self.top_bar(ctx);
        self.side_bar(ctx);
        self.render_queue_drawer(ctx);
        self.central(ctx);
        self.render_playback_bar(ctx);
        self.render_help_overlay(ctx);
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

    // ---------------- P4-D: native shell action wiring (D22-3) ----------------

    /// Apply a playback command coming from SMTC / tray menu / media hotkey.
    pub fn handle_media_command(&mut self, ctx: &egui::Context, cmd: MediaCommand) {
        match cmd {
            MediaCommand::PlayPause => {
                let _ = self.player.handle_op(QueueOp::PlayPause);
            }
            MediaCommand::Next => {
                let _ = self.player.handle_op(QueueOp::Next);
            }
            MediaCommand::Previous => {
                let _ = self.player.handle_op(QueueOp::Prev);
            }
        }
        ctx.request_repaint();
    }

    /// Handle an SMTC `ButtonPressed` event (Play/Pause/Next/Previous → queue op).
    pub fn handle_smtc_button(&mut self, ctx: &egui::Context, button: SmtcButton) {
        if let Some(cmd) = command_for_smtc_button(button) {
            self.handle_media_command(ctx, cmd);
        }
    }

    /// Handle a global media hotkey event from the native pump.
    pub fn handle_hotkey(&mut self, ctx: &egui::Context, action: HotkeyAction) {
        self.handle_media_command(ctx, command_for_hotkey(action));
    }

    /// Handle a tray right-click menu action (Show / PlayPause / Next / Prev / Quit).
    pub fn handle_tray_action(&mut self, ctx: &egui::Context, action: TrayAction) {
        match action {
            TrayAction::Show => {
                self.native_show_requests += 1;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.request_repaint();
            }
            TrayAction::Quit => {
                self.native_quit_requests += 1;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            other => {
                if let Some(cmd) = command_for_tray_action(other) {
                    self.handle_media_command(ctx, cmd);
                }
            }
        }
    }

    /// Dispatch an event from the native tray/hotkey pump thread.
    pub fn handle_pump_event(&mut self, ctx: &egui::Context, ev: PumpEvent) {
        match ev {
            PumpEvent::Tray(a) => self.handle_tray_action(ctx, a),
            PumpEvent::Hotkey(h) => self.handle_hotkey(ctx, h),
            PumpEvent::Closed => log::warn!("native tray/hotkey pump closed"),
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();
        let widget_focused = ctx.memory(|m| m.focused()).is_some();
        let (mut ctrl_k, mut ctrl_comma, mut back, mut forward, mut space, mut esc, mut help) =
            (false, false, false, false, false, false, false);
        ctx.input_mut(|i| {
            ctrl_k = i.consume_key(egui::Modifiers::COMMAND, egui::Key::K);
            ctrl_comma = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma);
            back = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft);
            forward = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight);
            if !wants_kb && i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) {
                back = true;
            }
            // P4-B: Space toggles play/pause only when no text input AND no
            // focused widget (focused buttons use Space to activate themselves).
            if !wants_kb
                && !widget_focused
                && i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
            {
                space = true;
            }
            esc = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
            help = i.consume_key(egui::Modifiers::NONE, egui::Key::Questionmark)
                || i.consume_key(egui::Modifiers::SHIFT, egui::Key::Questionmark);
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
        if space && !self.player.core().queue.is_empty() {
            let _ = self.player.handle_op(QueueOp::PlayPause);
        }
        if esc {
            if self.show_welcome {
                self.skip_onboarding();
            } else if self.help_open {
                self.help_open = false;
            } else if self.queue_open {
                self.queue_open = false;
            }
        }
        if help {
            self.help_open = !self.help_open;
            if self.help_open {}
        }
    }

    /// P4-B shortcut help overlay (`?` or top-bar "?" button; Esc closes).
    fn render_help_overlay(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let mut open = true;
        let rows = [
            (t(Key::ShortcutsRowSearch), "Ctrl+K"),
            (t(Key::ShortcutsRowNav), "Tab / Shift+Tab"),
            (t(Key::ShortcutsRowPlayPause), "Space"),
            (t(Key::ShortcutsRowNextPrev), "⏮ ⏯ ⏭"),
            (t(Key::ShortcutsRowSettings), "Ctrl+,"),
            (t(Key::ShortcutsRowEsc), "Esc"),
            (t(Key::ShortcutsRowHelp), "?"),
            (t(Key::ShortcutsRowLyrics), "—"),
        ];
        egui::Window::new(t(Key::ShortcutsTitle))
            .id(egui::Id::new("kordwin_shortcuts_help"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(kordwin_ui_kit::widgets::surface_frame(ctx))
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                egui::Grid::new("kordwin_shortcuts_grid")
                    .num_columns(2)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        for (desc, keys) in rows {
                            ui.label(
                                egui::RichText::new(keys)
                                    .strong()
                                    .color(roles_ctx(ui.ctx()).primary),
                            );
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
                if ui.button(t(Key::ShortcutsClose)).clicked() {
                    self.help_open = false;
                }
            });
        if !open {
            self.help_open = false;
        }
    }

    fn activated(ui: &egui::Ui, resp: &egui::Response) -> bool {
        resp.clicked() || kordwin_ui_kit::components::common::keyboard_activate(ui, resp)
    }

    fn nav_labeled(_ui: &egui::Ui, resp: &egui::Response, label: &str, enabled: bool) {
        let label = label.to_owned();
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label.clone())
        });
    }

    fn navigate_nav(&mut self, idx: usize) {
        match idx {
            0 => self.state.navigate(Route::Home),
            1 => self.state.navigate(Route::Explore),
            2 => self.state.navigate(Route::Library),
            3 => self.state.navigate(Route::Settings(SettingsTab::Network)),
            _ => {}
        }
    }

    fn nav_selection(&self) -> usize {
        match self.state.route() {
            Route::Explore => 1,
            Route::Library => 2,
            Route::Settings(_) => 3,
            _ => 0,
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        let roles = roles_ctx(ctx);
        egui::TopBottomPanel::top("kordwin_top")
            .exact_height(64.0)
            .frame(
                egui::Frame::new()
                    .fill(roles.surface)
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new(t(Key::AppTitle))
                            .font(font_id(TypeRole::TitleLarge, true))
                            .color(roles.on_surface),
                    );
                    ui.add_space(20.0);
                    // M3E capsule quick-search field (Ctrl+K focuses; Enter opens Search).
                    let search_resp = egui::Frame::new()
                        .fill(roles.surface_container_high)
                        .corner_radius(24)
                        .inner_margin(egui::Margin::symmetric(16, 8))
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                let (ir, _) = ui.allocate_exact_size(
                                    egui::vec2(18.0, 18.0),
                                    egui::Sense::hover(),
                                );
                                kordwin_ui_kit::components::paint_icon(
                                    ui.painter(),
                                    ir,
                                    Icon::Search,
                                    roles.on_surface_variant,
                                    2.0,
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.search_text)
                                        .id(egui::Id::new("kordwin_search_box"))
                                        .frame(false)
                                        .hint_text(t(Key::SearchPlaceholder))
                                        .font(font_id(TypeRole::BodyMedium, false))
                                        .desired_width(330.0),
                                )
                            })
                        })
                        .inner
                        .inner;
                    if self.state.take_search_focus() {
                        search_resp.request_focus();
                    }
                    // D23-3⑦: 顶栏是唯一的快速搜索入口（Ctrl+K 聚焦，Enter 进入搜索页并查询）。
                    if search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let q = self.search_text.trim().to_string();
                        if !q.is_empty() {
                            self.search.input = q;
                            self.search.debounce_at = Some(Instant::now());
                        }
                        self.state.navigate(Route::Search);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let reduced = self.theme.reduced_motion;
                        let help = expressive_button(
                            ui,
                            egui::Id::new("top_help"),
                            "?",
                            None,
                            ButtonKind::Text,
                            self.help_open,
                            true,
                            reduced,
                        );
                        Self::nav_labeled(ui, &help, "?", true);
                        if Self::activated(ui, &help) {
                            self.help_open = !self.help_open;
                        }
                        let capsule = status_capsule(ui, &self.network);
                        if capsule.clicked() {
                            self.state.on_status_capsule_click();
                        }
                    });
                });
            });
    }

    fn side_bar(&mut self, ctx: &egui::Context) {
        let roles = roles_ctx(ctx);
        let reduced = self.theme.reduced_motion;
        let screen_w = ctx.screen_rect().width();
        let wide = !self.state.sidebar_collapsed && screen_w >= 720.0;
        let items = [
            NavItem {
                icon: Icon::Home,
                label: t(Key::NavHome),
            },
            NavItem {
                icon: Icon::Explore,
                label: t(Key::NavExplore),
            },
            NavItem {
                icon: Icon::Library,
                label: t(Key::NavLibrary),
            },
            NavItem {
                icon: Icon::Settings,
                label: t(Key::NavSettings),
            },
        ];
        let selected = self.nav_selection();
        if wide {
            egui::SidePanel::left("kordwin_nav")
                .resizable(false)
                .exact_width(SIDEBAR_WIDTH)
                .frame(
                    egui::Frame::new()
                        .fill(roles.surface)
                        .inner_margin(egui::Margin::symmetric(8, 12)),
                )
                .show(ctx, |ui| {
                    let mut sel = selected;
                    if kordwin_ui_kit::components::navigation_rail(
                        ui,
                        egui::Id::new("kordwin_nav_rail"),
                        &mut sel,
                        &items,
                        96.0,
                        reduced,
                    ) {
                        self.navigate_nav(sel);
                    }
                    ui.add_space(8.0);
                    let avail = ui.available_size();
                    ui.allocate_ui_with_layout(
                        avail,
                        egui::Layout::bottom_up(egui::Align::Center),
                        |ui| {
                            // Keep the rail footer clear of the floating playback toolbar.
                            ui.add_space(86.0);
                            let toggle = t(Key::SidebarCollapse);
                            let resp = expressive_button(
                                ui,
                                egui::Id::new("nav_collapse"),
                                toggle,
                                None,
                                ButtonKind::Text,
                                false,
                                true,
                                reduced,
                            );
                            Self::nav_labeled(ui, &resp, toggle, true);
                            if Self::activated(ui, &resp) {
                                self.state.toggle_sidebar();
                            }
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(crate::version_label())
                                    .font(font_id(TypeRole::LabelSmall, false))
                                    .color(roles.on_surface_variant),
                            );
                        },
                    );
                });
        } else {
            egui::TopBottomPanel::top("kordwin_short_nav")
                .frame(
                    egui::Frame::new()
                        .fill(roles.surface)
                        .inner_margin(egui::Margin::symmetric(16, 6)),
                )
                .show(ctx, |ui| {
                    let mut sel = selected;
                    if kordwin_ui_kit::components::short_navigation_bar(
                        ui,
                        egui::Id::new("kordwin_short_nav_bar"),
                        &mut sel,
                        &items,
                        reduced,
                    ) {
                        self.navigate_nav(sel);
                    }
                    ui.horizontal(|ui| {
                        let toggle_key = if self.state.sidebar_collapsed {
                            Key::SidebarExpand
                        } else {
                            Key::SidebarCollapse
                        };
                        let toggle = t(toggle_key);
                        let resp = expressive_button(
                            ui,
                            egui::Id::new("nav_collapse"),
                            toggle,
                            None,
                            ButtonKind::Text,
                            false,
                            true,
                            reduced,
                        );
                        Self::nav_labeled(ui, &resp, toggle, true);
                        if Self::activated(ui, &resp) {
                            self.state.toggle_sidebar();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(crate::version_label())
                                    .font(font_id(TypeRole::LabelSmall, false))
                                    .color(roles.on_surface_variant),
                            );
                        });
                    });
                });
        }
    }

    fn central(&mut self, ctx: &egui::Context) {
        let roles = roles_ctx(ctx);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(roles.surface_container)
                    .inner_margin(egui::Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                if self.store_error.is_some() {
                    egui::Frame::new()
                        .fill(roles.warning_container)
                        .corner_radius(16)
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(t(Key::StoreErrorBanner))
                                    .color(roles.on_warning_container),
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

    /// Interactive card title with visible ellipsized text and the full title
    /// as the accessible label (kittest / screen readers keep the real name).
    fn card_title_button(
        ui: &mut egui::Ui,
        id: egui::Id,
        full_label: &str,
        display: &str,
        width: f32,
        reduced_motion: bool,
    ) -> egui::Response {
        let roles = roles_ctx(ui.ctx());
        let ppp = ui.ctx().pixels_per_point();
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(width.max(48.0), 30.0), egui::Sense::hover());
        let resp = ui.interact(rect, id, egui::Sense::click());
        let hover = kordwin_ui_kit::components::common::spring01(
            ui,
            id.with("hover"),
            resp.hovered(),
            kordwin_ui_kit::motion::MotionKind::Effect,
            reduced_motion,
        );
        let painter = ui.painter_at(rect.expand(1.0));
        if hover > 0.01 {
            painter.rect_filled(
                rect.shrink(1.0),
                10.0,
                kordwin_ui_kit::components::common::with_alpha(roles.on_surface, 0.08 * hover),
            );
        }
        let galley = painter.layout_no_wrap(
            display.to_owned(),
            font_id(TypeRole::LabelLarge, true),
            roles.on_surface,
        );
        let text_x = rect.min.x + (rect.width() - galley.size().x).max(0.0) * 0.5;
        painter.galley(
            egui::pos2(text_x, rect.center().y - galley.size().y * 0.5),
            galley,
            roles.on_surface,
        );
        if resp.has_focus() {
            kordwin_ui_kit::components::common::paint_focus(
                &painter,
                rect,
                kordwin_ui_kit::shape::ShapeKind::RoundedRect(12.0),
                &roles,
                ppp,
            );
        }
        if resp.clicked() {
            resp.request_focus();
        }
        let full = full_label.to_owned();
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, full.clone())
        });
        resp
    }

    /// M3E tonal media card (Home / Explore): cover + title + subtitle.
    #[allow(clippy::too_many_arguments)]
    fn media_card(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        item: &TrackItem,
        size: egui::Vec2,
        cover: f32,
        title_chars: usize,
        show_subtitle: bool,
        reduced_motion: bool,
    ) -> bool {
        let roles = roles_ctx(ui.ctx());
        let mut open = false;
        let resp = card(ui, id, size, false, reduced_motion, |ui| {
            self.cover_ui(
                ui,
                item.thumbnails.first().map(|t| t.url.as_str()),
                ThumbSize::W226,
                cover,
            );
            ui.add_space(2.0);
            let w = ui.available_width();
            let display = truncate_chars(&item.title, title_chars);
            let tb = Self::card_title_button(
                ui,
                id.with("title"),
                &item.title,
                &display,
                w,
                reduced_motion,
            );
            if Self::activated(ui, &tb) {
                open = true;
            }
            if show_subtitle {
                let sub = truncate_chars(&item.subtitle_text(), 14);
                if !sub.is_empty() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(sub)
                                .font(font_id(TypeRole::LabelSmall, false))
                                .color(roles.on_surface_variant),
                        )
                        .truncate(),
                    );
                }
            }
        });
        open || resp.clicked()
    }

    fn render_home(&mut self, ui: &mut egui::Ui) {
        let roles = roles_ctx(ui.ctx());
        let reduced = self.theme.reduced_motion;
        let now = now_secs();
        let notice = self.home_notice_text(now);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(t(Key::PageHomeTitle))
                    .font(font_id(TypeRole::HeadlineMedium, true))
                    .color(roles.on_surface),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let retry = expressive_button(
                    ui,
                    egui::Id::new("home_retry"),
                    t(Key::HomeRetry),
                    Some(Icon::Repeat),
                    ButtonKind::Tonal,
                    false,
                    !self.home_loading,
                    reduced,
                );
                if Self::activated(ui, &retry) && !self.home_loading {
                    self.start_home_load();
                }
                if let Some(n) = &notice {
                    let color = if self.home_offline {
                        roles.warning
                    } else {
                        roles.on_surface_variant
                    };
                    ui.label(
                        egui::RichText::new(n)
                            .font(font_id(TypeRole::LabelMedium, self.home_offline))
                            .color(color),
                    );
                }
                if self.home_loading && self.home_page.is_some() {
                    ui.label(
                        egui::RichText::new(t(Key::HomeLoading))
                            .font(font_id(TypeRole::LabelSmall, false))
                            .color(roles.on_surface_variant),
                    );
                }
            });
        });
        ui.add_space(12.0);

        if let Some(err) = self.home_error.clone() {
            StateBlock::error(
                t(Key::HomeErrorTitle),
                t(Key::HomeErrorBody),
                t(Key::HomeErrorNext),
                Some(&err),
            )
            .show(ui, |ui| {
                // Keep the explicit "no cache" footnote (existing behaviour/tests).
                ui.label(
                    egui::RichText::new(t(Key::HomeEmptyCache))
                        .font(font_id(TypeRole::LabelSmall, false))
                        .color(roles.on_surface_variant),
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
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(title)
                        .font(font_id(TypeRole::TitleLarge, true))
                        .color(roles.on_surface),
                );
                ui.add_space(4.0);
                let mut clicked_item: Option<TrackItem> = None;
                egui::ScrollArea::horizontal()
                    .id_salt(("home_shelf", idx))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (j, item) in sec.items.iter().enumerate() {
                                let id = egui::Id::new(("home_card", idx, j));
                                if self.media_card(
                                    ui,
                                    id,
                                    item,
                                    egui::vec2(176.0, 232.0),
                                    120.0,
                                    8,
                                    true,
                                    reduced,
                                ) {
                                    clicked_item = Some(item.clone());
                                }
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
            loading_block(ui, t(Key::HomeLoading));
        } else if self.home_error.is_none() {
            StateBlock::empty(t(Key::HomeEmptyCache), t(Key::HomeEmptyHint)).show(ui, |_| {});
        }
    }

    // ---------------- P5-F: first-run onboarding wizard (language → proxy → pear import) ----------------

    fn onboard_proxy_form(&self) -> NetworkForm {
        let mut f = NetworkForm::from_config(&self.current_config, self.creds.as_ref());
        // Onboarding stays simple: credentials are configured later in Settings
        // (password never kept in form JSON; CredStore handles it there).
        f.auth_on = false;
        f.username.clear();
        f.password.clear();
        f.has_saved_credential = false;
        f.errors.clear();
        f
    }

    /// Apply a proxy config imported from pear (or tested in onboarding):
    /// save doc to kv + apply via Egress + run connectivity diagnostics, all on
    /// the background runtime (UI thread does no disk/network work).
    fn spawn_apply_imported_proxy(&mut self, cfg: ProxyConfig) {
        self.form.errors.clear();
        self.save_status = None;
        let Some(store) = self.store.clone() else {
            let _ = self.manager.apply(cfg, self.creds.as_ref());
            self.network = self.manager.state();
            return;
        };
        let Some(handle) = self.handle.clone() else {
            if let Ok(json) = serde_json::to_string(&ProxyConfigDoc::new(cfg.clone())) {
                let _ = store.set(crate::boot::PROXY_CONFIG_KEY, &json);
            }
            let _ = self.manager.apply(cfg, self.creds.as_ref());
            self.network = self.manager.state();
            return;
        };
        self.pending_save = true;
        self.pending_probe = true;
        self.probe_started_at = Some(Instant::now());
        self.probe_frames_start = Some(self.frames);
        self.network = NetworkState::probing();
        self.manager.set_state(NetworkState::probing());
        let creds = self.creds.clone();
        let manager = self.manager.clone();
        let mgr2 = manager.clone();
        let tx = self.tx.clone();
        let h2 = handle.clone();
        handle.spawn(async move {
            let join = tokio::task::spawn_blocking(move || -> Result<ProxyConfig, String> {
                let _guard = h2.enter();
                let doc = ProxyConfigDoc::new(cfg.clone());
                let json = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
                store
                    .set(crate::boot::PROXY_CONFIG_KEY, &json)
                    .map_err(|e| format!("{e:#}"))?;
                log::info!("proxy config applied: {}", cfg.redacted_summary());
                mgr2.apply(cfg.clone(), creds.as_ref())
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
                    let _ = tx.send(BgMsg::Saved(Err(fmt_n(
                        t(Key::ErrBgTaskPrefix),
                        &[&e.to_string()],
                    ))));
                }
            }
        });
    }

    /// Onboarding proxy step: validate form → save/apply → run diagnostics.
    pub fn onboard_test_connection(&mut self) {
        if self.pending_save || self.pending_probe {
            return;
        }
        let errs = self.form.validate();
        if !errs.is_empty() {
            self.form.errors = errs;
            return;
        }
        match self.form.build_config(None, self.creds.as_ref()) {
            Ok(cfg) => {
                self.current_config = cfg.clone();
                self.spawn_apply_imported_proxy(cfg);
            }
            Err(e) => self.form.errors.push(e),
        }
    }

    /// Onboarding proxy step "下一步": save/apply valid config then continue.
    fn onboard_proxy_next(&mut self) {
        let errs = self.form.validate();
        if !errs.is_empty() {
            self.form.errors = errs;
            return;
        }
        match self.form.build_config(None, self.creds.as_ref()) {
            Ok(cfg) => {
                let changed = cfg != self.current_config;
                self.current_config = cfg.clone();
                if changed || self.store.is_some() {
                    self.spawn_apply_imported_proxy(cfg);
                }
                self.onboard_step = OnboardStep::PearImport;
            }
            Err(e) => self.form.errors.push(e),
        }
    }

    fn pear_note_text(note: crate::pear_import::ImportNote) -> &'static str {
        use crate::pear_import::ImportNote as N;
        match note {
            N::ProxyCredentialsSkipped => t(Key::PearNoteProxyCredsSkipped),
            N::AccentNotMappable => t(Key::PearNoteAccentNotMappable),
            N::InvalidThemeValue => t(Key::PearNoteInvalidTheme),
            N::InvalidProxyUrl => t(Key::PearNoteInvalidProxy),
            N::UnsupportedProxyScheme => t(Key::PearNoteUnsupportedProxy),
            N::SomeBypassRulesSkipped => t(Key::PearNoteBypassSkipped),
            N::SensitiveFieldsIgnored => t(Key::PearNoteSensitiveIgnored),
            N::FileTooLarge => t(Key::PearNoteFileTooLarge),
            N::InvalidJson => t(Key::PearNoteInvalidJson),
            N::FileUnreadable => t(Key::PearNoteFileUnreadable),
            N::NoImportableFields => t(Key::PearNoteNoFields),
        }
    }

    fn pear_proxy_summary(p: &crate::pear_import::ImportedProxy) -> String {
        let mut s = match p.mode {
            ProxyMode::Direct => t(Key::ModeDirect).to_string(),
            ProxyMode::System => t(Key::ModeSystem).to_string(),
            ProxyMode::Manual => format!(
                "{} {}",
                t(Key::ModeManual),
                p.url.as_deref().unwrap_or("(none)")
            ),
        };
        if !p.rules.is_empty() {
            s.push_str(&format!(
                " · {}",
                fmt_n(t(Key::PearImportRulesFmt), &[&p.rules.len().to_string()])
            ));
        }
        s
    }

    fn pear_appearance_summary(a: &crate::pear_import::ImportedAppearance) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(id) = a.theme {
            let key = match id {
                ThemeId::DynamicDark => Key::ThemeDynamicDark,
                ThemeId::DynamicLight => Key::ThemeDynamicLight,
                ThemeId::HighContrast => Key::ThemeHighContrast,
            };
            parts.push(t(key).to_string());
        }
        if let Some(rm) = a.reduced_motion {
            parts.push(format!(
                "{}: {}",
                t(Key::ThemeReducedMotion),
                if rm {
                    t(Key::OnboardYes)
                } else {
                    t(Key::OnboardNo)
                }
            ));
        }
        parts.join(" · ")
    }

    /// Read-only import of the cached pear plan into Kordwin. Never overwrites
    /// settings already saved in Kordwin (idempotent). Returns the outcome.
    pub fn apply_pear_import(
        &mut self,
        ctx: &egui::Context,
    ) -> crate::pear_import::PearImportStatus {
        use crate::pear_import::{ImportNote, PearImportStatus, PearReadResult};
        let mut status = PearImportStatus::default();
        let PearReadResult::Parsed(plan) = self.pear_read.clone() else {
            if let PearReadResult::Invalid(note) = self.pear_read.clone() {
                status.notes.push(note);
            }
            status.nothing = true;
            self.pear_import_status = Some(status.clone());
            return status;
        };
        status.notes = plan.notes.clone();
        let proxy_saved = self
            .store
            .as_ref()
            .and_then(|s| s.get(crate::boot::PROXY_CONFIG_KEY).ok().flatten())
            .is_some();
        let theme_saved = self
            .store
            .as_ref()
            .and_then(|s| s.get(crate::boot::THEME_STATE_KEY).ok().flatten())
            .is_some();
        if let Some(proxy) = &plan.proxy {
            if proxy_saved {
                status.skipped_saved_proxy = true;
            } else {
                let cfg = proxy.to_config();
                if cfg.validate().is_ok() {
                    self.current_config = cfg.clone();
                    self.form = NetworkForm::from_config(&cfg, self.creds.as_ref());
                    self.spawn_apply_imported_proxy(cfg);
                    status.imported_proxy = true;
                } else {
                    status.notes.push(ImportNote::InvalidProxyUrl);
                }
            }
        }
        if let Some(app) = &plan.appearance {
            if theme_saved {
                status.skipped_saved_appearance = true;
            } else {
                let mut st = self.theme;
                if let Some(id) = app.theme {
                    st.id = id;
                }
                if let Some(rm) = app.reduced_motion {
                    st.reduced_motion = rm;
                }
                if st != self.theme {
                    self.set_theme_state(ctx, st);
                }
                if app.theme.is_some() || app.reduced_motion.is_some() {
                    status.imported_appearance = true;
                }
            }
        }
        if !status.imported_proxy
            && !status.imported_appearance
            && !status.skipped_saved_proxy
            && !status.skipped_saved_appearance
        {
            status.nothing = true;
        }
        self.pear_import_status = Some(status.clone());
        status
    }

    fn render_pear_status_lines(
        &self,
        ui: &mut egui::Ui,
        status: &crate::pear_import::PearImportStatus,
    ) {
        let pal = roles_ctx(ui.ctx());
        let mut parts: Vec<&'static str> = Vec::new();
        if status.imported_proxy {
            parts.push(t(Key::PearImportDoneProxy));
        }
        if status.imported_appearance {
            parts.push(t(Key::PearImportDoneAppearance));
        }
        if status.skipped_saved_proxy || status.skipped_saved_appearance {
            parts.push(t(Key::PearImportSkippedSaved));
        }
        if status.nothing || parts.is_empty() {
            parts.push(t(Key::PearImportNothing));
        }
        let color = if status.imported_proxy || status.imported_appearance {
            pal.success
        } else {
            pal.warning
        };
        let text = fmt_n(t(Key::PearImportSavedFmt), &[&parts.join(" ")]);
        ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(color)).wrap());
        for n in &status.notes {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(Self::pear_note_text(*n))
                        .size(11.0)
                        .color(pal.on_surface_variant),
                )
                .wrap(),
            );
        }
    }

    fn render_pear_plan_summary(
        &self,
        ui: &mut egui::Ui,
        plan: &crate::pear_import::PearImportPlan,
    ) {
        let pal = roles_ctx(ui.ctx());
        if let Some(p) = &plan.proxy {
            ui.label(
                egui::RichText::new(fmt_n(
                    t(Key::PearImportProxyFmt),
                    &[&Self::pear_proxy_summary(p)],
                ))
                .size(12.0),
            );
        }
        if let Some(a) = &plan.appearance {
            if !a.is_empty() {
                ui.label(
                    egui::RichText::new(fmt_n(
                        t(Key::PearImportAppearanceFmt),
                        &[&Self::pear_appearance_summary(a)],
                    ))
                    .size(12.0),
                );
            }
        }
        if !plan.has_importable() {
            ui.label(
                egui::RichText::new(t(Key::PearImportNothing))
                    .size(12.0)
                    .color(pal.warning),
            );
        }
        for n in &plan.notes {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(Self::pear_note_text(*n))
                        .size(11.0)
                        .color(pal.on_surface_variant),
                )
                .wrap(),
            );
        }
    }

    /// P5-F first-run onboarding (language → proxy → optional pear import).
    /// Keyboard: Tab moves focus, Enter activates buttons, Esc skips onboarding.
    fn welcome_page(&mut self, ui: &mut egui::Ui) {
        let step = self.onboard_step;
        ui.add_space(16.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.set_min_width(620.0_f32.min(ui.available_width()));
            ui.label(
                egui::RichText::new(fmt_n(
                    t(Key::OnboardStepFmt),
                    &[&step.index().to_string(), &OnboardStep::TOTAL.to_string()],
                ))
                .size(12.0)
                .color(roles_ctx(ui.ctx()).on_surface_variant),
            );
            ui.add_space(2.0);
            match step {
                OnboardStep::Welcome => {
                    ui.heading(t(Key::WelcomeTitle));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardWelcomeBody))
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(t(Key::OnboardLangLabel)).strong());
                    ui.horizontal(|ui| {
                        for l in [Lang::Zh, Lang::En] {
                            let lab = match l {
                                Lang::Zh => t(Key::LanguageZh),
                                Lang::En => t(Key::LanguageEn),
                            };
                            if ui.selectable_label(lang() == l, lab).clicked() && lang() != l {
                                set_lang(l);
                                self.persist_lang(l);
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui.button(t(Key::OnboardNext)).clicked() {
                            self.goto_onboard_step(OnboardStep::Proxy);
                        }
                        if ui.button(t(Key::OnboardSkip)).clicked() {
                            self.skip_onboarding();
                        }
                    });
                }
                OnboardStep::Proxy => {
                    ui.heading(t(Key::OnboardProxyTitle));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardProxyBody))
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(self.status_line_text())
                            .color(roles_ctx(ui.ctx()).on_surface_variant),
                    );
                    ui.add_space(6.0);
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
                            ui.label(egui::RichText::new(e).color(roles_ctx(ui.ctx()).warning));
                        }
                        if let Some(e) = self.error_for(FormField::Port) {
                            ui.label(egui::RichText::new(e).color(roles_ctx(ui.ctx()).warning));
                        }
                    }
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardTestHint))
                                .size(12.0)
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button(t(Key::OnboardBack)).clicked() {
                            self.onboard_step = OnboardStep::Welcome;
                        }
                        let busy = self.pending_save || self.pending_probe;
                        if ui
                            .add_enabled(!busy, egui::Button::new(t(Key::BtnOnboardTest)))
                            .clicked()
                        {
                            self.onboard_test_connection();
                        }
                        if ui.button(t(Key::OnboardNext)).clicked() {
                            self.onboard_proxy_next();
                        }
                        if ui.button(t(Key::OnboardSkipStep)).clicked() {
                            self.onboard_step = OnboardStep::PearImport;
                        }
                        if ui.button(t(Key::OnboardSkip)).clicked() {
                            self.skip_onboarding();
                        }
                    });
                }
                OnboardStep::PearImport => {
                    ui.heading(t(Key::OnboardImportTitle));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardImportBody))
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    match self.pear_read.clone() {
                        crate::pear_import::PearReadResult::NotFound => {
                            ui.label(
                                egui::RichText::new(t(Key::OnboardImportNone))
                                    .color(roles_ctx(ui.ctx()).on_surface_variant),
                            );
                        }
                        crate::pear_import::PearReadResult::Invalid(note) => {
                            ui.label(
                                egui::RichText::new(fmt_n(
                                    t(Key::PearImportInvalidFmt),
                                    &[Self::pear_note_text(note)],
                                ))
                                .color(roles_ctx(ui.ctx()).warning),
                            );
                        }
                        crate::pear_import::PearReadResult::Parsed(plan) => {
                            if let Some(p) = &self.pear_config_path {
                                ui.label(
                                    egui::RichText::new(p.display().to_string())
                                        .size(11.0)
                                        .color(roles_ctx(ui.ctx()).on_surface_variant),
                                );
                            }
                            ui.add_space(4.0);
                            self.render_pear_plan_summary(ui, &plan);
                            ui.add_space(6.0);
                            if plan.has_importable() {
                                ui.checkbox(
                                    &mut self.pear_import_enabled,
                                    t(Key::OnboardPearEnabledCheck),
                                );
                            }
                        }
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button(t(Key::OnboardBack)).clicked() {
                            self.goto_onboard_step(OnboardStep::Proxy);
                        }
                        if ui.button(t(Key::OnboardSkipStep)).clicked() {
                            self.skip_onboarding();
                        }
                        if ui
                            .add(egui::Button::new(
                                egui::RichText::new(t(Key::OnboardFinish)).strong(),
                            ))
                            .clicked()
                        {
                            if self.pear_import_enabled {
                                let _ = self.apply_pear_import(ui.ctx());
                            }
                            self.skip_onboarding();
                        }
                        if ui.button(t(Key::OnboardSkip)).clicked() {
                            self.skip_onboarding();
                        }
                    });
                }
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
                egui::ScrollArea::vertical()
                    .id_salt(("settings_scroll", format!("{tab:?}")))
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if tab == SettingsTab::Network {
                            self.network_page(ui);
                        } else if tab == SettingsTab::Appearance {
                            self.appearance_page(ui);
                        } else if tab == SettingsTab::About {
                            surface_frame(ui.ctx()).show(ui, |ui| {
                                ui.label(format!("{} · MIT", crate::version_label()));
                                ui.label(
                                    egui::RichText::new(fmt_n(
                                        t(Key::StageLabelFmt),
                                        &[crate::APP_STAGE],
                                    ))
                                    .color(roles_ctx(ui.ctx()).on_surface_variant),
                                );
                                ui.label(
                                    egui::RichText::new(fmt_n(
                                        t(Key::DataDirLabelFmt),
                                        &[&self.data_dir.display().to_string()],
                                    ))
                                    .color(roles_ctx(ui.ctx()).on_surface_variant),
                                );
                            });
                            ui.add_space(8.0);
                            // P5-C: local diagnostics bundle export (zero telemetry).
                            surface_frame(ui.ctx()).show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(t(Key::AboutDiagTitle))
                                        .strong()
                                        .size(16.0),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(t(Key::DiagExportHint))
                                            .size(12.0)
                                            .color(roles_ctx(ui.ctx()).on_surface_variant),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(6.0);
                                let btn = ui.add_enabled(
                                    !self.diag_exporting,
                                    egui::Button::new(t(Key::BtnExportDiag)),
                                );
                                if btn.clicked() {
                                    self.start_diag_export();
                                }
                                if self.diag_exporting {
                                    ui.label(
                                        egui::RichText::new(t(Key::DiagExporting))
                                            .size(12.0)
                                            .color(roles_ctx(ui.ctx()).on_surface_variant),
                                    );
                                } else if let Some(st) = &self.diag_export_status {
                                    let color = if self.diag_export_ok {
                                        roles_ctx(ui.ctx()).success
                                    } else {
                                        roles_ctx(ui.ctx()).warning
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(st).size(12.0).color(color),
                                        )
                                        .wrap(),
                                    );
                                }
                                ui.label(
                                    egui::RichText::new(t(Key::CrashHint))
                                        .size(12.0)
                                        .color(roles_ctx(ui.ctx()).on_surface_variant),
                                );
                            });
                            ui.add_space(8.0);
                            // P5-E: verified software update (zero telemetry; manual or opt-in auto check).
                            surface_frame(ui.ctx()).show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(t(Key::AboutUpdateTitle))
                                        .strong()
                                        .size(16.0),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(t(Key::UpdateHint))
                                            .size(12.0)
                                            .color(roles_ctx(ui.ctx()).on_surface_variant),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);
                                let feed_configured = self.effective_update_feed().is_some();
                                let feed_color = if feed_configured {
                                    roles_ctx(ui.ctx()).on_surface_variant
                                } else {
                                    roles_ctx(ui.ctx()).warning
                                };
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(if feed_configured {
                                            t(Key::UpdateFeedConfigured)
                                        } else {
                                            t(Key::UpdateFeedNotConfigured)
                                        })
                                        .size(12.0)
                                        .color(feed_color),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(6.0);
                                let busy = matches!(
                                    self.update_state,
                                    crate::update::UpdateUiState::Checking
                                        | crate::update::UpdateUiState::Downloading { .. }
                                );
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            egui::Button::new(t(Key::BtnCheckUpdate)),
                                        )
                                        .clicked()
                                    {
                                        self.start_update_check();
                                    }
                                    let mut auto = self.update_auto_check;
                                    if ui.checkbox(&mut auto, t(Key::UpdateAutoCheck)).changed() {
                                        self.set_update_auto_check(auto);
                                    }
                                });
                                ui.add_space(4.0);
                                let pal = roles_ctx(ui.ctx());
                                match self.update_state.clone() {
                                    crate::update::UpdateUiState::Idle => {}
                                    // Feed status line above already shows the "not configured" copy.
                                    crate::update::UpdateUiState::NotConfigured => {}
                                    crate::update::UpdateUiState::Checking => {
                                        ui.label(
                                            egui::RichText::new(t(Key::UpdateChecking))
                                                .size(12.0)
                                                .color(pal.on_surface_variant),
                                        );
                                    }
                                    crate::update::UpdateUiState::UpToDate { version } => {
                                        ui.label(
                                            egui::RichText::new(fmt_n(
                                                t(Key::UpdateUpToDateFmt),
                                                &[&version],
                                            ))
                                            .size(12.0)
                                            .color(pal.success),
                                        );
                                    }
                                    crate::update::UpdateUiState::Available { manifest } => {
                                        ui.label(
                                            egui::RichText::new(fmt_n(
                                                t(Key::UpdateAvailableFmt),
                                                &[&manifest.version, env!("CARGO_PKG_VERSION")],
                                            ))
                                            .strong()
                                            .size(13.0),
                                        );
                                        if !manifest.notes.trim().is_empty() {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(format!(
                                                        "{}{}",
                                                        t(Key::UpdateNotesLabel),
                                                        manifest.notes
                                                    ))
                                                    .size(12.0),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        ui.add_space(4.0);
                                        if ui
                                            .add(egui::Button::new(t(Key::BtnDownloadUpdate)))
                                            .clicked()
                                        {
                                            self.start_update_download();
                                        }
                                    }
                                    crate::update::UpdateUiState::Downloading { version } => {
                                        ui.label(
                                            egui::RichText::new(fmt_n(
                                                t(Key::UpdateDownloadingFmt),
                                                &[&version],
                                            ))
                                            .size(12.0)
                                            .color(pal.on_surface_variant),
                                        );
                                    }
                                    crate::update::UpdateUiState::Downloaded { path, .. } => {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(fmt_n(
                                                    t(Key::UpdateDownloadedFmt),
                                                    &[&path.display().to_string()],
                                                ))
                                                .size(12.0)
                                                .color(pal.success),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(4.0);
                                        if ui
                                            .add(egui::Button::new(t(Key::BtnInstallUpdate)))
                                            .clicked()
                                        {
                                            self.start_update_install();
                                        }
                                    }
                                    crate::update::UpdateUiState::Installing { version } => {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(fmt_n(
                                                    t(Key::UpdateInstallingFmt),
                                                    &[&version],
                                                ))
                                                .size(12.0)
                                                .color(pal.on_surface_variant),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    crate::update::UpdateUiState::Failed { kind, detail } => {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(t(kind.i18n_key()))
                                                    .size(12.0)
                                                    .color(pal.warning),
                                            )
                                            .wrap(),
                                        );
                                        if !detail.is_empty() {
                                            egui::CollapsingHeader::new(t(Key::StateDetailsToggle))
                                                .id_salt("update-diag-details")
                                                .default_open(false)
                                                .show(ui, |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(detail)
                                                                .size(11.0)
                                                                .color(pal.on_surface_variant),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                        }
                                    }
                                }
                            });
                            ui.add_space(8.0);
                            // P5-F: read-only pear-desktop import (idempotent; never overwrites saved Kordwin settings).
                            surface_frame(ui.ctx()).show(ui, |ui| {
                                let pal = roles_ctx(ui.ctx());
                                ui.label(
                                    egui::RichText::new(t(Key::AboutPearTitle))
                                        .strong()
                                        .size(16.0),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(t(Key::PearImportHint))
                                            .size(12.0)
                                            .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(6.0);
                                let mut can_import = false;
                                match self.pear_read.clone() {
                                    crate::pear_import::PearReadResult::NotFound => {
                                        ui.label(
                                            egui::RichText::new(t(Key::PearImportNotFound))
                                                .size(12.0)
                                                .color(pal.on_surface_variant),
                                        );
                                    }
                                    crate::pear_import::PearReadResult::Invalid(note) => {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(fmt_n(
                                                    t(Key::PearImportInvalidFmt),
                                                    &[Self::pear_note_text(note)],
                                                ))
                                                .size(12.0)
                                                .color(pal.warning),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    crate::pear_import::PearReadResult::Parsed(plan) => {
                                        can_import = plan.has_importable();
                                        if let Some(p) = &self.pear_config_path {
                                            ui.label(
                                                egui::RichText::new(p.display().to_string())
                                                    .size(11.0)
                                                    .color(pal.on_surface_variant),
                                            );
                                        }
                                        self.render_pear_plan_summary(ui, &plan);
                                    }
                                }
                                ui.add_space(6.0);
                                if ui
                                    .add_enabled(
                                        can_import,
                                        egui::Button::new(t(Key::BtnPearImport)),
                                    )
                                    .clicked()
                                {
                                    let _ = self.apply_pear_import(ui.ctx());
                                }
                                if let Some(st) = self.pear_import_status.clone() {
                                    self.render_pear_status_lines(ui, &st);
                                }
                            });
                        } else {
                            surface_frame(ui.ctx()).show(ui, |ui| {
                                ui.label(t(Key::SettingsPlaceholder));
                            });
                        }
                        ui.add_space(96.0);
                    });
            });
        });
    }

    // ---------------- P5-E: verified auto update (check / download / install) ----------------

    /// Effective feed URL: `KORDWIN_UPDATE_FEED_URL` env overrides `update.feed_url` kv.
    pub fn effective_update_feed(&self) -> Option<String> {
        crate::update::resolve_feed_url(self.update_feed_url.as_deref())
    }

    fn spawn_update_bg<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        if let Some(h) = &self.handle {
            h.spawn(fut);
        } else {
            // Headless/tests without a runtime handle: tiny background runtime.
            let _ = std::thread::Builder::new()
                .name("kordwin-update-bg".into())
                .spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        rt.block_on(fut);
                    }
                });
        }
    }

    pub fn apply_update_checked(
        &mut self,
        res: Result<crate::update::UpdateCheckOutcome, crate::update::UpdateFailure>,
    ) {
        use crate::update::{UpdateCheckOutcome, UpdateUiState};
        match res {
            Ok(UpdateCheckOutcome::Available { manifest }) => {
                log::info!("update check: available version={}", manifest.version);
                self.update_state = UpdateUiState::Available { manifest };
            }
            Ok(UpdateCheckOutcome::UpToDate { latest }) => {
                log::info!("update check: up to date latest={latest}");
                self.update_state = UpdateUiState::UpToDate { version: latest };
            }
            Ok(UpdateCheckOutcome::RemoteOlder { remote }) => {
                log::info!("update check: remote older remote={remote}");
                self.update_state = UpdateUiState::UpToDate { version: remote };
            }
            Err(f) => {
                log::warn!("update check failed: {}", f.detail());
                self.update_state = UpdateUiState::Failed {
                    kind: f.kind(),
                    detail: f.detail(),
                };
            }
        }
    }

    pub fn apply_update_downloaded(
        &mut self,
        res: Result<(String, std::path::PathBuf), crate::update::UpdateFailure>,
    ) {
        use crate::update::UpdateUiState;
        match res {
            Ok((version, path)) => {
                log::info!("update downloaded version={version} sha256_verified=1");
                self.update_state = UpdateUiState::Downloaded { version, path };
            }
            Err(f) => {
                log::warn!("update download failed: {}", f.detail());
                self.update_state = UpdateUiState::Failed {
                    kind: f.kind(),
                    detail: f.detail(),
                };
            }
        }
    }

    /// User-initiated check (button) or opt-in startup auto check. Network runs
    /// on the background runtime via `Egress` (never on the UI thread).
    pub fn start_update_check(&mut self) {
        use crate::update::UpdateUiState;
        if matches!(
            self.update_state,
            UpdateUiState::Checking
                | UpdateUiState::Downloading { .. }
                | UpdateUiState::Installing { .. }
        ) {
            return;
        }
        let Some(feed) = self.effective_update_feed() else {
            self.update_state = UpdateUiState::NotConfigured;
            return;
        };
        self.update_state = UpdateUiState::Checking;
        let egress = self.manager.snapshot();
        let tx = self.tx.clone();
        let ctx = self.ui_ctx.clone();
        let current = env!("CARGO_PKG_VERSION").to_string();
        let pubkey = self.update_pubkey_hex.clone();
        let job = async move {
            let res =
                crate::update::check_update_feed_with_key(&egress, &feed, &pubkey, &current).await;
            let _ = tx.send(BgMsg::UpdateChecked(res));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        };
        self.spawn_update_bg(job);
    }

    /// User-confirmed download of the verified manifest's installer.
    pub fn start_update_download(&mut self) {
        use crate::update::UpdateUiState;
        let UpdateUiState::Available { manifest } = self.update_state.clone() else {
            return;
        };
        let version = manifest.version.clone();
        self.update_state = UpdateUiState::Downloading {
            version: version.clone(),
        };
        let egress = self.manager.snapshot();
        let tx = self.tx.clone();
        let ctx = self.ui_ctx.clone();
        let dir = self.data_dir.join("updates");
        let job = async move {
            let res = crate::update::download_update_to(&egress, &manifest, &dir)
                .await
                .map(|p| (manifest.version.clone(), p));
            let _ = tx.send(BgMsg::UpdateDownloaded(res));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        };
        self.spawn_update_bg(job);
    }

    /// Launch the downloaded, SHA-256-verified installer (`/S` silent install).
    pub fn start_update_install(&mut self) {
        use crate::update::UpdateUiState;
        let UpdateUiState::Downloaded { version, path } = self.update_state.clone() else {
            return;
        };
        match crate::update::launch_installer(&path) {
            Ok(()) => {
                log::info!("update installer launched version={version}");
                self.update_state = UpdateUiState::Installing { version };
            }
            Err(f) => {
                log::warn!("update installer launch failed: {}", f.detail());
                self.update_state = UpdateUiState::Failed {
                    kind: f.kind(),
                    detail: f.detail(),
                };
            }
        }
    }

    /// Toggle "auto check on startup" (persisted in kv `update.auto_check`).
    pub fn set_update_auto_check(&mut self, on: bool) {
        use crate::update::UpdateUiState;
        self.update_auto_check = on;
        if let Some(store) = self.store.clone() {
            let v = if on { "1" } else { "0" };
            if let Some(h) = self.handle.clone() {
                let v = v.to_string();
                h.spawn_blocking(move || {
                    let _ = store.set(crate::update::KV_AUTO_CHECK, &v);
                });
            } else {
                let _ = store.set(crate::update::KV_AUTO_CHECK, v);
            }
        }
        if on
            && self.effective_update_feed().is_some()
            && matches!(
                self.update_state,
                UpdateUiState::Idle | UpdateUiState::NotConfigured
            )
        {
            self.start_update_check();
        } else if !on && matches!(self.update_state, UpdateUiState::NotConfigured) {
            // keep NotConfigured (feed still missing)
        }
    }

    /// Kick off a local diagnostics bundle export on a background thread
    /// (UI thread never does the zip/disk work). Result arrives as
    /// `BgMsg::DiagExported` and is drained in `poll_background`.
    pub fn start_diag_export(&mut self) {
        if self.diag_exporting {
            return;
        }
        self.diag_exporting = true;
        let data_dir = self.data_dir.clone();
        let out = crate::diag::default_export_path(&data_dir);
        let gpu: Option<String> = self.gpu_adapter_desc.clone();
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("kordwin-diag-export".into())
            .spawn(move || {
                let res = crate::diag::export_diagnostics(&data_dir, &out, gpu.as_deref())
                    .map_err(|e| e.to_string());
                let _ = tx.send(BgMsg::DiagExported(res));
            })
            .ok();
    }

    /// P6 Appearance tab: tonal theme tiers (DynamicDark / DynamicLight /
    /// HighContrast) + ReducedMotion overlay, language toggle, contrast
    /// numbers from ColorRoles, cover dynamic-color hint and live preview.
    fn appearance_page(&mut self, ui: &mut egui::Ui) {
        let reduced = self.theme.reduced_motion;
        // --- Language (P4-C i18n): instant switch, persisted, no restart/state loss ---
        surface_frame(ui.ctx()).show(ui, |ui| {
            let roles = roles_ctx(ui.ctx());
            ui.label(
                egui::RichText::new(t(Key::LanguageTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(6.0);
            let opts = [t(Key::LanguageZh), t(Key::LanguageEn)];
            let mut sel = if lang() == Lang::En { 1 } else { 0 };
            if button_group(
                ui,
                egui::Id::new("appearance_lang_group"),
                &opts,
                &mut sel,
                reduced,
            ) {
                let l = if sel == 0 { Lang::Zh } else { Lang::En };
                set_lang(l);
                self.persist_lang(l);
                ui.ctx().request_repaint();
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t(Key::LanguageHint))
                    .font(font_id(TypeRole::BodySmall, false))
                    .color(roles.on_surface_variant),
            );
        });

        ui.add_space(8.0);
        // --- Theme tier (three M3E dynamic/tonal tiers) + ReducedMotion overlay ---
        surface_frame(ui.ctx()).show(ui, |ui| {
            let roles = roles_ctx(ui.ctx());
            ui.label(
                egui::RichText::new(t(Key::AppearanceThemeTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(6.0);
            let opts = [
                t(Key::ThemeDynamicDark),
                t(Key::ThemeDynamicLight),
                t(Key::ThemeHighContrast),
            ];
            let mut sel = ThemeId::ALL
                .iter()
                .position(|id| *id == self.theme.id)
                .unwrap_or(0);
            if button_group(
                ui,
                egui::Id::new("appearance_theme_group"),
                &opts,
                &mut sel,
                reduced,
            ) {
                let id = ThemeId::ALL[sel.min(ThemeId::ALL.len() - 1)];
                let mut st = self.theme;
                st.id = id;
                self.set_theme_state(ui.ctx(), st);
            }
            ui.add_space(8.0);
            let rm_label = t(Key::ThemeReducedMotion);
            let rm_btn = expressive_button(
                ui,
                egui::Id::new("appearance_reduced_motion"),
                rm_label,
                Some(if reduced { Icon::Check } else { Icon::Sparkle }),
                ButtonKind::Tonal,
                reduced,
                true,
                reduced,
            );
            if Self::activated(ui, &rm_btn) {
                let mut st = self.theme;
                st.reduced_motion = !st.reduced_motion;
                self.set_theme_state(ui.ctx(), st);
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t(Key::ThemeReducedMotionHint))
                    .font(font_id(TypeRole::BodySmall, false))
                    .color(roles.on_surface_variant),
            );
        });

        ui.add_space(8.0);
        // --- Dynamic cover color hint + live tonal swatches ---
        surface_frame(ui.ctx()).show(ui, |ui| {
            let roles = roles_ctx(ui.ctx());
            ui.label(
                egui::RichText::new(t(Key::AppearanceDynamicColorHint))
                    .font(font_id(TypeRole::BodyMedium, true))
                    .color(roles.on_surface),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (c, r) in [
                    (roles.primary, 14.0),
                    (roles.secondary, 12.0),
                    (roles.tertiary, 12.0),
                    (roles.primary_container, 12.0),
                    (roles.surface_container_highest, 12.0),
                ] {
                    let (rect, _) = ui
                        .allocate_exact_size(egui::vec2(r * 2.0 + 6.0, 34.0), egui::Sense::hover());
                    let p = ui.painter();
                    let c_rect =
                        egui::Rect::from_center_size(rect.center(), egui::vec2(r * 2.0, r * 2.0));
                    kordwin_ui_kit::shape::paint_shape(
                        p,
                        c_rect,
                        kordwin_ui_kit::shape::ShapeKind::Capsule,
                        c,
                        egui::Stroke::NONE,
                        ui.ctx().pixels_per_point(),
                    );
                }
                let seed = kordwin_ui_kit::theme::current_seed(ui.ctx());
                ui.label(
                    egui::RichText::new(format!(
                        "#{:02X}{:02X}{:02X}",
                        seed.red, seed.green, seed.blue
                    ))
                    .font(font_id(TypeRole::LabelSmall, false))
                    .color(roles.on_surface_variant),
                );
            });
        });

        ui.add_space(8.0);
        // --- Contrast (色值计算) ---
        surface_frame(ui.ctx()).show(ui, |ui| {
            let roles = roles_ctx(ui.ctx());
            ui.label(
                egui::RichText::new(t(Key::AppearanceContrastTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(4.0);
            let pairs = kordwin_ui_kit::theme::contrast_pairs(&roles);
            for (name, ratio) in pairs {
                ui.label(
                    egui::RichText::new(format!("{name}  {ratio:.2}:1"))
                        .font(font_id(TypeRole::LabelSmall, false))
                        .color(roles.on_surface_variant),
                );
            }
        });

        ui.add_space(8.0);
        // --- Live preview (pure tonal stacking, M3E type & focus ring) ---
        surface_frame(ui.ctx()).show(ui, |ui| {
            let roles = roles_ctx(ui.ctx());
            ui.label(
                egui::RichText::new(t(Key::AppearancePreviewTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(roles.surface_container_low)
                .corner_radius(24)
                .inner_margin(18.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width().min(480.0));
                    ui.label(
                        egui::RichText::new(t(Key::PreviewHeadline))
                            .font(font_id(TypeRole::TitleMedium, true))
                            .color(roles.on_surface),
                    );
                    ui.label(
                        egui::RichText::new(t(Key::PreviewSecondary))
                            .font(font_id(TypeRole::BodyMedium, false))
                            .color(roles.on_surface_variant),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for c in [roles.primary, roles.success, roles.warning] {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                            let p = ui.painter();
                            p.circle_filled(rect.center(), 8.0, c);
                        }
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(120.0, 30.0), egui::Sense::hover());
                        let sample =
                            egui::Rect::from_center_size(rect.center(), egui::vec2(96.0, 26.0));
                        kordwin_ui_kit::shape::paint_focus_ring(
                            ui.painter(),
                            sample,
                            kordwin_ui_kit::shape::ShapeKind::Capsule,
                            roles.focus_ring,
                            ui.ctx().pixels_per_point(),
                        );
                    });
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
        ui.label(
            egui::RichText::new(self.status_line_text())
                .color(roles_ctx(ui.ctx()).on_surface_variant),
        );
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
                ui.label(egui::RichText::new(e).color(roles_ctx(ui.ctx()).warning));
            }
            if let Some(e) = self.error_for(FormField::Port) {
                ui.label(egui::RichText::new(e).color(roles_ctx(ui.ctx()).warning));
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
                            .color(roles_ctx(ui.ctx()).success)
                            .size(12.0),
                    );
                }
                if let Some(e) = self.error_for(FormField::Username) {
                    ui.label(egui::RichText::new(e).color(roles_ctx(ui.ctx()).warning));
                }
            }
        }

        if let Some(e) = self.error_for(FormField::General) {
            ui.label(egui::RichText::new(e).color(roles_ctx(ui.ctx()).warning));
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
        });
        // D23-3⑥: 状态行独立在按钮下方，不再和按钮挤在同一行像「第三个按钮」。
        if let Some(st) = &self.save_status {
            ui.add_space(4.0);
            let color = if st.starts_with(t(Key::SaveOk)) {
                roles_ctx(ui.ctx()).success
            } else {
                roles_ctx(ui.ctx()).warning
            };
            ui.label(egui::RichText::new(st).size(12.0).color(color));
        }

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
                            egui::RichText::new(t(Key::CopiedHint))
                                .color(roles_ctx(ui.ctx()).success),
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
                    }
                    // D23-3⑤: 按「原因」聚合去重（失败类型枚举），并把原因/建议本地化。
                    let mut seen: Vec<Option<kordwin_proxy::FailureKind>> = Vec::new();
                    for tgt in &rep.targets {
                        if !seen.contains(&tgt.failure) {
                            seen.push(tgt.failure);
                        }
                    }
                    for failure in seen {
                        ui.label(
                            egui::RichText::new(format!(
                                "  {}{}  {}{}",
                                t(Key::DiagReasonPrefix),
                                diag_reason_text(failure),
                                t(Key::DiagSuggestPrefix),
                                diag_suggest_text(failure)
                            ))
                            .size(12.0)
                            .color(roles_ctx(ui.ctx()).on_surface_variant),
                        );
                    }
                }
                None => {
                    ui.label(
                        egui::RichText::new(t(Key::DiagEmpty))
                            .color(roles_ctx(ui.ctx()).on_surface_variant),
                    );
                }
            }
        });

        ui.add_space(8.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t(Key::RulesTitle)).strong());
                ui.label(
                    egui::RichText::new(t(Key::RulesDefaultNote))
                        .color(roles_ctx(ui.ctx()).on_surface_variant),
                );
            });
            if self.form.has_direct_rule() {
                ui.label(
                    egui::RichText::new(t(Key::DirectRuleRisk))
                        .color(roles_ctx(ui.ctx()).warning)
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
                    ui.label(
                        egui::RichText::new(action).color(roles_ctx(ui.ctx()).on_surface_variant),
                    );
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
                .color(roles_ctx(ui.ctx()).on_surface_variant),
        );
    }

    // ---------------- P2-R2: page renderers (Explore / Search / Detail / Library) ----------------

    fn render_explore(&mut self, ui: &mut egui::Ui) {
        let roles = roles_ctx(ui.ctx());
        let reduced = self.theme.reduced_motion;
        ui.label(
            egui::RichText::new(t(Key::PageExploreTitle))
                .font(font_id(TypeRole::HeadlineMedium, true))
                .color(roles.on_surface),
        );
        ui.add_space(8.0);
        // M3E ButtonGroup filter (selection morphs shape/width and reflows neighbours).
        let opts = [
            t(Key::ExploreFilterAll),
            t(Key::ExploreFilterMoods),
            t(Key::ExploreFilterFeatured),
        ];
        let mut filter = self.explore_filter.min(2);
        if button_group(
            ui,
            egui::Id::new("explore_filter_group"),
            &opts,
            &mut filter,
            reduced,
        ) {
            self.explore_filter = filter;
            ui.ctx().request_repaint();
        }
        ui.add_space(8.0);
        if let Some(err) = self.explore.error.clone() {
            self.render_error_state(
                ui,
                t(Key::PageLoadFailed),
                t(Key::ExploreErrorBody),
                t(Key::ExploreErrorNext),
                Some(err),
                Some(RetryAction::Explore),
            );
            return;
        }
        let Some(page) = self.explore.page.clone() else {
            if self.explore.loading {
                loading_block(ui, t(Key::ExploreLoading));
            } else {
                StateBlock::empty(t(Key::ExploreEmptyTitle), t(Key::ExploreEmptyHint))
                    .show(ui, |_| {});
            }
            return;
        };
        if self.explore.from_cache {
            ui.label(
                egui::RichText::new(t(Key::CacheStale))
                    .font(font_id(TypeRole::LabelSmall, false))
                    .color(roles.on_surface_variant),
            );
        }
        // Moods/genres grid first (Grid shelf), then new/charts carousels.
        for sec in &page.sections {
            let is_grid = sec.shelf_kind == ytm_api::ShelfKind::Grid;
            if (self.explore_filter == 1 && !is_grid) || (self.explore_filter == 2 && is_grid) {
                continue;
            }
            ui.add_space(6.0);
            let title = if sec.title.is_empty() {
                t(Key::HomeShelfFallback)
            } else {
                &sec.title
            };
            ui.label(
                egui::RichText::new(title)
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(4.0);
            match sec.shelf_kind {
                ytm_api::ShelfKind::Grid => {
                    egui::ScrollArea::horizontal()
                        .id_salt(("explore_grid", &sec.title))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (i, item) in sec.items.iter().enumerate() {
                                    let id = egui::Id::new(("explore_grid_card", &sec.title, i));
                                    if self.media_card(
                                        ui,
                                        id,
                                        item,
                                        egui::vec2(150.0, 154.0),
                                        72.0,
                                        6,
                                        false,
                                        reduced,
                                    ) {
                                        self.open_item(item);
                                    }
                                }
                            });
                        });
                }
                _ => {
                    self.render_shelf(ui, &sec.title, &sec.items);
                }
            }
        }
    }

    fn render_shelf(&mut self, ui: &mut egui::Ui, title: &str, items: &[TrackItem]) {
        let roles = roles_ctx(ui.ctx());
        let reduced = self.theme.reduced_motion;
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(title)
                .font(font_id(TypeRole::TitleMedium, true))
                .color(roles.on_surface_variant),
        );
        ui.add_space(4.0);
        egui::ScrollArea::horizontal()
            .id_salt(("shelf", title))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, item) in items.iter().enumerate() {
                        let id = egui::Id::new(("shelf_card", title, i));
                        if self.media_card(
                            ui,
                            id,
                            item,
                            egui::vec2(176.0, 232.0),
                            120.0,
                            8,
                            true,
                            reduced,
                        ) {
                            self.open_item(item);
                        }
                    }
                });
            });
    }

    fn render_search(&mut self, ui: &mut egui::Ui) {
        let roles = roles_ctx(ui.ctx());
        let reduced = self.theme.reduced_motion;
        ui.label(
            egui::RichText::new(t(Key::SearchPlaceholder))
                .font(font_id(TypeRole::HeadlineMedium, true))
                .color(roles.on_surface),
        );
        ui.add_space(10.0);
        let resp = egui::Frame::new()
            .fill(roles.surface_container_high)
            .corner_radius(24)
            .inner_margin(egui::Margin::symmetric(16, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (ir, _) =
                        ui.allocate_exact_size(egui::vec2(18.0, 20.0), egui::Sense::hover());
                    kordwin_ui_kit::components::paint_icon(
                        ui.painter(),
                        ir,
                        Icon::Search,
                        roles.on_surface_variant,
                        2.0,
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search.input)
                            .id(egui::Id::new("kordwin_search_page_input"))
                            .frame(false)
                            .hint_text(t(Key::SearchPlaceholder))
                            .font(font_id(TypeRole::BodyLarge, false))
                            .desired_width(ui.available_width() - 8.0),
                    )
                })
            })
            .inner
            .inner;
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
        ui.add_space(8.0);

        // Search history (recent 10), clickable + clear.
        if !self.search.history.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(t(Key::SearchHistory))
                        .font(font_id(TypeRole::LabelMedium, false))
                        .color(roles.on_surface_variant),
                );
                for q in self.search.history.clone() {
                    let b = expressive_button(
                        ui,
                        egui::Id::new(("search_history", &q)),
                        &q,
                        None,
                        ButtonKind::Tonal,
                        false,
                        true,
                        reduced,
                    );
                    if Self::activated(ui, &b) {
                        self.search.input = q.clone();
                        self.search.debounce_at = Some(Instant::now());
                    }
                }
                let clear = expressive_button(
                    ui,
                    egui::Id::new("search_clear_history"),
                    t(Key::SearchClearHistory),
                    None,
                    ButtonKind::Text,
                    false,
                    true,
                    reduced,
                );
                if Self::activated(ui, &clear) {
                    if let Some(s) = &self.store {
                        let _ = s.clear_search_history();
                    }
                    self.search.history.clear();
                }
            });
            ui.add_space(6.0);
        }

        if self.search.loading {
            loading_block(ui, t(Key::SearchLoading));
            return;
        }
        if let Some(err) = self.search.error.clone() {
            self.render_error_state(
                ui,
                t(Key::SearchErrorTitle),
                t(Key::SearchErrorBody),
                t(Key::SearchErrorNext),
                Some(err),
                Some(RetryAction::Search),
            );
            return;
        }
        let Some(res) = self.search.results.clone() else {
            StateBlock::empty(t(Key::SearchHint), "").show(ui, |_| {});
            return;
        };
        if res.total() == 0 && res.top_result.is_none() {
            StateBlock::empty(t(Key::SearchNoResults), t(Key::SearchNoResultsHint))
                .show(ui, |_| {});
            return;
        }
        if let Some(top) = &res.top_result {
            ui.label(
                egui::RichText::new(&top.title)
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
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
        let roles = roles_ctx(ui.ctx());
        let reduced = self.theme.reduced_motion;
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(title)
                .font(font_id(TypeRole::TitleLarge, true))
                .color(roles.on_surface),
        );
        ui.add_space(4.0);
        let shown = items.len().min(4);
        for (i, item) in items[..shown].iter().enumerate() {
            let mut open = false;
            let row_w = ui.available_width().min(760.0);
            let id = egui::Id::new(("search_result", title, i));
            let resp = card(ui, id, egui::vec2(row_w, 76.0), false, reduced, |ui| {
                ui.horizontal_centered(|ui| {
                    self.cover_ui(
                        ui,
                        item.thumbnails.first().map(|x| x.url.as_str()),
                        ThumbSize::W60,
                        40.0,
                    );
                    let display = truncate_chars(&item.title, 28);
                    let tb = Self::card_title_button(
                        ui,
                        id.with("title"),
                        &item.title,
                        &display,
                        (ui.available_width() - 220.0).max(120.0),
                        reduced,
                    );
                    if Self::activated(ui, &tb) {
                        open = true;
                    }
                    let sub = truncate_chars(&item.subtitle_text(), 28);
                    if !sub.is_empty() {
                        ui.label(
                            egui::RichText::new(sub)
                                .font(font_id(TypeRole::LabelSmall, false))
                                .color(roles.on_surface_variant),
                        );
                    }
                });
            });
            if open || resp.clicked() {
                self.open_item(item);
            }
        }
        if items.len() > shown {
            ui.label(
                egui::RichText::new(format!("{} ({})", t(Key::ViewAll), items.len()))
                    .font(font_id(TypeRole::LabelSmall, false))
                    .color(roles.on_surface_variant),
            );
        }
    }

    fn render_detail(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = self.detail.error.clone() {
            self.render_error_state(
                ui,
                t(Key::PageLoadFailed),
                t(Key::DetailErrorBody),
                t(Key::DetailErrorNext),
                Some(err),
                Some(RetryAction::Detail),
            );
            return;
        }
        let Some(data) = self.detail.data.clone() else {
            if self.detail.loading {
                loading_block(ui, t(Key::DetailLoading));
            } else {
                StateBlock::empty(t(Key::DetailEmptyTitle), t(Key::DetailEmptyHint))
                    .show(ui, |_| {});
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
                            egui::RichText::new(&a.subtitle)
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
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
                            egui::RichText::new(&p.subtitle)
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        );
                        ui.label(fmt_n(t(Key::TrackCountFmt), &[&p.track_count.to_string()]));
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
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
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
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        );
                        if let Some(d) = t.duration_secs {
                            ui.label(
                                egui::RichText::new(format!("{}:{:02}", d / 60, d % 60))
                                    .size(11.0)
                                    .color(roles_ctx(ui.ctx()).on_surface_variant),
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
                            .color(roles_ctx(ui.ctx()).on_surface_variant),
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
                    .fill(roles_ctx(ui.ctx()).surface_container)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(t(Key::SessionExpiredBar))
                                    .color(roles_ctx(ui.ctx()).on_surface_variant),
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
                    loading_block(ui, t(Key::LibraryLoading));
                    return;
                }
                let cached = self.library.clone();
                match cached {
                    Some(page) => {
                        self.render_library_page(ui, &page);
                    }
                    None => {
                        if let Some(err) = self.library_error.clone() {
                            self.render_error_state(
                                ui,
                                t(Key::LibraryLoadingErr),
                                t(Key::LibraryErrorBody),
                                t(Key::LibraryErrorNext),
                                Some(err),
                                Some(RetryAction::Library),
                            );
                        } else {
                            StateBlock::empty(t(Key::LibraryEmpty), t(Key::LibraryEmptyHint))
                                .show(ui, |_| {});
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
                StateBlock::empty(t(Key::HomeEmptyCache), t(Key::LibraryEmptyHint))
                    .show(ui, |_| {});
            }
        }
    }

    fn render_library_page(&mut self, ui: &mut egui::Ui, page: &LibraryPage) {
        if page.playlists.is_empty() && page.liked_songs.is_empty() {
            StateBlock::empty(t(Key::LibraryEmpty), t(Key::LibraryEmptyHint)).show(ui, |_| {});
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

    /// Floating M3E playback toolbar: capsule floating above the tonal content
    /// plane with cover, Emphasized title, transport controls, Wavy progress,
    /// and queue entry. Pure tonal layering (no glass / heavy shadow).
    fn render_playback_bar(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let reduced = self.theme.reduced_motion;
        let core = self.player.core().clone();
        let state = core.state;
        let current = core.queue.current().cloned();
        let has_queue = !core.queue.is_empty();
        let dur = current
            .as_ref()
            .and_then(|t| t.duration_secs.map(f64::from));
        let (pos, dur) = self.player.backend_position_dur(dur);
        let frac = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let h = 76.0;
        let wide_nav = !self.state.sidebar_collapsed && screen.width() >= 720.0;
        let left = if wide_nav { 118.0 } else { 4.0 };
        let rect = egui::Rect::from_min_max(
            egui::pos2(screen.min.x + left, screen.max.y - h - 2.0),
            egui::pos2(screen.max.x, screen.max.y - 2.0),
        );
        egui::Area::new(egui::Id::new("kordwin_playback_toolbar"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                ui.set_clip_rect(screen);
                floating_toolbar_in(ui, rect, egui::Id::new("kordwin_ftb"), reduced, |ui| {
                    let roles = roles_ctx(ui.ctx());
                    let inner_w = rect.width() - 44.0;
                    let compact = inner_w < 560.0;
                    ui.horizontal_centered(|ui| {
                        match &current {
                            Some(track) => {
                                self.cover_ui(ui, track.thumb_url.as_deref(), ThumbSize::W60, 40.0)
                            }
                            None => placeholder_box(ui, 40.0),
                        }
                        ui.add_space(2.0);
                        // D23-3③: 空态（无队列）时 上一首 / 播放 / 下一首 置灰。
                        let prev_id = egui::Id::new("ftb_prev");
                        let prev = if has_queue {
                            icon_button(ui, prev_id, Icon::Prev, false, true, reduced, 40.0)
                        } else {
                            ui.add_enabled_ui(false, |ui| {
                                icon_button(ui, prev_id, Icon::Prev, false, false, reduced, 40.0)
                            })
                            .inner
                        };
                        Self::nav_labeled(ui, &prev, t(Key::PlayerPrev), has_queue);
                        if has_queue && Self::activated(ui, &prev) {
                            let _ = self.player.handle_op(QueueOp::Prev);
                        }
                        let playing = state == QueueState::Playing;
                        let (pp_glyph, pp_icon) = if playing {
                            ("⏸", Icon::Pause)
                        } else {
                            ("▶", Icon::Play)
                        };
                        let pp_id = egui::Id::new("ftb_play_pause");
                        let pp = if has_queue {
                            icon_button(ui, pp_id, pp_icon, false, true, reduced, 44.0)
                        } else {
                            ui.add_enabled_ui(false, |ui| {
                                icon_button(ui, pp_id, pp_icon, false, false, reduced, 44.0)
                            })
                            .inner
                        };
                        Self::nav_labeled(ui, &pp, pp_glyph, has_queue);
                        if has_queue && Self::activated(ui, &pp) {
                            let _ = self.player.handle_op(QueueOp::PlayPause);
                        }
                        let next_id = egui::Id::new("ftb_next");
                        let next = if has_queue {
                            icon_button(ui, next_id, Icon::Next, false, true, reduced, 40.0)
                        } else {
                            ui.add_enabled_ui(false, |ui| {
                                icon_button(ui, next_id, Icon::Next, false, false, reduced, 40.0)
                            })
                            .inner
                        };
                        Self::nav_labeled(ui, &next, t(Key::PlayerNext), has_queue);
                        if has_queue && Self::activated(ui, &next) {
                            let _ = self.player.handle_op(QueueOp::Next);
                        }
                        if !compact {
                            let content_w = (ui.available_width() - 58.0).max(120.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(content_w, 52.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| match &current {
                                    Some(track) => {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "{} — {}",
                                                    track.title, track.artists
                                                ))
                                                .font(font_id(TypeRole::TitleSmall, true))
                                                .color(roles.on_surface),
                                            )
                                            .truncate(),
                                        );
                                        ui.horizontal(|ui| {
                                            let wave_w = (content_w - 74.0).max(72.0);
                                            let seek = wavy_progress(
                                                ui,
                                                egui::Id::new("kordwin_ftb_wavy"),
                                                frac,
                                                playing,
                                                reduced,
                                                wave_w,
                                                Some(dur),
                                            );
                                            if let Some(v) = seek {
                                                if dur > 0.0 {
                                                    let _ = self
                                                        .player
                                                        .handle_op(QueueOp::Seek(v as f64 * dur));
                                                }
                                            }
                                            if dur > 0.0 {
                                                let roles = roles_ctx(ui.ctx());
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{} / {}",
                                                        fmt_secs(pos),
                                                        fmt_secs(dur)
                                                    ))
                                                    .font(font_id(TypeRole::LabelSmall, false))
                                                    .color(roles.on_surface_variant),
                                                );
                                            }
                                        });
                                    }
                                    None => {
                                        // D23-3②: 正式空态文案（P3-C 三态已交付；不再出现「播放条占位」）。
                                        ui.label(
                                            egui::RichText::new(t(Key::PlaybackEmptyTitle))
                                                .font(font_id(TypeRole::TitleSmall, true))
                                                .color(roles.on_surface),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(t(Key::PlaybackEmptyHint))
                                                    .font(font_id(TypeRole::LabelSmall, false))
                                                    .color(roles.on_surface_variant),
                                            )
                                            .truncate(),
                                        );
                                    }
                                },
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let qid = egui::Id::new("ftb_queue");
                            let q = icon_button(
                                ui,
                                qid,
                                Icon::Queue,
                                self.queue_open,
                                true,
                                reduced,
                                40.0,
                            );
                            Self::nav_labeled(ui, &q, t(Key::PlayerQueue), true);
                            if Self::activated(ui, &q) {
                                self.queue_open = !self.queue_open;
                            }
                        });
                    });
                });
            });
    }

    /// Tonal card: pure surface-container elevation (no shadow, no border).
    fn themed_card<R>(
        &mut self,
        ui: &mut egui::Ui,
        width: Option<f32>,
        add: impl FnOnce(&mut Self, &mut egui::Ui) -> R,
    ) -> R {
        let roles = roles_ctx(ui.ctx());
        let frame = egui::Frame::new()
            .fill(roles.surface_container_low)
            .stroke(egui::Stroke::NONE)
            .corner_radius(26)
            .inner_margin(18.0);
        let res = frame.show(ui, |ui| {
            if let Some(w) = width {
                ui.set_width(w);
            }
            add(self, ui)
        });
        res.inner
    }

    /// Right-side queue drawer (list + jump).
    fn render_queue_drawer(&mut self, ctx: &egui::Context) {
        // M3E Spatial Spring drives drawer width; ReducesMotion snaps to end state.
        let tq = kordwin_ui_kit::motion::spring_value(
            ctx,
            egui::Id::new("kordwin_queue_drawer"),
            if self.queue_open { 1.0 } else { 0.0 },
            kordwin_ui_kit::motion::MotionScheme::EXPRESSIVE.spatial,
            self.theme.reduced_motion,
        )
        .clamp(0.0, 1.0);
        if tq <= 0.02 {
            return;
        }
        let roles = roles_ctx(ctx);
        egui::SidePanel::right("queue_drawer")
            .exact_width((260.0 * tq).max(1.0))
            .frame(
                egui::Frame::new()
                    .fill(roles.surface_container_low)
                    .inner_margin(egui::Margin::symmetric(14, 16)),
            )
            .show(ctx, |ui| {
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

    /// Immersive now-playing page (P4-B; M3E visual migration lands in R2/R3):
    /// 544 cover (cover LRU) + tonal background + lyrics card (text scroll, hidden when unavailable) +
    /// queue + controls; three states: loading / playing / failure.
    /// Title / progress / transport buttons block of the immersive player.
    fn now_playing_info_ui(&mut self, ui: &mut egui::Ui, current: Option<&TrackRef>) {
        if let Some(track) = current {
            ui.label(
                egui::RichText::new(&track.title)
                    .size(24.0)
                    .strong()
                    .color(roles_ctx(ui.ctx()).on_surface),
            );
            ui.label(
                egui::RichText::new(&track.artists)
                    .size(14.0)
                    .color(roles_ctx(ui.ctx()).on_surface_variant),
            );
        }
        ui.add_space(10.0);
        let dur = current.and_then(|t| t.duration_secs.map(f64::from));
        let (p, d) = self.player.backend_position_dur(dur);
        ui.add(
            egui::ProgressBar::new(if d > 0.0 {
                ((p / d).clamp(0.0, 1.0)) as f32
            } else {
                0.0
            })
            .text(format!("{} / {}", fmt_secs(p), fmt_secs(d))),
        );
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
            let st = self.player.state();
            let st_label = match st {
                QueueState::Paused => t(Key::PlaybackStatePaused),
                QueueState::Playing => t(Key::PlaybackStatePlaying),
                _ => "",
            };
            ui.label(
                egui::RichText::new(st_label)
                    .size(12.0)
                    .color(roles_ctx(ui.ctx()).on_surface),
            );
        });
    }

    fn render_now_playing(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button(t(Key::NowPlayingBack)).clicked() && !self.state.back() {
                self.state.navigate(Route::Home);
            }
            ui.heading(t(Key::PageNowPlayingTitle));
        });
        ui.add_space(10.0);
        let core = self.player.core().clone();
        let state = core.state;
        let current = core.queue.current().cloned();

        match state {
            QueueState::Idle | QueueState::Stopped => {
                self.themed_card(ui, None, |_, ui| {
                    StateBlock::empty(t(Key::PlaybackEmptyTitle), t(Key::NowPlayingEmptyHint))
                        .body(ui, |_| {});
                });
            }
            QueueState::Loading | QueueState::Buffering => {
                self.themed_card(ui, None, |this, ui| {
                    kordwin_ui_kit::widgets::loading_body(ui, t(Key::PlaybackLoading));
                    if let Some(track) = &current {
                        ui.add_space(8.0);
                        this.cover_ui(ui, track.thumb_url.as_deref(), ThumbSize::W544, 300.0);
                        ui.heading(&track.title);
                        ui.label(
                            egui::RichText::new(&track.artists)
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        );
                    }
                });
            }
            QueueState::Error => {
                let detail_err = core.last_error().map(|s| s.to_string());
                self.themed_card(ui, None, |this, ui| {
                    let block = StateBlock {
                        title: t(Key::PlaybackFailedTitle),
                        body: t(Key::PlaybackFailedHint),
                        hint: None,
                        tone: Tone::Warning,
                        detail: detail_err.as_deref(),
                    };
                    let (mut retry, mut open_settings) = (false, false);
                    block.body(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button(t(Key::PlaybackRetry)).clicked() {
                                retry = true;
                            }
                            if ui.button(t(Key::PlaybackOpenNetSettings)).clicked() {
                                open_settings = true;
                            }
                        });
                    });
                    if retry {
                        let _ = this.player.core_mut().retry();
                        this.push_backend_started();
                    }
                    if open_settings {
                        this.state.navigate(Route::Settings(SettingsTab::Network));
                    }
                });
            }
            QueueState::Playing | QueueState::Paused => {
                // P4-D: vertical scroll + adaptive cover so short/narrow logical
                // viewports (e.g. 1920×1080 @ 200% → 960×540pt) keep transport
                // controls reachable without overflowing.
                egui::ScrollArea::vertical()
                    .id_salt("now_playing_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let narrow = ui.available_width() < 760.0;
                        let avail_h = ui.available_height();
                        let cover = if avail_h < 420.0 {
                            160.0
                        } else if avail_h < 560.0 {
                            220.0
                        } else {
                            300.0
                        };
                        self.themed_card(ui, None, |this, ui| {
                            let draw_cover = |this: &mut Self, ui: &mut egui::Ui| {
                                if let Some(track) = &current {
                                    // 544 cover through the cover LRU.
                                    this.cover_ui(
                                        ui,
                                        track.thumb_url.as_deref(),
                                        ThumbSize::W544,
                                        cover,
                                    );
                                }
                            };
                            if narrow {
                                // Keep the cover a square (placeholder frames would
                                // otherwise stretch to the card width in a vertical UI).
                                ui.allocate_ui_with_layout(
                                    egui::vec2(cover, cover),
                                    egui::Layout::left_to_right(egui::Align::Min),
                                    |ui| {
                                        draw_cover(this, ui);
                                    },
                                );
                                ui.add_space(8.0);
                                this.now_playing_info_ui(ui, current.as_ref());
                            } else {
                                ui.horizontal_top(|ui| {
                                    draw_cover(this, ui);
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        this.now_playing_info_ui(ui, current.as_ref());
                                    });
                                });
                            }
                            // Lyrics card: pure-text scroll; hidden entirely when unavailable
                            // (no dead buttons / placeholder entries).
                            let show_lyrics = this.lyrics_loading || this.lyrics.is_some();
                            if show_lyrics {
                                this.themed_card(ui, None, |this2, ui| {
                                    ui.label(
                                        egui::RichText::new(t(Key::LyricsTitle))
                                            .strong()
                                            .size(14.0),
                                    );
                                    ui.add_space(4.0);
                                    if this2.lyrics_loading {
                                        ui.label(
                                            egui::RichText::new(t(Key::LyricsLoading))
                                                .size(12.0)
                                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                                        );
                                    } else if let Some(text) = this2.lyrics.clone() {
                                        egui::ScrollArea::vertical()
                                            .id_salt("now_playing_lyrics")
                                            .max_height(180.0)
                                            .show(ui, |ui| {
                                                ui.label(egui::RichText::new(text).size(13.0));
                                            });
                                    }
                                });
                                ui.add_space(8.0);
                            }
                            // Queue merged into the immersive page.
                            this.themed_card(ui, None, |this2, ui| {
                                this2.now_playing_queue_ui(ui);
                            });
                        });
                    });
            }
        }
    }

    /// Queue list used by the immersive page (current track marked with ▶).
    fn now_playing_queue_ui(&mut self, ui: &mut egui::Ui) {
        let (items, cur) = {
            let core = self.player.core();
            (core.queue.items.clone(), core.queue.pos)
        };
        ui.label(
            egui::RichText::new(t(Key::QueueDrawerTitle))
                .strong()
                .size(14.0),
        );
        ui.add_space(4.0);
        if items.is_empty() {
            ui.label(
                egui::RichText::new(t(Key::NowPlayingQueueEmpty))
                    .size(12.0)
                    .color(roles_ctx(ui.ctx()).on_surface_variant),
            );
            return;
        }
        let mut jump: Option<usize> = None;
        egui::ScrollArea::vertical()
            .id_salt("np_queue_list")
            .max_height(280.0)
            .show(ui, |ui| {
                for (i, it) in items.iter().enumerate() {
                    let selected = Some(i) == cur;
                    let marker = if selected { "▶ " } else { "" };
                    let label = format!("{marker}{} · {}", it.title, it.artists);
                    if ui.selectable_label(selected, label).clicked() {
                        jump = Some(i);
                    }
                }
            });
        if let Some(i) = jump {
            let _ = self.player.handle_op(QueueOp::Play { index: Some(i) });
        }
    }

    /// Push the current track to the backend (retry path).
    fn push_backend_started(&mut self) {
        if let Some(track) = self.player.core().queue.current().cloned() {
            self.player.backend_load_and_play(&track);
        }
    }

    /// Unified error state: what happened + next step + collapsible diagnostics.
    fn render_error_state(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        body: &str,
        next: &str,
        detail: Option<String>,
        retry: Option<RetryAction>,
    ) {
        let reduced = self.theme.reduced_motion;
        let retry_clicked =
            StateBlock::error(title, body, next, detail.as_deref()).show(ui, |ui| {
                if retry.is_none() {
                    return false;
                }
                let resp = expressive_button(
                    ui,
                    egui::Id::new(("state_retry", title)),
                    t(Key::HomeRetry),
                    Some(Icon::Repeat),
                    ButtonKind::Tonal,
                    false,
                    true,
                    reduced,
                );
                Self::activated(ui, &resp)
            });
        if retry_clicked {
            match retry {
                Some(RetryAction::Explore) => self.start_explore_load(),
                Some(RetryAction::Search) => {
                    let q = self.search.active_query.trim().to_string();
                    if !q.is_empty() {
                        self.start_search_load(q);
                    }
                }
                Some(RetryAction::Detail) => {
                    if let (Some(k), id) = (self.detail.kind, self.detail.id.clone()) {
                        self.start_detail_load(k, id);
                    }
                }
                Some(RetryAction::Library) => self.start_library_load(),
                None => {}
            }
        }
    }
}

fn placeholder_box(ui: &mut egui::Ui, dim: f32) {
    egui::Frame::new()
        .fill(roles_ctx(ui.ctx()).surface_container)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(dim, dim),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.add(egui::Label::new(
                        egui::RichText::new(t(Key::ImagePlaceholder))
                            .size(11.0)
                            .color(roles_ctx(ui.ctx()).on_surface_variant),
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

/// Multi-line demo lyrics (longer than the Lyrics card, to prove scroll).
fn demo_lyrics() -> String {
    let mut out = Vec::new();
    for i in 1..=28 {
        out.push(format!(
            "第 {i} 行 · 玻璃之后是夜航的星光，旋律沿着海面慢慢亮起来"
        ));
    }
    out.join("\n")
}

/// Procedural 512×512 demo cover (deep violet → teal → amber waves). Offline.
fn demo_cover_image(size: u32) -> Result<image::RgbaImage, ()> {
    let mut buf = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 / size as f32;
            let fy = y as f32 / size as f32;
            let w1 = 0.5 + 0.5 * ((fx * 3.4 + fy * 2.1) * std::f32::consts::PI).sin();
            let w2 = 0.5 + 0.5 * ((fy * 4.2 - fx * 1.7) * std::f32::consts::PI).cos();
            let w3 = 0.5 + 0.5 * (((fx + fy) * 2.6) * std::f32::consts::PI).sin();
            let r = (26.0 + 120.0 * w1 * (0.35 + 0.65 * fy) + 62.0 * w3) as u8;
            let g = (30.0 + 95.0 * w2 * (0.4 + 0.6 * fx) + 40.0 * w1) as u8;
            let b = (62.0 + 150.0 * w3 * (0.3 + 0.7 * (1.0 - fy)) + 30.0 * w2) as u8;
            buf.extend_from_slice(&[r, g, b, 255]);
        }
    }
    image::RgbaImage::from_raw(size, size, buf).ok_or(())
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
