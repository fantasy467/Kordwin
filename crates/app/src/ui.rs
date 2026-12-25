use crate::boot::{Boot, WELCOME_DONE_KEY};
use crate::form::{FieldError, FormField, ManualKind, NetworkForm};
use crate::player::RealBridgeBackend;
use crate::shell::{DetailKind, Route, SettingsTab, ShellState};
use eframe::egui;
use kordwin_core::cred::CredStore;
use kordwin_core::events::EventBus;
use kordwin_core::state::{NetworkState, NetworkStatus, StatusReason};
use kordwin_engine::queue::{QueueOp, QueueState, RepeatMode, TrackRef};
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
    button_group, card, expressive_button, floating_toolbar_in, icon_button, loading_indicator,
    m3e_slider, split_button, text_field, wavy_progress, ButtonKind, Icon, NavItem,
    SplitButtonAction,
};
use kordwin_ui_kit::i18n::Lang;
use kordwin_ui_kit::i18n::{lang, set_lang, state_tip, status_label, t, Key};
use kordwin_ui_kit::theme::{roles_ctx, ThemeId, ThemeState};
use kordwin_ui_kit::typography::{font_id, TypeRole};
use kordwin_ui_kit::widgets::{loading_block, status_capsule, surface_frame, StateBlock, Tone};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ytm_api::{ClientConfig, HomePage, TrackItem, YtmClient};

use kordwin_ytm_auth::SessionState;
use ytm_api::image_cache::{DecodedImage, ThumbSize};
use ytm_api::{AlbumDetail, ArtistDetail, LibraryPage, PlaylistDetail, SearchResults, TrackDetail};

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
    /// Real single-track metadata (P7-F1; no more deferred placeholder error).
    Track(TrackDetail),
}

/// One opened explore category view (moods list, mood playlists, charts, …).
#[derive(Clone, Default)]
pub struct ExploreCategoryView {
    pub title: String,
    pub browse_id: String,
    pub params: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub page: Option<HomePage>,
}

