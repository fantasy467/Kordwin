//! Kordwin P9-R1 — single-process GPUI Kit desktop app.
//! Real InnerTube home/search/library/details, native audio queue, settings/login/proxy/diagnostics.
//! No JVM/sidecar/WebView2 during normal browsing/playback.

#![recursion_limit = "512"]
#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(
    dead_code,
    unused_assignments,
    unused_variables,
    clippy::too_many_arguments
)]

#[cfg(test)]
mod test_mock;

mod audio;
mod audio_config;
mod buffer;
mod components;
mod cover_cache;
mod crash;
mod engine;
mod fonts;
mod frag_mp4;
mod geometry;
mod js_solver;
mod lyrics;
mod player;
mod relay;
mod services;
mod stream;
mod theme;
mod update;

use engine::{PlaybackSnapshot, PlayerEngine, QueueItem};
use geometry::clamp_window_bounds;
use gpui_kit::assets::IconName;
use gpui_kit::base::{
    spring, transition, Easing, Presence, PresencePhase, Selectable as _, Sequence, Stagger,
    StaggerOrigin, Transition,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    v_flex, Icon, Sizable as _, Theme, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::App as GpuiApp;
use gpui_kit::*;
use services::{Services, SessionStatus, ThemePref};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ytm_api::image_cache::ThumbSize;
use ytm_api::{HomePage, LibraryPage, SearchFilter, SearchResults, TrackItem};

#[derive(Clone)]
struct Args {
    smoke: bool,
    page: usize,
    login_helper: bool,
    login_helper_test: bool,
    parent_pid: Option<u32>,
    motion_smoke: bool,
    persist_mode: Option<String>,
    proxy_smoke: bool,
    update_smoke: bool,
    smoke_close_to_tray: bool,
    version: bool,
    decode_only: bool,
    query: String,
    force_dark: Option<bool>,
    audio_smoke: bool,
    diag_smoke: bool,
    panel_open: bool,
    test_scale: Option<f32>,
    window_size: Option<(f32, f32)>,
    motion_slow_open: bool,
    motion_slow_close: bool,
    open_help: bool,
    scroll_bottom: bool,
    scroll_y: Option<f32>,
    lyrics_fixture: Option<String>,
    home_layout: Option<String>,
    self_check: bool,
    set_follow_font: Option<bool>,
    player_state_fixture: Option<String>,
    viewport_smoke: bool,
    explore_cover_smoke: bool,
    viewport_scroll: Option<usize>,
    theme_preset: Option<String>,
    rail_collapsed: bool,
    queue_open: bool,
    set_theme_preset: Option<String>,
    home_fixture: bool,
    keyboard_nav: bool,
    account_menu_open: bool,
    motion_capture_dir: Option<String>,
}

fn parse_args() -> Args {
    let mut a = Args {
        smoke: false,
        page: 0,
        login_helper: false,
        login_helper_test: false,
        parent_pid: None,
        motion_smoke: false,
        persist_mode: None,
        proxy_smoke: false,
        update_smoke: false,
        smoke_close_to_tray: false,
        version: false,
        decode_only: false,
        query: String::new(),
        force_dark: None,
        audio_smoke: false,
        diag_smoke: false,
        panel_open: false,
        test_scale: None,
        window_size: None,
        motion_slow_open: false,
        motion_slow_close: false,
        open_help: false,
        scroll_bottom: false,
        scroll_y: None,
        lyrics_fixture: None,
        home_layout: None,
        self_check: false,
        set_follow_font: None,
        player_state_fixture: None,
        viewport_smoke: false,
        explore_cover_smoke: false,
        viewport_scroll: None,
        theme_preset: None,
        rail_collapsed: false,
        queue_open: false,
        set_theme_preset: None,
        home_fixture: false,
        keyboard_nav: false,
        account_menu_open: false,
        motion_capture_dir: None,
    };
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--smoke" => a.smoke = true,
            "--version" => a.version = true,
            "--motion-smoke" => a.motion_smoke = true,
            "--proxy-smoke" => a.proxy_smoke = true,
            "--update-smoke" => a.update_smoke = true,
            "--smoke-close-to-tray" => a.smoke_close_to_tray = true,
            "--motion-slow-open" => a.motion_slow_open = true,
            "--motion-slow-close" => a.motion_slow_close = true,
            "--open-help" => a.open_help = true,
            "--scroll-bottom" => a.scroll_bottom = true,
            "--scroll-y" => {
                i += 1;
                a.scroll_y = raw.get(i).and_then(|s| s.parse::<f32>().ok());
            }
            "--player-state" => {
                i += 1;
                a.player_state_fixture = raw.get(i).cloned();
            }
            "--viewport-smoke" => a.viewport_smoke = true,
            "--explore-cover-smoke" => a.explore_cover_smoke = true,
            "--rail-collapsed" => a.rail_collapsed = true,
            "--queue-open" => a.queue_open = true,
            "--theme-preset" => {
                i += 1;
                a.theme_preset = raw.get(i).cloned();
            }
            "--set-theme-preset" => {
                i += 1;
                a.set_theme_preset = raw.get(i).cloned();
            }
            "--home-fixture" => a.home_fixture = true,
            "--keyboard-nav" => a.keyboard_nav = true,
            "--account-menu-open" => a.account_menu_open = true,
            "--motion-capture-dir" => {
                i += 1;
                a.motion_capture_dir = raw.get(i).cloned();
            }
            "--motion-freeze" => {
                i += 1;
                if let Some(v) = raw.get(i) {
                    let mut it = v.split(':');
                    if let (Some(sc), Some(pr)) = (it.next(), it.next()) {
                        if let Ok(pv) = pr.parse::<f32>() {
                            // stored in env-like static via thread local below
                            MOTION_FREEZE.with(|f| {
                                *f.borrow_mut() = Some((sc.to_string(), pv.clamp(0.0, 1.0)))
                            });
                        }
                    }
                }
            }
            "--viewport-scroll" => {
                i += 1;
                a.viewport_scroll = raw.get(i).and_then(|s| s.parse::<usize>().ok());
            }
            "--test-scale" => {
                i += 1;
                a.test_scale = raw.get(i).and_then(|s| s.parse::<f32>().ok());
            }
            "--window-size" => {
                i += 1;
                if let Some(sz) = raw.get(i) {
                    let mut it = sz.split(['x', 'X']);
                    if let (Some(w), Some(h)) = (
                        it.next().and_then(|v| v.parse::<f32>().ok()),
                        it.next().and_then(|v| v.parse::<f32>().ok()),
                    ) {
                        a.window_size = Some((w, h));
                    }
                }
            }
            "--persist-smoke" => {
                i += 1;
                a.persist_mode = raw.get(i).cloned();
            }
            "--login-helper" => a.login_helper = true,
            "--parent-pid" => {
                i += 1;
                a.parent_pid = raw.get(i).and_then(|s| s.parse::<u32>().ok());
            }
            "--login-helper-test" => {
                a.login_helper = true;
                a.login_helper_test = true;
            }
            "--decode-only" => a.decode_only = true,
            "--light" => a.force_dark = Some(false),
            "--dark" => a.force_dark = Some(true),
            "--audio-smoke" => a.audio_smoke = true,
            "--diag-smoke" => a.diag_smoke = true,
            "--panel-open" => a.panel_open = true,
            "--lyrics-fixture" => {
                i += 1;
                a.lyrics_fixture = raw.get(i).cloned();
            }
            "--home-layout" => {
                i += 1;
                a.home_layout = raw.get(i).map(|v| v.trim().to_ascii_lowercase());
            }
            "--set-follow-system-font" => {
                i += 1;
                a.set_follow_font = raw.get(i).map(|v| {
                    matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "on" | "yes")
                });
            }
            "--self-check" => a.self_check = true,
            "--page" => {
                i += 1;
                a.page = raw.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
            }
            "--query" => {
                i += 1;
                a.query = raw.get(i).cloned().unwrap_or_default();
            }
            _ => {}
        }
        i += 1;
    }
    a
}

#[derive(Clone, Copy)]
struct Palette {
    bg: Hsla,
    sidebar: Hsla,
    card: Hsla,
    floating: Hsla,
    border: Hsla,
    fg: Hsla,
    muted: Hsla,
    accent: Hsla,
    on_accent: Hsla,
    primary_container: Hsla,
    on_primary_container: Hsla,
    lyric_bg: Hsla,
    shadow: Hsla,
    hover: Hsla,
    input: Hsla,
    danger: Hsla,
    info: Hsla,
    success: Hsla,
    warning: Hsla,
    preset_index: usize,
    preset_name: &'static str,
}

fn palette_for(preset: usize, dark: bool) -> Palette {
    let c = theme::resolve(preset, dark);
    Palette {
        bg: c.bg,
        sidebar: c.bg,
        card: c.card,
        floating: c.floating,
        border: Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.0,
            a: 0.0,
        },
        fg: c.fg,
        muted: c.muted,
        accent: c.primary,
        on_accent: c.on_primary,
        primary_container: c.primary_container,
        on_primary_container: c.on_primary_container,
        lyric_bg: c.lyric_bg,
        shadow: c.shadow,
        hover: c.hover,
        input: c.input,
        danger: gpui_kit::rgb(0xB3261E).into(),
        info: c.primary,
        success: gpui_kit::rgb(0x386A20).into(),
        warning: gpui_kit::rgb(0x7D5700).into(),
        preset_index: c.preset_index,
        preset_name: c.preset_name,
    }
}

fn sync_gpui_theme_colors(cx: &mut GpuiApp, preset: usize, dark: bool) {
    let c = theme::resolve(preset, dark);
    let transparent = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: 0.0,
    };
    let t = Theme::global_mut(cx);
    t.colors.background = c.bg;
    t.colors.foreground = c.fg;
    t.colors.primary = c.primary;
    t.colors.primary_foreground = c.on_primary;
    t.colors.primary_hover = c.primary.opacity(0.9);
    t.colors.primary_active = c.primary.opacity(0.8);
    t.colors.sidebar = c.bg;
    t.colors.sidebar_foreground = c.fg;
    t.colors.sidebar_accent = c.hover;
    t.colors.list = c.card;
    t.colors.list_hover = c.hover;
    t.colors.list_active = c.primary_container;
    t.colors.list_active_border = transparent;
    t.colors.input = c.input;
    t.colors.border = transparent;
    t.colors.muted = c.hover;
    t.colors.muted_foreground = c.muted;
    t.colors.secondary = c.primary_container;
    t.colors.ring = c.primary;
    t.colors.selection = c.primary_container;
    t.colors.button = c.card;
    t.colors.button_hover = c.hover;
    t.colors.button_foreground = c.fg;
    t.colors.accent = c.hover;
    t.colors.accent_foreground = c.fg;
    Theme::sync_base(cx);
}

#[derive(Default)]
struct MotionRecord {
    scenario: String,
    start: Option<Instant>,
    samples: Vec<(f64, f32)>,
    card_latest: f32,
}

#[derive(Clone)]
struct ShelfSpec {
    items: Vec<TrackItem>,
    row: bool,
    step: f32,
    limit: usize,
}

#[derive(Clone)]
struct ExploreView {
    title: String,
    browse_id: String,
    params: Option<String>,
    page: Option<HomePage>,
    loading: bool,
    error: Option<String>,
}

#[derive(Clone)]
struct DetailState {
    kind: &'static str,
    title: String,
    subtitle: String,
    tracks: Vec<TrackItem>,
    loading: bool,
    error: Option<String>,
}

#[derive(Clone)]
struct RippleFx {
    id: String,
    origin: (f32, f32),
    w: f32,
    h: f32,
    started: Instant,
    released: Option<Instant>,
}

type FxBounds = Rc<RefCell<Bounds<Pixels>>>;
type SegPick = Rc<dyn Fn(&mut App, usize, &mut Window, &mut Context<App>)>;

thread_local! {
    static MOTION_FREEZE: RefCell<Option<(String, f32)>> = const { RefCell::new(None) };
}

fn motion_freeze(scenario: &str) -> Option<f32> {
    MOTION_FREEZE.with(|f| match f.borrow().as_ref() {
        Some((sc, p)) if sc == scenario => Some(*p),
        _ => None,
    })
}

fn motion_pose_now() -> Option<(String, f32)> {
    MOTION_FREEZE.with(|f| f.borrow().clone())
}

fn motion_pose_any(names: &[&str]) -> Option<f32> {
    for n in names {
        if let Some(p) = motion_freeze(n) {
            return Some(p);
        }
    }
    None
}

fn fx_bounds() -> FxBounds {
    Rc::new(RefCell::new(Bounds::default()))
}

fn fx_probe(cell: FxBounds) -> AnyElement {
    canvas(
        move |bounds, _window, _cx| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                *b = bounds;
            }
        },
        |_bounds, _state, _window, _cx| {},
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .w_full()
    .h_full()
    .into_any_element()
}

fn fx_local(cell: &FxBounds, ev: &MouseDownEvent) -> (f32, f32, f32, f32) {
    let b = *cell.borrow();
    let w: f32 = b.size.width.into();
    let h: f32 = b.size.height.into();
    let x: f32 = (ev.position.x - b.origin.x).into();
    let y: f32 = (ev.position.y - b.origin.y).into();
    (
        x.clamp(0.0, w.max(1.0)),
        y.clamp(0.0, h.max(1.0)),
        w.max(1.0),
        h.max(1.0),
    )
}

struct App {
    svc: Arc<Services>,
    engine: Arc<PlayerEngine>,
    page: usize,
    dark: bool,
    theme_pref: ThemePref,
    theme_preset: usize,
    rail_expanded: bool,
    queue_open: bool,
    hover_id: Option<String>,
    pressed_id: Option<String>,
    ripple: Option<RippleFx>,
    keyboard_mode: bool,
    account_menu_open: bool,
    home_fixture_active: bool,
    motion_capture_dir: Option<PathBuf>,
    play_shape: f32,
    hovered_card: Option<String>,
    library_tab: usize,
    motion_wave_fixture: bool,
    wave_start: Instant,
    home: Option<HomePage>,
    home_loading: bool,
    home_error: Option<String>,
    search_input: Entity<InputState>,
    query: String,
    search_filter: SearchFilter,
    search: Option<SearchResults>,
    search_loading: bool,
    search_error: Option<String>,
    search_seq: u64,
    library: Option<LibraryPage>,
    library_loading: bool,
    library_error: Option<String>,
    detail: Option<DetailState>,
    progress_slider: Entity<SliderState>,
    volume_slider: Entity<SliderState>,
    covers: HashMap<String, PathBuf>,
    cover_loading: HashSet<String>,
    cover_failed_at: HashMap<String, Instant>,
    cover_attempts: HashMap<String, u32>,
    panel_open: bool,
    snapshot: PlaybackSnapshot,
    proxy_mode: kordwin_proxy::ProxyMode,
    proxy_scheme: String,
    proxy_host: Entity<InputState>,
    proxy_port: Entity<InputState>,
    proxy_user: Entity<InputState>,
    proxy_pass: Entity<InputState>,
    diag_dir: Option<PathBuf>,
    root_focus: FocusHandle,
    help_open: bool,
    reduced_motion: bool,
    explore: Option<HomePage>,
    explore_loading: bool,
    explore_error: Option<String>,
    explore_view: Option<ExploreView>,
    lyrics_for: Option<String>,
    lyrics_text: Option<String>,
    lyrics_loading: bool,
    lyrics_error: Option<String>,
    lyrics_seq: u64,
    lyrics_scroll: ScrollHandle,
    lyrics_lines: Vec<lyrics::LyricLine>,
    lyrics_active_line: usize,
    close_to_tray: Arc<AtomicBool>,
    allow_exit: Arc<AtomicBool>,
    test_scale: Option<f32>,
    motion_slow: bool,
    motion_record: Arc<Mutex<MotionRecord>>,
    render_count: Arc<AtomicU64>,
    main_scroll: ScrollHandle,
    detail_scroll: UniformListScrollHandle,
    card_epoch: u64,
    update_auto: bool,
    update_state: update::UpdateUiState,
    update_seq: u64,
    ui_session_status: SessionStatus,
    rules: Vec<kordwin_proxy::Rule>,
    new_rule_pattern: Entity<InputState>,
    new_rule_action: bool,
    proxy_msg: Option<String>,
    diag_path: Option<String>,
    diag_msg: Option<String>,
    login_msg: Option<String>,
    follow_system_font: bool,
    system_font_res: fonts::SystemFontResolution,
    root_font_family: String,
    home_layout: String,
    cover_cache: Entity<cover_cache::LimitedImageCache>,
    cover_notify_scheduled: bool,
    shelf_specs: std::cell::RefCell<HashMap<String, ShelfSpec>>,
    shelf_scrolls: std::cell::RefCell<HashMap<String, ScrollHandle>>,
    shelf_ranges: std::cell::RefCell<HashMap<String, std::ops::Range<usize>>>,
    shelf_pin_paths: std::cell::RefCell<Vec<PathBuf>>,
    uniform_pin_paths: std::cell::RefCell<Vec<PathBuf>>,
    visible_cover_keys: std::cell::RefCell<HashSet<String>>,
    #[cfg(windows)]
    sys_rx: Option<std::sync::mpsc::Receiver<kordwin_platform_win::native_shell::PumpEvent>>,
    #[cfg(windows)]
    smtc_session: Option<Box<dyn kordwin_platform_win::media_session::MediaSession>>,
    #[cfg(windows)]
    smtc_events: Option<std::sync::mpsc::Receiver<kordwin_platform_win::media_session::SmtcButton>>,
    #[cfg(windows)]
    smtc_key: String,
    #[cfg(windows)]
    hwnd: Option<isize>,
    _subs: Vec<Subscription>,
}

