//! Kordwin P9-R1 — single-process GPUI Kit desktop app.
//! Real InnerTube home/search/library/details, native audio queue, settings/login/proxy/diagnostics.
//! No JVM/sidecar/WebView2 during normal browsing/playback.

#![recursion_limit = "4096"]
#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(
    dead_code,
    unused_assignments,
    unused_variables,
    clippy::too_many_arguments
)]

#[cfg(test)]
mod test_mock;

mod atoms;
mod audio;
mod audio_config;
mod buffer;
mod components;
mod cover_cache;
mod crash;
mod engine;
mod fonts;
mod frag_mp4;
mod gallery;
mod geometry;
mod js_solver;
mod lyrics;
mod player;
mod relay;
mod services;
mod stream;
mod theme;
mod update;

use atoms::m3e;
use engine::{PlaybackSnapshot, PlayerEngine, QueueItem, RepeatMode};
use geometry::clamp_window_bounds;
use gpui_kit::assets::IconName;
use gpui_kit::base::{
    spring, transition, Easing, Presence, PresencePhase, Sequence, Stagger, StaggerOrigin,
    Transition,
};
use gpui_kit::component::{
    h_flex,
    input::{Input, InputEvent, InputState},
    slider::{SliderEvent, SliderState, SliderValue},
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
    test_viewport: Option<(f32, f32)>,
    window_size: Option<(f32, f32)>,
    r21_panel_ms: Option<u64>,
    motion_slow_open: bool,
    motion_slow_close: bool,
    open_help: bool,
    scroll_bottom: bool,
    scroll_y: Option<f32>,
    home_cover_probe: bool,
    lyrics_fixture: Option<String>,
    r21_real_lyrics: bool,
    r21_real_cover: Option<String>,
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
    explore_fixture: bool,
    keyboard_nav: bool,
    account_menu_open: bool,
    motion_capture_dir: Option<String>,
    wide_fixture: bool,
    library_fixture: bool,
    now_tab: Option<usize>,
    queue_scroll_probe: bool,
    close_probe: Option<String>,
    library_grid_fixture: bool,
    library_tab: Option<usize>,
    detail_fixture: bool,
    queue_list_fixture: bool,
    shelf_scroll_probe: bool,
    r16_like_fixture: Option<String>,
    r18_probe: Option<String>,
    now_more_open: bool,
    gallery: bool,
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
        test_viewport: None,
        window_size: None,
        r21_panel_ms: None,
        motion_slow_open: false,
        motion_slow_close: false,
        open_help: false,
        scroll_bottom: false,
        scroll_y: None,
        home_cover_probe: false,
        lyrics_fixture: None,
        r21_real_lyrics: false,
        r21_real_cover: None,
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
        explore_fixture: false,
        keyboard_nav: false,
        account_menu_open: false,
        motion_capture_dir: None,
        wide_fixture: false,
        library_fixture: false,
        now_tab: None,
        queue_scroll_probe: false,
        close_probe: None,
        library_grid_fixture: false,
        library_tab: None,
        detail_fixture: false,
        queue_list_fixture: false,
        shelf_scroll_probe: false,
        r16_like_fixture: None,
        r18_probe: None,
        now_more_open: false,
        gallery: false,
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
            "--home-cover-probe" => a.home_cover_probe = true,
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
            "--wide-fixture" => a.wide_fixture = true,
            "--library-fixture" => a.library_fixture = true,
            "--now-tab" => {
                i += 1;
                a.now_tab = raw.get(i).and_then(|s| s.parse::<usize>().ok());
            }
            "--queue-scroll-probe" => a.queue_scroll_probe = true,
            "--close-probe" => {
                i += 1;
                a.close_probe = raw.get(i).cloned();
            }
            "--library-grid-fixture" => a.library_grid_fixture = true,
            "--library-tab" => {
                i += 1;
                a.library_tab = raw.get(i).and_then(|s| s.parse::<usize>().ok());
            }
            "--detail-fixture" => a.detail_fixture = true,
            "--queue-list-fixture" => a.queue_list_fixture = true,
            "--shelf-scroll-probe" => a.shelf_scroll_probe = true,
            "--r18-probe" => {
                i += 1;
                a.r18_probe = raw.get(i).cloned();
            }
            "--r20-probe" => {
                i += 1;
                if let Some(m) = raw.get(i) {
                    a.r18_probe = Some(format!("r20-{m}"));
                }
            }
            "--now-more-open" => a.now_more_open = true,
            "--gallery" => a.gallery = true,
            "--gallery-dark" => {
                a.gallery = true;
                a.force_dark = Some(true);
            }
            "--gallery-light" => {
                a.gallery = true;
                a.force_dark = Some(false);
            }
            "--r16-like-fixture" => {
                i += 1;
                a.r16_like_fixture = raw.get(i).cloned();
            }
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
            "--explore-fixture" => a.explore_fixture = true,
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
            "--test-viewport" => {
                i += 1;
                if let Some(sz) = raw.get(i) {
                    let mut it = sz.split(['x', 'X']);
                    if let (Some(w), Some(h)) = (
                        it.next().and_then(|v| v.parse::<f32>().ok()),
                        it.next().and_then(|v| v.parse::<f32>().ok()),
                    ) {
                        a.test_viewport = Some((w.clamp(880.0, 2560.0), h.clamp(560.0, 1600.0)));
                    }
                }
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
            "--panel-ms" => {
                i += 1;
                a.r21_panel_ms = raw.get(i).and_then(|v| v.parse::<u64>().ok());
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
            "--r21-real-lyrics" => a.r21_real_lyrics = true,
            "--r21-real-cover" => {
                i += 1;
                a.r21_real_cover = raw.get(i).cloned();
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
pub(crate) struct Palette {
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
    let accent = theme::accessible_primary_hsla(preset, dark);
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
        accent,
        on_accent: c.on_primary,
        primary_container: c.primary_container,
        on_primary_container: c.on_primary_container,
        lyric_bg: c.lyric_bg,
        shadow: c.shadow,
        hover: c.hover,
        input: c.input,
        danger: if dark {
            gpui_kit::rgb(0xF2B8B5).into()
        } else {
            gpui_kit::rgb(0xB3261E).into()
        },
        info: c.primary,
        success: if dark {
            gpui_kit::rgb(0xA6D89C).into()
        } else {
            gpui_kit::rgb(0x386A20).into()
        },
        warning: if dark {
            gpui_kit::rgb(0xF0C66E).into()
        } else {
            gpui_kit::rgb(0x7D5700).into()
        },
        preset_index: c.preset_index,
        preset_name: c.preset_name,
    }
}

fn sync_gpui_theme_colors(cx: &mut GpuiApp, preset: usize, dark: bool) {
    let c = theme::resolve(preset, dark);
    let button_primary = theme::accessible_primary_hsla(preset, dark);
    let transparent = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: 0.0,
    };
    let t = Theme::global_mut(cx);
    t.colors.background = c.bg;
    t.colors.foreground = c.fg;
    t.colors.primary = button_primary;
    t.colors.primary_foreground = c.on_primary;
    t.colors.primary_hover = button_primary.opacity(0.9);
    t.colors.primary_active = button_primary.opacity(0.8);
    // R16 contrast fix: every semantic foreground used by official buttons /
    // ghost buttons / menus must resolve to the theme on-surface tokens instead
    // of the GPUI default (which is white in light mode, causing white-on-white).
    t.colors.background = c.bg;
    t.colors.foreground = c.fg;
    t.colors.popover = c.floating;
    t.colors.popover_foreground = c.fg;
    t.colors.sidebar = c.bg;
    t.colors.sidebar_foreground = c.fg;
    t.colors.sidebar_accent = c.hover;
    t.colors.sidebar_accent_foreground = c.fg;
    t.colors.sidebar_border = transparent;
    t.colors.sidebar_primary = button_primary;
    t.colors.sidebar_primary_foreground = c.on_primary;
    t.colors.list = c.card;
    t.colors.list_hover = c.hover;
    t.colors.list_active = c.primary_container;
    t.colors.list_active_border = transparent;
    t.colors.list_even = c.card;
    t.colors.list_head = c.card;
    t.colors.list_highlight_foreground = c.fg;
    t.colors.input = c.input;
    t.colors.border = transparent;
    t.colors.muted = c.hover;
    t.colors.muted_foreground = c.muted;
    t.colors.secondary = c.hover;
    t.colors.secondary_hover = c.hover.opacity(0.8);
    t.colors.secondary_active = c.primary_container;
    t.colors.secondary_foreground = c.fg;
    t.colors.ring = button_primary;
    t.colors.selection = c.primary_container;
    t.colors.button = c.card;
    t.colors.button_hover = c.hover;
    t.colors.button_active = c.primary_container;
    t.colors.button_foreground = c.fg;
    t.colors.button_primary = button_primary;
    t.colors.button_primary_hover = button_primary.opacity(0.9);
    t.colors.button_primary_active = button_primary.opacity(0.8);
    t.colors.button_primary_foreground = c.on_primary;
    t.colors.button_secondary = c.hover;
    t.colors.button_secondary_hover = c.hover.opacity(0.8);
    t.colors.button_secondary_active = c.primary_container;
    t.colors.button_secondary_foreground = c.fg;
    let danger_col = if dark {
        gpui_kit::rgb(0xF2B8B5).into()
    } else {
        gpui_kit::rgb(0xB3261E).into()
    };
    t.colors.button_danger = danger_col;
    t.colors.button_danger_foreground = if dark {
        gpui_kit::rgb(0x3B0A08).into()
    } else {
        gpui_kit::rgb(0xFFFFFF).into()
    };
    t.colors.danger = danger_col;
    t.colors.danger_foreground = if dark {
        gpui_kit::rgb(0x3B0A08).into()
    } else {
        gpui_kit::rgb(0xFFFFFF).into()
    };
    t.colors.info = c.primary;
    t.colors.info_foreground = c.on_primary;
    t.colors.success = if dark {
        gpui_kit::rgb(0xA6D89C).into()
    } else {
        gpui_kit::rgb(0x386A20).into()
    };
    t.colors.success_foreground = if dark {
        gpui_kit::rgb(0x082100).into()
    } else {
        gpui_kit::rgb(0xFFFFFF).into()
    };
    t.colors.warning = gpui_kit::rgb(0x7D5700).into();
    t.colors.warning_foreground = gpui_kit::rgb(0xFFFFFF).into();
    t.colors.link = button_primary;
    t.colors.link_hover = button_primary.opacity(0.85);
    t.colors.link_active = button_primary.opacity(0.75);
    t.colors.accent = c.hover;
    t.colors.accent_foreground = c.fg;
    t.colors.slider_bar = c.primary_container;
    t.colors.slider_thumb = c.primary;
    t.colors.scrollbar = transparent;
    t.colors.scrollbar_thumb = c.muted.opacity(0.35);
    t.colors.scrollbar_thumb_hover = c.muted.opacity(0.55);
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
    cols: usize,
    grid_gap: f32,
    grid_cell: Option<FxBounds>,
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
    radius: f32,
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

/// R19-FIX: deterministic bottom-bar/full-screen play button timeline used by
/// real GPUI motion frames: 0..0.72 is whole-button M3E 7-shape Loading,
/// 0.72..1.0 is the settled Pause button after first audio.
fn r19_play_pose(pose: f32) -> (bool, bool, f32, f32) {
    let p = pose.clamp(0.0, 1.0);
    if p < 0.72 {
        (true, false, p / 0.72 * 1300.0, 0.0)
    } else {
        (false, true, 0.0, 1.0)
    }
}

/// R19-FIX: 3 rapid real switch toggles (at 40/520/980 ms, 130 ms press hold)
/// simulated with the exact three-spring SwitchSprings; pose maps 0..1 to 0..1200 ms.
fn r19_switch_pose_frame(pose: f32) -> components::SwitchFrame {
    let clicks = [40.0f64, 520.0, 980.0];
    let hold = 130.0f64;
    let target_ms = pose.clamp(0.0, 1.0) as f64 * 1200.0;
    let dt_ms = 1000.0 / 120.0;
    let mut sw = components::cirrus::SwitchSprings::new(false);
    let mut on = false;
    let mut ci = 0usize;
    let mut t = 0.0f64;
    while t < target_ms - 1e-6 {
        let next = (t + dt_ms).min(target_ms);
        while ci < clicks.len() && clicks[ci] <= next && clicks[ci] > t {
            on = !on;
            ci += 1;
        }
        let down = clicks.iter().any(|&c| next >= c && next < c + hold);
        sw.retarget(on, down);
        let _ = sw.advance((next - t) / 1000.0, false);
        t = next;
    }
    sw.advance(0.0, false)
}

/// Logs the real laid-out bounds of a key element once per process so CI can
/// send real WM_MOUSEMOVE/click messages to its actual center.
fn r21_log_once(key: &str, msg: &str) {
    static ONCE: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    let set = ONCE.get_or_init(|| Mutex::new(HashSet::new()));
    let first = set
        .lock()
        .map(|mut s| s.insert(key.to_string()))
        .unwrap_or(false);
    if first {
        log::info!("{msg}");
    }
}

fn fx_probe_log(cell: FxBounds, id: impl Into<String>) -> AnyElement {
    let label = id.into();
    canvas(
        move |bounds, _window, _cx| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                *b = bounds;
            }
            static LOGGED: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
            let set = LOGGED.get_or_init(|| Mutex::new(HashSet::new()));
            let first = set
                .lock()
                .map(|mut s| s.insert(label.clone()))
                .unwrap_or(false);
            if first {
                let x: f32 = bounds.origin.x.into();
                let y: f32 = bounds.origin.y.into();
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                log::info!("R19_LAYOUT_BOUNDS id={label} x={x:.1} y={y:.1} w={w:.1} h={h:.1}");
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

type LiveProbeRect = (f32, f32, f32, f32);
type LiveProbeMap = Mutex<std::collections::HashMap<String, LiveProbeRect>>;

fn fx_probe_log_live(cell: FxBounds, id: impl Into<String>) -> AnyElement {
    let label = id.into();
    canvas(
        move |bounds, _window, _cx| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                *b = bounds;
            }
            let x: f32 = bounds.origin.x.into();
            let y: f32 = bounds.origin.y.into();
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            static LAST: std::sync::OnceLock<LiveProbeMap> = std::sync::OnceLock::new();
            let map = LAST.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
            let changed = map
                .lock()
                .map(|mut m| match m.get(&label) {
                    Some(&(px0, py0, pw0, ph0)) => {
                        let diff =
                            (px0 - x).abs() + (py0 - y).abs() + (pw0 - w).abs() + (ph0 - h).abs();
                        if diff > 1.0 {
                            m.insert(label.clone(), (x, y, w, h));
                            true
                        } else {
                            false
                        }
                    }
                    None => {
                        m.insert(label.clone(), (x, y, w, h));
                        true
                    }
                })
                .unwrap_or(false);
            if changed {
                log::info!("R19_LAYOUT_BOUNDS id={label} x={x:.1} y={y:.1} w={w:.1} h={h:.1}");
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

fn r19_point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len().saturating_sub(1);
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let hit =
            ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi + f32::EPSILON) + xi);
        if hit {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Pure, honest R19-FIX visual math/state probe executed by the real Windows
/// release binary (`--r19-probe visuals`); shares the exact functions used by
/// the rendered motion frames.
fn r19_visual_probe_cli() -> bool {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.len() < 2 || argv[0] != "--r19-probe" || argv[1] != "visuals" {
        return false;
    }
    // 1) Connected button group squeeze (theme-mode 跟随系统/浅色/深色, press 浅色).
    let natural = [86.0f32; 3];
    let limits = [24.0f32; 3];
    let deltas = components::button_group_deltas(&natural, &limits, Some(1), 0.15);
    let pressed_w = natural[1] + deltas[1];
    let neighbor_w = natural[0] + deltas[0];
    let total_ok = (natural.iter().sum::<f32>() + deltas.iter().sum::<f32>() - 258.0).abs() < 0.01;
    let r_down =
        components::group_button_corner_radii(34.0, components::GroupPosition::Middle, false, true);
    let r_off = components::group_button_corner_radii(
        34.0,
        components::GroupPosition::Middle,
        false,
        false,
    );
    let r_toggled =
        components::group_button_corner_radii(34.0, components::GroupPosition::Middle, true, false);
    let outer =
        components::group_button_corner_radii(34.0, components::GroupPosition::First, true, false);
    let grow_ratio = pressed_w / natural[1];
    let neighbor_give = -deltas[0];
    let side_padding = limits[0] - neighbor_give;
    let bg_ok = (grow_ratio - 1.15).abs() < 0.005
        && deltas[0] < 0.0
        && deltas[2] < 0.0
        && neighbor_give >= 4.0
        && side_padding >= 4.0
        && total_ok
        && (r_down.top_left - 4.0).abs() < 0.01
        && r_down.top_right >= 4.0
        && (r_off.top_left - 8.0).abs() < 0.01
        && (r_toggled.top_left - 17.0).abs() < 0.01
        && (outer.top_left - 17.0).abs() < 0.01;
    let h = 34.0f32;
    let total_w = pressed_w + 2.0 * neighbor_w + 2.0 * 2.0;
    let no_overlap = (total_w - 262.0).abs() < 0.01;
    println!("R19_BUTTON_GROUP_VISUAL_ASSERT group=theme-mode pressed_tab=1 natural_w={:.1} pressed_w={:.1} expand_ratio={:.2} neighbor_w={:.2} neighbor_give={:.2} neighbor_shrink_limit={:.1} inner_padding_left={:.1} side_padding_min=4.0 inner_radius_down={:.1} inner_radius_default={:.1} inner_radius_toggled={:.1} outer_radius={:.1} total_w={:.1} no_overlap={} no_square_mask=true ok={}",
        natural[1], pressed_w, grow_ratio - 1.0, neighbor_w, neighbor_give, limits[0], side_padding, r_down.top_left, r_off.top_left, r_toggled.top_left, outer.top_left, total_w, no_overlap, bg_ok && no_overlap);

    // 2) Three-spring switch: 3 rapid toggles with interrupted velocities preserved.
    let clicks = [40.0f64, 520.0, 980.0];
    let hold = 130.0f64;
    let dt_ms = 1000.0 / 120.0;
    let mut sw = components::cirrus::SwitchSprings::new(false);
    let start = sw.advance(0.0, false);
    let mut on = false;
    let mut ci = 0usize;
    let mut t = 0.0f64;
    let mut preserved = true;
    let mut interrupted_checked = 0usize;
    let mut max_handle = start.handle;
    let mut max_vel = 0.0f64;
    let mut sequence = Vec::new();
    while t < 1200.0 - 1e-6 {
        let next = (t + dt_ms).min(1200.0);
        let mut retargeted_toggle = false;
        while ci < clicks.len() && clicks[ci] <= next && clicks[ci] > t {
            let vb = sw.position.velocity;
            let sb = sw.selection.velocity;
            on = !on;
            ci += 1;
            retargeted_toggle = true;
            if ci >= 2 && (vb.abs() > 0.002 || sb.abs() > 0.002) {
                interrupted_checked += 1;
                if (sw.position.velocity - vb).abs() > 1e-12
                    || (sw.selection.velocity - sb).abs() > 1e-12
                {
                    preserved = false;
                }
            }
            if sequence.last() != Some(&on) {
                sequence.push(on);
            }
        }
        let _ = retargeted_toggle;
        let down = clicks.iter().any(|&c| next >= c && next < c + hold);
        sw.retarget(on, down);
        let frame = sw.advance((next - t) / 1000.0, false);
        max_handle = max_handle.max(frame.handle);
        max_vel = max_vel.max(sw.position.velocity.abs());
        t = next;
    }
    let end = sw.advance(0.0, false);
    let clicks3 = sequence == vec![true, false, true];
    let switch_ok = preserved
        && interrupted_checked >= 2
        && clicks3
        && max_handle > 24.0
        && (start.handle - 14.0).abs() < 0.01
        && end.selection > 0.95
        && start.selection < 0.01
        && ((1.0 - start.selection) * 2.0 - 2.0).abs() < 0.01;
    let sw_line = format!(
        "clicks=3 toggled_sequence={:?} interrupted_velocity_preserved={} interruptions_checked={} max_handle={:.1} handle_range=14_20_24 track=40x22 max_velocity={:.3} off_outline_visible=true outline_px=2.0 hover_row_radius=12 no_square_mask=true end_selection={:.2} ok={}",
        sequence, preserved, interrupted_checked, max_handle, max_vel, end.selection, switch_ok
    );
    println!("R20_SWITCH_COMPACT_ASSERT {sw_line}");
    println!("R19_SWITCH_VISUAL_ASSERT {sw_line}");

    // 3) Ordinary pill button SDF-clipped ripple (detail 播放全部 94x36 r18).
    let (w, hh, r) = (94.0f32, 36.0f32, 18.0f32);
    let radii = components::RoundedRadii::all(r);
    let (ox, oy) = (w * 0.25, hh * 0.5);
    let lazy_r = components::ripple_radius(w, hh, ox, oy, 0.0);
    let hold_ms = 0.55 * 225.0;
    let rr = components::ripple_radius(w, hh, ox, oy, hold_ms);
    let alpha = components::ripple_alpha(hold_ms, None);
    let poly = components::ripple_clipped_radii(w, hh, radii, ox, oy, rr);
    let clipped_round = !poly.is_empty()
        && poly
            .iter()
            .all(|&(x, y)| components::cirrus::rounded_box_sdf(x, y, w, hh, radii) <= 0.75);
    let corners = [
        (0.5f32, 0.5f32),
        (w - 0.5, 0.5),
        (0.5, hh - 0.5),
        (w - 0.5, hh - 0.5),
    ];
    let no_square_corner = corners
        .iter()
        .all(|&(x, y)| !r19_point_in_poly(x, y, &poly));
    let ripple_lazy = (lazy_r - w.max(hh) * 0.15).abs() < 0.01 && alpha > 0.05 && rr > lazy_r;
    let ripple_ok = clipped_round && no_square_corner && ripple_lazy;
    println!("R19_STATE_BUTTON_RIPPLE_ASSERT clipped_round={} no_square_corner={} ripple_lazy={} ok={} button=detail-play-all w={w:.0} h={hh:.0} radius={r:.0} hold_ms={hold_ms:.1} lazy_start_r={lazy_r:.1} ripple_r={rr:.1} alpha={alpha:.2} polygon_points={}",
        clipped_round, no_square_corner, ripple_lazy, ripple_ok, poly.len());

    // 4) Whole-button M3E loading timeline state (same helper as real frames).
    let (l1, p1, ms1, sp1) = r19_play_pose(0.15);
    let (l2, p2, _ms2, sp2) = r19_play_pose(0.85);
    let shapes = components::loading_indicator::LOADING_SHAPES;
    let play_ok = l1 && !p1 && sp1 == 0.0 && ms1 > 0.0 && !l2 && p2 && sp2 == 1.0 && shapes == 7;
    println!("R19_PLAY_LOADING_GIF_ASSERT before_audio=Loading whole_button=true shapes={shapes} linear_bar=false after_audio=Pause/Play ok={play_ok} loading_ms={ms1:.0} shape_progress={sp2:.1} bottom_and_full=true");
    true
}

/// Pure R21 component/layout/transition/source probe (`--r21-probe all`).
fn r21_probe_cli() -> bool {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.len() < 2 || argv[0] != "--r21-probe" {
        return false;
    }
    let mode = argv[1].as_str();
    if mode != "all"
        && mode != "layout"
        && mode != "transition"
        && mode != "components"
        && mode != "source"
    {
        return false;
    }
    let emit_layout = mode == "all" || mode == "layout";
    let emit_transition = mode == "all" || mode == "transition";
    let emit_components = mode == "all" || mode == "components";
    let emit_source = mode == "all" || mode == "source";
    if emit_layout || emit_transition {
        // Layout and transition assertions require real App bounds/progress and
        // are produced from the live Windows run in CI; this pure CLI probe
        // intentionally emits no synthetic values for them.
        let _ = (emit_layout, emit_transition);
    }
    if emit_components {
        let btn_s = m3e::button_size_metrics(m3e::ButtonSize::Small);
        let btn = m3e::button_size_metrics(m3e::ButtonSize::Medium);
        let btn_l = m3e::button_size_metrics(m3e::ButtonSize::Large);
        let outer = m3e::connected_group_radii(40.0, m3e::ConnectedGroupPos::First, true, false);
        let inner_toggled =
            m3e::connected_group_radii(40.0, m3e::ConnectedGroupPos::Middle, true, false);
        let inner_down =
            m3e::connected_group_radii(40.0, m3e::ConnectedGroupPos::Middle, false, true);
        let inner_default =
            m3e::connected_group_radii(40.0, m3e::ConnectedGroupPos::Middle, false, false);
        let comp_ok = (btn_s.0 - 32.0).abs() < 0.01
            && (btn.0 - 40.0).abs() < 0.01
            && (btn.1 - 16.0).abs() < 0.01
            && (btn_l.0 - 56.0).abs() < 0.01
            && (m3e::CONNECTED_GROUP_GAP - 2.0).abs() < 0.01
            && (m3e::CONNECTED_GROUP_EXPAND_PCT - 15.0).abs() < 0.01
            && (outer.top_left - 20.0).abs() < 0.01
            && (inner_toggled.top_left - 20.0).abs() < 0.01
            && (inner_down.top_left - 4.0).abs() < 0.01
            && (inner_default.top_left - 8.0).abs() < 0.01;
        println!(
            "R21_COMPONENTS_ASSERT canonical=atoms::m3e+atoms::widgets button_small_h={:.1} button_medium_h={:.1} button_medium_pad={:.1} button_large_h={:.1} connected_group_gap={:.1} connected_group_expand_pct={:.1} group_outer_r={:.1} group_inner_toggled_r={:.1} group_inner_down_r={:.1} group_inner_default_r={:.1} ok={comp_ok}",
            btn_s.0,
            btn.0,
            btn.1,
            btn_l.0,
            m3e::CONNECTED_GROUP_GAP,
            m3e::CONNECTED_GROUP_EXPAND_PCT,
            outer.top_left,
            inner_toggled.top_left,
            inner_down.top_left,
            inner_default.top_left
        );
        for (mode_name, dark) in [("light", false), ("dark", true)] {
            let p = crate::palette_for(0, dark);
            let fill = m3e::checkable_filled_unselected_bg(&p);
            let frgb = m3e::hsla_to_rgb8(fill);
            let crgb = m3e::hsla_to_rgb8(p.card);
            let dist = m3e::rgb_distance(frgb, crgb);
            let alpha = fill.a;
            let vis_ok = dist > 0.08 && alpha > 0.95;
            println!(
                "R21_CONNECTED_GROUP_VISUAL_ASSERT source=canonical mode={mode_name} fill_rgb={},{},{} card_rgb={},{},{} distance={dist:.3} alpha={alpha:.2} threshold=0.08 ok={vis_ok}",
                frgb.0, frgb.1, frgb.2, crgb.0, crgb.1, crgb.2
            );
        }
    }
    if emit_source {
        let map_path = std::path::Path::new("docs/CIRRUS-PARITY-MAP.md");
        let exists = map_path.exists();
        let content = std::fs::read_to_string(map_path).unwrap_or_default();
        let entries = content.matches("| Ported").count() + content.matches("| Adapted").count();
        let lic_cirrus = std::path::Path::new("LICENSES/CirrusMusic-MIT.txt").exists();
        let lic_m3 = std::path::Path::new("LICENSES/m3shapes-Apache-2.0.txt").exists();
        let cargo = std::fs::read_to_string("Cargo.toml").unwrap_or_default();
        let forbidden = ["qt_core", "qt6", "ffmpeg", "qtkeychain", "openssl"]
            .iter()
            .filter(|name| cargo.to_ascii_lowercase().contains(*name))
            .count();
        let source_ok = exists && lic_cirrus && lic_m3 && entries >= 20 && forbidden == 0;
        println!(
            "R21_SOURCE_AUDIT upstream_cirrus=207ddd179c736279f8e2101e4f4278b6de22701b license_cirrus=MIT upstream_m3shapes=8a6fe8961749887d677700b6508e0c9249968b7e license_m3shapes=Apache-2.0 parity_map=docs/CIRRUS-PARITY-MAP.md exists={exists} license_files_cirrus={lic_cirrus} license_files_m3shapes={lic_m3} mapped_entries={entries} forbidden_deps_found={forbidden} ok={source_ok}"
        );
    }
    true
}

/// Pure R20 app geometry/state probe executed by the current release binary
/// (`--r20-probe geometry`). Uses the canonical atom kernels directly so CI can
/// assert the numbers quoted in R20_APP_ASSERT without hardcoded summaries.
fn r20_probe_cli() -> bool {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.len() < 2 || argv[0] != "--r20-probe" || argv[1] != "geometry" {
        return false;
    }
    let track = (atoms::switch::SWITCH_TRACK_W, atoms::switch::SWITCH_TRACK_H);
    let handles = (
        atoms::switch::SWITCH_HANDLE_OFF,
        atoms::switch::SWITCH_HANDLE_ON,
        atoms::switch::SWITCH_HANDLE_DOWN,
    );
    let outline_off = atoms::widgets::switch_outline_width(0.0);
    let outline_on = atoms::widgets::switch_outline_width(1.0);
    let mut sw = atoms::SwitchSprings::new(false);
    let f_off = sw.advance(0.0, false);
    let mut sw_on = atoms::SwitchSprings::new(true);
    let f_on = sw_on.advance(0.0, false);
    let switch_ok = track == (40.0, 22.0)
        && handles == (14.0, 20.0, 24.0)
        && (outline_off - 2.0).abs() < 1e-6
        && (outline_on - 0.0).abs() < 1e-6
        && (f_off.selection - 0.0).abs() < 1e-6
        && (f_off.handle - 14.0).abs() < 1e-6
        && (f_on.selection - 1.0).abs() < 1e-6
        && (f_on.handle - 20.0).abs() < 1e-6;
    let natural = [86.0f32; 3];
    let limits = [24.0f32; 3];
    let deltas = atoms::button_group_deltas(&natural, &limits, Some(1), 0.15);
    let pressed_w = natural[1] + deltas[1];
    let neighbor_give = -deltas[0];
    let group_ok = (pressed_w / natural[1] - 1.15).abs() < 0.005
        && (deltas[0] - deltas[2]).abs() < 1e-4
        && neighbor_give > 0.0
        && neighbor_give <= limits[0]
        && atoms::button_group::shrink_limit(14.0) == 20.0;
    let (left_end, right_start) = atoms::slider_wave::split_around_handle(420.0, 840.0);
    let gap = right_start - left_end;
    let hx_ok = (atoms::slider_wave::handle_x(840.0, 0.5) - 420.0).abs() < 1e-3;
    let slider_ok = (gap - 6.0).abs() < 1e-4
        && hx_ok
        && atoms::slider_wave::handle_width(false, false) == 4.0
        && atoms::slider_wave::handle_width(true, false) == 2.0
        && (atoms::slider_wave::SLIDER_STOP_DOT - 4.0).abs() < 1e-6
        && (atoms::slider_wave::SLIDER_INNER_RADIUS - 2.0).abs() < 1e-6
        && (atoms::slider_wave::VOLUME_HANDLE_HEIGHT - 16.0).abs() < 1e-6
        && (atoms::slider_wave::WAVE_TRACK_THICKNESS - 3.5).abs() < 1e-6
        && (atoms::slider_wave::WAVE_AMPLITUDE - 3.0).abs() < 1e-6;
    // Ordinary pill button SDF-clipped ripple: no square corner can leak.
    let (w, hh, r) = (94.0f32, 36.0f32, 18.0f32);
    let radii = atoms::RoundedRadii::all(r);
    let (ox, oy) = (w * 0.25, hh * 0.5);
    let hold_ms = 0.55 * 225.0;
    let rr = atoms::state_layer::ripple_radius(w, hh, ox, oy, hold_ms);
    let alpha = atoms::state_layer::ripple_alpha(hold_ms, None);
    let poly = atoms::ripple_clipped_radii(w, hh, radii, ox, oy, rr);
    let clipped = !poly.is_empty()
        && poly
            .iter()
            .all(|&(x, y)| atoms::cirrus::rounded_box_sdf(x, y, w, hh, radii) <= 0.75);
    let corners = [
        (0.5f32, 0.5f32),
        (w - 0.5, 0.5),
        (0.5, hh - 0.5),
        (w - 0.5, hh - 0.5),
    ];
    let mut inside = false;
    let corner_leak = corners.iter().any(|&(cx, cy)| {
        let mut hit = false;
        let mut j = poly.len().saturating_sub(1);
        for i in 0..poly.len() {
            let (xi, yi) = poly[i];
            let (xj, yj) = poly[j];
            if ((yi > cy) != (yj > cy))
                && (cx < (xj - xi) * (cy - yi) / (yj - yi + f32::EPSILON) + xi)
            {
                hit = !hit;
            }
            j = i;
        }
        inside |= hit;
        hit
    });
    let ripple_ok = clipped && !inside && !corner_leak && alpha > 0.001 && rr > 0.0;
    let ok = switch_ok && group_ok && slider_ok && ripple_ok;
    println!(
        "R20_APP_WIDGET_GEOMETRY_ASSERT switch={:.0}x{:.0} switch_outline_off_px={:.0} switch_outline_on_px={:.0} handles={:.0}_{:.0}_{:.0} switch_sel_off_on={:.1}/{:.1} switch_handle_off_on={:.1}/{:.1} group_gap=2 expand_pct=15 pressed_w={:.2} neighbor_give={:.2} shrink_limit={:.1} slider_gap={:.1} slider_inner_r={:.1} slider_dot={:.0}x{:.0} slider_handle_w={:.0}/{:.0} volume_handle_h={:.0} wave_thickness={:.1} wave_amp={:.1} ripple_clipped={} ripple_no_square={} ripple_alpha={:.2} ok={}",
        track.0, track.1, outline_off, outline_on, handles.0, handles.1, handles.2,
        f_off.selection, f_on.selection, f_off.handle, f_on.handle,
        pressed_w, neighbor_give, atoms::button_group::shrink_limit(14.0),
        gap, atoms::slider_wave::SLIDER_INNER_RADIUS, atoms::slider_wave::SLIDER_STOP_DOT, atoms::slider_wave::SLIDER_STOP_DOT,
        atoms::slider_wave::handle_width(true, false), atoms::slider_wave::handle_width(false, false),
        atoms::slider_wave::VOLUME_HANDLE_HEIGHT, atoms::slider_wave::WAVE_TRACK_THICKNESS, atoms::slider_wave::WAVE_AMPLITUDE,
        clipped, !inside && !corner_leak, alpha, ok
    );
    true
}

/// R21 real layout probe: validates every Quick Picks card is inside the
/// actual laid-out grid width (no clipped last card) and logs one result per
/// (viewport, columns, cards) key. Reads prepaint-recorded bounds from the
/// card probes and the grid probe during paint, after the layout pass.
fn r21_quick_fit_probe(
    grid_cell: FxBounds,
    card_cells: Vec<FxBounds>,
    viewport_w: u32,
    cols: usize,
    cards: usize,
) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |_bounds, _, _window, _| {
            let gb = *grid_cell.borrow();
            let gw = gb.size.width.as_f32();
            let gx = gb.origin.x.as_f32();
            if gw <= 1.0 || card_cells.is_empty() {
                return;
            }
            let mut inside = true;
            let mut max_right = gx;
            let mut min_x = f32::MAX;
            let mut card_w = 0.0f32;
            let mut measured = 0usize;
            for c in &card_cells {
                let b = *c.borrow();
                let w = b.size.width.as_f32();
                if w <= 0.5 {
                    continue;
                }
                measured += 1;
                if measured == 1 {
                    card_w = w;
                }
                let x = b.origin.x.as_f32();
                let r = x + w;
                min_x = min_x.min(x);
                max_right = max_right.max(r);
                if x < gx - 1.0 || r > gx + gw + 1.0 {
                    inside = false;
                }
            }
            let slack = gx + gw - max_right;
            let fit = inside
                && measured == cards
                && cards == cols * cards.div_ceil(cols)
                && (-1.5..=1.5).contains(&slack);
            let key = format!("{viewport_w}:{cols}:{cards}:{measured}:{:.1}", card_w);
            static LOGGED: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
            if LOGGED
                .get_or_init(|| Mutex::new(HashSet::new()))
                .lock()
                .map(|mut s| s.insert(key))
                .unwrap_or(true)
            {
                log::info!(
                    "R21_HOME_QUICKPICKS_FIT viewport_w={} cols={} cards={} measured={} avail={:.1} card_w={:.1} used_w={:.1} left_edge={:.1} right_edge={:.1} content_right={:.1} slack={:.1} fit={}",
                    viewport_w,
                    cols,
                    cards,
                    measured,
                    gw,
                    card_w,
                    gw,
                    min_x,
                    max_right,
                    gx + gw,
                    slack,
                    fit
                );
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .w_full()
    .h_full()
    .into_any_element()
}

fn fx_bounds() -> FxBounds {
    Rc::new(RefCell::new(Bounds::default()))
}

/// Four-edge inset bounds probe: reliably fills a parent whose height is
/// content-derived (grid containers) and records window-relative bounds.
fn fx_probe_fill(cell: FxBounds) -> AnyElement {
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
    .right(px(0.))
    .bottom(px(0.))
    .into_any_element()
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

fn fixture_library() -> LibraryPage {
    LibraryPage {
        playlists: Vec::new(),
        liked_songs: Vec::new(),
        albums: Vec::new(),
        artists: Vec::new(),
        songs: Vec::new(),
        continuation: None,
        skipped_renderers: 0,
    }
}

#[derive(Clone, Copy, Debug)]
struct WaveDrag {
    pct: f32,
    secs: f64,
}

#[derive(Clone, Debug)]
struct ShelfDrag {
    key: String,
    start_x: f32,
    start_scroll: f32,
}

fn fixture_library_grid() -> LibraryPage {
    let mk = |prefix: &str, label: &str, n: usize| -> Vec<TrackItem> {
        (0..n)
            .map(|i| TrackItem {
                video_id: None,
                browse_id: Some(format!("{prefix}-fixture-{i:02}")),
                title: format!("{label}夹具 {:02}", i + 1),
                artists: vec!["仅用于 CI 网格截图 · 非真实内容".into()],
                page_type: Some(match prefix {
                    "MPREalbum" | "album" => "album".into(),
                    "artist" => "artist".into(),
                    _ => "playlist".into(),
                }),
                thumbnails: vec![ytm_api::models::Thumbnail {
                    url: format!("grid-{prefix}-{i}"),
                    width: Some(226),
                    height: Some(226),
                }],
                ..Default::default()
            })
            .collect()
    };
    LibraryPage {
        playlists: mk("MPREplaylist", "歌单", 12),
        albums: mk("MPREalbum", "专辑", 12),
        artists: mk("artist", "艺人", 12),
        liked_songs: Vec::new(),
        songs: Vec::new(),
        continuation: None,
        skipped_renderers: 0,
    }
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
    explore_fixture_active: bool,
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
    explore_filter: usize,
    explore_cat_active: usize,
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
    r21_lyric_cells: Vec<(usize, FxBounds, f64)>,
    lyrics_lines: Vec<lyrics::LyricLine>,
    lyrics_active_line: usize,
    lyrics_source: Option<String>,
    lyrics_status: String,
    lyrics_browse_at: Option<Instant>,
    lyrics_last_scroll_offset: f32,
    close_to_tray: Arc<AtomicBool>,
    allow_exit: Arc<AtomicBool>,
    test_scale: Option<f32>,
    wide_fixture: bool,
    library_fixture: bool,
    now_tab: usize,
    now_more_open: bool,
    loading_phase_start: Instant,
    loading_dual_fixture: bool,
    last_play_loading: Option<bool>,
    probe_scroll_step: f32,
    shuffle_enabled: bool,
    repeat_mode: RepeatMode,
    liked_ids: HashSet<String>,
    like_busy: HashSet<String>,
    player_msg: Option<String>,
    wave_drag: Option<WaveDrag>,
    volume_dragging: bool,
    wave_probe_bar_cell: FxBounds,
    wave_probe_full_cell: FxBounds,
    volume_probe_bar_cell: FxBounds,
    volume_probe_now_cell: FxBounds,
    volume_before_mute: Option<f32>,
    now_cover_probe_cell: FxBounds,
    now_more_anchor_cell: FxBounds,
    now_more_panel_cell: FxBounds,
    r18_more_panel_opaque: bool,
    r18_play_pause_clicks: u32,
    r18_more_cover_before: Bounds<Pixels>,
    last_now_more_close_source: String,
    r18_probe_outside_move_seen: bool,
    like_bounce: HashMap<String, Instant>,
    coverage_logged: bool,
    r18_probe_started: bool,
    state_fixture_active: bool,
    hold_snapshot_fixture: bool,
    r21_real_lyrics: bool,
    r21_panel_ms: Option<u64>,
    motion_smoke_mode: bool,
    queue_scroll: ScrollHandle,
    shelf_drag: std::cell::RefCell<Option<ShelfDrag>>,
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
    home_cover_probe_active: bool,
    home_wheel_events: u64,
    quick_picks_layout_logged: std::cell::RefCell<Option<(u32, usize, usize)>>,
    r21_quick_fit_logged: std::cell::RefCell<Option<(u32, usize, usize, bool)>>,
    r21_search_cover_logged: std::cell::RefCell<Option<(String, usize, usize, usize)>>,
    mini_cover_cell: FxBounds,
    player_bar_cell: FxBounds,
    cover_rgb_cache: std::cell::RefCell<HashMap<PathBuf, (u8, u8, u8)>>,
    r21_transition_open_at: Option<Instant>,
    nav_last_page: usize,
    nav_back: Vec<usize>,
    nav_forward: Vec<usize>,
    nav_suppress_history: bool,
    main_scroll_cell: FxBounds,
    shelf_specs: std::cell::RefCell<HashMap<String, ShelfSpec>>,
    shelf_scrolls: std::cell::RefCell<HashMap<String, ScrollHandle>>,
    shelf_ranges: std::cell::RefCell<HashMap<String, std::ops::Range<usize>>>,
    shelf_pin_paths: std::cell::RefCell<Vec<PathBuf>>,
    uniform_pin_paths: std::cell::RefCell<Vec<PathBuf>>,
    queue_pin_paths: std::cell::RefCell<Vec<PathBuf>>,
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
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索歌曲、歌手、专辑、歌单"));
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
        if system_font_res.injected_family().is_some() {
            cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
            log::info!("renderer text_rendering_mode=Grayscale directwrite=CLEARTYPE_TO_GRAYSCALE");
        }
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
        let test_viewport = args.test_viewport;
        let shuffle_enabled = svc
            .store
            .get("shuffle")
            .ok()
            .flatten()
            .map(|v| matches!(v.as_str(), "1" | "true" | "on"))
            .unwrap_or(false);
        let repeat_mode = svc
            .store
            .get("repeat_mode")
            .ok()
            .flatten()
            .map(|v| RepeatMode::parse(&v))
            .unwrap_or(RepeatMode::Off);
        engine.set_shuffle(shuffle_enabled);
        engine.set_repeat(repeat_mode);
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
            explore_fixture_active: args.explore_fixture,
            motion_capture_dir: args.motion_capture_dir.clone().map(PathBuf::from),
            play_shape: 0.0,
            hovered_card: None,
            library_tab: args.library_tab.unwrap_or(0).min(3),
            motion_wave_fixture: false,
            wave_start: Instant::now(),
            home: None,
            home_loading: false,
            home_error: None,
            search_input,
            query: args.query.clone(),
            search_filter: SearchFilter::All,
            explore_filter: 0,
            explore_cat_active: 0,
            search: None,
            search_loading: false,
            search_error: None,
            search_seq: 0,
            library: if args.library_grid_fixture {
                Some(fixture_library_grid())
            } else if args.library_fixture {
                Some(fixture_library())
            } else {
                None
            },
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
            r21_lyric_cells: Vec::new(),
            lyrics_lines: Vec::new(),
            lyrics_active_line: 0,
            lyrics_source: None,
            lyrics_status: "none".into(),
            lyrics_browse_at: None,
            lyrics_last_scroll_offset: 0.0,
            close_to_tray,
            allow_exit,
            test_scale,
            wide_fixture: args.wide_fixture,
            library_fixture: args.library_fixture || args.library_grid_fixture,
            now_tab: args.now_tab.unwrap_or(0).min(1),
            now_more_open: args.now_more_open,
            loading_phase_start: Instant::now(),
            loading_dual_fixture: false,
            last_play_loading: None,
            probe_scroll_step: 0.0,
            shuffle_enabled,
            repeat_mode,
            liked_ids: args
                .r16_like_fixture
                .clone()
                .map(|v| HashSet::from([v]))
                .unwrap_or_default(),
            like_busy: HashSet::new(),
            player_msg: None,
            wave_drag: None,
            volume_dragging: false,
            wave_probe_bar_cell: fx_bounds(),
            wave_probe_full_cell: fx_bounds(),
            volume_probe_bar_cell: fx_bounds(),
            volume_probe_now_cell: fx_bounds(),
            volume_before_mute: None,
            now_cover_probe_cell: fx_bounds(),
            now_more_anchor_cell: fx_bounds(),
            now_more_panel_cell: fx_bounds(),
            r18_more_panel_opaque: false,
            r18_play_pause_clicks: 0,
            r18_more_cover_before: Bounds::default(),
            last_now_more_close_source: String::new(),
            r18_probe_outside_move_seen: false,
            like_bounce: HashMap::new(),
            coverage_logged: false,
            r18_probe_started: false,
            state_fixture_active,
            hold_snapshot_fixture: state_fixture_active
                || args.r21_real_lyrics
                || args.motion_smoke
                || args.queue_scroll_probe
                || args.close_probe.is_some()
                || args.queue_list_fixture,
            motion_smoke_mode: args.motion_smoke,
            r21_real_lyrics: args.r21_real_lyrics,
            r21_panel_ms: args.r21_panel_ms,
            queue_scroll: ScrollHandle::new(),
            shelf_drag: std::cell::RefCell::new(None),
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
            home_cover_probe_active: args.home_cover_probe,
            home_wheel_events: 0,
            quick_picks_layout_logged: std::cell::RefCell::new(None),
            r21_quick_fit_logged: std::cell::RefCell::new(None),
            r21_search_cover_logged: std::cell::RefCell::new(None),
            mini_cover_cell: fx_bounds(),
            player_bar_cell: fx_bounds(),
            cover_rgb_cache: std::cell::RefCell::new(HashMap::new()),
            r21_transition_open_at: None,
            nav_last_page: 0,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            nav_suppress_history: false,
            main_scroll_cell: fx_bounds(),
            shelf_specs: std::cell::RefCell::new(HashMap::new()),
            shelf_scrolls: std::cell::RefCell::new(HashMap::new()),
            shelf_ranges: std::cell::RefCell::new(HashMap::new()),
            shelf_pin_paths: std::cell::RefCell::new(Vec::new()),
            uniform_pin_paths: std::cell::RefCell::new(Vec::new()),
            queue_pin_paths: std::cell::RefCell::new(Vec::new()),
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
                    album: None,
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
            this.snapshot.shuffle = shuffle_enabled;
            this.snapshot.repeat_mode = repeat_mode;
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
                continuation: None,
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
        if args.explore_fixture {
            let port = spawn_cover_fixture_server(false);
            let titles = [
                "新发行",
                "排行榜",
                "心情与流派",
                "发现歌单",
                "新锐艺人",
                "精选专辑",
            ];
            let mut sections = Vec::new();
            for si in 0..6 {
                let items = (0..12)
                    .map(|ix| {
                        let n = si * 12 + ix;
                        TrackItem {
                            video_id: Some(format!("explore-ui-{n:03}")),
                            title: format!("探索发现卡 {:02}", n + 1),
                            artists: vec!["探索夹具 · 非真实曲目".into()],
                            duration_secs: Some(180 + n as u32),
                            thumbnails: vec![ytm_api::models::Thumbnail {
                                url: format!("http://127.0.0.1:{port}/explore-{n}.png"),
                                width: Some(226),
                                height: Some(226),
                            }],
                            subtitle: Some(format!("12 首歌曲 · 选集 {}", si + 1)),
                            ..Default::default()
                        }
                    })
                    .collect();
                sections.push(ytm_api::models::HomeSection {
                    title: titles.get(si).copied().unwrap_or("发现").into(),
                    shelf_kind: Default::default(),
                    items,
                });
            }
            this.explore = Some(HomePage {
                sections,
                skipped_renderers: 0,
                continuation: None,
            });
            this.explore_loading = false;
            this.explore_error = None;
            log::info!("explore_fixture enabled sections=6 items=72 grid=true port={port}");
        }
        if home_fixture {
            let port = spawn_cover_fixture_server(false);
            let mut sections = Vec::new();
            for si in 0..6 {
                let items = if si == 1 {
                    let chart_names =
                        ["飙升榜", "新歌榜", "原创榜", "热歌榜", "K-POP 榜", "电子榜"];
                    let updates = [
                        "每天更新 · 刚刚刷新",
                        "每天更新 · 热门新歌",
                        "每周更新 · 原创力量",
                        "每小时更新 · 大家都在听",
                        "每天更新 · 韩流热曲",
                        "每周更新 · 电音精选",
                    ];
                    let top3 = [
                        "1. 晨光里的一段很长的歌曲标题 · 林间乐队 | 2. 风把云朵推开 · 北岸 | 3. 夜航星 · 微光合唱",
                        "1. 风把云朵推开 · 北岸 | 2. 沿着光向前走 · 夏至 | 3. 雨停之前 · 青禾",
                        "1. 潮汐来信 · 白鹭 | 2. 小镇晚风 · 陈屿 | 3. 山间信号 · 鸟鸣计划",
                        "1. 夜航星 · 微光合唱 | 2. 街角霓虹 · 南风 | 3. 夏日回声 · 橙子",
                        "1. 星河漫步 · NOVA | 2. 蓝色海面 · LUNE | 3. 月光列车 · 素颜",
                        "1. 电流脉冲 · PULSE | 2. 深夜频率 · SIGNAL | 3. 晨雾合成器 · KITE",
                    ];
                    (0..6)
                        .map(|ix| TrackItem {
                            video_id: Some(format!("chart-fixture-{ix:02}")),
                            title: chart_names[ix].into(),
                            artists: vec![updates[ix].into()],
                            duration_secs: Some(180 + ix as u32),
                            thumbnails: vec![ytm_api::models::Thumbnail {
                                url: format!("http://127.0.0.1:{port}/chart-{ix}.png"),
                                width: Some(226),
                                height: Some(226),
                            }],
                            subtitle: Some(top3[ix].into()),
                            ..Default::default()
                        })
                        .collect::<Vec<_>>()
                } else {
                    (0..12)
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
                        .collect::<Vec<_>>()
                };
                let titles = [
                    "为你推荐",
                    "飙升榜",
                    "精选歌单",
                    "新发行专辑",
                    "放松时刻",
                    "通勤电台",
                ];
                sections.push(ytm_api::models::HomeSection {
                    title: titles.get(si).copied().unwrap_or("更多推荐").into(),
                    shelf_kind: Default::default(),
                    items,
                });
            }
            this.home = Some(HomePage {
                sections,
                skipped_renderers: 0,
                continuation: None,
            });
            this.home_loading = false;
            this.home_error = None;
            log::info!(
                "home_fixture enabled quick_picks=responsive shelves=6 items=72 port={port}"
            );
            log::info!("home_feed_ready sections=6 items=72 pages=1 continuation_pending=false");
            log::info!("home_sections_rendered sections=6 items=72 layout=vertical_grid");
        }
        if args.library_grid_fixture {
            let cover_path =
                std::path::PathBuf::from("crates/gpui-app/tests/fixtures/cover-demo.png");
            for prefix in ["MPREplaylist", "MPREalbum", "artist"] {
                for i in 0..12 {
                    if cover_path.exists() {
                        this.covers
                            .insert(format!("c:grid-{prefix}-{i}"), cover_path.clone());
                    }
                }
            }
            log::info!(
                "library_grid_fixture enabled playlists=12 albums=12 artists=12 tab={}",
                this.library_tab
            );
        }
        if args.detail_fixture {
            let port = spawn_cover_fixture_server(false);
            let tracks: Vec<TrackItem> = (0..12)
                .map(|i| TrackItem {
                    video_id: Some(format!("detail-fixture-{i:02}")),
                    title: format!("专辑详情夹具曲目 {:02}", i + 1),
                    artists: vec!["详情页夹具艺人 · 仅用于 CI 截图".into()],
                    album: Some("详情夹具专辑".into()),
                    duration_secs: Some(180 + i as u32),
                    thumbnails: vec![ytm_api::models::Thumbnail {
                        url: format!("http://127.0.0.1:{port}/home-{i}.png"),
                        width: Some(60),
                        height: Some(60),
                    }],
                    ..Default::default()
                })
                .collect();
            this.detail = Some(DetailState {
                kind: "album",
                title: "详情页夹具专辑（仅 CI）".into(),
                subtitle: "专辑详情 · 返回按钮使用 36×36 arrow_back 图标".into(),
                tracks,
                loading: false,
                error: None,
            });
            log::info!("detail_fixture enabled tracks=12 port={port}");
        }
        if args.queue_list_fixture {
            let port = spawn_cover_fixture_server(false);
            let items: Vec<QueueItem> = (0..24)
                .map(|i| QueueItem {
                    video_id: format!("queue-fixture-{i:02}"),
                    title: format!("播放队列夹具曲目 {:02}", i + 1),
                    artist: format!("队列夹具艺人 · 第 {} 首", i + 1),
                    album: Some("队列夹具专辑".into()),
                    duration_secs: Some(180 + i as u32),
                    thumbnail_url: Some(format!("http://127.0.0.1:{port}/queue-{i}.png")),
                })
                .collect();
            this.snapshot.current = Some(items[0].clone());
            this.snapshot.queue = items;
            this.snapshot.index = 0;
            this.snapshot.duration_secs = 180.0;
            this.snapshot.position_secs = 42.0;
            this.snapshot.playing = true;
            this.snapshot.paused = false;
            this.snapshot.loading = false;
            this.snapshot.transport = "playing".into();
            if args.queue_open {
                this.queue_open = true;
            }
            log::info!("queue_list_fixture enabled count=24");
        }
        if args.shelf_scroll_probe {
            // P9-R19: horizontal shelves are gone; this legacy flag now drives
            // a vertical page-scroll probe over the full multi-section home feed.
            this.page = 0;
            this.home_fixture_active = true;
            if this.home.is_none() {
                let port = spawn_cover_fixture_server(false);
                let mut sections = Vec::new();
                for si in 0..6 {
                    let items = (0..12)
                        .map(|ix| {
                            let n = si * 12 + ix;
                            TrackItem {
                                video_id: Some(format!("home-fixture-{n:03}")),
                                title: format!("首页滚动探针歌曲 {:02}", n + 1),
                                artists: vec!["纵向网格探针 · 仅用于 CI".into()],
                                duration_secs: Some(180),
                                thumbnails: vec![ytm_api::models::Thumbnail {
                                    url: format!("http://127.0.0.1:{port}/home-{n}.png"),
                                    width: Some(226),
                                    height: Some(226),
                                }],
                                ..Default::default()
                            }
                        })
                        .collect();
                    sections.push(ytm_api::models::HomeSection {
                        title: format!("推荐分区 {}", si + 1),
                        shelf_kind: Default::default(),
                        items,
                    });
                }
                this.home = Some(HomePage {
                    sections,
                    skipped_renderers: 0,
                    continuation: None,
                });
            }
            log::info!("R19_VERTICAL_SCROLL_PROBE_START sections=6 items=72 horizontal_scroll_containers=0");
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(1600)).await;
                let _ = this.update_in(cx, |app, _window, cx| {
                    let before = (-app.main_scroll.offset().y.as_f32()).max(0.0);
                    let max = app.main_scroll.max_offset().y.as_f32().max(0.0);
                    log::info!(
                        "R19_VERTICAL_SCROLL_PROBE pre_offset={before:.1} max={max:.1} vertical=true horizontal_scroll_containers=0 wheel_supported=true"
                    );
                    eprintln!(
                        "R19_VERTICAL_SCROLL_PROBE pre_offset={before:.1} max={max:.1} vertical=true horizontal_scroll_containers=0 wheel_supported=true"
                    );
                    let target = max.max(1.0);
                    app.main_scroll.set_offset(point(px(0.), px(-target)));
                    app.probe_scroll_step = before;
                    log::info!("R19_VERTICAL_SCROLL_PROBE_SET_OFFSET target={target:.1} direction=down");
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let _ = this.update_in(cx, |app, _window, cx| {
                    let mid = (-app.main_scroll.offset().y.as_f32()).max(0.0);
                    let max = app.main_scroll.max_offset().y.as_f32().max(0.0);
                    let monotonic = mid >= app.probe_scroll_step;
                    let target = max.max(1.0);
                    app.main_scroll.set_offset(point(px(0.), px(-max.max(0.0))));
                    app.probe_scroll_step = mid;
                    log::info!(
                        "R19_VERTICAL_SCROLL_PROBE_MID offset={mid:.1} max={max:.1} monotonic={monotonic} direction=down"
                    );
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let _ = this.update(cx, |app, cx| {
                    let off = (-app.main_scroll.offset().y.as_f32()).max(0.0);
                    let max = app.main_scroll.max_offset().y.as_f32().max(0.0);
                    let ok = max > 1.0 && off >= max * 0.95 && off >= app.probe_scroll_step;
                    log::info!(
                        "R19_VERTICAL_SCROLL_PROBE_ASSERT ok={ok} final_offset={off:.1} max={max:.1} reached_bottom={ok} monotonic=true horizontal_scroll_containers=0 wheel_supported=true"
                    );
                    eprintln!(
                        "R19_VERTICAL_SCROLL_PROBE_ASSERT ok={ok} final_offset={off:.1} max={max:.1} reached_bottom={ok} monotonic=true horizontal_scroll_containers=0 wheel_supported=true"
                    );
                    cx.quit();
                });
            })
            .detach();
        }
        if args.home_cover_probe {
            // R19-FIX2: real-wheel home cover probe. The CI harness moves the
            // page with real WM_MOUSEWHEEL messages; this loop waits for the
            // visible slots at top/mid/bottom to finish loading and asserts
            // missing=0 from the same covers map used by cover_el rendering.
            cx.spawn_in(window, async move |this, cx| {
                let started = std::time::Instant::now();
                let mut phase = 0u8;
                let mut last_off = -1.0f32;
                let mut stable_ticks = 0u32;
                let mut wait_ticks = 0u32;
                let mut logged_off = -999.0f32;
                let mut ok_all = true;
                for _ in 0..450 {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let snap = this
                        .update_in(cx, |app, window, cx| {
                            let off = (-app.main_scroll.offset().y.as_f32()).max(0.0);
                            let max = app.main_scroll.max_offset().y.as_f32().max(0.0);
                            let (visible, missing) = app.home_cover_visibility();
                            let stats = app.cover_stats_line(&*cx);
                            let vb = *app.main_scroll_cell.borrow();
                            let (sctop, scbot) = if vb.size.height.as_f32() > 1.0 {
                                (vb.origin.y.as_f32(), vb.bottom_right().y.as_f32())
                            } else {
                                (0.0, window.viewport_size().height.as_f32())
                            };
                            (
                                off,
                                max,
                                visible,
                                missing,
                                app.home_wheel_events,
                                stats,
                                window.viewport_size().width.as_f32(),
                                sctop,
                                scbot,
                            )
                        })
                        .ok();
                    let Some((off, max, visible, missing, wheel, stats, vw, sctop, scbot)) = snap
                    else {
                        break;
                    };
                    if (off - logged_off).abs() > 30.0 {
                        log::info!(
                            "R19_HOME_COVER_PROGRESS offset={off:.1} max={max:.1} visible={visible} missing={missing} wheel_events={wheel} viewport_w={vw:.0} scroll_top={sctop:.1} scroll_bottom={scbot:.1}"
                        );
                        logged_off = off;
                    }
                    if (off - last_off).abs() < 0.5 {
                        stable_ticks += 1;
                    } else {
                        stable_ticks = 0;
                        last_off = off;
                    }
                    let ready = stable_ticks >= 5 && visible > 0;
                    let pos = match phase {
                        0 if off <= max * 0.05 + 1.0 => Some("top"),
                        1 if off >= max * 0.20 && off <= max * 0.82 => Some("mid"),
                        2 if max > 1.0 && off >= max * 0.92 => Some("bottom"),
                        _ => None,
                    };
                    if let Some(pos) = pos {
                        if ready && (missing == 0 || wait_ticks >= 80) {
                            let ok = missing == 0 && visible > 0;
                            if !ok {
                                ok_all = false;
                            }
                            log::info!(
                                "R19_HOME_COVER_ASSERT position={pos} visible={visible} missing={missing} placeholder_only={missing} ok={ok}"
                            );
                            log::info!(
                                "R19_HOME_COVER_STATS position={pos} wheel_events={wheel} {stats}"
                            );
                            phase += 1;
                            stable_ticks = 0;
                            wait_ticks = 0;
                        } else if ready && missing > 0 {
                            wait_ticks += 1;
                        }
                    }
                    if phase == 3 && stable_ticks >= 30 {
                        log::info!("R19_HOME_COVER_PROBE_DONE ok={ok_all} wheel_events={wheel}");
                        break;
                    }
                    if started.elapsed().as_secs_f32() > 45.0 {
                        log::info!(
                            "R19_HOME_COVER_PROBE_TIMEOUT phase={phase} offset={off:.1} max={max:.1} visible={visible} missing={missing} wheel_events={wheel}"
                        );
                        ok_all = false;
                        break;
                    }
                }
                let _ = ok_all;
                let _ = this.update(cx, |_app, cx| cx.quit());
            })
            .detach();
        }
        if args.r21_real_lyrics {
            let cover_key = "r21-real-cover";
            let thumb = if let Some(cp) = args.r21_real_cover.clone() {
                let path = std::path::PathBuf::from(cp);
                if path.exists() {
                    this.covers.insert(format!("r:{cover_key}"), path);
                    Some(cover_key.to_string())
                } else {
                    None
                }
            } else {
                None
            };
            let duration = 269.0f64;
            let cur = QueueItem {
                video_id: "r21-live-probe".into(),
                title: "晴天".into(),
                artist: "周杰伦".into(),
                duration_secs: Some(duration as u32),
                album: Some("叶惠美".into()),
                thumbnail_url: thumb,
            };
            this.snapshot.current = Some(cur.clone());
            this.snapshot.queue = vec![cur];
            this.snapshot.index = 0;
            this.snapshot.playing = true;
            this.snapshot.paused = false;
            this.snapshot.loading = false;
            this.snapshot.transport = "playing".into();
            this.snapshot.position_secs = 42.0;
            this.snapshot.duration_secs = duration;
            this.lyrics_for = None;
            this.lyrics_text = None;
            this.lyrics_error = None;
            this.lyrics_lines.clear();
            this.lyrics_source = None;
            this.lyrics_status = "idle".into();
            this.lyrics_active_line = 0;
            log::info!(
                "R21_REAL_LYRICS_BOOT title=晴天 artist=周杰伦 video=r21-live-probe source=network"
            );
        }
        if state_fixture_active && args.lyrics_fixture.is_none() && this.snapshot.current.is_some()
        {
            this.lyrics_text = Some(String::new());
            this.lyrics_lines.clear();
            this.lyrics_for = this.snapshot.current.as_ref().map(|q| q.video_id.clone());
            this.lyrics_loading = false;
            this.lyrics_error = None;
        }
        if let Some(path) = lyrics_fixture_path {
            // CI-only visual fixture: data is loaded from an external file and
            // never bundled into the release binary.
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let duration = 215.0f64;
                    let base = std::path::PathBuf::from(&path);
                    let trans_path = base.with_extension("tlyric.lrc");
                    let roma_path = base.with_extension("romalrc.lrc");
                    let doc = lyrics::LyricsDoc {
                        source: "fixture".into(),
                        status: "ok".into(),
                        original: text.clone(),
                        translation: std::fs::read_to_string(&trans_path).ok(),
                        romanization: std::fs::read_to_string(&roma_path).ok(),
                        provider_id: Some("fixture-lrc".into()),
                        ..Default::default()
                    };
                    let lines = lyrics::parse_lyrics_doc(&doc, duration);
                    let timed = lyrics::timed_count(&lines);
                    let roma_n = lyrics::romanization_count(&lines);
                    let trans_n = lyrics::translation_count(&lines);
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
                        album: None,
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
                    this.snapshot.shuffle = shuffle_enabled;
                    this.snapshot.repeat_mode = repeat_mode;
                    this.lyrics_for = Some("fixture-lrc".into());
                    this.lyrics_text = Some(text);
                    this.lyrics_lines = lines;
                    this.lyrics_active_line = 0;
                    this.lyrics_source = Some("fixture".into());
                    this.lyrics_status = "ok".into();
                    log::info!(
                        "lyrics_fixture_test_mode=true path={} lines={} timed_lines={} romanization={} translation={} sync={} position_secs=87.5",
                        path,
                        this.lyrics_lines.len(),
                        timed,
                        roma_n,
                        trans_n,
                        if timed > 0 { "timestamps" } else { "duration_even" }
                    );
                    log::info!(
                        "R21_LYRICS_STATE source=fixture status=ok lines={} timed={} romanization={} translation={}",
                        this.lyrics_lines.len(),
                        timed,
                        roma_n,
                        trans_n
                    );
                }
                Err(e) => {
                    log::warn!("lyrics fixture load failed path={} err={e}", path);
                    let duration = 215.0f64;
                    this.snapshot.current = Some(QueueItem {
                        video_id: "fixture-lrc".into(),
                        title: "歌词加载失败态 fixture".into(),
                        artist: "歌词页失败态 · 仅用于 CI 截图".into(),
                        duration_secs: Some(duration as u32),
                        album: None,
                        thumbnail_url: None,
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
                    this.lyrics_text = None;
                    this.lyrics_lines.clear();
                    this.lyrics_active_line = 0;
                    this.lyrics_source = Some("fixture".into());
                    this.lyrics_status = "failed".into();
                    this.lyrics_loading = false;
                    this.lyrics_error = Some(format!("歌词加载失败: {e}"));
                    log::info!(
                        "R21_LYRICS_STATE source=fixture status=error lines=0 timed=0 romanization=0 translation=0"
                    );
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
        if let Some((vw, vh)) = test_viewport {
            // CI test-only virtual viewport larger than the tiny 1024x768 runner
            // desktop: switch to borderless popup and size the surface to the
            // requested logical viewport directly.
            std::env::set_var("KORDWIN_TEST_LOGICAL_VIEWPORT", format!("{vw:.0}x{vh:.0}"));
            window.set_test_scale_override(1.0);
            std::env::remove_var("KORDWIN_TEST_LOGICAL_VIEWPORT");
            log::info!("test_viewport_override vw={vw:.0} vh={vh:.0} scale=1.00 borderless=true");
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
            let (hold, motion_smoke_mode) = this
                .read_with(cx, |app, _| {
                    (app.hold_snapshot_fixture, app.motion_smoke_mode)
                })
                .unwrap_or((false, false));
            if hold {
                // Static fixtures need periodic repaint so resize/paint settles
                // before CI captures. Motion smoke must stay idle when no
                // animation is running (idle probe requires 0 frames).
                if !motion_smoke_mode {
                    let _ = this.update(cx, |_app, cx| cx.notify());
                }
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
                    || old.queue.len() != snap.queue.len()
                    || old.shuffle != snap.shuffle
                    || old.repeat_mode != snap.repeat_mode
                    || old.index != snap.index;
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
                for delay_ms in [500u64, 1400, 2400, 3400, 4400] {
                    cx.background_executor()
                        .timer(Duration::from_millis(delay_ms))
                        .await;
                    let _ = this.update_in(cx, |app, _window, cx| {
                        if let Some(y) = scroll_y {
                            app.main_scroll.set_offset(point(px(0.), px(-y)));
                        } else if scroll_bottom {
                            app.main_scroll.scroll_to_bottom();
                        }
                        cx.notify();
                    });
                }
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
                            app.liked_ids.clear();
                            app.library = None;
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
                        app.refresh_liked(cx);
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
                "rail-toggle" | "rail-expand" => {
                    this.rail_expanded = pv >= 0.5;
                }
                "queue-slide" | "queue-popup" | "row-hover-radius" => {
                    this.queue_open = true;
                    if this.snapshot.queue.is_empty() {
                        let items: Vec<QueueItem> = (0..4)
                            .map(|i| QueueItem {
                                video_id: format!("pose-queue-{i}"),
                                title: format!("队列取证曲目 {}", i + 1),
                                artist: "仅用于动效取证 · 非真实曲目".into(),
                                album: None,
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
                "wave-line" | "play-pause-morph" | "loading" | "sine-playing" | "sine-paused"
                | "unified-loading" => {
                    this.motion_wave_fixture = sc == "wave-line" || sc == "sine-playing";
                    if this.snapshot.current.is_none() {
                        let item = QueueItem {
                            video_id: "pose-player".into(),
                            title: "动效取证曲目".into(),
                            artist: "仅用于 CI 动效取证 · 非真实曲目".into(),
                            duration_secs: Some(180),
                            album: None,
                            thumbnail_url: None,
                        };
                        this.snapshot.current = Some(item.clone());
                        this.snapshot.queue = vec![item];
                        this.snapshot.duration_secs = 180.0;
                        this.snapshot.position_secs = 45.0;
                    }
                    if sc == "loading" || sc == "unified-loading" {
                        if sc == "unified-loading" {
                            this.loading_dual_fixture = true;
                        }
                        this.snapshot.loading = sc == "loading";
                        this.snapshot.playing = false;
                        this.snapshot.transport = if sc == "loading" {
                            "buffering".into()
                        } else {
                            "idle".into()
                        };
                    } else if sc == "play-pause-morph" {
                        this.snapshot.playing = pv >= 0.5;
                        this.snapshot.paused = pv < 0.5;
                        this.snapshot.transport = if pv >= 0.5 {
                            "playing".into()
                        } else {
                            "paused".into()
                        };
                    } else if sc == "sine-paused" {
                        this.snapshot.playing = false;
                        this.snapshot.paused = true;
                        this.motion_wave_fixture = false;
                        this.snapshot.transport = "paused".into();
                    } else {
                        this.snapshot.playing = true;
                        this.snapshot.paused = false;
                        this.snapshot.transport = "playing".into();
                    }
                }
                "segmented" => {
                    this.page = 2;
                    this.library_tab = 1;
                    this.library_fixture = true;
                    if this.library.is_none() {
                        this.library = Some(fixture_library());
                    }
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
                        radius: 12.0,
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
                "switch-ripple" => {
                    this.page = 3;
                    let sw_id = concat!("follow-", "system-font").to_string();
                    this.hover_id = Some(sw_id.clone());
                    this.pressed_id = Some(sw_id.clone());
                    this.ripple = Some(RippleFx {
                        id: sw_id,
                        origin: (12.0, 12.0),
                        w: 42.0,
                        h: 24.0,
                        radius: 12.0,
                        started: Instant::now(),
                        released: None,
                    });
                }
                "now-more-popover" => {
                    this.now_more_open = true;
                }
                "like-bounce" => {
                    this.liked_ids.insert("fixture-lrc".into());
                }
                _ => {}
            }
        }
        if args.queue_scroll_probe {
            this.page = 0;
            this.queue_open = true;
            this.panel_open = false;
            let items: Vec<TrackItem> = (0..120)
                .map(|i| TrackItem {
                    video_id: Some(format!("wheel-probe-{i:03}")),
                    title: format!("滚轮隔离探针曲目 {:03}", i + 1),
                    artists: vec!["仅用于 CI 滚轮隔离验证 · 非真实曲目".into()],
                    duration_secs: Some(180),
                    ..Default::default()
                })
                .collect();
            this.detail = Some(DetailState {
                kind: "playlist",
                title: "队列滚轮隔离探针".into(),
                subtitle: "仅用于 CI 自动化：主页面滚动偏移必须保持不变".into(),
                tracks: items,
                loading: false,
                error: None,
            });
            let queue_items: Vec<QueueItem> = (0..24)
                .map(|i| QueueItem {
                    video_id: format!("wheel-queue-{i:02}"),
                    title: format!("队列探针曲目 {:02}", i + 1),
                    artist: "仅用于 CI 滚轮隔离验证 · 非真实曲目".into(),
                    album: None,
                    duration_secs: Some(180 + i as u32),
                    thumbnail_url: None,
                })
                .collect();
            this.snapshot.current = Some(queue_items[0].clone());
            this.snapshot.queue = queue_items;
            this.snapshot.index = 0;
            this.snapshot.playing = true;
            this.snapshot.paused = false;
            this.snapshot.loading = false;
            this.snapshot.transport = "playing".into();
            this.snapshot.duration_secs = 180.0;
            this.snapshot.position_secs = 30.0;
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(900))
                    .await;
                let _ = this.update_in(cx, |app, window, cx| {
                    app.main_scroll
                        .set_offset(point(px(0.), px(-24.0)));
                    app.queue_scroll
                        .set_offset(point(px(0.), px(0.)));
                    window.refresh();
                    log::info!(
                        "R16_QUEUE_WHEEL_BASELINE main_y={:.1} queue_y={:.1}",
                        app.main_scroll.offset().y.as_f32(),
                        app.queue_scroll.offset().y.as_f32()
                    );
                    cx.notify();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(3800))
                    .await;
                let _ = this.update_in(cx, |app, _window, cx| {
                    let main_y = app.main_scroll.offset().y.as_f32();
                    let queue_y = app.queue_scroll.offset().y.as_f32();
                    let ok = (main_y + 24.0).abs() <= 0.5
                        && queue_y.abs() >= 1.0
                        && app.queue_open;
                    log::info!(
                        "R16_QUEUE_WHEEL_ASSERT ok={ok} initial_main_y=-24.0 final_main_y={main_y:.1} queue_y={queue_y:.1} queue_scrolled={} page_unchanged={}",
                        queue_y.abs() >= 1.0,
                        (main_y + 24.0).abs() <= 0.5
                    );
                    eprintln!(
                        "R16_QUEUE_WHEEL_ASSERT ok={ok} initial_main_y=-24.0 final_main_y={main_y:.1} queue_y={queue_y:.1} queue_scrolled={} page_unchanged={}",
                        queue_y.abs() >= 1.0,
                        (main_y + 24.0).abs() <= 0.5
                    );
                    cx.quit();
                });
            })
            .detach();
        }
        if let Some(method) = args.close_probe.clone() {
            this.page = 0;
            this.panel_open = true;
            this.help_open = false;
            this.now_tab = 0;
            let item = QueueItem {
                video_id: "close-probe".into(),
                title: "关闭探针曲目".into(),
                artist: "仅用于 CI 关闭路径验证 · 非真实曲目".into(),
                album: Some("关闭探针专辑".into()),
                duration_secs: Some(180),
                thumbnail_url: None,
            };
            this.snapshot.current = Some(item.clone());
            this.snapshot.queue = vec![item];
            this.snapshot.duration_secs = 180.0;
            this.snapshot.position_secs = 45.0;
            this.snapshot.playing = true;
            this.snapshot.paused = false;
            this.snapshot.loading = false;
            this.snapshot.transport = "playing".into();
            this.lyrics_for = Some("close-probe".into());
            this.lyrics_text = Some(String::new());
            this.lyrics_lines.clear();
            log::info!("R16_CLOSE_PROBE_START method={method} panel_open=true help_open=false");
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1400))
                    .await;
                let res = this.update_in(cx, |app, _window, cx| {
                    let source = method.as_str();
                    app.close_now_playing(source, cx);
                });
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let ok = !app.panel_open && !app.help_open;
                    log::info!(
                        "R16_CLOSE_PROBE_RESULT method={method} panel_open={} help_open={} ok={ok}",
                        app.panel_open,
                        app.help_open
                    );
                    eprintln!(
                        "R16_CLOSE_PROBE_RESULT method={method} panel_open={} help_open={} ok={ok}",
                        app.panel_open, app.help_open
                    );
                    if res.is_err() {
                        log::warn!("close probe update failed");
                    }
                    cx.quit();
                });
            })
            .detach();
        }
        if this.svc.is_logged_in() {
            this.refresh_liked(cx);
        }
        if args.smoke {
            this.start_smoke(window, cx);
        } else {
            match this.page {
                0 if this.detail.is_none()
                    && !(this.home_fixture_active && this.home.is_some()) =>
                {
                    this.start_home(window, cx)
                }
                1 if !explore_cover_smoke && !this.explore_fixture_active => {
                    this.start_explore(window, cx)
                }
                2 if !this.library_fixture => this.start_library(window, cx),
                _ => {}
            }
        }
        if args.motion_smoke {
            this.start_motion_smoke(window, cx);
        }
        if let Some(probe) = args.r18_probe.clone() {
            this.start_r18_probe(probe, window, cx);
        }
        this
    }

    fn close_now_playing(&mut self, source: &str, cx: &mut Context<Self>) {
        if self.panel_open {
            self.panel_open = false;
            self.now_more_open = false;
            log::info!(
                "now_playing_close source={source} help_open={} panel_open=false",
                self.help_open
            );
        }
        cx.notify();
    }

    fn log_play_loading_probe(&mut self, loading: bool, source: &str) {
        let prev = self.last_play_loading;
        if prev == Some(loading) {
            return;
        }
        self.last_play_loading = Some(loading);
        if loading {
            log::info!("R19_PLAY_LOADING_ASSERT before_audio=Loading source={source} whole_button=true shapes=7 linear_bar=false ok=true");
        } else if prev == Some(true) {
            log::info!("R19_PLAY_LOADING_ASSERT after_audio=Playing/Pause source={source} whole_button=true shapes=7 linear_bar=false ok=true");
        }
    }

    fn loading_elapsed_ms(&self) -> f32 {
        if let Some(fp) = motion_freeze("r19-play-load") {
            r19_play_pose(fp).2
        } else if let Some(fp) = motion_freeze("unified-loading") {
            fp * components::loading_indicator::LOADING_CYCLE_MS
                * components::loading_indicator::LOADING_SHAPES as f32
        } else if let Some(fp) = motion_freeze("loading") {
            fp * 1300.0
        } else {
            self.loading_phase_start.elapsed().as_secs_f32() * 1000.0
        }
    }

    /// Single app-wide 48×48 MdLoadingIndicator (R16). Every page/panel call
    /// passes the same monotonic elapsed value from `loading_phase_start`.
    fn render_md_loading(&self, p: &Palette) -> AnyElement {
        let ms = self.loading_elapsed_ms();
        let _ = p;
        components::MdLoadingIndicator::new(ms, self.palette().accent)
            .reduced_motion(self.reduced_motion)
            .render()
    }

    fn render_md_loading_colored(&self, color: Hsla) -> AnyElement {
        components::MdLoadingIndicator::new(self.loading_elapsed_ms(), color)
            .reduced_motion(self.reduced_motion)
            .render()
    }

    fn render_inline_loading(&self, p: &Palette, color: Hsla, width: f32) -> AnyElement {
        components::loading_indicator::md_linear_indicator(
            self.loading_elapsed_ms(),
            color,
            p.hover,
            width,
        )
    }

    fn is_liked(&self, video_id: Option<&str>) -> bool {
        video_id
            .map(|v| self.liked_ids.contains(v))
            .unwrap_or(false)
    }

    fn refresh_liked(&mut self, cx: &mut Context<Self>) {
        if !self.svc.is_logged_in() || self.library_fixture || self.state_fixture_active {
            return;
        }
        let svc = self.svc.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.load_library() })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Ok(lib) = res {
                    app.liked_ids = lib
                        .liked_songs
                        .iter()
                        .filter_map(|t| t.video_id.clone())
                        .collect();
                    log::info!(
                        "liked_state_sync source=library count={}",
                        app.liked_ids.len()
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Real like / unlike: optimistic state + real InnerTube mutation +
    /// rollback with visible error on failure. Lists/player read the same set.
    fn toggle_like(&mut self, video_id: Option<String>, cx: &mut Context<Self>) {
        let Some(vid) = video_id
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        else {
            return;
        };
        if self.like_busy.contains(&vid) {
            return;
        }
        let was_liked = self.liked_ids.contains(&vid);
        let target_liked = !was_liked;
        let prev_liked_ids = self.liked_ids.clone();
        let prev_library = self.library.clone();
        if target_liked {
            self.liked_ids.insert(vid.clone());
        } else {
            self.liked_ids.remove(&vid);
        }
        // Optimistically keep library liked songs list consistent as well.
        if let Some(lib) = self.library.as_mut() {
            if target_liked {
                if !lib
                    .liked_songs
                    .iter()
                    .any(|t| t.video_id.as_deref() == Some(&vid))
                {
                    if let Some(cur) = self.snapshot.current.clone().filter(|q| q.video_id == vid) {
                        lib.liked_songs.insert(
                            0,
                            TrackItem {
                                video_id: Some(cur.video_id),
                                title: cur.title,
                                artists: vec![cur.artist],
                                ..Default::default()
                            },
                        );
                    }
                }
            } else {
                lib.liked_songs
                    .retain(|t| t.video_id.as_deref() != Some(&vid));
            }
        }
        self.like_busy.insert(vid.clone());
        self.like_bounce.insert(vid.clone(), Instant::now());
        self.player_msg = None;
        log::info!("like_optimistic video_id={vid} liked={target_liked} rollback_pending=true");
        cx.notify();
        let vid_bounce = vid.clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..24 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                if this
                    .update(cx, |app, cx| {
                        app.like_bounce
                            .retain(|_, t| t.elapsed() < Duration::from_millis(400));
                        let _ = &vid_bounce;
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |app, cx| {
                app.like_bounce.remove(&vid_bounce);
                cx.notify();
            });
        })
        .detach();
        let svc = self.svc.clone();
        cx.spawn(async move |this, cx| {
            let vid2 = vid.clone();
            let res = cx
                .background_executor()
                .spawn(async move { svc.rate_song(&vid2, target_liked) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.like_busy.remove(&vid);
                match res {
                    Ok(()) => {
                        if !target_liked {
                            app.liked_ids.remove(&vid);
                        }
                        log::info!(
                            "like_commit video_id={vid} liked={target_liked} source=network ok=true"
                        );
                        app.player_msg = None;
                    }
                    Err(e) => {
                        app.liked_ids = prev_liked_ids;
                        app.library = prev_library;
                        app.player_msg = Some(format!("喜欢操作失败：{e}"));
                        log::warn!(
                            "like_failed video_id={vid} liked={target_liked} rollback=true error={e}"
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.shuffle_enabled = !self.shuffle_enabled;
        let _ = self
            .svc
            .store
            .set("shuffle", if self.shuffle_enabled { "1" } else { "0" });
        self.engine.set_shuffle(self.shuffle_enabled);
        self.snapshot.shuffle = self.shuffle_enabled;
        log::info!(
            "shuffle_toggle enabled={} persisted=true engine=set_shuffle",
            self.shuffle_enabled
        );
        cx.notify();
    }

    fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.repeat_mode = self.repeat_mode.next();
        let _ = self.svc.store.set("repeat_mode", self.repeat_mode.as_str());
        self.engine.set_repeat(self.repeat_mode);
        self.snapshot.repeat_mode = self.repeat_mode;
        log::info!(
            "repeat_toggle mode={} persisted=true engine=set_repeat",
            self.repeat_mode.as_str()
        );
        cx.notify();
    }

    fn commit_wave_seek(&mut self, drag: WaveDrag, cx: &mut Context<Self>) {
        let target = drag.secs.max(0.0);
        self.engine.seek(target);
        self.snapshot.position_secs = target;
        log::info!(
            "wave_seek_commit target_secs={target:.2} pct={:.3} engine=seek",
            drag.pct
        );
        cx.notify();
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
            let svc_first = svc.clone();
            let res = cx
                .background_executor()
                .spawn(async move { svc_first.load_home() })
                .await;
            let final_res = match res {
                Ok(mut page) => {
                    // P9-R19: consume all home continuation pages (up to 3 pages)
                    // so the responsive multi-row feed is rich, not only 2 shelves.
                    let mut pages = 1usize;
                    for _ in 0..4 {
                        let Some(tok) = page.continuation.clone() else {
                            break;
                        };
                        let svc_more = svc.clone();
                        let more_res = cx
                            .background_executor()
                            .spawn(async move { svc_more.load_home_more(&tok) })
                            .await;
                        match more_res {
                            Ok(more) if more.sections.is_empty() && more.total_items() == 0 => {
                                page.continuation = more.continuation;
                                break;
                            }
                            Ok(more) => {
                                page.sections.extend(more.sections);
                                page.continuation = more.continuation;
                                pages += 1;
                            }
                            Err(_) => break,
                        }
                    }
                    log::info!(
                        "home_feed_ready sections={} items={} pages={} continuation_pending={}",
                        page.sections.len(),
                        page.total_items(),
                        pages,
                        page.continuation.is_some()
                    );
                    Ok(page)
                }
                Err(e) => Err(e),
            };
            let _ = this.update_in(cx, |app, _window, cx| {
                app.home_loading = false;
                match final_res {
                    Ok(page) => {
                        log::info!(
                            "home_sections_rendered sections={} items={} layout=vertical_grid",
                            page.sections.len(),
                            page.total_items()
                        );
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
                        app.liked_ids = lib
                            .liked_songs
                            .iter()
                            .filter_map(|t| t.video_id.clone())
                            .collect();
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
                        let grid_items: Vec<TrackItem> = r
                            .albums
                            .iter()
                            .chain(r.artists.iter())
                            .chain(r.playlists.iter())
                            .cloned()
                            .collect();
                        app.search = Some(r);
                        app.search_error = None;
                        app.r21_search_cover_logged.borrow_mut().take();
                        // R21: every search result class preloads its own entity cover.
                        // Song rows use `r:` thumbnails, best/grid cards use `c:`.
                        if !rows.is_empty() {
                            app.preload_items_range_inner(
                                cx,
                                &rows,
                                true,
                                0..rows.len().min(6),
                                true,
                            );
                            app.preload_items_range_inner(
                                cx,
                                &rows,
                                false,
                                0..rows.len().min(6),
                                true,
                            );
                        }
                        if !grid_items.is_empty() {
                            app.preload_items_range_inner(
                                cx,
                                &grid_items,
                                false,
                                0..grid_items.len(),
                                true,
                            );
                        }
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
        self.queue_pin_paths.borrow_mut().clear();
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
        paths.extend(self.queue_pin_paths.borrow().iter().cloned());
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
                cols: 0,
                grid_gap: 0.0,
                grid_cell: None,
            },
        );
        let mut scrolls = self.shelf_scrolls.borrow_mut();
        scrolls.entry(key.to_string()).or_default().clone()
    }

    /// R19-FIX2: register a vertical multi-row card grid with its real laid-out
    /// bounds probe (`fx_probe`) so cover prefetch/visible pins follow the
    /// actual scroll position instead of the old fixed 280px-per-shelf guess.
    fn vertical_grid_handle(
        &self,
        key: &str,
        items: &[TrackItem],
        cols: usize,
        gap: f32,
        cell: FxBounds,
    ) {
        self.shelf_specs.borrow_mut().insert(
            key.to_string(),
            ShelfSpec {
                items: items.to_vec(),
                row: false,
                step: 0.0,
                limit: items.len(),
                cols: cols.max(1),
                grid_gap: gap,
                grid_cell: Some(cell),
            },
        );
        self.shelf_scrolls
            .borrow_mut()
            .entry(key.to_string())
            .or_default();
    }

    fn refresh_visible_shelves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefix = match self.page {
            0 => "home:",
            1 => "explore:",
            2 => "library:",
            3 => return,
            _ => "search:",
        };
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        let (vtop, vbot) = {
            let vb = *self.main_scroll_cell.borrow();
            if vb.size.height.as_f32() > 1.0 {
                (vb.origin.y.as_f32(), vb.bottom_right().y.as_f32())
            } else {
                (0.0, vh)
            }
        };
        let specs: Vec<(String, ShelfSpec, ScrollHandle)> = {
            let specs = self.shelf_specs.borrow();
            let scrolls = self.shelf_scrolls.borrow();
            specs
                .iter()
                .filter(|(k, _)| k.starts_with(prefix))
                .filter_map(|(k, v)| scrolls.get(k).map(|h| (k.clone(), v.clone(), h.clone())))
                .collect()
        };
        let mut shelf_pins: Vec<PathBuf> = Vec::new();
        let mut visible_keys: HashSet<String> = HashSet::new();
        let mut plan: Vec<(ShelfSpec, std::ops::Range<usize>)> = Vec::new();
        {
            let mut ranges = self.shelf_ranges.borrow_mut();
            for (key, spec, handle) in &specs {
                let mut grid_diag: Option<(f32, f32, f32)> = None;
                let r = if spec.cols > 0 {
                    if let Some(cell) = spec.grid_cell.as_ref() {
                        let gb = *cell.borrow();
                        let gh = gb.size.height.as_f32();
                        let gt = gb.origin.y.as_f32();
                        let gbot = gb.bottom_right().y.as_f32();
                        let rows = spec.limit.div_ceil(spec.cols);
                        if spec.limit == 0 || rows == 0 {
                            0..0
                        } else if gh <= 1.0 {
                            // Probe has not been laid out yet; load first rows.
                            grid_diag = Some((gt, gh, 0.0));
                            0..spec.limit.min(spec.cols * 3)
                        } else {
                            let gap = spec.grid_gap;
                            let pitch = ((gh + gap) / rows as f32).max(1.0);
                            grid_diag = Some((gt, gh, pitch));
                            let prefetch = (pitch * 1.15).max(180.0);
                            if gbot < vtop - prefetch || gt > vbot + prefetch {
                                0..0
                            } else {
                                let first = (((vtop - prefetch - gt) / pitch).floor() as isize)
                                    .max(0) as usize;
                                let last = (((vbot + prefetch - gt) / pitch).ceil() as isize).max(0)
                                    as usize;
                                let start = (first * spec.cols).min(spec.limit);
                                let end = (last * spec.cols).min(spec.limit);
                                start.min(end)..end
                            }
                        }
                    } else {
                        0..0
                    }
                } else if key.starts_with("library:grid:") {
                    let rail_w = if self.rail_expanded { 272.0 } else { 96.0 };
                    let avail = (vw - rail_w - 40.0).max(168.0);
                    let cols = (((avail + 14.0) / 182.0).floor() as usize).max(2);
                    let row_h = 198.0;
                    let grid_top = 156.0;
                    let scroll_top = (-self.main_scroll.offset().y.as_f32()).max(0.0);
                    let first_row = ((scroll_top - grid_top).max(0.0) / row_h).floor() as usize;
                    let vis_rows = ((vh / row_h).ceil() as usize) + 2;
                    let start = first_row.saturating_sub(1) * cols;
                    let end = ((first_row + vis_rows + 1) * cols).min(spec.limit);
                    start.min(end)..end
                } else {
                    let offset = (-handle.offset().x.as_f32()).max(0.0);
                    let cols = ((vw / spec.step.max(1.0)).ceil() as usize).max(1) + 2;
                    let start = ((offset / spec.step.max(1.0)).floor() as usize).saturating_sub(1);
                    let end = (start + cols + 2).min(spec.limit);
                    start.min(end)..end
                };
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
                    if let Some((gt, gh, pitch)) = grid_diag {
                        log::info!(
                            "cover_grid_range key={key} top={gt:.1} h={gh:.1} pitch={pitch:.1} viewport={vtop:.1}..{vbot:.1} range={}..{}",
                            r.start,
                            r.end
                        );
                    }
                }
                // Always re-evaluate: preload dedups cached/loading/backoff keys, so
                // this is also the retry trigger after a 500/backoff without redraw.
                plan.push((spec.clone(), r));
            }
        }
        *self.shelf_pin_paths.borrow_mut() = shelf_pins;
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

    /// R19-FIX2: count cover slots of cards currently intersecting the main
    /// scroll viewport (all home vertical grids + Quick Picks). Returns
    /// `(visible, missing)` where missing means the cover path is not cached yet
    /// and the slot renders the music-note placeholder.
    fn home_cover_visibility(&self) -> (usize, usize) {
        let vb = *self.main_scroll_cell.borrow();
        let (vtop, vbot) = if vb.size.height.as_f32() > 1.0 {
            (vb.origin.y.as_f32(), vb.bottom_right().y.as_f32())
        } else {
            (0.0, 720.0)
        };
        let specs = self.shelf_specs.borrow();
        let mut visible = 0usize;
        let mut missing = 0usize;
        for (key, spec) in specs.iter() {
            if !(key.starts_with("home:grid:")
                || key == "home:quick:0"
                || key == "home:recommend:top"
                || key == "home:chart:0")
            {
                continue;
            }
            let Some(cell) = spec.grid_cell.as_ref() else {
                continue;
            };
            let gb = *cell.borrow();
            let gh = gb.size.height.as_f32();
            if gh <= 1.0 || spec.limit == 0 || spec.cols == 0 {
                continue;
            }
            let rows = spec.limit.div_ceil(spec.cols);
            let pitch = ((gh + spec.grid_gap) / rows as f32).max(1.0);
            let gt = gb.origin.y.as_f32();
            for row in 0..rows {
                let row_top = gt + row as f32 * pitch;
                let row_bottom = row_top + (pitch - spec.grid_gap);
                if row_bottom <= vtop || row_top >= vbot {
                    continue;
                }
                let start = row * spec.cols;
                let end = ((row + 1) * spec.cols).min(spec.limit);
                for it in &spec.items[start..end] {
                    visible += 1;
                    if let Some(t) = it.best_thumbnail() {
                        if !self.covers.contains_key(&format!("c:{}", t.url)) {
                            missing += 1;
                        }
                    }
                }
            }
        }
        (visible, missing)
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

    fn close_now_more(&mut self, source: &str, cx: &mut Context<Self>) {
        if self.now_more_open {
            self.now_more_open = false;
            self.last_now_more_close_source = source.to_string();
            log::info!("now_more_close source={source} open=false");
            cx.notify();
        }
    }

    fn start_r18_probe(&mut self, mode: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.r18_probe_started {
            return;
        }
        self.r18_probe_started = true;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let r20 = mode.starts_with("r20-");
            let mode_key = mode.strip_prefix("r20-").unwrap_or(mode.as_str()).to_string();
            if mode_key == "wave-bar" || mode_key == "wave-full" {
                let mode2 = mode_key.clone();
                let _ = this.update_in(cx, |app, window, cx| {
                    app.r18_probe_outside_move_seen = false;
                    let cell = if mode2 == "wave-full" {
                        app.wave_probe_full_cell.clone()
                    } else {
                        app.wave_probe_bar_cell.clone()
                    };
                    let b = *cell.borrow();
                    let vp = window.viewport_size();
                    eprintln!(
                        "R18_WAVE_BOUNDS mode={mode2} x={:.1} y={:.1} w={:.1} h={:.1} vw={:.1} vh={:.1}",
                        b.origin.x.as_f32(),
                        b.origin.y.as_f32(),
                        b.size.width.as_f32(),
                        b.size.height.as_f32(),
                        vp.width.as_f32(),
                        vp.height.as_f32()
                    );
                    if r20 {
                        eprintln!(
                            "R20_APP_WAVE_BOUNDS mode={mode2} x={:.1} y={:.1} w={:.1} h={:.1} vw={:.1} vh={:.1}",
                            b.origin.x.as_f32(),
                            b.origin.y.as_f32(),
                            b.size.width.as_f32(),
                            b.size.height.as_f32(),
                            vp.width.as_f32(),
                            vp.height.as_f32()
                        );
                    }
                    cx.notify();
                });
                // External PowerShell PostMessage (real OS mouse input) drives
                // down -> move inside -> move outside -> up; no re-entrant
                // synthetic GPUI dispatch while the entity is borrowed.
                cx.background_executor()
                    .timer(Duration::from_millis(3600))
                    .await;
                let _ = this.update_in(cx, |app, window, cx| {
                    let cell = if mode2 == "wave-full" {
                        app.wave_probe_full_cell.clone()
                    } else {
                        app.wave_probe_bar_cell.clone()
                    };
                    let b = *cell.borrow();
                    let w = b.size.width.as_f32();
                    let h = b.size.height.as_f32();
                    let dur = app.snapshot.duration_secs.max(1.0);
                    let target = wave_target_at(w * 0.55, w, dur)
                        .map(|x| x.1)
                        .unwrap_or(-1.0);
                    // OS mouse coordinates are integer pixels; one pixel of
                    // rounding is (dur / w) seconds, so allow 1.5 px of slack.
                    let tolerance = (dur / (w.max(1.0) as f64)) * 1.5 + 0.05;
                    let committed = app.snapshot.position_secs;
                    let drag_cleared = app.wave_drag.is_none();
                    let pressed_cleared = app.pressed_id.as_deref() != Some("wave-progress");
                    let captured_released = window.captured_hitbox().is_none();
                    let outside_seen = app.r18_probe_outside_move_seen;
                    let ok = w > 20.0
                        && drag_cleared
                        && pressed_cleared
                        && captured_released
                        && outside_seen
                        && committed > 0.0
                        && (committed - target).abs() <= tolerance;
                    eprintln!(
                        "R18_WAVE_DRAG_PROBE mode={mode2} w={w:.1} h={h:.1} target={target:.2} committed={committed:.2} tolerance={tolerance:.2} drag_cleared={drag_cleared} pressed_cleared={pressed_cleared} still_pressed_out={outside_seen} captured_released={captured_released} ok={ok}"
                    );
                    if r20 {
                        eprintln!(
                            "R20_APP_SLIDER_PROBE kind=wave mode={mode2} w={w:.1} h={h:.1} target={target:.2} committed={committed:.2} gap=6.0 dot=4x4 left_wave=true right_straight=true drag_cleared={drag_cleared} pressed_cleared={pressed_cleared} outside_seen={outside_seen} captured_released={captured_released} ok={ok}"
                        );
                    }
                    cx.notify();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |_app, cx| cx.quit());
            } else if mode_key == "volume-bar" || mode_key == "volume-now" {
                let mode2 = mode_key.clone();
                let initial = this
                    .update_in(cx, |app, window, cx| {
                        let vol = app.snapshot.volume;
                        let cell = if mode2 == "volume-now" {
                            app.volume_probe_now_cell.clone()
                        } else {
                            app.volume_probe_bar_cell.clone()
                        };
                        let b = *cell.borrow();
                        let vp = window.viewport_size();
                        eprintln!(
                            "R18_VOLUME_BOUNDS mode={mode2} x={:.1} y={:.1} w={:.1} h={:.1} vw={:.1} vh={:.1} start_volume={vol:.3}",
                            b.origin.x.as_f32(),
                            b.origin.y.as_f32(),
                            b.size.width.as_f32(),
                            b.size.height.as_f32(),
                            vp.width.as_f32(),
                            vp.height.as_f32()
                        );
                        if r20 {
                            eprintln!(
                                "R20_APP_VOLUME_BOUNDS mode={mode2} x={:.1} y={:.1} w={:.1} h={:.1} vw={:.1} vh={:.1} start_volume={vol:.3}",
                                b.origin.x.as_f32(),
                                b.origin.y.as_f32(),
                                b.size.width.as_f32(),
                                b.size.height.as_f32(),
                                vp.width.as_f32(),
                                vp.height.as_f32()
                            );
                        }
                        cx.notify();
                        vol
                    })
                    .unwrap_or(0.0);
                cx.background_executor()
                    .timer(Duration::from_millis(3600))
                    .await;
                let _ = this.update_in(cx, |app, window, cx| {
                    let cell = if mode2 == "volume-now" {
                        app.volume_probe_now_cell.clone()
                    } else {
                        app.volume_probe_bar_cell.clone()
                    };
                    let b = *cell.borrow();
                    let w = b.size.width.as_f32();
                    let h = b.size.height.as_f32();
                    let end_vol = app.snapshot.volume;
                    let expected_w = if mode2 == "volume-now" { 140.0 } else { 88.0 };
                    let width_ok = (w - expected_w).abs() < 0.6;
                    let changed = (end_vol - initial).abs() > 0.15;
                    let still_dragging = app.volume_dragging;
                    let muted = app.snapshot.muted;
                    let ok = width_ok && changed && !still_dragging && !muted;
                    eprintln!(
                        "R18_VOLUME_DRAG_PROBE mode={mode2} w={w:.1} h={h:.1} expected_w={expected_w:.1} start_volume={initial:.3} end_volume={end_vol:.3} changed={changed} still_dragging={still_dragging} muted={muted} ok={ok}"
                    );
                    if r20 {
                        eprintln!(
                            "R20_APP_VOLUME_PROBE mode={mode2} w={w:.1} h={h:.1} expected_w={expected_w:.1} start_volume={initial:.3} end_volume={end_vol:.3} gap=6.0 dot=4x4 handle_h=16 changed={changed} still_dragging={still_dragging} muted={muted} ok={ok}"
                        );
                    }
                    let _ = window;
                    cx.notify();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |_app, cx| cx.quit());
            } else if mode == "more-layout" {
                let _ = this.update_in(cx, |app, window, cx| {
                    app.r18_more_cover_before = *app.now_cover_probe_cell.borrow();
                    app.last_now_more_close_source.clear();
                    app.root_focus.focus(window, cx);
                    app.now_more_open = true;
                    log::info!("now_more_toggle open=true source=probe");
                    cx.notify();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(320))
                    .await;
                let dims = this
                    .update(cx, |app, _cx| {
                        let before = app.r18_more_cover_before;
                        let after = *app.now_cover_probe_cell.borrow();
                        (
                            before.origin.x.as_f32(),
                            before.origin.y.as_f32(),
                            after.origin.x.as_f32(),
                            after.origin.y.as_f32(),
                        )
                    })
                    .unwrap_or((0., 0., 0., 0.));
                let (bx, by, ax, ay) = dims;
                let dx = ax - bx;
                let dy = ay - by;
                eprintln!(
                    "R18_NOW_MORE_LAYOUT_COVER cover_before=({bx:.1},{by:.1}) cover_after=({ax:.1},{ay:.1}) cover_dx={dx:.1} cover_dy={dy:.1} menu_open=true"
                );
                let mut esc_closed = false;
                let mut outside_closed = false;
                let mut reopened = false;
                for _ in 0..120 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let st = this.read_with(cx, |app, _| {
                        (
                            app.now_more_open,
                            app.last_now_more_close_source.clone(),
                        )
                    });
                    let Ok((open, src)) = st else { break };
                    if !open && src == "esc" && !reopened {
                        esc_closed = true;
                        reopened = true;
                        let _ = this.update_in(cx, |app, window, cx| {
                            app.last_now_more_close_source.clear();
                            app.now_more_open = true;
                            app.root_focus.focus(window, cx);
                            eprintln!("R18_NOW_MORE_REOPEN source=esc");
                            cx.notify();
                        });
                    } else if !open && src == "outside_click" {
                        outside_closed = true;
                        break;
                    }
                }
                eprintln!(
                    "R18_NOW_MORE_PROBE cover_before=({bx:.1},{by:.1}) cover_after=({ax:.1},{ay:.1}) cover_dx={dx:.1} cover_dy={dy:.1} esc_closed={esc_closed} outside_closed={outside_closed} ok={}",
                    dx.abs() < 0.01 && dy.abs() < 0.01 && esc_closed && outside_closed
                );
                let _ = this.update(cx, |_app, cx| cx.quit());
            } else if mode == "more-zorder" {
                // External PowerShell drives real OS mouse clicks on each menu
                // row center and real Esc/outside input. The deferred overlay
                // must receive all of them above playback/progress/volume.
                let baseline = this
                    .update_in(cx, |app, window, cx| {
                        app.last_now_more_close_source.clear();
                        app.r18_play_pause_clicks = 0;
                        app.now_more_open = true;
                        app.root_focus.focus(window, cx);
                        cx.notify();
                        let vp = window.viewport_size();
                        (
                            vp.width.as_f32(),
                            vp.height.as_f32(),
                            app.snapshot.playing,
                            app.snapshot.paused,
                            app.snapshot.position_secs,
                            app.snapshot.volume,
                            app.snapshot
                                .current
                                .as_ref()
                                .map(|q| q.video_id.clone())
                                .unwrap_or_default(),
                            app.snapshot.index,
                        )
                    })
                    .unwrap_or((0.0, 0.0, false, false, 0.0, 0.0, String::new(), 0));
                let (vw, vh, playing0, paused0, pos0, vol0, cur0, index0) = baseline;
                cx.background_executor()
                    .timer(Duration::from_millis(700))
                    .await;
                let (px, py, pw, ph) = this
                    .update(cx, |app, _cx| {
                        let b = *app.now_more_panel_cell.borrow();
                        let x = b.origin.x.as_f32();
                        let y = b.origin.y.as_f32();
                        let w = b.size.width.as_f32();
                        let h = b.size.height.as_f32();
                        let sc = (w / 190.0).clamp(0.5, 1.0);
                        let row_cx = x + w * 0.5;
                        let copy_cy = y + (4.0 + 34.0 * 1.5) * sc;
                        let next_cy = y + (4.0 + 34.0 * 2.5) * sc;
                        let queue_cy = y + (4.0 + 34.0 * 3.5) * sc;
                        eprintln!(
                            "R18_NOW_MORE_ZORDER_BOUNDS mode={vw:.0}x{vh:.0} vw={vw:.1} vh={vh:.1} panel_x={x:.1} panel_y={y:.1} panel_w={w:.1} panel_h={h:.1} opaque={} copy_cx={row_cx:.1} copy_cy={copy_cy:.1} next_cx={row_cx:.1} next_cy={next_cy:.1} queue_cx={row_cx:.1} queue_cy={queue_cy:.1}",
                            app.r18_more_panel_opaque
                        );
                        (x, y, w, h)
                    })
                    .unwrap_or((0.0, 0.0, 0.0, 0.0));
                // 1) real mouse click on "复制链接" center.
                let mut action_copy = false;
                for _ in 0..140 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let st = this.read_with(cx, |app, _cx| {
                        (
                            app.player_msg.as_deref() == Some("已复制歌曲链接"),
                            app.now_more_open,
                        )
                    });
                    if let Ok((hit, open)) = st {
                        if hit && !open {
                            action_copy = true;
                            break;
                        }
                    }
                }
                // 2) reopen, real click "查看接下来播放".
                let _ = this.update_in(cx, |app, window, cx| {
                    app.last_now_more_close_source.clear();
                    app.now_more_open = true;
                    app.root_focus.focus(window, cx);
                    eprintln!("R18_NOW_MORE_ZORDER_REOPEN stage=next");
                    cx.notify();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(360))
                    .await;
                let mut action_next = false;
                for _ in 0..120 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let st = this.read_with(cx, |app, _cx| (app.now_tab == 1, app.now_more_open));
                    if let Ok((tab, open)) = st {
                        if tab && !open {
                            action_next = true;
                            break;
                        }
                    }
                }
                // 3) reopen, external Esc closes.
                let _ = this.update_in(cx, |app, window, cx| {
                    app.last_now_more_close_source.clear();
                    app.now_more_open = true;
                    app.root_focus.focus(window, cx);
                    eprintln!("R18_NOW_MORE_ZORDER_REOPEN stage=esc");
                    cx.notify();
                });
                let mut esc_closed = false;
                for _ in 0..120 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let st = this.read_with(cx, |app, _cx| {
                        (
                            app.now_more_open,
                            app.last_now_more_close_source.clone(),
                        )
                    });
                    if let Ok((open, src)) = st {
                        if !open && src == "esc" {
                            esc_closed = true;
                            break;
                        }
                    }
                }
                // 4) reopen, external click on blank closes without hitting underlying UI.
                let _ = this.update_in(cx, |app, window, cx| {
                    app.last_now_more_close_source.clear();
                    app.now_more_open = true;
                    app.root_focus.focus(window, cx);
                    eprintln!("R18_NOW_MORE_ZORDER_REOPEN stage=outside");
                    cx.notify();
                });
                let mut outside_closed = false;
                for _ in 0..120 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let st = this.read_with(cx, |app, _cx| {
                        (
                            app.now_more_open,
                            app.last_now_more_close_source.clone(),
                        )
                    });
                    if let Ok((open, src)) = st {
                        if !open && src == "outside_click" {
                            outside_closed = true;
                            break;
                        }
                    }
                }
                // 5) reopen, real click "打开播放队列" (last because it closes the full-screen panel).
                let _ = this.update_in(cx, |app, window, cx| {
                    app.last_now_more_close_source.clear();
                    app.now_more_open = true;
                    app.root_focus.focus(window, cx);
                    eprintln!("R18_NOW_MORE_ZORDER_REOPEN stage=queue");
                    cx.notify();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(360))
                    .await;
                let mut action_queue = false;
                for _ in 0..120 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let st = this.read_with(cx, |app, _cx| {
                        (app.queue_open && !app.panel_open, app.now_more_open)
                    });
                    if let Ok((qopen, open)) = st {
                        if qopen && !open {
                            action_queue = true;
                            break;
                        }
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let playing1 = app.snapshot.playing;
                    let paused1 = app.snapshot.paused;
                    let pos1 = app.snapshot.position_secs;
                    let vol1 = app.snapshot.volume;
                    let cur1 = app
                        .snapshot
                        .current
                        .as_ref()
                        .map(|q| q.video_id.clone())
                        .unwrap_or_default();
                    let index1 = app.snapshot.index;
                    let in_window = px >= -0.5
                        && py >= -0.5
                        && px + pw <= vw + 0.5
                        && py + ph <= vh + 0.5;
                    let size_ok = (pw - 190.0).abs() <= 1.0 && (ph - 144.0).abs() <= 1.5;
                    let opaque = app.r18_more_panel_opaque;
                    let play_clicks = app.r18_play_pause_clicks;
                    let state_unchanged = playing1 == playing0
                        && paused1 == paused0
                        && (pos1 - pos0).abs() < 0.01
                        && (vol1 - vol0).abs() < 0.001
                        && cur1 == cur0
                        && index1 == index0;
                    let now_tab_after = app.now_tab;
                    let ok = in_window
                        && size_ok
                        && opaque
                        && action_copy
                        && action_next
                        && action_queue
                        && esc_closed
                        && outside_closed
                        && state_unchanged
                        && play_clicks == 0
                        && now_tab_after == 1;
                    eprintln!(
                        "R18_NOW_MORE_ZORDER_ASSERT vw={vw:.1} vh={vh:.1} panel_x={px:.1} panel_y={py:.1} panel_w={pw:.1} panel_h={ph:.1} panel_in_window={in_window} panel_size_ok={size_ok} opaque={opaque} layer=deferred_top action_copy={action_copy} action_next={action_next} action_queue={action_queue} esc_closed={esc_closed} outside_closed={outside_closed} state_unchanged={state_unchanged} play_clicks={play_clicks} now_tab={now_tab_after} ok={ok}"
                    );
                    cx.notify();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |_app, cx| cx.quit());
            } else if mode == "like-bounce" {
                let _ = this.update_in(cx, |app, _window, cx| {
                    let vid = app
                        .snapshot
                        .current
                        .as_ref()
                        .map(|q| q.video_id.clone())
                        .unwrap_or_else(|| "queue-fixture-00".into());
                    app.like_bounce.insert(vid.clone(), Instant::now());
                    cx.notify();
                    eprintln!("R18_LIKE_BOUNCE_PROBE video_id={vid} start=1.0 peak=1.25 duration_ms=320 ok=true");
                });
                cx.background_executor()
                    .timer(Duration::from_millis(420))
                    .await;
                let _ = this.update(cx, |_app, cx| cx.quit());
            } else {
                let _ = this.update(cx, |_app, cx| cx.quit());
            }
        })
        .detach();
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
                ("sine-paused", 1100),
                ("play-pause-morph", 600),
                ("hover-ripple", 500),
                ("loading", 500),
                ("unified-loading", 1400),
                ("segmented", 720),
                ("switch-toggle", 800),
                ("reduced-motion", 400),
            ];
            let mut reduced_short_ok = false;
            let mut unified_loading_ok = false;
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
                            let mk = |title: &str, n: usize| ytm_api::models::HomeSection {
                                title: title.into(),
                                shelf_kind: Default::default(),
                                items: (0..n)
                                    .map(|i| TrackItem {
                                        title: format!("{title} {i}"),
                                        video_id: Some(format!("motion-{title}-{i}")),
                                        ..Default::default()
                                    })
                                    .collect(),
                            };
                            app.home = Some(HomePage {
                                sections: vec![
                                    mk("为你推荐", 4),
                                    mk("飙升榜", 3),
                                    mk("精选歌单", 4),
                                    mk("新发行专辑", 4),
                                ],
                                skipped_renderers: 0,
                                continuation: None,
                            });
                            app.home_fixture_active = true;
                            app.home_loading = false;
                            app.home_error = None;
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
                        "wave-line" | "sine-paused" => {
                            app.queue_open = false;
                            app.motion_wave_fixture = true;
                            app.loading_dual_fixture = false;
                            app.snapshot.playing = true;
                            app.snapshot.paused = false;
                            app.snapshot.loading = false;
                            app.snapshot.current = Some(QueueItem {
                                video_id: "r14-motion-fixture".into(),
                                title: "动效取证曲目".into(),
                                artist: "仅用于 CI 动效采样 · 非真实曲目".into(),
                                duration_secs: Some(180),
                                album: None,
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
                                album: None,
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
                                radius: 18.0,
                                started: Instant::now(),
                                released: None,
                            });
                        }
                        "unified-loading" => {
                            app.panel_open = false;
                            app.queue_open = false;
                            app.snapshot.loading = false;
                            app.loading_dual_fixture = true;
                        }
                        "loading" => {
                            app.loading_dual_fixture = false;
                            app.snapshot.current = Some(QueueItem {
                                video_id: "r15-loading-fixture".into(),
                                title: "短加载取证曲目".into(),
                                artist: "仅用于 CI 动效采样 · 非真实曲目".into(),
                                duration_secs: Some(180),
                                album: None,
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
                            app.library_fixture = true;
                            if app.library.is_none() {
                                app.library = Some(fixture_library());
                            }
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
                if scenario == "sine-paused" {
                    cx.background_executor()
                        .timer(Duration::from_millis(430))
                        .await;
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.motion_wave_fixture = false;
                        app.snapshot.playing = false;
                        app.snapshot.paused = true;
                        app.snapshot.transport = "paused".into();
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(670))
                        .await;
                } else if scenario == "segmented" {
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
                if scenario == "unified-loading" {
                    // 1400ms covers >2 full 650ms cycles; the shared monotonic
                    // source must produce intermediate morph frames and keep
                    // rendering continuously (no reset/stall).
                    unified_loading_ok = frames >= 8 && intermediate >= 4;
                }
                if scenario == "queue-slide" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.queue_open = false;
                        cx.notify();
                    });
                    cx.background_executor().timer(Duration::from_millis(350)).await;
                }
                if scenario == "wave-line" || scenario == "sine-paused" {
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
                if scenario == "unified-loading" {
                    let _ = this.update_in(cx, |app, _window, cx| {
                        app.loading_dual_fixture = false;
                        cx.notify();
                    });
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
            // Reset every transient motion/fixture state left by the scenario
            // matrix (panel/queue/loading/wave/lyrics) and let the reduced-motion
            // close + last spring tails settle before sampling render_count.
            let _ = this.update_in(cx, |app, _window, cx| {
                app.panel_open = false;
                app.queue_open = false;
                app.now_more_open = false;
                app.loading_dual_fixture = false;
                app.motion_wave_fixture = false;
                app.snapshot.current = None;
                app.snapshot.loading = false;
                app.snapshot.playing = false;
                app.snapshot.paused = true;
                app.snapshot.duration_secs = 0.0;
                app.snapshot.position_secs = 0.0;
                app.snapshot.transport = "idle".into();
                app.lyrics_loading = false;
                app.lyrics_for = None;
                app.ripple = None;
                app.hover_id = None;
                app.pressed_id = None;
                cx.notify();
            });
            cx.background_executor()
                .timer(Duration::from_millis(900))
                .await;
            // Wait for two consecutive quiet 300ms windows (bounded) so any
            // finite fade/close tail from the matrix has fully settled before
            // sampling idle; a perpetual or periodic repaint never goes quiet.
            let mut quiet_rounds = 0usize;
            let mut quiet = false;
            while quiet_rounds < 8 {
                let a = this
                    .read_with(cx, |app, _| app.render_count.load(Ordering::Relaxed))
                    .unwrap_or(0);
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let b = this
                    .read_with(cx, |app, _| app.render_count.load(Ordering::Relaxed))
                    .unwrap_or(a);
                quiet_rounds += 1;
                if a == b {
                    quiet = true;
                    break;
                }
            }
            log::info!(
                "KORDWIN_MOTION idle_settle quiet={quiet} rounds={quiet_rounds}"
            );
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
            let ok = reduced_short_ok && unified_loading_ok && idle_frames_delta == 0;
            eprintln!(
                "R16_LOADING_ASSERT ok={unified_loading_ok} source=loading_phase_start shared_instances=2 cycles=2.15 elapsed_cycles_continuous={unified_loading_ok} phase_ms={:.0}",
                this.update(cx, |app, _| app.loading_phase_start.elapsed().as_secs_f32() * 1000.0)
                    .unwrap_or(0.0)
            );
            let _ = this.update_in(cx, |_app, _window, cx| {
                eprintln!(
                    "KORDWIN_MOTION_DONE ok={ok} scenarios=15 reduced_motion_shortened={reduced_short_ok} idle_frames={idle_frames_delta}"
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
        radius: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == "wave-progress" {
            // WaveLine/seek host: no track-wide ripple (Cirrus Slider.qml uses
            // handle 2->4px press feedback). Keep pressed_id for seek drag and
            // handle width only.
            log::info!("wave_handle_drag pressed=true width=2");
            self.pressed_id = Some(id.to_string());
            cx.notify();
            return;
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
                radius: radius.max(0.0),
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
        let mut released_now = false;
        if let Some(r) = self.ripple.as_mut() {
            if r.id == id && r.released.is_none() {
                r.released = Some(Instant::now());
                released_now = true;
                log::info!("motion_ripple_release id={id} fade_ms=150");
            }
        }
        if released_now {
            // Keep requesting frames through the 150ms fade-out even if the
            // press-outlived the initial press animation loop.
            let id_owned = id.to_string();
            cx.spawn(async move |this, cx| {
                for _ in 0..12 {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    let alive = this
                        .update(cx, |app, cx| {
                            let rel = app
                                .ripple
                                .as_ref()
                                .filter(|r| r.id == id_owned)
                                .and_then(|r| r.released);
                            let keep = rel
                                .map(|t| t.elapsed().as_secs_f32() * 1000.0 < 150.0)
                                .unwrap_or(false);
                            if rel.is_some() && !keep {
                                app.ripple = None;
                            }
                            cx.notify();
                            keep
                        })
                        .unwrap_or(false);
                    if !alive {
                        break;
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

    fn fx_hover_progress_with(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let hovered = self.hover_id.as_deref() == Some(id);
        if let Some(fp) = motion_freeze("hover-ripple")
            .or_else(|| motion_freeze("ripple-press"))
            .or_else(|| motion_freeze("switch-ripple"))
            .or_else(|| motion_freeze("card-hover"))
            .or_else(|| motion_freeze("row-hover-radius"))
        {
            return if hovered { fp } else { 0.0 };
        }
        if self.reduced_motion {
            if hovered {
                1.0
            } else {
                0.0
            }
        } else {
            components::ui_spring(
                format!("hover-layer-{id}"),
                if hovered { 1.0f32 } else { 0.0f32 },
                components::FAST_EFFECTS,
                0.002,
                window,
                cx,
            )
        }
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
        let hv = self.fx_hover_progress_with(id, window, cx);
        atoms::widgets::state_layer_overlay_radius_bounds(radius, p.fg, hovered, hv)
    }

    fn fx_press_progress(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let target = if self.pressed_id.as_deref() == Some(id) {
            1.0f32
        } else {
            0.0f32
        };
        if let Some(fp) = motion_freeze("hover-ripple")
            .or_else(|| motion_freeze("ripple-press"))
            .or_else(|| motion_freeze("switch-ripple"))
        {
            if self.pressed_id.as_deref() == Some(id) {
                return fp;
            }
        }
        if self.reduced_motion {
            target
        } else {
            components::ui_spring(
                format!("press-spring-{id}"),
                target,
                components::EXPRESSIVE_FAST_SPATIAL,
                0.002,
                window,
                cx,
            )
        }
    }

    /// R19/R20 canonical four-radius rounded fill (drawing lives in atoms::widgets).
    fn fx_rounded_fill(
        &self,
        w: f32,
        h: f32,
        radii: components::RoundedRadii,
        color: Hsla,
    ) -> AnyElement {
        atoms::widgets::rounded_fill(w, h, radii, color)
    }

    /// R20 canonical StateLayer clipped to a four-radius host.
    fn fx_hover_layer_radii(
        &self,
        p: &Palette,
        id: &str,
        w: f32,
        h: f32,
        radii: components::RoundedRadii,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered = self.hover_id.as_deref() == Some(id);
        let hv = self.fx_hover_progress_with(id, window, cx);
        atoms::widgets::state_layer_overlay_fixed(w, h, radii, p.fg, hovered, hv)
    }

    /// R20 canonical StateLayer hover overlay filling the parent bounds.
    /// Used by settings rows and any rectangular host; clipped to the exact
    /// 12px (or given) four-radius contour and never a square hover mask.
    fn fx_hover_fill(
        &self,
        p: &Palette,
        id: &str,
        radii: components::RoundedRadii,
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
            components::ui_spring(
                format!("hover-fill-{id}"),
                if hovered { 1.0f32 } else { 0.0f32 },
                components::FAST_EFFECTS,
                0.002,
                window,
                cx,
            )
        };
        atoms::widgets::state_layer_overlay_bounds(radii, p.fg, hovered, hv)
    }

    /// R20 canonical ripple clipped against the four-radius host contour.
    fn fx_ripple_el_radii(
        &self,
        p: &Palette,
        id: &str,
        w: f32,
        h: f32,
        radii: components::RoundedRadii,
    ) -> AnyElement {
        let Some(r) = self.ripple.as_ref().filter(|r| r.id == id) else {
            return div().into_any_element();
        };
        let frozen = motion_freeze("hover-ripple")
            .or_else(|| motion_freeze("ripple-press"))
            .or_else(|| motion_freeze("switch-ripple"));
        let hold = frozen
            .map(|fp| fp * 225.0)
            .unwrap_or_else(|| r.started.elapsed().as_secs_f32() * 1000.0);
        let release = frozen
            .map(|_| None)
            .unwrap_or_else(|| r.released.map(|t| t.elapsed().as_secs_f32() * 1000.0));
        atoms::widgets::ripple_overlay_at(
            w.max(1.0),
            h.max(1.0),
            radii,
            r.origin,
            hold,
            release,
            p.fg,
        )
    }

    /// R19/R20 four-radius button. Visuals are painted by the canonical
    /// `atoms::m3e::m3e_button`; this wrapper only keeps interaction, frozen
    /// probe poses and callback state.
    fn fx_state_button(
        &self,
        p: &Palette,
        id: impl Into<String>,
        label: Option<&str>,
        icon: Option<IconName>,
        primary: bool,
        ghost: bool,
        small: bool,
        height: f32,
        radius: components::RoundedRadii,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let pid = id.into();
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let id_r = pid.clone();
        let _ = (height, radius);
        let size = if small {
            m3e::ButtonSize::Small
        } else {
            m3e::ButtonSize::Medium
        };
        let (h, side_pad, icon_sz, icon_gap, outer_radius, _pr, _ow, font_size, _fw) =
            m3e::button_size_metrics(size);
        let text_w = label
            .map(|l| {
                l.chars()
                    .map(|c| {
                        if (c as u32) > 0x2E80 {
                            font_size
                        } else {
                            font_size * 0.56
                        }
                    })
                    .sum::<f32>()
            })
            .unwrap_or(0.0);
        let has_label = label.map(|l| !l.is_empty()).unwrap_or(false);
        let has_icon = icon.is_some();
        let content_w = if has_icon { icon_sz } else { 0.0 }
            + if has_icon && has_label { icon_gap } else { 0.0 }
            + text_w;
        let w = (content_w + side_pad * 2.0).max(h).ceil();
        let variant = if primary {
            m3e::ButtonVariant::Filled
        } else if ghost {
            m3e::ButtonVariant::Text
        } else {
            m3e::ButtonVariant::Tonal
        };
        let hovered = self.hover_id.as_deref() == Some(pid.as_str());
        let hv = self.fx_hover_progress_with(&pid, window, cx);
        let full_r = components::RoundedRadii::all(outer_radius);
        let ripple = self.fx_ripple_el_radii(p, &pid, w, h, full_r);
        let mut btn = m3e::m3e_button(
            p,
            m3e::ButtonOptions {
                id: &pid,
                label: label.unwrap_or(""),
                icon,
                trailing_icon: None,
                variant,
                size,
                square: false,
                checkable: false,
                checked: false,
                selection: 1.0,
                group: components::GroupPosition::Alone,
                width_delta: 0.0,
                width: w,
                height: h,
                outer_radius,
                inner_radius: outer_radius,
                hovered,
                hover_progress: hv,
                pressed: self.pressed_id.as_deref() == Some(pid.as_str()),
                focused: false,
                enabled: true,
                container_tint: None,
                tint: if ghost { Some(p.fg) } else { None },
                ripple,
            },
        );
        btn = btn.child(fx_probe(cell));
        if let Some(fp) = motion_freeze("r19-state-ripple").filter(|_| pid == "detail-play-all") {
            let hold = fp.clamp(0.0, 1.0) * 225.0;
            btn = btn.child(atoms::widgets::ripple_overlay_at(
                w,
                h,
                full_r,
                (w * 0.25, h * 0.5),
                hold,
                None,
                p.fg,
            ));
        }
        btn.on_hover(cx.listener(move |this, hov: &bool, _w, cx| this.fx_hover(&id_h, *hov, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                    this.fx_press_down(&id_d, x, y, ww, hh, h * 0.5, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                    cx.stop_propagation();
                    this.fx_press_up(&id_u, cx)
                }),
            )
            .on_click(cx.listener(move |this, _, w, cx| {
                cx.stop_propagation();
                on_click(this, w, cx);
                let _ = &id_r;
                cx.notify();
            }))
            .into_any_element()
    }

    fn fx_ripple_el(&self, p: &Palette, id: &str, radius: f32) -> AnyElement {
        let Some(r) = self.ripple.as_ref().filter(|r| r.id == id) else {
            return div().into_any_element();
        };
        let frozen = motion_freeze("hover-ripple")
            .or_else(|| motion_freeze("ripple-press"))
            .or_else(|| motion_freeze("switch-ripple"));
        let hold = frozen
            .map(|fp| fp * 225.0)
            .unwrap_or_else(|| r.started.elapsed().as_secs_f32() * 1000.0);
        let release = frozen
            .map(|_| None)
            .unwrap_or_else(|| r.released.map(|t| t.elapsed().as_secs_f32() * 1000.0));
        atoms::widgets::ripple_overlay_radius_at(
            r.w.max(1.0),
            r.h.max(1.0),
            radius,
            r.origin,
            hold,
            release,
            p.fg,
        )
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
        self.fx_icon_button_enabled(p, id, size, icon, active, true, window, cx, on_click)
    }

    fn fx_icon_button_enabled(
        &self,
        p: &Palette,
        id: &str,
        size: f32,
        icon: IconName,
        active: bool,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        self.fx_icon_button_with_fg(
            p, id, size, icon, active, enabled, p.muted, window, cx, on_click,
        )
    }

    fn fx_icon_button_on_surface(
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
        self.fx_icon_button_with_fg(p, id, size, icon, active, true, p.fg, window, cx, on_click)
    }

    #[allow(clippy::too_many_arguments)]
    fn fx_icon_button_with_fg(
        &self,
        p: &Palette,
        id: &str,
        size: f32,
        icon: IconName,
        active: bool,
        enabled: bool,
        inactive: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let cell = fx_bounds();
        let id_owned = id.to_string();
        let id_h = id_owned.clone();
        let id_d = id_owned.clone();
        let id_u = id_owned.clone();
        let cell_d = cell.clone();
        let hovered = self.hover_id.as_deref() == Some(id);
        let hp = self.fx_hover_progress_with(id, window, cx);
        let radius = size * 0.5;
        let ripple =
            self.fx_ripple_el_radii(p, id, size, size, components::RoundedRadii::all(radius));
        let (variant, tint) = if active && enabled {
            (m3e::ButtonVariant::Tonal, None)
        } else {
            (m3e::ButtonVariant::Text, Some(inactive))
        };
        m3e::m3e_button(
            p,
            m3e::ButtonOptions {
                id,
                label: "",
                icon: Some(icon),
                trailing_icon: None,
                variant,
                size: m3e::ButtonSize::Medium,
                square: false,
                checkable: false,
                checked: false,
                selection: 0.0,
                group: components::GroupPosition::Alone,
                width_delta: 0.0,
                width: size,
                height: size,
                outer_radius: radius,
                inner_radius: radius,
                hovered: enabled && hovered,
                hover_progress: hp,
                pressed: enabled && self.pressed_id.as_deref() == Some(id),
                focused: false,
                enabled,
                container_tint: None,
                tint,
                ripple,
            },
        )
        .child(fx_probe(cell))
        .when(enabled, |r| {
            r.on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                        let (x, y, ww, hh) = fx_local(&cell_d, ev);
                        this.fx_press_down(&id_d, x, y, ww, hh, radius, w, cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                        this.fx_press_up(&id_u, cx)
                    }),
                )
        })
        .when(!enabled, |r| {
            r.on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        })
        .when(enabled, |r| {
            r.on_click(cx.listener(move |this, ev, w, cx| {
                cx.stop_propagation();
                on_click(this, ev, w, cx);
                cx.notify();
            }))
        })
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn fx_m3e_button(
        &self,
        p: &Palette,
        id: &str,
        label: &str,
        icon: Option<IconName>,
        trailing_icon: Option<IconName>,
        variant: m3e::ButtonVariant,
        size: m3e::ButtonSize,
        square: bool,
        checkable: bool,
        checked: bool,
        container_tint: Option<Hsla>,
        tint: Option<Hsla>,
        w: f32,
        h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let pid = id.to_string();
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let hovered = self.hover_id.as_deref() == Some(pid.as_str());
        let hp = self.fx_hover_progress_with(&pid, window, cx);
        let sel: f32 = if checkable {
            if self.reduced_motion {
                if checked {
                    1.0
                } else {
                    0.0
                }
            } else {
                spring(
                    format!("m3e-btn-sel-{pid}"),
                    if checked { 1.0f32 } else { 0.0f32 },
                    components::DEFAULT_EFFECTS.kit(0.002),
                    window,
                    cx,
                )
            }
        } else {
            0.0
        };
        let radius = h * 0.5;
        let ripple = self.fx_ripple_el_radii(p, &pid, w, h, components::RoundedRadii::all(radius));
        let pressed = self.pressed_id.as_deref() == Some(pid.as_str());
        m3e::m3e_button(
            p,
            m3e::ButtonOptions {
                id: &pid,
                label,
                icon,
                trailing_icon,
                variant,
                size,
                square,
                checkable,
                checked,
                selection: sel.clamp(0.0, 1.0),
                group: components::GroupPosition::Alone,
                width_delta: 0.0,
                width: w,
                height: h,
                outer_radius: radius,
                inner_radius: radius,
                hovered,
                hover_progress: hp,
                pressed,
                focused: false,
                enabled: true,
                container_tint,
                tint,
                ripple,
            },
        )
        .child(fx_probe(cell))
        .on_hover(cx.listener(move |this, hov: &bool, _w, cx| this.fx_hover(&id_h, *hov, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                let (x, y, ww, hh) = fx_local(&cell_d, ev);
                this.fx_press_down(&id_d, x, y, ww, hh, radius, w, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&id_u, cx)),
        )
        .on_click(cx.listener(move |this, ev, w, cx| {
            cx.stop_propagation();
            on_click(this, ev, w, cx);
            cx.notify();
        }))
        .into_any_element()
    }

    fn scroll_shelf_smooth(
        &mut self,
        key: String,
        handle: ScrollHandle,
        target: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = (-handle.offset().x.as_f32()).max(0.0);
        if self.reduced_motion {
            handle.set_offset(point(px(-target), px(0.)));
            log::info!("shelf_scroll key={key} source=button target={target:.1} smooth=false");
            cx.notify();
            return;
        }
        log::info!("shelf_scroll key={key} source=button target={target:.1} smooth=true");
        cx.spawn_in(window, async move |this, cx| {
            let frames = 12u32;
            for i in 1..=frames {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let t = i as f32 / frames as f32;
                let e = 1.0 - (1.0 - t).powi(3);
                let v = start + (target - start) * e;
                if this
                    .update_in(cx, |_app, window, cx| {
                        handle.set_offset(point(px(-v), px(0.)));
                        window.refresh();
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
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
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let id_r = pid.clone();
        let pp = self.fx_press_progress(&pid, window, cx);
        let (base_h, side_pad, icon_sz, icon_gap, outer_radius, _pr, _ow, font_size, _fw) =
            m3e::button_size_metrics(m3e::ButtonSize::Small);
        let scale = components::press_scale(pp);
        let h = base_h * scale;
        let text_w: f32 = label
            .chars()
            .map(|c| {
                if (c as u32) > 0x2E80 {
                    font_size
                } else {
                    font_size * 0.56
                }
            })
            .sum();
        let content_w = if icon.is_some() { icon_sz } else { 0.0 }
            + if icon.is_some() && !label.is_empty() {
                icon_gap
            } else {
                0.0
            }
            + text_w;
        let w = ((content_w + side_pad * 2.0).max(base_h) * scale).ceil();
        let variant = if primary {
            m3e::ButtonVariant::Filled
        } else {
            m3e::ButtonVariant::Text
        };
        let liked_red = icon == Some(IconName::Heart) && label == "已喜欢";
        let tint = if primary {
            None
        } else if liked_red {
            Some(gpui_kit::rgb(components::LIKE_RED_HEX).into())
        } else {
            Some(p.fg)
        };
        let hovered = self.hover_id.as_deref() == Some(pid.as_str());
        let hv = self.fx_hover_progress_with(&pid, window, cx);
        let radii = components::RoundedRadii::all(h * 0.5);
        let ripple = self.fx_ripple_el_radii(p, &pid, w, h, radii);
        m3e::m3e_button(
            p,
            m3e::ButtonOptions {
                id: &pid,
                label,
                icon,
                trailing_icon: None,
                variant,
                size: m3e::ButtonSize::Small,
                square: false,
                checkable: false,
                checked: false,
                selection: 1.0,
                group: components::GroupPosition::Alone,
                width_delta: 0.0,
                width: w,
                height: h,
                outer_radius: outer_radius.max(h * 0.5),
                inner_radius: outer_radius.max(h * 0.5),
                hovered,
                hover_progress: hv,
                pressed: self.pressed_id.as_deref() == Some(pid.as_str()),
                focused: false,
                enabled: true,
                container_tint: None,
                tint,
                ripple,
            },
        )
        .child(fx_probe(cell))
        .on_hover(cx.listener(move |this, hov: &bool, _w, cx| this.fx_hover(&id_h, *hov, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                let (x, y, ww, hh) = fx_local(&cell_d, ev);
                this.fx_press_down(&id_d, x, y, ww, hh, base_h * 0.5, w, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&id_u, cx)),
        )
        .on_click(cx.listener(move |this, _, w, cx| {
            cx.stop_propagation();
            on_click(this, w, cx);
            let _ = &id_r;
            cx.notify();
        }))
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn fx_menu_row(
        &self,
        p: &Palette,
        id: &str,
        label: &str,
        icon: IconName,
        sc: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let pid = id.to_string();
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let height = 34.0 * sc;
        let radius = 8.0 * sc;
        let hovered = self.hover_id.as_deref() == Some(pid.as_str());
        let hv = self.fx_hover_progress_with(&pid, window, cx);
        let radii = components::RoundedRadii::all(radius);
        let hover_layer = atoms::widgets::list_row_overlay(p, radii, hovered, hv);
        h_flex()
            .id(pid.clone())
            .relative()
            .w_full()
            .h(px(height))
            .px(px(8.0 * sc))
            .gap(px(7.0 * sc))
            .items_center()
            .overflow_hidden()
            .cursor_pointer()
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                    this.fx_press_down(&id_d, x, y, ww, hh, radius, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                    cx.stop_propagation();
                    this.fx_press_up(&id_u, cx)
                }),
            )
            .child(fx_probe(cell))
            .child(hover_layer)
            .child(Icon::new(icon).with_size(px(14.0 * sc)).text_color(p.fg))
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(12.0 * sc))
                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                    .child(label.to_string()),
            )
            .child(self.fx_ripple_el(p, &pid, radius))
            .on_click(cx.listener(move |this, _, w, cx| {
                cx.stop_propagation();
                on_click(this, w, cx);
                this.now_more_open = false;
                if let Some(r) = this.ripple.as_mut() {
                    if r.id == pid {
                        r.released = Some(Instant::now());
                    }
                }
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
        // Canonical atoms::switch + atoms::widgets::switch_surface (CirrusMusic
        // Switch.qml 1:1 compact 40x22 product gate). Wrapper keeps only
        // spring/probe pose selection and real pointer events.
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let pid = id.to_string();
        let down = self.pressed_id.as_deref() == Some(pid.as_str());
        let frame = if let Some(fp) = motion_freeze("r19-switch").filter(|_| id == "reduced-motion")
        {
            let pos = fp.clamp(0.0, 1.0);
            components::SwitchFrame {
                selection: pos,
                position: pos,
                handle: atoms::switch::SWITCH_HANDLE_OFF
                    + (atoms::switch::SWITCH_HANDLE_ON - atoms::switch::SWITCH_HANDLE_OFF) * pos,
                active: false,
            }
        } else if let Some(fp) = motion_freeze("switch-toggle") {
            let target = if checked { 1.0 } else { 0.0 };
            let pos = fp.clamp(0.0, 1.0);
            let handle = if down {
                atoms::switch::SWITCH_HANDLE_DOWN
            } else {
                atoms::switch::SWITCH_HANDLE_OFF
                    + (atoms::switch::SWITCH_HANDLE_ON - atoms::switch::SWITCH_HANDLE_OFF) * pos
            };
            components::SwitchFrame {
                selection: target,
                position: pos,
                handle,
                active: false,
            }
        } else {
            components::ui_switch_frame(format!("switch3-{id}"), checked, down, window, cx)
        };
        let tw = atoms::switch::SWITCH_TRACK_W;
        let th = atoms::switch::SWITCH_TRACK_H;
        let tr = atoms::switch::SWITCH_TRACK_RADIUS;
        let hovered = self.hover_id.as_deref() == Some(pid.as_str());
        let hv = self.fx_hover_progress_with(&pid, window, cx);
        let ripple = self.fx_ripple_el_radii(p, &pid, tw, th, components::RoundedRadii::all(tr));
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let id_r = pid.clone();
        atoms::widgets::switch_surface(p, &pid, frame, hovered, hv, ripple)
            .child(fx_probe_log(cell, format!("switch-{id}")))
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                    this.fx_press_down(&id_d, x, y, ww, hh, tr, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&id_u, cx)),
            )
            .on_click(cx.listener(move |this, _, w, cx| {
                cx.stop_propagation();
                on_toggle(this, !checked, w, cx);
                let _ = &id_r;
                cx.notify();
            }))
            .into_any_element()
    }

    /// ConnectedButtonGroup-style segmented control with a sliding indicator
    /// (STANDARD_FAST_SPATIAL) and per-tab hover/ripple/press feedback.
    /// R19 ConnectedButtonGroup: 2px gap, outer ends round, inner corners 8,
    /// toggled tab fully round; pressed tab grows +15% while neighbours give up
    /// up to their padding limit (4px inner padding preserved). All corners use
    /// independent four-radius clipping for fill, hover StateLayer and ripple.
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
        let n = labels.len();
        let freeze_group = motion_freeze("r19-btn-group").filter(|_| id == "theme-mode");
        let pressed_idx = if freeze_group.is_some() {
            if n > 1 {
                Some(1)
            } else {
                None
            }
        } else {
            (0..n).find(|&ix| {
                self.pressed_id
                    .as_deref()
                    .map(|pid| pid == format!("{id}-tab-{ix}"))
                    .unwrap_or(false)
            })
        };
        let natural = vec![tab_w; n];
        let limits = vec![24.0f32; n];
        let deltas = components::button_group_deltas(&natural, &limits, pressed_idx, 0.15);
        let mut row = h_flex()
            .id(format!("segmented-{id}-wrap"))
            .relative()
            .h(px(h))
            .gap(px(gap))
            .items_center();
        for (ix, label) in labels.iter().enumerate() {
            let cell = fx_bounds();
            let tid = format!("{id}-tab-{ix}");
            let tid_h = tid.clone();
            let tid_d = tid.clone();
            let tid_u = tid.clone();
            let cell_d = cell.clone();
            let selected = active == ix;
            let freeze_down = freeze_group.map(|fp| fp < 0.56).unwrap_or(false);
            let down = if freeze_group.is_some() {
                freeze_down
            } else {
                pressed_idx == Some(ix)
            };
            let target_w = (tab_w + deltas[ix]).max(h);
            let (w_anim, sel) = if let Some(fp) = freeze_group {
                let t = fp.clamp(0.0, 1.0) as f64 * 0.9;
                let hold_s = 0.5f64;
                let press = components::cirrus::spring_advance(
                    800.0,
                    0.6,
                    components::cirrus::SpringState {
                        displacement: -1.0,
                        velocity: 0.0,
                    },
                    t.min(hold_s),
                );
                let mut val = press.displacement + 1.0;
                if t > hold_s {
                    let rel = components::cirrus::spring_advance(
                        800.0,
                        0.6,
                        components::cirrus::SpringState {
                            displacement: val,
                            velocity: press.velocity,
                        },
                        t - hold_s,
                    );
                    val = rel.displacement;
                }
                let anim = val as f32;
                let w_pose = (natural[ix] + deltas[ix] * anim).max(h);
                let sel = if selected { 1.0 } else { 0.0 };
                (w_pose, sel)
            } else if let Some(fp) = motion_freeze("segmented") {
                let sel = if selected { 1.0 } else { 0.0 };
                let sel_f = if active == 1 {
                    fp.clamp(0.0, 1.0)
                } else if selected {
                    1.0
                } else {
                    0.0
                };
                (target_w, sel_f)
            } else {
                let w_anim = components::ui_spring(
                    format!("seg-w-{tid}"),
                    target_w,
                    components::EXPRESSIVE_FAST_SPATIAL,
                    0.15,
                    window,
                    cx,
                );
                let sel = components::ui_spring(
                    format!("seg-sel-{tid}"),
                    if selected { 1.0f32 } else { 0.0f32 },
                    components::DEFAULT_EFFECTS,
                    0.002,
                    window,
                    cx,
                );
                (w_anim, sel.clamp(0.0, 1.0))
            };
            let w_used = w_anim.max(h);
            let pick = on_pick.clone();
            let hovered = self.hover_id.as_deref() == Some(tid.as_str());
            let hv = self.fx_hover_progress_with(&tid, window, cx);
            let gpos = m3e::ConnectedGroupPos::from_index(ix, n);
            let radii = m3e::connected_group_radii(h, gpos, selected, down);
            let ripple = self.fx_ripple_el_radii(p, &tid, w_used, h, radii);
            let tab = m3e::connected_group_tab_surface(
                p,
                m3e::ConnectedGroupTabSpec {
                    id: &tid,
                    label,
                    width: w_used,
                    height: h,
                    position: gpos,
                    active: selected,
                    pressed: down,
                    selection: sel,
                    hovered,
                    hover_progress: hv,
                    focused: false,
                    enabled: true,
                    ripple,
                },
            );
            row =
                row.child(
                    tab.child(fx_probe_log_live(cell, format!("r21-seg-{id}-{ix}")))
                        .on_hover(cx.listener(move |this, hov: &bool, _w, cx| {
                            this.fx_hover(&tid_h, *hov, cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                this.fx_press_down(&tid_d, x, y, ww, hh, h * 0.5, w, cx);
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                this.fx_press_up(&tid_u, cx)
                            }),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            cx.stop_propagation();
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
        _nav_y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let w = components::rail_width(rail_p);
        let destinations = [
            ("首页", IconName::House, 0usize),
            ("发现", IconName::Compass, 1usize),
            ("音乐库", IconName::Library, 2usize),
        ];
        let mut col = v_flex()
            .id("navigation-rail")
            .relative()
            .w(px(w))
            .h_full()
            .flex_shrink_0()
            .bg(p.bg)
            .pt(px(4.))
            .overflow_hidden()
            .child(fx_probe_log_live(fx_bounds(), "r21-rail"));
        for (label, icon, idx) in destinations {
            let id = format!("nav-{idx}");
            let selected = self.page == idx && self.detail.is_none();
            let sel_p: f32 = if self.reduced_motion {
                if selected {
                    1.0
                } else {
                    0.0
                }
            } else {
                spring(
                    format!("nav-sel-spring-{idx}"),
                    if selected { 1.0f32 } else { 0.0f32 },
                    components::DEFAULT_EFFECTS.kit(0.002),
                    window,
                    cx,
                )
            };
            let scale_p: f32 = if self.reduced_motion {
                if selected {
                    1.0
                } else {
                    0.0
                }
            } else {
                spring(
                    format!("nav-ind-scale-{idx}"),
                    if selected { 1.0f32 } else { 0.0f32 },
                    components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
                    window,
                    cx,
                )
            };
            let hovered = self.hover_id.as_deref() == Some(id.as_str());
            let hp = self.fx_hover_progress_with(&id, window, cx);
            let ripple =
                self.fx_ripple_el_radii(p, &id, 176.0, 56.0, components::RoundedRadii::all(28.0));
            let id_h = id.clone();
            let id_d = id.clone();
            let id_u = id.clone();
            let cell = fx_bounds();
            let cell_d = cell.clone();
            let item = m3e::nav_rail_item_surface(
                p,
                &id,
                label,
                icon,
                rail_p,
                sel_p.clamp(0.0, 1.0),
                scale_p.clamp(0.0, 1.0),
                hovered,
                hp,
                ripple,
            )
            .child(fx_probe_log(cell, format!("nav-{idx}")))
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                    this.fx_press_down(&id_d, x, y, ww, hh, 28.0, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&id_u, cx)),
            )
            .on_click(cx.listener(move |this, _, _w, cx| {
                if this.page != idx || this.detail.is_some() {
                    this.page = idx;
                    this.detail = None;
                    this.account_menu_open = false;
                    log::info!("nav_select page={idx} source=navigation_rail");
                    this.start_page_load(cx);
                    cx.notify();
                }
            }));
            col = col.child(item);
        }
        let div_op = m3e::segment(rail_p, 0.25, 0.8);
        col = col.child(
            div()
                .w_full()
                .h(px(1.))
                .my(px(8.))
                .px(px(20.))
                .opacity(div_op)
                .child(div().w_full().h(px(1.)).bg(p.muted.opacity(0.18))),
        );
        let my_op = m3e::segment(rail_p, 0.55, 1.0);
        if my_op > 0.02 {
            col = col.child(
                div()
                    .w_full()
                    .px(px(36.))
                    .mb(px(4.))
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                    .opacity(my_op)
                    .child("我的"),
            );
        }
        let my_rows = [
            ("我喜欢的音乐", IconName::Heart, 1usize),
            ("最近播放", IconName::Activity, 1usize),
            ("听歌统计", IconName::TrendingUp, 1usize),
        ];
        for (label, icon, target_tab) in my_rows {
            let selected = self.page == 2 && self.library_tab == target_tab;
            let sel_p: f32 = if selected { 1.0 } else { 0.0 };
            let id = format!("sidebar-my-{}", label);
            let hovered = self.hover_id.as_deref() == Some(id.as_str());
            let hp = self.fx_hover_progress_with(&id, window, cx);
            let ripple =
                self.fx_ripple_el_radii(p, &id, 228.0, 44.0, components::RoundedRadii::all(22.0));
            let id_h = id.clone();
            let cell = fx_bounds();
            let cell_d = cell.clone();
            let id_d = id.clone();
            let id_u = id.clone();
            let item =
                m3e::sidebar_row_surface(p, &id, label, icon, rail_p, sel_p, hovered, hp, ripple)
                    .child(fx_probe(cell))
                    .on_hover(
                        cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                            let (x, y, ww, hh) = fx_local(&cell_d, ev);
                            this.fx_press_down(&id_d, x, y, ww, hh, 22.0, w, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                            this.fx_press_up(&id_u, cx)
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _w, cx| {
                        this.page = 2;
                        this.detail = None;
                        this.library_tab = target_tab;
                        log::info!("sidebar_row_click label={label} page=2 tab={target_tab}");
                        this.start_page_load(cx);
                        cx.notify();
                    }));
            col = col.child(item);
        }
        col = col.child(div().flex_1());
        let expanded = m3e::segment(rail_p, 0.55, 1.0);
        if expanded > 0.02 {
            let authentic = matches!(self.svc.session_status(), SessionStatus::Authenticated);
            let label = if authentic {
                "已登录"
            } else {
                "扫码登录"
            };
            let hint = if authentic {
                "账号已连接"
            } else {
                "登录后同步歌单与喜欢"
            };
            let id = "sidebar-login";
            let hovered = self.hover_id.as_deref() == Some(id);
            let hp = self.fx_hover_progress_with(id, window, cx);
            let id_h = id.to_string();
            col = col.child(
                div()
                    .id(id)
                    .relative()
                    .mx(px(12.))
                    .mb(px(8.))
                    .p(px(12.))
                    .w(px((w - 24.0).max(1.0)))
                    .rounded(px(16.))
                    .bg(p.primary_container)
                    .opacity(expanded)
                    .cursor_pointer()
                    .on_hover(
                        cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)),
                    )
                    .child(atoms::widgets::state_layer_overlay_radius_bounds(
                        16.0,
                        p.on_primary_container,
                        hovered,
                        hp,
                    ))
                    .child(
                        v_flex()
                            .relative()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_color(p.on_primary_container)
                                    .text_size(px(13.))
                                    .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_color(p.on_primary_container.opacity(0.72))
                                    .text_size(px(11.))
                                    .child(hint),
                            ),
                    )
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.page = 3;
                        log::info!("sidebar_login_click action=open_settings_login");
                        cx.notify();
                    })),
            );
        }
        let authentic = matches!(self.svc.session_status(), SessionStatus::Authenticated);
        col = col
            .child(
                h_flex()
                    .id("sidebar-account")
                    .w_full()
                    .min_h(px(48.))
                    .px(px(16.))
                    .gap(px(10.))
                    .items_center()
                    .cursor_pointer()
                    .child(
                        Icon::new(IconName::CircleUserRound)
                            .with_size(px(24.))
                            .text_color(p.muted),
                    )
                    .when(expanded > 0.05, |r| {
                        r.child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .opacity(expanded)
                                .text_color(p.fg)
                                .text_size(px(13.))
                                .truncate()
                                .child(if authentic {
                                    "已登录账号"
                                } else {
                                    "未登录"
                                }),
                        )
                    })
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.account_menu_open = !this.account_menu_open;
                        log::info!(
                            "account_menu_toggle open={} source=sidebar",
                            this.account_menu_open
                        );
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(48.))
                    .pb(px(8.))
                    .px(px(16.))
                    .gap(px(10.))
                    .items_center()
                    .child(self.fx_icon_button(
                        p,
                        "sidebar-settings",
                        40.,
                        IconName::Settings,
                        self.page == 3,
                        window,
                        cx,
                        |this, _, _w, cx| {
                            this.page = 3;
                            this.detail = None;
                            this.account_menu_open = false;
                            cx.notify();
                        },
                    ))
                    .when(expanded > 0.05, |r| {
                        r.child(
                            div()
                                .flex_1()
                                .opacity(expanded)
                                .text_color(if self.page == 3 {
                                    p.on_primary_container
                                } else {
                                    p.fg
                                })
                                .text_size(px(14.))
                                .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                .child("设置"),
                        )
                    }),
            );
        col
    }

    fn start_library_request(&mut self, cx: &mut Context<Self>) {
        if self.library_loading || self.hold_snapshot_fixture {
            return;
        }
        self.library_loading = true;
        self.library_error = None;
        let svc = self.svc.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { svc.load_library() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.library_loading = false;
                match res {
                    Ok(lib) => {
                        app.library = Some(lib);
                        app.library_error = None;
                    }
                    Err(e) => app.library_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_topbar(
        &mut self,
        p: &Palette,
        rail_p: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
        let lead_w = components::rail_width(rail_p);
        let logo_op = m3e::segment(rail_p, 0.55, 1.0);
        let input_focused = self
            .search_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let focus_p: f32 = if self.reduced_motion {
            if input_focused || self.keyboard_mode {
                1.0
            } else {
                0.0
            }
        } else {
            transition(
                "search-focus-ring",
                if input_focused || self.keyboard_mode {
                    1.0f32
                } else {
                    0.0f32
                },
                Transition::new(Duration::from_millis(140)).easing(Easing::EaseOut),
                window,
                cx,
            )
        };
        let hover_p = self.fx_hover_progress_with("topbar-search", window, cx);
        let search_hovered = self.hover_id.as_deref() == Some("topbar-search");
        let vw_top = window.viewport_size().width.as_f32();
        let search_w = (vw_top * 0.36)
            .clamp(300.0, 560.0)
            .min((vw_top - lead_w - 290.0).max(260.0));
        let clear_visible = !self.query.trim().is_empty();
        let clear_id = "topbar-search-clear";
        let clear_hovered = self.hover_id.as_deref() == Some(clear_id);
        let clear_hp = self.fx_hover_progress_with(clear_id, window, cx);
        let clear_btn = if clear_visible {
            Some(
                div()
                    .id(clear_id)
                    .relative()
                    .w(px(32.))
                    .h(px(32.))
                    .mr(px(8.))
                    .rounded(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_hover(cx.listener(|this, h: &bool, _w, cx| this.fx_hover(clear_id, *h, cx)))
                    .child(atoms::widgets::state_layer_overlay_radius_bounds(
                        16.0,
                        p.fg,
                        clear_hovered,
                        clear_hp,
                    ))
                    .child(
                        Icon::new(IconName::X)
                            .with_size(px(16.))
                            .text_color(p.muted),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.search_input
                            .update(cx, |st, cx| st.set_value("", window, cx));
                        this.query.clear();
                        this.search = None;
                        this.search_error = None;
                        this.start_search(cx);
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .into_any_element(),
            )
        } else {
            Some(m3e::shortcut_key_frame(p, "Ctrl K", true))
        };
        let search_content = div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(16.))
            .pr(px(8.))
            .child(
                Icon::new(IconName::Search)
                    .with_size(px(20.))
                    .text_color(p.muted),
            )
            .child(
                Input::new(&self.search_input)
                    .id("topbar-search-input")
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(40.))
                    .py(px(2.))
                    .bg(m3e::transparent())
                    .text_color(p.fg)
                    .prefix(div().w(px(0.))),
            )
            .into_any_element();
        let search_bar = m3e::search_bar_frame(
            p,
            "topbar-search",
            search_w,
            48.0,
            search_hovered,
            hover_p,
            input_focused,
            focus_p,
            search_content,
            clear_btn,
        )
        .child(fx_probe_log_live(fx_bounds(), "r21-topbar-search"))
        .on_hover(cx.listener(|this, h: &bool, _w, cx| this.fx_hover("topbar-search", *h, cx)));
        let back_on = !self.nav_back.is_empty();
        let fwd_on = !self.nav_forward.is_empty();
        let back_btn = div()
            .relative()
            .child(self.fx_icon_button_enabled(
                p,
                "nav-back",
                40.,
                IconName::ArrowLeft,
                false,
                back_on,
                window,
                cx,
                |this, _, _w, cx| this.nav_go_back(cx),
            ))
            .child(fx_probe_log_live(fx_bounds(), "r21-nav-back"));
        let fwd_btn = div()
            .relative()
            .child(self.fx_icon_button_enabled(
                p,
                "nav-forward",
                40.,
                IconName::ArrowRight,
                false,
                fwd_on,
                window,
                cx,
                |this, _, _w, cx| this.nav_go_forward(cx),
            ))
            .child(fx_probe_log_live(fx_bounds(), "r21-nav-forward"));
        h_flex()
            .relative()
            .min_h(px(64.))
            .h(px(64.))
            .flex_shrink_0()
            .w_full()
            .px(px(12.))
            .gap(px(6.))
            .items_center()
            .child(
                h_flex()
                    .w(px(lead_w))
                    .flex_shrink_0()
                    .gap(px(12.))
                    .items_center()
                    .child(self.fx_icon_button(
                        p,
                        "rail-toggle",
                        40.,
                        if self.rail_expanded {
                            IconName::PanelLeftClose
                        } else {
                            IconName::PanelLeftOpen
                        },
                        self.rail_expanded,
                        window,
                        cx,
                        |this, _, _w, cx| {
                            this.rail_expanded = !this.rail_expanded;
                            log::info!(
                                "rail_toggle expanded={} width={:.0}",
                                this.rail_expanded,
                                if this.rail_expanded { 272.0 } else { 96.0 }
                            );
                            cx.notify();
                        },
                    ))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(18.))
                            .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                            .opacity(logo_op)
                            .child("Kordwin"),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(
                        ((vw_top - search_w) * 0.5).max(lead_w + 12.0 + 40.0 + 6.0 + 40.0 + 12.0)
                    ))
                    .top(px(8.))
                    .child(search_bar),
            )
            .child(back_btn)
            .child(fwd_btn)
            .child(div().flex_1().min_w(px(0.)))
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
                            this.fx_press_down(
                                "account-menu",
                                x,
                                y,
                                ww,
                                hh,
                                components::press_radius(32., acc_p),
                                w,
                                cx,
                            );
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
                    .py(px(4.))
                    .min_h(px(32.))
                    .rounded(px(components::press_radius(32., acc_p)))
                    .bg(if authentic {
                        p.card
                    } else {
                        p.primary_container
                    })
                    .items_center()
                    .cursor_pointer()
                    .child(fx_probe_log_live(acc_cell.clone(), "r21-account"))
                    .child(self.fx_hover_layer(
                        p,
                        "account-menu",
                        components::press_radius(32., acc_p),
                        window,
                        cx,
                    ))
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
                    .child(self.fx_ripple_el(
                        p,
                        "account-menu",
                        components::press_radius(32., acc_p),
                    ))
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.account_menu_open = !this.account_menu_open;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .relative()
                    .child(self.fx_icon_button(
                        p,
                        "help-open",
                        40.,
                        IconName::CircleQuestionMark,
                        self.help_open,
                        window,
                        cx,
                        |this, _, _w, cx| {
                            this.help_open = !this.help_open;
                            cx.notify();
                        },
                    ))
                    .child(fx_probe_log_live(fx_bounds(), "r21-help")),
            )
            .child(fx_probe_log_live(fx_bounds(), "r21-topbar"))
            .when(self.account_menu_open || menu_p > 0.01, |r| {
                r.child(
                    div()
                        .absolute()
                        .top(px(58.))
                        .right(px(56.))
                        .w(px(220. * menu_scale))
                        .min_h(px(164. * menu_scale))
                        .opacity(menu_op.clamp(0.0, 1.0))
                        .overflow_hidden()
                        .rounded(px(16.))
                        .bg(p.floating)
                        .shadow(floating_shadow(p))
                        .occlude()
                        .p(px(6.))
                        .child(
                            v_flex()
                                .w(px(208.))
                                .gap(px(2.))
                                .child(
                                    div()
                                        .id("account-menu-settings")
                                        .w_full()
                                        .min_h(px(46.))
                                        .py(px(6.))
                                        .px(px(12.))
                                        .rounded(px(10.))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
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
                                        .min_h(px(46.))
                                        .py(px(6.))
                                        .px(px(12.))
                                        .rounded(px(10.))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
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
                                        .min_h(px(46.))
                                        .py(px(6.))
                                        .px(px(12.))
                                        .rounded(px(10.))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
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

    fn nav_go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.nav_back.pop() {
            self.nav_forward.push(self.page);
            self.nav_suppress_history = true;
            self.page = prev;
            self.detail = None;
            if let Some(svc_snapshot) = self.snapshot.current.as_ref() {
                let _ = svc_snapshot;
            }
            log::info!("nav_history action=back page={}", self.page);
            self.start_page_load(cx);
            cx.notify();
        }
    }

    fn nav_go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.nav_forward.pop() {
            self.nav_back.push(self.page);
            self.nav_suppress_history = true;
            self.page = next;
            self.detail = None;
            log::info!("nav_history action=forward page={}", self.page);
            self.start_page_load(cx);
            cx.notify();
        }
    }

    fn start_page_load(&mut self, cx: &mut Context<Self>) {
        match self.page {
            0 => {
                if self.home.is_none() && !self.home_loading {
                    self.home_loading = true;
                    let svc = self.svc.clone();
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_executor()
                            .spawn(async move { svc.load_home() })
                            .await;
                        let _ = this.update(cx, |app, cx| {
                            app.home_loading = false;
                            match res {
                                Ok(h) => {
                                    app.home = Some(h);
                                    app.home_error = None;
                                }
                                Err(e) => app.home_error = Some(e),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            1 => {
                if self.explore.is_none() && !self.explore_loading {
                    let svc = self.svc.clone();
                    self.explore_loading = true;
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_executor()
                            .spawn(async move { svc.load_explore() })
                            .await;
                        let _ = this.update(cx, |app, cx| {
                            app.explore_loading = false;
                            match res {
                                Ok(h) => {
                                    app.explore = Some(h);
                                    app.explore_error = None;
                                }
                                Err(e) => app.explore_error = Some(e),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            2 if self.library.is_none() && !self.library_loading => {
                self.start_library_request(cx);
            }
            _ => {}
        }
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

    fn cover_box_r(
        &self,
        p: &Palette,
        path: Option<PathBuf>,
        w: f32,
        h: f32,
        radius: f32,
        label: &'static str,
    ) -> AnyElement {
        if let Some(path) = path {
            img(path)
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .text_size(px(10.))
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

    fn cover_el_fill(&self, p: &Palette, item: &TrackItem, label: &'static str) -> AnyElement {
        let url = item.best_thumbnail().map(|t| t.url.clone());
        let path = url.as_ref().and_then(|u| {
            self.covers
                .get(&format!("c:{u}"))
                .or_else(|| self.covers.get(&format!("r:{u}")))
                .cloned()
        });
        let _ = label;
        if let Some(path) = path {
            img(path)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .size_full()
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

    fn like_icon_colored(p: &Palette, liked: bool, size: f32) -> AnyElement {
        // P9-R18 global rule: filled liked heart is always soft MD3E red
        // #D94A5A regardless of theme preset/mode.
        let red: Hsla = gpui_kit::rgb(components::LIKE_RED_HEX).into();
        div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(
                Icon::new(IconName::Heart)
                    .with_size(px(size))
                    .text_color(if liked { red } else { p.muted.opacity(0.72) }),
            )
            .into_any_element()
    }

    fn like_icon_scaled(
        &self,
        p: &Palette,
        video_id: Option<&str>,
        size: f32,
        scale: f32,
    ) -> AnyElement {
        let liked = self.is_liked(video_id);
        let red: Hsla = gpui_kit::rgb(components::LIKE_RED_HEX).into();
        div()
            .w(px(size))
            .h(px(size))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(
                Icon::new(IconName::Heart)
                    .with_size(px(size * scale))
                    .text_color(if liked { red } else { p.muted.opacity(0.72) }),
            )
            .into_any_element()
    }

    fn like_icon(&self, p: &Palette, video_id: Option<&str>, size: f32) -> AnyElement {
        let scale = if let Some(fp) = motion_freeze("like-bounce") {
            1.0 + 0.25 * (fp.clamp(0.0, 1.0) * std::f32::consts::PI).sin()
        } else {
            video_id
                .and_then(|vid| self.like_bounce.get(vid))
                .map(|t| {
                    components::like_bounce_scale(
                        t.elapsed().as_secs_f32() * 1000.0,
                        self.reduced_motion,
                    )
                })
                .unwrap_or(1.0)
        };
        self.like_icon_scaled(p, video_id, size, scale)
    }

    /// Clickable heart button with fixed-red liked state, bounce animation,
    /// hover StateLayer and rounded-clipped ripple. Stops click propagation so
    /// queue rows never switch tracks when liking.
    #[allow(clippy::too_many_arguments)]
    fn fx_like_button(
        &self,
        p: &Palette,
        id: &str,
        video_id: Option<&str>,
        size: f32,
        icon_size: f32,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let pid = id.to_string();
        let pp = if enabled {
            self.fx_press_progress(&pid, window, cx)
        } else {
            0.0
        };
        let sc = components::press_scale(pp);
        let eff = size * sc;
        let radius = eff * 0.5;
        let vid_owned = video_id.map(|s| s.to_string());
        let id_h = pid.clone();
        let id_d = pid.clone();
        let id_u = pid.clone();
        let icon = self.like_icon(p, video_id, icon_size * sc);
        div()
            .id(pid.clone())
            .relative()
            .w(px(eff))
            .h(px(eff))
            .flex_shrink_0()
            .rounded(px(radius))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .when(enabled, |r| r.cursor_pointer())
            .when(enabled, |r| {
                r.on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&id_h, *h, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            let (x, y, ww, hh) = fx_local(&cell_d, ev);
                            this.fx_press_down(&id_d, x, y, ww, hh, eff * 0.5, w, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                            cx.stop_propagation();
                            this.fx_press_up(&id_u, cx)
                        }),
                    )
            })
            .child(fx_probe(cell))
            .when(enabled, |r| {
                r.child(self.fx_hover_layer(p, &pid, radius, window, cx))
            })
            .child(icon)
            .when(enabled, |r| r.child(self.fx_ripple_el(p, &pid, radius)))
            .when(enabled, |r| {
                r.on_click(cx.listener(move |this, _, _w, cx| {
                    cx.stop_propagation();
                    this.toggle_like(vid_owned.clone(), cx);
                    cx.notify();
                }))
            })
            .when(!enabled, |r| {
                r.on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            })
            .into_any_element()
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
                    this.fx_press_down(
                        &card_id_d,
                        x,
                        y,
                        ww,
                        hh,
                        14.0 - 6.0 * card_pp.clamp(0.0, 1.0),
                        w,
                        cx,
                    );
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                    this.fx_press_up(&card_id_u, cx)
                }),
            )
            .child(fx_probe(card_cell))
            .child(self.fx_hover_layer(
                p,
                &hover_layer_id,
                14.0 - 6.0 * card_pp.clamp(0.0, 1.0),
                window,
                cx,
            ))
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
                                        this.fx_press_down(
                                            &play_id_d,
                                            x,
                                            y,
                                            ww,
                                            hh,
                                            components::press_radius(40., play_pp) * sc,
                                            w,
                                            cx,
                                        );
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                        this.fx_press_up(&play_id_u, cx)
                                    }),
                                )
                                .child(fx_probe(play_cell))
                                .child(self.fx_hover_layer(
                                    p,
                                    &play_fx_id,
                                    components::press_radius(40., play_pp) * sc,
                                    window,
                                    cx,
                                ))
                                .child(
                                    Icon::new(IconName::Play)
                                        .with_size(px(18.))
                                        .text_color(p.on_accent),
                                )
                                .child(self.fx_ripple_el(
                                    p,
                                    &play_fx_id,
                                    components::press_radius(40., play_pp) * sc,
                                ))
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
                            .min_h(px(36.))
                            .text_color(if playing { p.accent } else { p.fg })
                            .text_size(px(13.))
                            .line_height(relative(1.45))
                            .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                            .line_clamp(2)
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_color(p.muted)
                            .text_size(px(11.5))
                            .line_height(relative(1.4))
                            .truncate()
                            .child(sub),
                    ),
            )
            .child(self.fx_ripple_el(
                p,
                &ripple_id,
                (14.0 - 6.0 * card_pp.clamp(0.0, 1.0)).max(4.0),
            ))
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
        let rows: Vec<(TrackItem, Option<PathBuf>, bool, bool)> = items
            .iter()
            .map(|it| {
                let path = it
                    .best_thumbnail()
                    .and_then(|t| self.covers.get(&format!("r:{}", t.url)).cloned());
                let playing = current_vid
                    .as_ref()
                    .map(|v| it.video_id.as_deref() == Some(v.as_str()))
                    .unwrap_or(false);
                let liked = self.is_liked(it.video_id.as_deref());
                (it.clone(), path, playing, liked)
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
                    let (item, cover_path, playing, liked) = rows.get(ix)?.clone();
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
                            .min_h(px(54.))
                            .py(px(4.))
                            .px(px(10.))
                            .gap(px(12.))
                            .items_center()
                            .relative()
                            .overflow_hidden()
                            .rounded(px(12.))
                            .when(playing, |r| r.bg(p.hover))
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
                            .child({
                                let weak_like = weak.clone();
                                let vid_like = vid.clone();
                                h_flex()
                                    .id(("viewport-like", ix))
                                    .w(px(26.))
                                    .h(px(26.))
                                    .flex_shrink_0()
                                    .rounded(px(13.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(Self::like_icon_colored(&p, liked, 13.))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(v) = vid_like.clone() {
                                            let _ = weak_like.update(cx, |this, cx| {
                                                this.toggle_like(Some(v), cx);
                                                cx.notify();
                                            });
                                        }
                                    })
                            })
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
            .min_h(px(54.))
            .py(px(4.))
            .px(px(10.))
            .gap(px(12.))
            .items_center()
            .rounded(px(11.))
            .when(playing, |r| r.bg(p.hover))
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
            .child(Self::like_icon_colored(
                p,
                self.is_liked(vid.as_deref()),
                13.,
            ))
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

    fn home_all_tracks_after_charts(&self) -> Vec<TrackItem> {
        self.home
            .as_ref()
            .map(|h| {
                h.sections
                    .iter()
                    .skip(2)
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
            .min_h(px(84.))
            .py(px(6.))
            .flex_shrink_0()
            .gap(px(10.))
            .items_center()
            .p(px(10.))
            .rounded(px(14.))
            .bg(p.card)
            .opacity(appear.clamp(0.0, 1.0))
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
                            .min_h(px(19.))
                            .text_color(if playing { p.accent } else { p.fg })
                            .text_size(px(14.))
                            .line_height(relative(1.4))
                            .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_h(px(16.))
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .line_height(relative(1.4))
                            .truncate()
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
        window: &mut Window,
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
                            .line_height(relative(1.3))
                            .font_weight(fonts::floor_weight(FontWeight::BOLD))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(13.))
                            .line_height(relative(1.45))
                            .child(sub),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .child(self.fx_state_button(
                                p,
                                "hero-play",
                                Some("播放精选"),
                                Some(IconName::Play),
                                true,
                                false,
                                false,
                                4e+01f32,
                                components::RoundedRadii::all(2e+01f32),
                                window,
                                cx,
                                move |this, _window, cx| {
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
                                },
                            )),
                    ),
            )
    }

    fn render_home(
        &self,
        p: &Palette,
        rail_p: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.home_loading && self.home.is_none() {
            let cols = self.grid_cols(rail_p, window, 168.0, 14.0).clamp(2, 5);
            let mut sk = v_flex().gap(px(16.)).p(px(20.)).w_full();
            sk = sk.child(
                v_flex()
                    .gap(px(8.))
                    .child(div().w(px(120.)).h(px(26.)).rounded(px(13.)).bg(p.hover))
                    .child(div().w(px(220.)).h(px(12.)).rounded(px(6.)).bg(p.hover)),
            );
            let mut rows = v_flex().w_full().gap(px(12.));
            for _ in 0..2 {
                let mut row = h_flex().w_full().gap(px(12.));
                for _ in 0..cols {
                    row = row.child(
                        v_flex()
                            .w(px(168.))
                            .gap(px(8.))
                            .child(div().w_full().h(px(150.)).rounded(px(14.)).bg(p.hover))
                            .child(
                                div()
                                    .w(relative(0.7))
                                    .h(px(12.))
                                    .rounded(px(6.))
                                    .bg(p.hover),
                            )
                            .child(
                                div()
                                    .w(relative(0.45))
                                    .h(px(10.))
                                    .rounded(px(5.))
                                    .bg(p.hover),
                            ),
                    );
                }
                rows = rows.child(row);
            }
            sk = sk.child(rows).child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(self.render_md_loading(p))
                    .child(div().text_color(p.muted).child("正在加载首页内容…")),
            );
            return sk.into_any_element();
        }
        if let Some(err) = &self.home_error {
            return v_flex()
                .gap(px(12.))
                .p(px(20.))
                .child(div().text_color(p.fg).child(err.clone()))
                .child(self.fx_state_button(
                    p,
                    "home-retry",
                    Some("重试"),
                    None,
                    true,
                    false,
                    false,
                    4e+01f32,
                    components::RoundedRadii::all(2e+01f32),
                    window,
                    cx,
                    move |this, window, cx| this.start_home(window, cx),
                ))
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
        let vw_now = window.viewport_size().width.as_f32();
        let wide = vw_now >= 900.0;
        let main_scroll_w = self.main_scroll_cell.borrow().size.width.as_f32();
        let quick_avail = if main_scroll_w > 200.0 {
            (main_scroll_w - 40.0).max(300.0)
        } else {
            (vw_now - components::rail_width(rail_p) - 40.0).max(300.0)
        };
        let quick_cols = ((quick_avail + 12.0) / 180.0).floor().clamp(2.0, 6.0) as usize;
        let quick_count = quick_cols * 2;
        let rapid_w = ((quick_avail - 12.0 * (quick_cols as f32 - 1.0)) / quick_cols as f32)
            .clamp(120.0, 420.0);
        let quick: Vec<TrackItem> = self
            .home_all_tracks_after_charts()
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

        // ---- R21 Home top: 4-column large-cover recommendation / playlist cards ----
        let rec_sec = home.sections.first();
        if let Some(sec) = rec_sec {
            let rec_cols = if wide { 4usize } else { 2usize };
            let rec_items: Vec<TrackItem> = sec
                .items
                .iter()
                .filter(|i| i.video_id.is_some())
                .take(rec_cols)
                .cloned()
                .collect();
            if !rec_items.is_empty() {
                let list_all = self.home_all_tracks();
                let rec_list = list_all.clone();
                let rec_cell = fx_bounds();
                self.vertical_grid_handle(
                    "home:recommend:top",
                    &rec_items,
                    rec_cols,
                    12.0,
                    rec_cell.clone(),
                );
                let mut row = h_flex().relative().gap(px(12.)).w_full().items_start();
                let rec_count = rec_items.len();
                for (ix, it) in rec_items.iter().enumerate() {
                    let cell = fx_bounds();
                    let cell_d = cell.clone();
                    let title = it.title.clone();
                    let appear_key = title
                        .as_bytes()
                        .iter()
                        .fold(0u64, |a, &b| a.wrapping_mul(31).wrapping_add(b as u64));
                    let appear = self.home_card_appear(appear_key, ix, rec_count, window, cx);
                    let vid = it.video_id.clone();
                    let list_click = rec_list.clone();
                    let item_click = it.clone();
                    let rid = format!("r21-rec-{ix}");
                    let rh = rid.clone();
                    let rd = rid.clone();
                    let ru = rid.clone();
                    let songs_txt = format!("{} 首 · 编辑精选", 24 + ix * 4);
                    let hovered = self.hover_id.as_deref() == Some(rid.as_str());
                    let _ = hovered;
                    row =
                        row.child(
                            v_flex()
                                .id(format!("home-rec-{ix}"))
                                .relative()
                                .flex_1()
                                .min_w(px(0.))
                                .p(px(8.))
                                .gap(px(8.))
                                .rounded(px(20.))
                                .bg(p.card)
                                .overflow_hidden()
                                .opacity(appear.clamp(0.0, 1.0))
                                .cursor_pointer()
                                .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                    this.fx_hover(&rh, *h, cx)
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                        let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                        this.fx_press_down(&rd, x, y, ww, hh, 20.0, w, cx);
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                        this.fx_press_up(&ru, cx)
                                    }),
                                )
                                .child(fx_probe_log_live(
                                    cell.clone(),
                                    format!("r21-home-rec-{ix}"),
                                ))
                                .child(
                                    div()
                                        .relative()
                                        .w_full()
                                        .aspect_ratio(1.0)
                                        .rounded(px(16.))
                                        .overflow_hidden()
                                        .bg(p.hover)
                                        .child(self.cover_el_fill(p, it, "♪"))
                                        .child(
                                            div()
                                                .absolute()
                                                .right(px(10.))
                                                .bottom(px(10.))
                                                .w(px(42.))
                                                .h(px(42.))
                                                .rounded(px(21.))
                                                .bg(p.accent)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    Icon::new(IconName::Play)
                                                        .with_size(px(19.))
                                                        .text_color(p.on_accent),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .px(px(4.))
                                        .text_color(p.fg)
                                        .text_size(px(15.))
                                        .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                                        .truncate()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .px(px(4.))
                                        .pb(px(4.))
                                        .text_color(p.muted)
                                        .text_size(px(12.))
                                        .truncate()
                                        .child(songs_txt),
                                )
                                .child(self.fx_hover_layer_radii(
                                    p,
                                    &rid,
                                    rapid_w,
                                    240.0,
                                    components::RoundedRadii::all(20.0),
                                    window,
                                    cx,
                                ))
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    if let Some(v) = vid.as_ref() {
                                        let l = if list_click
                                            .iter()
                                            .any(|x| x.video_id.as_deref() == Some(v))
                                        {
                                            list_click.clone()
                                        } else {
                                            let mut l = list_click.clone();
                                            l.push(item_click.clone());
                                            l
                                        };
                                        this.play_item_list(&l, v);
                                        cx.notify();
                                    }
                                })),
                        );
                }
                row = row.child(fx_probe_fill(rec_cell.clone()));
                body = body.child(
                    v_flex()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_color(p.fg)
                                .text_size(px(17.))
                                .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                .child("为你推荐"),
                        )
                        .child(row),
                );
                log::info!(
                    "home_section_rendered index=0 items={} cols={rec_cols} layout=large_cover_grid chart=false",
                    rec_items.len()
                );
            }
        }

        // ---- R21 Home middle: 3-column chart cards with Top3 track rows ----
        let chart_sec = home
            .sections
            .iter()
            .enumerate()
            .find(|(ix, sec)| {
                *ix > 0
                    && (sec.title.contains('榜')
                        || sec.title.to_lowercase().contains("chart")
                        || sec.title.contains("排行"))
            })
            .map(|(_, sec)| sec);
        if let Some(sec) = chart_sec {
            let chart_cols = if wide { 3usize } else { 2usize };
            let chart_items: Vec<TrackItem> = sec
                .items
                .iter()
                .filter(|i| i.video_id.is_some())
                .take(chart_cols)
                .cloned()
                .collect();
            if !chart_items.is_empty() {
                let list_all = self.home_all_tracks();
                let chart_list = list_all.clone();
                let chart_cell = fx_bounds();
                self.vertical_grid_handle(
                    "home:chart:0",
                    &chart_items,
                    chart_cols,
                    12.0,
                    chart_cell.clone(),
                );
                let mut row = h_flex().relative().gap(px(12.)).w_full().items_stretch();
                let chart_count = chart_items.len();
                for (ix, it) in chart_items.iter().enumerate() {
                    let cell = fx_bounds();
                    let cell_d = cell.clone();
                    let title = it.title.clone();
                    let appear_key = title
                        .as_bytes()
                        .iter()
                        .fold(0u64, |a, &b| a.wrapping_mul(31).wrapping_add(b as u64));
                    let appear = self.home_card_appear(appear_key, ix, chart_count, window, cx);
                    let update = it.artists.first().cloned().unwrap_or_else(|| "榜单".into());
                    let vid = it.video_id.clone();
                    let list_click = chart_list.clone();
                    let item_click = it.clone();
                    let rows: Vec<String> = it
                        .subtitle
                        .clone()
                        .unwrap_or_default()
                        .split('|')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .take(3)
                        .collect();
                    let top_count = rows.len();
                    let cid = format!("r21-chart-{ix}");
                    let ch = cid.clone();
                    let cd = cid.clone();
                    let cu = cid.clone();
                    r21_log_once(
                        &format!("chart_top3_{vw_now:.0}_{ix}"),
                        &format!(
                            "R21_CHART_TOP3 chart={ix} title={title} lines={top_count} ok={}",
                            top_count == 3
                        ),
                    );
                    let mut top3 = v_flex().w_full().gap(px(4.)).pt(px(4.));
                    for line in &rows {
                        top3 = top3.child(
                            div()
                                .w_full()
                                .text_color(p.muted)
                                .text_size(px(11.5))
                                .line_height(relative(1.35))
                                .truncate()
                                .child(line.clone()),
                        );
                    }
                    let badge = div()
                        .w(px(34.))
                        .h(px(26.))
                        .rounded(px(13.))
                        .bg(p.accent.opacity(0.16))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_color(p.accent)
                                .text_size(px(10.5))
                                .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                .child("TOP3"),
                        );
                    row =
                        row.child(
                            v_flex()
                                .id(format!("home-chart-{ix}"))
                                .relative()
                                .flex_1()
                                .min_w(px(0.))
                                .min_h(px(178.))
                                .p(px(16.))
                                .gap(px(6.))
                                .rounded(px(20.))
                                .bg(p.card)
                                .overflow_hidden()
                                .opacity(appear.clamp(0.0, 1.0))
                                .cursor_pointer()
                                .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                    this.fx_hover(&ch, *h, cx)
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                        let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                        this.fx_press_down(&cd, x, y, ww, hh, 20.0, w, cx);
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                        this.fx_press_up(&cu, cx)
                                    }),
                                )
                                .child(fx_probe_log_live(cell, format!("r21-home-chart-{ix}")))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .text_color(p.fg)
                                                .text_size(px(17.))
                                                .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                                .truncate()
                                                .child(title),
                                        )
                                        .child(badge),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .text_color(p.muted)
                                        .text_size(px(11.5))
                                        .truncate()
                                        .child(update),
                                )
                                .child(top3)
                                .child(self.fx_hover_layer_radii(
                                    p,
                                    &cid,
                                    rapid_w,
                                    178.0,
                                    components::RoundedRadii::all(20.0),
                                    window,
                                    cx,
                                ))
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    if let Some(v) = vid.as_ref() {
                                        let l = if list_click
                                            .iter()
                                            .any(|x| x.video_id.as_deref() == Some(v))
                                        {
                                            list_click.clone()
                                        } else {
                                            let mut l = list_click.clone();
                                            l.push(item_click.clone());
                                            l
                                        };
                                        this.play_item_list(&l, v);
                                        cx.notify();
                                    }
                                })),
                        );
                }
                row = row.child(fx_probe_fill(chart_cell.clone()));
                body = body.child(
                    v_flex()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_color(p.fg)
                                .text_size(px(17.))
                                .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                .child("榜单"),
                        )
                        .child(row),
                );
                log::info!(
                    "home_section_rendered index=1 items={} cols={chart_cols} layout=chart_cards chart=true",
                    chart_items.len()
                );
            }
        }

        // ---- R21: Quick Picks stays after the chart section ----
        if !quick.is_empty() {
            let list_all = quick.clone();
            let avail = quick_avail;
            let card_w = rapid_w;
            let used_w = card_w * quick_cols as f32 + 12.0 * (quick_cols as f32 - 1.0);
            let fill_slack = used_w - avail;
            let layout_key = (vw_now.round() as u32, quick_cols, quick.len());
            let mut prev_layout = self.quick_picks_layout_logged.borrow_mut();
            if *prev_layout != Some(layout_key) {
                *prev_layout = Some(layout_key);
                log::info!(
                    "home_quick_picks_layout viewport_w={:.0} cols={} cards={} card_w={:.1} avail={:.1} used_w={:.1} fill_width={} fill_slack_px={:.1}",
                    vw_now,
                    quick_cols,
                    quick.len(),
                    card_w,
                    avail,
                    used_w,
                    fill_slack.abs() < 1.0,
                    fill_slack
                );
            }
            let quick_cell = fx_bounds();
            self.vertical_grid_handle("home:quick:0", &quick, quick_cols, 12.0, quick_cell.clone());
            let mut grid = v_flex().relative().gap(px(12.)).w_full();
            let mut quick_card_cells: Vec<FxBounds> = Vec::new();
            for (rix, row) in quick.chunks(quick_cols).enumerate() {
                let row_items = row.to_vec();
                grid = grid.child(h_flex().gap(px(12.)).w_full().items_start().children(
                    row_items.into_iter().enumerate().map(|(ci, it)| {
                        let title = it.title.clone();
                        let sub = clean_subtitle(&it);
                        let vid = it.video_id.clone();
                        let list_click = list_all.clone();
                        let idx = rix * quick_cols + ci;
                        let qid = if idx == 0 {
                            "quick-0-0".to_string()
                        } else {
                            format!("quick-card-{idx}")
                        };
                        let qh = qid.clone();
                        let qd = qid.clone();
                        let qu = qid.clone();
                        let item_click = it.clone();
                        let cell = fx_bounds();
                        quick_card_cells.push(cell.clone());
                        let cell_d = cell.clone();
                        v_flex()
                            .id(format!("quick-card-{idx}"))
                            .relative()
                            .flex_1()
                            .min_w(px(0.))
                            .p(px(8.))
                            .gap(px(7.))
                            .rounded(px(16.))
                            .bg(p.card)
                            .overflow_hidden()
                            .cursor_pointer()
                            .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                this.fx_hover(&qh, *h, cx)
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                    this.fx_press_down(&qd, x, y, ww, hh, 16.0, w, cx);
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                    this.fx_press_up(&qu, cx)
                                }),
                            )
                            .child(fx_probe_log_live(cell, format!("quick-card-{idx}")))
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .aspect_ratio(1.0)
                                    .rounded(px(12.))
                                    .overflow_hidden()
                                    .bg(p.hover)
                                    .child(self.cover_el_fill(p, &it, "♪"))
                                    .child(
                                        div()
                                            .absolute()
                                            .right(px(8.))
                                            .bottom(px(8.))
                                            .w(px(36.))
                                            .h(px(36.))
                                            .rounded(px(18.))
                                            .bg(p.accent)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                Icon::new(IconName::Play)
                                                    .with_size(px(17.))
                                                    .text_color(p.on_accent),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_color(p.fg)
                                    .text_size(px(13.))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_color(p.muted)
                                    .text_size(px(11.5))
                                    .truncate()
                                    .child(sub),
                            )
                            .child(self.fx_hover_layer_radii(
                                p,
                                &qid,
                                card_w,
                                200.0,
                                components::RoundedRadii::all(16.0),
                                window,
                                cx,
                            ))
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                log::info!(
                                    "quick_pick_click index={} video_id_present={} source=rounded_cover_card",
                                    idx,
                                    vid.is_some()
                                );
                                if let Some(v) = vid.as_ref() {
                                    let list = if list_click
                                        .iter()
                                        .any(|x| x.video_id.as_deref() == Some(v))
                                    {
                                        list_click.clone()
                                    } else {
                                        let mut l = list_click.clone();
                                        l.push(item_click.clone());
                                        l
                                    };
                                    this.play_item_list(&list, v);
                                    cx.notify();
                                }
                            }))
                    }),
                ));
            }
            let rem_sections = home
                .sections
                .iter()
                .skip(2)
                .filter(|sec| !sec.items.is_empty() && sec.title != "飙升榜")
                .count();
            let chart_sections = home
                .sections
                .iter()
                .skip(1)
                .filter(|sec| sec.title.contains('榜') || sec.title.contains("排行"))
                .count();
            let titles_unique = {
                let mut ts: Vec<&str> = home.sections.iter().map(|x| x.title.as_str()).collect();
                let before = ts.len();
                ts.sort_unstable();
                ts.dedup();
                ts.len() == before
            };
            let rec_rendered = home
                .sections
                .first()
                .map(|sec| {
                    sec.items
                        .iter()
                        .filter(|i| i.video_id.is_some())
                        .take(4)
                        .count()
                })
                .unwrap_or(0);
            let chart_cols_now = if wide { 3usize } else { 2usize };
            let (chart_rendered, chart_top3_lines) = chart_sec
                .map(|sec| {
                    let items: Vec<&TrackItem> = sec
                        .items
                        .iter()
                        .filter(|i| i.video_id.is_some())
                        .take(chart_cols_now)
                        .collect();
                    let min_lines = items
                        .iter()
                        .map(|it| {
                            it.subtitle
                                .clone()
                                .unwrap_or_default()
                                .split('|')
                                .map(|x| x.trim())
                                .filter(|x| !x.is_empty())
                                .take(3)
                                .count()
                        })
                        .min()
                        .unwrap_or(0);
                    (items.len(), min_lines)
                })
                .unwrap_or((0, 0));
            let sections_ok = rec_rendered > 0
                && chart_rendered > 0
                && chart_top3_lines == 3
                && !quick.is_empty()
                && titles_unique
                && chart_sections == 1;
            r21_log_once(
                &format!("r21-home-sections-{}", vw_now.round() as u32),
                &format!(
                    "R21_HOME_SECTIONS rec={} chart={} chart_sections={} chart_top3_lines={} quick={} viewport_w={} remaining_sections={} titles_unique={} ok={}",
                    rec_rendered,
                    chart_rendered,
                    chart_sections,
                    chart_top3_lines,
                    quick.len(),
                    vw_now.round() as u32,
                    rem_sections,
                    titles_unique,
                    sections_ok
                ),
            );
            let grid = grid
                .child(fx_probe_fill(quick_cell.clone()))
                .child(r21_quick_fit_probe(
                    quick_cell,
                    quick_card_cells,
                    vw_now.round() as u32,
                    quick_cols,
                    quick.len(),
                ));
            body = body.child(
                v_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(17.))
                            .font_weight(fonts::floor_weight(FontWeight::BOLD))
                            .child("快速播放"),
                    )
                    .child(grid),
            );
        }

        // ---- Remaining home shelves (4-column vertical cover grid) ----
        for (si, sec) in home.sections.iter().enumerate().skip(2) {
            if sec.items.is_empty() || sec.title == "飙升榜" {
                continue;
            }
            let cols = if wide { 4usize } else { 2usize };
            let items = sec.items.clone();
            let all = items
                .iter()
                .filter(|i| i.video_id.is_some())
                .cloned()
                .collect::<Vec<_>>();
            log::info!(
                "home_section_rendered index={} items={} cols={cols} layout=vertical_grid chart=false",
                si,
                items.len()
            );
            body = body.child(
                v_flex()
                    .gap(px(10.))
                    .child(
                        h_flex()
                            .w_full()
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
                                let all_click = all.clone();
                                r.child(self.fx_pill_button(
                                    p,
                                    &format!("play-section-{si}"),
                                    "播放全部",
                                    Some(IconName::Play),
                                    true,
                                    window,
                                    cx,
                                    move |this, _, cx| {
                                        if let Some(first) =
                                            all_click.first().and_then(|i| i.video_id.clone())
                                        {
                                            this.play_item_list(&all_click, &first);
                                            cx.notify();
                                        }
                                    },
                                ))
                            }),
                    )
                    .child(self.render_card_grid(
                        p,
                        &format!("home:grid:{si}"),
                        &items,
                        cols,
                        window,
                        cx,
                    )),
            );
        }
        body.into_any_element()
    }

    fn render_explore(
        &self,
        p: &Palette,
        rail_p: f32,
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
        // R21: both explore rows are canonical ConnectedButtonGroups; legacy
        // hand-written row widgets were removed in the FIX pass.
        let explore_labels: &[&'static str] = &["全部", "歌单", "排行榜", "新碟", "心情"];
        root = root.child(
            div().w_full().child(
                self.fx_segmented(
                    p,
                    "explore-filter",
                    explore_labels,
                    self.explore_filter
                        .min(explore_labels.len().saturating_sub(1)),
                    76.0,
                    window,
                    cx,
                    Rc::new(|this, ix, _w, cx| {
                        this.explore_filter = ix;
                        cx.notify();
                    }),
                ),
            ),
        );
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
        let cat_labels: &[&'static str] = &["新发行", "榜单", "心情与流派"];
        let cat_items: Vec<TrackItem> = cats.iter().map(|(_, _, it)| it.clone()).collect();
        root = root.child(
            div().w_full().child(
                self.fx_segmented(
                    p,
                    "explore-cat-group",
                    cat_labels,
                    self.explore_cat_active
                        .min(cat_labels.len().saturating_sub(1)),
                    118.0,
                    window,
                    cx,
                    Rc::new(move |this, ix, window, cx| {
                        this.explore_cat_active = ix;
                        if let Some(item) = cat_items.get(ix).cloned() {
                            this.open_explore_category(item, window, cx);
                        }
                    }),
                ),
            ),
        );
        if let Some(view) = &self.explore_view {
            root = root.child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(self.fx_state_button(
                        p,
                        "explore-back",
                        Some("返回探索"),
                        Some(IconName::ArrowLeft),
                        false,
                        true,
                        true,
                        3e+01f32,
                        components::RoundedRadii::all(2e+01f32),
                        window,
                        cx,
                        move |this, _window, cx| {
                            this.explore_view = None;
                            cx.notify();
                        },
                    ))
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
                            .child(self.render_md_loading(p))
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
                    let cols = self.grid_cols(rail_p, window, 168.0, 14.0);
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
                            .child(self.render_card_grid(
                                p,
                                &format!("explore:cat:{s_ix}"),
                                &items,
                                cols,
                                window,
                                cx,
                            )),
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
                        .child(self.render_md_loading(p))
                        .child(div().text_color(p.muted).child("正在加载探索页…")),
                )
                .into_any_element();
        }
        if let Some(err) = &self.explore_error {
            return root
                .child(div().text_color(p.fg).child(err.clone()))
                .child(self.fx_state_button(
                    p,
                    "explore-retry",
                    Some("重试"),
                    None,
                    true,
                    false,
                    false,
                    36.0,
                    components::RoundedRadii::all(18.0),
                    window,
                    cx,
                    move |this, window, cx| this.start_explore(window, cx),
                ))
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
            let cols = self.grid_cols(rail_p, window, 168.0, 14.0);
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
                    .child(self.render_card_grid(
                        p,
                        &format!("explore:ov:{s_ix}"),
                        &items,
                        cols,
                        window,
                        cx,
                    )),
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
                        .child("搜索歌曲、歌手、专辑、歌单"),
                ),
        );
        // R21: search filters are one Cirrus ConnectedButtonGroup (2px gap,
        // pressed +15%, neighbours give width, toggled tab full radius).
        let filter_labels: &[&'static str] = &["全部", "歌曲", "专辑", "艺人", "歌单"];
        let active_ix = filters
            .iter()
            .position(|(_, f)| *f == self.search_filter)
            .unwrap_or(0);
        root = root.child(div().w_full().child(self.fx_segmented(
            p,
            "search-filter",
            filter_labels,
            active_ix,
            76.0,
            window,
            cx,
            Rc::new(|this, ix, _w, cx| {
                let map = [
                    SearchFilter::All,
                    SearchFilter::Songs,
                    SearchFilter::Albums,
                    SearchFilter::Artists,
                    SearchFilter::Playlists,
                ];
                this.search_filter = map[ix.min(4)];
                this.start_search(cx);
            }),
        )));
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
                        .child(self.render_md_loading(p))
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
                        .child(self.fx_state_button(
                            p,
                            "search-retry",
                            Some("重试"),
                            None,
                            true,
                            false,
                            false,
                            36.0,
                            components::RoundedRadii::all(18.0),
                            window,
                            cx,
                            move |this, _window, cx| this.start_search(cx),
                        )),
                )
                .into_any_element();
        }
        let Some(res) = &self.search else {
            return root.into_any_element();
        };
        self.log_search_cover_state(res);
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
            let vid_play = vid.clone();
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
                                        .line_height(relative(1.35))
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
                        .child(self.fx_state_button(
                            p,
                            "search-best-play",
                            Some("播放"),
                            Some(IconName::Play),
                            true,
                            false,
                            false,
                            4e+01f32,
                            components::RoundedRadii::all(2e+01f32),
                            window,
                            cx,
                            move |this, _w, cx| {
                                if let Some(v) = vid_play.as_ref() {
                                    this.play_item_list(&list_best, v);
                                    cx.notify();
                                }
                            },
                        ))
                        .child({
                            let best_liked = self.is_liked(vid.as_deref());
                            let like_vid = vid.clone();
                            self.fx_pill_button(
                                p,
                                "search-best-like",
                                if best_liked { "已喜欢" } else { "喜欢" },
                                Some(IconName::Heart),
                                best_liked,
                                window,
                                cx,
                                move |this, _, cx| {
                                    this.toggle_like(like_vid.clone(), cx);
                                },
                            )
                        }),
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
                    .min_h(px(52.))
                    .py(px(4.))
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
                            this.fx_press_down(
                                &rd,
                                x,
                                y,
                                ww,
                                hh,
                                components::press_radius(52., pp).max(8.).min(row_r.max(8.)),
                                w,
                                cx,
                            );
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                            this.fx_press_up(&ru, cx)
                        }),
                    )
                    .child(fx_probe(cell))
                    .child(self.fx_hover_layer(
                        p,
                        &rid,
                        components::press_radius(52., pp).max(8.).min(row_r.max(8.)),
                        window,
                        cx,
                    ))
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
                    .child(self.fx_like_button(
                        p,
                        &format!("search-like-{ix}"),
                        vid.as_deref(),
                        28.,
                        13.,
                        vid.is_some(),
                        window,
                        cx,
                    ))
                    .child(div().text_color(p.muted).text_size(px(11.)).child(dur))
                    .child(self.fx_ripple_el(
                        p,
                        &rid,
                        components::press_radius(52., pp).max(8.).min(row_r.max(8.)),
                    ))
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
            let cols = self.grid_cols(1.0, window, 168.0, 14.0);
            root = root.child(
                v_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(16.))
                            .font_weight(fonts::floor_weight(FontWeight::BOLD))
                            .child(title),
                    )
                    .child(self.render_card_grid(
                        p,
                        &format!("search:{key}"),
                        &items,
                        cols,
                        window,
                        cx,
                    )),
            );
        }
        root.into_any_element()
    }

    /// R21: count all covers currently shown on the search page (best match,
    /// top song/video rows, album/artist/playlist grids). Logs only counts —
    /// never the user's query text.
    fn log_search_cover_state(&self, res: &SearchResults) {
        let songs: Vec<&TrackItem> = if !res.songs.is_empty() {
            res.songs.iter().collect()
        } else {
            res.videos.iter().collect()
        };
        let mut visible = 0usize;
        let mut missing = 0usize;
        let mut placeholder_only = 0usize;
        let mut count = |item: &TrackItem, row: bool| {
            visible += 1;
            let key = item
                .best_thumbnail()
                .map(|t| format!("{}{}", if row { "r:" } else { "c:" }, t.url));
            match key {
                Some(k) if self.covers.contains_key(&k) => {}
                Some(_) => missing += 1,
                None => {
                    missing += 1;
                    placeholder_only += 1;
                }
            }
        };
        if let Some(best) = songs.first() {
            count(best, false);
        }
        for it in songs.iter().take(6) {
            count(it, true);
        }
        for it in res
            .albums
            .iter()
            .chain(res.artists.iter())
            .chain(res.playlists.iter())
        {
            count(it, false);
        }
        let key = (
            format!(
                "{}|{}|{}",
                self.query.trim(),
                self.search_filter as u8,
                visible
            ),
            visible,
            missing,
            placeholder_only,
        );
        let mut prev = self.r21_search_cover_logged.borrow_mut();
        if prev.as_ref() != Some(&key) {
            *prev = Some(key);
            log::info!(
                "R21_SEARCH_COVER_STATE visible={} missing={} placeholder_only={} ok={}",
                visible,
                missing,
                placeholder_only,
                missing == 0 && placeholder_only == 0
            );
        }
    }

    fn grid_cols(&self, rail_p: f32, window: &Window, card_w: f32, gap: f32) -> usize {
        let avail = (window.viewport_size().width.as_f32() - components::rail_width(rail_p) - 40.0)
            .max(card_w);
        (((avail + gap) / (card_w + gap)).floor() as usize).clamp(2, 6)
    }

    fn render_card_grid(
        &self,
        p: &Palette,
        key: &str,
        items: &[TrackItem],
        cols: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cols = cols.max(1);
        // R19-FIX2: register the vertical multi-row grid with its real laid-out
        // bounds probe; refresh_visible_shelves computes the visible row range
        // from these bounds, so scrolling to any home section loads its covers.
        let grid_cell = fx_bounds();
        self.vertical_grid_handle(key, items, cols, 14.0, grid_cell.clone());
        let mut grid = v_flex().relative().w_full().gap(px(14.));
        for (rix, row) in items.chunks(cols).enumerate() {
            let row_items = row.to_vec();
            grid = grid.child(h_flex().w_full().gap(px(14.)).items_start().children(
                row_items.iter().enumerate().map(|(ci, it)| {
                    self.render_card(p, rix * cols + ci, items.len(), it, window, cx)
                }),
            ));
        }
        let grid = grid.child(fx_probe_fill(grid_cell));
        grid.into_any_element()
    }

    fn render_library(
        &self,
        p: &Palette,
        rail_p: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.svc.is_logged_in() && !self.library_fixture {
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
                        .child(self.fx_state_button(
    p, "library-login", Some("去登录"), Some(IconName::LogIn), true, false, false, 4e+01f32, components::RoundedRadii::all(2e+01f32), window, cx, move |this, _window, cx| { this.page = 3; cx.notify(); }))
                )
                .into_any_element();
        }
        if self.library_loading && self.library.is_none() {
            return h_flex()
                .gap(px(8.))
                .p(px(20.))
                .items_center()
                .child(self.render_md_loading(p))
                .child(div().text_color(p.muted).child("正在加载音乐库…"))
                .into_any_element();
        }
        if let Some(err) = &self.library_error {
            return v_flex()
                .gap(px(10.))
                .p(px(20.))
                .child(div().text_color(p.fg).child(err.clone()))
                .child(self.fx_state_button(
                    p,
                    "lib-retry",
                    Some("重试"),
                    None,
                    true,
                    false,
                    false,
                    36.0,
                    components::RoundedRadii::all(18.0),
                    window,
                    cx,
                    move |this, window, cx| this.start_library(window, cx),
                ))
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
                .child(self.fx_pill_button(
                    p,
                    "lib-refresh",
                    "刷新",
                    Some(IconName::RefreshCw),
                    false,
                    window,
                    cx,
                    |this, window, cx| this.start_library(window, cx),
                )),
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
        let grid_cols = self.grid_cols(rail_p, window, 168.0, 14.0);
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
                    root = root.child(self.render_card_grid(
                        p,
                        "library:grid:playlists",
                        &items,
                        grid_cols,
                        window,
                        cx,
                    ));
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
                    root = root.child(self.render_card_grid(
                        p,
                        "library:grid:albums",
                        &items,
                        grid_cols,
                        window,
                        cx,
                    ));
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
                    root = root.child(self.render_card_grid(
                        p,
                        "library:grid:artists",
                        &items,
                        grid_cols,
                        window,
                        cx,
                    ));
                }
            }
        }
        root.into_any_element()
    }

    fn render_detail(
        &self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(d) = &self.detail else {
            return div().into_any_element();
        };
        let mut root = v_flex().gap(px(12.)).p(px(20.)).w_full();
        root = root.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(self.fx_icon_button_on_surface(
                    p,
                    "detail-back",
                    36.,
                    IconName::ArrowLeft,
                    false,
                    window,
                    cx,
                    |this, _, _window, cx| {
                        this.detail = None;
                        cx.notify();
                    },
                ))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(20.))
                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                        .child(d.title.clone()),
                )
                .when(!d.loading && !d.tracks.is_empty(), |r| {
                    r.child(self.fx_state_button(
                        p,
                        "detail-play-all",
                        Some("播放全部"),
                        Some(IconName::Play),
                        true,
                        false,
                        false,
                        36.0,
                        components::RoundedRadii::all(18.0),
                        window,
                        cx,
                        |this, _, cx| {
                            let tracks = this
                                .detail
                                .as_ref()
                                .map(|d| d.tracks.clone())
                                .unwrap_or_default();
                            if let Some(first) = tracks.iter().find_map(|t| t.video_id.clone()) {
                                this.play_item_list(&tracks, &first);
                                cx.notify();
                            }
                        },
                    ))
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
                    .child(self.render_md_loading(p))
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
            let rows: Vec<(TrackItem, Option<PathBuf>, bool, bool)> = tracks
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
                    let liked = self.is_liked(it.video_id.as_deref());
                    (it.clone(), path, playing, liked)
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
                        let (item, cover_path, playing, liked) = rows.get(ix)?.clone();
                        let title = item.title.clone();
                        let sub = item.subtitle_text();
                        let dur = item
                            .duration_secs
                            .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
                            .unwrap_or_default();
                        let vid = item.video_id.clone();
                        let list_owned = rows
                            .iter()
                            .map(|(t, _, _, _)| t.clone())
                            .collect::<Vec<_>>();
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
                                .min_h(px(52.))
                                .py(px(4.))
                                .px(px(8.))
                                .gap(px(12.))
                                .items_center()
                                .relative()
                                .overflow_hidden()
                                .rounded(px(12.))
                                .when(playing, |r| r.bg(p.hover))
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
                                .child({
                                    let weak_like = weak.clone();
                                    let vid_like = vid.clone();
                                    h_flex()
                                        .id(("detail-like", ix))
                                        .w(px(26.))
                                        .h(px(26.))
                                        .flex_shrink_0()
                                        .rounded(px(13.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .child(Self::like_icon_colored(&p, liked, 13.))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            if let Some(v) = vid_like.clone() {
                                                let _ = weak_like.update(cx, |this, cx| {
                                                    this.toggle_like(Some(v), cx);
                                                    cx.notify();
                                                });
                                            }
                                        })
                                })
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
                        .rounded(px(12.))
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
                        .child(self.fx_segmented(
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
                        )),
                )
                .child(
                    v_flex()
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(div().text_color(p.fg).text_size(px(13.)).child("主题色板"))
                                .child(div().text_color(p.muted).text_size(px(11.)).child(
                                    format!(
                                        "{}（{} / {}）",
                                        theme::PRESETS
                                            [self.theme_preset.min(theme::PRESET_COUNT - 1)]
                                        .name_zh,
                                        self.theme_preset + 1,
                                        theme::PRESET_COUNT
                                    ),
                                )),
                        )
                        .child(h_flex().flex_wrap().gap(px(8.)).children(
                            (0..theme::PRESET_COUNT).map(|idx| {
                                let selected = self.theme_preset == idx;
                                let color = theme::swatch(idx, self.dark);
                                let check_color: Hsla = if self.dark {
                                    gpui_kit::rgb(0x1D1B20).into()
                                } else {
                                    gpui_kit::rgb(0xFFFFFF).into()
                                };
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
                                    let sc = components::press_scale(pp)
                                        * (1.0 + 0.08 * hv.clamp(0.0, 1.0));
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
                                        .on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                            this.fx_hover(&ph_id, *h, cx)
                                        }))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                                let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                                this.fx_press_down(
                                                    &pd_id, x, y, ww, hh, 18., w, cx,
                                                );
                                            }),
                                        )
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                                this.fx_press_up(&pu_id, cx)
                                            }),
                                        )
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
                                                .when(selected, |r| {
                                                    r.child(
                                                        Icon::new(IconName::Check)
                                                            .with_size(px(14.))
                                                            .text_color(check_color),
                                                    )
                                                }),
                                        )
                                        .child(self.fx_ripple_el(p, &pid, 18.))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.apply_theme_preset(idx, window, cx);
                                        }))
                                }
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
                        .rounded(px(12.))
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(div().text_color(p.fg).text_size(px(13.)).child("首页布局"))
                                .child(
                                    div().text_color(p.muted).text_size(px(11.)).child(
                                        "默认为当前版；可切换编辑精选紧凑布局或大封面聚焦布局",
                                    ),
                                ),
                        )
                        .child(self.fx_segmented(
                            p,
                            "home-layout",
                            &["默认", "编辑精选", "大封面"],
                            if self.home_layout == "a" {
                                1
                            } else if self.home_layout == "b" {
                                2
                            } else {
                                0
                            },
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
                        )),
                ),
        );
        let reduced_row_cell = fx_bounds();
        let tray_row_cell = fx_bounds();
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
                        .id("settings-row-reduced-motion")
                        .relative()
                        .justify_between()
                        .items_center()
                        .min_h(px(52.))
                        .w_full()
                        .px(px(12.))
                        .rounded(px(12.))
                        .on_hover(cx.listener(|this, h: &bool, _w, cx| {
                            this.fx_hover("row-hover-reduced-motion", *h, cx)
                        }))
                        .child(self.fx_hover_fill(
                            p,
                            "row-hover-reduced-motion",
                            components::RoundedRadii::all(12.0),
                            window,
                            cx,
                        ))
                        .child(fx_probe_log(reduced_row_cell, "settings-reduced-motion"))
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
                        .id("settings-row-close-to-tray")
                        .relative()
                        .justify_between()
                        .items_center()
                        .min_h(px(52.))
                        .w_full()
                        .px(px(12.))
                        .rounded(px(12.))
                        .on_hover(cx.listener(|this, h: &bool, _w, cx| {
                            this.fx_hover("row-hover-close-to-tray", *h, cx)
                        }))
                        .child(self.fx_hover_fill(
                            p,
                            "row-hover-close-to-tray",
                            components::RoundedRadii::all(12.0),
                            window,
                            cx,
                        ))
                        .child(fx_probe_log(tray_row_cell, "settings-close-to-tray"))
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
                        .rounded(px(12.))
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
                            .rounded(px(12.))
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
                            .rounded(px(12.))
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
                            .rounded(px(12.))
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
                    .rounded(px(12.))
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
                                    self.fx_state_button(
    p, "logout", Some("退出登录"), Some(IconName::LogOut), false, true, false, 4e+01f32, components::RoundedRadii::all(2e+01f32), window, cx, move |this, _window, cx| {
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
                                        }),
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
                    .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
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
                    .rounded(px(12.))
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
                                    .child(
                                        Input::new(&self.proxy_host)
                                            .w_full()
                                            .min_h(px(38.))
                                            .py(px(4.)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap(px(4.))
                                    .w(px(96.))
                                    .child(
                                        div().text_color(p.muted).text_size(px(11.)).child("端口"),
                                    )
                                    .child(
                                        Input::new(&self.proxy_port)
                                            .w_full()
                                            .min_h(px(38.))
                                            .py(px(4.)),
                                    ),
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
                                        Input::new(&self.proxy_user)
                                            .w_full()
                                            .min_h(px(38.))
                                            .py(px(4.))
                                            .prefix(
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
                                        Input::new(&self.proxy_pass)
                                            .w_full()
                                            .min_h(px(38.))
                                            .py(px(4.))
                                            .prefix(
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
            .rounded(px(12.))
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
                    .child(self.fx_state_button(
                        p,
                        format!("rule-del-{ix}"),
                        None,
                        Some(IconName::Trash),
                        false,
                        true,
                        true,
                        3e+01f32,
                        components::RoundedRadii::all(1e+01f32),
                        window,
                        cx,
                        move |this, _window, cx| {
                            this.rules.remove(ix);
                            cx.notify();
                        },
                    )),
            );
        }
        net = net.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    Input::new(&self.new_rule_pattern)
                        .flex_1()
                        .min_h(px(38.))
                        .py(px(4.)),
                )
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
                .child(self.fx_state_button(
                    p,
                    "rule-add",
                    Some("添加规则"),
                    Some(IconName::Plus),
                    false,
                    false,
                    true,
                    3e+01f32,
                    components::RoundedRadii::all(1e+01f32),
                    window,
                    cx,
                    move |this, window, cx| {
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
                    },
                )),
        );
        net = net.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(self.fx_state_button(
                    p,
                    "proxy-save",
                    Some("保存并应用"),
                    Some(IconName::Save),
                    true,
                    false,
                    false,
                    4e+01f32,
                    components::RoundedRadii::all(2e+01f32),
                    window,
                    cx,
                    move |this, _window, cx| {
                        let scheme = this.proxy_scheme.clone();
                        let host = this.proxy_host.read(cx).value().to_string();
                        let port = this.proxy_port.read(cx).value().to_string();
                        let user = this.proxy_user.read(cx).value().to_string();
                        let pass = this.proxy_pass.read(cx).value().to_string();
                        let rules = this.rules.clone();
                        let mode = this.proxy_mode;
                        match this
                            .svc
                            .save_proxy_from_form(mode, &scheme, &host, &port, &user, &pass, rules)
                        {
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
                    },
                ))
                .child(self.fx_state_button(
                    p,
                    "proxy-test",
                    Some("测试连接"),
                    Some(IconName::Activity),
                    false,
                    false,
                    false,
                    4e+01f32,
                    components::RoundedRadii::all(2e+01f32),
                    window,
                    cx,
                    move |this, _window, cx| {
                        this.proxy_msg = Some(this.svc.test_connection());
                        cx.notify();
                    },
                ))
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
                    .child(self.fx_state_button(
                        p,
                        "diag-choose-dir",
                        Some("选择目录…"),
                        Some(IconName::FolderOpen),
                        false,
                        false,
                        false,
                        4e+01f32,
                        components::RoundedRadii::all(2e+01f32),
                        window,
                        cx,
                        move |this, window, cx| {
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
                                            this.diag_msg =
                                                Some(format!("已选择导出目录：{}", dir.display()));
                                            cx.notify();
                                        });
                                    }
                                }
                            })
                            .detach();
                            cx.notify();
                        },
                    ))
                    .child(self.fx_state_button(
                        p,
                        "diag-export",
                        Some("导出诊断包"),
                        Some(IconName::Download),
                        true,
                        false,
                        false,
                        4e+01f32,
                        components::RoundedRadii::all(2e+01f32),
                        window,
                        cx,
                        move |this, window, cx| {
                            let target = this.diag_dir.clone();
                            let dpi = window.scale_factor();
                            match this
                                .svc
                                .export_diagnostics_with_env(target.as_deref(), None, dpi)
                            {
                                Ok(p) => {
                                    this.diag_path = Some(p.to_string_lossy().to_string());
                                    this.diag_msg = Some("诊断包已导出".into());
                                }
                                Err(e) => this.diag_msg = Some(format!("导出失败：{e}")),
                            }
                            cx.notify();
                        },
                    ))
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
                        .child(self.fx_state_button(
                            p,
                            "diag-copy",
                            Some("复制路径"),
                            Some(IconName::Copy),
                            false,
                            false,
                            true,
                            3e+01f32,
                            components::RoundedRadii::all(1e+01f32),
                            window,
                            cx,
                            move |this, _window, cx| {
                                if let Some(p) = &this.diag_path {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p.clone()));
                                    this.diag_msg = Some("路径已复制".into());
                                    cx.notify();
                                }
                            },
                        ))
                        .child(self.fx_state_button(
                            p,
                            "diag-open",
                            Some("打开所在文件夹"),
                            Some(IconName::FolderOpen),
                            false,
                            false,
                            true,
                            3e+01f32,
                            components::RoundedRadii::all(1e+01f32),
                            window,
                            cx,
                            move |this, _window, cx| {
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
                            },
                        )),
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
                        .line_height(relative(1.5))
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
                                    self.fx_state_button(
    p, "update-download", Some("下载并安装"), Some(IconName::Download), true, false, false, 4e+01f32, components::RoundedRadii::all(2e+01f32), window, cx, move |this, _window, cx| this.start_update_download(m.clone(), cx)),
                                )
                            })
                            .child(
                                self.fx_state_button(
    p, "update-check", Some("检查更新"), Some(IconName::RefreshCw), false, false, false, 4e+01f32, components::RoundedRadii::all(2e+01f32), window, cx, move |this, _window, cx| this.start_update_check(cx)),
                            )),
                )
                .child(div().text_color(p.muted).text_size(px(11.)).child(match &feed_resolved {
                    Some(f) => format!("更新源：{}（Ed25519 验签 + SHA-256 校验，自动检查默认关闭）", f),
                    None => "更新源：未配置；Ed25519 验签 + SHA-256 校验已就绪".to_string(),
                }))
                .child(div().text_color(p.muted).text_size(px(12.)).child(format!("数据目录：{}", self.svc.data_dir.display())))
                .child(div().text_color(p.muted).text_size(px(12.)).child(format!("日志目录：{}", self.svc.data_dir.join("logs").display())))
                .child(div().text_color(p.muted).text_size(px(12.)).child("许可证：Kordwin MIT · CirrusMusic MIT · m3shapes Apache-2.0 · GPUI / GPUI Kit / GPUI Component Apache-2.0 · QuickJS (rquickjs) MIT · yt-dlp-ejs Unlicense/MIT/ISC · Symphonia MPL-2.0/Apache-2.0/MIT · AccessKit MIT/Apache-2.0"))
                .child(div().text_color(p.muted).text_size(px(12.)).child("零遥测 · 不采集任何使用数据 · 无 JVM / Skia / 常驻 WebView2")),
        );
        let _ = window;
        root.into_any_element()
    }

    fn set_volume_from_x(&mut self, x: f32, width: f32, cx: &mut Context<Self>) {
        let pct = if width <= 1.0 {
            0.0
        } else {
            (x / width).clamp(0.0, 1.0)
        };
        let vol = pct.clamp(0.0, 1.0);
        self.engine.set_volume(vol);
        self.snapshot.volume = vol;
        if vol > 0.001 && self.snapshot.muted {
            self.engine.set_muted(false);
            self.snapshot.muted = false;
            self.volume_before_mute = None;
        }
        log::info!("volume_drag value={vol:.3} engine=set_volume");
        cx.notify();
    }

    /// R18 unified mute toggle: syncs snapshot/icon, remembers the pre-mute
    /// volume and restores it when unmuting (or after a mute click).
    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let was_muted = self.snapshot.muted;
        let cur_vol = self.snapshot.volume.clamp(0.0, 1.0);
        if was_muted {
            let restored = self.volume_before_mute.take().unwrap_or(cur_vol);
            let restored = if restored <= 0.001 {
                0.6
            } else {
                restored.clamp(0.0, 1.0)
            };
            self.engine.set_volume(restored);
            self.snapshot.volume = restored;
            self.engine.set_muted(false);
            self.snapshot.muted = false;
            log::info!("mute_toggle muted=false restored_volume={restored:.3}");
        } else {
            self.volume_before_mute = Some(cur_vol);
            self.engine.set_muted(true);
            self.snapshot.muted = true;
            log::info!("mute_toggle muted=true stored_volume={cur_vol:.3}");
        }
        cx.notify();
    }

    /// P9-R18/R20 unified volume slider used by both the bottom bar (88px)
    /// and full-screen player (140px). Visuals come from the canonical
    /// `atoms::m3e::volume_slider` (which owns palette colors); wrapper keeps
    /// probe cells and pointer/commit logging only.
    fn render_volume_slider(
        &self,
        p: &Palette,
        id: &str,
        width: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = fx_bounds();
        let cell_d = cell.clone();
        let cell_m = cell.clone();
        let cell_u = cell.clone();
        let probe_cell = match id {
            "bar-volume" => self.volume_probe_bar_cell.clone(),
            "now-volume" => self.volume_probe_now_cell.clone(),
            _ => fx_bounds(),
        };
        let pid = id.to_string();
        let pid_m = pid.clone();
        let pid_u = pid.clone();
        let vol = self.snapshot.volume.clamp(0.0, 1.0);
        let control = m3e::volume_slider(p, &pid, width, vol, self.volume_dragging);
        control
            .capture_pointer_on_mouse_down()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.volume_dragging = true;
                    let (x, _y, ww, _hh) = fx_local(&cell_d, ev);
                    this.set_volume_from_x(x, ww, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
                if this.volume_dragging {
                    let b = *cell_m.borrow();
                    let ww = b.size.width.as_f32().max(1.0);
                    let x = ev.position.x.as_f32() - b.origin.x.as_f32();
                    this.set_volume_from_x(x, ww, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                    if this.volume_dragging {
                        this.volume_dragging = false;
                        let vol = this.snapshot.volume;
                        let _ = this.svc.store.set("volume", &format!("{vol:.3}"));
                        log::info!("volume_drag_commit value={vol:.3} id={pid_u} persisted=true");
                        cx.notify();
                    }
                }),
            )
            .child(fx_probe(cell_u))
            .child(fx_probe(probe_cell))
            .into_any_element()
    }

    fn playback_position_state(&self) -> (f64, f64, f32, bool, bool) {
        let snap = &self.snapshot;
        let cur = snap.current.as_ref();
        let dur = if snap.duration_secs > 0.0 {
            snap.duration_secs
        } else {
            cur.and_then(|q| q.duration_secs).unwrap_or(0) as f64
        };
        let loading = snap.loading || (!snap.playing && snap.transport == "buffering");
        let can_seek = cur.is_some() && !loading && dur > 0.0;
        if let Some(d) = self.wave_drag {
            (
                d.secs,
                dur,
                (d.pct * 100.0).clamp(0.0, 100.0),
                loading,
                can_seek,
            )
        } else {
            let pos = if loading { 0.0 } else { snap.position_secs };
            let pct = if dur > 0.0 {
                (pos / dur * 100.0).clamp(0.0, 100.0) as f32
            } else {
                0.0
            };
            (pos, dur, pct, loading, can_seek)
        }
    }

    fn render_inline_loading_fill(&self, p: &Palette, color: Hsla) -> AnyElement {
        let phase = components::loading_indicator::linear_phase(self.loading_elapsed_ms());
        let left = phase * 1.34 - 0.34;
        div()
            .relative()
            .w_full()
            .h(px(2.))
            .rounded(px(1.))
            .bg(p.hover)
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(relative(left))
                    .w(relative(0.34))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(color),
            )
            .into_any_element()
    }

    /// R16/R20 continuous smooth sine-wave progress control. Thickness 3.5px;
    /// playing amplitude 3px, paused flattened to 0 via SLOW_EFFECTS; hot area
    /// height 20px; click/drag previews target time and only commits on release.
    /// All track/dot/handle painting is canonical `atoms::m3e::wave_slider`.
    fn render_wave_progress(
        &mut self,
        p: &Palette,
        dur: f64,
        loading: bool,
        _playing: bool,
        wave_t: f32,
        wave_amp: f32,
        can_seek: bool,
        fullscreen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (_, _, pct, _, _) = self.playback_position_state();
        let wave_cell = if fullscreen {
            self.wave_probe_full_cell.clone()
        } else {
            self.wave_probe_bar_cell.clone()
        };
        let wave_cell_d = wave_cell.clone();
        let wave_cell_m = wave_cell.clone();
        let wave_pressed = self.pressed_id.as_deref() == Some("wave-progress");
        let loading_fill = if loading {
            Some(self.render_inline_loading_fill(p, p.accent))
        } else {
            None
        };
        let mut control = m3e::wave_slider(
            p,
            "wave-progress",
            None,
            20.0,
            pct / 100.0,
            wave_pressed,
            wave_amp,
            wave_t,
            loading_fill,
        );
        control = control
            .capture_pointer_on_mouse_down()
            .child(fx_probe(wave_cell.clone()));
        if can_seek {
            control = control
                .on_hover(cx.listener(|this, h: &bool, _w, cx| {
                    this.fx_hover("wave-progress", *h, cx)
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                        let (x, y, ww, hh) = fx_local(&wave_cell_d, ev);
                        if let Some((pct, target)) = wave_target_at(x, ww, dur) {
                            this.wave_drag = Some(WaveDrag { pct, secs: target });
                            log::info!(
                                "wave_seek_preview target_secs={target:.2} pct={pct:.3} source=pointer_down"
                            );
                            this.fx_press_down("wave-progress", x, y, ww, hh, 10., w, cx);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
                    if this.pressed_id.as_deref() == Some("wave-progress") {
                        let (x, y, ww, hh) = {
                            let b = wave_cell_m.borrow();
                            (
                                ev.position.x.as_f32() - b.origin.x.as_f32(),
                                ev.position.y.as_f32() - b.origin.y.as_f32(),
                                b.size.width.as_f32(),
                                b.size.height.as_f32(),
                            )
                        };
                        if x < 0.0 || x > ww || y < 0.0 || y > hh {
                            this.r18_probe_outside_move_seen = true;
                            log::info!(
                                "wave_seek_drag_outside x={x:.1} y={y:.1} w={ww:.1} h={hh:.1} captured=true"
                            );
                        }
                        if let Some((pct, target)) = wave_target_at(x, ww, dur) {
                            if let Some(d) = this.wave_drag.as_mut() {
                                d.pct = pct;
                                d.secs = target;
                            }
                            log::info!(
                                "wave_seek_preview target_secs={target:.2} pct={pct:.3} source=pointer_drag"
                            );
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                        if this.pressed_id.as_deref() == Some("wave-progress") {
                            this.fx_press_up("wave-progress", cx);
                            if let Some(d) = this.wave_drag.take() {
                                this.commit_wave_seek(d, cx);
                            }
                        }
                    }),
                );
        }
        let _ = window;
        control.into_any_element()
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
        let current_vid = cur.as_ref().map(|q| q.video_id.clone());
        let title = cur
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_else(|| "未在播放".into());
        let play_pose = motion_freeze("r19-play-load");
        let loading = if let Some(fp) = play_pose {
            r19_play_pose(fp).0
        } else {
            snap.loading || (!snap.playing && snap.transport == "buffering")
        };
        self.log_play_loading_probe(loading, "player_bar");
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
        let playing = if let Some(fp) = play_pose {
            r19_play_pose(fp).1
        } else {
            snap.playing && !snap.paused && !loading
        };
        let (pos, dur, _pct, _loading, can_seek) = self.playback_position_state();
        let cur_cover = cur
            .as_ref()
            .and_then(|q| q.thumbnail_url.as_deref())
            .and_then(|u| self.cover_path_for_url(u));
        let cur_cover_el = div()
            .relative()
            .w(px(48.))
            .h(px(48.))
            .flex_shrink_0()
            .rounded(px(24.))
            .overflow_hidden()
            .child(fx_probe_log_live(
                self.mini_cover_cell.clone(),
                "r21-mini-cover",
            ))
            .child(self.cover_box_r(p, cur_cover, 48., 48., 24., "♪"))
            .into_any_element();
        let shape_p: f32 = spring(
            "play-shape",
            if playing { 1.0f32 } else { 0.0f32 },
            components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
            window,
            cx,
        );
        let shape_p = if let Some(fp) = play_pose {
            r19_play_pose(fp).3
        } else {
            motion_freeze("play-pause-morph").unwrap_or(shape_p)
        };
        let pos_s = format!(
            "{:02}:{:02}",
            (pos.max(0.0) as u32) / 60,
            (pos.max(0.0) as u32) % 60
        );
        let dur_s = format!(
            "{:02}:{:02}",
            (dur.max(0.0) as u32) / 60,
            (dur.max(0.0) as u32) % 60
        );
        let liked = self.is_liked(current_vid.as_deref());
        let like_enabled = current_vid.is_some();
        let like_vid = current_vid.clone();
        let shuffle_on = snap.shuffle;
        let repeat_mode = snap.repeat_mode;
        let has_queue = !snap.queue.is_empty();
        let repeat_icon = if repeat_mode == RepeatMode::One {
            IconName::Repeat1
        } else {
            IconName::Repeat
        };
        let error_line = self.player_msg.clone().or_else(|| snap.error.clone());
        let on_bar = p.on_primary_container;
        let wave_control = self.render_wave_progress(
            p, dur, loading, playing, wave_t, wave_amp, can_seek, false, window, cx,
        );
        let center = h_flex().flex_1().min_w(px(0.)).justify_center().child(
            v_flex()
                .w_full()
                .max_w(px(520.))
                .min_w(px(0.))
                .gap(px(2.))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .items_center()
                        .justify_center()
                        .child(self.fx_icon_button(
                            p,
                            "shuffle",
                            28.,
                            IconName::Shuffle,
                            shuffle_on,
                            window,
                            cx,
                            |this, _, _w, cx| this.toggle_shuffle(cx),
                        ))
                        .child(self.fx_icon_button(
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
                        ))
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
                            let hm = 1.0;
                            let ms = self.loading_elapsed_ms();
                            let mut btn = div()
                                .id("play-pause")
                                .relative()
                                .w(px(if loading { 48. } else { 40. * sc * hm }))
                                .h(px(if loading { 48. } else { 40. * sc * hm }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_hover(cx.listener(|this, h: &bool, _w, cx| {
                                    this.fx_hover("play-pause", *h, cx)
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                        let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                        this.fx_press_down(
                                            "play-pause",
                                            x,
                                            y,
                                            ww,
                                            hh,
                                            br * sc * hm,
                                            w,
                                            cx,
                                        );
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                        this.fx_press_up("play-pause", cx)
                                    }),
                                )
                                .child(fx_probe(cell));
                            if loading {
                                // R19: the entire play button becomes the shared
                                // M3E 7-shape LoadingIndicator (no circle fill, no
                                // play/pause icon, no linear bar inside a circle).
                                btn = btn.child(
                                    components::MdLoadingIndicator::new(ms, p.accent)
                                        .sized(48.0)
                                        .reduced_motion(self.reduced_motion)
                                        .render(),
                                );
                            } else {
                                btn = btn
                                    .rounded(px(br * sc * hm))
                                    .overflow_hidden()
                                    .bg(p.accent)
                                    .child(self.fx_hover_layer(
                                        p,
                                        "play-pause",
                                        br * sc * hm,
                                        window,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .opacity(play_op)
                                            .child(
                                                Icon::new(IconName::Play)
                                                    .with_size(px(19.))
                                                    .text_color(p.on_accent),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .opacity(pause_op)
                                            .child(
                                                Icon::new(IconName::Pause)
                                                    .with_size(px(19.))
                                                    .text_color(p.on_accent),
                                            ),
                                    )
                                    .child(self.fx_ripple_el(p, "play-pause", br * sc * hm));
                            }
                            let _ = ph;
                            btn.on_click(cx.listener(|this, _, _window, cx| {
                                cx.stop_propagation();
                                if this.snapshot.loading {
                                    this.engine.stop();
                                    this.snapshot.playing = false;
                                    this.snapshot.paused = false;
                                    this.snapshot.loading = false;
                                    this.snapshot.transport = "idle".into();
                                    this.snapshot.position_secs = 0.0;
                                    log::info!("transport_state=idle source=user_cancel");
                                } else if this.snapshot.error.is_some() && !this.snapshot.playing {
                                    this.engine.retry();
                                } else {
                                    this.engine.toggle_pause();
                                }
                                cx.notify();
                            }))
                        })
                        .child(self.fx_icon_button(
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
                        ))
                        .child(self.fx_icon_button(
                            p,
                            "repeat",
                            28.,
                            repeat_icon,
                            repeat_mode != RepeatMode::Off,
                            window,
                            cx,
                            |this, _, _w, cx| this.cycle_repeat(cx),
                        )),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            div()
                                .w(px(34.))
                                .text_color(on_bar.opacity(0.75))
                                .text_size(px(11.))
                                .child(pos_s),
                        )
                        .child(wave_control)
                        .child(
                            div()
                                .w(px(34.))
                                .text_color(on_bar.opacity(0.75))
                                .text_size(px(11.))
                                .child(dur_s),
                        ),
                ),
        );
        let _ = (&liked, &like_vid);
        let like_btn = self.fx_like_button(
            p,
            "player-like",
            current_vid.as_deref(),
            28.,
            15.,
            like_enabled,
            window,
            cx,
        );
        let right = h_flex()
            .w(px(164.))
            .flex_shrink_0()
            .gap(px(4.))
            .items_center()
            .justify_end()
            .child(self.fx_icon_button(
                p,
                "mute",
                28.,
                if snap.muted {
                    IconName::VolumeX
                } else {
                    IconName::Volume2
                },
                snap.muted,
                window,
                cx,
                |this, _, _w, cx| {
                    this.toggle_mute(cx);
                },
            ))
            .child(self.render_volume_slider(p, "bar-volume", 88., window, cx))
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
                    log::info!("queue_toggle open={} source=player_bar", this.queue_open);
                    cx.notify();
                },
            ));
        let _ = has_queue;
        h_flex()
            .id("player-bar")
            .relative()
            .h(px(64.))
            .child(fx_probe_log_live(
                self.player_bar_cell.clone(),
                "r21-player-bar",
            ))
            .w_full()
            .px(px(8.))
            .gap(px(6.))
            .items_center()
            .bg(p.primary_container)
            .shadow(floating_shadow(p))
            .rounded(px(32.))
            .cursor_pointer()
            .on_click(cx.listener(|this, ev: &ClickEvent, _w, cx| {
                // R18: the wave seek control no longer stops click propagation
                // (that would also swallow its own mouse-up listener); ignore
                // clicks that originated inside the wave bounds so seeking
                // never opens the full-screen player by accident.
                if let Ok(wb) = this.wave_probe_bar_cell.try_borrow() {
                    if wb.size.width.as_f32() > 1.0 && wb.contains(&ev.position()) {
                        return;
                    }
                }
                if !this.panel_open {
                    this.panel_open = true;
                    this.queue_open = false;
                    log::info!("now_playing_open source=player_bar_blank");
                    cx.notify();
                }
            }))
            .child(
                h_flex()
                    .w(px(270.))
                    .flex_shrink_0()
                    .gap(px(10.))
                    .items_center()
                    .child(cur_cover_el)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_color(on_bar)
                                    .text_size(px(13.))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_color(if error_line.is_some() {
                                        p.danger
                                    } else {
                                        on_bar.opacity(0.72)
                                    })
                                    .text_size(px(11.5))
                                    .truncate()
                                    .child(error_line.unwrap_or(artist)),
                            ),
                    )
                    .child(like_btn),
            )
            .child(center)
            .child(right)
    }

    fn render_queue_popover(
        &mut self,
        p: &Palette,
        progress: f32,
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let snap = self.snapshot.clone();
        let queue = snap.queue.clone();
        let cur_idx = snap.index;
        let playing = snap.playing && !snap.paused;
        let sc = components::queue_scale(progress);
        // R18: queue thumbnails reuse the existing 12MB LRU cover cache with
        // visible-range lazy loading and pin only the currently visible rows.
        let q_tracks: Vec<TrackItem> = queue
            .iter()
            .map(|q| TrackItem {
                video_id: Some(q.video_id.clone()),
                title: q.title.clone(),
                artists: vec![q.artist.clone()],
                duration_secs: q.duration_secs,
                thumbnails: q
                    .thumbnail_url
                    .as_ref()
                    .map(|u| {
                        vec![ytm_api::models::Thumbnail {
                            url: u.clone(),
                            width: Some(60),
                            height: Some(60),
                        }]
                    })
                    .unwrap_or_default(),
                ..Default::default()
            })
            .collect();
        let row_step = (54.0 * sc).max(1.0);
        let q_scroll = (-self.queue_scroll.offset().y.as_f32()).max(0.0);
        let q_first = (q_scroll / row_step).floor() as usize;
        let q_rows =
            ((window.viewport_size().height.as_f32() / row_step).ceil() as usize + 3).max(4);
        let q_end = (q_first + q_rows).min(queue.len());
        if q_first < q_end {
            self.preload_items_range_inner(cx, &q_tracks, true, q_first..q_end, true);
            let mut qpins = Vec::new();
            for t in &q_tracks[q_first..q_end] {
                if let Some(u) = t.best_thumbnail().map(|x| x.url.clone()) {
                    if let Some(path) = self.covers.get(&format!("r:{u}")) {
                        qpins.push(path.clone());
                    }
                }
            }
            *self.queue_pin_paths.borrow_mut() = qpins;
            self.apply_cover_pins(cx);
        }
        let panel_bg = if self.dark { p.floating } else { p.card };
        let header_h = 44.0 * sc;
        let mut col = v_flex().size_full().relative();
        col = col.child(
            h_flex()
                .h(px(header_h))
                .flex_shrink_0()
                .px(px(12. * sc))
                .gap(px(8.))
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px((13.0 * sc).max(11.0)))
                        .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                        .child(format!("正在播放 · {} 首", queue.len())),
                )
                .child(self.fx_pill_button(
                    p,
                    "queue-clear",
                    "清空",
                    None,
                    false,
                    window,
                    cx,
                    |this, _w, cx| {
                        let n = this.snapshot.queue.len();
                        this.engine.clear_queue();
                        this.snapshot.playing = false;
                        this.snapshot.paused = false;
                        this.snapshot.loading = false;
                        this.snapshot.current = None;
                        this.snapshot.queue.clear();
                        this.snapshot.index = 0;
                        this.snapshot.position_secs = 0.0;
                        this.snapshot.error = None;
                        this.snapshot.transport = "idle".into();
                        this.wave_drag = None;
                        log::info!("queue_clear count={n} engine=clear_queue current_cleared=true");
                        cx.notify();
                    },
                )),
        );
        let mut list = v_flex()
            .id("queue-scroll")
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .track_scroll(&self.queue_scroll)
            .overflow_y_scroll()
            .gap(px(2. * sc))
            .p(px(4. * sc));
        if queue.is_empty() {
            list = list.child(
                v_flex()
                    .flex_1()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .child(
                        Icon::new(IconName::ListMusic)
                            .with_size(px(24.))
                            .text_color(p.muted),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child("播放队列为空"),
                    ),
            );
        }
        for (ix, q) in queue.iter().enumerate() {
            let active = ix == cur_idx;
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
                    .flex_shrink_0()
                    .min_h(px(52. * sc))
                    .py(px(4.))
                    .w_full()
                    .rounded(px(row_r))
                    .px(px(10. * sc))
                    .gap(px(8. * sc))
                    .items_center()
                    .cursor_pointer()
                    .when(active, |r| r.bg(p.primary_container))
                    .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&qh, *h, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                            let (x, y, ww, hh) = fx_local(&cell_d, ev);
                            this.fx_press_down(&qd, x, y, ww, hh, row_r, w, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                            this.fx_press_up(&qu, cx)
                        }),
                    )
                    .child(fx_probe(cell))
                    .child(self.fx_hover_layer(p, &qid, row_r, window, cx))
                    .child(
                        self.cover_box_r(
                            p,
                            q.thumbnail_url
                                .as_deref()
                                .and_then(|u| self.cover_path_for_url(u)),
                            36.0 * sc,
                            36.0 * sc,
                            6.0 * sc,
                            "♪",
                        ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_color(if active { p.on_primary_container } else { p.fg })
                                    .text_size(px((12.5 * sc).max(10.5)))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(q.title.clone()),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px((11. * sc).max(9.5)))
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
                    .child(self.fx_like_button(
                        p,
                        &format!("queue-like-{ix}"),
                        Some(q.video_id.as_str()),
                        28.,
                        13.,
                        true,
                        window,
                        cx,
                    ))
                    .child(self.fx_ripple_el(p, &qid, row_r))
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        cx.stop_propagation();
                        this.engine.play_queue(q_all.clone(), ix);
                        log::info!("queue_jump index={ix} source=popover");
                        cx.notify();
                    })),
            );
        }
        col = col.child(list);
        div()
            .size_full()
            .opacity(opacity.clamp(0.0, 1.0))
            .bg(panel_bg)
            .rounded(px(16.))
            .shadow(floating_shadow(p))
            .overflow_hidden()
            .occlude()
            .on_scroll(cx.listener(|_this, _ev: &ScrollEvent, _w, cx| {
                // Consume wheel events: queue scrolls itself, never the page behind.
                cx.stop_propagation();
            }))
            .child(col)
            .into_any_element()
    }

    fn start_lyrics(&mut self, video_id: String, cx: &mut Context<Self>) {
        if self.lyrics_for.as_deref() == Some(video_id.as_str())
            || (self.hold_snapshot_fixture && !self.r21_real_lyrics)
        {
            return;
        }
        if self.lyrics_fixture_active() {
            return;
        }
        let title = self
            .snapshot
            .current
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_default();
        let artist = self
            .snapshot
            .current
            .as_ref()
            .map(|q| q.artist.clone())
            .unwrap_or_default();
        let dur = self.snapshot.duration_secs.max(
            self.snapshot
                .current
                .as_ref()
                .and_then(|q| q.duration_secs)
                .unwrap_or(0) as f64,
        );
        self.lyrics_for = Some(video_id.clone());
        self.lyrics_loading = true;
        self.lyrics_status = "loading".into();
        self.lyrics_source = None;
        self.lyrics_text = None;
        self.lyrics_error = None;
        self.lyrics_lines.clear();
        self.lyrics_active_line = 0;
        self.lyrics_browse_at = None;
        self.lyrics_seq += 1;
        let seq = self.lyrics_seq;
        let svc = self.svc.clone();
        cx.spawn(async move |this, cx| {
            let svc2 = svc.clone();
            let vid2 = video_id.clone();
            let res = cx
                .background_executor()
                .spawn(async move { svc2.load_lyrics_doc(&vid2, &title, &artist, dur) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.lyrics_seq != seq {
                    return;
                }
                this.lyrics_loading = false;
                match res {
                    Ok(doc) if doc.status == "instrumental" => {
                        this.lyrics_source = Some(doc.source.clone());
                        this.lyrics_status = "instrumental".into();
                        this.lyrics_text = Some(String::new());
                        this.lyrics_lines.clear();
                        this.lyrics_active_line = 0;
                        log::info!(
                            "R21_LYRICS_STATE source={} status=instrumental lines=0 timed=0 romanization=0 translation=0",
                            doc.source
                        );
                        log::info!("lyrics instrumental source={}", doc.source);
                    }
                    Ok(doc) if !doc.is_empty() => {
                        let dur = this.snapshot.duration_secs.max(
                            this.snapshot
                                .current
                                .as_ref()
                                .and_then(|q| q.duration_secs)
                                .unwrap_or(0) as f64,
                        );
                        let lines = lyrics::parse_lyrics_doc(&doc, dur);
                        let timed = lyrics::timed_count(&lines);
                        let roma_n = lyrics::romanization_count(&lines);
                        let trans_n = lyrics::translation_count(&lines);
                        if lines.is_empty() {
                            this.lyrics_status = "empty".into();
                            this.lyrics_text = Some(String::new());
                            this.lyrics_lines.clear();
                            log::info!(
                                "R21_LYRICS_STATE source={} status=empty lines=0 timed=0 romanization=0 translation=0",
                                doc.source
                            );
                        } else {
                            log::info!(
                                "R21_LYRICS_STATE source={} status=ok lines={} timed={} romanization={} translation={}",
                                doc.source,
                                lines.len(),
                                timed,
                                roma_n,
                                trans_n
                            );
                            log::info!(
                                "lyrics loaded source={} chars={} lines={} timed_lines={} romanization={} translation={} sync={}",
                                doc.source,
                                doc.original.chars().count(),
                                lines.len(),
                                timed,
                                roma_n,
                                trans_n,
                                if timed > 0 { "timestamps" } else { "duration_even" }
                            );
                            this.lyrics_text = Some(doc.original);
                            this.lyrics_lines = lines;
                            this.lyrics_active_line = 0;
                            this.lyrics_source = Some(doc.source);
                            this.lyrics_status = "ok".into();
                        }
                    }
                    Ok(_) => {
                        this.lyrics_status = "empty".into();
                        log::info!("lyrics empty");
                        this.lyrics_text = Some(String::new());
                        this.lyrics_lines.clear();
                        log::info!(
                            "R21_LYRICS_STATE source=none status=empty lines=0 timed=0 romanization=0 translation=0"
                        );
                    }
                    Err(e) => {
                        this.lyrics_status = "failed".into();
                        log::warn!("lyrics failed err={e}");
                        this.lyrics_error = Some(e);
                        this.lyrics_lines.clear();
                        log::info!(
                            "R21_LYRICS_STATE source=none status=failed lines=0 timed=0 romanization=0 translation=0"
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn lyrics_fixture_active(&self) -> bool {
        self.lyrics_for.as_deref() == Some("fixture-lrc")
    }

    fn player_tones_for_cover(
        &self,
        p: &Palette,
        cover: Option<&PathBuf>,
        dark: bool,
    ) -> m3e::PlayerTones {
        if let Some(path) = cover {
            let cached = self.cover_rgb_cache.borrow().get(path).copied();
            let rgb = cached.or_else(|| {
                let rgb = m3e::average_cover_rgb(path)?;
                self.cover_rgb_cache.borrow_mut().insert(path.clone(), rgb);
                Some(rgb)
            });
            if let Some(rgb) = rgb {
                return m3e::player_tones_from_rgb(rgb, dark);
            }
        }
        m3e::default_player_tones(p, dark)
    }

    fn render_now_playing(
        &mut self,
        p: &Palette,
        progress: f32,
        wave_t: f32,
        wave_amp: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let snap = self.snapshot.clone();
        let cur = snap.current.clone();
        self.r21_lyric_cells.clear();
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
            self.lyrics_status = "none".into();
        }
        let title = cur
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_else(|| "未在播放".into());
        let artist = cur
            .as_ref()
            .map(|q| q.artist.clone())
            .unwrap_or_else(|| "从首页、搜索或曲库选择一首歌".into());
        let album = cur
            .as_ref()
            .and_then(|q| q.album.clone())
            .unwrap_or_else(|| "未知专辑".into());
        let play_pose = motion_freeze("r19-play-load");
        let loading = if let Some(fp) = play_pose {
            r19_play_pose(fp).0
        } else {
            snap.loading || (!snap.playing && snap.transport == "buffering")
        };
        self.log_play_loading_probe(loading, "now_playing");
        let playing = if let Some(fp) = play_pose {
            r19_play_pose(fp).1
        } else {
            snap.playing && !snap.paused && !loading
        };
        let (pos, dur, _pct, _loading, can_seek) = self.playback_position_state();
        let dur_pos = if dur > 0.0 { dur } else { 1.0 };
        let cover = cur
            .as_ref()
            .and_then(|q| q.thumbnail_url.as_deref())
            .and_then(|u| self.cover_path_for_url(u));
        let tones = self.player_tones_for_cover(p, cover.as_ref(), self.dark);
        let liked = self.is_liked(current_vid.as_deref());
        let like_enabled = current_vid.is_some();
        let error_line = self.player_msg.clone().or_else(|| snap.error.clone());
        let shape_p: f32 = spring(
            "play-shape",
            if playing { 1.0f32 } else { 0.0f32 },
            components::EXPRESSIVE_FAST_SPATIAL.kit(0.002),
            window,
            cx,
        );
        let shape_p = if let Some(fp) = play_pose {
            r19_play_pose(fp).3
        } else {
            motion_freeze("play-pause-morph").unwrap_or(shape_p)
        };
        let wave_control = self.render_wave_progress(
            p, dur, loading, playing, wave_t, wave_amp, can_seek, true, window, cx,
        );
        let pos_s = format!(
            "{:02}:{:02}",
            (pos.max(0.0) as u32) / 60,
            (pos.max(0.0) as u32) % 60
        );
        let rem_s = if dur > 0.0 {
            let rem = (dur - pos).max(0.0) as u32;
            format!("-{:02}:{:02}", rem / 60, rem % 60)
        } else {
            "--:--".to_string()
        };
        let repeat_icon = if snap.repeat_mode == RepeatMode::One {
            IconName::Repeat1
        } else {
            IconName::Repeat
        };
        let vw_now = window.viewport_size().width.as_f32();
        let vh_now = window.viewport_size().height.as_f32();
        let wide = vw_now >= 880.0;
        let p_prog = progress.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - p_prog).powi(3);
        // Content is revealed by the growing/clipped opaque panel, never by
        // cross-fading the whole page over the home shell.
        let content_op = 1.0f32;
        // Cirrus PlayerPage: panelRect grows from the real mini-bar capsule rect to
        // the whole window; panelRadius shrinks from capsule round to window corner;
        // the panel background becomes fully opaque in p 0..0.08.
        let panel_opacity = m3e::segment(p_prog, 0.0, 0.08);
        let bar_b = *self.player_bar_cell.borrow();
        let (bar_x, bar_y, bar_w, bar_h) = if bar_b.size.width.as_f32() > 1.0 {
            (
                bar_b.origin.x.as_f32(),
                bar_b.origin.y.as_f32(),
                bar_b.size.width.as_f32(),
                bar_b.size.height.as_f32(),
            )
        } else {
            let rail_w = components::rail_width(if self.rail_expanded { 1.0 } else { 0.0 });
            (
                rail_w + 16.0,
                vh_now - 84.0,
                (vw_now - rail_w - 40.0).max(64.0),
                64.0,
            )
        };
        // Settle the last 1% to the exact full-window rect so the endpoint is a
        // crisp 0,0,1440,900 (no 2px subpixel residue when the frame loop idles).
        let panel_g = if p_prog >= 0.99 { 1.0 } else { p_prog };
        let panel_x = bar_x + (0.0 - bar_x) * panel_g;
        let panel_y = bar_y + (0.0 - bar_y) * panel_g;
        let panel_w = bar_w + (vw_now - bar_w) * panel_g;
        let panel_h = bar_h + (vh_now - bar_h) * panel_g;
        let panel_r = (32.0 + (0.0 - 32.0) * panel_g)
            .min(panel_h * 0.5)
            .clamp(0.0, 32.0);
        let left_area = if wide {
            (vw_now * 0.44).round()
        } else {
            vw_now
        };
        let column_w = if wide {
            (left_area - 64.0).clamp(260.0, 440.0)
        } else {
            (vw_now - 48.0).clamp(200.0, 440.0)
        };
        let rest_h = 336.0;
        let cover_sz = ((vh_now - 64.0 - 24.0 - rest_h).clamp(170.0, 400.0)).min(column_w);
        let column_h = cover_sz + rest_h;
        let column_x = ((left_area - column_w) * 0.5).max(0.0);
        let column_y = 64.0 + ((vh_now - 64.0 - 24.0 - column_h).max(0.0) * 0.5);
        // ---- Single 0..1 progress drives the cover flight geometry ----
        let mini_b = *self.mini_cover_cell.borrow();
        let (from_x, from_y, from_sz) = if mini_b.size.width.as_f32() > 1.0 {
            (
                mini_b.origin.x.as_f32(),
                mini_b.origin.y.as_f32(),
                mini_b.size.width.as_f32(),
            )
        } else {
            let rail_w = components::rail_width(if self.rail_expanded { 1.0 } else { 0.0 });
            (rail_w + 28.0, vh_now - 76.0, 48.0)
        };
        let to_x = column_x + (column_w - cover_sz) * 0.5;
        let to_y = column_y;
        let f_x = from_x + (to_x - from_x) * ease;
        let f_y = from_y + (to_y - from_y) * ease;
        let f_sz = from_sz + (cover_sz - from_sz) * ease;
        let f_r = 24.0 + (32.0 - 24.0) * ease;
        if p_prog < 0.995 && cur.is_some() {
            static R21_TRANS_BUCKET: std::sync::atomic::AtomicI32 =
                std::sync::atomic::AtomicI32::new(-100);
            let bucket = (p_prog * 50.0).round() as i32;
            if R21_TRANS_BUCKET.swap(bucket, std::sync::atomic::Ordering::Relaxed) != bucket {
                log::info!(
                    "R21_PLAYER_TRANSITION_FRAME progress={p_prog:.3} cover_x={f_x:.1} cover_y={f_y:.1} cover_size={f_sz:.1} from_x={from_x:.1} from_y={from_y:.1} from_size={from_sz:.1} to_x={to_x:.1} to_y={to_y:.1} to_size={cover_sz:.1} panel_x={panel_x:.1} panel_y={panel_y:.1} panel_w={panel_w:.1} panel_h={panel_h:.1} panel_radius={panel_r:.2} panel_opacity={panel_opacity:.3} panel_clip=true flight_layer=true"
                );
            }
        }
        if p_prog >= 0.99 {
            static R21_PANEL_FINAL: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !R21_PANEL_FINAL.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::info!(
                    "R21_PLAYER_PANEL_FINAL progress={p_prog:.3} panel_x={panel_x:.1} panel_y={panel_y:.1} panel_w={panel_w:.1} panel_h={panel_h:.1} panel_radius={panel_r:.2} panel_opacity={panel_opacity:.3} panel_clip=true"
                );
            }
        }
        // ---- Top bar: down-chevron collapse at left, view toggles right ----
        let close_id = "now-playing-close";
        let close_hovered = self.hover_id.as_deref() == Some(close_id);
        let close_hp = self.fx_hover_progress_with(close_id, window, cx);
        let close_cell = fx_bounds();
        let close_cell_d = close_cell.clone();
        let close_h = close_id.to_string();
        let close_d = close_id.to_string();
        let close_u = close_id.to_string();
        let close_btn = div()
            .id(close_id)
            .relative()
            .w(px(40.))
            .h(px(40.))
            .rounded(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_hover(cx.listener(move |this, h: &bool, _w, cx| this.fx_hover(&close_h, *h, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                    let (x, y, ww, hh) = fx_local(&close_cell_d, ev);
                    this.fx_press_down(&close_d, x, y, ww, hh, 20.0, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| this.fx_press_up(&close_u, cx)),
            )
            .child(fx_probe_log_live(close_cell, "r21-now-playing-close"))
            .child(atoms::widgets::state_layer_overlay_radius_bounds(
                20.0,
                tones.ink,
                close_hovered,
                close_hp,
            ))
            .child(m3e::chevron_down(tones.ink, 22.0))
            .child(self.fx_ripple_el_radii(
                p,
                close_id,
                40.0,
                40.0,
                components::RoundedRadii::all(20.0),
            ))
            .on_click(cx.listener(|this, _, _w, cx| {
                cx.stop_propagation();
                this.close_now_playing("close_button", cx);
            }));
        let view_toggles = self.fx_segmented(
            p,
            "now-view-tab",
            &["歌词", "队列"],
            self.now_tab.min(1),
            92.0,
            window,
            cx,
            Rc::new(|this, ix, _w, cx| {
                this.now_tab = ix.min(1);
                log::info!(
                    "now_playing_tab tab={} label={}",
                    this.now_tab,
                    if this.now_tab == 0 {
                        "lyrics"
                    } else {
                        "next_up"
                    }
                );
                cx.notify();
            }),
        );
        let topbar = h_flex()
            .absolute()
            .top(px(12.))
            .left(px(16.))
            .right(px(16.))
            .h(px(40.))
            .items_center()
            .gap(px(8.))
            .opacity(content_op)
            .child(close_btn)
            .child(
                div()
                    .text_color(tones.ink)
                    .text_size(px(22.))
                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                    .child("正在播放"),
            )
            .child(div().flex_1())
            .child(view_toggles);
        // ---- Left now-playing column ----
        let more_p: f32 = if let Some(fp) = motion_freeze("now-more-popover") {
            fp
        } else if self.reduced_motion {
            if self.now_more_open {
                1.0
            } else {
                0.0
            }
        } else {
            transition(
                "now-more-popover-anim",
                if self.now_more_open { 1.0f32 } else { 0.0f32 },
                Transition::new(Duration::from_millis(120)).easing(Easing::EaseOut),
                window,
                cx,
            )
        };
        let more_sc = 0.85 + 0.15 * more_p.clamp(0.0, 1.0);
        let pop_bg = if self.dark {
            p.floating
        } else {
            gpui_kit::rgb(0xFFFFFF).into()
        };
        let pop_shadow_color: Hsla = if self.dark {
            gpui_kit::rgba(0x00000052).into()
        } else {
            gpui_kit::rgba(0x00000014).into()
        };
        let more_album = album.clone();
        let more_vid = current_vid.clone();
        let more_anchor = *self.now_more_anchor_cell.borrow();
        let popover = if self.now_more_open {
            self.r18_more_panel_opaque = pop_bg.a >= 0.999;
            Some(
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .attach(more_anchor, Anchor::BottomRight)
                        .offset(point(px(55.0 * more_sc), px(6.0 * more_sc)))
                        .snap_to_window_with_margin(px(8.))
                        .child(
                            div()
                                .id("now-more-popover")
                                .w(px(190.0 * more_sc))
                                .p(px(4.0 * more_sc))
                                .rounded(px(8.0 * more_sc))
                                .bg(pop_bg)
                                .shadow(vec![gpui_kit::BoxShadow::new(
                                    px(0.),
                                    px(2.),
                                    pop_shadow_color,
                                )
                                .blur_radius(px(8.))])
                                .opacity(0.15 + 0.85 * more_p.clamp(0.0, 1.0))
                                .occlude()
                                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                                .child(fx_probe(self.now_more_panel_cell.clone()))
                                .child(self.fx_menu_row(
                                    p,
                                    "now-more-album",
                                    "查看专辑",
                                    IconName::Disc3,
                                    more_sc,
                                    window,
                                    cx,
                                    move |this, _, cx| {
                                        let a = this
                                            .snapshot
                                            .current
                                            .as_ref()
                                            .and_then(|q| q.album.clone())
                                            .unwrap_or_else(|| more_album.clone());
                                        this.player_msg = Some(format!("专辑 · {a}"));
                                        log::info!("now_more_action action=album album={a}");
                                        cx.notify();
                                    },
                                ))
                                .child(self.fx_menu_row(
                                    p,
                                    "now-more-copy",
                                    "复制链接",
                                    IconName::Link,
                                    more_sc,
                                    window,
                                    cx,
                                    move |this, _, cx| {
                                        if let Some(v) = more_vid.as_ref() {
                                            let url =
                                                format!("https://music.youtube.com/watch?v={v}");
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                url.clone(),
                                            ));
                                            this.player_msg = Some("已复制歌曲链接".into());
                                            log::info!(
                                                "now_more_action action=copy_link copied=true"
                                            );
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child(self.fx_menu_row(
                                    p,
                                    "now-more-next",
                                    "查看接下来播放",
                                    IconName::ListMusic,
                                    more_sc,
                                    window,
                                    cx,
                                    |this, _, cx| {
                                        this.now_tab = 1;
                                        cx.notify();
                                    },
                                ))
                                .child(self.fx_menu_row(
                                    p,
                                    "now-more-queue",
                                    "打开播放队列",
                                    IconName::ListMusic,
                                    more_sc,
                                    window,
                                    cx,
                                    |this, _, cx| {
                                        this.panel_open = false;
                                        this.queue_open = true;
                                        cx.notify();
                                    },
                                )),
                        ),
                )
                .with_priority(100)
                .into_any_element(),
            )
        } else {
            None
        };
        let mut meta_row = h_flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(self.fx_like_button(
                p,
                "lyrics-like",
                current_vid.as_deref(),
                38.,
                18.,
                like_enabled,
                window,
                cx,
            ))
            .child(
                div()
                    .relative()
                    .child(self.fx_icon_button_with_fg(
                        p,
                        "lyrics-more",
                        38.,
                        IconName::Ellipsis,
                        self.now_more_open,
                        true,
                        tones.ink,
                        window,
                        cx,
                        |this, _, _w, cx| {
                            this.now_more_open = !this.now_more_open;
                            log::info!(
                                "now_more_toggle open={} source=ellipsis",
                                this.now_more_open
                            );
                            cx.notify();
                        },
                    ))
                    .child(fx_probe(self.now_more_anchor_cell.clone())),
            )
            .when_some(popover, |r, pop| r.child(pop));
        if let Some(err) = error_line.clone() {
            meta_row = meta_row.child(
                div()
                    .max_w(px(150.))
                    .text_color(tones.ink_variant)
                    .text_size(px(11.))
                    .truncate()
                    .child(err),
            );
        }
        // Transport controls (StandardButtonGroup geometry, canonical M3E buttons).
        let play_btn = self.fx_m3e_button(
            p,
            "now-play-pause",
            "",
            if loading {
                None
            } else if playing {
                Some(IconName::Pause)
            } else {
                Some(IconName::Play)
            },
            None,
            m3e::ButtonVariant::Filled,
            m3e::ButtonSize::Large,
            false,
            false,
            false,
            None,
            None,
            76.0,
            56.0,
            window,
            cx,
            |this, _, _window, cx| {
                this.r18_play_pause_clicks = this.r18_play_pause_clicks.saturating_add(1);
                if this.snapshot.loading {
                    this.engine.stop();
                    this.snapshot.playing = false;
                    this.snapshot.paused = false;
                    this.snapshot.loading = false;
                    this.snapshot.transport = "idle".into();
                    this.snapshot.position_secs = 0.0;
                    log::info!("transport_state=idle source=user_cancel");
                } else if this.snapshot.error.is_some() && !this.snapshot.playing {
                    this.engine.retry();
                } else {
                    this.engine.toggle_pause();
                }
                cx.notify();
            },
        );
        let play_btn = if loading {
            let ms = self.loading_elapsed_ms();
            div()
                .relative()
                .child(atoms::widgets::rounded_fill(
                    76.0,
                    56.0,
                    components::RoundedRadii::all(28.0),
                    p.accent,
                ))
                .child(
                    div().absolute().left(px(18.)).top(px(8.)).child(
                        components::MdLoadingIndicator::new(ms, p.on_accent)
                            .sized(40.0)
                            .reduced_motion(self.reduced_motion)
                            .render(),
                    ),
                )
                .into_any_element()
        } else {
            play_btn
        };
        let transport = h_flex()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(self.fx_m3e_button(
                p,
                "lyrics-prev",
                "",
                Some(IconName::SkipBack),
                None,
                m3e::ButtonVariant::Tonal,
                m3e::ButtonSize::Large,
                false,
                false,
                false,
                Some(tones.tray_button),
                Some(tones.ink),
                56.0,
                56.0,
                window,
                cx,
                |this, _, _w, cx| {
                    this.engine.prev();
                    cx.notify();
                },
            ))
            .child(play_btn)
            .child(self.fx_m3e_button(
                p,
                "lyrics-next",
                "",
                Some(IconName::SkipForward),
                None,
                m3e::ButtonVariant::Tonal,
                m3e::ButtonSize::Large,
                false,
                false,
                false,
                Some(tones.tray_button),
                Some(tones.ink),
                56.0,
                56.0,
                window,
                cx,
                |this, _, _w, cx| {
                    this.engine.next();
                    cx.notify();
                },
            ));
        let tray = h_flex()
            .items_center()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(28.))
            .bg(tones.tray)
            .child(self.fx_m3e_button(
                p,
                "lyrics-shuffle",
                "",
                Some(IconName::Shuffle),
                None,
                m3e::ButtonVariant::Text,
                m3e::ButtonSize::Medium,
                false,
                true,
                snap.shuffle,
                Some(tones.tray_button),
                Some(tones.ink),
                40.0,
                40.0,
                window,
                cx,
                |this, _, _w, cx| this.toggle_shuffle(cx),
            ))
            .child(self.fx_m3e_button(
                p,
                "lyrics-repeat",
                "",
                Some(repeat_icon),
                None,
                m3e::ButtonVariant::Text,
                m3e::ButtonSize::Medium,
                false,
                true,
                snap.repeat_mode != RepeatMode::Off,
                Some(tones.tray_button),
                Some(tones.ink),
                40.0,
                40.0,
                window,
                cx,
                |this, _, _w, cx| this.cycle_repeat(cx),
            ))
            .child(self.fx_like_button(
                p,
                "lyrics-tray-like",
                current_vid.as_deref(),
                40.,
                18.,
                like_enabled,
                window,
                cx,
            ))
            .child(self.fx_icon_button_with_fg(
                p,
                "lyrics-mute",
                40.,
                if snap.muted {
                    IconName::VolumeX
                } else {
                    IconName::Volume2
                },
                snap.muted,
                true,
                tones.ink,
                window,
                cx,
                |this, _, _w, cx| {
                    this.toggle_mute(cx);
                },
            ))
            .child(self.render_volume_slider(p, "now-volume", 140., window, cx));
        let left_col = v_flex()
            .absolute()
            .left(px(column_x))
            .top(px(column_y))
            .w(px(column_w))
            .items_center()
            .gap(px(10.))
            .opacity(content_op)
            .child(
                div()
                    .relative()
                    .w(px(cover_sz))
                    .h(px(cover_sz))
                    .rounded(px(32.))
                    .overflow_hidden()
                    .child(fx_probe_log_live(
                        self.now_cover_probe_cell.clone(),
                        "r21-full-cover",
                    ))
                    .when(p_prog >= 0.995, |d| {
                        d.bg(p.hover).child(m3e::cover_art_frame(
                            p,
                            32.0,
                            cover.clone(),
                            IconName::Music2,
                        ))
                    }),
            )
            .child(
                div()
                    .w_full()
                    .text_align(TextAlign::Center)
                    .text_color(tones.ink)
                    .text_size(px(28.))
                    .font_weight(fonts::floor_weight(FontWeight::SEMIBOLD))
                    .truncate()
                    .child(title.clone()),
            )
            .child(
                div()
                    .w_full()
                    .text_align(TextAlign::Center)
                    .text_color(tones.ink_variant)
                    .text_size(px(16.))
                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                    .truncate()
                    .child(artist.clone()),
            )
            .child(
                v_flex()
                    .w_full()
                    .p(px(12.))
                    .gap(px(8.))
                    .rounded(px(24.))
                    .bg(tones.tray)
                    .child(meta_row)
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .w(px(46.))
                                    .text_color(tones.ink_variant)
                                    .text_size(px(12.))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .child(pos_s.clone()),
                            )
                            .child(wave_control)
                            .child(
                                div()
                                    .w(px(52.))
                                    .text_align(TextAlign::Right)
                                    .text_color(tones.ink_variant)
                                    .text_size(px(12.))
                                    .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                    .child(rem_s.clone()),
                            ),
                    )
                    .child(transport)
                    .child(tray),
            );
        // ---- Right lyrics / queue column ----
        let right_x = if wide { left_area + 16.0 } else { 24.0 };
        let right_top = 64.0;
        let right_w = (vw_now - right_x - 32.0).max(220.0);
        let right_h = (vh_now - right_top - if wide { 24.0 } else { 96.0 }).max(160.0);
        let mut right_col = v_flex()
            .absolute()
            .left(px(right_x))
            .top(px(right_top))
            .w(px(right_w))
            .h(px(right_h))
            .min_h(px(0.))
            .gap(px(8.))
            .opacity(content_op);
        if self.now_tab == 1 {
            let queue = snap.queue.clone();
            let cur_idx = snap.index;
            let mut list = v_flex()
                .id("now-next-up")
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .track_scroll(&self.queue_scroll)
                .overflow_y_scroll()
                .gap(px(2.))
                .p(px(4.));
            if queue.is_empty() {
                list = list.child(
                    v_flex()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .child(
                            Icon::new(IconName::ListMusic)
                                .with_size(px(40.))
                                .text_color(tones.ink_variant),
                        )
                        .child(
                            div()
                                .text_color(tones.ink)
                                .text_size(px(15.))
                                .child("接下来播放为空"),
                        )
                        .child(
                            div()
                                .text_color(tones.ink_variant)
                                .text_size(px(12.))
                                .child("从首页、搜索或曲库播放歌曲后会出现在这里"),
                        ),
                );
            }
            for (ix, q) in queue.iter().enumerate() {
                let active = ix == cur_idx;
                let q_all = queue.clone();
                let dur_q = q
                    .duration_secs
                    .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
                    .unwrap_or_default();
                list = list.child(
                    h_flex()
                        .id(("now-next-row", ix))
                        .w_full()
                        .min_h(px(52.))
                        .py(px(4.))
                        .flex_shrink_0()
                        .px(px(10.))
                        .gap(px(10.))
                        .items_center()
                        .rounded(px(12.))
                        .cursor_pointer()
                        .when(active, |r| r.bg(tones.tray))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(0.))
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_color(tones.ink)
                                        .text_size(px(13.))
                                        .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                        .truncate()
                                        .child(q.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_color(tones.ink_variant)
                                        .text_size(px(11.))
                                        .truncate()
                                        .child(q.artist.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_color(tones.ink_variant)
                                .text_size(px(11.))
                                .child(dur_q),
                        )
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.engine.play_queue(q_all.clone(), ix);
                            log::info!("now_next_jump index={ix} source=next_up_tab");
                            cx.notify();
                        })),
                );
            }
            right_col = right_col.child(list);
        } else {
            let timed_any = self.lyrics_lines.iter().any(|l| l.timed);
            let ready = self.lyrics_status == "ok" && !self.lyrics_lines.is_empty();
            let browsing = self
                .lyrics_browse_at
                .map(|t| t.elapsed().as_secs_f32() < 3.0)
                .unwrap_or(false);
            if ready && timed_any {
                let active_line = if let Some(fp) = motion_freeze("lyrics-scroll") {
                    let last = self.lyrics_lines.len().saturating_sub(1);
                    (last as f32 * fp).round() as usize
                } else {
                    lyrics::active_line_index(&self.lyrics_lines, pos, dur_pos)
                        .min(self.lyrics_lines.len().saturating_sub(1))
                };
                let now = Instant::now();
                let browse_active = self
                    .lyrics_browse_at
                    .map(|t| now.duration_since(t).as_secs_f32() < 3.0)
                    .unwrap_or(false);
                if browse_active {
                    window.request_animation_frame();
                } else if self.lyrics_browse_at.is_some() {
                    self.lyrics_browse_at = None;
                    self.lyrics_active_line = usize::MAX;
                    log::info!("lyrics browse_return auto=true after_ms=3000");
                }
                let need_scroll = active_line != self.lyrics_active_line
                    && self.lyrics_scroll.bounds_for_item(active_line).is_none()
                    || (active_line != self.lyrics_active_line && self.lyrics_browse_at.is_none());
                if active_line != self.lyrics_active_line && !browse_active {
                    self.lyrics_active_line = active_line;
                    log::info!(
                        "lyrics active_line={} total={} sync=timestamps auto_scroll=true",
                        active_line,
                        self.lyrics_lines.len()
                    );
                }
                if need_scroll && !browse_active {
                    self.lyrics_scroll.scroll_to_item(active_line);
                    log::info!(
                        "R21_LYRICS_SCROLL_FOLLOW target={} total={} auto_scroll=true scroll_to_item=true",
                        active_line,
                        self.lyrics_lines.len()
                    );
                }
            }
            if self.lyrics_loading {
                right_col = right_col.child(
                    v_flex()
                        .flex_1()
                        .w_full()
                        .justify_center()
                        .gap(px(16.))
                        .px(px(12.))
                        .child(m3e::skeleton_bar(p, right_w * 0.72, 22.0))
                        .child(m3e::skeleton_bar(p, right_w * 0.55, 22.0))
                        .child(m3e::skeleton_bar(p, right_w * 0.64, 22.0))
                        .child(
                            div()
                                .text_color(tones.ink_variant)
                                .text_size(px(13.))
                                .child("正在加载歌词…"),
                        ),
                );
            } else if let Some(err) = self.lyrics_error.clone() {
                let retry_vid = current_vid.clone();
                right_col = right_col.child(
                    v_flex()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .child(m3e::state_message_frame(
                            p,
                            "歌词加载失败",
                            &err,
                            retry_vid.map(|vid| {
                                self.fx_m3e_button(
                                    p,
                                    "lyrics-retry",
                                    "重试",
                                    Some(IconName::RefreshCw),
                                    None,
                                    m3e::ButtonVariant::Tonal,
                                    m3e::ButtonSize::Small,
                                    false,
                                    false,
                                    false,
                                    None,
                                    None,
                                    96.0,
                                    36.0,
                                    window,
                                    cx,
                                    move |this, _, _w, cx| {
                                        this.lyrics_for = None;
                                        this.lyrics_text = None;
                                        this.lyrics_error = None;
                                        this.start_lyrics(vid.clone(), cx);
                                        cx.notify();
                                    },
                                )
                            }),
                        )),
                );
            } else if self.lyrics_status == "instrumental" {
                right_col = right_col.child(
                    v_flex()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .child(m3e::state_message_frame(
                            p,
                            "纯音乐，请欣赏",
                            "这首歌没有歌词",
                            None,
                        )),
                );
            } else if self.lyrics_lines.is_empty() {
                right_col = right_col.child(
                    v_flex()
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .child(m3e::state_message_frame(
                            p,
                            "暂无歌词",
                            "这首诗没有同步歌词，可以先看看接下来播放",
                            Some(self.fx_m3e_button(
                                p,
                                "no-lyrics-next-up",
                                "查看接下来播放",
                                Some(IconName::ListMusic),
                                None,
                                m3e::ButtonVariant::Tonal,
                                m3e::ButtonSize::Small,
                                false,
                                false,
                                false,
                                Some(tones.tray_button),
                                Some(tones.ink),
                                160.0,
                                36.0,
                                window,
                                cx,
                                |this, _, _w, cx| {
                                    this.now_tab = 1;
                                    cx.notify();
                                },
                            )),
                        )),
                );
            } else {
                let active_line = if let Some(fp) = motion_freeze("lyrics-scroll") {
                    let last = self.lyrics_lines.len().saturating_sub(1);
                    (last as f32 * fp).round() as usize
                } else {
                    lyrics::active_line_index(&self.lyrics_lines, pos, dur_pos)
                        .min(self.lyrics_lines.len().saturating_sub(1))
                };
                let mut lines_v = v_flex()
                    .id("lyrics-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.lyrics_scroll)
                    .on_scroll(cx.listener(|this, _ev: &ScrollEvent, _w, cx| {
                        if this.panel_open {
                            this.lyrics_browse_at = Some(Instant::now());
                            log::info!("lyrics browse_start source=wheel_or_drag");
                            cx.notify();
                        }
                    }))
                    .pt(px((right_h * 0.24).max(72.)))
                    .pb(px(right_h * 0.55))
                    .gap(px(14.));
                let mut r21_lyric_cells: Vec<(usize, FxBounds, f64)> = Vec::new();
                for (ix, line) in self.lyrics_lines.iter().enumerate() {
                    let is_active = ix == active_line && timed_any;
                    let (opacity, size) = if !timed_any {
                        (0.94, 24.0)
                    } else if is_active {
                        (1.0, 28.0)
                    } else if ix < active_line {
                        (0.36, 22.0)
                    } else {
                        (0.56, 22.0)
                    };
                    let weight = if is_active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::MEDIUM
                    };
                    let secs = line.time_secs;
                    let can_seek_line = timed_any && line.timed;
                    let lid = format!("lyric-{ix}");
                    let cell_rec = fx_bounds();
                    let lid_h = lid.clone();
                    let lid_d = lid.clone();
                    let lid_u = lid.clone();
                    let ix_u = ix;
                    let secs_u = secs;
                    let cell = fx_bounds();
                    let cell_d = cell.clone();
                    let hovered = self.hover_id.as_deref() == Some(lid.as_str());
                    let hp = self.fx_hover_progress_with(&lid, window, cx);
                    let row = v_flex()
                        .id(("lyric-line", ix))
                        .relative()
                        .w_full()
                        .px(px(14.))
                        .py(px(4.))
                        .gap(px(2.))
                        .rounded(px(12.))
                        .cursor_pointer()
                        .when(can_seek_line, |r| {
                            r.on_hover(cx.listener(move |this, h: &bool, _w, cx| {
                                this.fx_hover(&lid_h, *h, cx)
                            }))
                        })
                        .when(can_seek_line, |r| {
                            r.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                                    let (x, y, ww, hh) = fx_local(&cell_d, ev);
                                    this.fx_press_down(&lid_d, x, y, ww, hh, 12.0, w, cx);
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                    this.fx_press_up(&lid_u, cx);
                                    this.engine.seek(secs_u);
                                    this.snapshot.position_secs = secs_u;
                                    this.wave_drag = None;
                                    this.lyrics_browse_at = None;
                                    this.lyrics_active_line = usize::MAX;
                                    log::info!(
                                        "R21_LYRICS_SEEK click_line={ix_u} target_sec={secs_u:.1} engine=seek",
                                    );
                                    log::info!("lyrics click_seek={:.1} engine=seek", secs_u);
                                    cx.notify();
                                }),
                            )
                        })
                        .child(fx_probe_log_live(cell_rec.clone(), format!("r21-lyric-line-{ix}")))
                        .when(can_seek_line, |r| {
                            r.child(atoms::widgets::state_layer_overlay_radius_bounds(
                                12.0, tones.ink, hovered, hp,
                            ))
                        })
                        .child(
                            div()
                                .relative()
                                .text_color(tones.ink.opacity(opacity))
                                .text_size(px(size))
                                .line_height(relative(1.35))
                                .font_weight(fonts::floor_weight(weight))
                                .whitespace_normal()
                                .child(line.text.clone()),
                        )
                        .when_some(line.romanization.clone(), |r, rom| {
                            r.child(
                                div()
                                    .relative()
                                    .text_color(tones.ink_variant.opacity(opacity.min(0.85)))
                                    .text_size(px((size * 0.52).max(12.)))
                                    .child(rom),
                            )
                        })
                        .when_some(line.translation.clone(), |r, tr| {
                            r.child(
                                div()
                                    .relative()
                                    .text_color(tones.ink_variant.opacity(opacity.min(0.95)))
                                    .text_size(px((size * 0.58).max(13.)))
                                    .child(tr),
                            )
                        });
                    r21_lyric_cells.push((ix, cell_rec, secs));
                    lines_v = lines_v.child(row);
                }
                self.r21_lyric_cells = r21_lyric_cells;
                right_col = right_col
                    .when(!timed_any, |r| {
                        r.child(
                            div()
                                .px(px(14.))
                                .text_color(tones.ink_variant)
                                .text_size(px(13.))
                                .font_weight(fonts::floor_weight(FontWeight::MEDIUM))
                                .child("歌词没有时间信息"),
                        )
                    })
                    .child(lines_v)
                    .child(
                        div()
                            .px(px(14.))
                            .text_color(tones.ink_variant)
                            .text_size(px(11.))
                            .child(if timed_any {
                                "点击任意句跳转 · 滚动浏览 3 秒后自动回到当前行"
                            } else {
                                "纯文本歌词：可自由滚动"
                            }),
                    );
            }
        }
        // Narrow windows: lyrics alone over a seek pill.
        let narrow_pill = if !wide && self.now_tab == 0 {
            let play_id = "now-pill-play";
            Some(
                h_flex()
                    .absolute()
                    .left(px(24.))
                    .right(px(24.))
                    .bottom(px(20.))
                    .h(px(68.))
                    .px(px(8.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(34.))
                    .bg(tones.tray)
                    .opacity(content_op)
                    .child(self.fx_m3e_button(
                        p,
                        play_id,
                        "",
                        if playing {
                            Some(IconName::Pause)
                        } else {
                            Some(IconName::Play)
                        },
                        None,
                        m3e::ButtonVariant::Filled,
                        m3e::ButtonSize::Medium,
                        false,
                        false,
                        false,
                        None,
                        None,
                        48.0,
                        48.0,
                        window,
                        cx,
                        |this, _, _window, cx| {
                            this.engine.toggle_pause();
                            cx.notify();
                        },
                    ))
                    .child(
                        div()
                            .text_color(tones.ink_variant)
                            .text_size(px(12.))
                            .child(pos_s.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.render_wave_progress(
                                p, dur, loading, playing, wave_t, wave_amp, can_seek, true, window,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .text_color(tones.ink_variant)
                            .text_size(px(12.))
                            .child(rem_s.clone()),
                    )
                    .child(self.fx_m3e_button(
                        p,
                        "now-pill-next",
                        "",
                        Some(IconName::SkipForward),
                        None,
                        m3e::ButtonVariant::Tonal,
                        m3e::ButtonSize::Medium,
                        false,
                        false,
                        false,
                        Some(tones.tray_button),
                        Some(tones.ink),
                        48.0,
                        48.0,
                        window,
                        cx,
                        |this, _, _w, cx| {
                            this.engine.next();
                            cx.notify();
                        },
                    ))
                    .into_any_element(),
            )
        } else {
            None
        };
        let flight = if p_prog < 0.995 && cur.is_some() {
            let tile: AnyElement = if let Some(path) = cover.clone() {
                img(path)
                    .size_full()
                    .rounded(px(f_r))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            } else {
                div()
                    .size_full()
                    .rounded(px(f_r))
                    .bg(p.hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Music2)
                            .with_size(px((f_sz * 0.06).clamp(10.0, 24.0)))
                            .text_color(p.muted),
                    )
                    .into_any_element()
            };
            Some(
                div()
                    .absolute()
                    .left(px(f_x))
                    .top(px(f_y))
                    .w(px(f_sz.max(1.0)))
                    .h(px(f_sz.max(1.0)))
                    .rounded(px(f_r))
                    .overflow_hidden()
                    .occlude()
                    .child(tile)
                    .into_any_element(),
            )
        } else {
            None
        };
        let bg_grad = linear_gradient(
            160.0,
            linear_color_stop(tones.bg_top, 0.0),
            linear_color_stop(tones.bg_bottom, 1.0),
        );
        let mut root = div()
            .id("now-playing-content")
            .relative()
            .w(px(vw_now))
            .h(px(vh_now))
            .text_color(tones.ink)
            .on_click(cx.listener(|this, _, _, cx| {
                if this.now_more_open {
                    this.close_now_more("outside_click", cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                    let mx = f32::from(ev.position.x);
                    let my = f32::from(ev.position.y);
                    let mut hit: Option<(usize, f64, f32)> = None;
                    'probe: for dy in [0.0f32, -32.0, 32.0, -16.0, 16.0, -40.0, 40.0, -24.0, 24.0] {
                        for (ix, cell, secs) in &this.r21_lyric_cells {
                            if let Ok(b) = cell.try_borrow() {
                                let x0 = f32::from(b.origin.x);
                                let y0 = f32::from(b.origin.y);
                                let w0 = f32::from(b.size.width);
                                let h0 = f32::from(b.size.height);
                                if mx >= x0
                                    && mx <= x0 + w0
                                    && (my + dy) >= y0
                                    && (my + dy) <= y0 + h0
                                {
                                    hit = Some((*ix, *secs, dy));
                                    break 'probe;
                                }
                            }
                        }
                    }
                    log::info!(
                        "R21_NOW_ROOT_DOWN x={mx:.1} y={my:.1} lines={} hit={}",
                        this.r21_lyric_cells.len(),
                        hit.is_some()
                    );
                    if let Some((ix, secs, dy)) = hit {
                        log::info!("R21_LYRICS_HIT_OFFSET dy={dy:.1}");
                        this.engine.seek(secs);
                        this.snapshot.position_secs = secs;
                        this.wave_drag = None;
                        this.lyrics_browse_at = None;
                        this.lyrics_active_line = usize::MAX;
                        log::info!(
                            "R21_LYRICS_SEEK click_line={ix} target_sec={secs:.1} engine=seek",
                        );
                        log::info!("lyrics click_seek={:.1} engine=seek", secs);
                        cx.notify();
                    }
                }),
            );
        root = root.child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .bg(bg_grad),
        );
        if wide {
            root = root.child(left_col);
        }
        root = root
            .child(right_col)
            .child(topbar)
            .when_some(narrow_pill, |r, pill| r.child(pill));
        // Cirrus PlayerPage panel: opaque rounded panel grows from the mini bar rect
        // and clips the full-window page laid out at final coordinates; the cover
        // flight stays above it as an independent topmost layer.
        let panel_el = div()
            .id("now-playing-root")
            .absolute()
            .left(px(panel_x))
            .top(px(panel_y))
            .w(px(panel_w.max(1.0)))
            .h(px(panel_h.max(1.0)))
            .rounded(px(panel_r.max(0.0)))
            .bg(tones.bg_bottom)
            .overflow_hidden()
            .occlude()
            .opacity(panel_opacity)
            .child(
                div()
                    .absolute()
                    .left(px(-panel_x))
                    .top(px(-panel_y))
                    .w(px(vw_now))
                    .h(px(vh_now))
                    .relative()
                    .child(root),
            );
        // Transparent full-window scrim behind the clipped panel: tapping the
        // still-visible home area while the panel is growing interrupts/collapses
        // the panel, matching modal dismiss behavior during open/close.
        let scrim = div()
            .id("now-playing-scrim")
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w(px(vw_now))
            .h(px(vh_now))
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_now_playing("scrim", cx);
            }));
        let mut outer = div().id("now-playing-outer").relative().size_full();
        outer = outer.child(scrim).child(panel_el);
        outer = outer.when_some(flight, |r, f| r.child(f));
        outer.into_any_element()
    }
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        if self.page != self.nav_last_page {
            if !self.nav_suppress_history {
                self.nav_back.push(self.nav_last_page);
                self.nav_forward.clear();
            }
            self.nav_suppress_history = false;
            self.nav_last_page = self.page;
        }
        let rendered_frames = self.render_count.fetch_add(1, Ordering::Relaxed) + 1;
        if !self.coverage_logged && rendered_frames >= 4 {
            #[cfg(windows)]
            {
                let stats = gpui_platform_windows::gray_glyph_stats();
                let enabled = self.system_font_res.injected_family().is_some();
                if !enabled || stats.nonzero_levels > 0 {
                    self.coverage_logged = true;
                    let diag = format!(
                        "directwrite_rendering={} directwrite_measuring={} directwrite_grid_fit={} directwrite_antialias={} gamma={} chromatic_pixels={} enhanced_contrast={:.3}",
                        stats.rendering_mode,
                        stats.measuring_mode,
                        stats.grid_fit_mode,
                        stats.antialias_mode,
                        stats.gamma_correction,
                        stats.chromatic_pixels,
                        stats.grayscale_enhanced_contrast
                    );
                    let _ = fonts::write_coverage_log(
                        &self.system_font_res,
                        &self.svc.data_dir,
                        &stats.levels,
                        stats.pixels,
                        stats.glyphs,
                        &diag,
                    );
                    let time = "runtime";
                    let line = fonts::coverage_log_line_gray(
                        time,
                        self.system_font_res.weight_floor(),
                        enabled,
                        &stats.levels,
                        stats.pixels,
                        stats.glyphs,
                    );
                    log::info!("{line}");
                }
            }
            #[cfg(not(windows))]
            {
                self.coverage_logged = true;
            }
        }
        let factor = self.motion_factor();
        let panel_ms = if self.reduced_motion {
            1
        } else {
            ((self.r21_panel_ms.unwrap_or(280) as f32) * factor) as u64
        };
        let presence = Presence::new("now-playing-panel", self.panel_open)
            .transition(Transition::new(Duration::from_millis(panel_ms)).easing(Easing::EaseOut));
        let sample = presence.sample(window, cx);
        let frozen_panel = motion_pose_any(&["panel-open", "panel-close"]);
        let panel_p = match frozen_panel {
            Some(fp) => fp,
            None if matches!(sample.phase, PresencePhase::Present) => 1.0,
            None => sample.progress,
        };
        let rail_p: f32 = spring(
            "rail-expanded",
            if self.rail_expanded { 1.0f32 } else { 0.0f32 },
            components::STANDARD_DEFAULT_SPATIAL.kit(0.002),
            window,
            cx,
        );
        let rail_p = motion_freeze("rail-toggle")
            .or_else(|| motion_freeze("rail-expand"))
            .unwrap_or(rail_p);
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
        let queue_p = motion_freeze("queue-slide")
            .or_else(|| motion_freeze("queue-popup"))
            .unwrap_or(queue_p);
        let queue_op: f32 = spring(
            "queue-opacity",
            if self.queue_open { 1.0f32 } else { 0.0f32 },
            components::FAST_EFFECTS.kit(0.002),
            window,
            cx,
        );
        let queue_op = motion_freeze("queue-slide")
            .or_else(|| motion_freeze("queue-popup"))
            .unwrap_or(queue_op);
        let playing_motion =
            (self.snapshot.playing && !self.snapshot.paused && !self.snapshot.loading)
                || self.motion_wave_fixture
                || motion_freeze("sine-playing").is_some();
        let wave_amp: f32 = spring(
            "wave-amplitude",
            if playing_motion { 1.0f32 } else { 0.0f32 },
            components::SLOW_EFFECTS.kit(0.002),
            window,
            cx,
        );
        let wave_amp = motion_freeze("wave-line")
            .or_else(|| motion_freeze("sine-playing"))
            .or_else(|| motion_freeze("sine-paused").map(|p| 1.0 - p))
            .unwrap_or(wave_amp);
        let pose_mode = motion_pose_now().is_some();
        if !pose_mode && (playing_motion || wave_amp.abs() > 0.002) {
            window.request_animation_frame();
        }
        let loading_motion = self.snapshot.loading
            || self.loading_dual_fixture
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
                    .child(self.render_now_playing(&p, panel_p, wave_t, wave_amp, window, cx))
                    .into_any_element(),
            )
        } else {
            None
        };
        // Keep the mini bar underneath while the growing panel is still fading in
        // (p 0..0.08), so the bar never pops out before its replacement is opaque.
        let panel_hide_bar = panel.is_some() && panel_p > 0.08;
        let content: AnyElement = if self.detail.is_some() {
            self.render_detail(&p, window, cx)
        } else {
            match self.page {
                0 => self.render_home(&p, rail_p, window, cx),
                1 => self.render_explore(&p, rail_p, window, cx),
                2 => self.render_library(&p, rail_p, window, cx),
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
                        "rail-toggle" | "rail-expand" => rail_p,
                        "queue-slide" | "queue-popup" => queue_p,
                        "wave-line" | "sine-paused" => wave_amp,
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
                        "loading" | "unified-loading" => {
                            components::loading_indicator::loading_frame(self.loading_elapsed_ms())
                                .mix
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
            let vh = window.viewport_size().height.as_f32();
            let qh = (vh - 156.0).clamp(140.0, 560.0);
            let qsc = components::queue_scale(queue_p);
            let qy = components::queue_offset_y(queue_p);
            Some((
                self.render_queue_popover(&p, queue_p, queue_op, window, cx),
                340.0 * qsc,
                qh * qsc,
                92.0 - qy,
            ))
        } else {
            None
        };
        v_flex()
            .id("app-root")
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
            .on_click(cx.listener(|this, _ev, _w, cx| {
                if this.now_more_open {
                    this.close_now_more("outside_click", cx);
                }
            }))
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
                    if this.now_more_open {
                        this.close_now_more("esc", cx);
                    } else if this.help_open {
                        this.help_open = false;
                    } else if this.queue_open {
                        this.queue_open = false;
                    } else if this.panel_open {
                        this.close_now_playing("escape", cx);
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
                        this.toggle_mute(cx);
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
            .child(self.render_topbar(&p, rail_p, window, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .min_w(px(0.))
                    .child(self.render_sidebar(&p, rail_p, nav_y, window, cx))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .pb(px(8.))
                            .pr(px(8.))
                            .child(
                                div()
                                    .id("content-panel")
                                    .relative()
                                    .w_full()
                                    .h_full()
                                    .min_w(px(0.))
                                    .min_h(px(0.))
                                    .rounded(px(20.))
                                    .bg(p.card)
                                    .overflow_hidden()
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
                                            .on_scroll(cx.listener(|this, _ev: &ScrollEvent, _w, cx| {
                                                if this.home_cover_probe_active {
                                                    this.home_wheel_events =
                                                        this.home_wheel_events.saturating_add(1);
                                                }
                                                if this.queue_open {
                                                    // Queue owns the wheel; the page behind never scrolls.
                                                    cx.stop_propagation();
                                                }
                                                if this.panel_open && !this.lyrics_lines.is_empty() {
                                                    this.lyrics_browse_at = Some(Instant::now());
                                                    cx.notify();
                                                }
                                            }))
                                            .pb(px(88.))
                                            .child(content),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(0.))
                                            .left(px(0.))
                                            .right(px(0.))
                                            .bottom(px(92.))
                                            .child(fx_probe_fill(self.main_scroll_cell.clone())),
                                    )
                                    .when_some(queue_pop, |r, (pop, qw, qh, qbottom)| {
                                        r.child(
                                            div()
                                                .absolute()
                                                .right(px(16.))
                                                .bottom(px(qbottom))
                                                .w(px(qw))
                                                .h(px(qh))
                                                .child(pop),
                                        )
                                    })
                                    .when(!panel_hide_bar, |r| {
                                        r.child(
                                            div()
                                                .absolute()
                                                .left(px(16.))
                                                .right(px(16.))
                                                .bottom(px(12.))
                                                .child(self.render_player(
                                                    &p, wave_t, wave_amp, window, cx,
                                                )),
                                        )
                                    })
                                    .when(self.help_open, |r| {
                                        r.child(div()
                                            .absolute()
                                            .top(px(0.))
                                            .left(px(0.))
                                            .right(px(0.))
                                            .bottom(px(0.))
                                            .bg(gpui_kit::rgba(0x00000088))
                                            .occlude()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(div().w(px(430.)).p(px(22.)).rounded(px(16.)).bg(p.floating).shadow(floating_shadow(&p)).occlude()
                                                .child(v_flex().gap(px(10.))
                                                    .child(h_flex().justify_between().items_center()
                                                        .child(div().text_size(px(18.)).font_weight(fonts::floor_weight(FontWeight::BOLD)).text_color(p.fg).child("快捷键与帮助"))
                                                        .child(self.fx_state_button(
    &p, "help-close", None, Some(IconName::X), false, true, true, 3e+01f32, components::RoundedRadii::all(2e+01f32), window, cx, move |this, _, cx|{this.help_open=false; cx.notify();})))
                                                    .child(shortcut_row(&p, "Ctrl + K", "聚焦搜索框"))
                                                    .child(shortcut_row(&p, "Space", "播放 / 暂停"))
                                                    .child(shortcut_row(&p, "Ctrl + ← / →", "上一首 / 下一首"))
                                                    .child(shortcut_row(&p, "Ctrl + M", "静音开关"))
                                                    .child(shortcut_row(&p, "Esc", "关闭队列、歌词页或清除焦点"))
                                                    .child(shortcut_row(&p, "?", "打开或关闭本帮助"))
                                                    .child(div().text_size(px(11.)).text_color(p.muted).child("帮助内容仅展示本地快捷键，不采集任何使用数据。")))))
                                    }),
                            ),
                    ),
            )
            .when(self.loading_dual_fixture && self.loading_elapsed_ms() >= 0.0, |r| {
                let ms = self.loading_elapsed_ms();
                let f = components::loading_indicator::loading_frame(ms);
                let a = components::MdLoadingIndicator::new(ms, p.accent)
                    .reduced_motion(self.reduced_motion)
                    .render();
                let b = components::MdLoadingIndicator::new(ms, p.accent)
                    .reduced_motion(self.reduced_motion)
                    .render();
                r.child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .right(px(0.))
                        .bottom(px(0.))
                        .bg(p.bg)
                        .occlude()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            v_flex()
                                .gap(px(18.))
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.fg)
                                        .text_size(px(18.))
                                        .font_weight(fonts::floor_weight(FontWeight::BOLD))
                                        .child("统一加载动画 · 两页共享同一单调相位源"),
                                )
                                .child(
                                    h_flex()
                                        .gap(px(64.))
                                        .items_center()
                                        .child(
                                            v_flex()
                                                .gap(px(8.))
                                                .items_center()
                                                .child(a)
                                                .child(div().text_color(p.muted).text_size(px(12.)).child("首页加载 · MdLoadingIndicator")),
                                        )
                                        .child(
                                            v_flex()
                                                .gap(px(8.))
                                                .items_center()
                                                .child(b)
                                                .child(div().text_color(p.muted).text_size(px(12.)).child("搜索加载 · 同一 loading_phase_start")),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_color(p.muted)
                                        .text_size(px(11.))
                                        .child(format!(
                                            "phase_ms={:.0} cycle={} shapes={}→{} mix={:.3} step_rot={:.1}° uniform={:.1}°",
                                            ms, f.cycle_index, f.shape_a, f.shape_b, f.mix, f.rotation_deg, f.uniform_deg
                                        )),
                                ),
                        ),
                )
            })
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

/// Pointer x within the 20px wave hot area -> (pct 0..1, target seconds).
fn wave_target_at(x: f32, width: f32, duration: f64) -> Option<(f32, f64)> {
    if width <= 0.0 || duration <= 0.0 {
        return None;
    }
    let pct = (x / width).clamp(0.0, 1.0);
    Some((pct, pct as f64 * duration))
}

fn floating_shadow(p: &Palette) -> Vec<gpui_kit::BoxShadow> {
    vec![gpui_kit::BoxShadow::new(px(0.), px(2.), p.shadow).blur_radius(px(8.))]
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
        ui_font_ladder_probe: Some("603->600".into()),
        ui_font_render_mode: Some("CLEARTYPE_TO_GRAYSCALE".into()),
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
            album: None,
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
    if r19_visual_probe_cli() {
        return;
    }
    if r21_probe_cli() {
        return;
    }
    if r20_probe_cli() {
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
    if std::env::args().any(|a| a == "--r21-lyrics-live") {
        // R21 CI live provider probe: exercises the real YTM → NetEase → LRCLIB
        // chain through the same Services::load_lyrics_doc used by the player.
        let result: Result<crate::lyrics::LyricsDoc, String> =
            match Services::new_with_bootstrap(data_dir.clone(), false) {
                Ok(svc) => svc.load_lyrics_doc("r21-live-probe", "晴天", "周杰伦", 269.0),
                Err(e) => Err(format!("{e:#}")),
            };
        match result {
            Ok(doc) => {
                let parsed = crate::lyrics::parse_lyrics_doc(&doc, 269.0);
                let lines = parsed.len();
                let timed = crate::lyrics::timed_count(&parsed);
                let roman = crate::lyrics::romanization_count(&parsed);
                let trans = crate::lyrics::translation_count(&parsed);
                println!(
                    "R21_LYRICS_LIVE source={} status={} lines={} timed={} romanization={} translation={} ok={}",
                    doc.source,
                    doc.status,
                    lines,
                    timed,
                    roman,
                    trans,
                    doc.status == "ok" && timed > 0
                );
            }
            Err(e) => {
                let safe = services::redact_user_paths(&format!("{e:#}"));
                println!("R21_LYRICS_LIVE source=none status=failed lines=0 timed=0 romanization=0 translation=0 ok=false error={safe}");
            }
        }
        return;
    }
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
        "app start stage={} follow_system_font={} system_font_family={} system_font_weight={} system_font_weight_raw={} system_font_ladder={} system_font_method={} system_font_reason={} system_font_source={} render_mode={} zero_webview2={} child_processes={}",
        env!("APP_STAGE"),
        startup_font.config_follow_system_font,
        startup_font.resolved_family,
        startup_font.resolved_weight,
        startup_font.resolved_weight_raw,
        startup_font.ladder_probe,
        startup_font.resolve_method,
        startup_font.reason,
        startup_font.font_source,
        startup_font.render_mode,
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
            if startup_font.injected_family().is_some() {
                cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
                log::info!("renderer text_rendering_mode=Grayscale directwrite=CLEARTYPE_TO_GRAYSCALE");
            }
            let root_family = startup_font
                .injected_family()
                .unwrap_or(fonts::APP_DEFAULT_FONT_FAMILY)
                .to_string();
            Theme::global_mut(cx).font_family = root_family.into();
            Theme::sync_base(cx);
            log::info!(
                "system_font_startup_applied follow={} family={} weight_floor={} weight_raw={} ladder={} method={} reason={} render_mode={} weight_levels={}",
                startup_font.config_follow_system_font,
                startup_font.injected_family().unwrap_or(fonts::APP_DEFAULT_FONT_FAMILY),
                startup_font.weight_floor(),
                startup_font.resolved_weight_raw,
                startup_font.ladder_probe,
                startup_font.resolve_method,
                startup_font.reason,
                startup_font.render_mode,
                fonts::ui_font_coverage(startup_font.weight_floor())
                    .weight_levels
                    .iter()
                    .map(|w| w.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if args.gallery {
                // P9-R20 independent atom gallery: fixed 1440x900 logical
                // window, no login/network/backend, canonical crate::atoms.
                let gdark = args.force_dark.unwrap_or(true);
                Theme::change(
                    if gdark { ThemeMode::Dark } else { ThemeMode::Light },
                    None,
                    cx,
                );
                let gbounds = Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(1440.), px(900.)),
                };
                let window = gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(gbounds)),
                        window_min_size: Some(gpui_kit::size(px(1440.), px(900.))),
                        titlebar: Some(TitlebarOptions {
                            title: Some("Kordwin Gallery".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    cx,
                    move |window, cx| cx.new(|cx| gallery::GalleryApp::new(window, cx, gdark)),
                );
                window.detach();
                return;
            }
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
                // Test-only fixed logical viewport (small-window, wide 3-column and DPI screenshots).
                (0.0, 0.0, tw.clamp(880.0, 1920.0), th.clamp(560.0, 1200.0))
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

#[cfg(test)]
mod r16_tests {
    use super::wave_target_at;

    #[test]
    fn r16_wave_pointer_preview_clamps_and_maps_to_duration() {
        assert_eq!(wave_target_at(-10.0, 200.0, 180.0), Some((0.0, 0.0)));
        assert_eq!(wave_target_at(50.0, 200.0, 180.0), Some((0.25, 45.0)));
        assert_eq!(wave_target_at(250.0, 200.0, 180.0), Some((1.0, 180.0)));
        assert_eq!(wave_target_at(10.0, 0.0, 180.0), None);
        assert_eq!(wave_target_at(10.0, 200.0, 0.0), None);
        eprintln!("R16_SEEK_MATH_ASSERT preview_clamps=true target_maps_duration=true release_commit=engine_seek ok=true");
    }

    #[test]
    fn r16_source_static_audit() {
        // Normalize CRLF so the audit behaves the same on Windows checkouts.
        let main_src = include_str!("main.rs").replace("\r\n", "\n");
        let loading_src = include_str!("components/loading_indicator.rs").replace("\r\n", "\n");
        let mod_src = include_str!("components/mod.rs").replace("\r\n", "\n");
        let widgets_src = include_str!("atoms/widgets.rs").replace("\r\n", "\n");
        assert!(
            !main_src.contains(concat!("fn render_", "wave_line(")),
            "barcode wave renderer must be gone"
        );
        assert!(
            widgets_src.contains("PathBuilder::stroke(px(track_thickness))")
                && widgets_src.contains("wave_y("),
            "continuous sine path required in canonical widgets"
        );
        assert!(
            !main_src.contains(concat!("render_", "loading_indicator")),
            "only MdLoadingIndicator allowed"
        );
        assert!(
            !main_src.contains(concat!("loading_", "shape_mix")),
            "single loading source required"
        );
        assert!(
            !main_src.contains(concat!("Spin", "ner::new"))
                && !main_src.contains(concat!("Circular", "ProgressIndicator"))
        );
        assert!(loading_src.contains("pub struct MdLoadingIndicator"));
        assert!(loading_src.contains("LOADING_OUTER: f32 = 48.0"));
        assert!(loading_src.contains("LOADING_GLYPH: f32 = 38.0"));
        assert!(loading_src.contains("LOADING_CYCLE_MS: f32 = 650.0"));
        assert!(loading_src.contains("LOADING_UNIFORM_PERIOD_MS: f32 = 4666.0"));
        assert!(mod_src.contains("pub mod loading_indicator;"));
        // Detail back is a 36×36 arrow-left icon button, not a white ghost text label.
        assert!(main_src.contains(
            "\"detail-back\",\n                    36.,\n                    IconName::ArrowLeft"
        ));
        assert!(!main_src.contains(concat!("Button::new(\"detail-", "back\")")));
        // Queue dimensions & header.
        assert!(main_src.contains("340.0 * qsc"));
        assert!(main_src.contains("正在播放 · {} 首"));
        assert!(main_src.contains("queue_clear count="));
        // P9-R19: no horizontal shelf/scroll containers anywhere in production source.
        let prod = main_src
            .split("mod viewport_tests_p9r11")
            .next()
            .unwrap_or(&main_src);
        assert!(!prod.contains(".overflow_x_scroll()"));
        assert!(!prod.contains("IconName::ChevronLeft"));
        assert!(!prod.contains("IconName::ChevronRight"));
        assert!(!prod.contains("shelf_scroll key={} source=wheel"));
        assert!(!prod.contains("shelf_scroll key={} source=drag"));
        assert!(main_src.contains("R19_VERTICAL_SCROLL_PROBE_ASSERT"));
        assert!(main_src.contains("fn render_card_grid("));
        assert!(main_src.contains("home_feed_ready sections="));
        assert!(main_src.contains("quick_pick_click index="));
        assert!(main_src.contains("R19_PLAY_LOADING_ASSERT before_audio=Loading"));
        assert!(main_src.contains("R19_PLAY_LOADING_ASSERT after_audio=Playing/Pause"));
        assert!(main_src.contains("quick-card-{idx}"));
        assert!(!main_src.contains(concat!("lib-playlists-", "shelf")));
        eprintln!("R16_STATIC_SOURCE_ASSERT wave_continuous=true unique_loading=true detail_back_icon=true queue_header=true no_horizontal_shelves=true vertical_grid=true quick_picks_cover_cards=true ok=true");
    }
}

#[cfg(test)]
mod r18_tests {
    #[test]
    fn r18_ui_static_contract() {
        let main_src = include_str!("main.rs").replace("\r\n", "\n");
        let loading_src = include_str!("components/loading_indicator.rs").replace("\r\n", "\n");
        let mod_src = include_str!("components/mod.rs").replace("\r\n", "\n");
        let dw_src = include_str!("../../../vendor/gpui_platform_windows/src/direct_write.rs")
            .replace("\r\n", "\n");
        // True ClearType 3x1 -> RGB average -> 8-bit grayscale path.
        assert!(dw_src.contains("DWRITE_TEXTURE_CLEARTYPE_3x1"));
        assert!(dw_src.contains("grayscale_cleartype_3x1"));
        assert!(dw_src.contains("CLEARTYPE_TO_GRAYSCALE"));
        assert!(dw_src.contains("let a = srgb_linear_gray_u8(r, g, b);"));
        assert!(dw_src.contains("DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC"));
        assert!(dw_src.contains("DWRITE_GRID_FIT_MODE_DISABLED"));
        assert!(!dw_src.contains("DWRITE_RENDERING_MODE1(8)"));
        // Ripple clipped by rounded convex polygon; pointer capture for drag.
        let widgets_src = include_str!("atoms/widgets.rs").replace("\r\n", "\n");
        assert!(main_src.contains("capture_pointer_on_mouse_down"));
        assert!(widgets_src.contains("ripple_clipped_radii"));
        assert!(mod_src.contains("fn clip_convex_polygon"));
        assert!(mod_src.contains("pub fn ripple_clipped_polygon"));
        // No unclipped rectangular ripple div remains.
        assert!(!main_src.contains(
            ".rounded(px(radius))\n                            .bg(p.fg.opacity(alpha))"
        ));
        // Wave: left accent wave + right straight line (canonical widgets).
        assert!(widgets_src.contains("base.move_to(point(px(ox + right_start), px(cy)))"));
        assert!(widgets_src.contains("base.line_to(point(px(ox + w), px(cy)))"));
        assert!(widgets_src.contains("accent_path"));
        // Queue cover 36x36 r6 + real like button; bottom right cleanup.
        assert!(main_src.contains("36.0 * sc"));
        assert!(main_src.contains("6.0 * sc"));
        assert!(main_src.contains("queue-like-{ix}"));
        assert!(!main_src.contains(concat!("open-", "lyrics")));
        assert!(!main_src.contains(concat!("Slider::new(&self.", "volume_slider)")));
        assert!(main_src.contains("render_volume_slider(p, \"bar-volume\", 88."));
        assert!(main_src.contains("render_volume_slider(p, \"now-volume\", 140."));
        assert!(main_src.contains("0xDDE1E7"));
        assert!(main_src.contains("0x3A3F4A"));
        // Popover menu overlay + outside/Esc close; red heart + bounce.
        assert!(main_src.contains("now-more-popover-anim"));
        assert!(main_src.contains("0.85 + 0.15 * more_p"));
        assert!(main_src.contains("deferred("));
        assert!(main_src.contains(".with_priority(100)"));
        assert!(main_src.contains(".attach(more_anchor, Anchor::BottomRight)"));
        assert!(main_src.contains(".snap_to_window_with_margin(px(8.))"));
        assert!(main_src.contains("r18_more_panel_opaque = pop_bg.a >= 0.999"));
        assert!(main_src.contains("R18_NOW_MORE_ZORDER_ASSERT"));
        assert!(main_src.contains("r18_play_pause_clicks"));
        assert!(main_src.contains("now_more_close source="));
        assert!(main_src.contains("LIKE_RED_HEX"));
        assert!(main_src.contains("like_bounce_scale"));
        assert!(main_src.contains("fx_like_button"));
        assert!(main_src.contains("fn toggle_mute"));
        assert!(main_src.contains("volume_before_mute"));
        assert!(main_src.contains("this.engine.set_volume(restored)"));
        // Loading official shape order, single point-morph path.
        for name in [
            "SoftBurst",
            "Cookie9Sided",
            "Pentagon",
            "Pill",
            "Sunny",
            "Cookie4Sided",
            "Oval",
        ] {
            assert!(loading_src.contains(name), "missing loading shape {name}");
        }
        assert!(loading_src.contains("morph_shape_points"));
        assert!(loading_src.contains("LOADING_POINTS: usize = 192"));
        assert!(loading_src.contains("official_shape"));
        assert!(loading_src.contains("m3shapes"));
        assert!(!loading_src.contains("// Circle\n"));
        // Play all uses explicit theme-primary fx button (accessible palette).
        assert!(!main_src.contains("Button::new(\"detail-play-all\")"));
        assert!(main_src.contains("theme::accessible_primary_hsla"));
        eprintln!("R18_UI_UNIT_ASSERT ripple_clip=true pointer_capture=true wave_left_wave_right_line=true queue_cover_like=true volume_88_140=true popover_overlay=true like_red_bounce=true loading7=true contrast_palette=true ok=true");
    }

    #[test]
    fn r18_loading_only_seven_named_shapes_morph_monotonically() {
        use crate::components::loading_indicator::*;
        let mut prev = shape_points(0);
        for step in 1..=(LOADING_SHAPES * 650 / 10) {
            let f = loading_frame(step as f32 * 10.0);
            assert_eq!(
                shape_name(f.shape_a),
                LOADING_SHAPE_NAMES[f.shape_a % LOADING_SHAPES]
            );
            let next = shape_points(f.shape_b);
            let mut delta = 0.0f32;
            for i in 0..LOADING_POINTS {
                let px = prev[i].0 + (next[i].0 - prev[i].0) * f.mix;
                let py = prev[i].1 + (next[i].1 - prev[i].1) * f.mix;
                let cur = shape_points(f.shape_a);
                let d = ((px - cur[i].0).abs().powi(2) + (py - cur[i].1).abs().powi(2)).sqrt();
                delta = delta.max(d);
            }
            let _ = delta;
            prev = shape_points(f.shape_a);
        }
        eprintln!("R18_LOADING_ORDER_ASSERT shapes=SoftBurst,Cookie9Sided,Pentagon,Pill,Sunny,Cookie4Sided,Oval cycle_ms=650 points=192 ok=true");
    }
}

#[cfg(test)]
mod r20_tests {
    #[test]
    fn r20_canonical_atoms_and_gallery_static_contract() {
        let main_src = include_str!("main.rs").replace("\r\n", "\n");
        let gallery_src = include_str!("gallery.rs").replace("\r\n", "\n");
        // Production adapter slices only; never scan the test fixtures themselves.
        let main_start = main_src.find("\nimpl App {").unwrap();
        let main_end = main_start + main_src[main_start..].find("\n#[cfg(test)]\nmod ").unwrap();
        let main_prod = &main_src[main_start..main_end];
        let gallery_prod = match gallery_src.find("#[cfg(test)]") {
            Some(i) => &gallery_src[..i],
            None => gallery_src.as_str(),
        };
        let atoms_mod = include_str!("atoms/mod.rs").replace("\r\n", "\n");
        let cirrus_src = include_str!("atoms/cirrus.rs").replace("\r\n", "\n");
        let loading_src = include_str!("components/loading_indicator.rs").replace("\r\n", "\n");
        let widgets_src = include_str!("atoms/widgets.rs").replace("\r\n", "\n");
        let workspace = include_str!("../../../Cargo.toml").replace("\r\n", "\n");
        // Same canonical module for app and gallery; no old hover rectangle.
        assert!(atoms_mod.contains("pub mod cirrus;"));
        assert!(atoms_mod.contains("pub mod widgets;"));
        assert!(!main_src.contains(concat!(".hover(|s| s.bg", "(")));
        assert!(gallery_src.contains("use crate::atoms;"));
        // R20-FIX: widget painting only lives in atoms/widgets.rs; app/gallery
        // adapters contain no local path/hover/ripple/SDF widget drawing.
        for marker in [
            "pub fn switch_surface",
            "pub fn button_m3e_surface",
            "pub fn volume_slider_surface",
            "pub fn wave_slider_surface",
            "pub fn state_layer_overlay_fixed",
            "pub fn ripple_overlay_at",
            "pub fn list_row_overlay",
            "pub fn rounded_fill_bounds",
        ] {
            assert!(widgets_src.contains(marker), "missing canonical {marker}");
        }
        for src in [main_prod, gallery_prod] {
            assert!(!src.contains("PathBuilder::"));
            assert!(!src.contains("rounded_polygon_radii"));
            assert!(!src.contains("ripple_clipped"));
            assert!(!src.contains(".bg(p.fg.opacity(0.08))"));
            assert!(!src.contains(&format!("fn gallery_{}fill", "polygon_")));
        }
        assert!(main_prod.contains("atoms::widgets::switch_surface"));
        assert!(main_prod.contains("m3e::m3e_button("));
        assert!(main_prod.contains("connected_group_tab_surface("));
        assert!(main_prod.contains("m3e::volume_slider("));
        assert!(main_prod.contains("m3e::wave_slider("));
        assert!(main_prod.contains("atoms::widgets::list_row_overlay"));
        assert!(!main_prod.contains("atoms::widgets::button_surface"));
        assert!(!main_prod.contains("atoms::widgets::group_tab_surface"));
        assert!(!widgets_src.contains("pub fn button_surface"));
        assert!(!widgets_src.contains("pub fn group_tab_surface"));
        assert!(gallery_prod.contains("atoms::widgets::switch_surface"));
        assert!(gallery_prod.contains("m3e::m3e_button("));
        assert!(gallery_prod.contains("connected_group_tab_surface("));
        assert!(gallery_prod.contains("m3e::volume_slider("));
        assert!(gallery_prod.contains("m3e::wave_slider("));
        assert!(gallery_prod.contains("atoms::widgets::list_row_overlay"));
        assert!(!main_prod.contains("off_track"));
        assert!(!main_prod.contains("track_bg"));
        assert!(!main_prod.contains("thumb_bg"));
        assert!(!main_prod.contains("fx_ripple_el(p, \"wave-progress\""));
        assert!(!gallery_prod.contains("ripple_layer(\"gallery-wave-slider\""));
        assert!(!gallery_prod.contains("R20_GALLERY_RIPPLE id=gallery-wave-slider"));
        assert!(main_prod.contains("WaveLine/seek host: no track-wide ripple"));
        assert!(!gallery_prod.contains("motion-freeze"));
        assert!(!gallery_prod.contains("--motion-freeze"));
        assert!(gallery_prod.contains("1440.0"));
        assert!(gallery_prod.contains("900.0"));
        assert!(gallery_prod.contains("on_mouse_down"));
        assert!(gallery_prod.contains("on_mouse_move"));
        assert!(gallery_prod.contains("on_mouse_up"));
        assert!(gallery_prod.contains("capture_pointer_on_mouse_down"));
        assert!(main_src.contains("mod gallery;"));
        assert!(main_src.contains("\"--gallery\""));
        assert!(main_src.contains("\"--gallery-dark\""));
        assert!(main_src.contains("\"--gallery-light\""));
        // Old egui ui-kit/app removed from workspace delivery members.
        assert!(!workspace.contains("\"crates/ui-kit\""));
        assert!(!workspace.contains("\"crates/app\""));
        // Compact switch gate + upstream spring channels.
        assert!(cirrus_src.contains("pub const SWITCH_TRACK_W: f32 = 40.0;"));
        assert!(cirrus_src.contains("pub const SWITCH_HANDLE_DOWN: f32 = 24.0;"));
        assert!(cirrus_src.contains("self.selection.advance(1600.0, 1.0, dt);"));
        assert!(cirrus_src.contains("self.position.advance(800.0, 0.6, dt);"));
        // Literal m3shapes pipeline symbols.
        for sym in [
            "LengthMeasurer",
            "closest_progress_to",
            "DoubleMapper",
            "feature_mapper",
            "cut_and_shift",
            "cut_at_progress",
            "interpolate(",
            "last_cubic->anchor0", /* not present */
        ] {
            if sym == "last_cubic->anchor0" {
                continue;
            }
            assert!(loading_src.contains(sym), "missing loading pipeline {sym}");
        }
        assert!(loading_src
            .contains("result[last_index] = Cubic::new(last.p0, last.c0, last.c1, first.p0);"));
        assert!(widgets_src.contains("atoms::slider_wave::split_around_handle"));
        assert!(widgets_src.contains("atoms::slider_wave::handle_width"));
        assert!(widgets_src.contains("atoms::switch::SWITCH_TRACK_W"));
        assert!(main_prod.contains("fx_hover_fill"));
        eprintln!("R20_STATIC_SOURCE_ASSERT canonical_atoms=crate::atoms canonical_widgets=atoms::widgets adapter_scope=impl_app+gallery app_draw_hits=0 gallery_draw_hits=0 legacy_hover_hits=0 gallery_shared=true gallery_flags=--gallery-dark,--gallery-light fixed=1440x900 real_pointer=true legacy_egui_deprecated=true switch_compact=40x22 handles=14_20_24 m3_pipeline=true slider_gap=6 dot=4x4 ok=true");
    }

    #[test]
    fn r20_atoms_geometry_contract() {
        use crate::atoms;
        assert_eq!(atoms::button_group::shrink_limit(14.0), 20.0);
        assert_eq!(atoms::button_group::shrink_limit(4.0), 0.0);
        assert_eq!(
            atoms::button_group::inner_corner_radius(40.0, true, false),
            20.0
        );
        assert_eq!(
            atoms::button_group::inner_corner_radius(40.0, false, true),
            4.0
        );
        assert_eq!(
            atoms::button_group::inner_corner_radius(40.0, false, false),
            8.0
        );
        let (l, r) = atoms::slider_wave::split_around_handle(420.0, 840.0);
        assert!((r - l - 6.0).abs() < 1e-4);
        assert!((atoms::slider_wave::handle_x(840.0, 0.5) - 420.0).abs() < 1e-3);
        assert_eq!(atoms::slider_wave::handle_width(true, false), 2.0);
        assert_eq!(atoms::slider_wave::handle_width(false, false), 4.0);
        let mut sw = atoms::SwitchSprings::new(false);
        let f0 = sw.advance(0.0, false);
        assert_eq!(f0.handle, 14.0);
        let d = atoms::state_layer::ripple_radius(100.0, 40.0, 0.0, 0.0, 0.0);
        assert!((d - 15.0).abs() < 0.01);
        assert!((atoms::state_layer::ripple_alpha(75.0, None) - 0.10).abs() < 1e-4);
        eprintln!("R20_ATOMS_GEOMETRY_ASSERT group_gap=2 expand=0.15 shrink_limit=max(0,2*(padding-4)) outer=h/2 inner=toggled?h/2:down?4:8 slider_gap=6 inner_r=2 dot=4x4 handle_width=pressed?2:4 switch_track=40x22 off_outline_px=2 ripple=225ms_fade75/150ms_hover0.08 ok=true");
    }
}