/// Explore page state (P2-D; P7-F1c: category drill-down).
#[derive(Default)]
pub struct ExploreState {
    pub page: Option<HomePage>,
    pub fetched_at: Option<i64>,
    pub loading: bool,
    pub error: Option<String>,
    pub from_cache: bool,
    pub category: Option<ExploreCategoryView>,
    pub category_stack: Vec<ExploreCategoryView>,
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

/// P7-F1f: original queue/volume/mute snapshot restored when self-test ends.
struct SelfTestQueueSnapshot {
    seeded: bool,
    items: Vec<TrackRef>,
    pos: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
    volume: f32,
    muted: bool,
    last_volume: f32,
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
    ExploreCategoryDone {
        browse_id: String,
        params: Option<String>,
        result: Result<HomePage, String>,
    },
    SearchDone {
        query: String,
        result: Result<Box<SearchResults>, String>,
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
    /// Real login window child process exited; UI re-reads the cookie store.
    LoginWindowClosed(Result<(), String>),
    /// P7-F1f cover probes finished in the background.
    SelfTestCovers {
        run_id: u64,
        summary: crate::self_test::CoverCheckSummary,
    },
    /// P7-F1f finalize thread wrote the report + diagnostics zip.
    SelfTestFinished {
        run_id: u64,
        fin: Box<crate::self_test::SelfTestFinal>,
    },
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
    /// Locally remembered favourites (current session; structural track ids only).
    pub favorite_ids: std::collections::HashSet<String>,
    /// Muted flag + last non-zero volume for the now-playing volume control.
    pub muted: bool,
    pub last_volume: f32,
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
    /// P7-F1e: short negative cooldown after a cover load fails, so retrying
    /// placeholder frames do not hammer Egress/logs every frame.
    cover_fail_until: std::collections::HashMap<String, Instant>,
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
    /// P7-F1d: full path of the last successful diagnostics zip for copy/open.
    pub diag_export_path: Option<PathBuf>,
    pub diag_path_copied: bool,
    pub diag_open_error: Option<String>,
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
    /// Whether a real login-window child process is currently open.
    login_window_open: bool,
    // ---------------- P7-F1f: one-click self-test ----------------
    pub self_test: Option<crate::self_test::SelfTestMachine>,
    self_test_started: Option<Instant>,
    pub self_test_finalizing: bool,
    pub self_test_result: Option<crate::self_test::SelfTestFinal>,
    pub self_test_cover_result: Option<crate::self_test::CoverCheckSummary>,
    self_test_cover_waiting_library: bool,
    self_test_action_error: Option<String>,
    self_test_orig_queue: Option<SelfTestQueueSnapshot>,
    pub self_test_report_copied: bool,
    pub self_test_open_error: Option<String>,
    self_test_pending_start: bool,
    self_test_run_id: u64,
}

/// Retry target for unified error state blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RetryAction {
    Explore,
    ExploreCategory,
    Search,
    Detail,
    Library,
}

/// App-side login card copy (P7-F1: real WebView login replaces fixture).
/// Kept in app because ui-kit is frozen for P7-F1; both languages covered.
fn real_login_body() -> String {
    match lang() {
        Lang::En => "Sign in to sync your playlists and liked songs. Click “Sign in” to open the real Google sign-in window (persistent WebView profile; traffic goes through the local relay).".to_string(),
        Lang::Zh => "登录后可同步你的歌单与喜欢的歌曲。点击「登录」打开真实 Google 登录窗口（WebView2 持久会话，流量经本地中继）。".to_string(),
    }
}

/// Track detail page hint (P7-F1: metadata-only real track page, no deferred error).
fn track_detail_hint() -> &'static str {
    match lang() {
        Lang::En => "Showing the available metadata for this track; play it through the hidden playback bridge.",
        Lang::Zh => "当前展示该曲目的可用元数据；点击播放由隐藏播放桥开始播放。",
    }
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

/// Shared M3E button helper: stable id from a key string, current theme
/// reduced-motion flag, and press/hover/focus semantics handled by ui-kit.
fn m3e_btn(
    ui: &mut egui::Ui,
    key: &str,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let reduced = kordwin_ui_kit::theme::theme_state(ui.ctx()).reduced_motion;
    expressive_button(
        ui,
        egui::Id::new(("m3e-btn", key)),
        label,
        icon,
        kind,
        selected,
        enabled,
        reduced,
    )
}

/// M3E toggle expressed as a tonal expressive button with selected state.
fn m3e_toggle(ui: &mut egui::Ui, key: &str, label: &str, on: &mut bool, enabled: bool) -> bool {
    let resp = m3e_btn(
        ui,
        key,
        label,
        Some(if *on { Icon::Check } else { Icon::Sparkle }),
        if *on {
            ButtonKind::Tonal
        } else {
            ButtonKind::Outlined
        },
        *on,
        enabled,
    );
    let mut changed = false;
    if enabled
        && (resp.clicked() || kordwin_ui_kit::components::common::keyboard_activate(ui, &resp))
    {
        *on = !*on;
        changed = true;
    }
    changed
}

/// M3E text field helper with a stable id.
fn m3e_field(
    ui: &mut egui::Ui,
    key: &str,
    value: &mut String,
    hint: &str,
    width: f32,
    password: bool,
) -> egui::Response {
    text_field(
        ui,
        egui::Id::new(("m3e-field", key)),
        value,
        hint,
        width,
        password,
        1,
    )
}

impl KordwinUi {
    /// App entry: constructs UI state and starts the home load in the background.
    pub fn new(boot: Boot, process_start: Instant) -> Self {
        let mut ui = Self::new_inner(boot, process_start);
        ui.start_home_load();
        // P7-F1d: after session restore, refresh missing/stale library cache in
        // the background (v1 cache ignored by key; zero-cover cache treated as old).
        if ui.session.is_authenticated() {
            let stale = ui
                .library
                .as_ref()
                .map(crate::boot::library_cache_needs_refresh)
                .unwrap_or(true);
            if stale {
                log::info!("library cache missing_or_stale=true -> background refresh at startup");
                ui.start_library_load();
            }
        }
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
        let data_dir_for_backend = boot.data_dir.clone();
        let manager_for_backend = manager.clone();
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
            // P7-F1: production playback is ONLY the real hidden WebView2
            // bridge child (spawned lazily on first command via the local
            // relay). No mock / fixture / silent fallback exists here.
            player: PlayerController::new(
                Box::new(RealBridgeBackend::new(
                    manager_for_backend,
                    &data_dir_for_backend,
                )),
                EventBus::new(),
            ),
            queue_open: false,
            favorite_ids: std::collections::HashSet::new(),
            muted: false,
            last_volume: 0.8,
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
            cover_fail_until: std::collections::HashMap::new(),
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
            diag_export_path: None,
            diag_path_copied: false,
            diag_open_error: None,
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
            login_window_open: false,
            self_test: None,
            self_test_started: None,
            self_test_finalizing: false,
            self_test_result: None,
            self_test_cover_result: None,
            self_test_cover_waiting_library: false,
            self_test_action_error: None,
            self_test_orig_queue: None,
            self_test_report_copied: false,
            self_test_open_error: None,
            self_test_pending_start: false,
            self_test_run_id: 0,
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
    pub fn restore_persisted_queue(&mut self, raw: &str) {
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
        // P7-F1f: self-test swaps in a temporary test queue and restores the
        // original afterwards; never persist the temporary queue.
        if self.self_test.is_some() || self.self_test_finalizing || self.self_test_pending_start {
            return;
        }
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
        let mut client = self.make_client_with_session();
        let store = self.store.clone();
        let tx = self.tx.clone();
        handle.spawn(async move {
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
            // P7-F1b: `FEmusic_*` are explore/mood categories, not playlist
            // details. Map mood/genre categories to the Explore mood filter.
            if id.starts_with("FEmusic_")
                || (item
                    .page_type
                    .as_deref()
                    .map(|p| p.contains("MOOD"))
                    .unwrap_or(false)
                    && item.params.is_some())
            {
                log::info!(
                    "open_item explore_category title_len={} id={} params={} page_type={}",
                    item.title.chars().count(),
                    id,
                    item.params.is_some(),
                    item.page_type.as_deref().unwrap_or("")
                );
                self.open_explore_category(item.title.clone(), id.clone(), item.params.clone());
                return;
            }
            if let Some(kind) = crate::shell::detail_kind_for_browse(id, item.page_type.as_deref())
            {
                log::info!(
                    "open_item kind={} id={} page_type={}",
                    kind.as_str(),
                    id,
                    item.page_type.as_deref().unwrap_or("")
                );
                self.state.navigate(Route::Detail(kind, id.clone()));
            }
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
        if let Some(store) = &self.store {
            let dir = self.data_dir.join("images");
            let _ = std::fs::create_dir_all(&dir);
            for size in [ThumbSize::W60, ThumbSize::W226, ThumbSize::W544] {
                let full_url = ytm_api::image_cache::thumb_url(base, size);
                let key = ytm_api::image_cache::cache_key(&full_url);
                let path = dir.join(format!("{key}.png"));
                if !path.exists() {
                    if let Ok(img) = demo_cover_image(512) {
                        if img.save(&path).is_ok() {
                            let bytes = std::fs::metadata(&path)
                                .map(|m| m.len() as i64)
                                .unwrap_or(0);
                            let _ = store.put_image(
                                &full_url,
                                &path.to_string_lossy(),
                                bytes,
                                now_secs(),
                            );
                        }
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

    /// Deterministic offline demo data for Xvfb screenshots (`--screen ...`).
    pub fn seed_demo_home(&mut self) {
        self.home_page = Some(demo_home_page());
        self.home_fetched_at = Some(now_secs());
        self.home_loading = false;
        self.home_error = None;
        self.home_offline = false;
        self.home_from_cache = true;
    }

    pub fn seed_demo_explore(&mut self) {
        self.explore.page = Some(demo_explore_page());
        self.explore.fetched_at = Some(now_secs());
        self.explore.loading = false;
        self.explore.error = None;
        self.explore.from_cache = false;
    }

    pub fn seed_demo_search(&mut self, query: &str) {
        self.search.input = query.to_string();
        self.search.active_query = query.to_string();
        self.search.debounce_at = None;
        self.search.loading = false;
        self.search.error = None;
        self.search.results = Some(demo_search_results());
    }

    pub fn seed_demo_library(&mut self, session: SessionState) {
        self.session = session;
        self.library = Some(demo_library_page());
        self.library_loading = false;
        self.library_error = None;
    }

    pub fn seed_demo_detail(&mut self, kind: DetailKind) {
        let id = match kind {
            DetailKind::Album => "demo-album",
            DetailKind::Playlist => "demo-playlist",
            _ => "demo-artist",
        };
        let data = match kind {
            DetailKind::Album => DetailData::Album(demo_album_detail()),
            DetailKind::Playlist => DetailData::Playlist(demo_playlist_detail()),
            _ => return,
        };
        self.detail.kind = Some(kind);
        self.detail.id = id.to_string();
        self.detail.data = Some(data);
        self.detail.loading = false;
        self.detail.error = None;
        self.detail.from_cache = true;
        self.detail.fetched_at = Some(now_secs());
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
        if let Some(until) = self.cover_fail_until.get(&key) {
            if Instant::now() < *until {
                return;
            }
        }
        self.texture_requests.insert(key.clone());
        let Some(handle) = self.handle.clone() else {
            self.texture_requests.remove(&key);
            return;
        };
        let tx = self.tx.clone();
        let host = cover_url_host(&url);
        let key_log = key.chars().take(12).collect::<String>();
        handle.spawn(async move {
            let result = match cache.load(&url).await {
                Ok(img) => Ok(img),
                Err(e) => {
                    let line = cover_failure_log_line(&key_log, &host, &format!("{e:?}"));
                    log::warn!("{line}");
                    Err(())
                }
            };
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
                if self.session.is_authenticated() {
                    let stale = self
                        .library
                        .as_ref()
                        .map(crate::boot::library_cache_needs_refresh)
                        .unwrap_or(true);
                    if stale {
                        if self.library.is_some() {
                            log::info!(
                                "library cache stale_or_zero_covers=true -> background refresh"
                            );
                        }
                        self.start_library_load();
                    }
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
            base_url: None,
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

    /// Ensure a background browse client has visitorData (bootstraps + stores
    /// it when missing). Never logs cookie values or visitor data body.
    async fn ensure_visitor(client: &mut YtmClient, store: &Option<Arc<Store>>) -> bool {
        if client.visitor_data().is_some() {
            return true;
        }
        match client.bootstrap_visitor().await {
            Ok(v) => {
                if let Some(s) = store {
                    let s2 = s.clone();
                    let v2 = v.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = s2.set_meta("visitor_data", &v2);
                    })
                    .await;
                }
                true
            }
            Err(e) => {
                log::warn!("visitor bootstrap failed (will retry on next request): {e}");
                false
            }
        }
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
        if self.login_window_open {
            log::info!("login window already open; ignoring click");
            return;
        }
        let Some(relay) = self.manager.relay_addr() else {
            log::warn!(
                "login window not opened: local relay is not running (configure and save a proxy first)"
            );
            return;
        };
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        // Release the shared WebView profile held by the hidden playback
        // bridge before the visible login window opens it.
        self.player.shutdown_backend();
        let dir = self.data_dir.clone();
        let relay_arg = format!("{}:{}", relay.ip(), relay.port());
        let tx = self.tx.clone();
        self.login_window_open = true;
        log::info!("opening real login window (child process, relay proxy enabled)");
        // Never block the UI thread while the user completes Google sign-in.
        std::thread::Builder::new()
            .name("kordwin-login-wait".into())
            .spawn(move || {
                let res = std::process::Command::new(exe)
                    .arg("--login-window")
                    .arg("--data-dir")
                    .arg(&dir)
                    .arg("--login-proxy")
                    .arg(&relay_arg)
                    .status();
                let msg = match res {
                    Ok(st) if st.success() => Ok(()),
                    Ok(st) => Err(format!("exit code {}", st.code().unwrap_or(-1))),
                    Err(e) => Err(e.to_string()),
                };
                let _ = tx.send(BgMsg::LoginWindowClosed(msg));
            })
            .ok();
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
        let mut client = self.make_client_with_session();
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
            Self::ensure_visitor(&mut client, &store).await;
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
                    log::info!(
                        "explore loaded: sections={} items={} skipped={}",
                        page.sections.len(),
                        page.total_items(),
                        page.skipped_renderers
                    );
                    let _ = tx.send(BgMsg::Explore(Ok((page, ts, false))));
                }
                Err(e) => {
                    log::warn!("explore load failed: {e}");
                    let (reason, suggestion) = ytm_api::error::explain_error(&e);
                    let _ = tx.send(BgMsg::Explore(Err(format!("{reason} {suggestion}"))));
                }
            }
        });
    }

    /// Open an explore category (moods/genres, charts, new releases, or a
    /// specific mood with its params). Pushes the previous category so Back
    /// returns one level up instead of looping on the root page.
    fn open_explore_category(&mut self, title: String, browse_id: String, params: Option<String>) {
        if let Some(cur) = self.explore.category.take() {
            self.explore.category_stack.push(cur);
        }
        self.explore.category = Some(ExploreCategoryView {
            title,
            browse_id: browse_id.clone(),
            params: params.clone(),
            loading: true,
            error: None,
            page: None,
        });
        self.spawn_explore_category_load(browse_id, params);
    }

    fn retry_explore_category(&mut self) {
        let Some(cat) = self.explore.category.clone() else {
            return;
        };
        self.explore.category = Some(ExploreCategoryView {
            loading: true,
            error: None,
            ..cat.clone()
        });
        self.spawn_explore_category_load(cat.browse_id, cat.params);
    }

    fn spawn_explore_category_load(&mut self, browse_id: String, params: Option<String>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let mut client = self.make_client_with_session();
        let store = self.store.clone();
        let tx = self.tx.clone();
        handle.spawn(async move {
            Self::ensure_visitor(&mut client, &store).await;
            let result = match client.explore_browse(&browse_id, params.as_deref()).await {
                Ok(p) => Ok(p),
                Err(e) => {
                    let (reason, suggestion) = ytm_api::error::explain_error(&e);
                    Err(format!("{reason} {suggestion}"))
                }
            };
            let _ = tx.send(BgMsg::ExploreCategoryDone {
                browse_id,
                params,
                result,
            });
        });
    }

    fn explore_category_back(&mut self) {
        if let Some(prev) = self.explore.category_stack.pop() {
            self.explore.category = Some(prev);
        } else {
            self.explore.category = None;
        }
    }

    fn start_search_load(&mut self, query: String) {
        self.search.active_query = query.clone();
        self.search.loading = true;
        self.search.error = None;
        let qlog = query
            .chars()
            .take(80)
            .collect::<String>()
            .replace('\n', " ");
        log::info!("search request query={qlog}");
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let mut client = self.make_client_with_session();
        let store = self.store.clone();
        let tx = self.tx.clone();
        let q2 = query.clone();
        handle.spawn(async move {
            Self::ensure_visitor(&mut client, &store).await;
            let result = match client.search(&q2).await {
                Ok(r) => Ok(Box::new(r)),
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
        let mut client = self.make_client_with_session();
        let store = self.store.clone();
        let tx = self.tx.clone();
        let cache_key = format!("detail:{}:{}", kind.as_str(), id);
        let id_for_log = id.clone();
        handle.spawn(async move {
            if let Some(s) = &store {
                if let Ok(Some(p)) = s.get_page(&cache_key) {
                    if let Ok(data) = serde_json::from_str::<DetailData>(&p.json) {
                        let _ = tx.send(BgMsg::Detail(Ok((data, p.fetched_at, true))));
                    }
                }
            }
            // P7-F1: previously explore/detail used ClientConfig::default()
            // (no visitorData) and never attached the signed-in session —
            // InnerTube then returned empty/400 payloads (empty detail page).
            // Every browse now shares the same session + visitor context.
            Self::ensure_visitor(&mut client, &store).await;
            log::info!(
                "detail request kind={} id={}",
                kind.as_str(),
                id_for_log
            );
            let result = match kind {
                crate::shell::DetailKind::Album => match client.album(&id).await {
                    Ok(a) if a.tracks.is_empty() => Err(ytm_api::ApiError::Parse(format!(
                        "专辑详情未返回曲目（title_len={}）",
                        a.title.chars().count()
                    ))),
                    Ok(a) => Ok(DetailData::Album(a)),
                    Err(e) => Err(e),
                },
                crate::shell::DetailKind::Playlist => {
                    client.playlist(&id).await.map(DetailData::Playlist)
                }
                crate::shell::DetailKind::Artist => {
                    client.artist(&id).await.map(DetailData::Artist)
                }
                crate::shell::DetailKind::Track => client.track(&id).await.map(DetailData::Track),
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
                    match &data {
                        DetailData::Album(a) => log::info!(
                            "detail loaded kind=album id={} title_len={} tracks={} skipped={}",
                            id_for_log,
                            a.title.chars().count(),
                            a.track_count,
                            a.skipped_renderers
                        ),
                        DetailData::Playlist(p) => log::info!(
                            "detail loaded kind=playlist id={} title_len={} tracks={} skipped={}",
                            id_for_log,
                            p.title.chars().count(),
                            p.track_count,
                            p.skipped_renderers
                        ),
                        DetailData::Artist(a) => log::info!(
                            "detail loaded kind=artist id={} name_len={} top={} albums={} singles={} playlists={} related={} skipped={}",
                            id_for_log,
                            a.name.chars().count(),
                            a.top_songs.len(),
                            a.albums.len(),
                            a.singles.len(),
                            a.playlists.len(),
                            a.related.len(),
                            a.skipped_renderers
                        ),
                        DetailData::Track(t) => log::info!(
                            "detail loaded kind=track id={} title_len={} artists_len={} has_thumb={}",
                            id_for_log,
                            t.title.chars().count(),
                            t.artists.chars().count(),
                            !t.thumbnails.is_empty()
                        ),
                    }
                    let _ = tx.send(BgMsg::Detail(Ok((data, ts, false))));
                }
                Err(e) => {
                    log::warn!("detail load failed kind={} id={} err={e}", kind.as_str(), id_for_log);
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
                    // Relay address may have changed: drop the hidden bridge so
                    // the next play command respawns it against the new relay.
                    self.player.shutdown_backend();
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
                BgMsg::ExploreCategoryDone {
                    browse_id,
                    params,
                    result,
                } => {
                    let current = self
                        .explore
                        .category
                        .as_ref()
                        .map(|c| c.browse_id == browse_id && c.params == params)
                        .unwrap_or(false);
                    if current {
                        if let Some(cat) = self.explore.category.as_mut() {
                            cat.loading = false;
                            match result {
                                Ok(page) => {
                                    log::info!(
                                        "explore category loaded browse_id={} sections={} items={}",
                                        browse_id,
                                        page.sections.len(),
                                        page.total_items()
                                    );
                                    cat.page = Some(page);
                                    cat.error = None;
                                }
                                Err(e) => {
                                    log::warn!("explore category load failed: {e}");
                                    cat.error = Some(e);
                                }
                            }
                        }
                        self.record_page_perf(false);
                    }
                }
                BgMsg::SearchDone { query, result } => {
                    if query != self.search.active_query {
                        continue; // stale result from a debounced-away query
                    }
                    self.search.loading = false;
                    let qlog = query
                        .chars()
                        .take(80)
                        .collect::<String>()
                        .replace('\n', " ");
                    match result {
                        Ok(res) => {
                            log::info!(
                                "search loaded query={} results={} albums={} artists={} songs={} playlists={} top={} skipped={}",
                                qlog,
                                res.total(),
                                res.albums.len(),
                                res.artists.len(),
                                res.songs.len(),
                                res.playlists.len(),
                                res.top_result.is_some(),
                                res.skipped_unknown
                            );
                            self.search.results = Some(*res);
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
                        Err(e) => {
                            log::warn!("search failed query={qlog} error={e}");
                            self.search.error = Some(e);
                        }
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
                    self.library = Some(page.clone());
                    if self.self_test_cover_waiting_library {
                        self.self_test_cover_waiting_library = false;
                        self.spawn_self_test_cover_check(&page);
                    }
                    if self.self_test_pending_start {
                        self.self_test_pending_start = false;
                        self.begin_self_test();
                    }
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
                    if self.self_test_cover_waiting_library {
                        self.self_test_cover_waiting_library = false;
                        self.self_test_cover_result =
                            Some(crate::self_test::cover_check_error("library_error"));
                    }
                    if self.self_test_pending_start {
                        self.self_test_pending_start = false;
                        self.begin_self_test();
                    }
                }
                BgMsg::SelfTestCovers { run_id, summary } => {
                    if self.self_test.is_some() && self.self_test_run_id == run_id {
                        self.self_test_cover_result = Some(summary);
                    }
                    ctx.request_repaint();
                }
                BgMsg::SelfTestFinished { run_id, fin } => {
                    if self.self_test_run_id != run_id {
                        continue; // stale result from a cancelled/superseded run
                    }
                    self.self_test_finalizing = false;
                    log::info!(
                        "self-test finished pass={} fail={} blocked={} cancelled={} zip_ok={}",
                        fin.pass_count(),
                        fin.fail_count(),
                        fin.blocked_count(),
                        fin.cancelled,
                        fin.zip_path.is_some()
                    );
                    self.self_test_result = Some(*fin);
                    ctx.request_repaint();
                }
                BgMsg::UpdateChecked(res) => self.apply_update_checked(res),
                BgMsg::UpdateDownloaded(res) => self.apply_update_downloaded(res),
                BgMsg::LoginWindowClosed(res) => {
                    self.login_window_open = false;
                    match res {
                        Ok(()) => log::info!("login window closed"),
                        Err(e) => log::warn!("login window exited with error: {e}"),
                    }
                    self.attempt_relogin();
                    ctx.request_repaint();
                }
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
                            self.diag_export_path = Some(sum.zip_path.clone());
                            self.diag_path_copied = false;
                            self.diag_open_error = None;
                        }
                        Err(e) => {
                            log::warn!("diagnostics export failed: {e}");
                            self.diag_export_status =
                                Some(format!("{}{}", t(Key::DiagExportFailedPrefix), e));
                            self.diag_export_ok = false;
                            self.diag_export_path = None;
                            self.diag_path_copied = false;
                            self.diag_open_error = None;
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
                            self.cover_fail_until.remove(&key);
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
                            // Negative cooldown only in memory (never a disk
                            // cache entry), so transient failures recover.
                            let key_log = key.chars().take(12).collect::<String>();
                            log::warn!(
                                "cover texture unavailable key={key_log} action=placeholder retry_after_s=15"
                            );
                            self.cover_fail_until
                                .insert(key.clone(), Instant::now() + Duration::from_secs(15));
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
        self.self_test_tick(ctx);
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
        let drawer_top = ctx.available_rect().top();
        self.central(ctx);
        self.render_queue_drawer(ctx, drawer_top);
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
            || self
                .explore
                .category
                .as_ref()
                .map(|c| c.loading)
                .unwrap_or(false)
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
        let roles = roles_ctx(ctx);
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("help_overlay_scrim"),
        ))
        .rect_filled(
            screen,
            0.0,
            kordwin_ui_kit::components::common::with_alpha(roles.scrim, 0.32),
        );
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
                let roles = roles_ctx(ui.ctx());
                ui.set_min_width(380.0);
                egui::Grid::new("kordwin_shortcuts_grid")
                    .num_columns(2)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        for (desc, keys) in rows {
                            ui.label(
                                egui::RichText::new(keys)
                                    .font(font_id(TypeRole::LabelLarge, true))
                                    .color(roles.primary),
                            );
                            ui.label(
                                egui::RichText::new(desc)
                                    .font(font_id(TypeRole::BodyMedium, false))
                                    .color(roles.on_surface),
                            );
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
                let close = m3e_btn(
                    ui,
                    "help_close",
                    t(Key::ShortcutsClose),
                    Some(Icon::Close),
                    ButtonKind::Tonal,
                    false,
                    true,
                );
                if Self::activated(ui, &close) {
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
                    let search_frame = egui::Frame::new()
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
                        });
                    let search_resp = search_frame.inner.inner;
                    if search_resp.has_focus() {
                        kordwin_ui_kit::components::common::paint_focus(
                            ui.painter(),
                            search_frame.response.rect,
                            kordwin_ui_kit::shape::ShapeKind::Capsule,
                            &roles,
                            ui.ctx().pixels_per_point(),
                        );
                    }
                    if self.state.take_search_focus() {
                        search_resp.request_focus();
                    }
                    // D23-3⑦: 顶栏是唯一的快速搜索入口（Ctrl+K 聚焦，Enter 进入搜索页并查询）。
                    if (search_resp.lost_focus() || search_resp.has_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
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
        let is_category = item
            .browse_id
            .as_deref()
            .map(|b| b.starts_with("FEmusic_"))
            .unwrap_or(false)
            || item.page_type.as_deref() == Some("MUSIC_PAGE_TYPE_MOOD_CATEGORY");
        let resp = card(ui, id, size, false, reduced_motion, |ui| {
            if item.thumbnails.is_empty() && is_category {
                icon_placeholder(ui, category_icon(item), cover);
            } else {
                self.cover_ui(
                    ui,
                    item.thumbnails.first().map(|t| t.url.as_str()),
                    ThumbSize::W226,
                    cover,
                );
            }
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
            self.player.shutdown_backend();
            self.network = self.manager.state();
            return;
        };
        let Some(handle) = self.handle.clone() else {
            if let Ok(json) = serde_json::to_string(&ProxyConfigDoc::new(cfg.clone())) {
                let _ = store.set(crate::boot::PROXY_CONFIG_KEY, &json);
            }
            let _ = self.manager.apply(cfg, self.creds.as_ref());
            self.player.shutdown_backend();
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
        let reduced = self.theme.reduced_motion;
        let roles = roles_ctx(ui.ctx());
        let step = self.onboard_step;
        ui.add_space(12.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.set_min_width(620.0_f32.min(ui.available_width()));
            // Step progress: expressive morph loading dots + label.
            ui.horizontal(|ui| {
                for i in 1..=OnboardStep::TOTAL {
                    let active = i == step.index();
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                    kordwin_ui_kit::shape::paint_shape(
                        ui.painter(),
                        rect,
                        if active {
                            kordwin_ui_kit::shape::ShapeKind::Squircle
                        } else {
                            kordwin_ui_kit::shape::ShapeKind::Capsule
                        },
                        if active {
                            roles.primary
                        } else {
                            roles.surface_container_highest
                        },
                        egui::Stroke::NONE,
                        ui.ctx().pixels_per_point(),
                    );
                }
                ui.label(
                    egui::RichText::new(fmt_n(
                        t(Key::OnboardStepFmt),
                        &[&step.index().to_string(), &OnboardStep::TOTAL.to_string()],
                    ))
                    .font(font_id(TypeRole::LabelMedium, false))
                    .color(roles.on_surface_variant),
                );
            });
            ui.add_space(6.0);
            match step {
                OnboardStep::Welcome => {
                    ui.label(
                        egui::RichText::new(t(Key::WelcomeTitle))
                            .font(font_id(TypeRole::DisplaySmall, true))
                            .color(roles.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardWelcomeBody))
                                .font(font_id(TypeRole::BodyLarge, false))
                                .color(roles.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(t(Key::OnboardLangLabel))
                            .font(font_id(TypeRole::TitleSmall, true))
                            .color(roles.on_surface),
                    );
                    let opts = [t(Key::LanguageZh), t(Key::LanguageEn)];
                    let mut sel = if lang() == Lang::En { 1 } else { 0 };
                    if button_group(
                        ui,
                        egui::Id::new("onboard_lang_group"),
                        &opts,
                        &mut sel,
                        reduced,
                    ) {
                        let l = if sel == 0 { Lang::Zh } else { Lang::En };
                        if lang() != l {
                            set_lang(l);
                            self.persist_lang(l);
                            ui.ctx().request_repaint();
                        }
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        let next = m3e_btn(
                            ui,
                            "onboard_welcome_next",
                            t(Key::OnboardNext),
                            Some(Icon::Next),
                            ButtonKind::Filled,
                            false,
                            true,
                        );
                        if Self::activated(ui, &next) {
                            self.goto_onboard_step(OnboardStep::Proxy);
                        }
                        let skip = m3e_btn(
                            ui,
                            "onboard_skip",
                            t(Key::OnboardSkip),
                            None,
                            ButtonKind::Text,
                            false,
                            true,
                        );
                        if Self::activated(ui, &skip) {
                            self.skip_onboarding();
                        }
                    });
                }
                OnboardStep::Proxy => {
                    ui.label(
                        egui::RichText::new(t(Key::OnboardProxyTitle))
                            .font(font_id(TypeRole::DisplaySmall, true))
                            .color(roles.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardProxyBody))
                                .font(font_id(TypeRole::BodyLarge, false))
                                .color(roles.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(self.status_line_text())
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(roles.on_surface_variant),
                    );
                    ui.add_space(6.0);
                    let modes = [t(Key::ModeDirect), t(Key::ModeSystem), t(Key::ModeManual)];
                    let mut msel = match self.form.mode {
                        ProxyMode::Direct => 0,
                        ProxyMode::System => 1,
                        ProxyMode::Manual => 2,
                    };
                    if button_group(
                        ui,
                        egui::Id::new("onboard_mode_group"),
                        &modes,
                        &mut msel,
                        reduced,
                    ) {
                        self.form.mode = match msel {
                            0 => ProxyMode::Direct,
                            1 => ProxyMode::System,
                            _ => ProxyMode::Manual,
                        };
                        self.form.errors.clear();
                    }
                    if self.form.mode == ProxyMode::Manual {
                        ui.add_space(4.0);
                        let kinds = [
                            t(Key::ManualKindSocks5),
                            t(Key::ManualKindHttp),
                            t(Key::ManualKindHttps),
                        ];
                        let mut ksel = ManualKind::ALL
                            .iter()
                            .position(|k| *k == self.form.kind)
                            .unwrap_or(0);
                        if button_group(
                            ui,
                            egui::Id::new("onboard_kind_group"),
                            &kinds,
                            &mut ksel,
                            reduced,
                        ) {
                            self.form.kind = ManualKind::ALL[ksel.min(ManualKind::ALL.len() - 1)];
                            self.form.errors.clear();
                        }
                        ui.horizontal(|ui| {
                            let lab = ui.label(t(Key::FieldAddress));
                            m3e_field(
                                ui,
                                "onboard_host",
                                &mut self.form.host,
                                "127.0.0.1",
                                180.0,
                                false,
                            )
                            .labelled_by(lab.id);
                            let plab = ui.label(t(Key::FieldPort));
                            m3e_field(ui, "onboard_port", &mut self.form.port, "1080", 70.0, false)
                                .labelled_by(plab.id);
                        });
                        if let Some(e) = self.error_for(FormField::Address) {
                            ui.label(
                                egui::RichText::new(e)
                                    .font(font_id(TypeRole::BodySmall, false))
                                    .color(roles.warning),
                            );
                        }
                        if let Some(e) = self.error_for(FormField::Port) {
                            ui.label(
                                egui::RichText::new(e)
                                    .font(font_id(TypeRole::BodySmall, false))
                                    .color(roles.warning),
                            );
                        }
                        if m3e_toggle(
                            ui,
                            "onboard_auth",
                            t(Key::AuthToggle),
                            &mut self.form.auth_on,
                            true,
                        ) {
                            self.form.errors.clear();
                        }
                        if self.form.auth_on {
                            ui.horizontal(|ui| {
                                let ulab = ui.label(t(Key::FieldUsername));
                                m3e_field(
                                    ui,
                                    "onboard_user",
                                    &mut self.form.username,
                                    "user",
                                    140.0,
                                    false,
                                )
                                .labelled_by(ulab.id);
                                let pwlab = ui.label(t(Key::FieldPassword));
                                m3e_field(
                                    ui,
                                    "onboard_pass",
                                    &mut self.form.password,
                                    "",
                                    140.0,
                                    true,
                                )
                                .labelled_by(pwlab.id);
                            });
                        }
                    }
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardTestHint))
                                .font(font_id(TypeRole::BodySmall, false))
                                .color(roles.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        let back = m3e_btn(
                            ui,
                            "onboard_proxy_back",
                            t(Key::OnboardBack),
                            Some(Icon::Prev),
                            ButtonKind::Text,
                            false,
                            true,
                        );
                        if Self::activated(ui, &back) {
                            self.onboard_step = OnboardStep::Welcome;
                        }
                        let busy = self.pending_save || self.pending_probe;
                        let test = m3e_btn(
                            ui,
                            "onboard_test",
                            t(Key::BtnOnboardTest),
                            Some(Icon::Sparkle),
                            ButtonKind::Outlined,
                            false,
                            !busy,
                        );
                        if !busy && Self::activated(ui, &test) {
                            self.onboard_test_connection();
                        }
                        let next = m3e_btn(
                            ui,
                            "onboard_proxy_next",
                            t(Key::OnboardNext),
                            Some(Icon::Next),
                            ButtonKind::Filled,
                            false,
                            true,
                        );
                        if Self::activated(ui, &next) {
                            self.onboard_proxy_next();
                        }
                        let skip_step = m3e_btn(
                            ui,
                            "onboard_skip_step",
                            t(Key::OnboardSkipStep),
                            None,
                            ButtonKind::Text,
                            false,
                            true,
                        );
                        if Self::activated(ui, &skip_step) {
                            self.onboard_step = OnboardStep::PearImport;
                        }
                        let skip = m3e_btn(
                            ui,
                            "onboard_proxy_skip",
                            t(Key::OnboardSkip),
                            None,
                            ButtonKind::Text,
                            false,
                            true,
                        );
                        if Self::activated(ui, &skip) {
                            self.skip_onboarding();
                        }
                    });
                }
                OnboardStep::PearImport => {
                    ui.label(
                        egui::RichText::new(t(Key::OnboardImportTitle))
                            .font(font_id(TypeRole::DisplaySmall, true))
                            .color(roles.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(Key::OnboardImportBody))
                                .font(font_id(TypeRole::BodyLarge, false))
                                .color(roles.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    match self.pear_read.clone() {
                        crate::pear_import::PearReadResult::NotFound => {
                            ui.label(
                                egui::RichText::new(t(Key::OnboardImportNone))
                                    .font(font_id(TypeRole::BodyMedium, false))
                                    .color(roles.on_surface_variant),
                            );
                        }
                        crate::pear_import::PearReadResult::Invalid(note) => {
                            ui.label(
                                egui::RichText::new(fmt_n(
                                    t(Key::PearImportInvalidFmt),
                                    &[Self::pear_note_text(note)],
                                ))
                                .font(font_id(TypeRole::BodySmall, false))
                                .color(roles.warning),
                            );
                        }
                        crate::pear_import::PearReadResult::Parsed(plan) => {
                            if let Some(p) = &self.pear_config_path {
                                ui.label(
                                    egui::RichText::new(p.display().to_string())
                                        .font(font_id(TypeRole::LabelSmall, false))
                                        .color(roles.on_surface_variant),
                                );
                            }
                            ui.add_space(4.0);
                            self.render_pear_plan_summary(ui, &plan);
                            ui.add_space(6.0);
                            if plan.has_importable() {
                                m3e_toggle(
                                    ui,
                                    "onboard_pear_enabled",
                                    t(Key::OnboardPearEnabledCheck),
                                    &mut self.pear_import_enabled,
                                    true,
                                );
                            }
                        }
                    }
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        let back = m3e_btn(
                            ui,
                            "onboard_import_back",
                            t(Key::OnboardBack),
                            Some(Icon::Prev),
                            ButtonKind::Text,
                            false,
                            true,
                        );
                        if Self::activated(ui, &back) {
                            self.goto_onboard_step(OnboardStep::Proxy);
                        }
                        let skip_step = m3e_btn(
                            ui,
                            "onboard_import_skip_step",
                            t(Key::OnboardSkipStep),
                            None,
                            ButtonKind::Text,
                            false,
                            true,
                        );
                        if Self::activated(ui, &skip_step) {
                            self.skip_onboarding();
                        }
                        let finish = m3e_btn(
                            ui,
                            "onboard_finish",
                            t(Key::OnboardFinish),
                            Some(Icon::Check),
                            ButtonKind::Filled,
                            false,
                            true,
                        );
                        if Self::activated(ui, &finish) {
                            if self.pear_import_enabled {
                                let _ = self.apply_pear_import(ui.ctx());
                            }
                            self.skip_onboarding();
                        }
                        let skip = m3e_btn(
                            ui,
                            "onboard_import_skip",
                            t(Key::OnboardSkip),
                            None,
                            ButtonKind::Text,
                            false,
                            true,
                        );
                        if Self::activated(ui, &skip) {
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
        let roles = roles_ctx(ui.ctx());
        ui.label(
            egui::RichText::new(t(Key::SettingsTitle))
                .font(font_id(TypeRole::HeadlineMedium, true))
                .color(roles.on_surface),
        );
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(156.0);
                for t_ in SettingsTab::ALL {
                    let btn = m3e_btn(
                        ui,
                        &format!("settings_tab_{:?}", t_),
                        t(t_.label_key()),
                        None,
                        if tab == t_ {
                            ButtonKind::Tonal
                        } else {
                            ButtonKind::Text
                        },
                        tab == t_,
                        true,
                    );
                    if Self::activated(ui, &btn) && tab != t_ {
                        self.state.navigate(Route::Settings(t_));
                    }
                }
            });
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.set_min_width(600.0_f32.min(ui.available_width()));
                egui::ScrollArea::vertical()
                    .id_salt(("settings_scroll", format!("{tab:?}")))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if tab == SettingsTab::Network {
                            self.network_page(ui);
                        } else if tab == SettingsTab::Appearance {
                            self.appearance_page(ui);
                        } else if tab == SettingsTab::Account {
                            self.account_page(ui);
                        } else if tab == SettingsTab::Playback {
                            self.playback_page(ui);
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
                            // P7-F1f: one-click self-test (manual trigger only;
                            // ~30-90 s, cancellable, exports report + diag zip).
                            surface_frame(ui.ctx()).show(ui, |ui| {
                                let roles = roles_ctx(ui.ctx());
                                ui.label(
                                    egui::RichText::new(t(Key::SelfTestTitle))
                                        .strong()
                                        .size(16.0),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(t(Key::SelfTestHint))
                                            .size(12.0)
                                            .color(roles.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(6.0);
                                let machine_active =
                                    self.self_test.as_ref().is_some_and(|m| !m.is_done());
                                let running = machine_active || self.self_test_pending_start;
                                let finalizing = self.self_test_finalizing;
                                let label = if running {
                                    t(Key::BtnCancelSelfTest)
                                } else {
                                    t(Key::BtnRunSelfTest)
                                };
                                let icon = if running {
                                    Some(Icon::Close)
                                } else {
                                    Some(Icon::Check)
                                };
                                let btn = m3e_btn(
                                    ui,
                                    "about_run_selftest",
                                    label,
                                    icon,
                                    ButtonKind::Tonal,
                                    false,
                                    !finalizing,
                                );
                                if Self::activated(ui, &btn) {
                                    if running {
                                        self.cancel_self_test();
                                    } else {
                                        self.start_self_test();
                                    }
                                }
                                if self.self_test_pending_start {
                                    ui.label(
                                        egui::RichText::new(t(Key::SelfTestRunning))
                                            .size(12.0)
                                            .color(roles.on_surface_variant),
                                    );
                                } else if let Some(m) = &self.self_test {
                                    let p = m.progress();
                                    let cur = p.current_step.unwrap_or_else(|| "-".into());
                                    ui.label(
                                        egui::RichText::new(t(Key::SelfTestRunning))
                                            .size(12.0)
                                            .color(roles.on_surface_variant),
                                    );
                                    ui.label(
                                        egui::RichText::new(fmt_n(
                                            t(Key::SelfTestProgressFmt),
                                            &[&cur, &p.completed.to_string(), &p.total.to_string()],
                                        ))
                                        .size(12.0)
                                        .color(roles.on_surface_variant),
                                    );
                                    ui.label(
                                        egui::RichText::new(fmt_n(
                                            t(Key::SelfTestCountsFmt),
                                            &[
                                                &p.pass.to_string(),
                                                &p.fail.to_string(),
                                                &p.blocked.to_string(),
                                            ],
                                        ))
                                        .size(12.0)
                                        .color(roles.on_surface_variant),
                                    );
                                } else if self.self_test_finalizing {
                                    ui.label(
                                        egui::RichText::new(t(Key::SelfTestFinalizing))
                                            .size(12.0)
                                            .color(roles.on_surface_variant),
                                    );
                                } else if let Some(fin) = self.self_test_result.clone() {
                                    let color = if fin.fail_count() > 0 {
                                        roles.warning
                                    } else if fin.blocked_count() > 0 {
                                        roles.on_surface_variant
                                    } else {
                                        roles.success
                                    };
                                    ui.label(
                                        egui::RichText::new(fmt_n(
                                            t(Key::SelfTestSummaryFmt),
                                            &[
                                                &fin.pass_count().to_string(),
                                                &fin.fail_count().to_string(),
                                                &fin.blocked_count().to_string(),
                                            ],
                                        ))
                                        .size(13.0)
                                        .color(color),
                                    );
                                    if fin.cancelled {
                                        ui.label(
                                            egui::RichText::new(t(Key::SelfTestCancelledNote))
                                                .size(12.0)
                                                .color(roles.on_surface_variant),
                                        );
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(fmt_n(
                                                t(Key::SelfTestReportFmt),
                                                &[&fin.report_path.display().to_string()],
                                            ))
                                            .size(12.0)
                                            .color(roles.on_surface_variant),
                                        )
                                        .wrap(),
                                    );
                                    if let Some(zip) = &fin.zip_path {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(fmt_n(
                                                    t(Key::SelfTestZipFmt),
                                                    &[&zip.display().to_string()],
                                                ))
                                                .size(12.0)
                                                .color(roles.on_surface_variant),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    if let Some(err) = &fin.export_error {
                                        ui.label(
                                            egui::RichText::new(err)
                                                .size(12.0)
                                                .color(roles.warning),
                                        );
                                    }
                                    if let Some(target) = fin
                                        .zip_path
                                        .clone()
                                        .or_else(|| Some(fin.report_path.clone()))
                                    {
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            let copy = m3e_btn(
                                                ui,
                                                "about_self_test_copy",
                                                t(Key::BtnCopyDiagPath),
                                                None,
                                                ButtonKind::Tonal,
                                                false,
                                                true,
                                            );
                                            if Self::activated(ui, &copy) {
                                                ui.ctx().copy_text(target.display().to_string());
                                                self.self_test_report_copied = true;
                                                self.self_test_open_error = None;
                                            }
                                            let open = m3e_btn(
                                                ui,
                                                "about_self_test_open",
                                                t(Key::BtnOpenDiagFolder),
                                                Some(Icon::Explore),
                                                ButtonKind::Outlined,
                                                false,
                                                true,
                                            );
                                            if Self::activated(ui, &open) {
                                                match open_in_file_manager(&target) {
                                                    Ok(()) => self.self_test_open_error = None,
                                                    Err(e) => {
                                                        self.self_test_open_error = Some(fmt_n(
                                                            t(Key::DiagOpenFolderFailedFmt),
                                                            &[&e],
                                                        ));
                                                    }
                                                }
                                            }
                                        });
                                        if self.self_test_report_copied {
                                            ui.label(
                                                egui::RichText::new(t(Key::DiagPathCopied))
                                                    .size(12.0)
                                                    .color(roles.success),
                                            );
                                        }
                                        if let Some(err) = &self.self_test_open_error {
                                            ui.label(
                                                egui::RichText::new(err)
                                                    .size(12.0)
                                                    .color(roles.warning),
                                            );
                                        }
                                    }
                                }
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
                                let btn = m3e_btn(
                                    ui,
                                    "about_export_diag",
                                    t(Key::BtnExportDiag),
                                    Some(Icon::Download),
                                    ButtonKind::Tonal,
                                    false,
                                    !self.diag_exporting,
                                );
                                if Self::activated(ui, &btn) {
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
                                // P7-F1d: convenient hand-off of the exported zip
                                // (copy full path / open its folder). No new deps.
                                if self.diag_export_ok {
                                    if let Some(path) = self.diag_export_path.clone() {
                                        let reduced = self.theme.reduced_motion;
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            let copy = expressive_button(
                                                ui,
                                                egui::Id::new("about_diag_copy_path"),
                                                t(Key::BtnCopyDiagPath),
                                                None,
                                                ButtonKind::Tonal,
                                                false,
                                                true,
                                                reduced,
                                            );
                                            if Self::activated(ui, &copy) {
                                                ui.ctx().copy_text(path.display().to_string());
                                                self.diag_path_copied = true;
                                                self.diag_open_error = None;
                                            }
                                            let open = expressive_button(
                                                ui,
                                                egui::Id::new("about_diag_open_folder"),
                                                t(Key::BtnOpenDiagFolder),
                                                Some(Icon::Explore),
                                                ButtonKind::Outlined,
                                                false,
                                                true,
                                                reduced,
                                            );
                                            if Self::activated(ui, &open) {
                                                match open_in_file_manager(&path) {
                                                    Ok(()) => self.diag_open_error = None,
                                                    Err(e) => {
                                                        self.diag_open_error = Some(fmt_n(
                                                            t(Key::DiagOpenFolderFailedFmt),
                                                            &[&e],
                                                        ));
                                                    }
                                                }
                                            }
                                        });
                                        if self.diag_path_copied {
                                            ui.label(
                                                egui::RichText::new(t(Key::DiagPathCopied))
                                                    .size(12.0)
                                                    .color(roles_ctx(ui.ctx()).success),
                                            );
                                        }
                                        if let Some(e) = &self.diag_open_error {
                                            ui.label(
                                                egui::RichText::new(e)
                                                    .size(12.0)
                                                    .color(roles_ctx(ui.ctx()).warning),
                                            );
                                        }
                                    }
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
                                    let chk = m3e_btn(
                                        ui,
                                        "about_check_update",
                                        t(Key::BtnCheckUpdate),
                                        Some(Icon::Sparkle),
                                        ButtonKind::Tonal,
                                        false,
                                        !busy,
                                    );
                                    if !busy && Self::activated(ui, &chk) {
                                        self.start_update_check();
                                    }
                                    let mut auto = self.update_auto_check;
                                    if m3e_toggle(
                                        ui,
                                        "about_auto_update",
                                        t(Key::UpdateAutoCheck),
                                        &mut auto,
                                        true,
                                    ) {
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
                                        let dl = m3e_btn(
                                            ui,
                                            "about_download_update",
                                            t(Key::BtnDownloadUpdate),
                                            Some(Icon::Download),
                                            ButtonKind::Filled,
                                            false,
                                            true,
                                        );
                                        if Self::activated(ui, &dl) {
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
                                        let inst = m3e_btn(
                                            ui,
                                            "about_install_update",
                                            t(Key::BtnInstallUpdate),
                                            Some(Icon::Check),
                                            ButtonKind::Filled,
                                            false,
                                            true,
                                        );
                                        if Self::activated(ui, &inst) {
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
                                let imp = m3e_btn(
                                    ui,
                                    "about_pear_import",
                                    t(Key::BtnPearImport),
                                    Some(Icon::Import),
                                    ButtonKind::Tonal,
                                    false,
                                    can_import,
                                );
                                if can_import && Self::activated(ui, &imp) {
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

    // ---------------- P7-F1f: one-click self-test ----------------

    /// About/self-test button and `--self-test` entry. While a run is active
    /// this acts as cancel; otherwise it starts a new run. If authenticated
    /// but the library cache has not arrived yet, wait for its background
    /// load so liked songs can seed the test queue.
    pub fn start_self_test(&mut self) {
        if self.self_test_finalizing {
            return;
        }
        if self.self_test.as_ref().is_some_and(|m| !m.is_done()) {
            self.cancel_self_test();
            return;
        }
        if self.self_test_pending_start {
            return;
        }
        // P7-F1f: start the 90s clock here so any pending-library wait also
        // counts toward the total self-test timeout.
        self.self_test_started = Some(Instant::now());
        if self.session.is_authenticated() && self.library.is_none() {
            self.self_test_pending_start = true;
            if !self.library_loading {
                self.start_library_load();
            }
            log::info!("self-test pending: waiting for library load (max 8s)");
            return;
        }
        self.begin_self_test();
    }

    pub fn cancel_self_test(&mut self) {
        if self.self_test_pending_start {
            self.self_test_pending_start = false;
            log::info!("self-test pending start cancelled");
            return;
        }
        if let Some(m) = self.self_test.as_mut() {
            m.cancel();
            log::info!("self-test cancel requested");
        }
    }

    /// Ordinary song candidates: queue items first, then liked songs. Filters
    /// out live/zero-duration entries and caps at MAX_PLAY_ATTEMPTS (dedup by
    /// video id). Never logs titles/URLs.
    fn self_test_candidates(&self) -> Vec<TrackRef> {
        fn ordinary(t: &TrackRef) -> bool {
            if t.video_id.is_empty() || t.duration_secs.unwrap_or(0) == 0 {
                return false;
            }
            let title = t.title.to_lowercase();
            !(title.contains(" live")
                || title.contains("(live")
                || title.contains("[live")
                || title.contains("现场")
                || title.contains("演唱会"))
        }
        let mut out: Vec<TrackRef> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut push = |t: TrackRef| {
            if out.len() < crate::self_test::MAX_PLAY_ATTEMPTS
                && ordinary(&t)
                && seen.insert(t.video_id.clone())
            {
                out.push(t);
            }
        };
        for t in self.player.core().queue.items.iter() {
            push(t.clone());
        }
        if let Some(lib) = &self.library {
            for item in &lib.liked_songs {
                if let Some(t) = track_ref_from_item(item) {
                    push(t);
                }
            }
        }
        out
    }

    fn begin_self_test(&mut self) {
        self.self_test_run_id = self.self_test_run_id.wrapping_add(1);
        self.self_test_result = None;
        self.self_test_cover_result = None;
        self.self_test_cover_waiting_library = false;
        self.self_test_action_error = None;
        self.self_test_report_copied = false;
        self.self_test_open_error = None;
        self.self_test_finalizing = false;
        let candidates = self.self_test_candidates();
        let login_ok = matches!(self.session, SessionState::Authenticated);
        let login_detail = match self.session {
            SessionState::Authenticated => "authenticated",
            SessionState::Anonymous => "login_missing",
            SessionState::Expired => "login_expired",
        };
        let relay_ok = self.manager.relay_addr().is_some();
        let relay_detail = if relay_ok {
            "configured=true"
        } else {
            "configured=false"
        };
        let can_play = login_ok && relay_ok && !candidates.is_empty();
        let core = self.player.core();
        self.self_test_orig_queue = Some(SelfTestQueueSnapshot {
            seeded: can_play,
            items: core.queue.items.clone(),
            pos: core.queue.pos,
            shuffle: core.queue.shuffle,
            repeat: core.queue.repeat,
            volume: core.volume,
            muted: self.muted,
            last_volume: self.last_volume,
        });
        if can_play {
            let _ = self.player.handle_op(QueueOp::Stop);
            self.player
                .core_mut()
                .queue
                .restore(candidates.clone(), None, false, RepeatMode::Off);
        }
        log::info!(
            "self-test start login={login_ok} relay={relay_ok} candidates={}",
            candidates.len()
        );
        let env = crate::self_test::SelfTestEnv {
            login_ok,
            login_detail: login_detail.to_string(),
            relay_ok,
            relay_detail: relay_detail.to_string(),
            candidates,
        };
        self.self_test = Some(crate::self_test::SelfTestMachine::new(0, env));
        if self.self_test_started.is_none() {
            self.self_test_started = Some(Instant::now());
        }
    }

    fn self_test_tick(&mut self, ctx: &egui::Context) {
        if self.self_test_pending_start {
            let waited = self
                .self_test_started
                .map(|t| t.elapsed() >= Duration::from_secs(8))
                .unwrap_or(true);
            if waited {
                self.self_test_pending_start = false;
                log::info!(
                    "self-test pending library wait timed out -> starting with current data"
                );
                self.begin_self_test();
            }
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        let Some(started) = self.self_test_started else {
            if self.self_test_finalizing {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        };
        if self.self_test.is_none() {
            if self.self_test_finalizing {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        }
        let now_ms = started.elapsed().as_millis() as u64;
        let duration = self
            .player
            .core()
            .queue
            .current()
            .and_then(|t| t.duration_secs)
            .map(f64::from)
            .unwrap_or(0.0);
        let current_video_id = self
            .player
            .core()
            .queue
            .current()
            .map(|t| t.video_id.clone())
            .unwrap_or_default();
        let obs = crate::self_test::SelfTestObs {
            player_state: self.player.state(),
            position: self.player.backend_position().unwrap_or(0.0),
            duration,
            action_error: self.self_test_action_error.take(),
            cover_result: self.self_test_cover_result.clone(),
            transient_aborts: self.player.transient_aborts_ignored(),
            current_video_id,
        };
        let actions = self
            .self_test
            .as_mut()
            .map(|m| m.tick(now_ms, &obs))
            .unwrap_or_default();
        for action in actions {
            self.execute_self_test_action(action);
            if self.self_test.is_none() {
                break;
            }
        }
        if self.self_test.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn execute_self_test_action(&mut self, action: crate::self_test::SelfTestAction) {
        use crate::self_test::SelfTestAction as A;
        match action {
            A::LoadCandidate { track, attempt } => {
                let cur_vid = self
                    .player
                    .core()
                    .queue
                    .current()
                    .map(|t| t.video_id.clone());
                let st = self.player.state();
                if cur_vid.as_deref() == Some(track.video_id.as_str())
                    && matches!(
                        st,
                        QueueState::Loading
                            | QueueState::Playing
                            | QueueState::Paused
                            | QueueState::Buffering
                    )
                {
                    log::info!(
                        "self-test load suppressed reason=in_flight_or_confirmed video_id={} state={st:?}",
                        track.video_id
                    );
                    return;
                }
                log::info!(
                    "self-test load attempt={attempt} video_id={}",
                    track.video_id
                );
                let existing = self
                    .player
                    .core()
                    .queue
                    .items
                    .iter()
                    .position(|t| t.video_id == track.video_id);
                let res = if let Some(idx) = existing {
                    self.player.handle_op(QueueOp::Play { index: Some(idx) })
                } else {
                    let idx = self.player.core().queue.len();
                    match self.player.handle_op(QueueOp::Enqueue(vec![track])) {
                        Ok(()) => self.player.handle_op(QueueOp::Play { index: Some(idx) }),
                        Err(e) => Err(e),
                    }
                };
                if res.is_err() {
                    self.self_test_action_error = Some("op_error".into());
                }
            }
            A::Next => {
                if self.player.handle_op(QueueOp::Next).is_err() {
                    self.self_test_action_error = Some("op_error".into());
                }
            }
            A::Prev => {
                if self.player.handle_op(QueueOp::Prev).is_err() {
                    self.self_test_action_error = Some("op_error".into());
                }
            }
            A::Pause => match self.player.state() {
                QueueState::Playing => {
                    if self.player.handle_op(QueueOp::PlayPause).is_err() {
                        self.self_test_action_error = Some("op_error".into());
                    }
                }
                QueueState::Paused => {}
                other => {
                    // Navigation/loading race: do not fire PlayPause into a
                    // non-playing state (Error would retry + duplicate load).
                    log::info!("self-test pause deferred state={other:?}");
                }
            },
            A::Resume => match self.player.state() {
                QueueState::Paused => {
                    if self.player.handle_op(QueueOp::PlayPause).is_err() {
                        self.self_test_action_error = Some("op_error".into());
                    }
                }
                QueueState::Playing => {
                    log::info!("self-test resume already_playing=true");
                }
                other => {
                    log::info!("self-test resume deferred state={other:?}");
                }
            },
            A::Seek(secs) => {
                if self.player.handle_op(QueueOp::Seek(secs)).is_err() {
                    self.self_test_action_error = Some("op_error".into());
                }
            }
            A::SetVolume(v) => {
                self.player.set_volume(v);
                if v > 0.0 {
                    self.last_volume = v;
                }
            }
            A::SetMuted(m) => {
                self.player.set_muted(m);
                self.muted = m;
            }
            A::StartCoverCheck => {
                self.start_self_test_cover_check();
            }
            A::RestoreAndStop => {
                self.restore_after_self_test();
            }
            A::Finalize {
                steps,
                elapsed_ms,
                cancelled,
            } => {
                self.spawn_self_test_finalize(steps, elapsed_ms, cancelled);
            }
        }
    }

    fn restore_after_self_test(&mut self) {
        let Some(snap) = self.self_test_orig_queue.take() else {
            return;
        };
        self.self_test_cover_waiting_library = false;
        if !snap.seeded {
            return;
        }
        let _ = self.player.handle_op(QueueOp::Stop);
        self.player
            .core_mut()
            .queue
            .restore(snap.items, snap.pos, snap.shuffle, snap.repeat);
        self.player.set_volume(snap.volume);
        self.player.set_muted(snap.muted);
        self.muted = snap.muted;
        self.last_volume = snap.last_volume;
    }

    fn start_self_test_cover_check(&mut self) {
        self.self_test_cover_result = None;
        if let Some(lib) = self.library.clone() {
            self.spawn_self_test_cover_check(&lib);
            return;
        }
        if self.session.is_authenticated() {
            self.self_test_cover_waiting_library = true;
            if !self.library_loading {
                self.start_library_load();
            }
            return;
        }
        self.self_test_cover_result = Some(crate::self_test::cover_check_error("no_library"));
    }

    fn spawn_self_test_cover_check(&mut self, lib: &LibraryPage) {
        let Some(cache) = self.image_cache.clone() else {
            self.self_test_cover_result =
                Some(crate::self_test::cover_check_error("cache_unavailable"));
            return;
        };
        let Some(handle) = self.handle.clone() else {
            self.self_test_cover_result =
                Some(crate::self_test::cover_check_error("runtime_unavailable"));
            return;
        };
        let tx = self.tx.clone();
        let run_id = self.self_test_run_id;
        let playlists = lib.playlists.clone();
        handle.spawn(async move {
            let mut joins = Vec::new();
            for item in playlists {
                let url = item.thumbnails.first().map(|t| t.url.clone());
                let cache2 = cache.clone();
                joins.push(tokio::spawn(async move {
                    let Some(base) = url else {
                        return crate::self_test::CoverProbeResult {
                            key: "none".into(),
                            host: "none".into(),
                            gstatic: false,
                            result: Err("no_thumbnail".into()),
                        };
                    };
                    let tiered = cache2.tiered(&base, ThumbSize::W226);
                    let key = ytm_api::image_cache::cache_key(&tiered);
                    let host = cover_url_host(&tiered);
                    let gstatic = crate::self_test::is_gstatic_host(&host);
                    let res =
                        tokio::time::timeout(Duration::from_secs(8), cache2.load(&tiered)).await;
                    let result = match res {
                        Ok(Ok(_)) => Ok(()),
                        Ok(Err(e)) => Err(format!("{e:?}")),
                        Err(_) => Err("timeout".into()),
                    };
                    crate::self_test::CoverProbeResult {
                        key: key.chars().take(12).collect(),
                        host,
                        gstatic,
                        result,
                    }
                }));
            }
            let mut results = Vec::new();
            for j in joins {
                if let Ok(r) = j.await {
                    results.push(r);
                }
            }
            let summary = crate::self_test::summarize_cover_results(&results);
            let _ = tx.send(BgMsg::SelfTestCovers { run_id, summary });
        });
    }

    fn spawn_self_test_finalize(
        &mut self,
        steps: Vec<crate::self_test::StepResult>,
        elapsed_ms: u64,
        cancelled: bool,
    ) {
        self.self_test = None;
        self.self_test_cover_waiting_library = false;
        self.self_test_finalizing = true;
        let data_dir = self.data_dir.clone();
        let tx = self.tx.clone();
        let ctx = self.ui_ctx.clone();
        let stage = crate::APP_STAGE;
        let build = crate::build_id();
        let run_id = self.self_test_run_id;
        std::thread::Builder::new()
            .name("kordwin-selftest".into())
            .spawn(move || {
                let fin = crate::self_test::finalize_self_test(
                    &data_dir, stage, &build, steps, cancelled, elapsed_ms,
                );
                log::info!(
                    "self-test finalized pass={} fail={} blocked={} zip_ok={}",
                    fin.pass_count(),
                    fin.fail_count(),
                    fin.blocked_count(),
                    fin.zip_path.is_some()
                );
                let _ = tx.send(BgMsg::SelfTestFinished {
                    run_id,
                    fin: Box::new(fin),
                });
                if let Some(c) = ctx {
                    c.request_repaint();
                }
            })
            .ok();
    }

    /// Kick off a local diagnostics bundle export on a background thread
    /// (UI thread never does the zip/disk work). Result arrives as
    /// `BgMsg::DiagExported` and is drained in `poll_background`.
    pub fn start_diag_export(&mut self) {
        if self.diag_exporting {
            return;
        }
        self.diag_exporting = true;
        self.diag_export_status = None;
        self.diag_export_path = None;
        self.diag_path_copied = false;
        self.diag_open_error = None;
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
    fn account_page(&mut self, ui: &mut egui::Ui) {
        let roles = roles_ctx(ui.ctx());
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.set_min_width(ui.available_width().clamp(360.0, 620.0));
            ui.label(
                egui::RichText::new(t(Key::AccountStateTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(6.0);
            let (label, color) = match self.session {
                SessionState::Authenticated => (t(Key::AccountStateSignedIn), roles.success),
                SessionState::Expired => (t(Key::AccountStateExpired), roles.warning),
                SessionState::Anonymous => {
                    (t(Key::AccountStateAnonymous), roles.on_surface_variant)
                }
            };
            ui.label(
                egui::RichText::new(label)
                    .font(font_id(TypeRole::HeadlineSmall, true))
                    .color(color),
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(t(Key::AccountPrivacyHint))
                    .font(font_id(TypeRole::BodyMedium, false))
                    .color(roles.on_surface_variant),
            );
            ui.add_space(10.0);
            if self.session != SessionState::Authenticated {
                let login = m3e_btn(
                    ui,
                    "account_login",
                    t(Key::LibraryLoginBtn),
                    Some(Icon::Sparkle),
                    ButtonKind::Filled,
                    false,
                    true,
                );
                if Self::activated(ui, &login) {
                    self.spawn_login_window();
                }
            }
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} · {}",
                    t(Key::StageLabelFmt).replace("{}", crate::APP_STAGE),
                    crate::version_label()
                ))
                .font(font_id(TypeRole::LabelSmall, false))
                .color(roles.on_surface_variant),
            );
        });
    }

    fn playback_page(&mut self, ui: &mut egui::Ui) {
        let reduced = self.theme.reduced_motion;
        let roles = roles_ctx(ui.ctx());
        surface_frame(ui.ctx()).show(ui, |ui| {
            ui.set_min_width(ui.available_width().clamp(360.0, 620.0));
            ui.label(
                egui::RichText::new(t(Key::PlaybackPrefsTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "{}：{}",
                    t(Key::PlaybackQualityLabel),
                    t(Key::PlaybackQualityAuto)
                ))
                .font(font_id(TypeRole::BodyMedium, false))
                .color(roles.on_surface_variant),
            );
            ui.label(
                egui::RichText::new(format!(
                    "{}：{}",
                    t(Key::PlaybackCrossfadeLabel),
                    t(Key::PlaybackCrossfadeOff)
                ))
                .font(font_id(TypeRole::BodyMedium, false))
                .color(roles.on_surface_variant),
            );
            ui.add_space(8.0);
            let core = self.player.core().clone();
            let mut shuf = core.queue.shuffle;
            if m3e_toggle(
                ui,
                "playback_shuffle",
                t(Key::PlaybackShuffleLabel),
                &mut shuf,
                true,
            ) {
                let _ = self.player.handle_op(QueueOp::Shuffle(shuf));
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t(Key::PlaybackRepeatLabel))
                    .font(font_id(TypeRole::TitleSmall, true))
                    .color(roles.on_surface),
            );
            let labels = [
                t(Key::PlaybackRepeatOff),
                t(Key::PlaybackRepeatAll),
                t(Key::PlaybackRepeatOne),
            ];
            let mut sel = match core.queue.repeat {
                kordwin_engine::queue::RepeatMode::Off => 0,
                kordwin_engine::queue::RepeatMode::All => 1,
                kordwin_engine::queue::RepeatMode::One => 2,
            };
            if button_group(
                ui,
                egui::Id::new("playback_repeat_group"),
                &labels,
                &mut sel,
                reduced,
            ) {
                let mode = match sel {
                    1 => kordwin_engine::queue::RepeatMode::All,
                    2 => kordwin_engine::queue::RepeatMode::One,
                    _ => kordwin_engine::queue::RepeatMode::Off,
                };
                let _ = self.player.handle_op(QueueOp::Repeat(mode));
            }
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(t(Key::NowPlayingVolume))
                    .font(font_id(TypeRole::TitleSmall, true))
                    .color(roles.on_surface),
            );
            let mut vol = self.player.core().volume.clamp(0.0, 1.0);
            if m3e_slider(
                ui,
                egui::Id::new("playback_volume_slider"),
                &mut vol,
                220.0,
                reduced,
            ) {
                self.player.set_volume(vol);
                if vol > 0.0 {
                    self.last_volume = vol;
                }
            }
        });
    }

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
        let reduced = self.theme.reduced_motion;
        let roles = roles_ctx(ui.ctx());
        ui.label(
            egui::RichText::new(self.status_line_text())
                .font(font_id(TypeRole::BodyMedium, false))
                .color(roles.on_surface_variant),
        );
        ui.add_space(6.0);

        surface_frame(ui.ctx()).show(ui, |ui| {
            // Mode segmented ButtonGroup (spring-reflowed selection).
            let modes = [t(Key::ModeDirect), t(Key::ModeSystem), t(Key::ModeManual)];
            let mut sel = match self.form.mode {
                ProxyMode::Direct => 0,
                ProxyMode::System => 1,
                ProxyMode::Manual => 2,
            };
            if button_group(
                ui,
                egui::Id::new("network_mode_group"),
                &modes,
                &mut sel,
                reduced,
            ) {
                self.form.mode = match sel {
                    0 => ProxyMode::Direct,
                    1 => ProxyMode::System,
                    _ => ProxyMode::Manual,
                };
                self.form.errors.clear();
            }

            if self.form.mode == ProxyMode::Manual {
                ui.add_space(6.0);
                let kinds = [
                    t(Key::ManualKindSocks5),
                    t(Key::ManualKindHttp),
                    t(Key::ManualKindHttps),
                ];
                let mut ksel = ManualKind::ALL
                    .iter()
                    .position(|k| *k == self.form.kind)
                    .unwrap_or(0);
                if button_group(
                    ui,
                    egui::Id::new("network_kind_group"),
                    &kinds,
                    &mut ksel,
                    reduced,
                ) {
                    self.form.kind = ManualKind::ALL[ksel.min(ManualKind::ALL.len() - 1)];
                    self.form.errors.clear();
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let lab = ui.label(t(Key::FieldAddress));
                    m3e_field(
                        ui,
                        "net_host",
                        &mut self.form.host,
                        "127.0.0.1",
                        190.0,
                        false,
                    )
                    .labelled_by(lab.id);
                    let plab = ui.label(t(Key::FieldPort));
                    m3e_field(ui, "net_port", &mut self.form.port, "1080", 76.0, false)
                        .labelled_by(plab.id);
                });
                if let Some(e) = self.error_for(FormField::Address) {
                    ui.label(
                        egui::RichText::new(e)
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(roles_ctx(ui.ctx()).warning),
                    );
                }
                if let Some(e) = self.error_for(FormField::Port) {
                    ui.label(
                        egui::RichText::new(e)
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(roles_ctx(ui.ctx()).warning),
                    );
                }
                if m3e_toggle(
                    ui,
                    "net_auth_on",
                    t(Key::AuthToggle),
                    &mut self.form.auth_on,
                    true,
                ) {
                    self.form.errors.clear();
                }
                if self.form.auth_on {
                    ui.horizontal(|ui| {
                        let ulab = ui.label(t(Key::FieldUsername));
                        m3e_field(
                            ui,
                            "net_user",
                            &mut self.form.username,
                            "user",
                            150.0,
                            false,
                        )
                        .labelled_by(ulab.id);
                        let pwlab = ui.label(t(Key::FieldPassword));
                        m3e_field(ui, "net_pass", &mut self.form.password, "", 150.0, true)
                            .labelled_by(pwlab.id);
                    });
                    if self.form.has_saved_credential {
                        ui.label(
                            egui::RichText::new(t(Key::SavedCredHint))
                                .font(font_id(TypeRole::BodySmall, false))
                                .color(roles_ctx(ui.ctx()).success),
                        );
                    }
                    if let Some(e) = self.error_for(FormField::Username) {
                        ui.label(
                            egui::RichText::new(e)
                                .font(font_id(TypeRole::BodySmall, false))
                                .color(roles_ctx(ui.ctx()).warning),
                        );
                    }
                }
            }

            if let Some(e) = self.error_for(FormField::General) {
                ui.label(
                    egui::RichText::new(e)
                        .font(font_id(TypeRole::BodySmall, false))
                        .color(roles_ctx(ui.ctx()).warning),
                );
            }
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let save_btn = m3e_btn(
                ui,
                "net_save",
                t(Key::BtnSaveApply),
                Some(Icon::Check),
                ButtonKind::Filled,
                false,
                !self.pending_save,
            );
            if !self.pending_save && Self::activated(ui, &save_btn) {
                self.spawn_save();
            }
            let retest_btn = m3e_btn(
                ui,
                "net_retest",
                t(Key::BtnRetest),
                Some(Icon::Sparkle),
                ButtonKind::Outlined,
                false,
                true,
            );
            if Self::activated(ui, &retest_btn) && !self.pending_save {
                self.spawn_retest();
            }
        });
        // D23-3⑥: status row sits below the buttons, never inline as a third button.
        if let Some(st) = &self.save_status {
            ui.add_space(4.0);
            let color = if st.starts_with(t(Key::SaveOk)) {
                roles_ctx(ui.ctx()).success
            } else {
                roles_ctx(ui.ctx()).warning
            };
            ui.label(
                egui::RichText::new(st)
                    .font(font_id(TypeRole::BodySmall, false))
                    .color(color),
            );
        }

        ui.add_space(8.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            let pal = roles_ctx(ui.ctx());
            ui.label(
                egui::RichText::new(t(Key::DiagTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(pal.on_surface),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.diagnostics.is_some() {
                    let copy_btn = m3e_btn(
                        ui,
                        "net_copy_diag",
                        t(Key::BtnCopyDiag),
                        Some(Icon::Download),
                        ButtonKind::Tonal,
                        false,
                        true,
                    );
                    if Self::activated(ui, &copy_btn) {
                        if let Some(rep) = &self.diagnostics {
                            let text = rep.copy_text(&self.current_config);
                            ui.ctx().copy_text(text);
                        }
                        self.copied_hint = true;
                    }
                    if self.copied_hint {
                        ui.label(
                            egui::RichText::new(t(Key::CopiedHint))
                                .font(font_id(TypeRole::BodySmall, false))
                                .color(pal.success),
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
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {} · {} · HTTP {} · {} ms",
                                tgt.name,
                                status_word,
                                code,
                                tgt.http_status
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| "-".into()),
                                tgt.total_ms
                            ))
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(pal.on_surface_variant),
                        );
                    }
                    // D23-3⑤: aggregate identical failure reasons/suggestions once.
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
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(pal.on_surface_variant),
                        );
                    }
                }
                None => {
                    ui.label(
                        egui::RichText::new(t(Key::DiagEmpty))
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(pal.on_surface_variant),
                    );
                }
            }
        });

        ui.add_space(8.0);
        surface_frame(ui.ctx()).show(ui, |ui| {
            let pal = roles_ctx(ui.ctx());
            ui.label(
                egui::RichText::new(t(Key::RulesTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(pal.on_surface),
            );
            ui.label(
                egui::RichText::new(t(Key::RulesDefaultNote))
                    .font(font_id(TypeRole::BodySmall, false))
                    .color(pal.on_surface_variant),
            );
            if self.form.has_direct_rule() {
                ui.label(
                    egui::RichText::new(t(Key::DirectRuleRisk))
                        .font(font_id(TypeRole::BodySmall, true))
                        .color(pal.warning),
                );
            }
            let mut remove_idx = None;
            for (i, rule) in self.form.rules.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&rule.pattern)
                            .font(font_id(TypeRole::BodyMedium, false))
                            .color(pal.on_surface),
                    );
                    let action = if rule.action == RuleAction::Direct {
                        t(Key::RuleDirect)
                    } else {
                        t(Key::RuleProxy)
                    };
                    ui.label(
                        egui::RichText::new(action)
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(pal.on_surface_variant),
                    );
                    let del = m3e_btn(
                        ui,
                        &format!("rule_del_{i}"),
                        t(Key::RuleDelete),
                        Some(Icon::Close),
                        ButtonKind::Text,
                        false,
                        true,
                    );
                    if Self::activated(ui, &del) {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                self.form.rules.remove(i);
            }
            ui.horizontal(|ui| {
                m3e_field(
                    ui,
                    "rule_pattern",
                    &mut self.form.rule_input,
                    t(Key::RulePatternHint),
                    190.0,
                    false,
                );
                let mut action = self.form.rule_action == RuleAction::Direct;
                if m3e_toggle(ui, "rule_direct", t(Key::RuleDirect), &mut action, true) {
                    self.form.rule_action = if action {
                        RuleAction::Direct
                    } else {
                        RuleAction::Proxy
                    };
                }
                let add = m3e_btn(
                    ui,
                    "rule_add",
                    t(Key::RuleAdd),
                    Some(Icon::Plus),
                    ButtonKind::Tonal,
                    false,
                    true,
                );
                if Self::activated(ui, &add) {
                    self.form.add_rule();
                }
            });
        });

        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(t(Key::NetworkBottomNote))
                .font(font_id(TypeRole::BodySmall, false))
                .color(roles_ctx(ui.ctx()).on_surface_variant),
        );
    }

    // ---------------- P2-R2: page renderers (Explore / Search / Detail / Library) ----------------

    fn render_explore(&mut self, ui: &mut egui::Ui) {
        if let Some(cat) = self.explore.category.clone() {
            self.render_explore_category(ui, &cat);
            return;
        }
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

    /// Explore category view (P7-F1c): back + title + category grid or content
    /// sections, reusing the existing M3E cards/shelves (no new visual system).
    fn render_explore_category(&mut self, ui: &mut egui::Ui, cat: &ExploreCategoryView) {
        let roles = roles_ctx(ui.ctx());
        let reduced = self.theme.reduced_motion;
        ui.horizontal(|ui| {
            let back = m3e_btn(
                ui,
                "explore_cat_back",
                t(Key::NowPlayingBack),
                Some(Icon::Prev),
                ButtonKind::Text,
                false,
                true,
            );
            if Self::activated(ui, &back) {
                self.explore_category_back();
                ui.ctx().request_repaint();
            }
            ui.label(
                egui::RichText::new(&cat.title)
                    .font(font_id(TypeRole::HeadlineMedium, true))
                    .color(roles.on_surface),
            );
        });
        ui.add_space(8.0);
        if let Some(err) = cat.error.clone() {
            self.render_error_state(
                ui,
                t(Key::PageLoadFailed),
                t(Key::ExploreErrorBody),
                t(Key::ExploreErrorNext),
                Some(err),
                Some(RetryAction::ExploreCategory),
            );
            return;
        }
        let Some(page) = cat.page.clone() else {
            if cat.loading {
                loading_block(ui, t(Key::ExploreLoading));
            } else {
                StateBlock::empty(t(Key::ExploreEmptyTitle), t(Key::ExploreEmptyHint))
                    .show(ui, |_| {});
            }
            return;
        };
        if page.sections.is_empty() {
            StateBlock::empty(t(Key::ExploreEmptyTitle), t(Key::ExploreEmptyHint)).show(ui, |_| {});
            return;
        }
        for sec in &page.sections {
            ui.add_space(6.0);
            if !sec.title.trim().is_empty() {
                ui.label(
                    egui::RichText::new(&sec.title)
                        .font(font_id(TypeRole::TitleLarge, true))
                        .color(roles.on_surface),
                );
                ui.add_space(4.0);
            }
            match sec.shelf_kind {
                ytm_api::ShelfKind::Grid => {
                    let mut clicked: Option<TrackItem> = None;
                    egui::ScrollArea::horizontal()
                        .id_salt(("explore_cat_grid", &cat.browse_id, &sec.title))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (i, item) in sec.items.iter().enumerate() {
                                    let id = egui::Id::new((
                                        "explore_cat_card",
                                        &cat.browse_id,
                                        &sec.title,
                                        i,
                                    ));
                                    if self.media_card(
                                        ui,
                                        id,
                                        item,
                                        egui::vec2(150.0, 154.0),
                                        72.0,
                                        8,
                                        false,
                                        reduced,
                                    ) {
                                        clicked = Some(item.clone());
                                    }
                                }
                            });
                        });
                    if let Some(item) = clicked {
                        self.open_item(&item);
                    }
                }
                _ => self.render_shelf(ui, &sec.title, &sec.items),
            }
        }
    }

    fn render_shelf(&mut self, ui: &mut egui::Ui, title: &str, items: &[TrackItem]) {
        let reduced = self.theme.reduced_motion;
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
        let frame = egui::Frame::new()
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
            });
        let resp = frame.inner.inner;
        if resp.has_focus() {
            kordwin_ui_kit::components::common::paint_focus(
                ui.painter(),
                frame.response.rect,
                kordwin_ui_kit::shape::ShapeKind::Capsule,
                &roles,
                ui.ctx().pixels_per_point(),
            );
        }
        if resp.changed() {
            let q = self.search.input.trim().to_string();
            self.search.debounce_at = if q.is_empty() {
                None
            } else {
                Some(Instant::now() + std::time::Duration::from_millis(300))
            };
        }
        // Enter submits immediately on the Search page (no waiting for debounce).
        if (resp.has_focus() || resp.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            let q = self.search.input.trim().to_string();
            if !q.is_empty() {
                self.search.debounce_at = None;
                self.start_search_load(q);
            }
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
            let mut open = false;
            let row_w = ui.available_width().min(760.0);
            let top_id = egui::Id::new("search_top_result");
            let resp = card(ui, top_id, egui::vec2(row_w, 76.0), false, reduced, |ui| {
                ui.horizontal_centered(|ui| {
                    self.cover_ui(
                        ui,
                        top.thumbnails.first().map(|x| x.url.as_str()),
                        ThumbSize::W60,
                        40.0,
                    );
                    let display = truncate_chars(&top.title, 28);
                    let tb = Self::card_title_button(
                        ui,
                        top_id.with("title"),
                        &top.title,
                        &display,
                        (ui.available_width() - 220.0).max(120.0),
                        reduced,
                    );
                    if Self::activated(ui, &tb) {
                        open = true;
                    }
                    let sub = truncate_chars(&top.subtitle_text(), 28);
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
                self.open_item(top);
            }
            ui.add_space(4.0);
        }
        // P7-F1d: show albums/artists/playlists before the long songs/videos
        // lists so a query like H3M exposes its album card without scrolling.
        self.render_search_section(ui, t(Key::AlbumsSection), &res.albums);
        self.render_search_section(ui, t(Key::ArtistsSection), &res.artists);
        self.render_search_section(ui, t(Key::PlaylistsSection), &res.playlists);
        self.render_search_section(ui, t(Key::SongsSection), &res.songs);
        self.render_search_section(ui, t(Key::VideosSection), &res.videos);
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

    fn play_all_tracks(&mut self, tracks: &[TrackItem]) {
        let refs: Vec<TrackRef> = tracks.iter().filter_map(track_ref_from_item).collect();
        if refs.is_empty() {
            return;
        }
        let _ = self.player.handle_op(QueueOp::Enqueue(refs));
        let idx = self.player.core().queue.len().saturating_sub(
            tracks
                .iter()
                .filter(|t| track_ref_from_item(t).is_some())
                .count(),
        );
        let _ = self.player.handle_op(QueueOp::Play { index: Some(idx) });
        if let Some(first) = tracks.iter().find(|t| t.video_id.is_some()) {
            if let Some(vid) = &first.video_id {
                self.start_lyrics_load(vid);
            }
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
        let reduced = self.theme.reduced_motion;
        let roles = roles_ctx(ui.ctx());
        ui.horizontal(|ui| {
            let back = m3e_btn(
                ui,
                "detail_back",
                t(Key::NowPlayingBack),
                Some(Icon::Prev),
                ButtonKind::Text,
                false,
                true,
            );
            if Self::activated(ui, &back) && !self.state.back() {
                self.state.navigate(Route::Library);
            }
        });
        ui.add_space(4.0);
        match data {
            DetailData::Album(a) => {
                let (play_clicked, shuffle_clicked) = surface_frame(ui.ctx())
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            self.cover_ui(
                                ui,
                                a.thumbnails.first().map(|x| x.url.as_str()),
                                ThumbSize::W544,
                                220.0,
                            );
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&a.title)
                                        .font(font_id(TypeRole::HeadlineMedium, true))
                                        .color(roles.on_surface),
                                );
                                ui.label(
                                    egui::RichText::new(format!("{} · {}", a.artist, a.subtitle))
                                        .font(font_id(TypeRole::TitleSmall, false))
                                        .color(roles.on_surface_variant),
                                );
                                ui.label(
                                    egui::RichText::new(fmt_n(
                                        t(Key::TrackCountFmt),
                                        &[&a.track_count.to_string()],
                                    ))
                                    .font(font_id(TypeRole::LabelMedium, false))
                                    .color(roles.on_surface_variant),
                                );
                                ui.add_space(10.0);
                                let mut open = false;
                                let items = [t(Key::DetailShuffle)];
                                match split_button(
                                    ui,
                                    egui::Id::new("detail_album_play"),
                                    t(Key::DetailPlayAll),
                                    &items,
                                    &mut open,
                                    reduced,
                                ) {
                                    SplitButtonAction::Primary => (true, false),
                                    SplitButtonAction::Item(0) => (false, true),
                                    _ => (false, false),
                                }
                            })
                            .inner
                        })
                        .inner
                    })
                    .inner;
                if play_clicked {
                    self.play_all_tracks(&a.tracks);
                    self.state.navigate(Route::NowPlaying);
                }
                if shuffle_clicked {
                    let _ = self.player.handle_op(QueueOp::Shuffle(true));
                    self.play_all_tracks(&a.tracks);
                    self.state.navigate(Route::NowPlaying);
                }
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(t(Key::DetailTracks))
                        .font(font_id(TypeRole::TitleLarge, true))
                        .color(roles.on_surface),
                );
                self.render_virtual_tracks(ui, &a.tracks);
            }
            DetailData::Playlist(p) => {
                let (play_clicked, shuffle_clicked) = surface_frame(ui.ctx())
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            self.cover_ui(
                                ui,
                                p.thumbnails.first().map(|x| x.url.as_str()),
                                ThumbSize::W544,
                                220.0,
                            );
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&p.title)
                                        .font(font_id(TypeRole::HeadlineMedium, true))
                                        .color(roles.on_surface),
                                );
                                ui.label(
                                    egui::RichText::new(&p.subtitle)
                                        .font(font_id(TypeRole::TitleSmall, false))
                                        .color(roles.on_surface_variant),
                                );
                                ui.label(
                                    egui::RichText::new(fmt_n(
                                        t(Key::TrackCountFmt),
                                        &[&p.track_count.to_string()],
                                    ))
                                    .font(font_id(TypeRole::LabelMedium, false))
                                    .color(roles.on_surface_variant),
                                );
                                ui.add_space(10.0);
                                let mut open = false;
                                let items = [t(Key::DetailShuffle)];
                                match split_button(
                                    ui,
                                    egui::Id::new("detail_playlist_play"),
                                    t(Key::DetailPlayAll),
                                    &items,
                                    &mut open,
                                    reduced,
                                ) {
                                    SplitButtonAction::Primary => (true, false),
                                    SplitButtonAction::Item(0) => (false, true),
                                    _ => (false, false),
                                }
                            })
                            .inner
                        })
                        .inner
                    })
                    .inner;
                if play_clicked {
                    self.play_all_tracks(&p.tracks);
                    self.state.navigate(Route::NowPlaying);
                }
                if shuffle_clicked {
                    let _ = self.player.handle_op(QueueOp::Shuffle(true));
                    self.play_all_tracks(&p.tracks);
                    self.state.navigate(Route::NowPlaying);
                }
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(t(Key::DetailTracks))
                        .font(font_id(TypeRole::TitleLarge, true))
                        .color(roles.on_surface),
                );
                self.render_virtual_tracks(ui, &p.tracks);
            }
            DetailData::Artist(a) => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        self.cover_ui(
                            ui,
                            a.thumbnails.first().map(|x| x.url.as_str()),
                            ThumbSize::W544,
                            180.0,
                        );
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(&a.name)
                                .font(font_id(TypeRole::HeadlineLarge, true))
                                .color(roles.on_surface),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(t(Key::DetailArtistTop))
                        .font(font_id(TypeRole::TitleLarge, true))
                        .color(roles.on_surface),
                );
                self.render_virtual_tracks(ui, &a.top_songs);
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(t(Key::DetailAlbums))
                        .font(font_id(TypeRole::TitleLarge, true))
                        .color(roles.on_surface),
                );
                self.render_inline_shelf(ui, &a.albums);
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(t(Key::DetailSingles))
                        .font(font_id(TypeRole::TitleLarge, true))
                        .color(roles.on_surface),
                );
                self.render_inline_shelf(ui, &a.singles);
            }
            DetailData::Track(td) => {
                let mut play_now = false;
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        self.cover_ui(
                            ui,
                            td.thumbnails.first().map(|x| x.url.as_str()),
                            ThumbSize::W544,
                            180.0,
                        );
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            let title = if td.title.trim().is_empty() {
                                td.video_id.as_str()
                            } else {
                                td.title.as_str()
                            };
                            ui.label(
                                egui::RichText::new(title)
                                    .font(font_id(TypeRole::HeadlineMedium, true))
                                    .color(roles.on_surface),
                            );
                            if !td.artists.trim().is_empty() {
                                ui.label(
                                    egui::RichText::new(&td.artists)
                                        .font(font_id(TypeRole::TitleSmall, false))
                                        .color(roles.on_surface_variant),
                                );
                            }
                            if let Some(d) = td.duration_secs {
                                ui.label(
                                    egui::RichText::new(format!("{}:{:02}", d / 60, d % 60))
                                        .font(font_id(TypeRole::LabelMedium, false))
                                        .color(roles.on_surface_variant),
                                );
                            }
                            ui.add_space(8.0);
                            let play = m3e_btn(
                                ui,
                                "detail_track_play",
                                t(Key::DetailPlayAll),
                                Some(Icon::Play),
                                ButtonKind::Filled,
                                false,
                                true,
                            );
                            if Self::activated(ui, &play) {
                                play_now = true;
                            }
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(track_detail_hint())
                                    .font(font_id(TypeRole::BodySmall, false))
                                    .color(roles.on_surface_variant),
                            );
                        });
                    });
                });
                if play_now && !td.video_id.is_empty() {
                    let title = if td.title.trim().is_empty() {
                        td.video_id.clone()
                    } else {
                        td.title.clone()
                    };
                    let thumb = td.thumbnails.first().map(|x| x.url.clone());
                    self.play_track_now(
                        TrackRef::new(&td.video_id, &title, &td.artists, td.duration_secs)
                            .with_thumb(thumb),
                    );
                    self.state.navigate(Route::NowPlaying);
                }
            }
        }
    }

    fn render_inline_shelf(&mut self, ui: &mut egui::Ui, items: &[TrackItem]) {
        let reduced = self.theme.reduced_motion;
        if items.is_empty() {
            ui.label(
                egui::RichText::new(t(Key::DetailEmptyHint))
                    .font(font_id(TypeRole::BodySmall, false))
                    .color(roles_ctx(ui.ctx()).on_surface_variant),
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, item) in items.iter().take(10).enumerate() {
                let resp = card(
                    ui,
                    egui::Id::new(("detail_shelf_item", i)),
                    egui::vec2(210.0, 68.0),
                    false,
                    reduced,
                    |ui| {
                        ui.label(
                            egui::RichText::new(truncate_chars(&item.title, 18))
                                .font(font_id(TypeRole::TitleSmall, true))
                                .color(roles_ctx(ui.ctx()).on_surface),
                        );
                        ui.label(
                            egui::RichText::new(truncate_chars(&item.subtitle_text(), 22))
                                .font(font_id(TypeRole::BodySmall, false))
                                .color(roles_ctx(ui.ctx()).on_surface_variant),
                        );
                    },
                );
                if Self::activated(ui, &resp) {
                    self.open_item(item);
                }
            }
        });
    }

    /// P2-E: virtualized track list using show_rows (only visible rows are built).
    /// R3: M3E card rows with state-layer hover and selected (now playing) morph.
    fn render_virtual_tracks(&mut self, ui: &mut egui::Ui, tracks: &[TrackItem]) {
        if tracks.is_empty() {
            StateBlock::empty(t(Key::DetailEmptyTitle), t(Key::DetailEmptyHint)).show(ui, |_| {});
            return;
        }
        let frame_start = Instant::now();
        let row_h = 60.0;
        let n = tracks.len();
        let reduced = self.theme.reduced_motion;
        let current = self
            .player
            .core()
            .queue
            .current()
            .map(|c| c.video_id.clone());
        let mut activate: Option<TrackItem> = None;
        egui::ScrollArea::vertical()
            .id_salt(("tracks", n))
            .max_height(480.0)
            .show_rows(ui, row_h, n, |ui, row_range| {
                for i in row_range {
                    let item = tracks[i].clone();
                    let item_id = item.video_id.clone().unwrap_or_default();
                    let selected =
                        current.as_deref() == Some(item_id.as_str()) && !item_id.is_empty();
                    let width = ui.available_width().max(280.0);
                    let roles = roles_ctx(ui.ctx());
                    let resp = card(
                        ui,
                        egui::Id::new(("track_row", n, i)),
                        egui::vec2(width, row_h - 4.0),
                        selected,
                        reduced,
                        |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{:>2}", i + 1))
                                        .font(font_id(TypeRole::LabelSmall, false))
                                        .color(roles.on_surface_variant),
                                );
                                ui.label(
                                    egui::RichText::new(truncate_chars(&item.title, 28))
                                        .font(font_id(TypeRole::TitleSmall, selected))
                                        .color(if selected {
                                            roles.on_secondary_container
                                        } else {
                                            roles.on_surface
                                        }),
                                );
                                ui.label(
                                    egui::RichText::new(truncate_chars(&item.subtitle_text(), 20))
                                        .font(font_id(TypeRole::BodySmall, false))
                                        .color(if selected {
                                            roles.on_secondary_container
                                        } else {
                                            roles.on_surface_variant
                                        }),
                                );
                                if let Some(d) = item.duration_secs {
                                    ui.label(
                                        egui::RichText::new(format!("{}:{:02}", d / 60, d % 60))
                                            .font(font_id(TypeRole::LabelSmall, false))
                                            .color(roles.on_surface_variant),
                                    );
                                }
                            });
                        },
                    );
                    if Self::activated(ui, &resp) {
                        activate = Some(item);
                    }
                }
            });
        if let Some(item) = activate {
            self.open_item(&item);
        }
        let ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        self.last_list_frame_ms = Some(ms);
    }

    fn render_library(&mut self, ui: &mut egui::Ui) {
        let roles = roles_ctx(ui.ctx());
        ui.label(
            egui::RichText::new(t(Key::PageLibraryTitle))
                .font(font_id(TypeRole::HeadlineMedium, true))
                .color(roles.on_surface),
        );
        ui.add_space(10.0);

        match self.session {
            SessionState::Anonymous => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().clamp(360.0, 560.0));
                    ui.label(
                        egui::RichText::new(t(Key::LibraryLoginTitle))
                            .font(font_id(TypeRole::HeadlineSmall, true))
                            .color(roles.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(real_login_body())
                            .font(font_id(TypeRole::BodyMedium, false))
                            .color(roles.on_surface_variant),
                    );
                    ui.add_space(10.0);
                    let login = m3e_btn(
                        ui,
                        "lib_login",
                        t(Key::LibraryLoginBtn),
                        Some(Icon::Sparkle),
                        ButtonKind::Filled,
                        false,
                        true,
                    );
                    if Self::activated(ui, &login) {
                        self.spawn_login_window();
                    }
                });
            }
            SessionState::Expired => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width().clamp(360.0, 620.0));
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(t(Key::SessionExpiredBar))
                                .font(font_id(TypeRole::TitleMedium, true))
                                .color(roles.warning),
                        );
                        let relogin = m3e_btn(
                            ui,
                            "lib_relogin",
                            t(Key::ReloginBtn),
                            Some(Icon::Import),
                            ButtonKind::Tonal,
                            false,
                            true,
                        );
                        if Self::activated(ui, &relogin) {
                            self.spawn_login_window();
                        }
                    });
                    ui.label(
                        egui::RichText::new(real_login_body())
                            .font(font_id(TypeRole::BodySmall, false))
                            .color(roles.on_surface_variant),
                    );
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
        egui::ScrollArea::vertical()
            .id_salt("library_page_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.render_library_page_inner(ui, page);
            });
    }

    fn render_library_page_inner(&mut self, ui: &mut egui::Ui, page: &LibraryPage) {
        let reduced = self.theme.reduced_motion;
        let roles = roles_ctx(ui.ctx());
        if page.playlists.is_empty() && page.liked_songs.is_empty() {
            StateBlock::empty(t(Key::LibraryEmpty), t(Key::LibraryEmptyHint)).show(ui, |_| {});
            return;
        }
        // Clone rows out of `self` so click handlers can mutate the shell.
        let playlists = page.playlists.clone();
        let liked = page.liked_songs.clone();
        if !playlists.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t(Key::LibraryPlaylistsTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(4.0);
            let mut open_playlist: Option<String> = None;
            egui::ScrollArea::horizontal()
                .id_salt("library_playlists")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (i, it) in playlists.iter().enumerate() {
                            let card_id = egui::Id::new(("lib_playlist_card", i));
                            let mut open = false;
                            let resp = card(
                                ui,
                                card_id,
                                egui::vec2(210.0, 268.0),
                                false,
                                reduced,
                                |ui| {
                                    ui.vertical(|ui| {
                                        let thumb = it.thumbnails.first().map(|x| x.url.as_str());
                                        if thumb.is_some() {
                                            self.cover_ui(ui, thumb, ThumbSize::W226, 174.0);
                                        } else {
                                            icon_placeholder(ui, Icon::Library, 174.0);
                                        }
                                        ui.add_space(4.0);
                                        let display = truncate_chars(&it.title, 22);
                                        let tb = Self::card_title_button(
                                            ui,
                                            card_id.with("title"),
                                            &it.title,
                                            &display,
                                            174.0,
                                            reduced,
                                        );
                                        if Self::activated(ui, &tb) {
                                            open = true;
                                        }
                                        ui.label(
                                            egui::RichText::new(truncate_chars(
                                                &it.subtitle_text(),
                                                24,
                                            ))
                                            .font(font_id(TypeRole::BodySmall, false))
                                            .color(roles.on_surface_variant),
                                        );
                                    });
                                },
                            );
                            if open || Self::activated(ui, &resp) {
                                if let Some(bid) = it.browse_id.clone() {
                                    open_playlist = Some(bid);
                                }
                            }
                        }
                    });
                });
            if let Some(bid) = open_playlist {
                self.state
                    .navigate(Route::Detail(crate::shell::DetailKind::Playlist, bid));
            }
        }
        if !liked.is_empty() {
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(t(Key::LibraryLikedTitle))
                    .font(font_id(TypeRole::TitleLarge, true))
                    .color(roles.on_surface),
            );
            ui.add_space(4.0);
            let rows = liked.len();
            let current = self
                .player
                .core()
                .queue
                .current()
                .map(|c| c.video_id.clone());
            let mut activate: Option<TrackItem> = None;
            let width = ui.available_width().max(300.0);
            let draw_row =
                |this: &mut Self, ui: &mut egui::Ui, i: usize, activate: &mut Option<TrackItem>| {
                    let it = liked[i].clone();
                    let item_id = it.video_id.clone().unwrap_or_default();
                    let selected =
                        current.as_deref() == Some(item_id.as_str()) && !item_id.is_empty();
                    let resp = card(
                        ui,
                        egui::Id::new(("lib_liked_row", rows, i)),
                        egui::vec2(width, 54.0),
                        selected,
                        reduced,
                        |ui| {
                            ui.horizontal_centered(|ui| {
                                let thumb = it.thumbnails.first().map(|x| x.url.as_str());
                                this.cover_ui(ui, thumb, ThumbSize::W60, 32.0);
                                ui.label(
                                    egui::RichText::new(truncate_chars(&it.title, 30))
                                        .font(font_id(TypeRole::TitleSmall, selected))
                                        .color(if selected {
                                            roles.on_secondary_container
                                        } else {
                                            roles.on_surface
                                        }),
                                );
                                let artists = it.artists.join(", ");
                                ui.label(
                                    egui::RichText::new(truncate_chars(&artists, 22))
                                        .font(font_id(TypeRole::BodySmall, false))
                                        .color(if selected {
                                            roles.on_secondary_container
                                        } else {
                                            roles.on_surface_variant
                                        }),
                                );
                            });
                        },
                    );
                    if Self::activated(ui, &resp) {
                        *activate = Some(it);
                    }
                };
            if rows <= 30 {
                egui::ScrollArea::vertical()
                    .id_salt("library_liked")
                    .max_height(380.0)
                    .show(ui, |ui| {
                        for i in 0..rows {
                            draw_row(self, ui, i, &mut activate);
                        }
                    });
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("library_liked")
                    .max_height(380.0)
                    .show_rows(ui, 60.0, rows, |ui, range| {
                        for i in range {
                            draw_row(self, ui, i, &mut activate);
                        }
                    });
            }
            if let Some(it) = activate {
                if let Some(tr) = track_ref_from_item(&it) {
                    self.play_track_now(tr);
                }
            }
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

    /// Right-side queue drawer (M3E card rows + jump; width driven by Spatial Spring).
    fn render_queue_drawer(&mut self, ctx: &egui::Context, top: f32) {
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
        let reduced = self.theme.reduced_motion;
        let (items, cur) = {
            let core = self.player.core();
            (core.queue.items.clone(), core.queue.pos)
        };
        let mut jump: Option<usize> = None;
        let mut close = false;
        let screen = ctx.screen_rect();
        let panel_w = (280.0 * tq).max(1.0);
        let origin = egui::pos2(0.0, top);
        egui::Area::new(egui::Id::new("queue_drawer_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(origin)
            .interactable(true)
            .show(ctx, |ui| {
                let full = egui::Rect::from_min_max(origin, screen.max);
                let scrim = kordwin_ui_kit::components::common::with_alpha(roles.scrim, tq * 0.36);
                let scrim_resp = ui.interact(
                    full,
                    egui::Id::new("queue_drawer_scrim"),
                    egui::Sense::click(),
                );
                ui.painter().rect_filled(full, 0.0, scrim);
                if scrim_resp.clicked() {
                    close = true;
                }
                let panel = egui::Rect::from_min_max(
                    egui::pos2(screen.max.x - panel_w, origin.y),
                    screen.max,
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(panel)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child.set_clip_rect(panel);
                egui::Frame::new()
                    .fill(roles.surface_container_low)
                    .corner_radius(egui::CornerRadius {
                        nw: 24,
                        sw: 24,
                        ne: 0,
                        se: 0,
                    })
                    .inner_margin(egui::Margin::symmetric(14, 16))
                    .show(&mut child, |ui| {
                        ui.set_min_size(panel.size());
                        ui.label(
                            egui::RichText::new(t(Key::QueueDrawerTitle))
                                .font(font_id(TypeRole::TitleLarge, true))
                                .color(roles.on_surface),
                        );
                        ui.add_space(6.0);
                        if items.is_empty() {
                            StateBlock::empty(t(Key::PlaybackEmptyTitle), t(Key::QueueEmpty))
                                .show(ui, |_| {});
                            return;
                        }
                        let width = ui.available_width().max(200.0);
                        egui::ScrollArea::vertical()
                            .id_salt("queue_drawer_list")
                            .show_rows(ui, 46.0, items.len(), |ui, range| {
                                for i in range {
                                    let it = &items[i];
                                    let selected = Some(i) == cur;
                                    let marker = if selected { "▶ " } else { "" };
                                    let label = format!("{marker}{} · {}", it.title, it.artists);
                                    let resp = card(
                                        ui,
                                        egui::Id::new(("queue_drawer_row", i)),
                                        egui::vec2(width, 54.0),
                                        selected,
                                        reduced,
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(label)
                                                    .font(font_id(TypeRole::LabelLarge, selected))
                                                    .color(if selected {
                                                        roles.on_secondary_container
                                                    } else {
                                                        roles.on_surface
                                                    }),
                                            );
                                        },
                                    );
                                    if Self::activated(ui, &resp) {
                                        jump = Some(i);
                                    }
                                }
                            });
                    });
            });
        if close {
            self.queue_open = false;
        }
        if let Some(i) = jump {
            let _ = self.player.handle_op(QueueOp::Play { index: Some(i) });
        }
    }

    /// Immersive M3E now-playing page: tonal dynamic background, 544 cover,
    /// Emphasized typography, large Wavy Progress, repeat/shuffle ButtonGroup,
    /// volume, favorite/add-to-queue, lyrics card (current line highlight +
    /// Spatial Spring scroll) and queue list. Three states: idle/loading/error/playing.
    fn render_now_playing(&mut self, ui: &mut egui::Ui) {
        let reduced = self.theme.reduced_motion;
        let roles = roles_ctx(ui.ctx());
        ui.horizontal(|ui| {
            let back = m3e_btn(
                ui,
                "np_back",
                t(Key::NowPlayingBack),
                Some(Icon::Prev),
                ButtonKind::Text,
                false,
                true,
            );
            if Self::activated(ui, &back) && !self.state.back() {
                self.state.navigate(Route::Home);
            }
            ui.label(
                egui::RichText::new(t(Key::PageNowPlayingTitle))
                    .font(font_id(TypeRole::HeadlineMedium, true))
                    .color(roles.on_surface),
            );
        });
        ui.add_space(8.0);
        let core = self.player.core().clone();
        let state = core.state;
        let current = core.queue.current().cloned();

        match state {
            QueueState::Idle | QueueState::Stopped => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    StateBlock::empty(t(Key::PlaybackEmptyTitle), t(Key::NowPlayingEmptyHint))
                        .body(ui, |_| {});
                });
            }
            QueueState::Loading | QueueState::Buffering => {
                surface_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        loading_indicator(ui, egui::Id::new("np_loading_morph"), 56.0, reduced);
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(t(Key::PlaybackLoading))
                                .font(font_id(TypeRole::TitleMedium, true))
                                .color(roles.on_surface),
                        );
                        if let Some(track) = &current {
                            ui.add_space(8.0);
                            self.cover_ui(ui, track.thumb_url.as_deref(), ThumbSize::W544, 260.0);
                            ui.label(
                                egui::RichText::new(&track.title)
                                    .font(font_id(TypeRole::TitleLarge, true))
                                    .color(roles.on_surface),
                            );
                            ui.label(
                                egui::RichText::new(&track.artists)
                                    .font(font_id(TypeRole::BodyMedium, false))
                                    .color(roles.on_surface_variant),
                            );
                        }
                    });
                });
            }
            QueueState::Error => {
                let detail_err = core.last_error().map(|s| s.to_string());
                surface_frame(ui.ctx()).show(ui, |ui| {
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
                            let r = m3e_btn(
                                ui,
                                "np_retry",
                                t(Key::PlaybackRetry),
                                Some(Icon::Play),
                                ButtonKind::Filled,
                                false,
                                true,
                            );
                            if Self::activated(ui, &r) {
                                retry = true;
                            }
                            let s = m3e_btn(
                                ui,
                                "np_open_net",
                                t(Key::PlaybackOpenNetSettings),
                                Some(Icon::Settings),
                                ButtonKind::Outlined,
                                false,
                                true,
                            );
                            if Self::activated(ui, &s) {
                                open_settings = true;
                            }
                        });
                    });
                    if retry {
                        match self.player.retry() {
                            Ok(()) => log::info!("player retry requested backend_reset=true"),
                            Err(e) => log::warn!("player retry rejected: {e}"),
                        }
                    }
                    if open_settings {
                        self.state.navigate(Route::Settings(SettingsTab::Network));
                    }
                });
            }
            QueueState::Playing | QueueState::Paused => {
                let playing = state == QueueState::Playing;
                let dur = current
                    .as_ref()
                    .and_then(|t| t.duration_secs.map(f64::from));
                let (pos, dur) = self.player.backend_position_dur(dur);
                let frac = if dur > 0.0 {
                    (pos / dur).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                egui::ScrollArea::vertical()
                    .id_salt("now_playing_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let compact = ui.available_width() < 760.0;
                        let narrow = ui.available_width() < 560.0;
                        let short_viewport = ui.ctx().screen_rect().height() < 700.0;
                        let avail_h = ui.available_height();
                        let cover = if short_viewport && compact {
                            88.0
                        } else if short_viewport {
                            120.0
                        } else if compact && !narrow {
                            140.0
                        } else if avail_h < 420.0 {
                            160.0
                        } else if avail_h < 560.0 {
                            220.0
                        } else {
                            300.0
                        };
                        surface_frame(ui.ctx()).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            let draw_cover = |this: &mut Self, ui: &mut egui::Ui| {
                                if let Some(track) = &current {
                                    this.cover_ui(
                                        ui,
                                        track.thumb_url.as_deref(),
                                        ThumbSize::W544,
                                        cover,
                                    );
                                }
                            };
                            let draw_info = |this: &mut Self, ui: &mut egui::Ui| {
                                if let Some(track) = &current {
                                    ui.label(
                                        egui::RichText::new(&track.title)
                                            .font(font_id(TypeRole::DisplaySmall, true))
                                            .color(roles.on_surface),
                                    );
                                    ui.label(
                                        egui::RichText::new(&track.artists)
                                            .font(font_id(TypeRole::TitleMedium, false))
                                            .color(roles.on_surface_variant),
                                    );
                                }
                                ui.add_space(6.0);
                                let wave_w = ui.available_width().clamp(240.0, 620.0);
                                if let Some(v) = wavy_progress(
                                    ui,
                                    egui::Id::new("np_wavy_big"),
                                    frac,
                                    playing,
                                    reduced,
                                    wave_w,
                                    Some(dur),
                                ) {
                                    if dur > 0.0 {
                                        let _ =
                                            this.player.handle_op(QueueOp::Seek(v as f64 * dur));
                                    }
                                }
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(fmt_secs(pos))
                                            .font(font_id(TypeRole::LabelSmall, false))
                                            .color(roles.on_surface_variant),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("/ {}", fmt_secs(dur)))
                                            .font(font_id(TypeRole::LabelSmall, false))
                                            .color(roles.on_surface_variant),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {}",
                                            t(Key::NowPlayingQuality),
                                            t(Key::PlaybackQualityAuto)
                                        ))
                                        .font(font_id(TypeRole::LabelSmall, false))
                                        .color(roles.on_surface_variant),
                                    );
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let prev_id = egui::Id::new("np_prev");
                                    let prev = icon_button(
                                        ui,
                                        prev_id,
                                        Icon::Prev,
                                        false,
                                        true,
                                        reduced,
                                        48.0,
                                    );
                                    Self::nav_labeled(ui, &prev, t(Key::PlayerPrev), true);
                                    if Self::activated(ui, &prev) {
                                        let _ = this.player.handle_op(QueueOp::Prev);
                                    }
                                    let (pp_icon, pp_label) = if playing {
                                        (Icon::Pause, "⏸")
                                    } else {
                                        (Icon::Play, "▶")
                                    };
                                    let pp_id = egui::Id::new("np_play_pause");
                                    let pp =
                                        icon_button(ui, pp_id, pp_icon, true, true, reduced, 60.0);
                                    Self::nav_labeled(ui, &pp, t(Key::PlayerPlayPause), true);
                                    let _ = pp_label;
                                    if Self::activated(ui, &pp) {
                                        let _ = this.player.handle_op(QueueOp::PlayPause);
                                    }
                                    let next_id = egui::Id::new("np_next");
                                    let next = icon_button(
                                        ui,
                                        next_id,
                                        Icon::Next,
                                        false,
                                        true,
                                        reduced,
                                        48.0,
                                    );
                                    Self::nav_labeled(ui, &next, t(Key::PlayerNext), true);
                                    if Self::activated(ui, &next) {
                                        let _ = this.player.handle_op(QueueOp::Next);
                                    }
                                });
                                ui.add_space(6.0);
                                // Repeat mode ButtonGroup + shuffle toggle.
                                ui.horizontal_wrapped(|ui| {
                                    let repeat_labels = [
                                        t(Key::PlaybackRepeatOff),
                                        t(Key::PlaybackRepeatAll),
                                        t(Key::PlaybackRepeatOne),
                                    ];
                                    let mut rsel = match core.queue.repeat {
                                        kordwin_engine::queue::RepeatMode::Off => 0,
                                        kordwin_engine::queue::RepeatMode::All => 1,
                                        kordwin_engine::queue::RepeatMode::One => 2,
                                    };
                                    if button_group(
                                        ui,
                                        egui::Id::new("np_repeat_group"),
                                        &repeat_labels,
                                        &mut rsel,
                                        reduced,
                                    ) {
                                        let mode = match rsel {
                                            1 => kordwin_engine::queue::RepeatMode::All,
                                            2 => kordwin_engine::queue::RepeatMode::One,
                                            _ => kordwin_engine::queue::RepeatMode::Off,
                                        };
                                        let _ = this.player.handle_op(QueueOp::Repeat(mode));
                                    }
                                    let mut shuf = core.queue.shuffle;
                                    if m3e_toggle(
                                        ui,
                                        "np_shuffle",
                                        t(Key::PlaybackShuffleLabel),
                                        &mut shuf,
                                        true,
                                    ) {
                                        let _ = this.player.handle_op(QueueOp::Shuffle(shuf));
                                    }
                                });
                                // Volume + mute + favourite + add to queue.
                                ui.horizontal_wrapped(|ui| {
                                    let mut vol = this.player.core().volume.clamp(0.0, 1.0);
                                    let mute_lbl = if this.muted {
                                        t(Key::NowPlayingUnmute)
                                    } else {
                                        t(Key::NowPlayingMute)
                                    };
                                    let vol_btn = m3e_btn(
                                        ui,
                                        "np_volume_toggle",
                                        t(Key::NowPlayingVolume),
                                        Some(Icon::Volume),
                                        ButtonKind::Text,
                                        false,
                                        true,
                                    );
                                    let _ = vol_btn;
                                    let mute = m3e_btn(
                                        ui,
                                        "np_mute",
                                        mute_lbl,
                                        Some(if this.muted {
                                            Icon::Volume
                                        } else {
                                            Icon::Check
                                        }),
                                        ButtonKind::Text,
                                        this.muted,
                                        true,
                                    );
                                    if Self::activated(ui, &mute) {
                                        this.muted = !this.muted;
                                        if this.muted {
                                            this.last_volume = vol.max(0.05);
                                            this.player.set_muted(true);
                                            this.player.set_volume(0.0);
                                        } else {
                                            this.player.set_muted(false);
                                            this.player.set_volume(this.last_volume);
                                        }
                                    }
                                    let vol_w = (ui.available_width() - 190.0).clamp(80.0, 180.0);
                                    if m3e_slider(
                                        ui,
                                        egui::Id::new("np_volume_slider"),
                                        &mut vol,
                                        vol_w,
                                        reduced,
                                    ) {
                                        if vol > 0.0 && this.muted {
                                            this.player.set_muted(false);
                                            this.muted = false;
                                        }
                                        this.player.set_volume(vol);
                                        if vol > 0.0 {
                                            this.last_volume = vol;
                                        }
                                    }
                                    let fav_id = current
                                        .as_ref()
                                        .map(|t| t.video_id.clone())
                                        .unwrap_or_default();
                                    let is_fav = this.favorite_ids.contains(&fav_id);
                                    let fav = m3e_btn(
                                        ui,
                                        "np_fav",
                                        t(Key::NowPlayingFavorite),
                                        Some(Icon::Heart),
                                        if is_fav {
                                            ButtonKind::Tonal
                                        } else {
                                            ButtonKind::Outlined
                                        },
                                        is_fav,
                                        !fav_id.is_empty(),
                                    );
                                    if Self::activated(ui, &fav) {
                                        if is_fav {
                                            this.favorite_ids.remove(&fav_id);
                                        } else {
                                            this.favorite_ids.insert(fav_id);
                                        }
                                    }
                                    let addq = m3e_btn(
                                        ui,
                                        "np_add_queue",
                                        t(Key::AddToQueue),
                                        Some(Icon::Plus),
                                        ButtonKind::Outlined,
                                        false,
                                        current.is_some(),
                                    );
                                    if Self::activated(ui, &addq) {
                                        if let Some(track) = current.clone() {
                                            let _ = this
                                                .player
                                                .handle_op(QueueOp::Enqueue(vec![track]));
                                        }
                                    }
                                });
                            };
                            let draw_lyrics = |this: &mut Self, ui: &mut egui::Ui| {
                                if this.lyrics_loading || this.lyrics.is_some() {
                                    surface_frame(ui.ctx()).show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.label(
                                            egui::RichText::new(t(Key::LyricsTitle))
                                                .font(font_id(TypeRole::TitleMedium, true))
                                                .color(roles.on_surface),
                                        );
                                        ui.add_space(4.0);
                                        if this.lyrics_loading {
                                            loading_indicator(
                                                ui,
                                                egui::Id::new("lyrics_morph"),
                                                28.0,
                                                reduced,
                                            );
                                        } else if let Some(text) = this.lyrics.clone() {
                                            let lines: Vec<&str> = text
                                                .lines()
                                                .filter(|l| !l.trim().is_empty())
                                                .collect();
                                            if lines.is_empty() {
                                                ui.label(
                                                    egui::RichText::new(t(Key::LyricsEmptyHint))
                                                        .font(font_id(TypeRole::BodySmall, false))
                                                        .color(roles.on_surface_variant),
                                                );
                                            } else {
                                                let cur_idx = ((frac * lines.len() as f32)
                                                    as usize)
                                                    .min(lines.len() - 1);
                                                let target =
                                                    (cur_idx as f32 * 28.0 - 40.0).max(0.0);
                                                let offset = kordwin_ui_kit::motion::spring_value(
                                                    ui.ctx(),
                                                    egui::Id::new("np_lyrics_scroll"),
                                                    target,
                                                    kordwin_ui_kit::motion::MotionScheme::EXPRESSIVE
                                                        .spatial,
                                                    reduced,
                                                );
                                                egui::ScrollArea::vertical()
                                                    .id_salt("now_playing_lyrics")
                                                    .max_height(200.0)
                                                    .vertical_scroll_offset(offset.max(0.0))
                                                    .show(ui, |ui| {
                                                        for (i, line) in lines.iter().enumerate() {
                                                            let active = i == cur_idx;
                                                            ui.label(
                                                                egui::RichText::new(*line)
                                                                    .font(font_id(
                                                                        if active {
                                                                            TypeRole::TitleSmall
                                                                        } else {
                                                                            TypeRole::BodyMedium
                                                                        },
                                                                        active,
                                                                    ))
                                                                    .color(if active {
                                                                        roles.primary
                                                                    } else {
                                                                        roles.on_surface_variant
                                                                    }),
                                                            );
                                                        }
                                                    });
                                            }
                                        }
                                    });
                                }
                            };
                            if short_viewport && compact {
                                let total_w = ui.available_width();
                                let left_w = (total_w * 0.58).clamp(300.0, 420.0);
                                let right_w = (total_w - left_w - 12.0).max(160.0);
                                let info_w = (left_w - cover - 8.0).max(280.0);
                                let col_h = 340.0;
                                ui.horizontal_top(|ui| {
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(left_w, col_h),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(left_w);
                                            ui.horizontal_top(|ui| {
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(cover, cover),
                                                    egui::Layout::left_to_right(egui::Align::Min),
                                                    |ui| draw_cover(self, ui),
                                                );
                                                ui.add_space(8.0);
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(info_w, col_h),
                                                    egui::Layout::top_down(egui::Align::Min),
                                                    |ui| {
                                                        ui.set_width(info_w);
                                                        draw_info(self, ui);
                                                    },
                                                );
                                            });
                                        },
                                    );
                                    ui.add_space(12.0);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(right_w, col_h),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(right_w);
                                            draw_lyrics(self, ui);
                                            ui.add_space(8.0);
                                            surface_frame(ui.ctx()).show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                self.now_playing_queue_ui(ui);
                                            });
                                        },
                                    );
                                });
                            } else {
                                if narrow {
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(cover, cover),
                                        egui::Layout::left_to_right(egui::Align::Min),
                                        |ui| draw_cover(self, ui),
                                    );
                                    ui.add_space(8.0);
                                    draw_info(self, ui);
                                } else {
                                    ui.horizontal_top(|ui| {
                                        draw_cover(self, ui);
                                        ui.add_space(12.0);
                                        ui.vertical(|ui| draw_info(self, ui));
                                    });
                                }
                                draw_lyrics(self, ui);
                                ui.add_space(8.0);
                                surface_frame(ui.ctx()).show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    self.now_playing_queue_ui(ui);
                                });
                            }
                        });
                    });
            }
        }
    }

    /// Queue list used by the immersive page (current track marked with ▶).
    fn now_playing_queue_ui(&mut self, ui: &mut egui::Ui) {
        let reduced = self.theme.reduced_motion;
        let roles = roles_ctx(ui.ctx());
        let (items, cur) = {
            let core = self.player.core();
            (core.queue.items.clone(), core.queue.pos)
        };
        ui.label(
            egui::RichText::new(t(Key::QueueDrawerTitle))
                .font(font_id(TypeRole::TitleLarge, true))
                .color(roles.on_surface),
        );
        ui.add_space(4.0);
        if items.is_empty() {
            ui.label(
                egui::RichText::new(t(Key::NowPlayingQueueEmpty))
                    .font(font_id(TypeRole::BodySmall, false))
                    .color(roles.on_surface_variant),
            );
            return;
        }
        let mut jump: Option<usize> = None;
        let width = ui.available_width().max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("np_queue_list")
            .max_height(260.0)
            .show_rows(ui, 46.0, items.len(), |ui, range| {
                for i in range {
                    let it = &items[i];
                    let selected = Some(i) == cur;
                    let marker = if selected { "▶ " } else { "" };
                    let label = format!("{marker}{} · {}", it.title, it.artists);
                    let mut row_clicked = false;
                    let resp = card(
                        ui,
                        egui::Id::new(("np_queue_row", i)),
                        egui::vec2(width, 44.0),
                        selected,
                        reduced,
                        |ui| {
                            let lr = ui.add(
                                egui::Label::new(
                                    egui::RichText::new(label)
                                        .font(font_id(TypeRole::LabelLarge, selected))
                                        .color(if selected {
                                            roles.on_secondary_container
                                        } else {
                                            roles.on_surface
                                        }),
                                )
                                .truncate()
                                .sense(egui::Sense::click()),
                            );
                            if Self::activated(ui, &lr) {
                                row_clicked = true;
                            }
                        },
                    );
                    if row_clicked || Self::activated(ui, &resp) {
                        jump = Some(i);
                    }
                }
            });
        if let Some(i) = jump {
            let _ = self.player.handle_op(QueueOp::Play { index: Some(i) });
        }
    }

    /// Push the current track to the backend (retry path).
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
                Some(RetryAction::ExploreCategory) => self.retry_explore_category(),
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