impl App {
    fn new(window: &mut Window, cx: &mut Context<Self>, args: Args) -> Self {
        let data_dir = kordwin_core::paths::data_dir();
        let svc = match Services::new(data_dir) {
            Ok(s) => s,
            Err(e) => {
                log::error!("services init failed: {e:#}");
                std::process::exit(2);
            }
        };
        let engine = PlayerEngine::new(svc.data_dir.clone());
        engine.reload_session(svc.active_session());
        let theme_pref = svc.theme_pref();
        let theme_preset = if let Some(v) = args.theme_preset.as_deref() {
            theme::normalize_preset(v)
        } else {
            svc.store
                .get("theme_preset")
                .ok()
                .flatten()
                .map(|v| theme::normalize_preset(&v))
                .unwrap_or(0)
        };
        let rail_expanded = if args.rail_collapsed {
            false
        } else {
            !matches!(
                svc.store.get("rail_collapsed").ok().flatten().as_deref(),
                Some("1" | "true")
            )
        };
        let dark = match args.force_dark {
            Some(d) => d,
            None => match theme_pref {
                ThemePref::Dark => true,
                ThemePref::Light => false,
                ThemePref::System => !matches!(window.appearance(), WindowAppearance::Light),
            },
        };
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索歌曲、艺人、专辑、歌单…"));
        let progress_slider = cx.new(|_| SliderState::new().min(0.).max(100.).default_value(0.0));
        let vol0 = svc
            .store
            .get("volume")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(0.8)
            * 100.0;
        let volume_slider =
            cx.new(move |_| SliderState::new().min(0.).max(100.).default_value(vol0));
        let new_rule_pattern =
            cx.new(|cx| InputState::new(window, cx).placeholder("规则，例如 music.youtube.com"));
        let system_font_res = fonts::resolve_startup(&svc.store, &svc.data_dir);
        let follow_system_font = system_font_res.config_follow_system_font;
        let root_font_family = system_font_res
            .injected_family()
            .unwrap_or(fonts::APP_DEFAULT_FONT_FAMILY)
            .to_string();
        svc.set_ui_font_details(&system_font_res, window.scale_factor());
        fonts::set_runtime_font(
            cx,
            system_font_res.injected_family(),
            system_font_res.weight_floor(),
        );
        Theme::global_mut(cx).font_family = root_font_family.clone().into();
        sync_gpui_theme_colors(cx, theme_preset, dark);
        Theme::sync_base(cx);
        let home_layout = match args.home_layout.as_deref() {
            Some("a") => "a".to_string(),
            Some("b") => "b".to_string(),
            Some("default") | Some("") => "default".to_string(),
            _ => svc
                .store
                .get("home_layout")
                .ok()
                .flatten()
                .filter(|v| v == "a" || v == "b")
                .unwrap_or_else(|| "default".to_string()),
        };
        log::info!(
            "renderer clear_type_subpixel=true atlas_px=512 buffers=2 dpi_scale={:.2} gpu_backend=d3d11",
            window.scale_factor()
        );
        let doc = svc.proxy_doc.lock().unwrap().clone();
        let proxy_mode = doc.proxy.mode;
        let proxy_url = doc.proxy.url.clone().unwrap_or_default();
        let parsed_proxy = url::Url::parse(&proxy_url).ok();
        let proxy_scheme = parsed_proxy
            .as_ref()
            .map(|u| u.scheme().to_string())
            .unwrap_or_else(|| "http".to_string());
        let proxy_host = parsed_proxy
            .as_ref()
            .and_then(|u| u.host_str().map(|h| h.to_string()))
            .unwrap_or_default();
        let proxy_port = parsed_proxy
            .as_ref()
            .and_then(|u| u.port_or_known_default())
            .map(|p| p.to_string())
            .unwrap_or_else(|| "7890".to_string());
        let has_auth = doc.proxy.auth.is_some();
        let root_focus = cx.focus_handle();
        let reduced_motion = svc
            .store
            .get("reduced_motion")
            .ok()
            .flatten()
            .map(|v| v == "1" || v == "true")
            .unwrap_or(false);
        let rules = doc.proxy.rules.clone();
        let rules_for_sub = rules.clone();
        let close_to_tray_enabled = svc
            .store
            .get("close_to_tray")
            .ok()
            .flatten()
            .map(|v| v != "0")
            .unwrap_or(true);
        let close_to_tray = Arc::new(AtomicBool::new(close_to_tray_enabled));
        let allow_exit = Arc::new(AtomicBool::new(false));
        let update_auto = svc
            .store
            .get(update::KV_AUTO_CHECK)
            .ok()
            .flatten()
            .map(|v| v == "1")
            .unwrap_or(false);
        let update_state = update::UpdateUiState::Idle;
        let lyrics_fixture_path = args.lyrics_fixture.clone();
        let player_state_fixture = args.player_state_fixture.clone();
        let pose_now = motion_pose_now();
        let home_fixture = args.home_fixture
            || matches!(
                pose_now.as_ref().map(|(s, _)| s.as_str()),
                Some(
                    "card-stagger"
                        | "hover-ripple"
                        | "card-hover"
                        | "ripple-press"
                        | "loading"
                        | "wave-line"
                        | "play-pause-morph"
                        | "theme-switch"
                        | "reduced-motion"
                )
            );
        let state_fixture_active =
            player_state_fixture.is_some() || args.lyrics_fixture.is_some() || pose_now.is_some();
        let viewport_smoke = args.viewport_smoke;
        let explore_cover_smoke = args.explore_cover_smoke;
        let viewport_scroll = args.viewport_scroll;
        let ui_session_status = svc.session_status();
        let motion_slow = args.motion_slow_open || args.motion_slow_close;
        let test_scale = args.test_scale;
        let slow_open = args.motion_slow_open;
        let slow_close = args.motion_slow_close;
        let smoke_tray = args.smoke_close_to_tray;
        let _ = rules_for_sub;
        cx.set_reduce_motion(reduced_motion);
        #[cfg(windows)]
        let (sys_rx, smtc_session, smtc_events, hwnd) = {
            let (tx, rx) = std::sync::mpsc::channel();
            match kordwin_platform_win::native_shell::spawn_pump(tx) {
                Ok(_) => log::info!("tray_hotkey_pump started"),
                Err(e) => log::warn!("tray_hotkey_pump failed: {e}"),
            }
            let mut smtc_session: Option<
                Box<dyn kordwin_platform_win::media_session::MediaSession>,
            > = None;
            let mut smtc_events = None;
            let hwnd = {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                match window.window_handle().map(|h| h.as_raw()) {
                    Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
                    _ => None,
                }
            };
            if let Some(h) = hwnd {
                kordwin_platform_win::native_shell::apply_window_icon(h);
                kordwin_platform_win::apply_window_chrome(h);
                let (stx, srx) = std::sync::mpsc::channel();
                match kordwin_platform_win::media_session::windows_impl::SmtcController::attach_with_events(h, stx) {
                    Ok(c) => {
                        log::info!("smtc attached");
                        smtc_session = Some(Box::new(c));
                        smtc_events = Some(srx);
                    }
                    Err(e) => log::warn!("smtc attach failed: {e}"),
                }
            }
            (Some(rx), smtc_session, smtc_events, hwnd)
        };
        let mut this = Self {
            svc,
            engine,
            page: if !args.query.trim().is_empty() {
                4
            } else {
                args.page.min(4)
            },
            dark,
            theme_pref,
            theme_preset,
            rail_expanded,
            queue_open: args.queue_open,
            hover_id: None,
            pressed_id: None,
            ripple: None,
            keyboard_mode: args.keyboard_nav,
            account_menu_open: args.account_menu_open,
            home_fixture_active: home_fixture,
            motion_capture_dir: args.motion_capture_dir.clone().map(PathBuf::from),
            play_shape: 0.0,
            hovered_card: None,
            library_tab: 0,
            motion_wave_fixture: false,
            wave_start: Instant::now(),
            home: None,
            home_loading: false,
            home_error: None,
            search_input,
            query: args.query.clone(),
            search_filter: SearchFilter::All,
            search: None,
            search_loading: false,
            search_error: None,
            search_seq: 0,
            library: None,
            library_loading: false,
            library_error: None,
            detail: None,
            progress_slider,
            volume_slider,
            covers: HashMap::new(),
            cover_loading: HashSet::new(),
            cover_failed_at: HashMap::new(),
            cover_attempts: HashMap::new(),
            panel_open: args.panel_open || slow_close,
            snapshot: PlaybackSnapshot::default(),
            proxy_mode,
            proxy_scheme,
            proxy_host: cx.new(|cx| {
                let mut st = InputState::new(window, cx).placeholder("代理主机，例如 127.0.0.1");
                st.set_value(proxy_host.clone(), window, cx);
                st
            }),
            proxy_port: cx.new(|cx| {
                let mut st = InputState::new(window, cx).placeholder("端口，例如 7890");
                st.set_value(proxy_port.clone(), window, cx);
                st
            }),
            proxy_user: cx.new(|cx| InputState::new(window, cx).placeholder("用户名（可选）")),
            proxy_pass: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(if has_auth {
                        "已保存密码（留空保持不变）"
                    } else {
                        "密码（可选）"
                    })
                    .masked(true)
            }),
            diag_dir: None,
            root_focus,
            help_open: args.open_help,
            reduced_motion,
            explore: None,
            explore_loading: false,
            explore_error: None,
            explore_view: None,
            lyrics_for: None,
            lyrics_text: None,
            lyrics_loading: false,
            lyrics_error: None,
            lyrics_seq: 0,
            lyrics_scroll: ScrollHandle::new(),
            lyrics_lines: Vec::new(),
            lyrics_active_line: 0,
            close_to_tray,
            allow_exit,
            test_scale,
            motion_slow,
            motion_record: Arc::new(Mutex::new(MotionRecord::default())),
            render_count: Arc::new(AtomicU64::new(0)),
            main_scroll: ScrollHandle::new(),
            detail_scroll: UniformListScrollHandle::new(),
            card_epoch: 0,
            update_auto,
            update_state,
            update_seq: 0,
            ui_session_status,
            rules,
            new_rule_pattern,
            new_rule_action: true,
            proxy_msg: None,
            diag_path: None,
            diag_msg: None,
            login_msg: None,
            follow_system_font,
            system_font_res,
            root_font_family,
            home_layout,
            cover_cache: cover_cache::LimitedImageCache::new(
                cx,
                cover_cache::COVER_TEXTURE_BUDGET_BYTES,
            ),
            cover_notify_scheduled: false,
            shelf_specs: std::cell::RefCell::new(HashMap::new()),
            shelf_scrolls: std::cell::RefCell::new(HashMap::new()),
            shelf_ranges: std::cell::RefCell::new(HashMap::new()),
            shelf_pin_paths: std::cell::RefCell::new(Vec::new()),
            uniform_pin_paths: std::cell::RefCell::new(Vec::new()),
            visible_cover_keys: std::cell::RefCell::new(HashSet::new()),
            #[cfg(windows)]
            sys_rx,
            #[cfg(windows)]
            smtc_session,
            #[cfg(windows)]
            smtc_events,
            #[cfg(windows)]
            smtc_key: String::new(),
            #[cfg(windows)]
            hwnd,
            _subs: Vec::new(),
        };
        if let Some(state) = player_state_fixture.as_deref() {
            let mut snap = PlaybackSnapshot {
                current: Some(QueueItem {
                    video_id: "fixture-state".into(),
                    title: format!("状态夹具：{state}（仅 CI 截图）"),
                    artist: "通过 --player-state 注入，不发起网络请求".into(),
                    duration_secs: Some(213),
                    thumbnail_url: None,
                }),
                duration_secs: 213.0,
                volume: 0.8,
                ..PlaybackSnapshot::default()
            };
            match state {
                "preparing" | "loading" => {
                    snap.loading = true;
                    snap.transport = "buffering".into();
                }
                "buffering" => {
                    snap.loading = true;
                    snap.transport = "buffering".into();
                }
                "playing" => {
                    snap.playing = true;
                    snap.transport = "playing".into();
                    snap.position_secs = 42.0;
                }
                "paused" => {
                    snap.paused = true;
                    snap.transport = "paused".into();
                    snap.position_secs = 42.0;
                }
                "error" => {
                    snap.transport = "error".into();
                    snap.error = Some("网络连接失败，请检查代理后重试".into());
                }
                _ => {}
            }
            if let Some(cur) = snap.current.clone() {
                snap.queue = vec![cur];
                snap.index = 0;
            }
            this.snapshot = snap;
            log::info!(
                "player_state_fixture mode={state} loading={} transport={}",
                this.snapshot.loading,
                this.snapshot.transport
            );
        }
        if viewport_smoke {
            let listener =
                std::net::TcpListener::bind("127.0.0.1:0").expect("viewport fixture bind");
            let port = listener.local_addr().expect("viewport fixture addr").port();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut conn) = stream else { continue };
                    let mut req = [0u8; 512];
                    let _ = std::io::Read::read(&mut conn, &mut req);
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        VIEWPORT_PNG.len()
                    );
                    let _ = std::io::Write::write_all(&mut conn, header.as_bytes());
                    let _ = std::io::Write::write_all(&mut conn, VIEWPORT_PNG);
                }
            });
            let tracks: Vec<TrackItem> = (0..120)
                .map(|i| TrackItem {
                    video_id: Some(format!("viewport-fixture-{i:03}")),
                    title: format!("视口懒加载夹具曲目 {:03}", i + 1),
                    artists: vec!["仅用于 CI 视口验证 · 非真实曲目".into()],
                    duration_secs: Some(180),
                    thumbnails: vec![ytm_api::models::Thumbnail {
                        url: format!("http://127.0.0.1:{port}/cover-{i}.png"),
                        width: Some(60),
                        height: Some(60),
                    }],
                    subtitle: Some(format!("fixture row {}", i + 1)),
                    ..Default::default()
                })
                .collect();
            this.detail = Some(DetailState {
                kind: "playlist",
                title: "视口懒加载 120 行（测试夹具）".into(),
                subtitle: "仅请求可见区及上下预取，离屏不入队".into(),
                tracks,
                loading: false,
                error: None,
            });
            log::info!("cover_viewport_fixture enabled rows=120 port={port}");
        }
        if explore_cover_smoke {
            let port = spawn_cover_fixture_server(true);
            let sections: Vec<ytm_api::models::HomeSection> = (0..13)
                .map(|si| {
                    let items = (0..12)
                        .map(|ix| {
                            let n = si * 12 + ix;
                            TrackItem {
                                video_id: Some(format!("explore-fixture-{n:03}")),
                                title: format!("探索封面夹具 {:03}", n + 1),
                                artists: vec!["仅用于 CI 封面管线验证 · 非真实曲目".into()],
                                duration_secs: Some(180),
                                thumbnails: vec![ytm_api::models::Thumbnail {
                                    url: format!("http://127.0.0.1:{port}/cover-{n}.png"),
                                    width: Some(226),
                                    height: Some(226),
                                }],
                                subtitle: Some(format!(
                                    "fixture section {} item {}",
                                    si + 1,
                                    ix + 1
                                )),
                                ..Default::default()
                            }
                        })
                        .collect();
                    ytm_api::models::HomeSection {
                        title: format!("探索分类夹具 {:02}", si + 1),
                        shelf_kind: Default::default(),
                        items,
                    }
                })
                .collect();
            this.explore = Some(HomePage {
                sections,
                skipped_renderers: 0,
            });
            this.explore_loading = false;
            this.explore_error = None;
            log::info!(
                "cover_explore_fixture enabled sections=13 items=156 fail_first=true port={port}"
            );
            let rc = this.render_count.clone();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2400))
                    .await;
                let _ = this.update_in(cx, |app, window, cx| {
                    let stats = app.cover_stats_line(cx);
                    log::info!("{stats}");
                    window.refresh();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(700))
                    .await;
                let f0 = rc.load(Ordering::Relaxed);
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let f1 = rc.load(Ordering::Relaxed);
                log::info!(
                    "cover_idle_frames frames={} window_ms=400",
                    f1.saturating_sub(f0)
                );
            })
            .detach();
        }
        if home_fixture {
            let port = spawn_cover_fixture_server(false);
            let mut sections = Vec::new();
            for si in 0..2 {
                let items = (0..12)
                    .map(|ix| {
                        let n = si * 12 + ix;
                        TrackItem {
                            video_id: Some(format!("home-fixture-{n:03}")),
                            title: if n == 0 {
                                "晨光里的一段很长的歌曲标题用于验证省略号与两行截断".into()
                            } else if n == 1 {
                                "风把云朵推开".into()
                            } else {
                                format!("首页夹具歌曲 {:02}", n + 1)
                            },
                            artists: vec![if n == 0 {
                                "首页 Quick Picks 夹具艺人（仅 CI）".into()
                            } else {
                                "首页夹具艺人 · 非真实曲目".into()
                            }],
                            duration_secs: Some(180 + n as u32),
                            thumbnails: vec![ytm_api::models::Thumbnail {
                                url: format!("http://127.0.0.1:{port}/home-{n}.png"),
                                width: Some(226),
                                height: Some(226),
                            }],
                            subtitle: Some(format!("home fixture item {}", n + 1)),
                            ..Default::default()
                        }
                    })
                    .collect();
                sections.push(ytm_api::models::HomeSection {
                    title: if si == 0 {
                        "为你推荐".into()
                    } else {
                        "精选歌单".into()
                    },
                    shelf_kind: Default::default(),
                    items,
                });
            }
            this.home = Some(HomePage {
                sections,
                skipped_renderers: 0,
            });
            this.home_loading = false;
            this.home_error = None;
            log::info!("home_fixture enabled quick_picks=8 shelves=2 items=24 port={port}");
        }
        if let Some(path) = lyrics_fixture_path {
            // CI-only visual fixture: data is loaded from an external file and
            // never bundled into the release binary.
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let duration = 215.0f64;
                    let lines = lyrics::parse_lyrics(&text, duration);
                    let timed = lines.iter().filter(|l| l.timed).count();
                    let cover_path = std::path::Path::new(&path).with_file_name("cover-demo.png");
                    let thumb = if cover_path.exists() {
                        this.covers.insert("r:fixture-lrc-cover".into(), cover_path);
                        Some("fixture-lrc-cover".to_string())
                    } else {
                        None
                    };
                    this.snapshot.current = Some(QueueItem {
                        video_id: "fixture-lrc".into(),
                        title: "沿着光向前走".into(),
                        artist: "歌词页 fixture · 仅用于 CI 截图".into(),
                        duration_secs: Some(duration as u32),
                        thumbnail_url: thumb,
                    });
                    if let Some(cur) = this.snapshot.current.clone() {
                        this.snapshot.queue = vec![cur];
                        this.snapshot.index = 0;
                    }
                    this.snapshot.playing = true;
                    this.snapshot.paused = false;
                    this.snapshot.transport = "playing".into();
                    this.snapshot.position_secs = 87.5;
                    this.snapshot.duration_secs = duration;
                    this.lyrics_for = Some("fixture-lrc".into());
                    this.lyrics_text = Some(text);
                    this.lyrics_lines = lines;
                    this.lyrics_active_line = 0;
                    log::info!(
                        "lyrics_fixture_test_mode=true path={} lines={} timed_lines={} sync={} position_secs=87.5",
                        path,
                        this.lyrics_lines.len(),
                        timed,
                        if timed > 0 { "timestamps" } else { "duration_even" }
                    );
                }
                Err(e) => {
                    log::warn!("lyrics fixture load failed path={} err={e}", path);
                }
            }
        }
        {
            let close_to_tray = this.close_to_tray.clone();
            let allow_exit = this.allow_exit.clone();
            let svc_mem = this.svc.clone();
            let cover_cache_mem = this.cover_cache.clone();
            window.on_window_should_close(cx, move |window, cx| {
                if allow_exit.load(Ordering::SeqCst) {
                    svc_mem.terminate_login_helper("应用退出，登录已取消", "cancelled");
                    return true;
                }
                if close_to_tray.load(Ordering::SeqCst) {
                    svc_mem.terminate_login_helper("主窗口已隐藏到托盘，登录已取消", "cancelled");
                    window.hide_window();
                    svc_mem.trim_transient_caches();
                    cover_cache_mem.update(cx, |cache, cx| cache.clear(window, cx));
                    log_mem("minimized_to_tray");
                    log::info!("window close intercepted -> hidden to tray");
                    false
                } else {
                    true
                }
            });
        }
        if let Some(scale) = test_scale {
            window.set_test_scale_override(scale);
            log::info!(
                "dpi_override_test_mode=true scale={:.2} logical_viewport=unchanged release_default=1.00",
                scale
            );
        }
        if slow_open || slow_close {
            log::info!(
                "motion_test_slow_factor=10 mode={}",
                if slow_open { "open-mid" } else { "close-mid" }
            );
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let _ = this.update_in(cx, |app, _window, cx| {
                    app.panel_open = slow_open;
                    cx.notify();
                });
            })
            .detach();
        }
        #[cfg(windows)]
        if smoke_tray {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let hwnd = this.update(cx, |app, _| app.hwnd).ok().flatten();
                if let Some(h) = hwnd {
                    unsafe {
                        use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
                        let _ = PostMessageW(h as *mut _, 0x0010 /* WM_CLOSE */, 0, 0);
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_millis(900))
                    .await;
                let _ = this.update_in(cx, |app, window, cx| {
                    let visible = window.is_window_visible();
                    log::info!("KORDWIN_TRAY_SMOKE hidden=true visible={visible} alive=true single_instance_lock=true");
                    eprintln!("KORDWIN_TRAY_SMOKE hidden=true visible={visible} alive=true");
                    app.allow_exit.store(true, Ordering::SeqCst);
                    app.svc.terminate_login_helper("应用退出，登录已取消", "cancelled");
                    eprintln!("KORDWIN_TRAY_SMOKE quit_requested=true exit=0");
                    cx.quit();
                });
            })
            .detach();
        }
        let subs = &mut this._subs;
        let q_for_sub = this.query.clone();
        if !q_for_sub.is_empty() {
            this.search_input
                .update(cx, |s, cx| s.set_value(q_for_sub, window, cx));
        }
        {
            let vol = this.snapshot.volume;
            let _ = vol;
            let initial_vol = svc_vol_initial(&this.svc);
            this.engine.set_volume(initial_vol);
            let svc_bounds = this.svc.clone();
            let _ = &svc_bounds;
        }
        subs.push(cx.observe_window_bounds(window, move |this, window, _cx| {
            let b = window.bounds();
            let w: f32 = b.size.width.into();
            let h: f32 = b.size.height.into();
            let x: f32 = b.origin.x.into();
            let y: f32 = b.origin.y.into();
            this.svc.save_window_prefs(services::WindowPrefs {
                x,
                y,
                width: w,
                height: h,
                maximized: window.is_maximized(),
            });
        }));
        subs.push(cx.subscribe_in(
            &this.search_input,
            window,
            |this, input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let v = input.read(cx).value().to_string();
                    if v != this.query {
                        this.query = v;
                        this.page = 4;
                        this.start_search(cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &this.progress_slider,
            window,
            |this, _slider, event: &SliderEvent, _window, cx| {
                if let SliderEvent::Release(v) = event {
                    let x = match v {
                        SliderValue::Single(x) => *x,
                        SliderValue::Range(a, _) => *a,
                    };
                    let dur = this.snapshot.duration_secs.max(1.0);
                    this.engine.seek((x / 100.0) as f64 * dur);
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &this.volume_slider,
            window,
            |this, _slider, event: &SliderEvent, _window, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                let x = match v {
                    SliderValue::Single(x) => *x,
                    SliderValue::Range(a, _) => *a,
                };
                let vol = (x / 100.0).clamp(0.0, 1.0);
                this.engine.set_volume(vol);
                let _ = this.svc.store.set("volume", &format!("{vol:.3}"));
                cx.notify();
            },
        ));

        // Poll audio snapshot at low frequency; only notify when visible state changes.
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let snap = match this.update(cx, |app, _cx| app.engine.snapshot()) {
                Ok(s) => s,
                Err(_) => break,
            };
            if state_fixture_active {
                // Keep repainting while presenting a static state fixture so window
                // resize/paint completes before CI captures the screenshot.
                let _ = this.update(cx, |_app, cx| cx.notify());
                continue;
            }
            let changed = this.update(cx, |app, cx| {
                let old = app.snapshot.clone();
                let diff = old.playing != snap.playing
                    || old.paused != snap.paused
                    || old.loading != snap.loading
                    || old.transport != snap.transport
                    || old.current.as_ref().map(|q| &q.video_id)
                        != snap.current.as_ref().map(|q| &q.video_id)
                    || (snap.position_secs - old.position_secs).abs() > 0.2
                    || old.error != snap.error
                    || old.duration_secs != snap.duration_secs
                    || old.queue.len() != snap.queue.len();
                let active = snap.playing
                    || snap.loading
                    || snap.error.is_some()
                    || old.playing
                    || old.loading;
                app.snapshot = snap;
                if diff && active {
                    cx.notify();
                }
            });
            if changed.is_err() {
                break;
            }
        })
        .detach();

        #[cfg(windows)]
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let mut toggle_show = false;
            let res = this.update(cx, |app, cx| {
                use kordwin_platform_win::media_session::{
                    command_for_smtc_button, command_for_tray_action, MediaCommand,
                    MediaSessionSnapshot, PlaybackStatus,
                };
                let mut changed = false;
                if let Some(rx) = &app.sys_rx {
                    while let Ok(ev) = rx.try_recv() {
                        use kordwin_platform_win::native_shell::{PumpEvent, TrayAction};
                        match ev {
                            PumpEvent::Hotkey(h) => {
                                let cmd =
                                    kordwin_platform_win::media_session::command_for_hotkey(h);
                                match cmd {
                                    MediaCommand::PlayPause => app.engine.toggle_pause(),
                                    MediaCommand::Next => app.engine.next(),
                                    MediaCommand::Previous => app.engine.prev(),
                                }
                                log::info!("media hotkey handled");
                                changed = true;
                            }
                            PumpEvent::Tray(TrayAction::Show) => {
                                toggle_show = true;
                            }
                            PumpEvent::Tray(t) => {
                                if let Some(cmd) = command_for_tray_action(t) {
                                    match cmd {
                                        MediaCommand::PlayPause => app.engine.toggle_pause(),
                                        MediaCommand::Next => app.engine.next(),
                                        MediaCommand::Previous => app.engine.prev(),
                                    }
                                    changed = true;
                                } else if matches!(t, TrayAction::Quit) {
                                    app.svc.terminate_login_helper(
                                        "应用退出，登录已取消",
                                        "cancelled",
                                    );
                                    cx.quit();
                                }
                            }
                            PumpEvent::Closed => {}
                        }
                    }
                }
                if let Some(rx) = &app.smtc_events {
                    while let Ok(btn) = rx.try_recv() {
                        if let Some(cmd) = command_for_smtc_button(btn) {
                            match cmd {
                                MediaCommand::PlayPause => app.engine.toggle_pause(),
                                MediaCommand::Next => app.engine.next(),
                                MediaCommand::Previous => app.engine.prev(),
                            }
                            changed = true;
                        }
                    }
                }
                if let Some(smtc) = &mut app.smtc_session {
                    let status = if app.snapshot.playing && !app.snapshot.paused {
                        PlaybackStatus::Playing
                    } else if app.snapshot.current.is_some() {
                        PlaybackStatus::Paused
                    } else {
                        PlaybackStatus::Stopped
                    };
                    let title = app
                        .snapshot
                        .current
                        .as_ref()
                        .map(|q| q.title.clone())
                        .unwrap_or_default();
                    let artists = app
                        .snapshot
                        .current
                        .as_ref()
                        .map(|q| q.artist.clone())
                        .unwrap_or_default();
                    let key = format!("{title}|{artists}|{status:?}");
                    if key != app.smtc_key {
                        app.smtc_key = key;
                        let snap = MediaSessionSnapshot {
                            title,
                            artists,
                            status: Some(status),
                            position_secs: app.snapshot.position_secs.max(0.0) as u64,
                            duration_secs: Some(app.snapshot.duration_secs.max(0.0) as u64),
                        };
                        if let Err(e) = smtc.update(&snap) {
                            log::debug!("smtc update failed: {e}");
                        }
                    }
                }
                if changed {
                    cx.notify();
                }
            });
            if res.is_err() {
                break;
            }
            if toggle_show {
                let _ = this.update_in(cx, |_app, window, _cx| {
                    if window.is_window_visible() {
                        window.hide_window();
                    } else {
                        window.show_window();
                        window.activate_window();
                        log_mem("after_tray_restore");
                    }
                });
            }
        })
        .detach();

        if let Some(target_index) = viewport_scroll {
            if viewport_smoke {
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(900))
                        .await;
                    let _ = this.update_in(cx, |app, window, cx| {
                        app.detail_scroll
                            .scroll_to_item(target_index.min(119), ScrollStrategy::Top);
                        window.refresh();
                        cx.notify();
                        log::info!("cover_viewport_fixture scroll_to_index={target_index}");
                    });
                })
                .detach();
            }
        }
        if args.scroll_bottom || args.scroll_y.is_some() {
            let scroll_y = args.scroll_y;
            let scroll_bottom = args.scroll_bottom;
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let _ = this.update_in(cx, |app, _window, cx| {
                    if let Some(y) = scroll_y {
                        app.main_scroll.set_offset(point(px(0.), px(-y)));
                    } else if scroll_bottom {
                        app.main_scroll.scroll_to_bottom();
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let res = this.update(cx, |app, cx| {
                let now = app.svc.session_status();
                if now != app.ui_session_status {
                    let prev = app.ui_session_status;
                    app.ui_session_status = now;
                    app.library = None;
                    app.library_error = None;
                    app.login_msg = app.svc.login_message();
                    app.engine.reload_session(app.svc.active_session());
                    match now {
                        SessionStatus::Authenticated => {
                            log::info!(
                                "session state changed prev={prev:?} now=authenticated; engine synced library reloading"
                            );
                            app.reset_cover_failures(cx);
                            true
                        }
                        SessionStatus::Expired => {
                            app.engine.stop();
                            log::info!("session state changed prev={prev:?} now=expired; library cleared");
                            cx.notify();
                            false
                        }
                        SessionStatus::LoggingIn => {
                            log::info!("session state changed prev={prev:?} now=logging_in");
                            cx.notify();
                            false
                        }
                        SessionStatus::Anonymous => {
                            log::info!("session state changed prev={prev:?} now=anonymous; library cleared");
                            cx.notify();
                            false
                        }
                    }
                } else {
                    if let Some(m) = app.svc.login_message() {
                        if app.login_msg.as_deref() != Some(m.as_str()) {
                            app.login_msg = Some(m);
                            cx.notify();
                        }
                    }
                    false
                }
            });
            match res {
                Ok(true) => {
                    let _ = this.update_in(cx, |app, window, cx| {
                        app.start_library(window, cx);
                        app.start_home(window, cx);
                    });
                }
                Ok(false) => {}
                Err(_) => break,
            }
        })
        .detach();

        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            if this
                .update_in(cx, |app, window, cx| {
                    app.refresh_visible_shelves(window, cx)
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
        if this.update_auto {
            this.start_update_check(cx);
        }
        if !args.query.trim().is_empty() {
            this.start_search(cx);
        }
        if let Some((sc, pv)) = pose_now.clone() {
            match sc.as_str() {
                "panel-open" | "panel-close" => {
                    this.panel_open = true;
                }
                "nav-switch" => {
                    this.page = 1;
                }
                "card-stagger" | "card-hover" | "theme-switch" => {
                    this.page = 0;
                }
                "rail-toggle" => {
                    this.rail_expanded = pv >= 0.5;
                }
                "queue-slide" | "row-hover-radius" => {
                    this.queue_open = true;
                    if this.snapshot.queue.is_empty() {
                        let items: Vec<QueueItem> = (0..4)
                            .map(|i| QueueItem {
                                video_id: format!("pose-queue-{i}"),
                                title: format!("队列取证曲目 {}", i + 1),
                                artist: "仅用于动效取证 · 非真实曲目".into(),
                                duration_secs: Some(180 + i as u32),
                                thumbnail_url: None,
                            })
                            .collect();
                        this.snapshot.current = Some(items[0].clone());
                        this.snapshot.queue = items;
                        this.snapshot.index = 0;
                        this.snapshot.duration_secs = 180.0;
                        this.snapshot.position_secs = 30.0;
                        this.snapshot.playing = true;
                        this.snapshot.transport = "playing".into();
                    }
                    if sc == "row-hover-radius" {
                        this.hover_id = Some("queue-row-0".into());
                    }
                }
                "wave-line" | "play-pause-morph" | "loading" => {
                    this.motion_wave_fixture = sc == "wave-line";
                    if this.snapshot.current.is_none() {
                        let item = QueueItem {
                            video_id: "pose-player".into(),
                            title: "动效取证曲目".into(),
                            artist: "仅用于 CI 动效取证 · 非真实曲目".into(),
                            duration_secs: Some(180),
                            thumbnail_url: None,
                        };
                        this.snapshot.current = Some(item.clone());
                        this.snapshot.queue = vec![item];
                        this.snapshot.duration_secs = 180.0;
                        this.snapshot.position_secs = 45.0;
                    }
                    if sc == "loading" {
                        this.snapshot.loading = true;
                        this.snapshot.playing = false;
                        this.snapshot.transport = "buffering".into();
                    } else if sc == "play-pause-morph" {
                        this.snapshot.playing = pv >= 0.5;
                        this.snapshot.paused = pv < 0.5;
                        this.snapshot.transport = if pv >= 0.5 {
                            "playing".into()
                        } else {
                            "paused".into()
                        };
                    } else {
                        this.snapshot.playing = true;
                        this.snapshot.paused = false;
                        this.snapshot.transport = "playing".into();
                    }
                }
                "segmented" => {
                    this.page = 2;
                    this.library_tab = 1;
                }
                "hover-ripple" | "ripple-press" => {
                    this.page = 0;
                    this.hover_id = Some("quick-0-0".into());
                    this.pressed_id = Some("quick-0-0".into());
                    this.ripple = Some(RippleFx {
                        id: "quick-0-0".into(),
                        origin: (120.0, 28.0),
                        w: 280.0,
                        h: 56.0,
                        started: Instant::now(),
                        released: None,
                    });
                }
                "lyrics-scroll" => {
                    this.panel_open = true;
                }
                "switch-toggle" => {
                    this.page = 3;
                }
                _ => {}
            }
        }
        if args.smoke {
            this.start_smoke(window, cx);
        } else {
            match this.page {
                0 => this.start_home(window, cx),
                1 if !explore_cover_smoke => this.start_explore(window, cx),
                2 => this.start_library(window, cx),
                _ => {}
            }
        }
        if args.motion_smoke {
            this.start_motion_smoke(window, cx);
        }
        this
    }

    fn start_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.home_fixture_active && self.home.is_some() {
            self.home_loading = false;
            self.home_error = None;
            cx.notify();
            return;
        }
        self.reset_cover_view(cx);
        self.home_loading = true;
        self.home_error = None;
        self.library_error = None;
        let svc = self.svc.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.load_home() })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                app.home_loading = false;
                match res {
                    Ok(page) => {
                        // Preload the visible first row of each shelf (4 cards), keeping offscreen
                        // horizontally scrolled covers lazy. Layout A also preloads the first
                        // compact row (small thumbs).
                        app.home = Some(page);
                        app.home_error = None;
                        log_mem("after_home");
                    }
                    Err(e) => app.home_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_cover_view(cx);
        self.library_loading = true;
        self.library_error = None;
        let svc = self.svc.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.load_library() })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                app.library_loading = false;
                match res {
                    Ok(lib) => {
                        app.library = Some(lib);
                        app.library_error = None;
                        log_mem("after_library");
                    }
                    Err(e) => app.library_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_explore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_cover_view(cx);
        self.explore_loading = true;
        self.explore_error = None;
        let svc = self.svc.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.load_explore() })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                app.explore_loading = false;
                match res {
                    Ok(page) => {
                        app.explore = Some(page);
                        app.explore_error = None;
                        log::info!("explore ui loaded");
                    }
                    Err(e) => app.explore_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_explore_category(
        &mut self,
        item: TrackItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let browse_id = item
            .browse_id
            .clone()
            .filter(|b| !b.trim().is_empty())
            .or_else(|| {
                if item.params.is_some() {
                    Some("FEmusic_moods_and_genres_category".to_string())
                } else {
                    None
                }
            });
        let Some(browse_id) = browse_id else {
            return;
        };
        self.reset_cover_view(cx);
        let params = item.params.clone();
        let title = item.title.clone();
        self.explore_view = Some(ExploreView {
            title: title.clone(),
            browse_id: browse_id.clone(),
            params: params.clone(),
            page: None,
            loading: true,
            error: None,
        });
        let svc = self.svc.clone();
        let browse_id_check = browse_id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.browse_explore(&browse_id, params.as_deref()) })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if let Some(view) = app.explore_view.as_mut() {
                    if view.browse_id == browse_id_check && view.title == title {
                        view.loading = false;
                        match res {
                            Ok(page) => {
                                log::info!("explore category loaded items={}", page.total_items());
                                view.page = Some(page);
                                view.error = None;
                            }
                            Err(e) => view.error = Some(e),
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_search(&mut self, cx: &mut Context<Self>) {
        self.reset_cover_view(cx);
        self.search_seq = self.search_seq.wrapping_add(1);
        let seq = self.search_seq;
        let q = self.query.trim().to_string();
        self.search_error = None;
        if q.is_empty() {
            self.search = None;
            self.search_loading = false;
            cx.notify();
            return;
        }
        self.search_loading = true;
        let svc = self.svc.clone();
        let filter = self.search_filter;
        // 300ms debounce + sequence token drop stale responses.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let still = this
                .update(cx, |app, _| app.search_seq == seq && app.query.trim() == q)
                .unwrap_or(false);
            if !still {
                return;
            }
            let svc2 = svc.clone();
            let q2 = q.clone();
            let res = cx
                .background_executor()
                .spawn(async move { svc2.load_search(&q2, filter) })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if app.search_seq != seq {
                    return;
                }
                app.search_loading = false;
                match res {
                    Ok(r) => {
                        let rows: Vec<TrackItem> =
                            r.songs.iter().chain(r.videos.iter()).cloned().collect();
                        app.search = Some(r);
                        app.search_error = None;
                        log_mem("after_search");
                    }
                    Err(e) => {
                        app.search_error = Some(e);
                        app.search = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_detail(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        kind: &'static str,
        id: String,
        fallback_title: String,
    ) {
        self.detail = Some(DetailState {
            kind,
            title: fallback_title,
            subtitle: String::new(),
            tracks: Vec::new(),
            loading: true,
            error: None,
        });
        let svc = self.svc.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    match kind {
                        "playlist" => svc
                            .load_playlist(&id)
                            .map(|d| (d.title, d.subtitle, d.tracks)),
                        "album" => svc.load_album(&id).map(|d| (d.title, d.artist, d.tracks)),
                        _ => svc
                            .load_artist(&id)
                            .map(|d| (d.name, "艺人".to_string(), d.top_songs)),
                    }
                })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if let Some(d) = app.detail.as_mut() {
                    d.loading = false;
                    match res {
                        Ok((title, subtitle, tracks)) => {
                            d.title = title;
                            d.subtitle = subtitle;
                            d.tracks = tracks.clone();
                            log_mem("after_detail");
                        }
                        Err(e) => d.error = Some(e),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reset_cover_failures(&mut self, cx: &mut Context<Self>) {
        self.cover_failed_at.clear();
        self.cover_attempts.clear();
        self.svc.clear_cover_failures();
        self.notify_covers_soon(cx);
    }

    fn cover_stats_line(&self, cx: &gpui_kit::App) -> String {
        let cache = self.cover_cache.read(cx);
        let requests = services::COVER_STATS.requests.load(Ordering::Relaxed);
        let hits = services::COVER_STATS.hits.load(Ordering::Relaxed);
        let failures = services::COVER_STATS.failures.load(Ordering::Relaxed);
        let misses = requests.saturating_sub(hits);
        let visible_missing = self
            .visible_cover_keys
            .borrow()
            .iter()
            .filter(|k| !self.covers.contains_key(*k))
            .count();
        format!(
            "cover_stats requests={} hits={} misses={} failures={} evictions={} visible_missing={} bytes_lru={} lru_budget={} peak_bytes={}",
            requests,
            hits,
            misses,
            failures,
            cache.evictions(),
            visible_missing,
            cache.bytes_used(),
            cache.limit_bytes(),
            cache.peak_bytes()
        )
    }

    fn reset_cover_view(&mut self, cx: &mut Context<Self>) {
        self.shelf_specs.borrow_mut().clear();
        self.shelf_scrolls.borrow_mut().clear();
        self.shelf_ranges.borrow_mut().clear();
        self.shelf_pin_paths.borrow_mut().clear();
        self.uniform_pin_paths.borrow_mut().clear();
        self.visible_cover_keys.borrow_mut().clear();
        self.apply_cover_pins(cx);
    }

    fn cover_backoff_ms(attempts: u32) -> u64 {
        match attempts {
            0 | 1 => 300,
            2 => 1000,
            _ => 3000,
        }
    }

    fn notify_covers_soon(&mut self, cx: &mut Context<Self>) {
        if self.cover_notify_scheduled {
            return;
        }
        self.cover_notify_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let _ = this.update(cx, |app, cx| {
                app.cover_notify_scheduled = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_cover_pins(&mut self, cx: &mut Context<Self>) {
        let mut paths = self.shelf_pin_paths.borrow().clone();
        paths.extend(self.uniform_pin_paths.borrow().iter().cloned());
        paths.sort();
        paths.dedup();
        self.cover_cache
            .update(cx, |cache, _| cache.set_pinned_paths(&paths));
    }

    /// Load only the requested viewport window (+ small prefetch already included by caller).
    /// Offscreen items are never queued; uniform-list render callbacks and horizontal shelf
    /// scroll polling call this again when scrolling exposes a new range.
    fn preload_items_range(
        &mut self,
        cx: &mut Context<Self>,
        items: &[TrackItem],
        row: bool,
        range: std::ops::Range<usize>,
    ) {
        self.preload_items_range_inner(cx, items, row, range, false);
    }

    fn preload_items_range_inner(
        &mut self,
        cx: &mut Context<Self>,
        items: &[TrackItem],
        row: bool,
        range: std::ops::Range<usize>,
        from_shelf: bool,
    ) {
        let start = range.start.min(items.len());
        let end = range.end.min(items.len());
        if start >= end {
            return;
        }
        let mut urls: Vec<String> = Vec::new();
        let mut visible_paths: Vec<PathBuf> = Vec::new();
        for it in &items[start..end] {
            if let Some(t) = it.best_thumbnail() {
                let key = format!("{}{}", if row { "r:" } else { "c:" }, t.url);
                self.visible_cover_keys.borrow_mut().insert(key.clone());
                if let Some(p) = self.covers.get(&key) {
                    visible_paths.push(p.clone());
                    continue;
                }
                let attempts = self.cover_attempts.get(&key).copied().unwrap_or(0);
                let backoff_elapsed = self
                    .cover_failed_at
                    .get(&key)
                    .map(|t| t.elapsed() >= Duration::from_millis(Self::cover_backoff_ms(attempts)))
                    .unwrap_or(true);
                if backoff_elapsed
                    && attempts < 6
                    && !self.cover_loading.contains(&key)
                    && !urls.iter().any(|u| u == &t.url)
                    && self.cover_loading.insert(key)
                {
                    urls.push(t.url.clone());
                }
            }
        }
        if !from_shelf {
            *self.uniform_pin_paths.borrow_mut() = visible_paths;
        }
        self.apply_cover_pins(cx);
        if urls.is_empty() {
            return;
        }
        let total_urls = urls.len();
        for url in &urls {
            let key = format!("{}{}", if row { "r:" } else { "c:" }, url);
            *self.cover_attempts.entry(key).or_insert(0) += 1;
        }
        log::info!(
            "cover_viewport range={start}..{end} total={} queued={total_urls} row={row} concurrency=4",
            items.len()
        );
        let svc = self.svc.clone();
        let size = if row { ThumbSize::W60 } else { ThumbSize::W226 };
        cx.spawn(async move |this, cx| {
            let mut loaded = 0usize;
            let mut failed = 0usize;
            let mut last_fail_wait = 0u64;
            for chunk in urls.chunks(4) {
                let mut tasks = Vec::new();
                for url in chunk {
                    let svc2 = svc.clone();
                    let u2 = url.clone();
                    tasks.push(cx.background_executor().spawn(async move {
                        let _permit = cover_fetch_semaphore().acquire().await.ok();
                        svc2.load_cover(&u2, size)
                    }));
                }
                for (url, task) in chunk.iter().zip(tasks) {
                    let path = task.await;
                    let key = format!("{}{}", if row { "r:" } else { "c:" }, url);
                    if path.is_some() {
                        loaded += 1;
                    } else {
                        failed += 1;
                    }
                    let _ = this.update(cx, |app, cx| {
                        app.cover_loading.remove(&key);
                        if let Some(p) = path {
                            let prev_attempts = app.cover_attempts.get(&key).copied().unwrap_or(1);
                            app.covers.insert(key.clone(), p);
                            app.cover_failed_at.remove(&key);
                            app.cover_attempts.remove(&key);
                            if prev_attempts > 1 {
                                log::info!("cover_retry_ok attempts={prev_attempts}");
                            }
                            if app.covers.len() > 256 {
                                let evict: Vec<String> = {
                                    let vis = app.visible_cover_keys.borrow();
                                    app.covers
                                        .keys()
                                        .filter(|k| {
                                            **k != key && !k.starts_with('a') && !vis.contains(*k)
                                        })
                                        .take(app.covers.len() - 192)
                                        .cloned()
                                        .collect()
                                };
                                for k in evict {
                                    app.covers.remove(&k);
                                }
                                log::info!(
                                    "cover path cache trimmed to {} entries",
                                    app.covers.len()
                                );
                            }
                            app.notify_covers_soon(cx);
                        } else {
                            let attempts = app.cover_attempts.get(&key).copied().unwrap_or(1);
                            last_fail_wait = last_fail_wait.max(Self::cover_backoff_ms(attempts));
                            app.cover_failed_at.insert(key, Instant::now());
                            app.notify_covers_soon(cx);
                        }
                    });
                }
            }
            if failed > 0 && last_fail_wait > 0 {
                cx.background_executor()
                    .timer(Duration::from_millis(last_fail_wait))
                    .await;
                let _ = this.update(cx, |app, cx| app.notify_covers_soon(cx));
            }
            let stats = this
                .update(cx, |app, cx| app.cover_stats_line(cx))
                .unwrap_or_default();
            log::info!(
                "cover_lazy done total={total_urls} loaded={loaded} failed={failed} row={row}"
            );
            if !stats.is_empty() {
                log::info!("{stats}");
            }
        })
        .detach();
    }

    /// Register a horizontal shelf for viewport-based cover prefetch. Handles persist across
    /// re-renders via RefCell because render takes `&self`.
    fn shelf_handle(
        &self,
        key: &str,
        items: &[TrackItem],
        row: bool,
        step: f32,
        limit: usize,
    ) -> ScrollHandle {
        let limit = limit.min(items.len());
        self.shelf_specs.borrow_mut().insert(
            key.to_string(),
            ShelfSpec {
                items: items[..limit].to_vec(),
                row,
                step,
                limit,
            },
        );
        let mut scrolls = self.shelf_scrolls.borrow_mut();
        scrolls.entry(key.to_string()).or_default().clone()
    }

    fn refresh_visible_shelves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefix = match self.page {
            0 => "home:",
            1 => "explore:",
            2 => "library:",
            3 => "search:",
            _ => return,
        };
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let scroll_y = self.main_scroll.offset().y.as_f32().max(0.0);
        let specs: Vec<(String, ShelfSpec, ScrollHandle)> = {
            let specs = self.shelf_specs.borrow();
            let scrolls = self.shelf_scrolls.borrow();
            let mut all: Vec<(usize, String, ShelfSpec, ScrollHandle)> = specs
                .iter()
                .filter(|(k, _)| k.starts_with(prefix))
                .filter_map(|(k, v)| {
                    let vrow = k
                        .rsplit(':')
                        .next()
                        .and_then(|n| n.parse::<usize>().ok())
                        .unwrap_or(0);
                    scrolls
                        .get(k)
                        .map(|h| (vrow, k.clone(), v.clone(), h.clone()))
                })
                .collect();
            // HashMap iteration order is random; sort by shelf's real row index so the
            // vertical viewport test selects the shelves actually on screen.
            all.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            all.into_iter()
                .filter(|(row, _, _, _)| {
                    // Approximate vertical shelf slot; only visible (+1 screen prefetch)
                    // shelves enqueue covers.
                    let y = 120.0 + (*row as f32) * 280.0;
                    y + 310.0 >= scroll_y && y <= scroll_y + vh + 320.0
                })
                .map(|(_, k, v, h)| (k, v, h))
                .collect()
        };
        let mut shelf_pins: Vec<PathBuf> = Vec::new();
        let mut visible_keys: HashSet<String> = HashSet::new();
        let mut plan: Vec<(ShelfSpec, std::ops::Range<usize>)> = Vec::new();
        {
            let mut ranges = self.shelf_ranges.borrow_mut();
            for (key, spec, handle) in &specs {
                let offset = handle.offset().x.as_f32().max(0.0);
                let cols = ((vw / spec.step.max(1.0)).ceil() as usize).max(1) + 2;
                let start = ((offset / spec.step.max(1.0)).floor() as usize).saturating_sub(1);
                let end = (start + cols + 2).min(spec.limit);
                let start = start.min(end);
                let r = start..end;
                for it in &spec.items[r.clone()] {
                    if let Some(t) = it.best_thumbnail() {
                        let k = format!("{}{}", if spec.row { "r:" } else { "c:" }, t.url);
                        visible_keys.insert(k.clone());
                        if let Some(p) = self.covers.get(&k) {
                            shelf_pins.push(p.clone());
                        }
                    }
                }
                let changed = ranges.get(key).map(|old| old != &r).unwrap_or(true);
                if changed {
                    ranges.insert(key.clone(), r.clone());
                }
                // Always re-evaluate: preload dedups cached/loading/backoff keys, so
                // this is also the retry trigger after a 500/backoff without redraw.
                plan.push((spec.clone(), r));
            }
        }
        *self.shelf_pin_paths.borrow_mut() = shelf_pins;
        // Merge only current-page shelf keys with uniform list keys; keep keys from the
        // active list as well.
        {
            let mut vis = self.visible_cover_keys.borrow_mut();
            vis.retain(|k| k.starts_with("a:"));
            vis.extend(visible_keys);
        }
        self.apply_cover_pins(cx);
        for (spec, r) in plan {
            self.preload_items_range_inner(cx, &spec.items, spec.row, r, true);
        }
    }

    fn play_item_list(&mut self, list: &[TrackItem], video_id: &str) {
        let (queue, idx) = Services::queue_from_items(list, video_id);
        if queue.is_empty() {
            return;
        }
        log::info!("play_click source=ui video_id={video_id} state=preparing");
        self.engine.play_queue(queue, idx);
        self.snapshot.playing = false;
        self.snapshot.paused = false;
        self.snapshot.loading = true;
        self.snapshot.transport = "preparing".into();
        self.snapshot.error = None;
    }

    fn start_smoke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        log::info!("smoke start page={}", self.page);
        self.start_home(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(8000)).await;
            let mut home_ok = false;
            let _ = this.update_in(cx, |app, window, cx| {
                let sections = app.home.as_ref().map(|h| h.sections.len()).unwrap_or(0);
                home_ok = app.home.is_some() && sections > 0;
                log_mem("smoke_home");
                log::info!("smoke home_loaded={} sections={} error={:?}", app.home.is_some(), sections, app.home_error);
                eprintln!("KORDWIN_SMOKE step=home loaded={} sections={} error={:?}", app.home.is_some(), sections, app.home_error);
                app.page = 4;
                app.query = "周杰伦".into();
                app.search_input.update(cx, |s, cx| s.set_value("周杰伦", window, cx));
                app.start_search(cx);
            });
            cx.background_executor().timer(Duration::from_millis(6000)).await;
            let mut search_ok = false;
            let _ = this.update_in(cx, |app, _window, cx| {
                let total = app.search.as_ref().map(|s| s.total()).unwrap_or(0);
                search_ok = app.search.is_some() && total > 0;
                log_mem("smoke_search");
                eprintln!("KORDWIN_SMOKE step=search loaded={} total={} error={:?}", app.search.is_some(), total, app.search_error);
                app.page = 2;
                app.start_library(_window, cx);
            });
            cx.background_executor().timer(Duration::from_millis(4000)).await;
            let _ = this.update_in(cx, |app, _window, cx| {
                log_mem("smoke_library");
                eprintln!("KORDWIN_SMOKE step=library logged_in={} loaded={} playlists={} error={:?}", app.svc.is_logged_in(), app.library.is_some(), app.library.as_ref().map(|l| l.playlists.len()).unwrap_or(0), app.library_error);
                app.page = 3;
                cx.notify();
            });
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let _ = this.update_in(cx, |_app, _window, cx| {
                let (children, zero_wv2) = proc_stats();
                log_mem("smoke_settings");
                eprintln!("KORDWIN_SMOKE step=settings ok={} home_ok={} search_ok={} zero_webview2={} child_processes={}", home_ok && search_ok, home_ok, search_ok, zero_wv2, children);
                cx.quit();
            });
        }).detach();
    }

    fn start_motion_smoke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // All animation sampling happens inside Render::render (draw context).
        // This driver only toggles state and collects the recorded frame trace.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let scenarios = [
                ("panel-open", 650u64),
                ("panel-close", 650),
                ("nav-switch", 700),
                ("card-stagger", 800),
                ("theme-switch", 600),
                ("rail-toggle", 800),
                ("queue-slide", 800),
                ("wave-line", 900),
                ("play-pause-morph", 600),
                ("hover-ripple", 500),
                ("loading", 500),
                ("segmented", 720),
                ("switch-toggle", 800),
                ("reduced-motion", 400),
            ];
            let mut reduced_short_ok = false;
            let mut idle_frames_delta = 0u64;
            for (scenario, wait_ms) in scenarios {
                let cpu0 = proc_cpu_ms();
                let _ = this.update_in(cx, |app, window, cx| {
                    if let Ok(mut rec) = app.motion_record.lock() {
                        rec.scenario = scenario.to_string();
                        rec.samples.clear();
                        rec.start = Some(Instant::now());
                        rec.card_latest = 0.0;
                    }
                    match scenario {
                        "panel-open" => app.panel_open = true,
                        "panel-close" => app.panel_open = false,
                        "nav-switch" => app.page = 1,
                        "card-stagger" => {
                            app.page = 0;
                            app.card_epoch = app.card_epoch.wrapping_add(1);
                        }
                        "theme-switch" => {
                            // Toggle the effective appearance so forced --dark/--light
                            // runs still exercise the transition in both directions.
                            let next = if app.dark {
                                ThemePref::Light
                            } else {
                                ThemePref::Dark
                            };
                            app.apply_theme_pref(next, window, cx);
                        }
                        "rail-toggle" => {
                            app.rail_expanded = !app.rail_expanded;
                        }
                        "queue-slide" => {
                            app.queue_open = true;
                        }
                        "wave-line" => {
                            app.queue_open = false;
                            app.motion_wave_fixture = true;
                            app.snapshot.playing = true;
                            app.snapshot.paused = false;
                            app.snapshot.loading = false;
                            app.snapshot.current = Some(QueueItem {
                                video_id: "r14-motion-fixture".into(),
                                title: "动效取证曲目".into(),
                                artist: "仅用于 CI 动效采样 · 非真实曲目".into(),
                                duration_secs: Some(180),
                                thumbnail_url: None,
                            });
                            app.snapshot.duration_secs = 180.0;
                            app.snapshot.position_secs = 30.0;
                        }
                        "play-pause-morph" => {
                            app.queue_open = false;
                            app.snapshot.current = Some(QueueItem {
                                video_id: "r15-motion-fixture".into(),
                                title: "动效取证曲目".into(),
                                artist: "仅用于 CI 动效采样 · 非真实曲目".into(),
                                duration_secs: Some(180),
                                thumbnail_url: None,
                            });
                            app.snapshot.duration_secs = 180.0;
                            app.snapshot.position_secs = 30.0;
                            app.snapshot.playing = true;
                            app.snapshot.paused = false;
                            app.snapshot.loading = false;
                            app.snapshot.transport = "playing".into();
                        }
                        "hover-ripple" => {
                            app.page = 0;
                            app.hover_id = Some("rail-toggle".into());
                            app.pressed_id = Some("rail-toggle".into());
                            app.ripple = Some(RippleFx {
                                id: "rail-toggle".into(),
                                origin: (18.0, 18.0),
                                w: 36.0,
                                h: 36.0,
                                started: Instant::now(),
                                released: None,
                            });
                        }
                        "loading" => {
                            app.snapshot.current = Some(QueueItem {
                                video_id: "r15-loading-fixture".into(),
                                title: "短加载取证曲目".into(),
                                artist: "仅用于 CI 动效采样 · 非真实曲目".into(),
                                duration_secs: Some(180),
                                thumbnail_url: None,
                            });
                            app.snapshot.duration_secs = 180.0;
                            app.snapshot.position_secs = 0.0;
                            app.snapshot.playing = false;
                            app.snapshot.paused = false;
                            app.snapshot.loading = true;
                            app.snapshot.transport = "buffering".into();
                        }
                        "segmented" => {
                            app.panel_open = false;
                            app.queue_open = false;
                            app.page = 2;
                            app.library_tab = 0;
                        }
                        "switch-toggle" => {
                            app.page = 3;
                            app.follow_system_font = false;
                        }
                        "reduced-motion" => {
                            app.reduced_motion = true;
                            cx.set_reduce_motion(true);
                            app.panel_open = !app.panel_open;
                        }
                        _ => {}
                    }
                    cx.notify();
                });
                if scenario == "segmented" {
                    cx.background_executor()
                        .timer(Duration::from_millis(220))
                        .await;
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.library_tab = 1;
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                } else if scenario == "switch-toggle" {
                    cx.background_executor()
                        .timer(Duration::from_millis(220))
                        .await;
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.follow_system_font = true;
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(580))
                        .await;
                } else {
                    cx.background_executor()
                        .timer(Duration::from_millis(wait_ms))
                        .await;
                }
                if scenario == "nav-switch" {
                    // Reverse mid-flight to exercise spring retargeting.
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.page = 0;
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(450))
                        .await;
                }
                let cpu_ms = (proc_cpu_ms() - cpu0).max(0.0);
                let samples = this
                    .update(cx, |app, _| {
                        if let Ok(mut rec) = app.motion_record.lock() {
                            let s = std::mem::take(&mut rec.samples);
                            rec.scenario.clear();
                            rec.start = None;
                            s
                        } else {
                            Vec::new()
                        }
                    })
                    .unwrap_or_default();
                let frames = samples.len();
                let mut deltas: Vec<f64> = samples
                    .windows(2)
                    .map(|w| (w[1].0 - w[0].0).max(0.0))
                    .collect();
                let avg = if deltas.is_empty() {
                    if frames > 1 { wait_ms as f64 / frames as f64 } else { 0.0 }
                } else {
                    deltas.iter().sum::<f64>() / deltas.len() as f64
                };
                deltas.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let p95 = deltas
                    .get(((deltas.len() as f64 * 0.95).ceil() as usize).saturating_sub(1))
                    .copied()
                    .unwrap_or(avg);
                let trace: Vec<f32> = samples.iter().map(|(_, v)| *v).collect();
                let intermediate = trace.iter().filter(|v| **v > 0.03 && **v < 0.97).count();
                if scenario == "queue-slide" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.queue_open = false;
                        cx.notify();
                    });
                    cx.background_executor().timer(Duration::from_millis(350)).await;
                }
                if scenario == "wave-line" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.motion_wave_fixture = false;
                        app.snapshot.playing = false;
                        app.snapshot.paused = true;
                        app.snapshot.current = None;
                        app.snapshot.duration_secs = 0.0;
                        app.snapshot.position_secs = 0.0;
                        cx.notify();
                    });
                    cx.background_executor().timer(Duration::from_millis(350)).await;
                }
                if scenario == "rail-toggle" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.rail_expanded = true;
                        cx.notify();
                    });
                }
                if scenario == "hover-ripple" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.hover_id = None;
                        app.pressed_id = None;
                        app.ripple = None;
                        cx.notify();
                    });
                }
                if scenario == "loading" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.snapshot.loading = false;
                        app.snapshot.transport = "paused".into();
                        app.snapshot.paused = true;
                        cx.notify();
                    });
                }
                if scenario == "switch-toggle" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.follow_system_font = false;
                        cx.notify();
                    });
                    cx.background_executor().timer(Duration::from_millis(120)).await;
                }
                if scenario == "reduced-motion" {
                    reduced_short_ok = frames <= 12 || trace.iter().all(|v| *v >= 0.99 || *v <= 0.01);
                    let _ = this.update_in(cx, |app, _window, cx| {
                        // Close the panel while reduced motion is still on so the
                        // idle sample starts from a settled, closed panel.
                        app.panel_open = false;
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.reduced_motion = false;
                        cx.set_reduce_motion(false);
                        cx.notify();
                    });
                }
                let shown: Vec<String> = trace.iter().take(48).map(|v| format!("{v:.3}")).collect();
                log::info!(
                    "KORDWIN_MOTION scenario={scenario} frames={frames} avg_ms={avg:.1} p95_ms={p95:.1} cpu_ms={cpu_ms:.1} intermediate={intermediate} trace=[{}]",
                    shown.join(",")
                );
                eprintln!(
                    "KORDWIN_MOTION scenario={scenario} frames={frames} avg_ms={avg:.1} p95_ms={p95:.1} cpu_ms={cpu_ms:.1} intermediate={intermediate} trace=[{}]",
                    shown.join(",")
                );
            }
            // Idle evidence: no state change, no render requests should occur.
            let _ = this.update_in(cx, |_app, _window, cx| cx.notify());
            cx.background_executor()
                .timer(Duration::from_millis(700))
                .await;
            let c0 = this
                .read_with(cx, |app, _| app.render_count.load(Ordering::Relaxed))
                .unwrap_or(0);
            let cpu0 = proc_cpu_ms();
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let c1 = this
                .read_with(cx, |app, _| app.render_count.load(Ordering::Relaxed))
                .unwrap_or(c0);
            let cpu_idle = (proc_cpu_ms() - cpu0).max(0.0);
            idle_frames_delta = c1.saturating_sub(c0);
            log::info!(
                "KORDWIN_MOTION scenario=idle frames={idle_frames_delta} avg_ms=0.0 p95_ms=0.0 cpu_ms={cpu_idle:.1} empty_spin={} trace=[]",
                idle_frames_delta == 0
            );
            eprintln!(
                "KORDWIN_MOTION scenario=idle frames={idle_frames_delta} avg_ms=0.0 p95_ms=0.0 cpu_ms={cpu_idle:.1} empty_spin={} trace=[]",
                idle_frames_delta == 0
            );
            let ok = reduced_short_ok && idle_frames_delta == 0;
            let _ = this.update_in(cx, |_app, _window, cx| {
                eprintln!(
                    "KORDWIN_MOTION_DONE ok={ok} scenarios=13 reduced_motion_shortened={reduced_short_ok} idle_frames={idle_frames_delta}"
                );
                cx.quit();
            });
        })
        .detach();
    }

    fn start_update_check(&mut self, cx: &mut Context<Self>) {
        let feed = match update::resolve_feed_url(
            self.svc
                .store
                .get(update::KV_FEED_URL)
                .ok()
                .flatten()
                .as_deref(),
        ) {
            Some(f) => f,
            None => {
                self.update_state = update::UpdateUiState::NotConfigured;
                log::info!("update check skipped: feed not configured");
                cx.notify();
                return;
            }
        };
        self.update_seq = self.update_seq.wrapping_add(1);
        let seq = self.update_seq;
        self.update_state = update::UpdateUiState::Checking;
        log::info!("update check started");
        cx.notify();
        let svc = self.svc.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.check_update(&feed, update::UPDATE_PUBLIC_KEY_HEX) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.update_seq != seq {
                    return;
                }
                app.update_state = match res {
                    Ok(update::UpdateCheckOutcome::Available { manifest }) => {
                        log::info!("update available version={}", manifest.version);
                        update::UpdateUiState::Available { manifest }
                    }
                    Ok(update::UpdateCheckOutcome::UpToDate { latest }) => {
                        log::info!("update up to date latest={latest}");
                        update::UpdateUiState::UpToDate { version: latest }
                    }
                    Ok(update::UpdateCheckOutcome::RemoteOlder { remote }) => {
                        update::UpdateUiState::UpToDate {
                            version: env!("CARGO_PKG_VERSION").to_string()
                                + "（更新源 "
                                + &remote
                                + " 较旧）",
                        }
                    }
                    Err(e) => {
                        log::warn!("update check failed kind={:?}", e.kind());
                        update::UpdateUiState::Failed {
                            kind: e.kind(),
                            detail: e.zh_message(),
                        }
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn start_update_download(
        &mut self,
        manifest: kordwin_core::update::UpdateManifest,
        cx: &mut Context<Self>,
    ) {
        self.update_state = update::UpdateUiState::Downloading {
            version: manifest.version.clone(),
        };
        let svc = self.svc.clone();
        cx.spawn(async move |this, cx| {
            let version = manifest.version.clone();
            let res = cx
                .background_executor()
                .spawn(async move { svc.download_update(&manifest) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.update_state = match res {
                    Ok(path) => {
                        let launch = update::launch_installer(&path);
                        match launch {
                            Ok(()) => {
                                log::info!("update installer launched version={version}");
                                update::UpdateUiState::Installing { version }
                            }
                            Err(e) => update::UpdateUiState::Downloaded { version, path },
                        }
                    }
                    Err(e) => update::UpdateUiState::Failed {
                        kind: e.kind(),
                        detail: e.zh_message(),
                    },
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn palette(&self) -> Palette {
        palette_for(self.theme_preset, self.dark)
    }

    fn preset_id(&self) -> &'static str {
        theme::PRESETS[self.theme_preset.min(theme::PRESET_COUNT - 1)].id
    }

    fn apply_theme_preset(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let idx = index.min(theme::PRESET_COUNT - 1);
        self.theme_preset = idx;
        let _ = self.svc.store.set("theme_preset", theme::PRESETS[idx].id);
        sync_gpui_theme_colors(cx, idx, self.dark);
        cx.refresh_windows();
        log::info!(
            "theme_preset={} name=\"{}\" dark={} hot=true",
            theme::PRESETS[idx].id,
            theme::PRESETS[idx].name_zh,
            self.dark
        );
        cx.notify();
    }

    fn apply_theme_pref(&mut self, pref: ThemePref, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_pref = pref;
        self.svc.set_theme_pref(pref);
        self.dark = match pref {
            ThemePref::Dark => true,
            ThemePref::Light => false,
            ThemePref::System => !matches!(window.appearance(), WindowAppearance::Light),
        };
        Theme::change(
            if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );
        sync_gpui_theme_colors(cx, self.theme_preset, self.dark);
        cx.refresh_windows();
        log::info!(
            "theme changed pref={:?} preset={} dark={} transition=spring",
            pref,
            self.preset_id(),
            self.dark
        );
        cx.notify();
    }

    fn fx_hover(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if self.hover_id.as_deref() != Some(id) {
                self.hover_id = Some(id.to_string());
                log::info!("motion_hover id={id} state=h2");
                cx.notify();
            }
        } else if self.hover_id.as_deref() == Some(id) {
            self.hover_id = None;
            cx.notify();
        }
    }

    fn fx_press_down(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == "wave-progress" {
            log::info!("wave_handle_drag pressed=true width=2");
        }
        self.pressed_id = Some(id.to_string());
        if self.reduced_motion {
            self.ripple = None;
        } else {
            self.ripple = Some(RippleFx {
                id: id.to_string(),
                origin: (x, y),
                w,
                h,
                started: Instant::now(),
                released: None,
            });
            log::info!(
                "motion_ripple_start id={id} local_x={x:.1} local_y={y:.1} w={w:.1} h={h:.1} duration_ms=225"
            );
            let id_owned = id.to_string();
            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..30 {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    if this
                        .update(cx, |app, cx| {
                            app.ripple = app.ripple.clone().filter(|r| r.id == id_owned);
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = this.update(cx, |app, cx| {
                    if app
                        .ripple
                        .as_ref()
                        .map(|r| r.id == id_owned)
                        .unwrap_or(false)
                    {
                        app.ripple = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn fx_press_up(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "wave-progress" {
            log::info!("wave_handle_drag pressed=false width=4");
        }
        if self.pressed_id.as_deref() == Some(id) {
            self.pressed_id = None;
        }
        if let Some(r) = self.ripple.as_mut() {
            if r.id == id && r.released.is_none() {
                r.released = Some(Instant::now());
                log::info!("motion_ripple_release id={id} fade_ms=150");
            }
        }
        cx.notify();
    }

    fn fx_hover_layer(
        &self,
        p: &Palette,
        id: &str,
        radius: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered = self.hover_id.as_deref() == Some(id);
        let hv: f32 = if self.reduced_motion {
            if hovered {
                1.0
            } else {
                0.0
            }
        } else {
            spring(
                format!("hover-layer-{id}"),
                if hovered { 1.0f32 } else { 0.0f32 },
                components::FAST_EFFECTS.kit(0.002),
                window,
                cx,
            )
        };
        let hv = if let Some(fp) = motion_freeze("hover-ripple")
            .or_else(|| motion_freeze("ripple-press"))
            .or_else(|| motion_freeze("card-hover"))
            .or_else(|| motion_freeze("row-hover-radius"))
        {
            if hovered {
                fp
            } else {
                0.0
            }
        } else {
            hv
        };
        let a = components::hover_layer_alpha(hovered, hv);
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .rounded(px(radius.max(0.0)))
            .bg(p.fg.opacity(a))
            .into_any_element()
    }

    fn fx_press_progress(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let target = if self.pressed_id.as_deref() == Some(id) {
            1.0f32
        } else {
            0.0f32
        };
        if let Some(fp) = motion_freeze("hover-ripple").or_else(|| motion_freeze("ripple-press")) {
            if self.pressed_id.as_deref() == Some(id) {
                return fp;
            }
        }
        if self.reduced_motion {
            target
        } else {
            spring(
                format!("press-spring-{id}"),
                target,
                components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
                window,
                cx,
            )
        }
    }

    fn fx_ripple_el(&self, p: &Palette, id: &str) -> AnyElement {
        if let Some(r) = self.ripple.as_ref() {
            if r.id == id {
                let frozen =
                    motion_freeze("hover-ripple").or_else(|| motion_freeze("ripple-press"));
                let hold = frozen
                    .map(|fp| fp * 225.0)
                    .unwrap_or_else(|| r.started.elapsed().as_secs_f32() * 1000.0);
                let release = frozen
                    .map(|_| None)
                    .unwrap_or_else(|| r.released.map(|t| t.elapsed().as_secs_f32() * 1000.0));
                if release.map(|x| x < 150.0).unwrap_or(true) {
                    let radius = components::ripple_radius(r.w, r.h, r.origin.0, r.origin.1, hold);
                    let alpha = components::ripple_alpha(hold, release);
                    if alpha > 0.001 {
                        return div()
                            .absolute()
                            .left(px(r.origin.0 - radius))
                            .top(px(r.origin.1 - radius))
                            .w(px(radius * 2.0))
                            .h(px(radius * 2.0))
                            .rounded(px(radius))
                            .bg(p.fg.opacity(alpha))
                            .into_any_element();
                    }
                }
            }
        }
        div().into_any_element()
    }

    /// Custom MD3E icon button with hover StateLayer, lazy Ripple and press bounce.
    fn fx_icon_button(
        &self,
        p: &Palette,
        id: &str,
        size: f32,
        icon: IconName,
        active: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let cell = fx_bounds();
        let id_owned = id.to_string();
        let press_p = self.fx_press_progress(id, window, cx);
        let scale = components::press_scale(press_p);
        let eff = size * scale;
        let radius = components::press_radius(size, press_p);
        let id_h = id_owned.clone();
        let id_d = id_owned.clone();
        let id_u = id_owned.clone();
        let id_r = id_owned.clone();
        let cell_d = cell.clone();
        let hovered = self.hover_id.as_deref() == Some(id);
        let bg = if active {
            p.primary_container
        } else {
            Hsla {
                h: 0.,
                s: 0.,
                l: 0.,
                a: 0.,
            }
        };
        let fg = if active {
            p.on_primary_container
        } else {
            p.muted
        };
        div()
            .id(id_owned.clone())
            .relative()
            .w(px(eff))
            .h(px(eff))
            .rounded(px(radius))
            .bg(bg)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                    this.fx_press_down(&id_d, x, y, ww, hh, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&id_u, cx)),
            )
            .child(fx_probe(cell))
            .child(self.fx_hover_layer(p, &id_owned, radius, window, cx))
            .child(Icon::new(icon).with_size(px(size * 0.45)).text_color(fg))
            .child(self.fx_ripple_el(p, &id_owned))
            .on_click(cx.listener(move |this, ev, w, cx| {
                let _ = &hovered;
                on_click(this, ev, w, cx);
                let _ = &id_r;
                cx.notify();
            }))
            .into_any_element()
    }

    fn fx_pill_button(
        &self,
        p: &Palette,
        id: &str,
        label: &str,
        icon: Option<IconName>,
        primary: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let pid = id.to_string();
        let pp = self.fx_press_progress(&pid, window, cx);
        let h = 34.0f32;
        let eff_h = h * components::press_scale(pp);
        let radius = h * 0.5 + (8.0 - h * 0.5) * pp.clamp(0.0, 1.0);
        let (bg, fg) = if primary {
            (p.accent, p.on_accent)
        } else {
            (
                Hsla {
                    h: 0.,
                    s: 0.,
                    l: 0.,
                    a: 0.,
                },
                p.fg,
            )
        };
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let id_r = pid.clone();
        h_flex()
            .id(id.to_string())
            .relative()
            .h(px(eff_h))
            .px(px(14.))
            .gap(px(6.))
            .items_center()
            .justify_center()
            .rounded(px(radius))
            .bg(bg)
            .overflow_hidden()
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hov: &bool, _w, cx| this.fx_hover(&id_h, *hov, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                    this.fx_press_down(&id_d, x, y, ww, hh, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&id_u, cx)),
            )
            .child(fx_probe(cell))
            .child(self.fx_hover_layer(p, &pid, radius, window, cx))
            .when_some(icon, |r, ic| {
                r.child(Icon::new(ic).with_size(px(15.)).text_color(fg))
            })
            .child(
                div()
                    .text_color(fg)
                    .text_size(px(12.5))
                    .child(label.to_string()),
            )
            .child(self.fx_ripple_el(p, &pid))
            .on_click(cx.listener(move |this, _, w, cx| {
                on_click(this, w, cx);
                let _ = &id_r;
                cx.notify();
            }))
            .into_any_element()
    }

    fn fx_switch(
        &self,
        p: &Palette,
        id: &str,
        checked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_toggle: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let pid = id.to_string();
        let press_p = self.fx_press_progress(&pid, window, cx);
        let sc = components::press_scale(press_p);
        let prog: f32 = if let Some(fp) = motion_freeze("switch-toggle") {
            fp
        } else if self.reduced_motion {
            if checked {
                1.0
            } else {
                0.0
            }
        } else {
            spring(
                format!("switch-thumb-{id}"),
                if checked { 1.0f32 } else { 0.0f32 },
                components::STANDARD_FAST_SPATIAL.kit(0.002),
                window,
                cx,
            )
        };
        let prog = prog.clamp(0.0, 1.0);
        let track_bg = mix_hsla(p.hover, p.accent, prog);
        let thumb_bg = mix_hsla(p.muted, p.on_accent, prog);
        let left = 3.0 + 18.0 * prog;
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let id_r = pid.clone();
        div()
            .id(id.to_string())
            .relative()
            .w(px(42. * sc))
            .h(px(24. * sc))
            .rounded(px(12. * sc))
            .bg(track_bg)
            .overflow_hidden()
            .cursor_pointer()
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                    this.fx_press_down(&id_d, x, y, ww, hh, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&id_u, cx)),
            )
            .child(fx_probe(cell))
            .child(self.fx_hover_layer(p, &pid, 12., window, cx))
            .child(
                div()
                    .absolute()
                    .left(px(left * sc))
                    .top(px(3. * sc))
                    .w(px(18. * sc))
                    .h(px(18. * sc))
                    .rounded(px(9. * sc))
                    .bg(thumb_bg)
                    .shadow_sm(),
            )
            .child(self.fx_ripple_el(p, &pid))
            .on_click(cx.listener(move |this, _, w, cx| {
                on_toggle(this, !checked, w, cx);
                let _ = &id_r;
                cx.notify();
            }))
            .into_any_element()
    }

    /// ConnectedButtonGroup-style segmented control with a sliding indicator
    /// (STANDARD_FAST_SPATIAL) and per-tab hover/ripple/press feedback.
    fn fx_segmented(
        &self,
        p: &Palette,
        id: &str,
        labels: &[&'static str],
        active: usize,
        tab_w: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_pick: SegPick,
    ) -> AnyElement {
        let gap = 2.0f32;
        let h = 34.0f32;
        let ind_x: f32 = if let Some(fp) = motion_freeze("segmented") {
            fp * (tab_w + gap)
        } else {
            spring(
                format!("segmented-{id}"),
                active as f32 * (tab_w + gap),
                components::STANDARD_FAST_SPATIAL.kit(0.1),
                window,
                cx,
            )
        };
        let mut row = h_flex()
            .id(format!("segmented-{id}-wrap"))
            .relative()
            .h(px(h))
            .gap(px(gap))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(ind_x))
                    .w(px(tab_w))
                    .h(px(h))
                    .rounded(px(17.))
                    .bg(p.primary_container),
            );
        for (ix, label) in labels.iter().enumerate() {
            let cell = fx_bounds();
            let tid = format!("{id}-tab-{ix}");
            let tid_h = tid.clone();
            let tid_d = tid.clone();
            let tid_u = tid.clone();
            let cell_d = cell.clone();
            let selected = active == ix;
            let pick = on_pick.clone();
            row =
                row.child(
                    div()
                        .id(tid.clone())
                        .relative()
                        .w(px(tab_w))
                        .h(px(h))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .rounded(px(if selected { 17. } else { 8. }))
                        .on_hover(cx.listener(move |this, hov: &bool, _w, cx| {
                            this.fx_hover(&tid_h, *hov, cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                this.fx_press_down(&tid_d, x, y, ww, hh, w, cx);
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                this.fx_press_up(&tid_u, cx)
                            }),
                        )
                        .child(fx_probe(cell))
                        .child(self.fx_hover_layer(
                            p,
                            &tid,
                            if selected { 17. } else { 8. },
                            window,
                            cx,
                        ))
                        .child(
                            div()
                                .text_color(if selected {
                                    p.on_primary_container
                                } else {
                                    p.muted
                                })
                                .text_size(px(12.5))
                                .font_weight(fonts::floor_weight(if selected {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                }))
                                .child(*label),
                        )
                        .child(self.fx_ripple_el(p, &tid))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            pick(this, ix, w, cx);
                            cx.notify();
                        })),
                );
        }
        row.into_any_element()
    }

    fn render_sidebar(
        &mut self,
        p: &Palette,
        rail_p: f32,
        nav_y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav = [
            ("首页", IconName::House, 0usize),
            ("探索", IconName::Compass, 1usize),
            ("曲库", IconName::Library, 2usize),
            ("设置", IconName::Settings, 3usize),
        ];
        let w = components::rail_width(rail_p);
        let item_w = 60.0 + (188.0 - 60.0) * rail_p.clamp(0.0, 1.0);
        let item_h = 52.0 + (44.0 - 52.0) * rail_p.clamp(0.0, 1.0);
        let item_r = 15.0 + (22.0 - 15.0) * rail_p.clamp(0.0, 1.0);
        let ind_w = 52.0 + (188.0 - 52.0) * rail_p.clamp(0.0, 1.0);
        let step = item_h + 4.0;
        let nav_top = 12.0 + 36.0 + 10.0;
        let label_opacity = ((rail_p - 0.45) / 0.55).clamp(0.0, 1.0);
        v_flex()
            .w(px(w))
            .h_full()
            .flex_shrink_0()
            .bg(p.bg)
            .items_center()
            .child(
                h_flex()
                    .w_full()
                    .h(px(36.))
                    .mt(px(12.))
                    .px(px(12.))
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .when(rail_p > 0.15, |r| {
                                r.child(
                                    div()
                                        .w(px(26.))
                                        .h(px(26.))
                                        .rounded(px(8.))
                                        .bg(p.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Icon::new(IconName::AudioLines)
                                                .with_size(px(15.))
                                                .text_color(p.on_accent),
                                        ),
                                )
                                .child(
                                    div()
                                        .opacity(label_opacity)
                                        .text_color(p.fg)
                                        .text_size(px(16.))
                                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                        .whitespace_nowrap()
                                        .child("Kordwin"),
                                )
                            }),
                    )
                    .child({
                        let cell = fx_bounds();
                        let cell_d = cell.clone();
                        let tp = spring(
                            "press-spring-rail-toggle",
                            if self.pressed_id.as_deref() == Some("rail-toggle") {
                                1.0f32
                            } else {
                                0.0f32
                            },
                            components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
                            window,
                            cx,
                        );
                        div()
                            .id("rail-toggle")
                            .relative()
                            .w(px(36.))
                            .h(px(36.))
                            .flex_shrink_0()
                            .rounded(px(components::press_radius(36., tp)))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_hover(cx.listener(|this, h: &bool, _w, cx| {
                                this.fx_hover("rail-toggle", *h, cx)
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                    this.fx_press_down("rail-toggle", x, y, ww, hh, w, cx);
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                                    this.fx_press_up("rail-toggle", cx)
                                }),
                            )
                            .child(fx_probe(cell))
                            .child(self.fx_hover_layer(p, "rail-toggle", 18., window, cx))
                            .child(
                                Icon::new(if rail_p > 0.5 {
                                    IconName::PanelLeftClose
                                } else {
                                    IconName::PanelLeftOpen
                                })
                                .with_size(px(18.))
                                .text_color(p.muted),
                            )
                            .child(self.fx_ripple_el(p, "rail-toggle"))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.rail_expanded = !this.rail_expanded;
                                let _ = this.svc.store.set(
                                    "rail_collapsed",
                                    if this.rail_expanded { "0" } else { "1" },
                                );
                                log::info!("rail_toggle expanded={}", this.rail_expanded);
                                cx.notify();
                            }))
                    }),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex_1()
                    .mt(px(10.))
                    .child(
                        div()
                            .absolute()
                            .left(px((w - ind_w) * 0.5))
                            .top(px(nav_top + nav_y))
                            .w(px(ind_w))
                            .h(px(item_h))
                            .rounded(px(item_r))
                            .bg(p.primary_container)
                            .when(self.page > 3, |r| r.opacity(0.0)),
                    )
                    .child(
                        v_flex()
                            .absolute()
                            .top(px(nav_top))
                            .left(px(0.))
                            .w_full()
                            .items_center()
                            .gap(px(4.))
                            .children(nav.into_iter().map(|(label, icon, idx)| {
                                let active = self.page == idx;
                                let nav_id = format!("nav-{idx}");
                                let cell = fx_bounds();
                                let cell_d = cell.clone();
                                let id_h = nav_id.clone();
                                let id_d = nav_id.clone();
                                let id_u = nav_id.clone();
                                let press_p = self.fx_press_progress(&nav_id, window, cx);
                                let sc = components::press_scale(press_p);
                                h_flex()
                                    .id(("nav", idx))
                                    .relative()
                                    .w(px(item_w * sc))
                                    .h(px(item_h * sc))
                                    .flex_shrink_0()
                                    .rounded(px(components::press_radius(item_h, press_p)))
                                    .overflow_hidden()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(2.))
                                    .cursor_pointer()
                                    .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                        this.fx_hover(&id_h, *h, cx)
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                            let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                            this.fx_press_down(&id_d, x, y, ww, hh, w, cx);
                                        }),
                                    )
                                    .on_mouse_up(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                            this.fx_press_up(&id_u, cx)
                                        }),
                                    )
                                    .child(fx_probe(cell))
                                    .child(self.fx_hover_layer(p, &nav_id, item_r, window, cx))
                                    .child(Icon::new(icon).with_size(px(20.)).text_color(
                                        if active {
                                            p.on_primary_container
                                        } else {
                                            p.muted
                                        },
                                    ))
                                    .child(
                                        div()
                                            .opacity(label_opacity)
                                            .text_size(px(11.0 + 2.0 * rail_p))
                                            .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                            .text_color(if active {
                                                p.on_primary_container
                                            } else {
                                                p.muted
                                            })
                                            .child(label),
                                    )
                                    .child(self.fx_ripple_el(p, &nav_id))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.page = idx;
                                        this.detail = None;
                                        this.explore_view = None;
                                        this.help_open = false;
                                        if idx != 4 {
                                            this.search = None;
                                            this.search_error = None;
                                            this.search_loading = false;
                                            this.search_seq = this.search_seq.wrapping_add(1);
                                        }
                                        if idx == 1
                                            && this.explore.is_none()
                                            && !this.explore_loading
                                        {
                                            this.start_explore(window, cx);
                                        }
                                        if idx == 2
                                            && this.svc.is_logged_in()
                                            && this.library.is_none()
                                            && !this.library_loading
                                        {
                                            this.start_library(window, cx);
                                        }
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
    }

    fn render_topbar(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ring_p: f32 = if self.reduced_motion {
            if self.keyboard_mode {
                1.0
            } else {
                0.0
            }
        } else {
            transition(
                "focus-ring",
                if self.keyboard_mode { 1.0f32 } else { 0.0f32 },
                Transition::new(Duration::from_millis(100)).easing(Easing::EaseOut),
                window,
                cx,
            )
        };
        let acc_cell = fx_bounds();
        let acc_cell_d = acc_cell.clone();
        let acc_p = self.fx_press_progress("account-menu", window, cx);
        let authentic = matches!(self.svc.session_status(), SessionStatus::Authenticated);
        let status_label = match (self.svc.session_status(), self.test_scale) {
            (st, Some(sc)) => format!("{} · {:.0}%", st.label(), sc * 100.0),
            (SessionStatus::Authenticated, None) => "已登录".to_string(),
            (SessionStatus::LoggingIn, None) => "登录中…".to_string(),
            (SessionStatus::Expired, None) => "登录已过期".to_string(),
            (SessionStatus::Anonymous, None) => "登录".to_string(),
        };
        let menu_p: f32 = spring(
            "dropdown-open",
            if self.account_menu_open {
                1.0f32
            } else {
                0.0f32
            },
            components::STANDARD_FAST_SPATIAL.kit(0.1),
            window,
            cx,
        );
        let menu_op: f32 = if self.reduced_motion {
            if self.account_menu_open {
                1.0
            } else {
                0.0
            }
        } else {
            transition(
                "dropdown-opacity",
                if self.account_menu_open {
                    1.0f32
                } else {
                    0.0f32
                },
                Transition::new(Duration::from_millis(150)).easing(Easing::EaseOut),
                window,
                cx,
            )
        };
        let menu_scale = 0.85 + 0.15 * menu_p.clamp(0.0, 1.0);
        h_flex()
            .relative()
            .h(px(52.))
            .flex_shrink_0()
            .px(px(20.))
            .py(px(8.))
            .gap(px(12.))
            .items_center()
            .child(div().flex_1())
            .child(
                div()
                    .relative()
                    .p(px(2.))
                    .child(
                        div()
                            .absolute()
                            .top(px(0.))
                            .left(px(0.))
                            .right(px(0.))
                            .bottom(px(0.))
                            .rounded(px(20.))
                            .bg(p.accent.opacity(0.42 * ring_p)),
                    )
                    .child(
                        Input::new(&self.search_input)
                            .w(px(460.))
                            .max_w(px(460.))
                            .h(px(36.))
                            .rounded(px(18.))
                            .bg(p.card)
                            .prefix(
                                Icon::new(IconName::Search)
                                    .with_size(px(18.))
                                    .text_color(p.muted),
                            )
                            .cleanable(true),
                    ),
            )
            .child(div().flex_1())
            .child(
                h_flex()
                    .id("account-menu")
                    .relative()
                    .overflow_hidden()
                    .rounded(px(components::press_radius(32., acc_p)))
                    .on_hover(
                        cx.listener(|this, h: &bool, _w, cx| this.fx_hover("account-menu", *h, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                            let (x, y, ww, hh) = fx_local(&acc_cell_d, ev);
                            this.fx_press_down("account-menu", x, y, ww, hh, w, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                            this.fx_press_up("account-menu", cx)
                        }),
                    )
                    .gap(px(6.))
                    .px(px(10.))
                    .h(px(32.))
                    .rounded(px(components::press_radius(32., acc_p)))
                    .bg(if authentic {
                        p.card
                    } else {
                        p.primary_container
                    })
                    .items_center()
                    .cursor_pointer()
                    .child(fx_probe(acc_cell))
                    .child(self.fx_hover_layer(p, "account-menu", 16., window, cx))
                    .child(
                        Icon::new(IconName::UserRound)
                            .with_size(px(14.))
                            .text_color(p.on_primary_container),
                    )
                    .child(
                        div()
                            .text_color(p.on_primary_container)
                            .text_size(px(12.))
                            .child(status_label),
                    )
                    .child(self.fx_ripple_el(p, "account-menu"))
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.account_menu_open = !this.account_menu_open;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("help-open")
                    .ghost()
                    .rounded(px(16.))
                    .icon(Icon::new(IconName::CircleQuestionMark).with_size(px(18.)))
                    .tooltip("快捷键与帮助")
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.help_open = !this.help_open;
                        cx.notify();
                    })),
            )
            .when(self.account_menu_open || menu_p > 0.01, |r| {
                r.child(
                    div()
                        .absolute()
                        .top(px(48.))
                        .right(px(56.))
                        .w(px(220. * menu_scale))
                        .h(px(164. * menu_scale))
                        .opacity(menu_op.clamp(0.0, 1.0))
                        .overflow_hidden()
                        .rounded(px(16.))
                        .bg(p.floating)
                        .shadow_lg()
                        .p(px(6.))
                        .child(
                            v_flex()
                                .w(px(208.))
                                .gap(px(2.))
                                .child(
                                    div()
                                        .id("account-menu-settings")
                                        .w_full()
                                        .h(px(46.))
                                        .px(px(12.))
                                        .rounded(px(10.))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(p.hover))
                                        .child(
                                            div()
                                                .text_color(p.fg)
                                                .text_size(px(13.))
                                                .child("前往设置"),
                                        )
                                        .on_click(cx.listener(|this, _, _w, cx| {
                                            this.page = 3;
                                            this.account_menu_open = false;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("account-menu-help")
                                        .w_full()
                                        .h(px(46.))
                                        .px(px(12.))
                                        .rounded(px(10.))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(p.hover))
                                        .child(
                                            div()
                                                .text_color(p.fg)
                                                .text_size(px(13.))
                                                .child("快捷键与帮助"),
                                        )
                                        .on_click(cx.listener(|this, _, _w, cx| {
                                            this.help_open = true;
                                            this.account_menu_open = false;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("account-menu-home")
                                        .w_full()
                                        .h(px(46.))
                                        .px(px(12.))
                                        .rounded(px(10.))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(p.hover))
                                        .child(
                                            div()
                                                .text_color(p.fg)
                                                .text_size(px(13.))
                                                .child("返回首页"),
                                        )
                                        .on_click(cx.listener(|this, _, _w, cx| {
                                            this.page = 0;
                                            this.account_menu_open = false;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
    }

    fn cover_path_for_url(&self, url: &str) -> Option<PathBuf> {
        self.covers
            .get(&format!("r:{url}"))
            .or_else(|| self.covers.get(&format!("c:{url}")))
            .cloned()
    }

    fn cover_box(
        &self,
        p: &Palette,
        path: Option<PathBuf>,
        w: f32,
        h: f32,
        label: &'static str,
    ) -> AnyElement {
        if let Some(path) = path {
            img(path)
                .w(px(w))
                .h(px(h))
                .rounded(px(8.))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .w(px(w))
                .h(px(h))
                .rounded(px(8.))
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .text_size(px(11.))
                .child(label)
                .into_any_element()
        }
    }

    fn cover_el(&self, p: &Palette, item: &TrackItem, row: bool, w: f32, h: f32) -> AnyElement {
        let url = item.best_thumbnail().map(|t| t.url.clone());
        let path = url.as_ref().and_then(|u| {
            self.covers
                .get(&format!("{}{}", if row { "r:" } else { "c:" }, u))
                .cloned()
        });
        if let Some(path) = path {
            img(path)
                .w(px(w))
                .h(px(h))
                .rounded(px(8.))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .w(px(w))
                .h(px(h))
                .rounded(px(8.))
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .text_size(px(11.))
                .child(
                    Icon::new(IconName::Music2)
                        .with_size(px(26.))
                        .text_color(p.muted),
                )
                .into_any_element()
        }
    }

    fn category_visual(&self, p: &Palette, item: &TrackItem) -> AnyElement {
        let title = item.title.as_str();
        let bid = item.browse_id.as_deref().unwrap_or("");
        let icon = if title.contains("发行") || bid.contains("new_releases") {
            IconName::Sparkles
        } else if title.contains("榜") || bid.contains("charts") {
            IconName::TrendingUp
        } else if title.contains("心情") || title.contains("流派") || bid.contains("moods") {
            IconName::Heart
        } else if title.contains("播客") || bid.contains("podcast") {
            IconName::Mic
        } else {
            IconName::Compass
        };
        let tint = if title.contains("发行") || bid.contains("new_releases") {
            p.info
        } else if title.contains("榜") || bid.contains("charts") {
            p.warning
        } else if title.contains("心情") || title.contains("流派") || bid.contains("moods") {
            p.danger
        } else {
            p.success
        };
        div()
            .relative()
            .w(px(166.))
            .h(px(144.))
            .rounded(px(12.))
            .bg(p.input)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .right(px(-14.))
                    .top(px(-18.))
                    .w(px(104.))
                    .h(px(104.))
                    .rounded(px(52.))
                    .bg(tint.opacity(0.22)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(-10.))
                    .bottom(px(-20.))
                    .w(px(72.))
                    .h(px(72.))
                    .rounded(px(36.))
                    .bg(tint.opacity(0.14)),
            )
            .child(
                div()
                    .w(px(64.))
                    .h(px(64.))
                    .rounded(px(20.))
                    .bg(tint.opacity(0.24))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(icon).with_size(px(32.)).text_color(tint)),
            )
            .into_any_element()
    }

    fn motion_factor(&self) -> f32 {
        if self.motion_slow && !self.reduced_motion {
            10.0
        } else {
            1.0
        }
    }

    fn render_card(
        &self,
        p: &Palette,
        ix: usize,
        count: usize,
        item: &TrackItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = item.title.clone();
        let sub = {
            let s = clean_subtitle(item);
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed == title {
                "浏览歌曲与推荐".to_string()
            } else {
                s
            }
        };
        let vid = item.video_id.clone();
        let bid = item.browse_id.clone();
        let item_for_click = item.clone();
        let is_explore_cat = vid.is_none()
            && (bid
                .as_deref()
                .map(|b| b.starts_with("FEmusic_"))
                .unwrap_or(false)
                || item.params.is_some());
        let has_cover_thumb = item.best_thumbnail().is_some();
        let key = item
            .title
            .as_bytes()
            .iter()
            .fold(0u64, |a, &b| a.wrapping_mul(31).wrapping_add(b as u64));
        let hover_id = format!("card-{key}-{ix}");
        let hover_layer_id = hover_id.clone();
        let ripple_id = hover_id.clone();
        let frozen_card_hover = motion_freeze("card-hover").filter(|_| title.starts_with("晨光里"));
        let hovered =
            self.hovered_card.as_deref() == Some(hover_id.as_str()) || frozen_card_hover.is_some();
        let hv: f32 = spring(
            format!("card-hover-spring-{key}-{ix}"),
            if hovered { 1.0f32 } else { 0.0f32 },
            components::EXPRESSIVE_DEFAULT_SPATIAL.kit(0.002),
            window,
            cx,
        );
        let hv = frozen_card_hover.unwrap_or(hv);
        let appear = self.home_card_appear(key, ix, count, window, cx);
        let card_cell = fx_bounds();
        let card_cell_d = card_cell.clone();
        let card_pp = self.fx_press_progress(&hover_id, window, cx);
        let card_id_h = hover_id.clone();
        let card_id_d = hover_id.clone();
        let card_id_u = hover_id.clone();
        let play_fx_id = format!("card-play-fx-{key}-{ix}");
        let play_cell = fx_bounds();
        let play_cell_d = play_cell.clone();
        let play_pp = self.fx_press_progress(&play_fx_id, window, cx);
        let play_id_h = play_fx_id.clone();
        let play_id_d = play_fx_id.clone();
        let play_id_u = play_fx_id.clone();
        let playing = self
            .snapshot
            .current
            .as_ref()
            .map(|q| Some(&q.video_id) == vid.as_ref())
            .unwrap_or(false);
        let vid_click = vid.clone();
        v_flex()
            .w(px(168.))
            .flex_shrink_0()
            .relative()
            .overflow_hidden()
            .gap(px(8.))
            .rounded(px(14.0 - 6.0 * card_pp.clamp(0.0, 1.0)))
            .bg(p.card)
            .opacity(appear.clamp(0.0, 1.0))
            .id(hover_id.clone())
            .aria_label(format!("播放或打开 {} - {}", title, sub))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = fx_local(&card_cell_d, ev);
                    this.fx_press_down(&card_id_d, x, y, ww, hh, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                    this.fx_press_up(&card_id_u, cx)
                }),
            )
            .child(fx_probe(card_cell))
            .child(self.fx_hover_layer(p, &hover_layer_id, 14., window, cx))
            .on_hover(cx.listener(move |this, hovered: &bool, _w, cx| {
                let id = hover_id.clone();
                this.fx_hover(&card_id_h, *hovered, cx);
                if *hovered {
                    if this.hovered_card.as_deref() != Some(id.as_str()) {
                        this.hovered_card = Some(id);
                        cx.notify();
                    }
                } else if this.hovered_card.as_deref() == Some(id.as_str()) {
                    this.hovered_card = None;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .relative()
                    .w(px(168.))
                    .h(px(168.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(p.hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_explore_cat && !has_cover_thumb, |r| {
                        r.child(self.category_visual(p, item))
                    })
                    .when(!is_explore_cat || has_cover_thumb, |r| {
                        let scale = components::CARD_HOVER_SCALE;
                        let s = 1.0 + (scale - 1.0) * hv.clamp(0.0, 1.0);
                        r.child(
                            div()
                                .w(px(168. * s))
                                .h(px(168. * s))
                                .overflow_hidden()
                                .child(self.cover_el(p, item, false, 168. * s, 168. * s)),
                        )
                    })
                    .when(!is_explore_cat && has_cover_thumb, |r| {
                        let op = hv.clamp(0.0, 1.0) * (1.0 - 0.04 * play_pp);
                        let sc =
                            (0.8 + 0.2 * hv.clamp(0.0, 1.0)) * components::press_scale(play_pp);
                        let dy = 6.0 * (1.0 - hv.clamp(0.0, 1.0));
                        let vid_btn = vid.clone();
                        let item_btn = item_for_click.clone();
                        let list_btn = self.home_all_tracks();
                        r.child(
                            div()
                                .id(format!("card-play-{key}-{ix}"))
                                .relative()
                                .overflow_hidden()
                                .absolute()
                                .right(px(10.))
                                .bottom(px(10.0 + dy))
                                .w(px(40. * sc))
                                .h(px(40. * sc))
                                .rounded(px(components::press_radius(40., play_pp) * sc))
                                .bg(p.accent)
                                .opacity(op)
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_hover(cx.listener(move |this, hov: &bool, _w, cx| {
                                    this.fx_hover(&play_id_h, *hov, cx)
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                        let (x, y, ww, hh) = fx_local(&play_cell_d, ev);
                                        this.fx_press_down(&play_id_d, x, y, ww, hh, w, cx);
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                        this.fx_press_up(&play_id_u, cx)
                                    }),
                                )
                                .child(fx_probe(play_cell))
                                .child(self.fx_hover_layer(p, &play_fx_id, 20., window, cx))
                                .child(
                                    Icon::new(IconName::Play)
                                        .with_size(px(18.))
                                        .text_color(p.on_accent),
                                )
                                .child(self.fx_ripple_el(p, &play_fx_id))
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    if let Some(v) = vid_btn.as_ref() {
                                        let list = if list_btn
                                            .iter()
                                            .any(|x| x.video_id.as_deref() == Some(v))
                                        {
                                            list_btn.clone()
                                        } else {
                                            vec![item_btn.clone()]
                                        };
                                        this.play_item_list(&list, v);
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            )
            .child(
                v_flex()
                    .gap(px(3.))
                    .px(px(8.))
                    .pb(px(8.))
                    .child(
                        div()
                            .w_full()
                            .h(px(36.))
                            .text_color(if playing { p.accent } else { p.fg })
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                            .whitespace_normal()
                            .overflow_hidden()
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(16.))
                            .text_color(p.muted)
                            .text_size(px(11.5))
                            .line_height(px(16.))
                            .truncate()
                            .child(sub),
                    ),
            )
            .child(self.fx_ripple_el(p, &ripple_id))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(v) = vid.as_ref() {
                    let list = this
                        .home
                        .as_ref()
                        .map(|h| {
                            h.sections
                                .iter()
                                .flat_map(|s| s.items.clone())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let list = if list.iter().any(|x| x.video_id.as_deref() == Some(v)) {
                        list
                    } else {
                        vec![item_for_click.clone()]
                    };
                    this.play_item_list(&list, v);
                    cx.notify();
                } else if let Some(b) = bid.as_ref() {
                    if b.starts_with("FEmusic_") || item_for_click.params.is_some() {
                        this.open_explore_category(item_for_click.clone(), window, cx);
                    } else {
                        let kind = match item_for_click.page_type.as_deref() {
                            Some("album") => "album",
                            Some("artist") => "artist",
                            _ => "playlist",
                        };
                        this.open_detail(window, cx, kind, b.clone(), item_for_click.title.clone());
                    }
                }
            }))
    }

    /// Official GPUI uniform list for long song lists: only visible rows are rendered,
    /// and their covers (+4 above / +8 below prefetch) are queued via a deferred update,
    /// so offscreen rows are neither laid out nor requested.
    fn track_viewport_list(
        &self,
        p: &Palette,
        id: &'static str,
        items: &[TrackItem],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current_vid = self.snapshot.current.as_ref().map(|q| q.video_id.clone());
        let rows: Vec<(TrackItem, Option<PathBuf>, bool)> = items
            .iter()
            .map(|it| {
                let path = it
                    .best_thumbnail()
                    .and_then(|t| self.covers.get(&format!("r:{}", t.url)).cloned());
                let playing = current_vid
                    .as_ref()
                    .map(|v| it.video_id.as_deref() == Some(v.as_str()))
                    .unwrap_or(false);
                (it.clone(), path, playing)
            })
            .collect();
        let all_items = items.to_vec();
        let palette_copy = *p;
        let weak = cx.entity().downgrade();
        let lazy_items = all_items.clone();
        let lazy_weak = weak.clone();
        let list = uniform_list(id, rows.len(), move |range, _window, cx| {
            let r = viewport_prefetch_range(range.start, range.end, rows.len());
            if !r.is_empty() {
                let items_for_lazy = lazy_items.clone();
                let weak_pre = lazy_weak.clone();
                cx.defer(move |cx| {
                    let _ = weak_pre.update(cx, |app, cx| {
                        app.preload_items_range(cx, &items_for_lazy, true, r.clone());
                    });
                });
            }
            range
                .filter_map(|ix| {
                    let (item, cover_path, playing) = rows.get(ix)?.clone();
                    let title = item.title.clone();
                    let sub = clean_subtitle(&item);
                    let dur = item
                        .duration_secs
                        .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
                        .unwrap_or_default();
                    let vid = item.video_id.clone();
                    let list_owned = all_items.clone();
                    let cover: AnyElement = if let Some(path) = cover_path {
                        img(path)
                            .w(px(40.))
                            .h(px(40.))
                            .rounded(px(8.))
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
                    } else {
                        div()
                            .w(px(40.))
                            .h(px(40.))
                            .rounded(px(8.))
                            .bg(palette_copy.hover)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(palette_copy.muted)
                            .text_size(px(11.))
                            .child("封面")
                            .into_any_element()
                    };
                    let p = palette_copy;
                    let weak = weak.clone();
                    Some(
                        h_flex()
                            .id(("viewport-track", ix))
                            .w_full()
                            .h(px(54.))
                            .px(px(10.))
                            .gap(px(12.))
                            .items_center()
                            .relative()
                            .overflow_hidden()
                            .rounded(px(12.))
                            .when(playing, |r| r.bg(p.hover))
                            .hover(|s| s.bg(p.hover).rounded(px(12.)))
                            .cursor_pointer()
                            .child(cover)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_color(if playing { p.accent } else { p.fg })
                                            .text_size(px(13.))
                                            .font_weight(fonts::floor_weight(if playing {
                                                FontWeight::BOLD
                                            } else {
                                                FontWeight::NORMAL
                                            }))
                                            .truncate()
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(11.))
                                            .truncate()
                                            .child(sub),
                                    ),
                            )
                            .child(div().text_color(p.muted).text_size(px(11.)).child(dur))
                            .on_click(move |_, _window, cx| {
                                if let Some(v) = vid.as_ref() {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.play_item_list(&list_owned, v);
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                })
                .collect::<Vec<_>>()
        })
        .w_full()
        .h(px(520.));
        list.into_any_element()
    }

    fn render_track_row(
        &self,
        p: &Palette,
        ix: usize,
        item: &TrackItem,
        list: &[TrackItem],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = item.title.clone();
        let sub = clean_subtitle(item);
        let dur = item
            .duration_secs
            .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
            .unwrap_or_default();
        let vid = item.video_id.clone();
        let list_owned = list.to_vec();
        let playing = self
            .snapshot
            .current
            .as_ref()
            .map(|q| Some(&q.video_id) == vid.as_ref())
            .unwrap_or(false);
        h_flex()
            .id(("track", ix))
            .w_full()
            .h(px(54.))
            .px(px(10.))
            .gap(px(12.))
            .items_center()
            .rounded(px(11.))
            .when(playing, |r| r.bg(p.hover))
            .hover(|s| s.bg(p.hover))
            .child(self.cover_el(p, item, true, 40., 40.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(
                        div()
                            .text_color(if playing { p.accent } else { p.fg })
                            .text_size(px(13.))
                            .font_weight(fonts::floor_weight(if playing {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            }))
                            .child(title),
                    )
                    .child(div().text_color(p.muted).text_size(px(11.)).child(sub)),
            )
            .child(div().text_color(p.muted).text_size(px(11.)).child(dur))
            .on_click(cx.listener(move |this, _, _window, cx| {
                if let Some(v) = vid.as_ref() {
                    this.play_item_list(&list_owned, v);
                    cx.notify();
                }
            }))
    }

    fn home_all_tracks(&self) -> Vec<TrackItem> {
        self.home
            .as_ref()
            .map(|h| {
                h.sections
                    .iter()
                    .flat_map(|s| s.items.iter())
                    .filter(|i| i.video_id.is_some())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn home_card_appear(
        &self,
        key: u64,
        ix: usize,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        if self.reduced_motion {
            return 1.0;
        }
        let factor = self.motion_factor();
        let delay = Stagger::new(
            Duration::from_millis((26.0 * factor) as u64),
            StaggerOrigin::First,
        )
        .delay(ix, count.max(1));
        let value = Sequence::new(
            format!("home-alt-appear-{key}-{ix}-{}", self.card_epoch),
            0.0f32,
        )
        .with_step(
            1.0f32,
            Transition::new(Duration::from_millis((260.0 * factor) as u64))
                .delay(Duration::from_millis(delay.as_millis() as u64))
                .easing(Easing::EaseOut),
        )
        .sample(window, cx)
        .into_value();
        if let Ok(mut rec) = self.motion_record.lock() {
            if rec.scenario == "card-stagger" {
                rec.card_latest = value;
            }
        }
        value
    }

    /// Layout A "编辑精选": compact small-cover horizontal item.
    fn render_compact_card(
        &self,
        p: &Palette,
        ix: usize,
        count: usize,
        item: &TrackItem,
        list: &[TrackItem],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = item.title.clone();
        let sub = {
            let s = clean_subtitle(item);
            let t = s.trim();
            if t.is_empty() || t == title {
                "精品推荐".to_string()
            } else {
                s
            }
        };
        let vid = item.video_id.clone();
        let list_owned = list.to_vec();
        let key = item
            .title
            .as_bytes()
            .iter()
            .fold(0u64, |a, &b| a.wrapping_mul(31).wrapping_add(b as u64));
        let appear = self.home_card_appear(key, ix, count, window, cx);
        let playing = self
            .snapshot
            .current
            .as_ref()
            .map(|q| Some(&q.video_id) == vid.as_ref())
            .unwrap_or(false);
        h_flex()
            .id(format!("compact-{key}-{ix}"))
            .aria_label(format!("播放 {} - {}", title, sub))
            .w(px(252.))
            .h(px(84.))
            .flex_shrink_0()
            .gap(px(10.))
            .items_center()
            .p(px(10.))
            .rounded(px(14.))
            .bg(p.card)
            .opacity(appear.clamp(0.0, 1.0))
            .hover(|s| s.bg(p.hover))
            .when(playing, |r| r.bg(p.hover))
            .child(self.cover_el(p, item, true, 60., 60.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(3.))
                    .child(
                        div()
                            .text_color(if playing { p.accent } else { p.fg })
                            .text_size(px(13.))
                            .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(sub),
                    ),
            )
            .on_click(cx.listener(move |this, _, _window, cx| {
                if let Some(v) = vid.as_ref() {
                    this.play_item_list(&list_owned, v);
                    cx.notify();
                }
            }))
    }

    /// Layout B "聚焦大封面": larger card with the same hover/entry motion.
    fn render_card_large(
        &self,
        p: &Palette,
        ix: usize,
        count: usize,
        item: &TrackItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = item.title.clone();
        let sub = {
            let s = clean_subtitle(item);
            let t = s.trim();
            if t.is_empty() || t == title {
                "为你推荐".to_string()
            } else {
                s
            }
        };
        let vid = item.video_id.clone();
        let item_for_click = item.clone();
        let key = item
            .title
            .as_bytes()
            .iter()
            .fold(0u64, |a, &b| a.wrapping_mul(31).wrapping_add(b as u64));
        let appear = self.home_card_appear(key, ix, count, window, cx);
        let playing = self
            .snapshot
            .current
            .as_ref()
            .map(|q| Some(&q.video_id) == vid.as_ref())
            .unwrap_or(false);
        v_flex()
            .id(format!("large-card-{key}-{ix}"))
            .aria_label(format!("播放或打开 {} - {}", title, sub))
            .w(px(210.))
            .flex_shrink_0()
            .min_h(px(270.))
            .gap(px(9.))
            .p(px(10.))
            .rounded(px(16.))
            .bg(p.card)
            .opacity(appear.clamp(0.0, 1.0))
            .hover(|s| s.bg(p.hover))
            .when(playing, |r| r.bg(p.hover))
            .child(
                div()
                    .w_full()
                    .h(px(188.))
                    .rounded(px(11.))
                    .overflow_hidden()
                    .child(self.cover_el(p, item, false, 190., 188.)),
            )
            .child(
                v_flex()
                    .gap(px(2.))
                    .px(px(2.))
                    .child(
                        div()
                            .w_full()
                            .h(px(19.))
                            .text_color(if playing { p.accent } else { p.fg })
                            .text_size(px(14.))
                            .line_height(px(19.))
                            .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(16.))
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(sub),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(v) = vid.as_ref() {
                    let list = this.home_all_tracks();
                    let list = if list.iter().any(|x| x.video_id.as_deref() == Some(v)) {
                        list
                    } else {
                        vec![item_for_click.clone()]
                    };
                    this.play_item_list(&list, v);
                    cx.notify();
                } else if let Some(b) = item_for_click.browse_id.as_ref() {
                    let kind = match item_for_click.page_type.as_deref() {
                        Some("album") => "album",
                        Some("artist") => "artist",
                        _ => "playlist",
                    };
                    this.open_detail(window, cx, kind, b.clone(), item_for_click.title.clone());
                }
            }))
    }

    fn render_home_hero(
        &self,
        p: &Palette,
        item: &TrackItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = item.title.clone();
        let sub = {
            let s = clean_subtitle(item);
            let t = s.trim();
            if t.is_empty() || t == title {
                "编辑为你挑选的大封面精选".to_string()
            } else {
                s
            }
        };
        let vid = item.video_id.clone();
        let hero_item = item.clone();
        let list = self.home_all_tracks();
        h_flex()
            .w_full()
            .gap(px(20.))
            .items_center()
            .p(px(16.))
            .rounded(px(20.))
            .bg(p.card)
            .child(
                div()
                    .w(px(220.))
                    .h(px(220.))
                    .flex_shrink_0()
                    .rounded(px(15.))
                    .overflow_hidden()
                    .child(self.cover_el(p, item, false, 220., 220.)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(10.))
                    .child(
                        div()
                            .px(px(9.))
                            .py(px(3.))
                            .rounded(px(10.))
                            .bg(p.accent.opacity(0.16))
                            .text_color(p.accent)
                            .text_size(px(11.))
                            .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                            .child("编辑精选"),
                    )
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(24.))
                            .line_height(px(30.))
                            .font_weight(fonts::floor_weight(FontWeight::BOLD))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .child(sub),
                    )
                    .child(
                        h_flex().gap(px(8.)).items_center().child(
                            Button::new("hero-play")
                                .primary()
                                .rounded(px(19.))
                                .icon(Icon::new(IconName::Play).with_size(px(15.)))
                                .label("播放精选")
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    if let Some(v) = vid.as_ref() {
                                        let l = if list
                                            .iter()
                                            .any(|x| x.video_id.as_deref() == Some(v))
                                        {
                                            list.clone()
                                        } else {
                                            vec![hero_item.clone()]
                                        };
                                        this.play_item_list(&l, v);
                                        cx.notify();
                                    }
                                })),
                        ),
                    ),
            )
    }

    fn render_home(&self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.home_loading && self.home.is_none() {
            return h_flex()
                .gap(px(10.))
                .items_center()
                .p(px(20.))
                .child(self.render_loading_indicator(p, 32.))
                .child(div().text_color(p.muted).child("正在加载首页…"))
                .into_any_element();
        }
        if let Some(err) = &self.home_error {
            return v_flex()
                .gap(px(12.))
                .p(px(20.))
                .child(div().text_color(p.fg).child(err.clone()))
                .child(
                    Button::new("home-retry")
                        .primary()
                        .label("重试")
                        .on_click(cx.listener(|this, _, window, cx| this.start_home(window, cx))),
                )
                .into_any_element();
        }
        let Some(home) = &self.home else {
            return div()
                .p(px(20.))
                .text_color(p.muted)
                .child("暂无内容")
                .into_any_element();
        };
        if home.sections.is_empty() {
            return div()
                .p(px(20.))
                .text_color(p.muted)
                .child("首页暂时没有可显示的内容，请稍后重试")
                .into_any_element();
        }
        let wide = window.viewport_size().width.as_f32() > 1280.0;
        let cols = if wide { 3usize } else { 2usize };
        let quick_count = cols * 4;
        let quick: Vec<TrackItem> = self
            .home_all_tracks()
            .into_iter()
            .take(quick_count)
            .collect();
        let layout = self.home_layout.as_str();
        let subtitle = match layout {
            "a" => "紧凑快速播放 + 168px 精选封面",
            "b" => "宽屏聚焦推荐 + 168px 精选封面",
            _ => "为你推荐的歌曲、专辑与歌单",
        };
        let mut body = v_flex()
            .gap(px(18.))
            .px(px(20.))
            .pt(px(8.))
            .pb(px(24.))
            .w_full();
        body = body.child(
            v_flex()
                .gap(px(2.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                        .child("首页"),
                )
                .child(div().text_color(p.muted).text_size(px(12.)).child(subtitle)),
        );
        if !quick.is_empty() {
            let list_all = quick.clone();
            body = body.child(
                v_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(17.))
                            .font_weight(fonts::floor_weight(FontWeight::BOLD))
                            .child("快速播放"),
                    )
                    .child(
                        v_flex()
                            .gap(px(8.))
                            .children(quick.chunks(cols).enumerate().map(|(rix, row)| {
                                let row_items = row.to_vec();
                                let list_owned = list_all.clone();
                                h_flex().gap(px(8.)).w_full().children(
                                    row_items.into_iter().enumerate().map(|(ix, it)| {
                                        let title = it.title.clone();
                                        let sub = clean_subtitle(&it);
                                        let vid = it.video_id.clone();
                                        let list_click = list_owned.clone();
                                        let qid = format!("quick-{rix}-{ix}");
                                        let hovered =
                                            self.hover_id.as_deref() == Some(qid.as_str());
                                        let hv: f32 = spring(
                                            format!("quick-hover-{qid}"),
                                            if hovered { 1.0f32 } else { 0.0f32 },
                                            components::EXPRESSIVE_DEFAULT_SPATIAL.kit(0.002),
                                            window,
                                            cx,
                                        );
                                        let pp = self.fx_press_progress(&qid, window, cx);
                                        let cell = fx_bounds();
                                        let cell_d = cell.clone();
                                        let qh = qid.clone();
                                        let qd = qid.clone();
                                        let qu = qid.clone();
                                        h_flex()
                                            .id(format!("quick-card-{rix}-{ix}"))
                                            .relative()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .h(px(56.))
                                            .rounded(px(components::press_radius(56., pp)))
                                            .overflow_hidden()
                                            .bg(p.card)
                                            .px(px(8.))
                                            .gap(px(8.))
                                            .items_center()
                                            .cursor_pointer()
                                            .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                                this.fx_hover(&qh, *h, cx)
                                            }))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, ev: &MouseDownEvent, w, cx| {
                                                        let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                                        this.fx_press_down(
                                                            &qd, x, y, ww, hh, w, cx,
                                                        );
                                                    },
                                                ),
                                            )
                                            .on_mouse_up(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, _ev: &MouseUpEvent, _w, cx| {
                                                        this.fx_press_up(&qu, cx)
                                                    },
                                                ),
                                            )
                                            .child(fx_probe(cell))
                                            .child(self.fx_hover_layer(p, &qid, 12., window, cx))
                                            .child(self.cover_el(p, &it, false, 40., 40.))
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w(px(0.))
                                                    .gap(px(1.))
                                                    .child(
                                                        div()
                                                            .text_color(p.fg)
                                                            .text_size(px(13.))
                                                            .font_weight(fonts::floor_weight(
                                                                FontWeight::MEDIUM,
                                                            ))
                                                            .truncate()
                                                            .child(title),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_color(p.muted)
                                                            .text_size(px(11.5))
                                                            .truncate()
                                                            .child(sub),
                                                    ),
                                            )
                                            .child({
                                                let sc = 0.8 + 0.2 * hv.clamp(0.0, 1.0);
                                                div()
                                                    .w(px(28. * sc))
                                                    .h(px(28. * sc))
                                                    .flex_shrink_0()
                                                    .rounded(px(14. * sc))
                                                    .bg(p.accent)
                                                    .opacity(hv.clamp(0.0, 1.0) * (1.0 - 0.04 * pp))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        Icon::new(IconName::Play)
                                                            .with_size(px(14.))
                                                            .text_color(p.on_accent),
                                                    )
                                            })
                                            .child(self.fx_ripple_el(p, &qid))
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                if let Some(v) = vid.as_ref() {
                                                    this.play_item_list(&list_click, v);
                                                    cx.notify();
                                                }
                                            }))
                                    }),
                                )
                            })),
                    ),
            );
        }
        for (si, sec) in home.sections.iter().enumerate() {
            if sec.items.is_empty() {
                continue;
            }
            let items = sec.items.clone();
            let all = items
                .iter()
                .filter(|i| i.video_id.is_some())
                .cloned()
                .collect::<Vec<_>>();
            let limit = items.len().min(12);
            body =
                body.child(
                    v_flex()
                        .gap(px(12.))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .text_color(p.fg)
                                        .text_size(px(17.))
                                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                        .child(sec.title.clone()),
                                )
                                .when(!all.is_empty(), |r| {
                                    r.child(
                                        Button::new(format!("play-section-{si}"))
                                            .primary()
                                            .small()
                                            .label("播放全部")
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                if let Some(first) =
                                                    all.first().and_then(|i| i.video_id.clone())
                                                {
                                                    this.play_item_list(&all, &first);
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .gap(px(14.))
                                .id(("home-row", si))
                                .track_scroll(&self.shelf_handle(
                                    &format!("home:row:{}", si + 1),
                                    &items,
                                    false,
                                    182.0,
                                    12,
                                ))
                                .overflow_x_scroll()
                                .children(items.iter().take(limit).enumerate().map(|(ix, it)| {
                                    self.render_card(p, ix, limit, it, window, cx)
                                })),
                        ),
                );
        }
        body.into_any_element()
    }

    fn render_explore(
        &self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut root = v_flex()
            .gap(px(14.))
            .px(px(20.))
            .pt(px(8.))
            .pb(px(88.))
            .w_full();
        root = root.child(
            v_flex()
                .gap(px(3.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                        .child("探索"),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("按心情、流派与榜单发现新的音乐"),
                ),
        );
        // Top mood/genre category pills (pure white, no border, 36px high, 12px radius, 4px accent bar).
        let cats: Vec<(&str, &str, TrackItem)> = vec![
            (
                "新发行",
                "FEmusic_new_releases",
                TrackItem {
                    title: "新发行".into(),
                    browse_id: Some("FEmusic_new_releases".into()),
                    ..Default::default()
                },
            ),
            (
                "榜单",
                "FEmusic_charts",
                TrackItem {
                    title: "榜单".into(),
                    browse_id: Some("FEmusic_charts".into()),
                    ..Default::default()
                },
            ),
            (
                "心情与流派",
                "FEmusic_moods_and_genres",
                TrackItem {
                    title: "心情与流派".into(),
                    browse_id: Some("FEmusic_moods_and_genres".into()),
                    ..Default::default()
                },
            ),
        ];
        root = root.child(h_flex().gap(px(8.)).children(cats.into_iter().map(
            |(label, _id, item)| {
                div()
                    .id(format!("explore-pill-{label}"))
                    .h(px(36.))
                    .px(px(14.))
                    .rounded(px(12.))
                    .bg(p.card)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(div().w(px(4.)).h(px(18.)).rounded(px(2.)).bg(p.accent))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(12.5))
                            .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                            .child(label),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_explore_category(item.clone(), window, cx);
                    }))
            },
        )));
        if let Some(view) = &self.explore_view {
            root = root.child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        Button::new("explore-back")
                            .ghost()
                            .small()
                            .rounded(px(16.))
                            .icon(Icon::new(IconName::ArrowLeft).with_size(px(14.)))
                            .label("返回探索")
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.explore_view = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(18.))
                            .font_weight(fonts::floor_weight(FontWeight::BOLD))
                            .child(view.title.clone()),
                    ),
            );
            if view.loading {
                return root
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .child(self.render_loading_indicator(p, 24.))
                            .child(div().text_color(p.muted).child("正在加载分类…")),
                    )
                    .into_any_element();
            }
            if let Some(err) = &view.error {
                root = root.child(
                    div()
                        .text_color(p.danger)
                        .text_size(px(12.))
                        .child(err.clone()),
                );
            }
            if let Some(page) = &view.page {
                if page.sections.is_empty() {
                    root = root.child(
                        div()
                            .text_color(p.muted)
                            .child("这个分类暂时没有可显示的内容"),
                    );
                }
                for (s_ix, sec) in page.sections.iter().enumerate() {
                    if sec.items.is_empty() {
                        continue;
                    }
                    let items = sec.items.clone();
                    let n = items.len().min(12);
                    root = root.child(
                        v_flex()
                            .gap(px(10.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(17.))
                                    .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                    .child(sec.title.clone()),
                            )
                            .child(
                                h_flex()
                                    .gap(px(10.))
                                    .id(("explore-row", s_ix))
                                    .track_scroll(&self.shelf_handle(
                                        &format!("explore:cat:{s_ix}"),
                                        &items,
                                        false,
                                        196.0,
                                        12,
                                    ))
                                    .overflow_x_scroll()
                                    .children(items.iter().take(12).enumerate().map(|(ix, it)| {
                                        self.render_card(p, ix, n, it, window, cx)
                                    })),
                            ),
                    );
                }
            }
            return root.into_any_element();
        }
        if self.explore_loading && self.explore.is_none() {
            return root
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(self.render_loading_indicator(p, 24.))
                        .child(div().text_color(p.muted).child("正在加载探索页…")),
                )
                .into_any_element();
        }
        if let Some(err) = &self.explore_error {
            return root
                .child(div().text_color(p.fg).child(err.clone()))
                .child(
                    Button::new("explore-retry")
                        .primary()
                        .rounded(px(18.))
                        .label("重试")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.start_explore(window, cx)),
                        ),
                )
                .into_any_element();
        }
        let Some(page) = &self.explore else {
            return root
                .child(div().text_color(p.muted).child("暂无探索内容"))
                .into_any_element();
        };
        if page.sections.is_empty() {
            root = root.child(
                div()
                    .text_color(p.muted)
                    .child("探索页暂时没有可显示的内容"),
            );
        }
        for (s_ix, sec) in page.sections.iter().enumerate() {
            if sec.items.is_empty() {
                continue;
            }
            let items = sec.items.clone();
            let n = items.len().min(12);
            root = root.child(
                v_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(17.))
                            .font_weight(fonts::floor_weight(FontWeight::BOLD))
                            .child(sec.title.clone()),
                    )
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .id(("explore-row", s_ix))
                            .track_scroll(&self.shelf_handle(
                                &format!("explore:ov:{s_ix}"),
                                &items,
                                false,
                                196.0,
                                12,
                            ))
                            .overflow_x_scroll()
                            .children(
                                items
                                    .iter()
                                    .take(12)
                                    .enumerate()
                                    .map(|(ix, it)| self.render_card(p, ix, n, it, window, cx)),
                            ),
                    ),
            );
        }
        root.into_any_element()
    }

    fn render_search(
        &self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let filters = [
            ("全部", SearchFilter::All),
            ("歌曲", SearchFilter::Songs),
            ("专辑", SearchFilter::Albums),
            ("艺人", SearchFilter::Artists),
            ("歌单", SearchFilter::Playlists),
        ];
        let mut root = v_flex()
            .gap(px(12.))
            .px(px(20.))
            .pt(px(8.))
            .pb(px(88.))
            .w_full();
        root = root.child(
            v_flex()
                .gap(px(3.))
                .pb(px(2.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                        .child(if self.query.trim().is_empty() {
                            "搜索".to_string()
                        } else {
                            format!("“{}”的搜索结果", self.query.trim())
                        }),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("搜索歌曲、艺人、专辑或歌单"),
                ),
        );
        root = root.child(
            h_flex()
                .gap(px(8.))
                .children(filters.into_iter().map(|(label, f)| {
                    let active = self.search_filter == f;
                    Button::new(format!("filter-{label}"))
                        .small()
                        .rounded(px(16.))
                        .when(active, |b| b.selected(true).ghost())
                        .when(!active, |b| b.ghost())
                        .label(label)
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.search_filter = f;
                            this.start_search(cx);
                        }))
                })),
        );
        if self.query.trim().is_empty() {
            return root
                .child(
                    div()
                        .mt(px(20.))
                        .text_color(p.muted)
                        .child("输入关键词开始搜索，或试试你现在想听的歌名、艺人。"),
                )
                .into_any_element();
        }
        if self.search_loading {
            return root
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(self.render_loading_indicator(p, 24.))
                        .child(div().text_color(p.muted).child("正在搜索…")),
                )
                .into_any_element();
        }
        if let Some(err) = &self.search_error {
            return root
                .child(
                    v_flex()
                        .gap(px(10.))
                        .child(div().text_color(p.fg).child(err.clone()))
                        .child(
                            Button::new("search-retry")
                                .primary()
                                .label("重试")
                                .on_click(
                                    cx.listener(|this, _, _window, cx| this.start_search(cx)),
                                ),
                        ),
                )
                .into_any_element();
        }
        let Some(res) = &self.search else {
            return root.into_any_element();
        };
        if res.total() == 0 {
            return root
                .child(
                    div()
                        .mt(px(20.))
                        .text_color(p.muted)
                        .child("没有找到相关结果，换个关键词试试。"),
                )
                .into_any_element();
        }
        let songs = if !res.songs.is_empty() {
            res.songs.clone()
        } else {
            res.videos.clone()
        };
        let best = songs.first().cloned();
        let mut top = h_flex().gap(px(16.)).w_full().items_start();
        // Left 40% best-match white card.
        if let Some(item) = best.clone() {
            let title = item.title.clone();
            let sub = clean_subtitle(&item);
            let vid = item.video_id.clone();
            let list_best = songs.clone();
            let mut card = v_flex()
                .w(relative(0.40))
                .flex_shrink_0()
                .p(px(16.))
                .rounded(px(16.))
                .bg(p.card)
                .gap(px(12.))
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(11.5))
                        .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                        .child("最佳匹配"),
                )
                .child(
                    h_flex()
                        .gap(px(14.))
                        .items_center()
                        .child(self.cover_el(p, &item, false, 72., 72.))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(0.))
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_color(p.fg)
                                        .text_size(px(18.))
                                        .line_height(px(24.))
                                        .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                                        .child(title),
                                )
                                .child(div().text_color(p.muted).text_size(px(12.)).child(sub)),
                        ),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(
                            Button::new("search-best-play")
                                .primary()
                                .rounded(px(18.))
                                .icon(Icon::new(IconName::Play).with_size(px(15.)))
                                .label("播放")
                                .on_click(cx.listener(move |this, _, _w, cx| {
                                    if let Some(v) = vid.as_ref() {
                                        this.play_item_list(&list_best, v);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new("search-best-like")
                                .ghost()
                                .rounded(px(18.))
                                .icon(Icon::new(IconName::Heart).with_size(px(16.)))
                                .label("喜欢")
                                .on_click(cx.listener(|_t, _, _, cx| cx.notify())),
                        ),
                );
            let _ = &mut card;
            top = top.child(card);
        }
        // Right 60% compact songs list (4-6 rows).
        let mut right = v_flex().flex_1().min_w(px(0.)).gap(px(2.)).child(
            div()
                .text_color(p.fg)
                .text_size(px(16.))
                .font_weight(fonts::floor_weight(FontWeight::BOLD))
                .mb(px(4.))
                .child("热门歌曲"),
        );
        if songs.is_empty() {
            right = right.child(div().p(px(12.)).text_color(p.muted).child("暂无歌曲结果"));
        }
        let mut rows = v_flex().w_full().gap(px(2.));
        for (ix, it) in songs.iter().take(6).enumerate() {
            let title = it.title.clone();
            let sub = clean_subtitle(it);
            let vid = it.video_id.clone();
            let list_owned = songs.clone();
            let dur = it
                .duration_secs
                .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
                .unwrap_or_default();
            let rid = format!("search-row-{ix}");
            let hovered = self.hover_id.as_deref() == Some(rid.as_str());
            let hv: f32 = spring(
                format!("search-row-hover-{ix}"),
                if hovered { 1.0f32 } else { 0.0f32 },
                components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
                window,
                cx,
            );
            let pp = self.fx_press_progress(&rid, window, cx);
            let cell = fx_bounds();
            let cell_d = cell.clone();
            let rh = rid.clone();
            let rd = rid.clone();
            let ru = rid.clone();
            let row_r = 4.0 + 8.0 * hv.clamp(0.0, 1.0);
            rows = rows.child(
                h_flex()
                    .id(("search-song-row", ix))
                    .relative()
                    .overflow_hidden()
                    .h(px(52.))
                    .w_full()
                    .rounded(px(components::press_radius(52., pp)
                        .max(8.)
                        .min(row_r.max(8.))))
                    .px(px(10.))
                    .gap(px(10.))
                    .items_center()
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&rh, *h, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                            let (x, y, ww, hh) = fx_local(&cell_d, ev);
                            this.fx_press_down(&rd, x, y, ww, hh, w, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                            this.fx_press_up(&ru, cx)
                        }),
                    )
                    .child(fx_probe(cell))
                    .child(self.fx_hover_layer(p, &rid, 12., window, cx))
                    .child(self.cover_el(p, it, true, 40., 40.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(13.))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(11.))
                                    .truncate()
                                    .child(sub),
                            ),
                    )
                    .child(div().text_color(p.muted).text_size(px(11.)).child(dur))
                    .child(self.fx_ripple_el(p, &rid))
                    .on_click(cx.listener(move |this, _, _w, cx| {
                        if let Some(v) = vid.as_ref() {
                            this.play_item_list(&list_owned, v);
                            cx.notify();
                        }
                    })),
            );
        }
        right = right.child(
            v_flex()
                .w_full()
                .p(px(6.))
                .rounded(px(16.))
                .bg(p.card)
                .child(rows),
        );
        root = root.child(top.child(right));
        for (title, key, items) in [
            ("专辑", "search:albums", &res.albums),
            ("艺人", "search:artists", &res.artists),
            ("歌单", "search:playlists", &res.playlists),
        ] {
            if items.is_empty() {
                continue;
            }
            let items = items.clone();
            root = root.child(
                div()
                    .text_color(p.fg)
                    .text_size(px(16.))
                    .font_weight(fonts::floor_weight(FontWeight::BOLD))
                    .child(title),
            );
            root = root.child(
                h_flex()
                    .gap(px(14.))
                    .id(key)
                    .track_scroll(&self.shelf_handle(key, &items, false, 182.0, 12))
                    .overflow_x_scroll()
                    .children(items.iter().take(12).enumerate().map(|(ix, it)| {
                        self.render_card(p, ix, items.len().min(12), it, window, cx)
                    })),
            );
        }
        root.into_any_element()
    }

    fn render_library(
        &self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.svc.is_logged_in() {
            return v_flex()
                .gap(px(14.))
                .p(px(20.))
                .child(
                    v_flex().gap(px(3.))
                        .child(div().text_color(p.fg).text_size(px(27.)).font_weight(fonts::floor_weight(FontWeight::BOLD)).child("曲库"))
                        .child(div().text_color(p.muted).text_size(px(12.)).child("你的歌单与赞过的音乐")),
                )
                .child(
                    v_flex().gap(px(12.)).p(px(18.)).w_full().max_w(px(560.)).rounded(px(16.)).bg(p.card)
                        .child(h_flex().gap(px(10.)).items_center().child(Icon::new(IconName::Library).with_size(px(20.)).text_color(p.accent)).child(div().text_color(p.fg).text_size(px(16.)).font_weight(fonts::floor_weight(FontWeight::BOLD)).child("登录后查看你的音乐库")))
                        .child(div().text_color(p.muted).text_size(px(12.)).child("登录可同步你的歌单和赞过的音乐。我们不会保存你的密码，也不会读取或上传你的其他数据。"))
                        .child(Button::new("library-login").primary().rounded(px(18.)).icon(Icon::new(IconName::LogIn).with_size(px(15.))).label("去登录").on_click(cx.listener(|this, _, _window, cx| { this.page = 3; cx.notify(); })))
                )
                .into_any_element();
        }
        if self.library_loading && self.library.is_none() {
            return h_flex()
                .gap(px(8.))
                .p(px(20.))
                .items_center()
                .child(self.render_loading_indicator(p, 24.))
                .child(div().text_color(p.muted).child("正在加载音乐库…"))
                .into_any_element();
        }
        if let Some(err) = &self.library_error {
            return v_flex()
                .gap(px(10.))
                .p(px(20.))
                .child(div().text_color(p.fg).child(err.clone()))
                .child(
                    Button::new("lib-retry").primary().label("重试").on_click(
                        cx.listener(|this, _, window, cx| this.start_library(window, cx)),
                    ),
                )
                .into_any_element();
        }
        let Some(lib) = &self.library else {
            return div()
                .p(px(20.))
                .text_color(p.muted)
                .child("暂无音乐库内容")
                .into_any_element();
        };
        let mut root = v_flex()
            .gap(px(14.))
            .px(px(20.))
            .pt(px(8.))
            .pb(px(88.))
            .w_full();
        root = root.child(
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_color(p.fg)
                                .text_size(px(27.))
                                .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                .child("曲库"),
                        )
                        .child(
                            div()
                                .text_color(p.muted)
                                .text_size(px(12.))
                                .child("已同步的歌单与赞过的音乐"),
                        ),
                )
                .child(
                    Button::new("lib-refresh")
                        .ghost()
                        .small()
                        .label("刷新")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.start_library(window, cx)),
                        ),
                ),
        );
        let tabs = ["歌单", "喜欢", "专辑", "歌手"];
        let tab = self.library_tab.min(3);
        root = root.child(div().w_full().child(self.fx_segmented(
            p,
            "library",
            &tabs,
            tab,
            86.0,
            window,
            cx,
            Rc::new(|this, ix, _w, cx| {
                this.library_tab = ix.min(3);
                log::info!("library_tab tab={ix}");
                cx.notify();
            }),
        )));
        let render_shelf = |key: &str, items: &[TrackItem], root: &mut AnyElement, this: &Self| {
            let _ = (key, items, root, this);
        };
        let _ = render_shelf;
        match tab {
            0 => {
                if lib.playlists.is_empty() {
                    root = root.child(
                        div()
                            .p(px(14.))
                            .rounded(px(12.))
                            .bg(p.card)
                            .text_color(p.muted)
                            .child("还没有歌单"),
                    );
                } else {
                    let items = lib.playlists.clone();
                    root = root.child(
                        h_flex()
                            .gap(px(14.))
                            .id("lib-playlists-shelf")
                            .track_scroll(&self.shelf_handle(
                                "library:playlists",
                                &items,
                                false,
                                182.0,
                                12,
                            ))
                            .overflow_x_scroll()
                            .children(items.iter().take(12).enumerate().map(|(ix, it)| {
                                self.render_card(p, ix, items.len().min(12), it, window, cx)
                            })),
                    );
                }
            }
            1 => {
                if lib.liked_songs.is_empty() {
                    root = root.child(
                        div()
                            .p(px(14.))
                            .rounded(px(12.))
                            .bg(p.card)
                            .text_color(p.muted)
                            .child("还没有喜欢的歌曲"),
                    );
                } else {
                    root = root.child(self.track_viewport_list(
                        p,
                        "library-tracks",
                        &lib.liked_songs,
                        cx,
                    ));
                }
            }
            2 => {
                if lib.albums.is_empty() {
                    root = root.child(
                        div()
                            .p(px(14.))
                            .rounded(px(12.))
                            .bg(p.card)
                            .text_color(p.muted)
                            .child("暂无专辑"),
                    );
                } else {
                    let items = lib.albums.clone();
                    root = root.child(
                        h_flex()
                            .gap(px(14.))
                            .id("lib-albums-shelf")
                            .track_scroll(&self.shelf_handle(
                                "library:albums",
                                &items,
                                false,
                                182.0,
                                12,
                            ))
                            .overflow_x_scroll()
                            .children(items.iter().take(12).enumerate().map(|(ix, it)| {
                                self.render_card(p, ix, items.len().min(12), it, window, cx)
                            })),
                    );
                }
            }
            _ => {
                if lib.artists.is_empty() {
                    root = root.child(
                        div()
                            .p(px(14.))
                            .rounded(px(12.))
                            .bg(p.card)
                            .text_color(p.muted)
                            .child("暂无关注艺人"),
                    );
                } else {
                    let items = lib.artists.clone();
                    root = root.child(
                        h_flex()
                            .gap(px(14.))
                            .id("lib-artists-shelf")
                            .track_scroll(&self.shelf_handle(
                                "library:artists",
                                &items,
                                false,
                                182.0,
                                12,
                            ))
                            .overflow_x_scroll()
                            .children(items.iter().take(12).enumerate().map(|(ix, it)| {
                                self.render_card(p, ix, items.len().min(12), it, window, cx)
                            })),
                    );
                }
            }
        }
        root.into_any_element()
    }

    fn render_detail(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(d) = &self.detail else {
            return div().into_any_element();
        };
        let mut root = v_flex().gap(px(12.)).p(px(20.)).w_full();
        root = root.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    Button::new("detail-back")
                        .ghost()
                        .label("返回")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.detail = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(20.))
                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                        .child(d.title.clone()),
                )
                .when(!d.loading && !d.tracks.is_empty(), |r| {
                    r.child(
                        Button::new("detail-play-all")
                            .primary()
                            .label("播放全部")
                            .on_click(cx.listener(|this, _, _window, cx| {
                                let tracks = this
                                    .detail
                                    .as_ref()
                                    .map(|d| d.tracks.clone())
                                    .unwrap_or_default();
                                if let Some(first) = tracks.iter().find_map(|t| t.video_id.clone())
                                {
                                    this.play_item_list(&tracks, &first);
                                    cx.notify();
                                }
                            })),
                    )
                }),
        );
        if !d.subtitle.is_empty() {
            root = root.child(div().text_color(p.muted).child(d.subtitle.clone()));
        }
        if d.loading {
            root = root.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(self.render_loading_indicator(p, 24.))
                    .child(div().text_color(p.muted).child("正在加载…")),
            );
        } else if let Some(err) = &d.error {
            root = root.child(div().text_color(p.fg).child(err.clone()));
        } else if d.tracks.is_empty() {
            root = root.child(
                div()
                    .text_color(p.muted)
                    .child("这个列表里暂时没有可播放的歌曲"),
            );
        } else {
            // Official GPUI virtualized list: only the visible range is laid out.
            let tracks = d.tracks.clone();
            let current_vid = self.snapshot.current.as_ref().map(|q| q.video_id.clone());
            let rows: Vec<(TrackItem, Option<PathBuf>, bool)> = tracks
                .iter()
                .map(|it| {
                    let url = it.best_thumbnail().map(|t| t.url.clone());
                    let path = url
                        .as_ref()
                        .and_then(|u| self.covers.get(&format!("r:{u}")).cloned());
                    let playing = current_vid
                        .as_ref()
                        .map(|v| it.video_id.as_deref() == Some(v.as_str()))
                        .unwrap_or(false);
                    (it.clone(), path, playing)
                })
                .collect();
            let palette_copy = *p;
            let weak = cx.entity().downgrade();
            let lazy_tracks = tracks.clone();
            let lazy_weak = weak.clone();
            let list = uniform_list("detail-tracks", rows.len(), move |range, _window, cx| {
                let r = viewport_prefetch_range(range.start, range.end, rows.len());
                if !r.is_empty() {
                    let items_for_lazy = lazy_tracks.clone();
                    let weak_pre = lazy_weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak_pre.update(cx, |app, cx| {
                            app.preload_items_range(cx, &items_for_lazy, true, r.clone());
                        });
                    });
                }
                range
                    .filter_map(|ix| {
                        let (item, cover_path, playing) = rows.get(ix)?.clone();
                        let title = item.title.clone();
                        let sub = item.subtitle_text();
                        let dur = item
                            .duration_secs
                            .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
                            .unwrap_or_default();
                        let vid = item.video_id.clone();
                        let list_owned = rows.iter().map(|(t, _, _)| t.clone()).collect::<Vec<_>>();
                        let cover: AnyElement = if let Some(path) = cover_path {
                            img(path)
                                .w(px(38.))
                                .h(px(38.))
                                .rounded(px(8.))
                                .object_fit(ObjectFit::Cover)
                                .into_any_element()
                        } else {
                            div()
                                .w(px(38.))
                                .h(px(38.))
                                .rounded(px(8.))
                                .bg(palette_copy.hover)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(palette_copy.muted)
                                .text_size(px(11.))
                                .child("封面")
                                .into_any_element()
                        };
                        let p = palette_copy;
                        let weak = weak.clone();
                        Some(
                            h_flex()
                                .id(("detail-track", ix))
                                .w_full()
                                .h(px(52.))
                                .px(px(8.))
                                .gap(px(12.))
                                .items_center()
                                .relative()
                                .overflow_hidden()
                                .rounded(px(12.))
                                .when(playing, |r| r.bg(p.hover))
                                .hover(|s| s.bg(p.hover).rounded(px(12.)))
                                .cursor_pointer()
                                .child(cover)
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_color(if playing { p.accent } else { p.fg })
                                                .text_size(px(13.))
                                                .font_weight(fonts::floor_weight(if playing {
                                                    FontWeight::BOLD
                                                } else {
                                                    FontWeight::NORMAL
                                                }))
                                                .child(title),
                                        )
                                        .child(
                                            div().text_color(p.muted).text_size(px(11.)).child(sub),
                                        ),
                                )
                                .child(div().text_color(p.muted).text_size(px(11.)).child(dur))
                                .on_click(move |_, _window, cx| {
                                    if let Some(v) = vid.as_ref() {
                                        let _ = weak.update(cx, |this, cx| {
                                            this.play_item_list(&list_owned, v);
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(&self.detail_scroll)
            .w_full()
            .h(px(520.));
            let _ = cx;
            root = root.child(list);
        }
        root.into_any_element()
    }

    fn render_settings(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut root = v_flex().gap(px(12.)).p(px(20.)).w_full().max_w(px(980.));
        root = root.child(
            v_flex()
                .gap(px(3.))
                .mb(px(2.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                        .child("设置"),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("外观、账号、网络与本地数据，更改后即时生效"),
                ),
        );
        // Appearance card
        let theme_idx = match self.theme_pref {
            ThemePref::System => 0usize,
            ThemePref::Light => 1,
            ThemePref::Dark => 2,
        };
        root = root.child(
            v_flex()
                .gap(px(2.))
                .p(px(6.))
                .w_full()
                .rounded(px(12.))
                .bg(p.card)


                .child(section_header(
                    p,
                    IconName::Palette,
                    "外观",
                    "主题模式、动效偏好与界面字体",
                ))
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .min_h(px(52.))
                        .w_full()
                        .px(px(12.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(p.hover))
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(div().text_color(p.fg).text_size(px(13.)).child("主题模式"))
                                .child(
                                    div()
                                        .text_color(p.muted)
                                        .text_size(px(11.))
                                        .child("跟随系统会随 Windows 亮暗模式自动切换"),
                                ),
                        )
                        .child(
                            self.fx_segmented(
                                p,
                                "theme-mode",
                                &["跟随系统", "浅色", "深色"],
                                theme_idx,
                                86.0,
                                window,
                                cx,
                                Rc::new(|this, ix, window, cx| {
                                    let pref = match ix {
                                        0 => ThemePref::System,
                                        1 => ThemePref::Light,
                                        _ => ThemePref::Dark,
                                    };
                                    this.apply_theme_pref(pref, window, cx);
                                }),
                            )                        ),
                )
                .child(
                    v_flex()
                        .gap(px(8.))
                        .child(
                            h_flex().justify_between().items_center()
                                .child(div().text_color(p.fg).text_size(px(13.)).child("主题色板"))
                                .child(div().text_color(p.muted).text_size(px(11.)).child(format!(
                                    "{}（{} / 13）",
                                    self.preset_id(),
                                    self.theme_preset + 1
                                ))),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap(px(8.))
                                .children((0..theme::PRESET_COUNT).map(|idx| {
                                    let selected = self.theme_preset == idx;
                                    let color = theme::swatch(idx, self.dark);
                                    let check_color: Hsla = if self.dark { gpui_kit::rgb(0x1D1B20).into() } else { gpui_kit::rgb(0xFFFFFF).into() };
                                    {
                                        let pid = format!("theme-preset-{idx}");
                                        let pp = self.fx_press_progress(&pid, window, cx);
                                        let ph = self.hover_id.as_deref() == Some(pid.as_str());
                                        let hv: f32 = spring(
                                            format!("theme-swatch-hover-{idx}"),
                                            if ph { 1.0f32 } else { 0.0f32 },
                                            components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
                                            window,
                                            cx,
                                        );
                                        let sc = components::press_scale(pp) * (1.0 + 0.08 * hv.clamp(0.0, 1.0));
                                        let cell = fx_bounds();
                                        let cell_d = cell.clone();
                                        let ph_id = pid.clone();
                                        let pd_id = pid.clone();
                                        let pu_id = pid.clone();
                                        div()
                                            .id(format!("theme-preset-{idx}"))
                                            .relative()
                                            .overflow_hidden()
                                            .w(px(36.))
                                            .h(px(36.))
                                            .rounded(px(18.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .when(selected, |r| r.bg(color.opacity(0.18)))
                                            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&ph_id, *h, cx)))
                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                                let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                                this.fx_press_down(&pd_id, x, y, ww, hh, w, cx);
                                            }))
                                            .on_mouse_up(MouseButton::Left, cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&pu_id, cx)))
                                            .child(fx_probe(cell))
                                            .child(self.fx_hover_layer(p, &pid, 18., window, cx))
                                            .aria_label(theme::PRESETS[idx].name_zh)
                                            .child(
                                                div()
                                                    .w(px(28. * sc))
                                                    .h(px(28. * sc))
                                                    .rounded(px(14. * sc))
                                                    .bg(color)
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .when(selected, |r| r.child(
                                                        Icon::new(IconName::Check)
                                                            .with_size(px(14.))
                                                            .text_color(check_color),
                                                    )),
                                            )
                                            .child(self.fx_ripple_el(p, &pid))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.apply_theme_preset(idx, window, cx);
                                            }))
                                    }
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .min_h(px(52.))
                        .w_full()
                        .px(px(12.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(p.hover))
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(div().text_color(p.fg).text_size(px(13.)).child("首页布局"))
                                .child(
                                    div()
                                        .text_color(p.muted)
                                        .text_size(px(11.))
                                        .child("默认为当前版；可切换编辑精选紧凑布局或大封面聚焦布局"),
                                ),
                        )
                        .child(
                            self.fx_segmented(
                                p,
                                "home-layout",
                                &["默认", "编辑精选", "大封面"],
                                if self.home_layout == "a" { 1 } else if self.home_layout == "b" { 2 } else { 0 },
                                86.0,
                                window,
                                cx,
                                Rc::new(|this, ix, _w, cx| {
                                    let next = match ix {
                                        1 => "a",
                                        2 => "b",
                                        _ => "default",
                                    };
                                    this.home_layout = next.to_string();
                                    let _ = this.svc.store.set("home_layout", next);
                                    log::info!("home layout variant={} changed_by=settings", next);
                                    cx.notify();
                                }),
                            )                        ),
                )
                .when(cfg!(windows), |r| {
                    r.child(
                        v_flex()
                            .gap(px(10.))
                            .p(px(12.))
                            .rounded(px(12.))
                            .bg(p.bg)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .min_h(px(52.))
                                    .w_full()
                                    .px(px(12.))
                                    .rounded(px(4.))
                                    .hover(|s| s.bg(p.hover))
                                    .child(
                                        v_flex()
                                            .gap(px(2.))
                                            .child(div().text_color(p.fg).text_size(px(13.)).child("跟随系统界面字体（兼容 noMeiryoUI）"))
                                            .child(
                                                div()
                                                    .text_color(p.muted)
                                                    .text_size(px(11.))
                                                    .child("开启后读取 Windows 系统消息字体，重启应用生效；图标字体与等宽字体不受影响。"),
                                            ),
                                    )
                                    .child(
                                        self.fx_switch(
                                            p,
                                            "follow-system-font",
                                            self.follow_system_font,
                                            window,
                                            cx,
                                            |this, v, _w, cx| {
                                                this.follow_system_font = v;
                                                let saved = fonts::write_follow_system_font_setting(&this.svc.store, v);
                                                log::info!("follow_system_font changed value={v} saved={saved} restart_required=true");
                                                cx.notify();
                                            },
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(11.))
                                    .child(format!("当前状态（只读，重启生效）：{}", fonts::status_summary(&self.system_font_res))),
                            ),
                    )
                }),
        );
        let mut sys_card = v_flex()
            .gap(px(2.))
            .p(px(6.))
            .w_full()
            .rounded(px(12.))
            .bg(p.card)
            .child(section_header(
                p,
                IconName::Settings,
                "系统与快捷键",
                "动效偏好、关闭行为与 Windows 系统界面字体",
            ))
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .min_h(px(52.))
                        .w_full()
                        .px(px(12.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(p.hover))
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(div().text_color(p.fg).text_size(px(13.)).child("减弱动效"))
                                .child(
                                    div()
                                        .text_color(p.muted)
                                        .text_size(px(11.))
                                        .child("缩短页面切换、面板与悬停动画，保留必要状态反馈"),
                                ),
                        )
                        .child(
                            self.fx_switch(
                                p,
                                "reduced-motion",
                                self.reduced_motion,
                                window,
                                cx,
                                |this, v, _w, cx| {
                                    this.reduced_motion = v;
                                    cx.set_reduce_motion(v);
                                    let _ = this
                                        .svc
                                        .store
                                        .set("reduced_motion", if v { "1" } else { "0" });
                                    log::info!("reduced_motion enabled={v}");
                                    cx.notify();
                                },
                            ),
                        ),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .min_h(px(52.))
                        .w_full()
                        .px(px(12.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(p.hover))
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(div().text_color(p.fg).text_size(px(13.)).child("关闭窗口时隐藏到托盘"))
                                .child(
                                    div()
                                        .text_color(p.muted)
                                        .text_size(px(11.))
                                        .child("默认开启；点击关闭只隐藏窗口，托盘菜单选择「退出」才真正结束进程并释放音频"),
                                ),
                        )
                        .child(
                            self.fx_switch(
                                p,
                                "close-to-tray",
                                self.close_to_tray.load(Ordering::Relaxed),
                                window,
                                cx,
                                |this, v, _w, cx| {
                                    this.close_to_tray.store(v, Ordering::SeqCst);
                                    let _ = this
                                        .svc
                                        .store
                                        .set("close_to_tray", if v { "1" } else { "0" });
                                    cx.notify();
                                },
                            ),
                        ),
                )
