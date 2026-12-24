//! Kordwin P9-R1 — single-process GPUI Kit desktop app.
//! Real InnerTube home/search/library/details, native audio queue, settings/login/proxy/diagnostics.
//! No JVM/sidecar/WebView2 during normal browsing/playback.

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
mod js_solver;
mod player;
mod relay;
mod services;
mod stream;

use engine::{PlaybackSnapshot, PlayerEngine, QueueItem};
use gpui_kit::base::{
    spring, Easing, MotionReveal, Presence, PresencePhase, Selectable as _, Spring, Transition,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    spinner::Spinner,
    v_flex, ActiveTheme, Sizable as _, Theme, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder as _;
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
            "--login-helper" => a.login_helper = true,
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
        accent: c.accent,
        hover: c.list_hover,
        input: c.input,
        danger: c.danger,
    }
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
    proxy_url_input: Entity<InputState>,
    rules: Vec<kordwin_proxy::Rule>,
    new_rule_pattern: Entity<InputState>,
    new_rule_action: bool,
    proxy_msg: Option<String>,
    diag_path: Option<String>,
    diag_msg: Option<String>,
    login_msg: Option<String>,
    ui_font: String,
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
        let doc = svc.proxy_doc.lock().unwrap().clone();
        let proxy_mode = doc.proxy.mode;
        let proxy_url = doc.proxy.url.clone().unwrap_or_default();
        let rules = doc.proxy.rules.clone();
        let rules_for_sub = rules.clone();
        let _ = rules_for_sub;
        let mut this = Self {
            svc,
            engine,
            page: if !args.query.trim().is_empty() {
                1
            } else {
                args.page.min(3)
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
            proxy_url_input: cx.new(|cx| {
                let mut st = InputState::new(window, cx)
                    .placeholder("例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080");
                st.set_value(proxy_url.clone(), window, cx);
                st
            }),
            rules,
            new_rule_pattern,
            new_rule_action: true,
            proxy_msg: None,
            diag_path: None,
            diag_msg: None,
            login_msg: None,
            ui_font,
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
                        this.page = 1;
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

        if !args.query.trim().is_empty() {
            this.start_search(cx);
        }
        if args.smoke {
            this.start_smoke(window, cx);
        } else {
            this.start_home(window, cx);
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
                        let items: Vec<TrackItem> =
                            page.sections.iter().flat_map(|s| s.items.clone()).collect();
                        app.preload_items(window, cx, &items, false);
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
                        let items: Vec<TrackItem> = lib
                            .playlists
                            .iter()
                            .chain(lib.liked_songs.iter())
                            .cloned()
                            .collect();
                        app.preload_items(window, cx, &items, false);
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
        for it in items {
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
                        app.covers.insert(key, p);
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
                app.page = 1;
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

    fn render_sidebar(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav_y = spring(
            "nav-indicator",
            self.page as f32 * 44.0,
            Spring::new(Duration::from_millis(280))
                .with_damping(0.85)
                .with_epsilon(0.15),
            window,
            cx,
        );
        let nav = [("首页", 0usize), ("探索", 1usize), ("曲库", 2), ("设置", 3)];
        v_flex()
            .w(px(212.))
            .h_full()
            .bg(p.sidebar)
            .p(px(18.))
            .gap(px(8.))
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(27.))
                    .font_weight(FontWeight::BOLD)
                    .child("Kordwin"),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(11.))
                    .child("原生音乐 · GPUI Kit"),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(nav.into_iter().map(|(label, page)| {
                        Button::new(("nav", page))
                            .w_full()
                            .h(px(36.))
                            .pl(px(14.))
                            .justify_start()
                            .when(self.page == page, |b| b.selected(true))
                            .label(label)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.detail = None;
                                this.page = page;
                                if page == 2 && this.library.is_none() && !this.library_loading {
                                    this.start_library(_window, cx);
                                }
                                cx.notify();
                            }))
                    }))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(nav_y))
                            .w(px(3.5))
                            .h(px(36.))
                            .rounded(px(2.))
                            .bg(p.accent),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(11.))
                    .child("MIT · GPUI Kit 1.1 / Apache-2.0"),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(11.))
                    .child(format!("字体：{}", self.ui_font)),
            )
    }

    fn render_topbar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if self.detail.is_some() {
            "详情"
        } else {
            services::page_title(match self.page {
                0 => "home",
                1 => "search",
                2 => "library",
                _ => "settings",
            })
        };
        h_flex()
            .h(px(62.))
            .w_full()
            .px(px(22.))
            .gap(px(12.))
            .items_center()
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(21.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(div().flex_1())
            .child(Input::new(&self.search_input).w(px(300.)))
            .child(
                Button::new("help")
                    .ghost()
                    .label("帮助")
                    .on_click(cx.listener(|_, _, _, _| {
                        eprintln!("KORDWIN_HELP 打开设置可配置账号、网络代理与诊断导出");
                    })),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(if self.svc.is_logged_in() {
                        "在线 · 已登录"
                    } else {
                        "在线 · 匿名"
                    }),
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
                .child("封面")
                .into_any_element()
        }
    }

    fn render_card(
        &self,
        p: &Palette,
        item: &TrackItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = item.title.clone();
        let sub = item.subtitle_text();
        let vid = item.video_id.clone();
        let bid = item.browse_id.clone();
        let item_for_click = item.clone();
        v_flex()
            .w(px(172.))
            .gap(px(6.))
            .p(px(10.))
            .rounded(px(12.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .id((
                "card",
                item.title
                    .as_bytes()
                    .iter()
                    .fold(0u64, |a, &b| a.wrapping_mul(31).wrapping_add(b as u64)),
            ))
            .hover(|s| s.bg(p.hover))
            .child(self.cover_el(p, item, false, 152., 86.))
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(div().text_color(p.muted).text_size(px(11.)).child(sub))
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
                    let kind = match item_for_click.page_type.as_deref() {
                        Some("album") => "album",
                        Some("artist") => "artist",
                        _ => "playlist",
                    };
                    this.open_detail(window, cx, kind, b.clone(), item_for_click.title.clone());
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
        let sub = item.subtitle_text();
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
            .h(px(52.))
            .px(px(8.))
            .gap(px(12.))
            .items_center()
            .rounded(px(8.))
            .when(playing, |r| r.bg(p.hover))
            .hover(|s| s.bg(p.hover))
            .child(self.cover_el(p, item, true, 38., 38.))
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

    fn render_home(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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
                            .children(items.iter().take(12).map(|it| self.render_card(p, it, cx))),
                    ),
            );
        }
        body.into_any_element()
    }

    fn render_search(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let filters = [
            ("全部", SearchFilter::All),
            ("歌曲", SearchFilter::Songs),
            ("专辑", SearchFilter::Albums),
            ("艺人", SearchFilter::Artists),
            ("歌单", SearchFilter::Playlists),
        ];
        let mut root = v_flex().gap(px(12.)).p(px(20.)).w_full();
        root = root.child(
            h_flex()
                .gap(px(8.))
                .children(filters.into_iter().map(|(label, f)| {
                    let active = self.search_filter == f;
                    Button::new("filter-chip")
                        .small()
                        .when(active, |b| b.primary())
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
                    .children(items.iter().take(10).map(|it| self.render_card(p, it, cx))),
            );
        }
        root.into_any_element()
    }

    fn render_library(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if !self.svc.is_logged_in() {
            return v_flex()
                .gap(px(12.))
                .p(px(20.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(17.))
                        .font_weight(FontWeight::BOLD)
                        .child("登录后查看你的音乐库"),
                )
                .child(div().text_color(p.muted).child(
                    "登录可同步你的歌单和赞过的音乐。我们不会保存你的密码，也不会读取或上传你的其他数据。",
                ))
                .child(
                    Button::new("library-login")
                        .primary()
                        .label("去登录")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.page = 3;
                            cx.notify();
                        })),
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
                    .children(
                        lib.playlists
                            .iter()
                            .take(12)
                            .map(|it| self.render_card(p, it, cx)),
                    ),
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
        let mut root = v_flex().gap(px(16.)).p(px(20.)).w_full();
        // Appearance
        root = root.child(
            v_flex()
                .gap(px(8.))
                .p(px(14.))
                .rounded(px(12.))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .child("外观"),
                )
                .child(
                    h_flex().gap(px(8.)).children(
                        [
                            ("跟随系统", ThemePref::System),
                            ("浅色", ThemePref::Light),
                            ("深色", ThemePref::Dark),
                        ]
                        .into_iter()
                        .map(|(label, pref)| {
                            Button::new("theme-chip")
                                .small()
                                .when(self.theme_pref == pref, |b| b.primary())
                                .label(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.theme_pref = pref;
                                    this.svc.set_theme_pref(pref);
                                    this.dark = match pref {
                                        ThemePref::Dark => true,
                                        ThemePref::Light => false,
                                        ThemePref::System => {
                                            !matches!(window.appearance(), WindowAppearance::Light)
                                        }
                                    };
                                    Theme::change(
                                        if this.dark {
                                            ThemeMode::Dark
                                        } else {
                                            ThemeMode::Light
                                        },
                                        Some(window),
                                        cx,
                                    );
                                    cx.notify();
                                }))
                        }),
                    ),
                ),
        );
        // Account
        let mut acct = v_flex()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("账号与登录"),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .child(format!("当前状态：{}", self.svc.session_summary())),
            );
        let mut acct_row = h_flex().gap(px(8.)).child(
            Button::new("login")
                .primary()
                .label(if self.svc.is_logged_in() {
                    "重新登录"
                } else {
                    "登录"
                })
                .on_click(cx.listener(|this, _, _window, cx| {
                    #[cfg(windows)]
                    {
                        match this.svc.start_login_helper() {
                            Ok(_) => {
                                this.login_msg =
                                    Some("已打开登录窗口，完成登录后关闭窗口即可。".into());
                                log::info!("login helper requested");
                            }
                            Err(e) => this.login_msg = Some(format!("无法打开登录窗口：{e}")),
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        this.login_msg =
                            Some("当前系统暂不支持应用内登录窗口，请在 Windows 版本使用。".into());
                    }
                    cx.notify();
                })),
        );
        if self.svc.is_logged_in() {
            acct_row = acct_row.child(Button::new("logout").label("退出登录").on_click(
                cx.listener(|this, _, _window, cx| {
                    let _ = this.svc.logout();
                    this.login_msg = Some("已退出登录".into());
                    cx.notify();
                }),
            ));
        }
        acct = acct.child(acct_row);
        if let Some(m) = self.login_msg.clone() {
            acct = acct.child(div().text_color(p.muted).text_size(px(12.)).child(m));
        }
        root = root.child(acct);
        // Network/proxy
        let modes = [
            ("直连", kordwin_proxy::ProxyMode::Direct),
            ("跟随系统", kordwin_proxy::ProxyMode::System),
            ("手动代理", kordwin_proxy::ProxyMode::Manual),
        ];
        let mut net = v_flex()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("网络与代理"),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .children(modes.into_iter().map(|(label, mode)| {
                        Button::new("proxy-mode-chip")
                            .small()
                            .when(self.proxy_mode == mode, |b| b.primary())
                            .label(label)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.proxy_mode = mode;
                                this.proxy_msg = None;
                                cx.notify();
                            }))
                    })),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child("手动代理地址（支持 http/socks5，密码请保存在系统凭据，不在此处回显）"),
            )
            .child(Input::new(&self.proxy_url_input).w_full());
        for (ix, rule) in self.rules.iter().enumerate() {
            let pattern = rule.pattern.clone();
            net = net.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().text_color(p.fg).text_size(px(12.)).child(format!(
                        "{} → {}",
                        pattern,
                        if rule.action == kordwin_proxy::RuleAction::Direct {
                            "直连"
                        } else {
                            "代理"
                        }
                    )))
                    .child(
                        Button::new(("rule-del", ix))
                            .ghost()
                            .small()
                            .label("删除")
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.rules.remove(ix);
                                cx.notify();
                            })),
                    ),
            );
        }
        net =
            net.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(Input::new(&self.new_rule_pattern).w(px(260.)))
                    .child(
                        Button::new("rule-action")
                            .small()
                            .label(if self.new_rule_action {
                                "走代理"
                            } else {
                                "直连"
                            })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.new_rule_action = !this.new_rule_action;
                                cx.notify();
                            })),
                    )
                    .child(Button::new("rule-add").small().label("添加规则").on_click(
                        cx.listener(|this, _, window, cx| {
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
                        }),
                    )),
            );
        let prev_cfg = self.svc.proxy_doc.lock().unwrap().proxy.clone();
        let mode = self.proxy_mode;
        let url = self.proxy_url_input.read(cx).value().to_string();
        let rules = self.rules.clone();
        net = net.child(
            h_flex()
                .gap(px(8.))
                .child(
                    Button::new("proxy-save")
                        .primary()
                        .label("保存并应用")
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            let cfg = services::apply_proxy_form(
                                &prev_cfg,
                                mode,
                                url.clone(),
                                rules.clone(),
                            );
                            match this.svc.save_proxy(cfg) {
                                Ok(_) => {
                                    this.proxy_msg = Some("代理设置已保存并应用".into());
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
                        .label("测试连接")
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.proxy_msg = Some(this.svc.test_connection());
                            cx.notify();
                        })),
                )
                .when_some(self.proxy_msg.clone(), |r, m| {
                    r.child(div().text_color(p.muted).text_size(px(12.)).child(m))
                }),
        );
        root = root.child(net);
        // Diagnostics
        let diag_export_btn = Button::new("diag-export")
            .primary()
            .label("导出诊断包")
            .on_click(cx.listener(|this, _, _window, cx| {
                match this.svc.export_diagnostics() {
                    Ok(p) => {
                        this.diag_path = Some(p.to_string_lossy().to_string());
                        this.diag_msg = Some("诊断包已导出".into());
                    }
                    Err(e) => {
                        this.diag_msg = Some(format!("导出失败：{e}"));
                    }
                }
                cx.notify();
            }));
        let mut diag = v_flex()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("诊断与导出"),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child("导出仅包含脱敏日志与版本信息，不包含账号凭据、数据库或代理密码。"),
            )
            .child(h_flex().gap(px(8.)).child(diag_export_btn));
        if let Some(path) = &self.diag_path {
            diag = diag
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(12.))
                        .child(format!("完整路径：{path}")),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(Button::new("diag-copy").small().label("复制路径").on_click(
                            cx.listener(|this, _, window, cx| {
                                if let Some(p) = &this.diag_path {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p.clone()));
                                    this.diag_msg = Some("路径已复制".into());
                                    cx.notify();
                                }
                            }),
                        ))
                        .child(
                            Button::new("diag-open")
                                .small()
                                .label("打开文件夹")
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
        // About
        root = root.child(v_flex().gap(px(4.)).p(px(14.)).rounded(px(12.)).bg(p.card).border_1().border_color(p.border)
            .child(div().text_color(p.fg).text_size(px(15.)).font_weight(FontWeight::BOLD).child("关于 Kordwin"))
            .child(div().text_color(p.muted).text_size(px(12.)).child(format!("版本 {} · 阶段 {}", env!("CARGO_PKG_VERSION"), env!("APP_STAGE"))))
            .child(div().text_color(p.muted).text_size(px(12.)).child(format!("数据目录：{}", self.svc.data_dir.display())))
            .child(div().text_color(p.muted).text_size(px(12.)).child(format!("日志目录：{}", self.svc.data_dir.join("logs").display())))
            .child(div().text_color(p.muted).text_size(px(12.)).child("许可证：本应用 MIT · GPUI / GPUI Kit Apache-2.0 · rquickjs MIT · yt-dlp-ejs Unlicense/MIT/ISC · Symphonia MPL-2.0/Apache/MIT"))
            .child(div().text_color(p.muted).text_size(px(12.)).child("零遥测 · 单进程 · 无 JVM/Skia/常驻 WebView2")));
        let mut wrap = v_flex().w_full();
        wrap = wrap.child(
            v_flex()
                .gap(px(12.))
                .id("settings-scroll")
                .overflow_y_scroll()
                .child(root),
        );
        let _ = window;
        wrap.into_any_element()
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
                .w(px(54.))
                .h(px(54.))
                .rounded(px(8.))
                .bg(p.hover)
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new())
                .into_any_element()
        } else {
            self.cover_box(p, cur_cover, 54., 54., "♪")
        };
        h_flex()
            .h(px(96.))
            .w_full()
            .px(px(18.))
            .gap(px(14.))
            .items_center()
            .bg(p.card)
            .border_t_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .id("player-info")
                    .gap(px(12.))
                    .items_center()
                    .cursor_pointer()
                    .child(cur_cover_el)
                    .child(
                        v_flex()
                            .w(px(200.))
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(title),
                            )
                            .child(div().text_color(p.muted).text_size(px(11.)).child(artist))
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
                Button::new("prev")
                    .small()
                    .label("上一首")
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.engine.prev();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("play-pause")
                    .primary()
                    .label(if playing { "暂停" } else { "播放" })
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.engine.toggle_pause();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("next")
                    .small()
                    .label("下一首")
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.engine.next();
                        cx.notify();
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .gap(px(4.))
                    .child(Slider::new(&self.progress_slider))
                    .child(div().text_color(p.muted).text_size(px(10.)).child(time)),
            )
            .child(
                Button::new("mute")
                    .ghost()
                    .small()
                    .label(if snap.muted { "取消静音" } else { "静音" })
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.engine.set_muted(!this.snapshot.muted);
                        cx.notify();
                    })),
            )
            .child(Slider::new(&self.volume_slider).w(px(100.)))
            .child(
                Button::new("queue")
                    .ghost()
                    .small()
                    .label("队列")
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.panel_open = !this.panel_open;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("panel-toggle")
                    .small()
                    .label(if self.panel_open { "收起" } else { "展开" })
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.panel_open = !this.panel_open;
                        cx.notify();
                    })),
            )
    }

    fn render_now_playing(
        &self,
        p: &Palette,
        _progress: f32,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let snap = &self.snapshot;
        let cur = snap.current.clone();
        let title = cur
            .as_ref()
            .map(|q| q.title.clone())
            .unwrap_or_else(|| "还没有正在播放的歌曲".into());
        let artist = cur.as_ref().map(|q| q.artist.clone()).unwrap_or_default();
        let queue = snap.queue.clone();
        let pos = snap.position_secs;
        let dur = snap.duration_secs.max(1.0);
        v_flex()
            .w_full()
            .h(px(260.))
            .p(px(18.))
            .gap(px(10.))
            .bg(p.card)
            .border_t_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .gap(px(14.))
                    .items_center()
                    .child(
                        self.cover_box(
                            p,
                            cur.as_ref()
                                .and_then(|q| q.thumbnail_url.as_deref())
                                .and_then(|u| self.cover_path_for_url(u)),
                            72.,
                            72.,
                            "正在播放",
                        ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(title),
                            )
                            .child(div().text_color(p.muted).text_size(px(12.)).child(artist))
                            .child(
                                Progress::new("now-progress")
                                    .value((pos / dur * 100.0).clamp(0.0, 100.0) as f32)
                                    .w_full(),
                            ),
                    ),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(format!("队列 {} 首", queue.len())),
            )
            .child(
                v_flex()
                    .flex_1()
                    .gap(px(4.))
                    .id("queue-scroll")
                    .overflow_y_scroll()
                    .children(queue.iter().take(12).enumerate().map(|(ix, q)| {
                        let active = cur
                            .as_ref()
                            .map(|c| c.video_id == q.video_id)
                            .unwrap_or(false);
                        h_flex()
                            .gap(px(8.))
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .when(active, |r| r.bg(p.hover))
                            .child(
                                div()
                                    .text_color(if active { p.accent } else { p.fg })
                                    .text_size(px(12.))
                                    .child(format!("{}. {} — {}", ix + 1, q.title, q.artist)),
                            )
                    })),
            )
            .into_any_element()
    }
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let presence = Presence::new("now-playing-panel", self.panel_open)
            .transition(Transition::new(Duration::from_millis(280)).easing(Easing::EaseOut));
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
                0 => self.render_home(&p, cx),
                1 => self.render_search(&p, cx),
                2 => self.render_library(&p, cx),
                _ => self.render_settings(&p, window, cx),
            }
        };
        v_flex()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .flex()
            .flex_row()
            .child(self.render_sidebar(&p, window, cx))
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(self.render_topbar(&p, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h(px(0.))
                            .id("main-scroll")
                            .overflow_y_scroll()
                            .child(content),
                    )
                    .when_some(panel, |r, pnl| r.child(pnl))
                    .child(self.render_player(&p, window, cx)),
            )
    }
}