/// Convert a catalog track item into a playable queue reference.
fn track_ref_from_item(item: &TrackItem) -> Option<TrackRef> {
    let vid = item.video_id.clone()?;
    let thumb = item.best_thumbnail().map(|t| t.url.clone());
    Some(
        TrackRef::new(&vid, &item.title, &item.subtitle_text(), item.duration_secs)
            .with_thumb(thumb),
    )
}

fn category_icon(item: &TrackItem) -> Icon {
    let title = item.title.to_lowercase();
    let hint = item.icon.as_deref().unwrap_or("");
    let bid = item.browse_id.as_deref().unwrap_or("");
    let has = |keys: &[&str]| keys.iter().any(|k| title.contains(k));
    // Decade / era categories → Repeat.
    if has(&[
        "decade", "年代", "1980", "1990", "2000", "2010", "2020", "70s", "80s", "90s", "oldies",
        "怀旧",
    ]) {
        return Icon::Repeat;
    }
    // Genres / styles → Sliders.
    if has(&[
        "genre",
        "流派",
        "dance",
        "electronic",
        "rock",
        "pop",
        "hip-hop",
        "hip hop",
        "rap",
        "jazz",
        "classical",
        "country",
        "folk",
        "metal",
        "latin",
        "k-pop",
        "j-pop",
        "r&b",
        "电子",
        "摇滚",
        "流行",
        "嘻哈",
        "说唱",
        "爵士",
        "古典",
        "民谣",
        "金属",
        "拉丁",
    ]) {
        return Icon::Sliders;
    }
    // Activities / scenes → Play.
    if has(&[
        "workout", "activity", "party", "commute", "travel", "running", "gym", "活动", "运动",
        "派对", "通勤", "旅行", "跑步", "健身",
    ]) {
        return Icon::Play;
    }
    // Morning/focus scenes → Sparkle.
    if has(&[
        "morning", "focus", "study", "scene", "场景", "专注", "学习", "清晨",
    ]) {
        return Icon::Sparkle;
    }
    // Relaxing moods → Heart.
    if has(&[
        "chill", "relax", "sleep", "mood", "romance", "happy", "sad", "calm", "心情", "放松",
        "放松", "夜晚", "浪漫", "治愈",
    ]) {
        return Icon::Heart;
    }
    if hint.contains("NEW_RELEASE") || bid.contains("new_releases") {
        Icon::Sparkle
    } else if hint.contains("TRENDING") || bid.contains("charts") {
        Icon::Explore
    } else if hint.contains("EMOTICON") || bid.contains("moods") {
        Icon::Heart
    } else {
        Icon::Explore
    }
}