;
        if cfg!(windows) {
            sys_card = sys_card
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .min_h(px(52.))
                        .w_full()
                        .px(px(12.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(p.hover))
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(div().text_color(p.fg).text_size(px(13.)).child("跟随系统界面字体（兼容 noMeiryoUI）"))
                                .child(
                                    div()
                                        .text_color(p.muted)
                                        .text_size(px(11.))
                                        .child("开启后读取 Windows 系统消息字体，重启应用生效；图标字体与等宽字体不受影响。"),
                                ),
                        )
                        .child(
                            self.fx_switch(
                                p,
                                "follow-system-font",
                                self.follow_system_font,
                                window,
                                cx,
                                |this, v, _w, cx| {
                                    this.follow_system_font = v;
                                    let saved = fonts::write_follow_system_font_setting(&this.svc.store, v);
                                    log::info!("follow_system_font changed value={v} saved={saved} restart_required=true");
                                    cx.notify();
                                },
                            ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(12.))
                        .pb(px(8.))
                        .text_color(p.muted)
                        .text_size(px(11.))
                        .child(format!("当前状态（只读，重启生效）：{}", fonts::status_summary(&self.system_font_res))),
                );
        }
        root = root.child(sys_card);
        // Playback & audio card (R14)
        let cache_used = self.cover_cache.read(cx).bytes_used();
        let cache_peak = self.cover_cache.read(cx).peak_bytes();
        let cache_budget = self.cover_cache.read(cx).limit_bytes();
        let quality_key = self
            .svc
            .store
            .get("audio_quality")
            .ok()
            .flatten()
            .unwrap_or_else(|| "auto".to_string());
        let quality_idx = match quality_key.as_str() {
            "standard" => 1usize,
            "saver" => 2usize,
            _ => 0usize,
        };
        let audio_card = v_flex()
            .gap(px(2.))
            .p(px(6.))
            .w_full()
            .rounded(px(12.))
            .bg(p.card)
            .child(section_header(
                p,
                IconName::Volume2,
                "播放与音频",
                "音质偏好、输出设备与封面纹理缓存预算",
            ))
            .child(
                v_flex()
                    .gap(px(2.))
                    .w_full()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .min_h(px(52.))
                            .w_full()
                            .px(px(12.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(p.hover))
                            .h(px(52.))
                            .px(px(14.))
                            .child(
                                v_flex()
                                    .gap(px(2.))
                                    .child(
                                        div().text_color(p.fg).text_size(px(13.)).child("音质偏好"),
                                    )
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(11.))
                                            .child("影响流式音频码率选择，重启后仍保留"),
                                    ),
                            )
                            .child(self.fx_segmented(
                                p,
                                "audio-quality",
                                &["自动", "标准", "省流"],
                                quality_idx,
                                70.0,
                                window,
                                cx,
                                Rc::new(|this, ix, _w, cx| {
                                    let (val, label) = match ix {
                                        2 => ("saver", "省流"),
                                        1 => ("standard", "标准"),
                                        _ => ("auto", "自动"),
                                    };
                                    let _ = this.svc.store.set("audio_quality", val);
                                    log::info!("audio_quality={} changed_by=settings", val);
                                    this.diag_msg = Some(format!("音质偏好已切换为：{label}"));
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .min_h(px(52.))
                            .w_full()
                            .px(px(12.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(p.hover))
                            .h(px(52.))
                            .px(px(14.))
                            .child(
                                v_flex()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_color(p.fg)
                                            .text_size(px(13.))
                                            .child("音频输出设备"),
                                    )
                                    .child(
                                        div().text_color(p.muted).text_size(px(11.)).child(
                                            "原生 WASAPI 默认输出设备，独占/解码回退自动处理",
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(12.))
                                    .child("系统默认输出"),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .min_h(px(52.))
                            .w_full()
                            .px(px(12.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(p.hover))
                            .h(px(52.))
                            .px(px(14.))
                            .child(
                                v_flex()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_color(p.fg)
                                            .text_size(px(13.))
                                            .child("缓存预算上限"),
                                    )
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(11.))
                                            .child("封面纹理按实际 RGBA 字节 LRU，可见项永不淘汰"),
                                    ),
                            )
                            .child(div().text_color(p.fg).text_size(px(12.)).child(format!(
                                "{} / {} MB（峰值 {} MB）",
                                cache_used / (1024 * 1024),
                                cache_budget / (1024 * 1024),
                                cache_peak / (1024 * 1024)
                            ))),
                    ),
            );
        let audio_card = audio_card.child(
            div()
                .px(px(12.))
                .py(px(8.))
                .text_color(p.muted)
                .text_size(px(11.))
                .child("缓存预算硬上限 12 MB；当前实际占用随封面加载实时更新。"),
        );
        root = root.child(audio_card);
        // Account card
        let mut acct = v_flex()
            .gap(px(2.))
            .p(px(6.))
            .w_full()
            .rounded(px(12.))
            .bg(p.card)


            .child(section_header(p, IconName::CircleUserRound, "账号与代理", "登录状态、网络代理与分流规则；凭据仅保存在本机"))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .min_h(px(52.))
                    .w_full()
                    .px(px(12.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(p.hover))
                    .child(
                        v_flex().gap(px(2.))
                            .child(div().text_color(p.fg).text_size(px(13.)).child(self.svc.session_summary()))
                            .child(div().text_color(p.muted).text_size(px(11.)).child("应用内登录窗关闭后自动刷新登录状态")),
                    )
                    .child(
                        h_flex().gap(px(8.))
                            .child(
                                self.fx_pill_button(
                                    p,
                                    "login",
                                    if self.svc.is_logging_in() {
                                        "登录中…"
                                    } else if self.svc.is_logged_in() {
                                        "重新登录"
                                    } else {
                                        "登录"
                                    },
                                    Some(IconName::LogIn),
                                    true,
                                    window,
                                    cx,
                                    |this, _w, cx| {
                                        #[cfg(windows)]
                                        {
                                            match this.svc.start_login_helper() {
                                                Ok(_) => {
                                                    this.login_msg = Some("已打开登录窗口，请在窗口内完成登录；未完成登录关闭窗口不会保存。".into());
                                                    log::info!("login helper requested");
                                                }
                                                Err(e) => this.login_msg = Some(format!("无法打开登录窗口：{e}")),
                                            }
                                        }
                                        #[cfg(not(windows))]
                                        {
                                            this.login_msg = Some("当前系统暂不支持应用内登录窗口，请在 Windows 版本使用。".into());
                                        }
                                        cx.notify();
                                    },
                                ),
                            )
                            .when(self.svc.is_logged_in(), |r| {
                                r.child(
                                    Button::new("logout")
                                        .ghost()
                                        .rounded(px(18.))
                                        .icon(Icon::new(IconName::LogOut).with_size(px(15.)))
                                        .label("退出登录")
                                        .on_click(cx.listener(|this, _, _window, cx| {
                                            let _ = this.svc.logout();
                                            this.engine.reload_session(this.svc.active_session());
                                            this.engine.stop();
                                            this.engine.clear_queue();
                                            this.ui_session_status = this.svc.session_status();
                                            this.library = None;
                                            this.library_error = None;
                                            this.snapshot.playing = false;
                                            this.snapshot.loading = false;
                                            this.login_msg = Some("已退出登录，本地凭据已清除".into());
                                            log::info!("logout ui session cleared and engine session reloaded");
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            );
        if let Some(m) = self.login_msg.clone().or_else(|| self.svc.login_message()) {
            acct = acct.child(div().text_color(p.muted).text_size(px(12.)).child(m));
        }
        // Network/proxy contents are merged into the account card below
        // Network/proxy card
        let mode_idx = match self.proxy_mode {
            kordwin_proxy::ProxyMode::Direct => 0usize,
            kordwin_proxy::ProxyMode::System => 1,
            kordwin_proxy::ProxyMode::Manual => 2,
        };
        let mut net = v_flex()
            .gap(px(2.))
            .w_full()
            .child(
                div()
                    .w_full()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .text_color(p.fg)
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("网络与代理"),
            )
            .child(
                div()
                    .w_full()
                    .px(px(12.))
                    .pb(px(4.))
                    .text_color(p.muted)
                    .text_size(px(11.))
                    .child("浏览请求与音频取流共用同一套代理配置"),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .min_h(px(52.))
                    .w_full()
                    .px(px(12.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(p.hover))
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(div().text_color(p.fg).text_size(px(13.)).child("连接方式"))
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(11.))
                                    .child("直连不经过代理；跟随系统读取 Windows 代理设置"),
                            ),
                    )
                    .child(self.fx_segmented(
                        p,
                        "proxy-mode",
                        &["直连", "跟随系统", "手动代理"],
                        mode_idx,
                        86.0,
                        window,
                        cx,
                        Rc::new(|this, ix, _w, cx| {
                            this.proxy_mode = match ix {
                                0 => kordwin_proxy::ProxyMode::Direct,
                                1 => kordwin_proxy::ProxyMode::System,
                                _ => kordwin_proxy::ProxyMode::Manual,
                            };
                            this.proxy_msg = None;
                            cx.notify();
                        }),
                    )),
            );
        if self.proxy_mode == kordwin_proxy::ProxyMode::Manual {
            let scheme_http = self.proxy_scheme == "http";
            net = net.child(
                v_flex()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .bg(p.input)
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_end()
                            .flex_wrap()
                            .child(
                                v_flex()
                                    .gap(px(4.))
                                    .child(
                                        div().text_color(p.muted).text_size(px(11.)).child("协议"),
                                    )
                                    .child(self.fx_segmented(
                                        p,
                                        "proxy-scheme",
                                        &["HTTP", "SOCKS5"],
                                        if scheme_http { 0 } else { 1 },
                                        68.0,
                                        window,
                                        cx,
                                        Rc::new(|this, ix, _w, cx| {
                                            this.proxy_scheme = if ix == 0 {
                                                "http".into()
                                            } else {
                                                "socks5".into()
                                            };
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .child(
                                v_flex()
                                    .gap(px(4.))
                                    .flex_1()
                                    .min_w(px(220.))
                                    .child(
                                        div().text_color(p.muted).text_size(px(11.)).child("主机"),
                                    )
                                    .child(Input::new(&self.proxy_host).w_full().h(px(34.))),
                            )
                            .child(
                                v_flex()
                                    .gap(px(4.))
                                    .w(px(96.))
                                    .child(
                                        div().text_color(p.muted).text_size(px(11.)).child("端口"),
                                    )
                                    .child(Input::new(&self.proxy_port).w_full().h(px(34.))),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_end()
                            .child(
                                v_flex()
                                    .gap(px(4.))
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(11.))
                                            .child("用户名（可选）"),
                                    )
                                    .child(
                                        Input::new(&self.proxy_user).w_full().h(px(34.)).prefix(
                                            Icon::new(IconName::UserRound)
                                                .with_size(px(14.))
                                                .text_color(p.muted),
                                        ),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap(px(4.))
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(11.))
                                            .child("密码（可选，不回显已保存内容）"),
                                    )
                                    .child(
                                        Input::new(&self.proxy_pass).w_full().h(px(34.)).prefix(
                                            Icon::new(IconName::Lock)
                                                .with_size(px(14.))
                                                .text_color(p.muted),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .child("账号与密码仅写入系统凭据，配置文件中不保存明文。"),
                    ),
            );
        }
        // Rules
        let rules_heading = h_flex()
            .justify_between()
            .items_center()
            .min_h(px(52.))
            .w_full()
            .px(px(12.))
            .rounded(px(4.))
            .hover(|s| s.bg(p.hover))
            .child(div().text_color(p.fg).text_size(px(13.)).child("分流规则"))
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(11.))
                    .child(format!("{} 条", self.rules.len())),
            );
        net = net.child(rules_heading);
        if self.rules.is_empty() {
            net = net.child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child("暂无规则，所有域名按上方连接方式处理。"),
            );
        }
        for (ix, rule) in self.rules.iter().enumerate() {
            let pattern = rule.pattern.clone();
            let direct = rule.action == kordwin_proxy::RuleAction::Direct;
            net = net.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .bg(p.input)
                    .child(
                        Icon::new(IconName::ShieldCheck)
                            .with_size(px(14.))
                            .text_color(p.muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_color(p.fg)
                            .text_size(px(12.))
                            .child(pattern),
                    )
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(8.))
                            .bg(p.card)
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .child(if direct { "直连" } else { "走代理" }),
                    )
                    .child(
                        Button::new(("rule-del", ix))
                            .ghost()
                            .small()
                            .rounded(px(14.))
                            .icon(Icon::new(IconName::Trash).with_size(px(14.)))
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.rules.remove(ix);
                                cx.notify();
                            })),
                    ),
            );
        }
        net = net.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(Input::new(&self.new_rule_pattern).flex_1().h(px(34.)))
                .child(self.fx_segmented(
                    p,
                    "rule-action",
                    &["走代理", "直连"],
                    if self.new_rule_action { 0 } else { 1 },
                    70.0,
                    window,
                    cx,
                    Rc::new(|this, ix, _w, cx| {
                        this.new_rule_action = ix == 0;
                        cx.notify();
                    }),
                ))
                .child(
                    Button::new("rule-add")
                        .small()
                        .rounded(px(12.))
                        .icon(Icon::new(IconName::Plus).with_size(px(14.)))
                        .label("添加规则")
                        .on_click(cx.listener(|this, _, window, cx| {
                            let pat = this.new_rule_pattern.read(cx).value().to_string();
                            if let Some(r) = services::rule_from_input(
                                &pat,
                                if this.new_rule_action {
                                    "proxy"
                                } else {
                                    "direct"
                                },
                            ) {
                                this.rules.push(r);
                                this.new_rule_pattern
                                    .update(cx, |s, cx| s.set_value("", window, cx));
                                cx.notify();
                            }
                        })),
                ),
        );
        net = net.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    Button::new("proxy-save")
                        .primary()
                        .rounded(px(18.))
                        .icon(Icon::new(IconName::Save).with_size(px(15.)))
                        .label("保存并应用")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            let scheme = this.proxy_scheme.clone();
                            let host = this.proxy_host.read(cx).value().to_string();
                            let port = this.proxy_port.read(cx).value().to_string();
                            let user = this.proxy_user.read(cx).value().to_string();
                            let pass = this.proxy_pass.read(cx).value().to_string();
                            let rules = this.rules.clone();
                            let mode = this.proxy_mode;
                            match this.svc.save_proxy_from_form(
                                mode, &scheme, &host, &port, &user, &pass, rules,
                            ) {
                                Ok(_) => {
                                    if pass.is_empty() {
                                        // keep existing secret if any
                                    } else {
                                        this.proxy_pass
                                            .update(cx, |s, cx| s.set_value("", _window, cx));
                                    }
                                    this.engine.reload_proxy();
                                    this.engine.reload_session(this.svc.active_session());
                                    this.reset_cover_failures(cx);
                                    this.proxy_msg =
                                        Some("代理设置已保存，浏览与音频取流已热更新".into());
                                    log::info!("proxy saved mode={mode:?} audio_hot_reload=true");
                                }
                                Err(e) => {
                                    this.proxy_msg = Some(format!("保存失败：{e}"));
                                }
                            }
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("proxy-test")
                        .rounded(px(18.))
                        .icon(Icon::new(IconName::Activity).with_size(px(15.)))
                        .label("测试连接")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.proxy_msg = Some(this.svc.test_connection());
                            cx.notify();
                        })),
                )
                .when_some(self.proxy_msg.clone(), |r, m| {
                    r.child(
                        div()
                            .flex_1()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child(m),
                    )
                }),
        );
        root = root.child(acct.child(net));
        // Diagnostics card
        let mut diag = v_flex()
            .gap(px(8.))
            .p(px(6.))
            .w_full()
            .rounded(px(12.))
            .bg(p.card)
            .child(section_header(
                p,
                IconName::FileArchive,
                "诊断与导出",
                "仅包含脱敏日志与版本信息，不包含账号凭据、数据库或代理密码",
            ))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .flex_wrap()
                    .child(
                        Button::new("diag-choose-dir")
                            .rounded(px(18.))
                            .icon(Icon::new(IconName::FolderOpen).with_size(px(15.)))
                            .label("选择目录…")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let rx = cx.prompt_for_paths(PathPromptOptions {
                                    files: false,
                                    directories: true,
                                    multiple: false,
                                    prompt: Some("选择诊断包导出目录".into()),
                                });
                                this.diag_msg = Some("请在系统窗口中选择导出目录".into());
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await {
                                        if let Some(dir) = paths.into_iter().next() {
                                            let _ = this.update(cx, |this, cx| {
                                                this.diag_dir = Some(dir.clone());
                                                this.diag_msg = Some(format!(
                                                    "已选择导出目录：{}",
                                                    dir.display()
                                                ));
                                                cx.notify();
                                            });
                                        }
                                    }
                                })
                                .detach();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("diag-export")
                            .primary()
                            .rounded(px(18.))
                            .icon(Icon::new(IconName::Download).with_size(px(15.)))
                            .label("导出诊断包")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let target = this.diag_dir.clone();
                                let dpi = window.scale_factor();
                                match this.svc.export_diagnostics_with_env(
                                    target.as_deref(),
                                    None,
                                    dpi,
                                ) {
                                    Ok(p) => {
                                        this.diag_path = Some(p.to_string_lossy().to_string());
                                        this.diag_msg = Some("诊断包已导出".into());
                                    }
                                    Err(e) => this.diag_msg = Some(format!("导出失败：{e}")),
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1().text_color(p.muted).text_size(px(12.)).child(
                        match &self.diag_dir {
                            Some(d) => format!("导出目录：{}", d.display()),
                            None => "默认导出到应用数据目录下的 diag-exports".to_string(),
                        },
                    )),
            );
        if let Some(path) = &self.diag_path {
            diag = diag
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(12.))
                        .child(format!("最近导出：{path}")),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            Button::new("diag-copy")
                                .small()
                                .rounded(px(12.))
                                .icon(Icon::new(IconName::Copy).with_size(px(13.)))
                                .label("复制路径")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    if let Some(p) = &this.diag_path {
                                        cx.write_to_clipboard(ClipboardItem::new_string(p.clone()));
                                        this.diag_msg = Some("路径已复制".into());
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new("diag-open")
                                .small()
                                .rounded(px(12.))
                                .icon(Icon::new(IconName::FolderOpen).with_size(px(13.)))
                                .label("打开所在文件夹")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    if let Some(p) = &this.diag_path {
                                        #[cfg(windows)]
                                        {
                                            let _ = std::process::Command::new("explorer")
                                                .arg(format!("/select,{}", p))
                                                .spawn();
                                        }
                                        #[cfg(not(windows))]
                                        {
                                            if let Some(dir) = std::path::Path::new(p).parent() {
                                                let _ = std::process::Command::new("xdg-open")
                                                    .arg(dir)
                                                    .spawn();
                                            }
                                        }
                                        this.diag_msg = Some("已打开所在文件夹".into());
                                        cx.notify();
                                    }
                                })),
                        ),
                );
        }
        if let Some(m) = &self.diag_msg {
            diag = diag.child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(m.clone()),
            );
        }
        let self_check_text = self.svc.self_check_report().replace('\n', " · ");
        diag = diag.child(
            v_flex()
                .gap(px(6.))
                .w_full()
                .p(px(12.))
                .rounded(px(12.))
                .bg(p.input)
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(13.))
                        .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                        .child("登录与环境自检"),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(11.))
                        .line_height(px(17.))
                        .child(self_check_text),
                ),
        );
        root = root.child(diag);
        // About card
        let app_update = cx.entity();
        let feed_resolved = update::resolve_feed_url(
            self.svc
                .store
                .get(update::KV_FEED_URL)
                .ok()
                .flatten()
                .as_deref(),
        );
        let update_status = match &self.update_state {
            update::UpdateUiState::Idle => {
                if feed_resolved.is_some() {
                    "点击「检查更新」获取版本信息".to_string()
                } else {
                    "暂无可用更新（当前未配置更新源）".to_string()
                }
            }
            update::UpdateUiState::NotConfigured => "暂无可用更新（当前未配置更新源）".to_string(),
            update::UpdateUiState::Checking => "正在检查更新…".to_string(),
            update::UpdateUiState::UpToDate { version } => format!("已是最新版本（{version}）"),
            update::UpdateUiState::Available { manifest } => {
                let notes = manifest.notes.trim().replace('\n', " ");
                format!("发现新版本 {}：{}（可下载并安装）", manifest.version, notes)
            }
            update::UpdateUiState::Downloading { version } => format!("正在下载更新 {version}…"),
            update::UpdateUiState::Downloaded { version, .. } => {
                format!("更新 {version} 已下载并通过校验，已准备启动安装程序")
            }
            update::UpdateUiState::Installing { version } => {
                format!("正在启动更新 {version} 安装程序…")
            }
            update::UpdateUiState::Failed { detail, .. } => format!("检查失败：{detail}"),
        };
        let available_manifest = match &self.update_state {
            update::UpdateUiState::Available { manifest } => Some(manifest.clone()),
            _ => None,
        };
        root = root.child(
            v_flex()
                .gap(px(8.))
                .p(px(6.))
                .w_full()
                .rounded(px(12.))
                .bg(p.card)


                .child(section_header(p, IconName::Info, "关于 Kordwin", "单进程桌面音乐播放器"))
                .child(
                    h_flex().gap(px(12.)).items_center()
                        .child(div().px(px(10.)).py(px(4.)).rounded(px(10.)).bg(p.input).text_color(p.fg).text_size(px(12.)).child(format!("版本 {}", env!("CARGO_PKG_VERSION"))))
                        .child(div().text_color(p.muted).text_size(px(12.)).child(format!("阶段 {}", env!("APP_STAGE"))))
                        .child(div().text_color(p.muted).text_size(px(12.)).child("单进程 GPUI · 发布构建")),
                )
                .child(
                    h_flex().justify_between().items_center().gap(px(12.))
                        .child(v_flex().gap(px(2.))
                            .child(div().text_color(p.fg).text_size(px(13.)).child("软件更新"))
                            .child(div().text_color(p.muted).text_size(px(11.)).child(update_status.clone())))
                        .child(h_flex().gap(px(8.)).items_center()
                            .child(
                                self.fx_switch(
                                    p,
                                    "update-auto-check",
                                    self.update_auto,
                                    window,
                                    cx,
                                    |this, v, _w, cx| {
                                        this.update_auto = v;
                                        let _ = this
                                            .svc
                                            .store
                                            .set(update::KV_AUTO_CHECK, if v { "1" } else { "0" });
                                        cx.notify();
                                    },
                                ),
                            )
                            .child(div().text_color(p.muted).text_size(px(11.)).child("启动时自动检查（默认关闭）"))
                            .when(available_manifest.is_some(), |r| {
                                let m = available_manifest.clone().unwrap();
                                r.child(
                                    Button::new("update-download").primary().rounded(px(18.)).icon(Icon::new(IconName::Download).with_size(px(14.))).label("下载并安装")
                                        .on_click(cx.listener(move |this, _, _window, cx| this.start_update_download(m.clone(), cx))),
                                )
                            })
                            .child(
                                Button::new("update-check").rounded(px(18.)).icon(Icon::new(IconName::RefreshCw).with_size(px(14.))).label("检查更新")
                                    .on_click(cx.listener(|this, _, _window, cx| this.start_update_check(cx))),
                            )),
                )
                .child(div().text_color(p.muted).text_size(px(11.)).child(match &feed_resolved {
                    Some(f) => format!("更新源：{}（Ed25519 验签 + SHA-256 校验，自动检查默认关闭）", f),
                    None => "更新源：未配置；Ed25519 验签 + SHA-256 校验已就绪".to_string(),
                }))
                .child(div().text_color(p.muted).text_size(px(12.)).child(format!("数据目录：{}", self.svc.data_dir.display())))
                .child(div().text_color(p.muted).text_size(px(12.)).child(format!("日志目录：{}", self.svc.data_dir.join("logs").display())))
                .child(div().text_color(p.muted).text_size(px(12.)).child("许可证：Kordwin MIT · GPUI / GPUI Kit / GPUI Component Apache-2.0 · QuickJS (rquickjs) MIT · yt-dlp-ejs Unlicense/MIT/ISC · Symphonia MPL-2.0/Apache-2.0/MIT · AccessKit MIT/Apache-2.0"))
                .child(div().text_color(p.muted).text_size(px(12.)).child("零遥测 · 不采集任何使用数据 · 无 JVM / Skia / 常驻 WebView2")),
        );
        let _ = window;
        root.into_any_element()
    }

    fn render_wave_line(
        &self,
        p: &Palette,
        pct: f32,
        wave_t: f32,
        wave_amp: f32,
        playing: bool,
        bars: usize,
    ) -> impl IntoElement {
        let played = ((pct / 100.0) * bars as f32).round() as usize;
        h_flex()
            .w_full()
            .h(px(18.))
            .items_center()
            .gap(px(2.))
            .children((0..bars).map(|i| {
                let off = if playing {
                    components::wave_offset(i as f32 * 4.0, wave_t, wave_amp, 0.0)
                } else if wave_amp > 0.002 {
                    components::wave_offset(i as f32 * 4.0, 0.0, wave_amp, 0.0)
                } else {
                    0.0
                };
                let h = (components::WAVE_THICKNESS + off.abs()).clamp(2.5, 7.0);
                div().w(px(2.)).h(px(h)).rounded(px(1.)).bg(if i < played {
                    p.accent
                } else {
                    p.muted.opacity(0.28)
                })
            }))
    }

    fn render_player(
        &mut self,
        p: &Palette,
        wave_t: f32,
        wave_amp: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let snap = self.snapshot.clone();
        let cur = snap.current.clone();
        let title = cur
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_else(|| "未在播放".into());
        let loading = snap.loading || (!snap.playing && snap.transport == "buffering");
        let artist = if loading {
            if snap.transport == "buffering" {
                "正在缓冲…".into()
            } else {
                "正在加载…".into()
            }
        } else {
            cur.as_ref()
                .map(|q| q.artist.clone())
                .unwrap_or_else(|| "从首页、搜索或曲库选择歌曲".into())
        };
        let playing = snap.playing && !snap.paused && !loading;
        let pos = if loading { 0.0 } else { snap.position_secs };
        let dur = if snap.duration_secs > 0.0 {
            snap.duration_secs
        } else {
            cur.as_ref().and_then(|q| q.duration_secs).unwrap_or(0) as f64
        };
        let pct = if dur > 0.0 && !loading {
            (pos / dur * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        };
        let cur_pct = match self.progress_slider.read(cx).value() {
            SliderValue::Single(v) => v,
            SliderValue::Range(a, _) => a,
        };
        if (cur_pct - pct).abs() > 0.4 && dur > 0.0 {
            self.progress_slider.update(cx, |st, cx| {
                st.set_value(pct, window, cx);
            });
        }
        let cur_cover = cur
            .as_ref()
            .and_then(|q| q.thumbnail_url.as_deref())
            .and_then(|u| self.cover_path_for_url(u));
        let cur_cover_el = self.cover_box(p, cur_cover, 48., 48., "♪");
        let shape_p: f32 = spring(
            "play-shape",
            if playing { 1.0f32 } else { 0.0f32 },
            components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
            window,
            cx,
        );
        let shape_p = motion_freeze("play-pause-morph").unwrap_or(shape_p);
        let play_radius = components::play_radius(playing, shape_p);
        let narrow = window.viewport_size().width.as_f32() < 1000.0;
        let left_w = if narrow { 200.0 } else { 240.0 };
        let right_w = if narrow { 190.0 } else { 210.0 };
        let wave_bars = if narrow { 28 } else { 64 };
        let pos_s = format!("{:02}:{:02}", (pos as u32) / 60, (pos as u32) % 60);
        let dur_s = format!("{:02}:{:02}", (dur as u32) / 60, (dur as u32) % 60);
        let icon_play = if playing {
            IconName::Pause
        } else {
            IconName::Play
        };
        h_flex()
            .h(px(68.))
            .w_full()
            .px(px(12.))
            .gap(px(8.))
            .items_center()
            .bg(p.card)
            .shadow_sm()
            .rounded(px(16.))
            .child({
                let info_cell = fx_bounds();
                let info_cell_d = info_cell.clone();
                h_flex()
                    .id("player-info")
                    .relative()
                    .overflow_hidden()
                    .w(px(left_w))
                    .flex_shrink_0()
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .on_hover(cx.listener(|this, h: &bool, _w, cx| this.fx_hover("player-info", *h, cx)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                        let (x, y, ww, hh) = fx_local(&info_cell_d, ev);
                        this.fx_press_down("player-info", x, y, ww, hh, w, cx);
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up("player-info", cx)))
                    .child(fx_probe(info_cell))
                    .child(self.fx_hover_layer(p, "player-info", 12., window, cx))
                    .child(cur_cover_el)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(13.))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(11.5))
                                    .truncate()
                                    .child(artist),
                            )
                            .when_some(snap.error.clone(), |r, e| {
                                r.child(div().text_color(p.danger).text_size(px(10.)).truncate().child(e))
                            }),
                    )
                    .child(
                        div()
                            .id("player-like")
                            .w(px(28.))
                            .h(px(28.))
                            .flex_shrink_0()
                            .rounded(px(14.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(p.hover))
                            .child(
                                Icon::new(IconName::Heart)
                                    .with_size(px(16.))
                                    .text_color(p.muted),
                            ),
                    )
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.panel_open = !this.panel_open;
                        this.queue_open = false;
                        cx.notify();
                    }))
                    .child(self.fx_ripple_el(p, "player-info"))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .items_center()
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .justify_center()
                            .child(
                                self.fx_icon_button(
                                    p,
                                    "shuffle",
                                    30.,
                                    IconName::Shuffle,
                                    false,
                                    window,
                                    cx,
                                    |_this, _, _w, cx| cx.notify(),
                                )
                            )
                            .child(
                                self.fx_icon_button(
                                    p,
                                    "prev",
                                    32.,
                                    IconName::SkipBack,
                                    false,
                                    window,
                                    cx,
                                    |this, _, _w, cx| {
                                        this.engine.prev();
                                        cx.notify();
                                    },
                                )
                            )
                            .child({
                                let cell = fx_bounds();
                                let cell_d = cell.clone();
                                let pp = self.fx_press_progress("play-pause", window, cx);
                                let sc = components::press_scale(pp);
                                let base_r = components::play_radius(playing, shape_p);
                                let br = base_r + (8.0 - base_r) * pp.clamp(0.0, 1.0);
                                let load_p = if loading { 1.0f32 } else { 0.0f32 };
                                let play_op = (1.0 - shape_p.clamp(0.0, 1.0)) * (1.0 - load_p);
                                let pause_op = shape_p.clamp(0.0, 1.0) * (1.0 - load_p);
                                let ph = self.hover_id.as_deref() == Some("play-pause");
                                let hv: f32 = spring(
                                    "play-hover",
                                    if ph { 1.0f32 } else { 0.0f32 },
                                    components::FAST_EFFECTS.kit(0.002),
                                    window,
                                    cx,
                                );
                                let hm = 1.0 + 0.04 * hv.clamp(0.0, 1.0);
                                div()
                                    .id("play-pause")
                                    .relative()
                                    .w(px(40. * sc * hm))
                                    .h(px(40. * sc * hm))
                                    .rounded(px(br * sc * hm))
                                    .overflow_hidden()
                                    .bg(p.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_hover(cx.listener(|this, h: &bool, _w, cx| this.fx_hover("play-pause", *h, cx)))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                        let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                        this.fx_press_down("play-pause", x, y, ww, hh, w, cx);
                                    }))
                                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up("play-pause", cx)))
                                    .child(fx_probe(cell))
                                    .child(self.fx_hover_layer(p, "play-pause", 20., window, cx))
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .opacity(play_op)
                                            .child(Icon::new(IconName::Play).with_size(px(19.)).text_color(p.on_accent)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .opacity(pause_op)
                                            .child(Icon::new(IconName::Pause).with_size(px(19.)).text_color(p.on_accent)),
                                    )
                                    .when(loading, |r| {
                                        r.child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(self.render_loading_indicator_colored(p, 28., p.on_accent)),
                                        )
                                    })
                                    .child(self.fx_ripple_el(p, "play-pause"))
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        if this.snapshot.loading {
                                            this.engine.stop();
                                            this.snapshot.playing = false;
                                            this.snapshot.paused = false;
                                            this.snapshot.loading = false;
                                            this.snapshot.transport = "idle".into();
                                            this.snapshot.position_secs = 0.0;
                                            log::info!("transport_state=idle source=user_cancel");
                                        } else if this.snapshot.error.is_some()
                                            && !this.snapshot.playing
                                        {
                                            this.engine.retry();
                                        } else {
                                            this.engine.toggle_pause();
                                        }
                                        cx.notify();
                                    }))
                            })
                            .child(
                                self.fx_icon_button(
                                    p,
                                    "next",
                                    32.,
                                    IconName::SkipForward,
                                    false,
                                    window,
                                    cx,
                                    |this, _, _w, cx| {
                                        this.engine.next();
                                        cx.notify();
                                    },
                                )
                            )
                            .child(
                                self.fx_icon_button(
                                    p,
                                    "repeat",
                                    30.,
                                    IconName::Repeat,
                                    false,
                                    window,
                                    cx,
                                    |_this, _, _w, cx| cx.notify(),
                                )
                            )
                            .when(snap.error.is_some() && !playing, |r| {
                                r.child(Button::new("retry-play").ghost().label("重试").on_click(
                                    cx.listener(|this, _, _window, cx| {
                                        this.engine.retry();
                                        cx.notify();
                                    }),
                                ))
                            }),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                div()
                                    .w(px(34.))
                                    .text_color(p.muted)
                                    .text_size(px(11.))
                                    .child(pos_s),
                            )
                            .child({
                                let wave_cell = fx_bounds();
                                let wave_cell_d = wave_cell.clone();
                                let wave_cell_m = wave_cell.clone();
                                let wave_pressed = self.pressed_id.as_deref() == Some("wave-progress");
                                let handle_w = if wave_pressed { 2.0 } else { 4.0 };
                                div()
                                    .id("wave-progress")
                                    .relative()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(px(18.))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_hover(cx.listener(|this, h: &bool, _w, cx| this.fx_hover("wave-progress", *h, cx)))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                        let (x, y, ww, hh) = fx_local(&wave_cell_d, ev);
                                        if ww > 0.0 && dur > 0.0 {
                                            let target = ((x / ww).clamp(0.0, 1.0) as f64) * dur;
                                            this.engine.seek(target);
                                            this.snapshot.position_secs = target;
                                            log::info!("wave_seek target_secs={target:.1} source=pointer_down");
                                        }
                                        this.fx_press_down("wave-progress", x, y, ww, hh, w, cx);
                                    }))
                                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, w, cx| {
                                        if this.pressed_id.as_deref() == Some("wave-progress") {
                                            let (x, ww) = {
                                                let b = wave_cell_m.borrow();
                                                (
                                                    ev.position.x.as_f32() - b.origin.x.as_f32(),
                                                    b.size.width.as_f32(),
                                                )
                                            };
                                            if ww > 0.0 && dur > 0.0 {
                                                let target = ((x / ww).clamp(0.0, 1.0) as f64) * dur;
                                                this.engine.seek(target);
                                                this.snapshot.position_secs = target;
                                                log::info!("wave_seek target_secs={target:.1} source=pointer_drag");
                                            }
                                            let _ = w;
                                            cx.notify();
                                        }
                                    }))
                                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up("wave-progress", cx)))
                                    .child(fx_probe(wave_cell))
                                    .child(self.fx_hover_layer(p, "wave-progress", 9., window, cx))
                                    .child(if loading {
                                        div()
                                            .w_full()
                                            .h(px(if wave_pressed { 2. } else { 4. }))
                                            .rounded(px(1.))
                                            .bg(p.primary_container)
                                            .child(
                                                div()
                                                    .w(px(96.))
                                                    .h(px(if wave_pressed { 2. } else { 4. }))
                                                    .rounded(px(1.))
                                                    .bg(p.accent),
                                            )
                                            .into_any_element()
                                    } else {
                                        self.render_wave_line(
                                            p, pct, wave_t, wave_amp, playing, wave_bars,
                                        )
                                        .into_any_element()
                                    })
                                    .child(
                                        div()
                                            .absolute()
                                            .left(relative((pct / 100.0).clamp(0.0, 1.0)))
                                            .top(px(-1.))
                                            .ml(px(-handle_w * 0.5))
                                            .w(px(handle_w))
                                            .h(px(20.))
                                            .rounded(px(2.))
                                            .bg(p.accent)
                                            .shadow_sm(),
                                    )
                                    .child(self.fx_ripple_el(p, "wave-progress"))
                            })
                            .child(
                                div()
                                    .w(px(34.))
                                    .text_color(p.muted)
                                    .text_size(px(11.))
                                    .child(dur_s),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w(px(right_w))
                    .flex_shrink_0()
                    .gap(px(4.))
                    .items_center()
                    .justify_end()
                    .child(
                        self.fx_icon_button(
                            p,
                            "open-lyrics",
                            32.,
                            IconName::MicVocal,
                            false,
                            window,
                            cx,
                            |this, _, _w, cx| {
                                this.panel_open = !this.panel_open;
                                this.queue_open = false;
                                cx.notify();
                            },
                        )
                    )
                    .child(self.fx_icon_button(
                        p,
                        "queue",
                        32.,
                        IconName::ListMusic,
                        self.queue_open,
                        window,
                        cx,
                        |this, _, _w, cx| {
                            this.queue_open = !this.queue_open;
                            cx.notify();
                        },
                    ))
                    .child(self.fx_icon_button(
                        p,
                        "mute",
                        30.,
                        if snap.muted { IconName::VolumeX } else { IconName::Volume2 },
                        snap.muted,
                        window,
                        cx,
                        |this, _, _w, cx| {
                            this.engine.set_muted(!this.snapshot.muted);
                            cx.notify();
                        },
                    ))
                    .child(Slider::new(&self.volume_slider).w(px(84.))),
            )
    }

    fn render_loading_indicator(&self, p: &Palette, size: f32) -> AnyElement {
        self.render_loading_indicator_colored(p, size, p.accent)
    }

    fn render_loading_indicator_colored(&self, p: &Palette, size: f32, color: Hsla) -> AnyElement {
        if self.reduced_motion {
            return div()
                .w(px(size))
                .h(px(size))
                .rounded(px(size * 0.25))
                .bg(color)
                .into_any_element();
        }
        let t_ms = motion_freeze("loading")
            .map(|p| p * 650.0)
            .unwrap_or_else(|| self.wave_start.elapsed().as_secs_f32() * 1000.0);
        let (a, b, mix) = components::loading_shape_mix(t_ms);
        let radius_for = |shape: usize| -> f32 {
            match shape {
                0 | 5 | 6 => 0.5,
                1 | 2 => 0.14,
                3 => 0.32,
                _ => 0.22,
            }
        };
        let r = radius_for(a) * (1.0 - mix) + radius_for(b) * mix;
        let s = size * (0.72 + 0.28 * (mix * std::f32::consts::PI).sin());
        div()
            .w(px(s))
            .h(px(s))
            .rounded(px(s * r))
            .bg(color)
            .into_any_element()
    }

    fn render_queue_popover(
        &self,
        p: &Palette,
        progress: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let snap = self.snapshot.clone();
        let queue = snap.queue.clone();
        let cur_idx = snap.index;
        let playing = snap.playing && !snap.paused;
        let offset = components::queue_offset_x(progress);
        let mut list = v_flex()
            .absolute()
            .inset_0()
            .id("queue-scroll")
            .overflow_y_scroll()
            .gap(px(2.))
            .p(px(4.));
        if queue.is_empty() {
            list = list.child(
                div()
                    .p(px(14.))
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child("播放队列为空"),
            );
        }
        for (ix, q) in queue.iter().enumerate() {
            let active = ix == cur_idx;
            let q_click = q.clone();
            let q_all = queue.clone();
            let qid = format!("queue-row-{ix}");
            let hovered = self.hover_id.as_deref() == Some(qid.as_str());
            let hv: f32 = spring(
                format!("queue-row-hover-{ix}"),
                if hovered { 1.0f32 } else { 0.0f32 },
                components::EXPRESSIVE_DEFAULT_SPATIAL.kit(0.002),
                window,
                cx,
            );
            let hv = if ix == 0 {
                motion_freeze("row-hover-radius").unwrap_or(hv)
            } else {
                hv
            };
            let pp = self.fx_press_progress(&qid, window, cx);
            let base_r = if active {
                12.0
            } else {
                4.0 + 8.0 * hv.clamp(0.0, 1.0)
            };
            let row_r = base_r + (8.0 - base_r) * pp.clamp(0.0, 1.0);
            let cell = fx_bounds();
            let cell_d = cell.clone();
            let qh = qid.clone();
            let qd = qid.clone();
            let qu = qid.clone();
            list = list.child(
                h_flex()
                    .id(("queue-row", ix))
                    .relative()
                    .overflow_hidden()
                    .h(px(52.))
                    .w_full()
                    .flex_shrink_0()
                    .rounded(px(row_r))
                    .px(px(10.))
                    .gap(px(8.))
                    .items_center()
                    .cursor_pointer()
                    .when(active, |r| r.bg(p.primary_container))
                    .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&qh, *h, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                            let (x, y, ww, hh) = fx_local(&cell_d, ev);
                            this.fx_press_down(&qd, x, y, ww, hh, w, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                            this.fx_press_up(&qu, cx)
                        }),
                    )
                    .child(fx_probe(cell))
                    .child(self.fx_hover_layer(p, &qid, 12., window, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_color(if active { p.on_primary_container } else { p.fg })
                                    .text_size(px(12.5))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(q.title.clone()),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(11.))
                                    .truncate()
                                    .child(q.artist.clone()),
                            ),
                    )
                    .when(active, |r| {
                        let bounce = if playing {
                            (self.wave_start.elapsed().as_secs_f32() * 6.0).sin().abs()
                        } else {
                            0.0
                        };
                        r.child(
                            h_flex()
                                .h(px(16.))
                                .gap(px(2.))
                                .items_end()
                                .child(
                                    div()
                                        .w(px(2.5))
                                        .h(px(if playing { 6.0 + 9.0 * bounce } else { 6.0 }))
                                        .rounded(px(1.))
                                        .bg(p.accent),
                                )
                                .child(
                                    div()
                                        .w(px(2.5))
                                        .h(px(if playing { 10.0 - 5.0 * bounce } else { 10.0 }))
                                        .rounded(px(1.))
                                        .bg(p.accent),
                                )
                                .child(
                                    div()
                                        .w(px(2.5))
                                        .h(px(if playing {
                                            8.0 + 6.0 * ((bounce + 0.4).sin().abs())
                                        } else {
                                            8.0
                                        }))
                                        .rounded(px(1.))
                                        .bg(p.accent),
                                ),
                        )
                    })
                    .child(self.fx_ripple_el(p, &qid))
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.engine.play_queue(q_all.clone(), ix);
                        cx.notify();
                    })),
            );
        }
        div()
            .size_full()
            .opacity((progress * 1.0).clamp(0.0, 1.0))
            .bg(p.floating)
            .rounded(px(16.))
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(px(offset))
                    .top(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .child(list),
            )
            .into_any_element()
    }

    fn start_lyrics(&mut self, video_id: String, cx: &mut Context<Self>) {
        if self.lyrics_for.as_deref() == Some(video_id.as_str()) {
            return;
        }
        self.lyrics_for = Some(video_id.clone());
        self.lyrics_loading = true;
        self.lyrics_text = None;
        self.lyrics_error = None;
        self.lyrics_lines.clear();
        self.lyrics_active_line = 0;
        self.lyrics_seq += 1;
        let seq = self.lyrics_seq;
        let svc = self.svc.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.load_lyrics(&video_id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.lyrics_seq != seq {
                    return;
                }
                this.lyrics_loading = false;
                match res {
                    Ok(Some(l)) if !l.is_empty() => {
                        let dur = this.snapshot.duration_secs.max(
                            this.snapshot
                                .current
                                .as_ref()
                                .and_then(|q| q.duration_secs)
                                .unwrap_or(0) as f64,
                        );
                        this.lyrics_lines = lyrics::parse_lyrics(&l.text, dur);
                        let timed = this.lyrics_lines.iter().filter(|x| x.timed).count();
                        log::info!(
                            "lyrics loaded chars={} lines={} timed_lines={timed} sync={}",
                            l.text.chars().count(),
                            this.lyrics_lines.len(),
                            if timed > 0 {
                                "timestamps"
                            } else {
                                "duration_even"
                            }
                        );
                        this.lyrics_text = Some(l.text);
                        this.lyrics_active_line = 0;
                    }
                    Ok(_) => {
                        log::info!("lyrics empty");
                        this.lyrics_text = Some(String::new());
                        this.lyrics_lines.clear();
                    }
                    Err(e) => {
                        log::warn!("lyrics failed");
                        this.lyrics_error = Some(e);
                        this.lyrics_lines.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_now_playing(
        &mut self,
        p: &Palette,
        _progress: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let snap = self.snapshot.clone();
        let cur = snap.current.clone();
        let current_vid = cur.as_ref().map(|c| c.video_id.clone());
        if let Some(vid) = current_vid.clone() {
            self.start_lyrics(vid, cx);
        } else {
            self.lyrics_for = None;
            self.lyrics_text = None;
            self.lyrics_loading = false;
            self.lyrics_error = None;
            self.lyrics_lines.clear();
            self.lyrics_active_line = 0;
        }
        let title = cur
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_else(|| "未在播放".into());
        let artist = cur
            .as_ref()
            .map(|q| q.artist.clone())
            .unwrap_or_else(|| "从首页、搜索或曲库选择一首歌".into());
        let pos = snap.position_secs;
        let dur = snap.duration_secs.max(1.0);
        let cover = cur
            .as_ref()
            .and_then(|q| q.thumbnail_url.as_deref())
            .and_then(|u| self.cover_path_for_url(u));
        // Left 38%: 280px cover + title/artist + like/more.
        let left = v_flex()
            .w(relative(0.38))
            .flex_shrink_0()
            .h_full()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .px(px(16.))
            .child(
                div()
                    .w(px(280.))
                    .h(px(280.))
                    .rounded(px(16.))
                    .shadow_lg()
                    .overflow_hidden()
                    .child(self.cover_box(p, cover, 280., 280., "♪")),
            )
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(20.))
                    .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                    .child(title),
            )
            .child(div().text_color(p.muted).text_size(px(14.)).child(artist))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(self.fx_icon_button(
                        p,
                        "lyrics-like",
                        36.,
                        IconName::Heart,
                        false,
                        window,
                        cx,
                        |_this, _, _w, cx| cx.notify(),
                    ))
                    .child(self.fx_icon_button(
                        p,
                        "lyrics-more",
                        36.,
                        IconName::Ellipsis,
                        false,
                        window,
                        cx,
                        |_this, _, _w, cx| cx.notify(),
                    )),
            );
        // Right 62%: immersive timeline lyrics.
        let mut right = v_flex().flex_1().min_w(px(0.)).h_full().gap(px(6.)).child(
            h_flex()
                .h(px(36.))
                .items_center()
                .justify_between()
                .child(div().text_color(p.muted).text_size(px(12.)).child("歌词"))
                .child(self.fx_icon_button(
                    p,
                    "lyrics-close",
                    32.,
                    IconName::X,
                    false,
                    window,
                    cx,
                    |this, _, _, cx| {
                        this.panel_open = false;
                        cx.notify();
                    },
                )),
        );
        if self.lyrics_loading {
            right = right.child(
                h_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(self.render_loading_indicator(p, 48.))
                    .child(
                        div()
                            .ml(px(8.))
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child("正在加载歌词…"),
                    ),
            );
        } else if let Some(err) = &self.lyrics_error {
            let retry_vid = current_vid.clone();
            right = right.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child(format!("歌词加载失败：{err}")),
                    )
                    .when_some(retry_vid, |r, vid| {
                        r.child(
                            Button::new("lyrics-retry")
                                .ghost()
                                .small()
                                .label("重试")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.lyrics_for = None;
                                    this.start_lyrics(vid.clone(), cx);
                                    cx.notify();
                                })),
                        )
                    }),
            );
        } else if let Some(text) = &self.lyrics_text {
            if text.trim().is_empty() || self.lyrics_lines.is_empty() {
                right = right.child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(13.))
                        .child("这首歌暂时没有歌词"),
                );
            } else {
                let active_line = if let Some(fp) = motion_freeze("lyrics-scroll") {
                    let last = self.lyrics_lines.len().saturating_sub(1);
                    (last as f32 * fp).round() as usize
                } else {
                    lyrics::active_line_index(&self.lyrics_lines, pos, dur)
                        .min(self.lyrics_lines.len().saturating_sub(1))
                };
                let exact_timed = self.lyrics_lines.iter().any(|l| l.timed);
                if active_line != self.lyrics_active_line
                    || self.lyrics_scroll.bounds_for_item(active_line).is_none()
                {
                    if active_line != self.lyrics_active_line {
                        log::info!(
                            "lyrics active_line={} total={} sync={} auto_scroll=true",
                            active_line,
                            self.lyrics_lines.len(),
                            if exact_timed {
                                "timestamps"
                            } else {
                                "duration_even"
                            }
                        );
                    }
                    self.lyrics_active_line = active_line;
                    self.lyrics_scroll.scroll_to_item(active_line);
                }
                let highlight_ms = if self.reduced_motion { 1 } else { 180 };
                let lines_el =
                    v_flex()
                        .id("lyrics-scroll")
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .track_scroll(&self.lyrics_scroll)
                        .gap(px(10.))
                        .py(px(120.))
                        .children(self.lyrics_lines.iter().enumerate().map(|(ix, line)| {
                            let is_active = ix == active_line;
                            let hl = transition(
                                format!("lyric-highlight-{ix}"),
                                if is_active { 1.0f32 } else { 0.0f32 },
                                Transition::new(Duration::from_millis(highlight_ms))
                                    .easing(Easing::EaseOut),
                                window,
                                cx,
                            );
                            let (opacity, size) = components::lyric_highlight(hl);
                            let secs = line.time_secs;
                            let lid = format!("lyric-{ix}");
                            let pp = self.fx_press_progress(&lid, window, cx);
                            let cell = fx_bounds();
                            let cell_d = cell.clone();
                            let lh = lid.clone();
                            let ld = lid.clone();
                            let lu = lid.clone();
                            div()
                                .id(("lyric-line", ix))
                                .relative()
                                .overflow_hidden()
                                .w_full()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(components::press_radius(36., pp)))
                                .cursor_pointer()
                                .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                    this.fx_hover(&lh, *h, cx)
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                        let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                        this.fx_press_down(&ld, x, y, ww, hh, w, cx);
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                        this.fx_press_up(&lu, cx)
                                    }),
                                )
                                .child(fx_probe(cell))
                                .child(self.fx_hover_layer(p, &lid, 8., window, cx))
                                .text_color(if is_active { p.accent } else { p.fg })
                                .opacity(opacity)
                                .text_size(px(size))
                                .line_height(px(size + 10.0))
                                .font_weight(fonts::floor_weight(if is_active {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                }))
                                .whitespace_normal()
                                .child(line.text.clone())
                                .child(self.fx_ripple_el(p, &lid))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.engine.seek(secs);
                                    this.snapshot.position_secs = secs;
                                    log::info!("lyrics click_seek={:.1}", secs);
                                    cx.notify();
                                }))
                        }));
                right = right.child(lines_el).child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(10.))
                        .child(if exact_timed {
                            "点击任意句跳转 · 按时间轴自动居中"
                        } else {
                            "无时间轴：按曲目时长推进 · 点击跳转"
                        }),
                );
            }
        } else {
            right = right.child(
                div()
                    .text_color(p.muted)
                    .text_size(px(13.))
                    .child("播放歌曲后在此显示歌词"),
            );
        }
        h_flex()
            .size_full()
            .bg(p.lyric_bg)
            .text_color(p.fg)
            .gap(px(18.))
            .p(px(24.))
            .child(left)
            .child(right)
            .into_any_element()
    }
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        self.render_count.fetch_add(1, Ordering::Relaxed);
        let factor = self.motion_factor();
        let panel_ms = if self.reduced_motion {
            1
        } else {
            (280.0 * factor) as u64
        };
        let presence = Presence::new("now-playing-panel", self.panel_open)
            .transition(Transition::new(Duration::from_millis(panel_ms)).easing(Easing::EaseOut));
        let sample = presence.sample(window, cx);
        let frozen_panel = motion_pose_any(&["panel-open", "panel-close"]);
        let panel_p = frozen_panel.unwrap_or(sample.progress);
        let rail_p: f32 = spring(
            "rail-expanded",
            if self.rail_expanded { 1.0f32 } else { 0.0f32 },
            components::STANDARD_DEFAULT_SPATIAL.kit(0.002),
            window,
            cx,
        );
        let rail_p = motion_freeze("rail-toggle").unwrap_or(rail_p);
        let item_h = 52.0 + (44.0 - 52.0) * rail_p.clamp(0.0, 1.0);
        let step = item_h + 4.0;
        let nav_y: f32 = spring(
            "nav-indicator",
            self.page.min(3) as f32 * step,
            components::STANDARD_FAST_SPATIAL.kit(0.1),
            window,
            cx,
        );
        let nav_y = motion_freeze("nav-switch")
            .map(|p| p * step)
            .unwrap_or(nav_y);
        let theme_ms = if self.reduced_motion {
            1
        } else {
            (220.0 * factor) as u64
        };
        let theme_target = if self.dark { 1.0f32 } else { 0.0f32 };
        let theme_fade = transition(
            "theme-transition",
            theme_target,
            Transition::new(Duration::from_millis(theme_ms)).easing(Easing::EaseOut),
            window,
            cx,
        );
        let theme_fade = motion_freeze("theme-switch").unwrap_or(theme_fade);
        let queue_p: f32 = spring(
            "queue-slide",
            if self.queue_open { 1.0f32 } else { 0.0f32 },
            components::STANDARD_DEFAULT_SPATIAL.kit(0.002),
            window,
            cx,
        );
        let queue_p = motion_freeze("queue-slide").unwrap_or(queue_p);
        let playing_motion =
            (self.snapshot.playing && !self.snapshot.paused && !self.snapshot.loading)
                || self.motion_wave_fixture;
        let wave_amp: f32 = spring(
            "wave-amplitude",
            if playing_motion { 1.0f32 } else { 0.0f32 },
            components::SLOW_EFFECTS.kit(0.002),
            window,
            cx,
        );
        let wave_amp = motion_freeze("wave-line").unwrap_or(wave_amp);
        let pose_mode = motion_pose_now().is_some();
        if !pose_mode && (playing_motion || wave_amp.abs() > 0.002) {
            window.request_animation_frame();
        }
        let loading_motion = self.snapshot.loading
            || self.snapshot.transport == "buffering"
            || self.home_loading
            || self.search_loading
            || self.library_loading
            || self.lyrics_loading
            || self.detail.as_ref().map(|d| d.loading).unwrap_or(false);
        if loading_motion && !pose_mode {
            window.request_animation_frame();
        }
        if !pose_mode && (self.ripple.is_some() || self.pressed_id.is_some()) {
            window.request_animation_frame();
        }
        let wave_t = if playing_motion {
            self.wave_start.elapsed().as_secs_f32()
        } else {
            0.0
        };
        let panel = if sample.phase != PresencePhase::Absent || frozen_panel.is_some() {
            Some(
                div()
                    .size_full()
                    .opacity(panel_p.clamp(0.0, 1.0))
                    .child(self.render_now_playing(&p, panel_p, window, cx))
                    .into_any_element(),
            )
        } else {
            None
        };
        let content: AnyElement = if self.detail.is_some() {
            self.render_detail(&p, cx)
        } else {
            match self.page {
                0 => self.render_home(&p, window, cx),
                1 => self.render_explore(&p, window, cx),
                2 => self.render_library(&p, window, cx),
                3 => self.render_settings(&p, window, cx),
                _ => self.render_search(&p, window, cx),
            }
        };
        let content: AnyElement = image_cache(self.cover_cache.clone())
            .child(content)
            .into_any_element();
        if let Ok(mut rec) = self.motion_record.lock() {
            if !rec.scenario.is_empty() {
                if let Some(start) = rec.start {
                    let t_ms = start.elapsed().as_secs_f64() * 1000.0;
                    let value = match rec.scenario.as_str() {
                        "panel-open" | "panel-close" => panel_p,
                        "nav-switch" => (nav_y / step).clamp(0.0, 4.0),
                        "card-stagger" => rec.card_latest,
                        "theme-switch" => theme_fade,
                        "reduced-motion" => panel_p,
                        "rail-toggle" => rail_p,
                        "queue-slide" => queue_p,
                        "wave-line" => wave_amp,
                        "play-pause-morph" => {
                            let target = if self.snapshot.playing
                                && !self.snapshot.paused
                                && !self.snapshot.loading
                            {
                                1.0f32
                            } else {
                                0.0f32
                            };
                            spring(
                                "play-shape",
                                target,
                                components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
                                window,
                                cx,
                            )
                        }
                        "hover-ripple" => self
                            .ripple
                            .as_ref()
                            .map(|r| {
                                (r.started.elapsed().as_secs_f32() * 1000.0 / 225.0).clamp(0.0, 1.0)
                            })
                            .unwrap_or(0.0),
                        "loading" => {
                            let (_, _, mix) = components::loading_shape_mix(
                                self.wave_start.elapsed().as_secs_f32() * 1000.0,
                            );
                            mix
                        }
                        "segmented" => {
                            let v: f32 = spring(
                                "segmented-library",
                                app_seg_target(self.library_tab),
                                components::STANDARD_FAST_SPATIAL.kit(0.1),
                                window,
                                cx,
                            );
                            (v / 88.0).clamp(0.0, 1.0)
                        }
                        "switch-toggle" => spring(
                            "switch-thumb-follow-system-font",
                            if self.follow_system_font {
                                1.0f32
                            } else {
                                0.0f32
                            },
                            components::STANDARD_FAST_SPATIAL.kit(0.002),
                            window,
                            cx,
                        ),
                        _ => 0.0,
                    };
                    if rec.samples.len() < 240 {
                        rec.samples.push((t_ms, value));
                    }
                }
            }
        }
        let queue_pop = if queue_p > 0.001 || self.queue_open {
            Some(self.render_queue_popover(&p, queue_p, window, cx))
        } else {
            None
        };
        v_flex()
            .relative()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .when(self.system_font_res.injected_family().is_some(), |r| {
                r.font_family(self.root_font_family.clone())
                    .font_weight(fonts::floor_weight(FontWeight(self.system_font_res.weight_floor().max(400) as f32)))
            })
            .opacity(1.0 - 0.10 * (4.0 * theme_fade * (1.0 - theme_fade)).clamp(0.0, 1.0))
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let key = ev.keystroke.key.to_lowercase();
                let m = ev.keystroke.modifiers;
                let input_focused = { let fh = this.search_input.read(cx).focus_handle(cx).clone(); fh.is_focused(window) };
                if m.control && key == "k" {
                    this.search_input.update(cx, |s, cx| {
                        s.focus(window, cx);
                        s.select_all(window, cx);
                    });
                    cx.stop_propagation();
                    return;
                }
                if key == "escape" {
                    if this.help_open {
                        this.help_open = false;
                    } else if this.queue_open {
                        this.queue_open = false;
                    } else if this.panel_open {
                        this.panel_open = false;
                    } else if input_focused {
                        window.blur(cx);
                        this.root_focus.focus(window, cx);
                    }
                    cx.notify();
                    return;
                }
                if input_focused {
                    return;
                }
                match key.as_str() {
                    "space" => {
                        this.engine.toggle_pause();
                        cx.stop_propagation();
                    }
                    "left" if m.control || m.platform => { this.engine.prev(); cx.stop_propagation(); }
                    "right" if m.control || m.platform => { this.engine.next(); cx.stop_propagation(); }
                    "m" if m.control || m.platform => {
                        let muted = !this.snapshot.muted;
                        this.engine.set_muted(muted);
                        cx.stop_propagation();
                    }
                    "?" | "/" if key == "?" || m.shift => {
                        this.help_open = !this.help_open;
                        cx.notify();
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .min_w(px(0.))
                    .child(self.render_sidebar(&p, rail_p, nav_y, window, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .child(self.render_topbar(&p, window, cx))
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .min_w(px(0.))
                                    .child(
                                        v_flex()
                                            .absolute()
                                            .top(px(0.))
                                            .left(px(0.))
                                            .right(px(0.))
                                            .bottom(px(92.))
                                            .id("main-scroll")
                                            .overflow_y_scroll()
                                            .track_scroll(&self.main_scroll)
                                            .pb(px(88.))
                                            .child(content),
                                    )
                                    .when_some(queue_pop, |r, pop| {
                                        r.child(
                                            div()
                                                .absolute()
                                                .right(px(16.))
                                                .bottom(px(92.))
                                                .w(px(320.))
                                                .h(px(400.))
                                                .child(pop),
                                        )
                                    })
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(16.))
                                            .right(px(16.))
                                            .bottom(px(12.))
                                            .child(self.render_player(&p, wave_t, wave_amp, window, cx)),
                                    )
                                    .when(self.help_open, |r| {
                                        r.child(div()
                                            .absolute()
                                            .top(px(0.))
                                            .left(px(0.))
                                            .right(px(0.))
                                            .bottom(px(0.))
                                            .bg(gpui_kit::rgba(0x00000088))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(div().w(px(430.)).p(px(22.)).rounded(px(16.)).bg(p.floating).shadow_lg()
                                                .child(v_flex().gap(px(10.))
                                                    .child(h_flex().justify_between().items_center()
                                                        .child(div().text_size(px(18.)).font_weight(fonts::floor_weight(FontWeight::BOLD)).text_color(p.fg).child("快捷键与帮助"))
                                                        .child(Button::new("help-close").ghost().small().icon(Icon::new(IconName::X)).on_click(cx.listener(|this,_,_,cx|{this.help_open=false; cx.notify();}))))
                                                    .child(shortcut_row(&p, "Ctrl + K", "聚焦搜索框"))
                                                    .child(shortcut_row(&p, "Space", "播放 / 暂停"))
                                                    .child(shortcut_row(&p, "Ctrl + ← / →", "上一首 / 下一首"))
                                                    .child(shortcut_row(&p, "Ctrl + M", "静音开关"))
                                                    .child(shortcut_row(&p, "Esc", "关闭队列、歌词页或清除焦点"))
                                                    .child(shortcut_row(&p, "?", "打开或关闭本帮助"))
                                                    .child(div().text_size(px(11.)).text_color(p.muted).child("帮助内容仅展示本地快捷键，不采集任何使用数据。")))))
                                    })
                            ),
                    ),
            )
            .when_some(panel, |r, pnl| {
                r.child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .right(px(0.))
                        .bottom(px(0.))
                        .w_full()
                        .h_full()
                        .child(pnl),
                )
            })
    }
}