fn run_login_helper() {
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
                start_url: kordwin_ytm_auth::login_window::REAL_LOGIN_URL.into(),
                profile_dir: kordwin_ytm_auth::login_window::webview_profile_dir(&data_dir),
                proxy_addr: Some(rel.addr()),
                auto_close_secs: 300,
                show_window: true,
            };
            let out = kordwin_ytm_auth::login_window::run_login_window(store, opts)?;
            log::info!("login helper outcome={out:?}");
            println!("LOGIN_HELPER_DONE outcome={out:?}");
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

fn main() {
    let args = parse_args();
    if args.login_helper {
        run_login_helper();
        return;
    }
    let data_dir = kordwin_core::paths::data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let _ = kordwin_core::logging::init_global(&data_dir);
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
        "app start stage=P9-R1 ui_font_family={} zero_webview2={} child_processes={}",
        ui_font,
        zero_wv2,
        children
    );
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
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
            let (mut w, mut h, mut x, mut y) = (prefs.width, prefs.height, prefs.x, prefs.y);
            if let Some(display) = cx.primary_display() {
                let b = display.visible_bounds();
                let dx: f32 = b.origin.x.into();
                let dy: f32 = b.origin.y.into();
                let dw: f32 = b.size.width.into();
                let dh: f32 = b.size.height.into();
                if dw > 0.0 && dh > 0.0 {
                    w = w.clamp(960.0_f32.min(dw), dw.max(960.0));
                    h = h.clamp(640.0_f32.min(dh), dh.max(640.0));
                    x = x.clamp(dx, (dx + dw - w).max(dx));
                    y = y.clamp(dy, (dy + dh - h).max(dy));
                }
            }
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