/// Host-only label for cover failure logs (no path/query/credentials).
fn cover_url_host(url: &str) -> String {
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or(authority);
    host.split(':').next().unwrap_or(host).to_string()
}

/// One-line, URL-free cover failure log message.
fn cover_failure_log_line(key: &str, host: &str, err: &str) -> String {
    let short: String = key.chars().take(12).collect();
    format!("cover load failed key={short} host={host} err={err}")
}

/// Exact `explorer.exe` argument for selecting a file in its folder.
/// P7-F1e: passed through `CommandExt::raw_arg` so Rust does not re-quote the
/// embedded quotes (which made explorer ignore `/select`).
#[cfg(any(target_os = "windows", test))]
fn explorer_select_arg(path: &std::path::Path) -> String {
    format!("/select,\"{}\"", path.display())
}

/// Open the folder containing `path` in the OS file manager (Windows selects
/// the file via `explorer.exe` raw_arg `/select,"<path>"`, falling back to
/// opening the parent directory; other OSes use `xdg-open`).
fn open_in_file_manager(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let select = explorer_select_arg(path);
        match std::process::Command::new("explorer.exe")
            .raw_arg(&select)
            .status()
        {
            Ok(st) => {
                log::info!("explorer select exit={:?} file={file}", st.code());
                Ok(())
            }
            Err(first_err) => {
                log::warn!(
                    "explorer select failed kind={:?} file={file}; opening parent",
                    first_err.kind()
                );
                let dir = path.parent().unwrap_or(path);
                let dir_name = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let parent_arg = format!("\"{}\"", dir.display());
                std::process::Command::new("explorer.exe")
                    .raw_arg(parent_arg)
                    .status()
                    .map(|st| {
                        log::info!("explorer parent exit={:?} dir={dir_name}", st.code());
                    })
                    .map_err(|e| {
                        log::warn!("explorer parent failed kind={:?} dir={dir_name}", e.kind());
                        format!("{first_err}; fallback: {e}")
                    })
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let dir = path.parent().unwrap_or(path);
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let status = std::process::Command::new("xdg-open")
            .arg(dir)
            .status()
            .map_err(|e| {
                log::warn!("xdg-open failed file={file} kind={:?}", e.kind());
                e.to_string()
            })?;
        if status.success() {
            Ok(())
        } else {
            log::warn!("xdg-open exit={:?} file={file}", status.code());
            Err(format!(
                "xdg-open exit code {}",
                status.code().unwrap_or(-1)
            ))
        }
    }
}

/// Neutral tonal tile with a Material-style icon (used for explore category
/// cards that have no artwork; avoids a blank "封面" text block).
fn icon_placeholder(ui: &mut egui::Ui, icon: Icon, dim: f32) {
    let roles = roles_ctx(ui.ctx());
    egui::Frame::new()
        .fill(roles.surface_container_high)
        .corner_radius(20)
        .show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(dim, dim), egui::Sense::hover());
            let side = (dim * 0.38).max(16.0);
            kordwin_ui_kit::components::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), egui::vec2(side, side)),
                icon,
                roles.on_surface_variant,
                2.0,
            );
        });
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
const DEMO_COVER_BASE: &str = "https://kordwin.invalid/demo-cover-gradient";