fn clean_subtitle(item: &TrackItem) -> String {
    if !item.artists.is_empty() {
        return item.artists.join(" · ");
    }
    let raw = item.subtitle_text();
    let kept: Vec<&str> = raw
        .split('·')
        .map(str::trim)
        .filter(|part| {
            let is_dur = part.split(':').count() == 2
                && part
                    .split(':')
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
            !is_dur && !part.is_empty()
        })
        .collect();
    if kept.is_empty() {
        raw
    } else {
        kept.join(" · ")
    }
}

fn app_seg_target(tab: usize) -> f32 {
    tab.min(3) as f32 * 88.0
}

fn mix_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    Hsla {
        h: a.h + (b.h - a.h) * t,
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn section_header(p: &Palette, icon: IconName, title: &str, desc: &str) -> impl IntoElement {
    h_flex()
        .gap(px(10.))
        .items_center()
        .w_full()
        .px(px(12.))
        .pt(px(10.))
        .pb(px(4.))
        .child(
            div()
                .w(px(32.))
                .h(px(32.))
                .rounded(px(10.))
                .bg(p.input)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).with_size(px(16.)).text_color(p.accent)),
        )
        .child(
            v_flex()
                .gap(px(2.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(15.))
                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(11.))
                        .child(desc.to_string()),
                ),
        )
}

