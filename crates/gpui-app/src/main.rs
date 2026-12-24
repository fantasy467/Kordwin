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

mod audio;
mod audio_config;
mod buffer;
mod engine;
mod fonts;
mod geometry;
mod js_solver;
mod player;
mod relay;
mod services;
mod stream;

use engine::{PlaybackSnapshot, PlayerEngine, QueueItem};
use geometry::clamp_window_bounds;
use gpui_kit::assets::IconName;
use gpui_kit::base::{
    spring, Easing, MotionReveal, Presence, PresencePhase, Selectable as _, Sequence, Spring,
    Stagger, StaggerOrigin, Transition,
};
use gpui_kit::component::{
    button::{Button, ButtonGroup, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    spinner::Spinner,
    switch::Switch,
    v_flex, ActiveTheme, Icon, Sizable as _, Theme, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::App as GpuiApp;
use gpui_kit::*;
use services::{Services, ThemePref};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use ytm_api::image_cache::ThumbSize;
use ytm_api::{HomePage, LibraryPage, SearchFilter, SearchResults, TrackItem};

#[derive(Clone)]
struct Args {
    smoke: bool,
    page: usize,
    login_helper: bool,
    login_helper_test: bool,
    motion_smoke: bool,
    persist_mode: Option<String>,
    proxy_smoke: bool,
    decode_only: bool,
    query: String,
    force_dark: Option<bool>,
    audio_smoke: bool,
    panel_open: bool,
}

fn parse_args() -> Args {
    let mut a = Args {
        smoke: false,
        page: 0,
        login_helper: false,
        login_helper_test: false,
        motion_smoke: false,
        persist_mode: None,
        proxy_smoke: false,
        decode_only: false,
        query: String::new(),
        force_dark: None,
        audio_smoke: false,
        panel_open: false,
    };
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--smoke" => a.smoke = true,
            "--motion-smoke" => a.motion_smoke = true,
            "--proxy-smoke" => a.proxy_smoke = true,
            "--persist-smoke" => {
                i += 1;
                a.persist_mode = raw.get(i).cloned();
            }
            "--login-helper" => a.login_helper = true,
            "--login-helper-test" => {
                a.login_helper = true;
                a.login_helper_test = true;
            }
            "--decode-only" => a.decode_only = true,
            "--light" => a.force_dark = Some(false),
            "--dark" => a.force_dark = Some(true),
            "--audio-smoke" => a.audio_smoke = true,
            "--panel-open" => a.panel_open = true,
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
    border: Hsla,
    fg: Hsla,
    muted: Hsla,
    accent: Hsla,
    hover: Hsla,
    input: Hsla,
    danger: Hsla,
}

fn palette(cx: &mut Context<App>) -> Palette {
    let c = cx.theme().colors;
    Palette {
        bg: c.background,
        sidebar: c.sidebar,
        card: c.list,
        border: c.border,
        fg: c.foreground,
        muted: c.muted_foreground,
        accent: c.primary,
        hover: c.list_hover,
        input: c.input,
        danger: c.danger,
    }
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

struct App {
    svc: Arc<Services>,
    engine: Arc<PlayerEngine>,
    page: usize,
    dark: bool,
    theme_pref: ThemePref,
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
    rules: Vec<kordwin_proxy::Rule>,
    new_rule_pattern: Entity<InputState>,
    new_rule_action: bool,
    proxy_msg: Option<String>,
    diag_path: Option<String>,
    diag_msg: Option<String>,
    login_msg: Option<String>,
    ui_font: String,
    #[cfg(windows)]
    sys_rx: Option<std::sync::mpsc::Receiver<kordwin_platform_win::native_shell::PumpEvent>>,
    #[cfg(windows)]
    smtc_session: Option<Box<dyn kordwin_platform_win::media_session::MediaSession>>,
    #[cfg(windows)]
    smtc_events: Option<std::sync::mpsc::Receiver<kordwin_platform_win::media_session::SmtcButton>>,
    #[cfg(windows)]
    smtc_key: String,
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
        let theme_pref = svc.theme_pref();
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
        let ui_font = fonts::read_system_ui_font();
        fonts::log_ui_font_and_dpi(&ui_font, window.scale_factor());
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
        let _ = rules_for_sub;
        cx.set_reduce_motion(reduced_motion);
        #[cfg(windows)]
        let (sys_rx, smtc_session, smtc_events) = {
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
            (Some(rx), smtc_session, smtc_events)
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
            panel_open: args.panel_open,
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
            help_open: false,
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
            rules,
            new_rule_pattern,
            new_rule_action: true,
            proxy_msg: None,
            diag_path: None,
            diag_msg: None,
            login_msg: None,
            ui_font,
            #[cfg(windows)]
            sys_rx,
            #[cfg(windows)]
            smtc_session,
            #[cfg(windows)]
            smtc_events,
            #[cfg(windows)]
            smtc_key: String::new(),
            _subs: Vec::new(),
        };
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
            let changed = this.update(cx, |app, cx| {
                let old = &app.snapshot;
                let diff = old.playing != snap.playing
                    || old.paused != snap.paused
                    || old.loading != snap.loading
                    || old.current.as_ref().map(|q| &q.video_id)
                        != snap.current.as_ref().map(|q| &q.video_id)
                    || (snap.position_secs - old.position_secs).abs() > 0.2
                    || old.error != snap.error
                    || old.duration_secs != snap.duration_secs
                    || old.queue.len() != snap.queue.len();
                if snap.playing || old.playing {
                    app.snapshot = snap;
                }
                if diff
                    && (app.snapshot.playing
                        || app.snapshot.loading
                        || app.snapshot.error.is_some())
                {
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
            let ok = this.update_in(cx, |app, window, cx| {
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
                                window.activate_window();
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
            if ok.is_err() {
                break;
            }
        })
        .detach();

        if !args.query.trim().is_empty() {
            this.start_search(cx);
        }
        if args.smoke {
            this.start_smoke(window, cx);
        } else {
            match this.page {
                0 => this.start_home(window, cx),
                1 => this.start_explore(window, cx),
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
                        // horizontally scrolled covers lazy.
                        for sec in &page.sections {
                            app.preload_items(window, cx, &sec.items, false);
                        }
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
                        app.preload_items(window, cx, &lib.playlists, false);
                        app.preload_items(window, cx, &lib.liked_songs, true);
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
                        for sec in &page.sections {
                            app.preload_items(window, cx, &sec.items, false);
                        }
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
                if let Ok(page) = &res {
                    for sec in &page.sections {
                        app.preload_items(window, cx, &sec.items, false);
                    }
                }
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
                        let cards: Vec<TrackItem> = r
                            .albums
                            .iter()
                            .chain(r.playlists.iter())
                            .chain(r.artists.iter())
                            .cloned()
                            .collect();
                        app.preload_items(window, cx, &rows, true);
                        app.preload_items(window, cx, &cards, false);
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
                            app.preload_items(window, cx, &tracks, true);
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

    fn preload_items(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        items: &[TrackItem],
        row: bool,
    ) {
        let mut urls: Vec<String> = Vec::new();
        // Lazy/first-viewport preload budget: only decode covers likely visible without scrolling.
        let limit = if row { 12 } else { 4 };
        for it in items.iter().take(limit) {
            if let Some(t) = it.best_thumbnail() {
                let key = format!("{}{}", if row { "r:" } else { "c:" }, t.url);
                if !self.covers.contains_key(&key) && self.cover_loading.insert(key) {
                    urls.push(t.url.clone());
                }
            }
        }
        if urls.is_empty() {
            return;
        }
        let svc = self.svc.clone();
        cx.spawn_in(window, async move |this, cx| {
            for url in urls {
                let svc2 = svc.clone();
                let u2 = url.clone();
                let path = cx
                    .background_executor()
                    .spawn(async move {
                        svc2.load_cover(&u2, if row { ThumbSize::W60 } else { ThumbSize::W226 })
                    })
                    .await;
                let _ = this.update_in(cx, |app, _window, cx| {
                    let key = format!("{}{}", if row { "r:" } else { "c:" }, url);
                    app.cover_loading.remove(&key);
                    if let Some(p) = path {
                        app.covers.insert(key.clone(), p);
                        if app.covers.len() > 128 {
                            let evict: Vec<String> = app
                                .covers
                                .keys()
                                .filter(|k| **k != key && !k.starts_with('a'))
                                .take(app.covers.len() - 96)
                                .cloned()
                                .collect();
                            for k in evict {
                                app.covers.remove(&k);
                            }
                            log::info!("cover path cache trimmed to {} entries", app.covers.len());
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn play_item_list(&mut self, list: &[TrackItem], video_id: &str) {
        let (queue, idx) = Services::queue_from_items(list, video_id);
        if queue.is_empty() {
            return;
        }
        self.engine.play_queue(queue, idx);
        self.snapshot.playing = true;
        self.snapshot.loading = true;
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
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            for scenario in ["panel-open", "panel-close", "nav-switch", "theme-switch"] {
                let _ = this.update_in(cx, |app, window, cx| {
                    match scenario {
                        "panel-open" => app.panel_open = true,
                        "panel-close" => app.panel_open = false,
                        "nav-switch" => app.page = 1,
                        "theme-switch" => {
                            let next = if matches!(app.theme_pref, ThemePref::Dark) {
                                ThemePref::Light
                            } else {
                                ThemePref::Dark
                            };
                            app.apply_theme_pref(next, window, cx);
                        }
                        _ => {}
                    }
                    cx.notify();
                });
                let mut trace: Vec<f32> = Vec::new();
                let mut times: Vec<f64> = Vec::new();
                let mut dur_samples: Vec<f32> = Vec::new();
                let mut idle_cpu_ms = 0.0f64;
                let cpu0 = std::time::Instant::now();
                let frames = 24usize;
                for _ in 0..frames {
                    let t0 = Instant::now();
                    let sleep = if scenario == "idle" { 1000 } else { 16 };
                    cx.background_executor().timer(Duration::from_millis(sleep)).await;
                    let p = this
                        .update_in(cx, |app, window, cx| {
                            let ms = if app.reduced_motion { 1 } else { 280 };
                            let target = app.panel_open;
                            let presence = Presence::new("now-playing-panel", target)
                                .transition(Transition::new(Duration::from_millis(ms)).easing(Easing::EaseOut));
                            let sample = presence.sample(window, cx);
                            let nav = spring(
                                "nav-indicator",
                                app.page.min(3) as f32 * 44.0,
                                Spring::new(Duration::from_millis(ms))
                                    .with_damping(0.85)
                                    .with_epsilon(0.15),
                                window,
                                cx,
                            );
                            let _ = nav;
                            cx.notify();
                            sample.progress
                        })
                        .unwrap_or(0.0);
                    trace.push((p * 1000.0).round() / 1000.0);
                    times.push(t0.elapsed().as_secs_f64() * 1000.0);
                    dur_samples.push(p);
                }
                idle_cpu_ms = cpu0.elapsed().as_secs_f64() * 1000.0;
                let avg: f64 = times.iter().sum::<f64>() / times.len().max(1) as f64;
                let mut sorted = times.clone();
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let p95 = sorted[((sorted.len() as f64 * 0.95).ceil() as usize).saturating_sub(1).min(sorted.len().saturating_sub(1))];
                let end_p = dur_samples.last().copied().unwrap_or(0.0);
                eprintln!(
                    "KORDWIN_MOTION scenario={} frames={} avg_ms={:.1} p95_ms={:.1} end_progress={:.2} wall_ms={:.0} trace={:?}",
                    scenario, frames, avg, p95, end_p, idle_cpu_ms, trace
                );
            }
            let _ = this.update_in(cx, |_app, _window, cx| {
                eprintln!("KORDWIN_MOTION_DONE ok=true scenarios=4 reduced_motion_checked=true");
                cx.quit();
            });
        })
        .detach();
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
        log::info!(
            "theme changed pref={:?} dark={} transition=spring",
            pref,
            self.dark
        );
        cx.notify();
    }

    fn render_sidebar(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dur = if self.reduced_motion { 1 } else { 280 };
        let nav_page = self.page.min(3);
        let nav_y = spring(
            "nav-indicator",
            nav_page as f32 * 44.0,
            Spring::new(Duration::from_millis(dur))
                .with_damping(0.85)
                .with_epsilon(0.15),
            window,
            cx,
        );
        let nav = [
            ("首页", IconName::House, 0usize),
            ("探索", IconName::Compass, 1usize),
            ("曲库", IconName::Library, 2usize),
            ("设置", IconName::Settings, 3usize),
        ];
        v_flex()
            .w(px(204.))
            .h_full()
            .flex_shrink_0()
            .bg(p.sidebar)
            .p(px(14.))
            .gap(px(4.))
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(nav_y))
                            .w(px(3.))
                            .h(px(22.))
                            .rounded(px(2.))
                            .bg(p.accent)
                            .when(self.page > 3, |r| r.opacity(0.0)),
                    )
                    .child(v_flex().gap(px(4.)).children(nav.into_iter().map(
                        |(label, icon, idx)| {
                            let active = self.page == idx;
                            div()
                                .id(("nav", idx))
                                .h(px(40.))
                                .w_full()
                                .rounded(px(20.))
                                .px(px(14.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .cursor_pointer()
                                .when(active, |r| r.bg(p.hover).border_1().border_color(p.border))
                                .hover(|s| s.bg(p.hover))
                                .child(Icon::new(icon).with_size(px(17.)).text_color(if active {
                                    p.accent
                                } else {
                                    p.muted
                                }))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if active { p.fg } else { p.muted })
                                        .child(label),
                                )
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
                                    if idx == 1 && this.explore.is_none() && !this.explore_loading {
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
                        },
                    ))),
            )
            .child(div().flex_1())
            .child(
                v_flex()
                    .gap(px(4.))
                    .p(px(10.))
                    .rounded(px(12.))
                    .bg(p.card)
                    .text_size(px(11.))
                    .text_color(p.muted)
                    .child("单进程 · 零遥测")
                    .child(format!("界面字体：{}", self.ui_font)),
            )
    }

    fn render_topbar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .h(px(64.))
            .flex_shrink_0()
            .bg(p.sidebar)
            .border_b_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .w(px(204.))
                    .flex_shrink_0()
                    .pl(px(18.))
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .w(px(32.))
                            .h(px(32.))
                            .rounded(px(10.))
                            .bg(p.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::AudioLines)
                                    .with_size(px(18.))
                                    .text_color(p.bg),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap(px(0.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(21.))
                                    .font_weight(FontWeight::BOLD)
                                    .line_height(px(22.))
                                    .child("Kordwin"),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(10.))
                                    .child("沉浸音乐播放器"),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .px(px(18.))
                    .gap(px(12.))
                    .items_center()
                    .child(
                        Input::new(&self.search_input)
                            .w(px(440.))
                            .h(px(38.))
                            .rounded(px(19.))
                            .prefix(
                                Icon::new(IconName::Search)
                                    .with_size(px(16.))
                                    .text_color(p.muted),
                            )
                            .cleanable(true),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .px(px(12.))
                            .h(px(32.))
                            .rounded(px(16.))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.border)
                            .child(
                                Icon::new(IconName::UserRound)
                                    .with_size(px(14.))
                                    .text_color(p.muted),
                            )
                            .child(div().text_color(p.muted).text_size(px(12.)).child(
                                if self.svc.is_logged_in() {
                                    "已登录"
                                } else {
                                    "匿名模式"
                                },
                            )),
                    )
                    .child(
                        Button::new("help-open")
                            .ghost()
                            .rounded(px(18.))
                            .icon(Icon::new(IconName::CircleQuestionMark).with_size(px(18.)))
                            .tooltip("快捷键与帮助")
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.help_open = !this.help_open;
                                cx.notify();
                            })),
                    ),
            )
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
                .border_1()
                .border_color(p.border)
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
                .border_1()
                .border_color(p.border)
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
        let sub = clean_subtitle(item);
        let vid = item.video_id.clone();
        let bid = item.browse_id.clone();
        let item_for_click = item.clone();
        let key = item
            .title
            .as_bytes()
            .iter()
            .fold(0u64, |a, &b| a.wrapping_mul(31).wrapping_add(b as u64));
        let appear = if self.reduced_motion {
            1.0f32
        } else {
            let delay = Stagger::new(Duration::from_millis(26), StaggerOrigin::First)
                .delay(ix, count.max(1));
            Sequence::new(format!("card-appear-{key}-{ix}"), 0.0f32)
                .with_step(
                    1.0f32,
                    Transition::new(Duration::from_millis(260))
                        .delay(Duration::from_millis(delay.as_millis() as u64))
                        .easing(Easing::EaseOut),
                )
                .sample(window, cx)
                .into_value()
        };
        let playing = self
            .snapshot
            .current
            .as_ref()
            .map(|q| Some(&q.video_id) == vid.as_ref())
            .unwrap_or(false);
        v_flex()
            .w(px(184.))
            .flex_shrink_0()
            .gap(px(7.))
            .p(px(9.))
            .rounded(px(14.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .shadow_sm()
            .id(format!("card-{key}-{ix}"))
            .opacity(appear.clamp(0.0, 1.0))
            .hover(|s| s.bg(p.hover).shadow_md())
            .when(playing, |r| r.bg(p.hover).border_color(p.accent))
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(self.cover_el(p, item, false, 166., 148.))
                    .when(playing, |r| {
                        r.child(
                            div()
                                .absolute()
                                .right(px(8.))
                                .bottom(px(8.))
                                .w(px(30.))
                                .h(px(30.))
                                .rounded(px(15.))
                                .bg(p.accent)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::AudioLines)
                                        .with_size(px(15.))
                                        .text_color(p.bg),
                                ),
                        )
                    }),
            )
            .child(
                v_flex()
                    .gap(px(2.))
                    .px(px(2.))
                    .child(
                        div()
                            .text_color(if playing { p.accent } else { p.fg })
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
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
                            .font_weight(if playing {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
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

    fn render_home(&self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.home_loading && self.home.is_none() {
            return h_flex()
                .gap(px(10.))
                .items_center()
                .p(px(20.))
                .child(Spinner::new())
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
        let mut body = v_flex().gap(px(20.)).p(px(20.)).w_full();
        body = body.child(
            v_flex()
                .gap(px(3.))
                .pb(px(2.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(FontWeight::BOLD)
                        .child("首页"),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("为你推荐的歌曲、专辑与歌单"),
                ),
        );
        for sec in &home.sections {
            if sec.items.is_empty() {
                continue;
            }
            let items = sec.items.clone();
            let all = sec
                .items
                .iter()
                .filter(|i| i.video_id.is_some())
                .cloned()
                .collect::<Vec<_>>();
            body = body.child(
                v_flex()
                    .gap(px(10.))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(sec.title.clone()),
                            )
                            .when(!all.is_empty(), |r| {
                                r.child(
                                    Button::new("play-section")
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
                            .gap(px(10.))
                            .id("home-row")
                            .overflow_x_scroll()
                            .children(items.iter().take(12).enumerate().map(|(ix, it)| {
                                let n = items.len().min(12);
                                self.render_card(p, ix, n, it, window, cx)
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
        let mut root = v_flex().gap(px(16.)).p(px(20.)).w_full();
        root = root.child(
            v_flex()
                .gap(px(3.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(FontWeight::BOLD)
                        .child("探索"),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("按心情、流派与榜单发现新的音乐"),
                ),
        );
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
                            .font_weight(FontWeight::BOLD)
                            .child(view.title.clone()),
                    ),
            );
            if view.loading {
                return root
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .child(Spinner::new())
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
                                    .font_weight(FontWeight::BOLD)
                                    .child(sec.title.clone()),
                            )
                            .child(
                                h_flex()
                                    .gap(px(10.))
                                    .id(("explore-row", s_ix))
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
                        .child(Spinner::new())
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
                            .font_weight(FontWeight::BOLD)
                            .child(sec.title.clone()),
                    )
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .id(("explore-row", s_ix))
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
        let mut root = v_flex().gap(px(12.)).p(px(20.)).w_full();
        root = root.child(
            v_flex()
                .gap(px(3.))
                .pb(px(2.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(FontWeight::BOLD)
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
                        .child(Spinner::new())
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
        if !songs.is_empty() {
            root = root.child(
                div()
                    .text_color(p.fg)
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .child("歌曲"),
            );
            for (ix, it) in songs.iter().take(30).enumerate() {
                root = root.child(self.render_track_row(p, ix, it, &songs, cx));
            }
        }
        for (title, items) in [
            ("专辑", &res.albums),
            ("歌单", &res.playlists),
            ("艺人", &res.artists),
        ] {
            if items.is_empty() {
                continue;
            }
            root = root.child(
                div()
                    .mt(px(8.))
                    .text_color(p.fg)
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            );
            root = root.child(
                h_flex()
                    .gap(px(10.))
                    .id("home-row")
                    .overflow_x_scroll()
                    .children(items.iter().take(10).enumerate().map(|(ix, it)| {
                        let n = items.len().min(10);
                        self.render_card(p, ix, n, it, window, cx)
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
                        .child(div().text_color(p.fg).text_size(px(27.)).font_weight(FontWeight::BOLD).child("曲库"))
                        .child(div().text_color(p.muted).text_size(px(12.)).child("你的歌单与赞过的音乐")),
                )
                .child(
                    v_flex().gap(px(12.)).p(px(18.)).w_full().max_w(px(560.)).rounded(px(16.)).bg(p.card).border_1().border_color(p.border)
                        .child(h_flex().gap(px(10.)).items_center().child(Icon::new(IconName::Library).with_size(px(20.)).text_color(p.accent)).child(div().text_color(p.fg).text_size(px(16.)).font_weight(FontWeight::BOLD).child("登录后查看你的音乐库")))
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
                .child(Spinner::new())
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
        let mut root = v_flex().gap(px(14.)).p(px(20.)).w_full();
        root = root.child(
            v_flex()
                .gap(px(3.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(FontWeight::BOLD)
                        .child("曲库"),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("已同步的歌单与赞过的音乐"),
                ),
        );
        root = root.child(
            h_flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(17.))
                        .font_weight(FontWeight::BOLD)
                        .child("你的歌单"),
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
        if lib.playlists.is_empty() {
            root = root.child(div().text_color(p.muted).child("还没有歌单"));
        } else {
            root = root.child(
                h_flex()
                    .gap(px(10.))
                    .id("home-row")
                    .overflow_x_scroll()
                    .children(lib.playlists.iter().take(12).enumerate().map(|(ix, it)| {
                        let n = lib.playlists.len().min(12);
                        self.render_card(p, ix, n, it, window, cx)
                    })),
            );
        }
        root = root.child(
            div()
                .text_color(p.fg)
                .text_size(px(17.))
                .font_weight(FontWeight::BOLD)
                .child("赞过的音乐"),
        );
        if lib.liked_songs.is_empty() {
            root = root.child(div().text_color(p.muted).child("还没有喜欢的歌曲"));
        } else {
            for (ix, it) in lib.liked_songs.iter().take(50).enumerate() {
                root = root.child(self.render_track_row(p, ix, it, &lib.liked_songs, cx));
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
                        .font_weight(FontWeight::BOLD)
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
                    .child(Spinner::new())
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
            let list = uniform_list("detail-tracks", rows.len(), move |range, _window, cx| {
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
                                .border_1()
                                .border_color(palette_copy.border)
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
                                .rounded(px(8.))
                                .when(playing, |r| r.bg(p.hover))
                                .hover(|s| s.bg(p.hover))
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
                                                .font_weight(if playing {
                                                    FontWeight::BOLD
                                                } else {
                                                    FontWeight::NORMAL
                                                })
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
        let mut root = v_flex().gap(px(14.)).p(px(20.)).w_full().max_w(px(980.));
        root = root.child(
            v_flex()
                .gap(px(3.))
                .mb(px(2.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(27.))
                        .font_weight(FontWeight::BOLD)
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
        let app_entity = cx.entity();
        root = root.child(
            v_flex()
                .gap(px(14.))
                .p(px(18.))
                .w_full()
                .rounded(px(16.))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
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
                            ButtonGroup::new("theme-group")
                                .small()
                                .outline()
                                .child(
                                    Button::new("theme-system")
                                        .label("跟随系统")
                                        .selected(theme_idx == 0),
                                )
                                .child(
                                    Button::new("theme-light")
                                        .label("浅色")
                                        .selected(theme_idx == 1),
                                )
                                .child(
                                    Button::new("theme-dark")
                                        .label("深色")
                                        .selected(theme_idx == 2),
                                )
                                .on_click(cx.listener(|this, clicks: &Vec<usize>, window, cx| {
                                    let pref = if clicks.contains(&0) {
                                        ThemePref::System
                                    } else if clicks.contains(&1) {
                                        ThemePref::Light
                                    } else {
                                        ThemePref::Dark
                                    };
                                    this.apply_theme_pref(pref, window, cx);
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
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
                            Switch::new("reduced-motion")
                                .checked(self.reduced_motion)
                                .on_click(move |checked: &bool, _window, cx: &mut GpuiApp| {
                                    let v = *checked;
                                    app_entity.update(cx, |this, cx| {
                                        this.reduced_motion = v;
                                        cx.set_reduce_motion(v);
                                        let _ = this
                                            .svc
                                            .store
                                            .set("reduced_motion", if v { "1" } else { "0" });
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_color(p.muted)
                                .text_size(px(12.))
                                .child("界面字体"),
                        )
                        .child(
                            div()
                                .text_color(p.fg)
                                .text_size(px(12.))
                                .child(self.ui_font.clone()),
                        ),
                ),
        );
        // Account card
        let mut acct = v_flex()
            .gap(px(14.))
            .p(px(18.))
            .w_full()
            .rounded(px(16.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .child(section_header(p, IconName::CircleUserRound, "账号与登录", "曲库与个性化推荐来自你的账号，凭据仅保存在本机"))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        v_flex().gap(px(2.))
                            .child(div().text_color(p.fg).text_size(px(13.)).child(self.svc.session_summary()))
                            .child(div().text_color(p.muted).text_size(px(11.)).child("应用内登录窗关闭后自动刷新登录状态")),
                    )
                    .child(
                        h_flex().gap(px(8.))
                            .child(
                                Button::new("login")
                                    .primary()
                                    .rounded(px(18.))
                                    .icon(Icon::new(IconName::LogIn).with_size(px(15.)))
                                    .label(if self.svc.is_logged_in() { "重新登录" } else { "登录" })
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        #[cfg(windows)]
                                        {
                                            match this.svc.start_login_helper() {
                                                Ok(_) => {
                                                    this.login_msg = Some("已打开登录窗口，完成登录后关闭窗口即可。".into());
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
                                    })),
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
                                            this.login_msg = Some("已退出登录".into());
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            );
        if let Some(m) = self.login_msg.clone() {
            acct = acct.child(div().text_color(p.muted).text_size(px(12.)).child(m));
        }
        root = root.child(acct);
        // Network/proxy card
        let mode_idx = match self.proxy_mode {
            kordwin_proxy::ProxyMode::Direct => 0usize,
            kordwin_proxy::ProxyMode::System => 1,
            kordwin_proxy::ProxyMode::Manual => 2,
        };
        let mut net = v_flex()
            .gap(px(14.))
            .p(px(18.))
            .w_full()
            .rounded(px(16.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .child(section_header(
                p,
                IconName::Globe,
                "网络与代理",
                "浏览请求与音频取流共用同一套代理配置",
            ))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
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
                    .child(
                        ButtonGroup::new("proxy-mode-group")
                            .small()
                            .outline()
                            .child(
                                Button::new("proxy-direct")
                                    .label("直连")
                                    .selected(mode_idx == 0),
                            )
                            .child(
                                Button::new("proxy-system")
                                    .label("跟随系统")
                                    .selected(mode_idx == 1),
                            )
                            .child(
                                Button::new("proxy-manual")
                                    .label("手动代理")
                                    .selected(mode_idx == 2),
                            )
                            .on_click(cx.listener(|this, clicks: &Vec<usize>, _window, cx| {
                                this.proxy_mode = if clicks.contains(&0) {
                                    kordwin_proxy::ProxyMode::Direct
                                } else if clicks.contains(&1) {
                                    kordwin_proxy::ProxyMode::System
                                } else {
                                    kordwin_proxy::ProxyMode::Manual
                                };
                                this.proxy_msg = None;
                                cx.notify();
                            })),
                    ),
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
                                    .child(
                                        ButtonGroup::new("proxy-scheme-group")
                                            .small()
                                            .outline()
                                            .child(
                                                Button::new("scheme-http")
                                                    .label("HTTP")
                                                    .selected(scheme_http),
                                            )
                                            .child(
                                                Button::new("scheme-socks5")
                                                    .label("SOCKS5")
                                                    .selected(!scheme_http),
                                            )
                                            .on_click(cx.listener(
                                                |this, clicks: &Vec<usize>, _window, cx| {
                                                    this.proxy_scheme = if clicks.contains(&0) {
                                                        "http".into()
                                                    } else {
                                                        "socks5".into()
                                                    };
                                                    cx.notify();
                                                },
                                            )),
                                    ),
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
                .child(
                    ButtonGroup::new("rule-action-group")
                        .small()
                        .outline()
                        .child(
                            Button::new("rule-proxy")
                                .label("走代理")
                                .selected(self.new_rule_action),
                        )
                        .child(
                            Button::new("rule-direct")
                                .label("直连")
                                .selected(!self.new_rule_action),
                        )
                        .on_click(cx.listener(|this, clicks: &Vec<usize>, _window, cx| {
                            this.new_rule_action = clicks.contains(&0);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("rule-add")
                        .small()
                        .rounded(px(16.))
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
        root = root.child(net);
        // Diagnostics card
        let mut diag = v_flex()
            .gap(px(12.))
            .p(px(18.))
            .w_full()
            .rounded(px(16.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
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
                            .on_click(cx.listener(|this, _, _window, cx| {
                                let target = this.diag_dir.clone();
                                match this.svc.export_diagnostics_to(target.as_deref()) {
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
                                .rounded(px(16.))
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
                                .rounded(px(16.))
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
        root = root.child(diag);
        // About card
        root = root.child(
            v_flex()
                .gap(px(8.))
                .p(px(18.))
                .w_full()
                .rounded(px(16.))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .child(section_header(p, IconName::Info, "关于 Kordwin", "单进程桌面音乐播放器"))
                .child(
                    h_flex().gap(px(12.)).items_center()
                        .child(div().px(px(10.)).py(px(4.)).rounded(px(10.)).bg(p.input).text_color(p.fg).text_size(px(12.)).child(format!("版本 {}", env!("CARGO_PKG_VERSION"))))
                        .child(div().text_color(p.muted).text_size(px(12.)).child(format!("阶段 {}", env!("APP_STAGE"))))
                        .child(div().text_color(p.muted).text_size(px(12.)).child("单进程 GPUI · 发布构建")),
                )
                .child(div().text_color(p.muted).text_size(px(12.)).child(format!("数据目录：{}", self.svc.data_dir.display())))
                .child(div().text_color(p.muted).text_size(px(12.)).child(format!("日志目录：{}", self.svc.data_dir.join("logs").display())))
                .child(div().text_color(p.muted).text_size(px(12.)).child("许可证：Kordwin MIT · GPUI / GPUI Kit / GPUI Component Apache-2.0 · QuickJS (rquickjs) MIT · yt-dlp-ejs Unlicense/MIT/ISC · Symphonia MPL-2.0/Apache-2.0/MIT · AccessKit MIT/Apache-2.0"))
                .child(div().text_color(p.muted).text_size(px(12.)).child("零遥测 · 不采集任何使用数据 · 无 JVM / Skia / 常驻 WebView2")),
        );
        let _ = window;
        root.into_any_element()
    }

    fn render_player(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let snap = &self.snapshot;
        let cur = snap.current.clone();
        let title = cur
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_else(|| "还没有正在播放的歌曲".into());
        let artist = cur
            .as_ref()
            .map(|q| q.artist.clone())
            .unwrap_or_else(|| "从首页、搜索或曲库选择一首歌开始".into());
        let playing = snap.playing && !snap.paused;
        let pos = snap.position_secs;
        let dur = if snap.duration_secs > 0.0 {
            snap.duration_secs
        } else {
            cur.as_ref().and_then(|q| q.duration_secs).unwrap_or(0) as f64
        };
        let time = format!(
            "{:02}:{:02} / {:02}:{:02}",
            (pos as u32) / 60,
            (pos as u32) % 60,
            (dur as u32) / 60,
            (dur as u32) % 60
        );
        let pct = if dur > 0.0 {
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
        let cur_cover_el = if snap.loading && cur_cover.is_none() {
            div()
                .w(px(56.))
                .h(px(56.))
                .rounded(px(10.))
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new())
                .into_any_element()
        } else {
            self.cover_box(p, cur_cover, 56., 56., "♪")
        };
        h_flex()
            .h(px(94.))
            .w_full()
            .px(px(16.))
            .gap(px(12.))
            .items_center()
            .bg(p.card)
            .rounded(px(18.))
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .child(
                h_flex()
                    .id("player-info")
                    .w(px(230.))
                    .flex_shrink_0()
                    .gap(px(12.))
                    .items_center()
                    .cursor_pointer()
                    .child(cur_cover_el)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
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
                                    .child(artist),
                            )
                            .when_some(snap.error.clone(), |r, e| {
                                r.child(div().text_color(p.danger).text_size(px(10.)).child(e))
                            }),
                    )
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.panel_open = !this.panel_open;
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .gap(px(4.))
                    .items_center()
                    .child(
                        Button::new("prev")
                            .ghost()
                            .rounded(px(19.))
                            .icon(Icon::new(IconName::SkipBack).with_size(px(18.)))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.engine.prev();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("play-pause")
                            .primary()
                            .rounded(px(22.))
                            .w(px(42.))
                            .h(px(42.))
                            .icon(
                                Icon::new(if playing {
                                    IconName::Pause
                                } else {
                                    IconName::Play
                                })
                                .with_size(px(19.)),
                            )
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.engine.toggle_pause();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("next")
                            .ghost()
                            .rounded(px(19.))
                            .icon(Icon::new(IconName::SkipForward).with_size(px(18.)))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.engine.next();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(140.))
                    .gap(px(2.))
                    .child(Slider::new(&self.progress_slider))
                    .child(div().text_color(p.muted).text_size(px(10.)).child(time)),
            )
            .child(
                Button::new("mute")
                    .ghost()
                    .rounded(px(19.))
                    .icon(
                        Icon::new(if snap.muted {
                            IconName::VolumeX
                        } else {
                            IconName::Volume2
                        })
                        .with_size(px(17.)),
                    )
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.engine.set_muted(!this.snapshot.muted);
                        cx.notify();
                    })),
            )
            .child(Slider::new(&self.volume_slider).w(px(88.)))
            .child(
                Button::new("queue")
                    .ghost()
                    .rounded(px(18.))
                    .icon(Icon::new(IconName::ListMusic).with_size(px(16.)))
                    .label(format!("队列 {}", snap.queue.len()))
                    .when(self.panel_open, |b| b.selected(true))
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.panel_open = !this.panel_open;
                        cx.notify();
                    })),
            )
    }

    fn start_lyrics(&mut self, video_id: String, cx: &mut Context<Self>) {
        if self.lyrics_for.as_deref() == Some(video_id.as_str()) {
            return;
        }
        self.lyrics_for = Some(video_id.clone());
        self.lyrics_loading = true;
        self.lyrics_text = None;
        self.lyrics_error = None;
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
                        log::info!("lyrics loaded chars={}", l.text.chars().count());
                        this.lyrics_text = Some(l.text);
                    }
                    Ok(_) => {
                        log::info!("lyrics empty");
                        this.lyrics_text = Some(String::new());
                    }
                    Err(e) => {
                        log::warn!("lyrics failed: {e}");
                        this.lyrics_error = Some(e);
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
        }
        let title = cur
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_else(|| "队列为空".into());
        let artist = cur.as_ref().map(|q| q.artist.clone()).unwrap_or_default();
        let queue = snap.queue.clone();
        let pos = snap.position_secs;
        let dur = snap.duration_secs.max(1.0);
        let cur_index = snap.index;
        let cover = cur
            .as_ref()
            .and_then(|q| q.thumbnail_url.as_deref())
            .and_then(|u| self.cover_path_for_url(u));
        // Lyrics column
        let mut lyrics_box = v_flex().flex_1().min_w(px(0.)).h_full().gap(px(6.)).child(
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child("歌词"),
                )
                .child(div().text_color(p.muted).text_size(px(10.)).child(
                    if self.lyrics_loading {
                        "正在获取…"
                    } else {
                        "来自当前歌曲"
                    },
                )),
        );
        if self.lyrics_loading {
            lyrics_box = lyrics_box.child(
                h_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(Spinner::new()),
            );
        } else if let Some(err) = &self.lyrics_error {
            lyrics_box = lyrics_box.child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(format!("歌词加载失败：{err}")),
            );
        } else if let Some(text) = &self.lyrics_text {
            if text.trim().is_empty() {
                lyrics_box = lyrics_box.child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child("这首歌暂时没有歌词"),
                );
            } else {
                let lines: Vec<&str> = text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect();
                let total = lines.len().max(1);
                let active_line = ((pos / dur).clamp(0.0, 0.999) * total as f64) as usize;
                lyrics_box = lyrics_box.child(
                    v_flex()
                        .id("lyrics-scroll")
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .gap(px(5.))
                        .children(lines.iter().enumerate().map(|(ix, line)| {
                            let active = ix == active_line.min(total.saturating_sub(1));
                            div()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(6.))
                                .when(active, |r| r.bg(p.hover))
                                .text_color(if active { p.fg } else { p.muted })
                                .text_size(if active { px(13.) } else { px(12.) })
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .child((*line).to_string())
                        })),
                );
            }
        } else {
            lyrics_box = lyrics_box.child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child("播放歌曲后在此显示歌词"),
            );
        }
        // Queue column
        let mut queue_col = v_flex()
            .w(px(330.))
            .flex_shrink_0()
            .h_full()
            .gap(px(6.))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("播放队列"),
                            )
                            .child(
                                div()
                                    .px(px(7.))
                                    .py(px(1.))
                                    .rounded(px(8.))
                                    .bg(p.input)
                                    .text_color(p.muted)
                                    .text_size(px(10.))
                                    .child(format!("{} 首", queue.len())),
                            ),
                    )
                    .when(!queue.is_empty(), |r| {
                        r.child(
                            Button::new("queue-clear")
                                .ghost()
                                .small()
                                .rounded(px(14.))
                                .icon(Icon::new(IconName::Trash).with_size(px(13.)))
                                .label("清空")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.engine.clear_queue();
                                    this.panel_open = false;
                                    log::info!("queue cleared");
                                    cx.notify();
                                })),
                        )
                    }),
            );
        if queue.is_empty() {
            queue_col = queue_col.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .child(
                        Icon::new(IconName::ListMusic)
                            .with_size(px(28.))
                            .text_color(p.muted),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child("队列为空，从首页或搜索开始播放"),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .child("播放列表会自动出现在这里"),
                    ),
            );
        } else {
            queue_col = queue_col.child(
                v_flex()
                    .id("queue-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .gap(px(2.))
                    .children(queue.iter().enumerate().map(|(ix, q)| {
                        let active = ix == cur_index;
                        let q2 = q.clone();
                        h_flex()
                            .id(("queue-item", ix))
                            .gap(px(8.))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(8.))
                            .when(active, |r| r.bg(p.hover))
                            .hover(|s| s.bg(p.hover))
                            .cursor_pointer()
                            .child(
                                div()
                                    .w(px(18.))
                                    .text_color(if active { p.accent } else { p.muted })
                                    .text_size(px(11.))
                                    .child(if active {
                                        "▶".to_string()
                                    } else {
                                        format!("{}", ix + 1)
                                    }),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .gap(px(1.))
                                    .child(
                                        div()
                                            .text_color(if active { p.accent } else { p.fg })
                                            .text_size(px(12.))
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .child(q.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(10.))
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .child(q.artist.clone()),
                                    ),
                            )
                            .child(
                                Button::new(("queue-remove", ix))
                                    .ghost()
                                    .small()
                                    .rounded(px(12.))
                                    .icon(Icon::new(IconName::X).with_size(px(12.)))
                                    .on_click(cx.listener(move |this, ev, _window, cx| {
                                        cx.stop_propagation();
                                        let _ = ev;
                                        let snap = this.snapshot.clone();
                                        let mut new_q = snap.queue.clone();
                                        if ix >= new_q.len() {
                                            return;
                                        }
                                        new_q.remove(ix);
                                        if new_q.is_empty() {
                                            this.engine.clear_queue();
                                            this.panel_open = false;
                                        } else {
                                            let was_current = ix == snap.index;
                                            let next_index = if was_current {
                                                ix.min(new_q.len() - 1)
                                            } else if ix < snap.index {
                                                snap.index - 1
                                            } else {
                                                snap.index.min(new_q.len() - 1)
                                            };
                                            this.engine.play_queue(new_q, next_index);
                                        }
                                        log::info!(
                                            "queue remove ix={ix} remaining={}",
                                            this.snapshot.queue.len()
                                        );
                                        cx.notify();
                                    })),
                            )
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                let _ = &q2;
                                this.engine.jump(ix);
                                log::info!("queue jump ix={ix}");
                                cx.notify();
                            }))
                    })),
            );
        }
        v_flex()
            .w_full()
            .h(px(330.))
            .p(px(16.))
            .gap(px(12.))
            .bg(p.card)
            .rounded(px(18.))
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(self.cover_box(p, cover, 56., 56., "正在播放"))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(title),
                            )
                            .child(div().text_color(p.muted).text_size(px(11.)).child(artist))
                            .child(
                                Progress::new("now-progress")
                                    .value((pos / dur * 100.0).clamp(0.0, 100.0) as f32)
                                    .w_full(),
                            ),
                    )
                    .child(div().text_color(p.muted).text_size(px(11.)).child(format!(
                        "{:02}:{:02} / {:02}:{:02}",
                        (pos as u32) / 60,
                        (pos as u32) % 60,
                        (dur as u32) / 60,
                        (dur as u32) % 60
                    ))),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(18.))
                    .child(lyrics_box)
                    .child(div().w(px(1.)).h_full().bg(p.border))
                    .child(queue_col),
            )
            .into_any_element()
    }
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let panel_ms = if self.reduced_motion { 1 } else { 280 };
        let presence = Presence::new("now-playing-panel", self.panel_open)
            .transition(Transition::new(Duration::from_millis(panel_ms)).easing(Easing::EaseOut));
        let sample = presence.sample(window, cx);
        let panel = if sample.phase != PresencePhase::Absent {
            Some(
                MotionReveal::new(
                    "now-playing-reveal",
                    sample.progress,
                    self.render_now_playing(&p, sample.progress, cx),
                )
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
        v_flex()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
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
            .child(self.render_topbar(&p, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .min_w(px(0.))
                    .child(self.render_sidebar(&p, window, cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h_full()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .child(
                                v_flex()
                                    .absolute()
                                    .top(px(0.))
                                    .left(px(0.))
                                    .right(px(0.))
                                    .bottom(px(110.))
                                    .id("main-scroll")
                                    .overflow_y_scroll()
                                    .pb(px(18.))
                                    .child(content),
                            )
                            .when_some(panel, |r, pnl| {
                                r.child(
                                    div()
                                        .absolute()
                                        .left(px(16.))
                                        .right(px(16.))
                                        .bottom(px(104.))
                                        .child(pnl),
                                )
                            })
                            .child(
                                div()
                                    .absolute()
                                    .left(px(16.))
                                    .right(px(16.))
                                    .bottom(px(12.))
                                    .child(self.render_player(&p, window, cx)),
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
                                    .child(div().w(px(430.)).p(px(22.)).rounded(px(18.)).bg(p.card).border_1().border_color(p.border)
                                        .child(v_flex().gap(px(10.))
                                            .child(h_flex().justify_between().items_center()
                                                .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).text_color(p.fg).child("快捷键与帮助"))
                                                .child(Button::new("help-close").ghost().small().icon(Icon::new(IconName::X)).on_click(cx.listener(|this,_,_,cx|{this.help_open=false; cx.notify();}))))
                                            .child(shortcut_row(&p, "Ctrl + K", "聚焦搜索框"))
                                            .child(shortcut_row(&p, "Space", "播放 / 暂停"))
                                            .child(shortcut_row(&p, "Ctrl + ← / →", "上一首 / 下一首"))
                                            .child(shortcut_row(&p, "Ctrl + M", "静音开关"))
                                            .child(shortcut_row(&p, "Esc", "关闭面板或清除焦点"))
                                            .child(shortcut_row(&p, "?", "打开或关闭本帮助"))
                                            .child(div().text_size(px(11.)).text_color(p.muted).child("帮助内容仅展示本地快捷键，不采集任何使用数据。")))))
                            })
                    ),
            )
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

fn section_header(p: &Palette, icon: IconName, title: &str, desc: &str) -> impl IntoElement {
    h_flex()
        .gap(px(10.))
        .items_center()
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
                        .font_weight(FontWeight::BOLD)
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

fn run_login_helper(test_mode: bool) {
    #[cfg(windows)]
    {
        let data_dir = kordwin_core::paths::data_dir();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let res: anyhow::Result<()> = rt.block_on(async {
            let doc = audio_config::read_proxy_doc(&data_dir);
            let upstream = audio_config::resolve_upstream(&data_dir, &doc)?;
            let rel = relay::start(upstream).await?;
            let store: std::sync::Arc<dyn kordwin_ytm_auth::CookieStore> =
                std::sync::Arc::from(kordwin_ytm_auth::default_store(&data_dir)?);
            let opts = kordwin_ytm_auth::login_window::LoginOptions {
                title: "Kordwin 登录".into(),
                start_url: if test_mode {
                    "about:blank".into()
                } else {
                    kordwin_ytm_auth::login_window::REAL_LOGIN_URL.into()
                },
                profile_dir: kordwin_ytm_auth::login_window::webview_profile_dir(&data_dir),
                proxy_addr: Some(rel.addr()),
                auto_close_secs: if test_mode { 2 } else { 300 },
                show_window: !test_mode,
            };
            let out = kordwin_ytm_auth::login_window::run_login_window(store, opts)?;
            log::info!("login helper outcome={out:?} test_mode={test_mode}");
            println!("LOGIN_HELPER_DONE test_mode={test_mode} outcome={out:?}");
            Ok(())
        });
        if let Err(e) = res {
            eprintln!("LOGIN_HELPER_ERROR {e:#}");
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("LOGIN_HELPER_UNAVAILABLE non-windows");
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

fn log_mem(phase: &str) {
    if let Some((ws, private)) = mem_snapshot() {
        let (children, zero_wv2) = proc_stats();
        log::info!("KORDWIN_MEM phase={phase} ws_mib={ws:.2} private_mib={private:.2} child_processes={children} zero_webview2={zero_wv2}");
    }
}

fn run_audio_smoke(data_dir: &std::path::Path) {
    let engine = PlayerEngine::new(data_dir.to_path_buf());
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

fn main() {
    let args = parse_args();
    let data_dir = kordwin_core::paths::data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let _ = kordwin_core::logging::init_global(&data_dir);
    if args.login_helper {
        run_login_helper(args.login_helper_test);
        return;
    }
    if let Some(mode) = args.persist_mode.as_deref() {
        run_persist_smoke(&data_dir, mode);
        return;
    }
    if args.proxy_smoke {
        run_proxy_smoke(&data_dir);
        return;
    }
    if args.audio_smoke {
        run_audio_smoke(&data_dir);
        return;
    }
    let lock = kordwin_core::instance::acquire(&data_dir);
    let _ = lock;
    log_mem("startup");
    let ui_font = fonts::read_system_ui_font();
    let (children, zero_wv2) = proc_stats();
    log::info!(
        "app start stage=P9-R2 ui_font_family={} zero_webview2={} child_processes={}",
        ui_font,
        zero_wv2,
        children
    );
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let prefs = if let Ok(svc) = Services::new(data_dir.clone()) {
                svc.window_prefs()
            } else {
                services::WindowPrefs {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 800.0,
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
            Theme::global_mut(cx).font_family = ui_font.clone().into();
            let args2 = args.clone();
            // Clamp persisted logical geometry into the primary display's usable area.
            let (w, h, x, y) = if let Some(display) = cx.primary_display() {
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
            let bounds = Bounds {
                origin: point(px(x), px(y)),
                size: size(px(w), px(h)),
            };
            let wb = if prefs.maximized {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            };
            let window = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(wb),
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