fn demo_thumbnails() -> Vec<ytm_api::Thumbnail> {
    vec![ytm_api::Thumbnail {
        url: DEMO_COVER_BASE.to_string(),
        width: Some(544),
        height: Some(544),
    }]
}

fn demo_track_item(
    id: &str,
    title: &str,
    artists: &str,
    duration_secs: u32,
    page_type: &str,
) -> TrackItem {
    TrackItem {
        video_id: Some(id.to_string()),
        browse_id: None,
        title: title.to_string(),
        artists: vec![artists.to_string()],
        album: None,
        duration_secs: Some(duration_secs),
        thumbnails: demo_thumbnails(),
        page_type: Some(page_type.to_string()),
        subtitle: None,
        plays_text: None,
        params: None,
        icon: None,
    }
}

fn demo_home_page() -> HomePage {
    let tracks = [
        ("夜航星图", "Kordwin 演示", 214),
        ("玻璃海", "Kordwin 演示", 187),
        ("石墨晨光", "Kordwin 演示", 241),
        ("潮汐电台", "夜行频道", 198),
        ("极光信笺", "夜行频道", 226),
        ("城市回声", "Kordwin 演示", 205),
    ];
    let items: Vec<TrackItem> = tracks
        .iter()
        .enumerate()
        .map(|(i, (title, artist, dur))| {
            demo_track_item(&format!("demo-home-{i}"), title, artist, *dur, "song")
        })
        .collect();
    let featured = items[..3].to_vec();
    HomePage {
        sections: vec![
            ytm_api::HomeSection {
                title: "为你推荐".to_string(),
                shelf_kind: ytm_api::ShelfKind::Carousel,
                items: featured,
            },
            ytm_api::HomeSection {
                title: "最近播放".to_string(),
                shelf_kind: ytm_api::ShelfKind::Grid,
                items,
            },
        ],
        skipped_renderers: 0,
    }
}