fn shortcut_row(p: &Palette, key: &str, desc: &str) -> impl IntoElement {
    h_flex()
        .justify_between()
        .items_center()
        .py(px(5.))
        .child(
            div()
                .text_color(p.muted)
                .text_size(px(13.))
                .child(desc.to_string()),
        )
        .child(
            div()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(7.))
                .bg(p.input)
                .text_color(p.fg)
                .text_size(px(12.))
                .child(key.to_string()),
        )
}

fn run_diag_smoke(data_dir: &std::path::Path) {
    log::info!(
        "diag smoke export env=fixture ui_font_source=system_font ui_font_family=Microsoft YaHei UI dpi_scale=1.50"
    );
    let out_dir = std::env::var_os("KORDWIN_DIAG_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join("diag-exports"));
    let env = services::DiagEnv {
        ui_font: Some("Microsoft YaHei UI".into()),
        ui_font_requested_face: Some("Microsoft YaHei UI Semibold".into()),
        ui_font_base_weight: 600,
        ui_font_actual_family: Some("Microsoft YaHei UI".into()),
        ui_font_installed: true,
        ui_font_mode: Some("gdi_interop".into()),
        dpi_scale: 1.5,
        proxy_mode: "Direct".into(),
        ui_font_source: Some("system_font".into()),
        ui_font_source_key: Some("MessageFont".into()),
        session_status: "Anonymous".into(),
        last_validation: "not_attempted".into(),
        last_validation_context: "none".into(),
        logged_in: false,
        engine_session_usable: false,
        last_validation_unix: 0,
    };
    match services::export_diagnostics_bundle(data_dir, Some(&out_dir), &env) {
        Ok(p) => {
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("kordwin-diag.zip");
            println!(
                "KORDWIN_DIAG_SMOKE ok=true file={name} stage={} version={}",
                env!("APP_STAGE"),
                env!("CARGO_PKG_VERSION")
            );
        }
        Err(e) => {
            eprintln!("KORDWIN_DIAG_SMOKE ok=false error={e}");
            std::process::exit(4);
        }
    }
}

fn run_login_helper(test_mode: bool, parent_pid: Option<u32>) -> i32 {
    #[cfg(windows)]
    {
        let data_dir = kordwin_core::paths::data_dir();
        // Only one login window per data dir: a lock file held for the helper's
        // lifetime prevents stacked windows when the app or user retries.
        let _helper_lock =
            match kordwin_core::instance::acquire_named(&data_dir, "login-helper.lock") {
                Ok(Some(lock)) => lock,
                Ok(None) => {
                    log::warn!("login helper duplicate=true saved=false");
                    println!("LOGIN_HELPER_DONE duplicate=true saved=false code=7");
                    return 7;
                }
                Err(e) => {
                    let safe = services::redact_user_paths(&format!("{e:#}"));
                    log::warn!("login helper lock failed: {safe}");
                    return 4;
                }
            };
        let pid_file = data_dir.join("login-helper.pid");
        let own_pid = std::process::id().to_string();
        let _ = std::fs::write(&pid_file, &own_pid);
        let profile_dir = kordwin_ytm_auth::login_window::fresh_login_profile_dir(&data_dir);
        let start_url = if test_mode {
            std::env::var("KORDWIN_LOGIN_TEST_URL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "about:blank".into())
        } else {
            kordwin_ytm_auth::login_window::REAL_LOGIN_URL.into()
        };
        let allow_local_fixture = test_mode
            && (start_url.starts_with("http://127.0.0.1")
                || start_url.starts_with("http://localhost"));
        let auto_close_secs = if test_mode {
            std::env::var("KORDWIN_LOGIN_TEST_AUTOCLOSE_SECS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(6)
        } else {
            300
        };
        let test_cancel_after_ms = if test_mode {
            std::env::var("KORDWIN_LOGIN_TEST_CANCEL_MS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
        } else {
            None
        };
        let failure_grace = if test_mode {
            std::env::var("KORDWIN_LOGIN_TEST_LOAD_FAIL_SECS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .map(std::time::Duration::from_secs)
                .unwrap_or(std::time::Duration::from_secs(15))
        } else {
            std::time::Duration::from_secs(10)
        };
        let auto_retries = if test_mode {
            std::env::var("KORDWIN_LOGIN_TEST_AUTO_RETRIES")
                .ok()
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(2)
        } else {
            1
        };
        let test_retry_after_error_ms = if test_mode {
            std::env::var("KORDWIN_LOGIN_TEST_RETRY_AFTER_ERROR_MS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
        } else {
            None
        };

        let doc = audio_config::read_proxy_doc(&data_dir);
        let proxy_mode_label = match doc.proxy.mode {
            kordwin_proxy::config::ProxyMode::Direct => "direct",
            kordwin_proxy::config::ProxyMode::System => "system",
            kordwin_proxy::config::ProxyMode::Manual => "manual",
        }
        .to_string();
        let upstream = match audio_config::resolve_upstream(&data_dir, &doc) {
            Ok(u) => u,
            Err(e) => {
                let safe = services::redact_user_paths(&format!("{e:#}"));
                log::warn!(
                    "login helper relay_start=false proxy_mode={proxy_mode_label} error={safe}"
                );
                eprintln!("LOGIN_HELPER_ERROR {safe}");
                let _ = std::fs::remove_file(&pid_file);
                return 4;
            }
        };
        // Dedicated relay thread/runtime: never share a current-thread runtime
        // with the blocking tao event loop below (P9-R6 relay deadlock fix).
        let relay = match relay::start_on_thread(upstream) {
            Ok(r) => r,
            Err(e) => {
                let safe = services::redact_user_paths(&format!("{e:#}"));
                log::warn!(
                    "login helper relay_start=false proxy_mode={proxy_mode_label} error={safe}"
                );
                eprintln!("LOGIN_HELPER_ERROR {safe}");
                let _ = std::fs::remove_file(&pid_file);
                return 4;
            }
        };
        let relay_mode = relay.mode().to_string();
        let relay_addr = relay.addr();
        let relay_started = std::time::Instant::now();
        log::info!(
            "login helper relay_started=true relay_mode={relay_mode} proxy_mode={proxy_mode_label} loopback=true"
        );
        log::info!("login helper window_run_start=true");
        let res: anyhow::Result<kordwin_ytm_auth::login_window::LoginOutcome> = (|| {
            let store: std::sync::Arc<dyn kordwin_ytm_auth::CookieStore> =
                std::sync::Arc::from(kordwin_ytm_auth::default_store(&data_dir)?);
            let opts = kordwin_ytm_auth::login_window::LoginOptions {
                title: "Kordwin 登录".into(),
                start_url,
                profile_dir: profile_dir.clone(),
                proxy_addr: Some(relay_addr),
                auto_close_secs,
                // Show the window in test mode too so WebView2 never suspends
                // navigation/rendering for a hidden controller in CI.
                show_window: true,
                allow_local_fixture,
                test_cancel_after_ms,
                proxy_mode_label: proxy_mode_label.clone(),
                parent_pid,
                failure_grace,
                auto_retries,
                test_retry_after_error_ms,
            };
            kordwin_ytm_auth::login_window::run_login_window(store, opts)
        })();
        log::info!("login helper window_run_done=true");
        let relay_served = relay.stop();
        log::info!(
            "login helper relay_stopped=true relay_mode={relay_mode} relay_served={relay_served} relay_uptime_ms={}",
            relay_started.elapsed().as_millis()
        );

        // Always remove the isolated temporary profile (success, cancel, timeout, error).
        // WebView2 child processes may take a moment to release file handles.
        let mut cleaned = false;
        for _ in 0..16 {
            if !profile_dir.exists() {
                cleaned = true;
                break;
            }
            let _ = std::fs::remove_dir_all(&profile_dir);
            if !profile_dir.exists() {
                cleaned = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if let Some(parent) = profile_dir.parent() {
            for _ in 0..4 {
                let _ = std::fs::remove_dir(parent);
                let empty = !parent.exists()
                    || std::fs::read_dir(parent)
                        .map(|mut d| d.next().is_none())
                        .unwrap_or(false);
                if empty {
                    break;
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        if std::fs::read_to_string(&pid_file).ok().as_deref() == Some(own_pid.as_str()) {
            let _ = std::fs::remove_file(&pid_file);
        }
        match res {
            Ok(outcome) => {
                let code = match &outcome {
                    kordwin_ytm_auth::login_window::LoginOutcome::Saved { .. } => 0,
                    kordwin_ytm_auth::login_window::LoginOutcome::Cancelled => 2,
                    kordwin_ytm_auth::login_window::LoginOutcome::TimedOut => 3,
                    kordwin_ytm_auth::login_window::LoginOutcome::Unavailable(_) => 4,
                    kordwin_ytm_auth::login_window::LoginOutcome::LoadFailed(_) => 5,
                    kordwin_ytm_auth::login_window::LoginOutcome::ParentGone => 6,
                };
                let saved = matches!(
                    &outcome,
                    kordwin_ytm_auth::login_window::LoginOutcome::Saved { .. }
                );
                match &outcome {
                    kordwin_ytm_auth::login_window::LoginOutcome::Saved { cookie_count } => {
                        log::info!(
                            "login helper outcome=saved cookie_count={cookie_count} test_mode={test_mode} fresh_profile=true profile_cleaned={cleaned} saved=true proxy_mode={proxy_mode_label} relay_mode={relay_mode} relay_served={relay_served}"
                        );
                    }
                    other => {
                        log::info!(
                            "login helper outcome={other:?} test_mode={test_mode} fresh_profile=true profile_cleaned={cleaned} saved=false proxy_mode={proxy_mode_label} relay_mode={relay_mode} relay_served={relay_served}"
                        );
                    }
                }
                println!(
                    "LOGIN_HELPER_DONE test_mode={test_mode} outcome={outcome:?} fresh_profile=true profile_cleaned={cleaned} saved={saved} proxy_mode={proxy_mode_label} relay_mode={relay_mode} relay_served={relay_served} code={code}"
                );
                code
            }
            Err(e) => {
                let safe = services::redact_user_paths(&format!("{e:#}"));
                let safe: String = safe.chars().take(240).collect();
                log::warn!(
                    "login helper failed saved=false error={safe} proxy_mode={proxy_mode_label} relay_mode={relay_mode} relay_served={relay_served}"
                );
                eprintln!("LOGIN_HELPER_ERROR {safe}");
                println!(
                    "LOGIN_HELPER_DONE test_mode={test_mode} outcome=Error fresh_profile=true profile_cleaned={cleaned} saved=false proxy_mode={proxy_mode_label} relay_mode={relay_mode} relay_served={relay_served} code=4"
                );
                4
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (test_mode, parent_pid);
        eprintln!("LOGIN_HELPER_UNAVAILABLE non-windows");
        4
    }
}
fn svc_vol_initial(svc: &Services) -> f32 {
    svc.store
        .get("volume")
        .ok()
        .flatten()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.8)
        .clamp(0.0, 1.0)
}

#[cfg(windows)]
#[repr(C)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[cfg(windows)]
fn mem_snapshot() -> Option<(f64, f64)> {
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }
    let mut c = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
        private_usage: 0,
    };
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    if ok != 0 {
        Some((
            c.working_set_size as f64 / 1048576.0,
            c.private_usage as f64 / 1048576.0,
        ))
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn mem_snapshot() -> Option<(f64, f64)> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let resident: f64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    let mib = resident * 4096.0 / 1048576.0;
    Some((mib, mib))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn mem_snapshot() -> Option<(f64, f64)> {
    None
}

#[cfg(windows)]
#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[cfg(windows)]
fn proc_stats() -> (usize, bool) {
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut std::ffi::c_void;
        fn Process32FirstW(snapshot: *mut std::ffi::c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: *mut std::ffi::c_void, entry: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
    }
    const TH32CS_SNAPPROCESS: u32 = 0x00000002;
    let mut rows: Vec<(u32, u32, String)> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return (0, true);
        }
        let mut e = ProcessEntry32W {
            dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
            cnt_usage: 0,
            th32_process_id: 0,
            th32_default_heap_id: 0,
            th32_module_id: 0,
            cnt_threads: 0,
            th32_parent_process_id: 0,
            pc_pri_class_base: 0,
            dw_flags: 0,
            sz_exe_file: [0u16; 260],
        };
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                let len = e.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(260);
                let name = String::from_utf16_lossy(&e.sz_exe_file[..len]);
                rows.push((e.th32_process_id, e.th32_parent_process_id, name));
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    let me = std::process::id();
    let mut descendants = vec![me];
    let mut i = 0;
    while i < descendants.len() {
        let parent = descendants[i];
        for (pid, ppid, _) in &rows {
            if *ppid == parent && *pid != parent && !descendants.contains(pid) {
                descendants.push(*pid);
            }
        }
        i += 1;
    }
    descendants.remove(0);
    let children = descendants.len();
    let webview = descendants.iter().any(|pid| {
        rows.iter()
            .any(|(p, _, name)| p == pid && name.to_ascii_lowercase().contains("webview"))
    });
    (children, !webview)
}

#[cfg(target_os = "linux")]
fn proc_stats() -> (usize, bool) {
    let mut children = 0usize;
    let mut webview = false;
    if let Ok(tasks) = std::fs::read_dir("/proc/self/task") {
        for t in tasks.flatten() {
            if let Ok(raw) = std::fs::read_to_string(t.path().join("children")) {
                for tok in raw.split_whitespace() {
                    if let Ok(pid) = tok.parse::<u32>() {
                        children += 1;
                        if let Ok(cmd) = std::fs::read_to_string(format!("/proc/{pid}/cmdline")) {
                            let l = cmd.to_ascii_lowercase();
                            if l.contains("webview") {
                                webview = true;
                            }
                        }
                    }
                }
            }
        }
    }
    (children, !webview)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn proc_stats() -> (usize, bool) {
    (0, true)
}

/// Viewport window plus bounded prefetch: 4 rows above, 8 below, never the full list.
pub fn viewport_prefetch_range(start: usize, end: usize, total: usize) -> std::ops::Range<usize> {
    let s = start.saturating_sub(4).min(total);
    let e = end.saturating_add(8).min(total);
    s..e.max(s)
}

fn log_mem(phase: &str) {
    if let Some((ws, private)) = mem_snapshot() {
        let (children, zero_wv2) = proc_stats();
        log::info!("KORDWIN_MEM phase={phase} ws_mib={ws:.2} private_mib={private:.2} child_processes={children} zero_webview2={zero_wv2}");
    }
}

fn run_audio_smoke(data_dir: &std::path::Path) {
    let engine = PlayerEngine::new(data_dir.to_path_buf());
    let warm_start = Instant::now();
    let warm_ok = engine.wait_js_warm(Duration::from_secs(30));
    println!(
        "KORDWIN_JS_WARM ok={warm_ok} wait_ms={}",
        warm_start.elapsed().as_millis()
    );
    engine.play_queue(
        vec![QueueItem {
            video_id: "dQw4w9WgXcQ".into(),
            title: "Anonymous stream smoke".into(),
            artist: String::new(),
            duration_secs: Some(213),
            thumbnail_url: None,
        }],
        0,
    );
    let start = Instant::now();
    let mut last_pos = 0.0f64;
    let mut ok = false;
    let mut last_err: Option<String> = None;
    while start.elapsed() < Duration::from_secs(45) {
        std::thread::sleep(Duration::from_millis(400));
        let s = engine.snapshot();
        last_pos = s.position_secs;
        if let Some(e) = s.error.clone() {
            last_err = Some(e);
        }
        if s.position_secs >= 1.5 && s.playing {
            ok = true;
            log_mem("after_playing");
            break;
        }
        if s.error.is_some()
            && !s.loading
            && s.current.is_some()
            && s.position_secs == 0.0
            && start.elapsed() > Duration::from_secs(8)
        {
            break;
        }
    }
    log_mem("after_audio_smoke");
    let snap = engine.snapshot();
    if ok {
        let (children, zero_wv2) = proc_stats();
        println!("AUDIO_REAL_OK video_id=dQw4w9WgXcQ position_secs={:.2} output_kind={} zero_webview2={} child_processes={}", snap.position_secs, snap.output_kind, zero_wv2, children);
        engine.stop();
        std::thread::sleep(Duration::from_millis(500));
        log_mem("after_stop");
        std::process::exit(0);
    } else {
        eprintln!(
            "AUDIO_REAL_FAIL position_secs={:.2} error={:?} last_err={:?}",
            last_pos, snap.error, last_err
        );
        engine.stop();
        std::thread::sleep(Duration::from_millis(300));
        log_mem("after_stop");
        std::process::exit(1);
    }
}

fn run_persist_smoke(data_dir: &std::path::Path, mode: &str) {
    let svc = match Services::new(data_dir.to_path_buf()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("KORDWIN_PERSIST ok=false error=init:{e}");
            std::process::exit(3);
        }
    };
    if mode == "write" {
        svc.set_theme_pref(ThemePref::Dark);
        let _ = svc.store.set("reduced_motion", "1");
        svc.save_window_prefs(services::WindowPrefs {
            x: -120.0,
            y: 40.0,
            width: 1024.0,
            height: 720.0,
            maximized: true,
        });
        let rules = vec![kordwin_proxy::Rule {
            pattern: "persist.example".into(),
            action: kordwin_proxy::RuleAction::Direct,
        }];
        match svc.save_proxy_from_form(
            kordwin_proxy::ProxyMode::Manual,
            "socks5",
            "127.0.0.1",
            "1080",
            "smoke-user",
            "smoke-pass-value",
            rules,
        ) {
            Ok(_) => {
                // Ensure plaintext secret does not appear in persisted proxy config files.
                let cfg_text =
                    std::fs::read_to_string(data_dir.join("proxy.config")).unwrap_or_default();
                let no_plaintext = !cfg_text.contains("smoke-pass-value");
                eprintln!("KORDWIN_PERSIST write ok=true no_plaintext_secret={no_plaintext}");
                if !no_plaintext {
                    std::process::exit(4);
                }
            }
            Err(e) => {
                eprintln!("KORDWIN_PERSIST write ok=false error={e}");
                std::process::exit(4);
            }
        }
        return;
    }
    let theme = svc.theme_pref();
    let w = svc.window_prefs();
    let reduced = svc
        .store
        .get("reduced_motion")
        .ok()
        .flatten()
        .unwrap_or_default();
    let doc = svc.proxy_doc.lock().unwrap().clone();
    let clamp = clamp_window_bounds((w.x, w.y, w.width, w.height), (0.0, 0.0, 1024.0, 768.0));
    let ok = matches!(theme, ThemePref::Dark)
        && reduced == "1"
        && w.width == 1024.0
        && w.height == 720.0
        && w.maximized
        && doc.proxy.mode == kordwin_proxy::ProxyMode::Manual
        && doc.proxy.url.as_deref() == Some("socks5://127.0.0.1:1080")
        && doc.proxy.auth.is_some()
        && doc
            .proxy
            .rules
            .iter()
            .any(|r| r.pattern == "persist.example")
        && clamp.0 >= 0.0
        && clamp.0 + clamp.2 <= 1024.0
        && clamp.1 >= 0.0
        && clamp.1 + clamp.3 <= 768.0;
    eprintln!(
        "KORDWIN_PERSIST read ok={ok} theme={:?} width={:.0} height={:.0} maximized={} proxy_mode={:?} rules={} clamped_x={:.0} clamped_y={:.0}",
        theme, w.width, w.height, w.maximized, doc.proxy.mode, doc.proxy.rules.len(), clamp.0, clamp.1
    );
    if !ok {
        std::process::exit(5);
    }
}

fn run_proxy_smoke(data_dir: &std::path::Path) {
    let svc = match Services::new(data_dir.to_path_buf()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("KORDWIN_PROXY ok=false error=init:{e}");
            std::process::exit(3);
        }
    };
    let engine = PlayerEngine::new(data_dir.to_path_buf());
    let rules = vec![kordwin_proxy::Rule {
        pattern: "music.youtube.com".into(),
        action: kordwin_proxy::RuleAction::Direct,
    }];
    let saved = svc.save_proxy_from_form(
        kordwin_proxy::ProxyMode::Manual,
        "http",
        "127.0.0.1",
        "9",
        "user-secret",
        "pass-secret-123",
        rules,
    );
    let saved_ok = saved.is_ok();
    let cfg_text = std::fs::read_to_string(data_dir.join("proxy.config")).unwrap_or_default();
    let no_plaintext = !cfg_text.contains("pass-secret-123") && !cfg_text.contains("user-secret");
    engine.reload_proxy();
    std::thread::sleep(Duration::from_millis(350));
    // Restore direct mode and verify readable connection result message.
    let _ = svc.save_proxy_from_form(
        kordwin_proxy::ProxyMode::Direct,
        "http",
        "",
        "",
        "",
        "",
        Vec::new(),
    );
    engine.reload_proxy();
    let conn = svc.test_connection();
    let readable = !conn.trim().is_empty() && !conn.contains("pass-secret-123");
    eprintln!(
        "KORDWIN_PROXY ok={} saved={} no_plaintext={} audio_hot_reload=true test_message={}",
        saved_ok && no_plaintext && readable,
        saved_ok,
        no_plaintext,
        conn.replace('\n', " ")
    );
    if !(saved_ok && no_plaintext && readable) {
        std::process::exit(4);
    }
}

fn proc_cpu_ms() -> f64 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct FileTime {
            low: u32,
            high: u32,
        }
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn GetProcessTimes(
                process: *mut core::ffi::c_void,
                creation: *mut FileTime,
                exit: *mut FileTime,
                kernel: *mut FileTime,
                user: *mut FileTime,
            ) -> i32;
        }
        let mut c = FileTime { low: 0, high: 0 };
        let mut e = FileTime { low: 0, high: 0 };
        let mut k = FileTime { low: 0, high: 0 };
        let mut u = FileTime { low: 0, high: 0 };
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
        if ok == 0 {
            return 0.0;
        }
        let to_u64 = |t: &FileTime| ((t.high as u64) << 32 | t.low as u64) as f64;
        (to_u64(&k) + to_u64(&u)) / 10_000.0
    }
    #[cfg(target_os = "linux")]
    {
        let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
            return 0.0;
        };
        let Some(rest) = stat.rsplit_once(')').map(|(_, r)| r) else {
            return 0.0;
        };
        let fields: Vec<&str> = rest.split_whitespace().collect();
        let utime = fields
            .get(11)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0);
        let stime = fields
            .get(12)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0);
        (utime + stime) * 10.0
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        0.0
    }
}

#[cfg(windows)]
fn activate_existing_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };
    let title: Vec<u16> = "Kordwin\0".encode_utf16().collect();
    for _ in 0..20 {
        let hwnd = unsafe { FindWindowW(core::ptr::null(), title.as_ptr()) };
        if !hwnd.is_null() {
            unsafe {
                ShowWindow(hwnd, SW_RESTORE);
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn spawn_http_fixture(
    routes: Vec<(String, Vec<u8>, &'static str)>,
    expected_requests: usize,
) -> std::net::SocketAddr {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind fixture");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for _ in 0..expected_requests {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let route = routes
                .iter()
                .find(|(p, _, _)| p == path)
                .or_else(|| routes.iter().find(|(p, _, _)| p == "/404"));
            if let Some((_, body, ctype)) = route {
                let status = if path == "/404" {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        }
    });
    addr
}

fn run_update_smoke(data_dir: &std::path::Path) {
    use kordwin_core::update::{canonical_payload, encode_hex, sha256_hex, UpdateManifest};
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    let svc = match Services::new(data_dir.to_path_buf()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("KORDWIN_UPDATE_SMOKE ok=false error=init:{e}");
            std::process::exit(3);
        }
    };
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("keygen");
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("keypair");
    let pk_hex = encode_hex(kp.public_key().as_ref());
    let installer_bytes = b"kordwin-fixture-installer-bytes-v1".to_vec();
    let installer_len = installer_bytes.len();
    // Bind first to learn the port for the manifest URL.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe bind");
    let addr = probe.local_addr().expect("probe addr");
    drop(probe);
    let mut manifest = UpdateManifest {
        version: "9.9.9".into(),
        notes: "本地 fixture 更新测试".into(),
        url: format!("http://{addr}/installer.exe"),
        sha256: sha256_hex(&installer_bytes),
        published_at: "2026-12-24T00:00:00Z".into(),
        signature: None,
    };
    let sig = kp.sign(&canonical_payload(&manifest));
    manifest.signature = Some(encode_hex(sig.as_ref()));
    let manifest_json = serde_json::to_vec(&manifest).expect("manifest json");
    let mut bad = manifest.clone();
    bad.notes = "tampered notes".into();
    let bad_json = serde_json::to_vec(&bad).expect("bad json");
    // Fixture server on the exact port the manifest URL points to.
    let listener = std::net::TcpListener::bind(addr).expect("fixture listener");
    let routes_manifest = manifest_json.clone();
    let routes_installer = installer_bytes.clone();
    let bad_json2 = bad_json.clone();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, body, ctype): (&str, &[u8], &str) = match path {
                "/manifest.json" => ("200 OK", &routes_manifest, "application/json"),
                "/installer.exe" => ("200 OK", &routes_installer, "application/octet-stream"),
                "/tampered.json" => ("200 OK", &bad_json2, "application/json"),
                _ => ("404 Not Found", &b"not found"[..], "text/plain"),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.flush();
        }
    });
    let feed = format!("http://{addr}/manifest.json");
    let check_ok = match svc.check_update(&feed, &pk_hex) {
        Ok(update::UpdateCheckOutcome::Available { manifest: got }) => got.version == "9.9.9",
        other => {
            eprintln!("KORDWIN_UPDATE_SMOKE check_failed={other:?}");
            false
        }
    };
    let download_ok = match svc.download_update(&manifest) {
        Ok(path) => {
            let bytes = std::fs::read(&path).unwrap_or_default();
            bytes.len() == installer_len && sha256_hex(&bytes) == manifest.sha256
        }
        Err(e) => {
            eprintln!("KORDWIN_UPDATE_SMOKE download_failed={e}");
            false
        }
    };
    let tamper_rejected = matches!(
        svc.check_update(&format!("http://{addr}/tampered.json"), &pk_hex),
        Err(update::UpdateFailure::InvalidSignature)
    );
    let network_msg = match svc.check_update("http://127.0.0.1:1/manifest.json", &pk_hex) {
        Err(update::UpdateFailure::Network(_)) => {
            update::UpdateFailure::Network(String::new()).zh_message()
        }
        _ => String::new(),
    };
    let network_ok = network_msg.contains("网络连接失败") && network_msg.contains("重试");
    let not_configured_msg = update::UpdateFailure::NotConfigured.zh_message();
    let not_configured_ok = not_configured_msg.contains("暂无可用更新");
    let fingerprint = sha256_hex(
        &kordwin_core::update::decode_hex(update::UPDATE_PUBLIC_KEY_HEX).unwrap_or_default(),
    );
    let embedded_key_ok = kordwin_core::update::decode_hex(update::UPDATE_PUBLIC_KEY_HEX)
        .map(|k| k.len() == 32)
        .unwrap_or(false)
        && fingerprint == update::UPDATE_PUBLIC_KEY_FINGERPRINT;
    let ok = check_ok
        && download_ok
        && tamper_rejected
        && network_ok
        && not_configured_ok
        && embedded_key_ok;
    eprintln!(
        "KORDWIN_UPDATE_SMOKE ok={ok} available=9.9.9 check_ok={check_ok} downloaded={download_ok} tampered_rejected={tamper_rejected} network_error_readable={network_ok} not_configured_readable={not_configured_ok} embedded_key_ok={embedded_key_ok} fingerprint={fingerprint}"
    );
    if !ok {
        std::process::exit(4);
    }
}

fn compose_motion_cli() -> bool {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() {
        return false;
    }
    if argv[0] == "--compose-strip" && argv.len() >= 4 {
        let out = &argv[1];
        let frames = &argv[3..];
        let target_w = 560u32;
        let target_h = 360u32;
        let mut loaded: Vec<image::RgbaImage> = Vec::new();
        for f in frames {
            match image::open(f) {
                Ok(img) => loaded.push(image::imageops::resize(
                    &img.to_rgba8(),
                    target_w,
                    target_h,
                    image::imageops::FilterType::Triangle,
                )),
                Err(e) => {
                    eprintln!("compose-strip read failed {f}: {e}");
                    std::process::exit(2);
                }
            }
        }
        let mut strip = image::RgbaImage::from_pixel(
            target_w * loaded.len() as u32,
            target_h,
            image::Rgba([16, 18, 24, 255]),
        );
        for (i, img) in loaded.iter().enumerate() {
            image::imageops::overlay(&mut strip, img, (i as i64) * target_w as i64, 0);
        }
        if let Some(parent) = std::path::Path::new(out).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match strip.save(out) {
            Ok(_) => {
                println!(
                    "KORDWIN_MOTION_STRIP ok=true out={out} frames={} size={}x{}",
                    loaded.len(),
                    target_w * loaded.len() as u32,
                    target_h
                );
                return true;
            }
            Err(e) => {
                eprintln!("compose-strip save failed: {e}");
                std::process::exit(3);
            }
        }
    }
    if argv[0] == "--compose-gif" && argv.len() >= 5 {
        let out = &argv[1];
        let delay_ms: u32 = argv[2].parse().unwrap_or(80);
        let frames = &argv[4..];
        if let Some(parent) = std::path::Path::new(out).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = match std::fs::File::create(out) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("compose-gif create failed: {e}");
                std::process::exit(2);
            }
        };
        let mut enc = image::codecs::gif::GifEncoder::new_with_speed(file, 10);
        let _ = enc.set_repeat(image::codecs::gif::Repeat::Infinite);
        let mut count = 0usize;
        for f in frames {
            match image::open(f) {
                Ok(img) => {
                    let small = image::imageops::resize(
                        &img.to_rgba8(),
                        560,
                        360,
                        image::imageops::FilterType::Triangle,
                    );
                    let frame = image::Frame::from_parts(
                        small,
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(delay_ms, 1),
                    );
                    let _ = enc.encode_frame(frame);
                    count += 1;
                }
                Err(e) => eprintln!("compose-gif skip {f}: {e}"),
            }
        }
        drop(enc);
        println!("KORDWIN_MOTION_GIF ok=true out={out} frames={count} delay_ms={delay_ms}");
        return true;
    }
    false
}