fn demo_explore_page() -> HomePage {
    let moods: Vec<TrackItem> = [
        "流行", "爵士", "电子", "独立", "摇滚", "民谣", "R&B", "古典",
    ]
    .iter()
    .enumerate()
    .map(|(i, name)| {
        let mut it = demo_track_item(&format!("demo-mood-{i}"), name, "探索分类", 0, "playlist");
        it.browse_id = Some(format!("mood-{i}"));
        it.subtitle = Some("歌单".to_string());
        it
    })
    .collect();
    let new_tracks: Vec<TrackItem> = [
        ("新作一：微光", "探索艺人"),
        ("新作二：远岸", "探索艺人"),
        ("新作三：雨幕", "探索艺人"),
        ("新作四：潮声", "探索艺人"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (title, artist))| {
        demo_track_item(
            &format!("demo-new-{i}"),
            title,
            artist,
            180 + i as u32 * 17,
            "song",
        )
    })
    .collect();
    HomePage {
        sections: vec![
            ytm_api::HomeSection {
                title: "心情与场景".to_string(),
                shelf_kind: ytm_api::ShelfKind::Grid,
                items: moods,
            },
            ytm_api::HomeSection {
                title: "新发行".to_string(),
                shelf_kind: ytm_api::ShelfKind::Carousel,
                items: new_tracks,
            },
        ],
        skipped_renderers: 0,
    }
}