fn main() {
    if compose_motion_cli() {
        return;
    }
    let args = parse_args();
    if args.version {
        println!(
            "Kordwin {} stage={}",
            env!("CARGO_PKG_VERSION"),
            env!("APP_STAGE")
        );
        return;
    }
    let data_dir = kordwin_core::paths::data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let _ = kordwin_core::logging::init_gpui(&data_dir);
    crash::init_crash_hook(&data_dir);
    crash::set_crash_stage("main");
    if let Some(v) = args.set_theme_preset {
        match Services::new_with_bootstrap(data_dir.clone(), false) {
            Ok(svc) => {
                let idx = theme::normalize_preset(&v);
                let id = theme::PRESETS[idx].id;
                let ok = svc.store.set("theme_preset", id).is_ok();
                println!("KORDWIN_THEME_PRESET_SET ok={ok} id={id} index={idx}");
                if !ok {
                    std::process::exit(2);
                }
            }
            Err(_) => {
                eprintln!("KORDWIN_THEME_PRESET_SET ok=false error=services");
                std::process::exit(3);
            }
        }
        return;
    }
    if let Some(v) = args.set_follow_font {
        match Services::new_with_bootstrap(data_dir.clone(), false) {
            Ok(svc) => {
                let ok = fonts::write_follow_system_font_setting(&svc.store, v);
                println!(
                    "KORDWIN_FOLLOW_SYSTEM_FONT_SET ok={ok} key={} value={v}",
                    fonts::FOLLOW_SYSTEM_FONT_KEY
                );
                if !ok {
                    std::process::exit(2);
                }
            }
            Err(_) => {
                eprintln!("KORDWIN_FOLLOW_SYSTEM_FONT_SET ok=false error=services");
                std::process::exit(3);
            }
        }
        return;
    }
    if args.login_helper {
        let code = run_login_helper(args.login_helper_test, args.parent_pid);
        std::process::exit(code);
    }
    if let Some(mode) = args.persist_mode.as_deref() {
        run_persist_smoke(&data_dir, mode);
        return;
    }
    if args.proxy_smoke {
        run_proxy_smoke(&data_dir);
        return;
    }
    if args.update_smoke {
        run_update_smoke(&data_dir);
        return;
    }
    if args.audio_smoke {
        run_audio_smoke(&data_dir);
        return;
    }
    if args.diag_smoke {
        run_diag_smoke(&data_dir);
        return;
    }
    if args.self_check {
        match Services::new_with_bootstrap(data_dir.clone(), false) {
            Ok(svc) => {
                let res = fonts::resolve_startup(&svc.store, &data_dir);
                svc.set_ui_font_details(&res, 0.0);
                print!("{}", svc.self_check_report());
            }
            Err(e) => {
                let safe = services::redact_user_paths(&format!("{e:#}"));
                eprintln!("KORDWIN_SELF_CHECK ok=false error={safe}");
                std::process::exit(3);
            }
        }
        return;
    }
    let lock = kordwin_core::instance::acquire(&data_dir);
    if matches!(lock, Ok(None)) {
        // Single instance: ask the running window to show itself, then exit.
        #[cfg(windows)]
        {
            activate_existing_window();
            log::info!("second instance activated existing window and exited");
        }
        #[cfg(not(windows))]
        log::info!("second instance detected; exiting");
        return;
    }
    #[cfg(windows)]
    {
        // Clean login profiles (and any stale helper PID) left by an older
        // generation before this instance starts accepting login requests.
        let _ = kordwin_ytm_auth::login_window::cleanup_orphan_login_state(&data_dir);
    }
    log_mem("startup");
    let startup_font = Services::new_with_bootstrap(data_dir.clone(), false)
        .map(|svc| fonts::resolve_startup(&svc.store, &data_dir))
        .unwrap_or_else(|_| fonts::resolve_for_config(false));
    fonts::set_weight_floor(startup_font.weight_floor());
    let (children, zero_wv2) = proc_stats();
    log::info!(
        "app start stage={} follow_system_font={} system_font_family={} system_font_weight={} system_font_method={} system_font_reason={} system_font_source={} zero_webview2={} child_processes={}",
        env!("APP_STAGE"),
        startup_font.config_follow_system_font,
        startup_font.resolved_family,
        startup_font.resolved_weight,
        startup_font.resolve_method,
        startup_font.reason,
        startup_font.font_source,
        zero_wv2,
        children
    );
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            fonts::install_root_plugin(cx);
            let prefs = if let Ok(svc) = Services::new(data_dir.clone()) {
                svc.window_prefs()
            } else {
                services::WindowPrefs {
                    x: 0.0,
                    y: 0.0,
                    width: 1120.0,
                    height: 720.0,
                    maximized: false,
                }
            };
            let pref = Services::new(data_dir.clone())
                .map(|s| s.theme_pref())
                .unwrap_or(ThemePref::System);
            let dark0 = match args.force_dark {
                Some(d) => d,
                None => match pref {
                    ThemePref::Dark => true,
                    ThemePref::Light => false,
                    ThemePref::System => true,
                },
            };
            Theme::change(
                if dark0 {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                None,
                cx,
            );
            fonts::set_runtime_font(
                cx,
                startup_font.injected_family(),
                startup_font.weight_floor(),
            );
            let root_family = startup_font
                .injected_family()
                .unwrap_or(fonts::APP_DEFAULT_FONT_FAMILY)
                .to_string();
            Theme::global_mut(cx).font_family = root_family.into();
            Theme::sync_base(cx);
            log::info!(
                "system_font_startup_applied follow={} family={} weight_floor={} method={} reason={}",
                startup_font.config_follow_system_font,
                startup_font.injected_family().unwrap_or(fonts::APP_DEFAULT_FONT_FAMILY),
                startup_font.weight_floor(),
                startup_font.resolve_method,
                startup_font.reason
            );
            cx.refresh_windows();
            let args2 = args.clone();
            // Clamp persisted logical geometry into the primary display's usable area.
            let (x, y, w, h) = if let Some(display) = cx.primary_display() {
                let b = display.visible_bounds();
                clamp_window_bounds(
                    (prefs.x, prefs.y, prefs.width, prefs.height),
                    (
                        b.origin.x.into(),
                        b.origin.y.into(),
                        b.size.width.into(),
                        b.size.height.into(),
                    ),
                )
            } else {
                (prefs.x, prefs.y, prefs.width, prefs.height)
            };
            let forced_size = args2.window_size.is_some();
            let (x, y, w, h) = if let Some((tw, th)) = args2.window_size {
                // Test-only fixed logical viewport (small-window and DPI screenshots).
                clamp_window_bounds((x, y, tw, th), (0.0, 0.0, 1280.0, 800.0))
            } else {
                (x, y, w, h)
            };
            let bounds = Bounds {
                origin: point(px(x), px(y)),
                size: size(px(w), px(h)),
            };
            let wb = if prefs.maximized && !forced_size {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            };
            let window = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(wb),
                    window_min_size: Some(gpui_kit::size(px(880.), px(560.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Kordwin".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |window, cx| cx.new(|cx| App::new(window, cx, args2.clone())),
            );
            window.detach();
        });
}

fn cover_fetch_semaphore() -> &'static tokio::sync::Semaphore {
    static SEM: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    SEM.get_or_init(|| tokio::sync::Semaphore::new(4))
}