fn demo_search_results() -> SearchResults {
    let rows = [
        ("夜航星图", "Kordwin 演示", 214),
        ("夜航星图（现场版）", "Kordwin 演示", 236),
        ("玻璃海", "Kordwin 演示", 187),
        ("石墨晨光", "夜行频道", 241),
    ];
    let songs: Vec<TrackItem> = rows
        .iter()
        .enumerate()
        .map(|(i, (title, artist, dur))| {
            demo_track_item(&format!("demo-search-{i}"), title, artist, *dur, "song")
        })
        .collect();
    let album = demo_track_item("demo-search-album", "星图纪事", "Kordwin 演示", 0, "album");
    SearchResults {
        songs,
        videos: Vec::new(),
        albums: vec![album],
        artists: vec![demo_track_item(
            "demo-search-artist",
            "Kordwin 演示",
            "艺人",
            0,
            "artist",
        )],
        playlists: Vec::new(),
        top_result: None,
        skipped_unknown: 0,
    }
}

fn demo_library_page() -> LibraryPage {
    let playlists: Vec<TrackItem> = [
        ("深夜巡航", "私人歌单 · 18 首"),
        ("晨间清醒", "私人歌单 · 24 首"),
        ("周末公路", "私人歌单 · 12 首"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (title, sub))| {
        let mut it = demo_track_item(
            &format!("demo-pl-{i}"),
            title,
            "Kordwin 演示",
            0,
            "playlist",
        );
        it.browse_id = Some(format!("demo-playlist-{i}"));
        it.subtitle = Some((*sub).to_string());
        it
    })
    .collect();
    let liked: Vec<TrackItem> = [
        ("夜航星图", "Kordwin 演示", 214),
        ("玻璃海", "Kordwin 演示", 187),
        ("石墨晨光", "夜行频道", 241),
        ("潮汐电台", "夜行频道", 198),
        ("极光信笺", "夜行频道", 226),
    ]
    .iter()
    .enumerate()
    .map(|(i, (title, artist, dur))| {
        demo_track_item(&format!("demo-liked-{i}"), title, artist, *dur, "song")
    })
    .collect();
    LibraryPage {
        playlists,
        liked_songs: liked,
        albums: Vec::new(),
        artists: Vec::new(),
        songs: Vec::new(),
        continuation: None,
        skipped_renderers: 0,
    }
}