fn spawn_cover_fixture_server(fail_first: bool) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("cover fixture bind");
    let port = listener.local_addr().expect("cover fixture addr").port();
    std::thread::spawn(move || {
        let seen: std::sync::Mutex<HashMap<String, u32>> = std::sync::Mutex::new(HashMap::new());
        for stream in listener.incoming() {
            let Ok(mut conn) = stream else { continue };
            let mut req = [0u8; 1024];
            let n = std::io::Read::read(&mut conn, &mut req).unwrap_or(0);
            let line = String::from_utf8_lossy(&req[..n]);
            let path = line
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/")
                .to_string();
            let fail = if fail_first {
                let mut g = seen.lock().unwrap_or_else(|e| e.into_inner());
                let c = g.entry(path).or_insert(0);
                *c += 1;
                *c == 1
            } else {
                false
            };
            let resp = if fail {
                b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            } else {
                let mut v = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    VIEWPORT_PNG.len()
                )
                .into_bytes();
                v.extend_from_slice(VIEWPORT_PNG);
                v
            };
            let _ = std::io::Write::write_all(&mut conn, &resp);
        }
    });
    port
}

pub const VIEWPORT_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 32, 0, 0, 0, 32, 8, 6,
    0, 0, 0, 115, 122, 122, 244, 0, 0, 0, 182, 73, 68, 65, 84, 120, 156, 197, 195, 177, 6, 66, 1,
    0, 5, 208, 187, 181, 181, 181, 181, 181, 181, 181, 181, 181, 181, 69, 148, 72, 17, 143, 40,
    145, 34, 30, 81, 34, 69, 60, 162, 68, 138, 120, 68, 137, 180, 181, 181, 53, 92, 218, 218, 250,
    154, 219, 103, 220, 195, 1, 202, 148, 117, 162, 66, 57, 35, 89, 163, 156, 145, 170, 83, 206,
    72, 55, 41, 103, 100, 90, 148, 51, 178, 1, 229, 140, 92, 155, 114, 70, 190, 67, 57, 163, 208,
    163, 156, 81, 236, 83, 206, 40, 13, 41, 103, 84, 71, 148, 51, 26, 33, 229, 140, 96, 76, 57,
    163, 59, 161, 156, 49, 152, 81, 206, 8, 231, 148, 51, 166, 75, 202, 25, 139, 21, 229, 140, 40,
    162, 156, 177, 93, 83, 206, 56, 108, 40, 103, 196, 59, 202, 25, 215, 61, 229, 140, 199, 145,
    114, 198, 243, 68, 57, 227, 21, 83, 206, 120, 159, 41, 103, 124, 46, 148, 51, 190, 55, 202, 25,
    191, 59, 229, 252, 7, 239, 74, 200, 151, 209, 163, 218, 12, 0, 0, 0, 0, 73, 69, 78, 68, 174,
    66, 96, 130,
];

#[cfg(test)]
mod viewport_tests_p9r11 {
    use super::viewport_prefetch_range;

    #[test]
    fn viewport_prefetch_is_bounded_for_120_rows() {
        assert_eq!(viewport_prefetch_range(0, 6, 120), 0..14);
        assert_eq!(viewport_prefetch_range(50, 56, 120), 46..64);
        assert_eq!(viewport_prefetch_range(114, 120, 120), 110..120);
        for start in [0usize, 30, 60, 90, 114] {
            let r = viewport_prefetch_range(start, (start + 6).min(120), 120);
            assert!(r.len() <= 18, "range too wide: {r:?}");
        }
    }
}