fn demo_detail_tracks() -> Vec<TrackItem> {
    [
        ("夜航星图", "Kordwin 演示", 214),
        ("玻璃海", "Kordwin 演示", 187),
        ("石墨晨光", "Kordwin 演示", 241),
        ("潮汐电台", "夜行频道", 198),
        ("极光信笺", "夜行频道", 226),
        ("城市回声", "Kordwin 演示", 205),
        ("午夜航线", "Kordwin 演示", 192),
        ("星河渡口", "夜行频道", 233),
        ("雾中灯塔", "Kordwin 演示", 176),
        ("漫长告别", "夜行频道", 248),
        ("海风来信", "Kordwin 演示", 201),
        ("终点之前", "Kordwin 演示", 219),
    ]
    .iter()
    .enumerate()
    .map(|(i, (title, artist, dur))| {
        demo_track_item(&format!("demo-detail-{i}"), title, artist, *dur, "song")
    })
    .collect()
}

fn demo_playlist_detail() -> PlaylistDetail {
    let tracks = demo_detail_tracks();
    PlaylistDetail {
        browse_id: "demo-playlist".to_string(),
        title: "深夜巡航".to_string(),
        subtitle: "Kordwin 演示 · 私人歌单".to_string(),
        description: Some("适合夜晚工作的低频旋律与合成器氛围。".to_string()),
        thumbnails: demo_thumbnails(),
        track_count: tracks.len(),
        tracks,
        skipped_renderers: 0,
    }
}

fn demo_album_detail() -> AlbumDetail {
    let tracks = demo_detail_tracks();
    AlbumDetail {
        browse_id: "demo-album".to_string(),
        title: "星图纪事".to_string(),
        subtitle: "2026 · 录音室专辑".to_string(),
        artist: "Kordwin 演示".to_string(),
        thumbnails: demo_thumbnails(),
        track_count: tracks.len(),
        tracks,
        skipped_renderers: 0,
    }
}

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

#[cfg(test)]
mod p7_f1d_icon_tests {
    use super::*;

    fn cat(title: &str, hint: &str) -> TrackItem {
        TrackItem {
            title: title.into(),
            icon: Some(hint.into()),
            ..Default::default()
        }
    }

    #[test]
    fn category_icons_distinguish_mood_genre_scene_decade_activity() {
        let mood = category_icon(&cat("Chill", "STICKER_EMOTICON"));
        let genre = category_icon(&cat("Dance & Electronic", "STICKER_EMOTICON"));
        let decade = category_icon(&cat("1980s", "STICKER_EMOTICON"));
        let scene = category_icon(&cat("Focus", "STICKER_EMOTICON"));
        let activity = category_icon(&cat("Workout", "STICKER_EMOTICON"));
        assert_eq!(mood, Icon::Heart);
        assert_eq!(genre, Icon::Sliders);
        assert_eq!(decade, Icon::Repeat);
        assert_eq!(scene, Icon::Sparkle);
        assert_eq!(activity, Icon::Play);
        // Five representative families map to five distinct existing icons.
        let set: std::collections::HashSet<u8> = [mood, genre, decade, scene, activity]
            .into_iter()
            .map(|i| i as u8)
            .collect();
        assert_eq!(set.len(), 5, "icons must be differentiated: {set:?}");
        println!(
            "CATEGORY_ICONS mood/chill={mood:?} genre={genre:?} decade={decade:?} activity={activity:?} PASS"
        );
    }

    #[test]
    fn explorer_select_argument_quotes_selected_file() {
        let p = std::path::Path::new(
            r"C:\Users\tester\AppData\Local\Kordwin\diag-exports\kordwin-diag.zip",
        );
        assert_eq!(
            explorer_select_arg(p),
            r#"/select,"C:\Users\tester\AppData\Local\Kordwin\diag-exports\kordwin-diag.zip""#
        );
        println!("EXPLORER_SELECT_ARG raw_arg=/select,\"<path>\" quoted=true PASS");
    }

    #[test]
    fn cover_failure_log_line_redacts_path_and_query() {
        let url = "https://user:pw@yt3.googleusercontent.com/a/b=s576-c-k?sqp=secret";
        assert_eq!(cover_url_host(url), "yt3.googleusercontent.com");
        let line = cover_failure_log_line(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            &cover_url_host(url),
            "Placeholder",
        );
        assert!(line.contains("key=0123456789ab"));
        assert!(line.contains("host=yt3.googleusercontent.com"));
        assert!(line.contains("err=Placeholder"));
        assert!(!line.contains("secret"));
        assert!(!line.contains("/a/b"));
        assert!(!line.contains("user:pw"));
        assert!(!line.contains("sqp"));
        println!("COVER_FAIL_LOG key_trimmed=true host=yt3.googleusercontent.com query_redacted=true PASS");
    }
}
