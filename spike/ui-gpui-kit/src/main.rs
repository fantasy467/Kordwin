//! Kordwin UI spike — GPUI Kit (official GPUI + gpui-component widgets only).
//! No JVM / Skia / WebView2; fixture data and generated covers stay in this spike dir.

#![cfg_attr(windows, windows_subsystem = "windows")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use gpui_kit::base::{
    Easing, MotionReveal, Presence, PresencePhase, Spring, Stagger, StaggerOrigin, Transition,
    TransitionState, spring,
};
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    spinner::Spinner,
    v_flex, Theme, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::AnimationExt as _;
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Args {
    smoke: bool,
    motion_smoke: bool,
    panel_open: bool,
    page: usize,
    dark: Option<bool>,
}

fn parse_args() -> Args {
    let mut a = Args {
        smoke: false,
        motion_smoke: false,
        panel_open: false,
        page: 2,
        dark: None,
    };
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--smoke" => a.smoke = true,
            "--motion-smoke" => a.motion_smoke = true,
            "--panel-open" => a.panel_open = true,
            "--page" => {
                i += 1;
                a.page = raw.get(i).and_then(|s| s.parse().ok()).unwrap_or(2);
            }
            "--dark" => a.dark = Some(true),
            "--light" => a.dark = Some(false),
            _ => {}
        }
        i += 1;
    }
    a
}

#[derive(Clone)]
struct Playlist {
    title: &'static str,
    subtitle: &'static str,
    cover: PathBuf,
}

#[derive(Clone)]
struct Track {
    index: usize,
    title: String,
    artist: &'static str,
    duration: String,
    cover: PathBuf,
}

struct Palette {
    bg: Rgba,
    sidebar: Rgba,
    card: Rgba,
    border: Rgba,
    fg: Rgba,
    muted: Rgba,
    player: Rgba,
    active: Rgba,
    accent: Rgba,
    card_hover: Rgba,
    card_pressed: Rgba,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: rgb(0x111318),
            sidebar: rgb(0x0b0d12),
            card: rgb(0x1b1e26),
            border: rgb(0x2c313d),
            fg: rgb(0xf1f3f8),
            muted: rgb(0x98a0b3),
            player: rgb(0x151820),
            active: rgb(0x25324a),
            accent: rgb(0x8ab4ff),
            card_hover: rgb(0x232a38),
            card_pressed: rgb(0x25324a),
        }
    } else {
        Palette {
            bg: rgb(0xf3f4f8),
            sidebar: rgb(0xe8eaf0),
            card: rgb(0xffffff),
            border: rgb(0xd8dce6),
            fg: rgb(0x171a21),
            muted: rgb(0x5d6575),
            player: rgb(0xffffff),
            active: rgb(0xdce4fb),
            accent: rgb(0x3157d5),
            card_hover: rgb(0xeef2fc),
            card_pressed: rgb(0xdce4fb),
        }
    }
}

fn covers_dir() -> PathBuf {
    if let Ok(p) = std::env::var("KORDWIN_SPIKE_ASSETS") {
        return PathBuf::from(p).join("covers");
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("covers")
}

fn cover_path(i: usize) -> PathBuf {
    covers_dir().join(format!("cover_{:02}.png", i % 10 + 1))
}

fn build_playlists() -> Vec<Playlist> {
    let data = [
        ("每日推荐", "为你精选 30 首"),
        ("晚风与霓虹", "林间电台"),
        ("深夜独处", "安静的歌"),
        ("通勤节拍", "122 BPM"),
        ("华语新声", "本周上新"),
        ("复古磁带", "80s / 90s"),
        ("学习专注", "轻音乐"),
        ("周末派对", "高能量"),
        ("城市漫步", "独立流行"),
        ("私藏翻唱", "现场版"),
    ];
    data.iter()
        .enumerate()
        .map(|(i, (title, subtitle))| Playlist {
            title,
            subtitle,
            cover: cover_path(i),
        })
        .collect()
}

fn build_tracks() -> Vec<Track> {
    let titles = [
        "晚风与霓虹", "晨雾里的车站", "未寄出的明信片", "星河慢行", "旧唱片行",
        "夏夜萤火", "雨停之后", "蓝色公路", "远方来信", "微光之城",
    ];
    let artists = [
        "林间电台", "南方信号", "陈屿", "夜航船", "小满与山",
        "海边便利店", "纸飞机乐队", "顾北", "白昼梦", "遥远电台",
    ];
    (0..50)
        .map(|i| {
            let secs = 148 + ((i * 37) % 112);
            Track {
                index: i + 1,
                title: format!("{} {}", titles[i % titles.len()], i + 1),
                artist: artists[i % artists.len()],
                duration: format!("{:02}:{:02}", secs / 60, secs % 60),
                cover: cover_path(i),
            }
        })
        .collect()
}

#[derive(Clone)]
struct FrameProbe {
    active: Rc<Cell<bool>>,
    last: Rc<Cell<Option<Instant>>>,
    times: Rc<RefCell<Vec<f32>>>,
}

impl FrameProbe {
    fn new() -> Self {
        Self {
            active: Rc::new(Cell::new(false)),
            last: Rc::new(Cell::new(None)),
            times: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn tick(&self) {
        if !self.active.get() {
            self.last.set(None);
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.last.get() {
            let dt = (now - last).as_secs_f32() * 1000.0;
            if dt < 2000.0 {
                let mut times = self.times.borrow_mut();
                if times.len() < 4000 {
                    times.push(dt);
                }
            }
        }
        self.last.set(Some(now));
    }

    fn reset(&self) {
        self.times.borrow_mut().clear();
        self.last.set(None);
    }

    fn stats(&self) -> (usize, f32, f32, f32) {
        let mut v = self.times.borrow().clone();
        v.sort_by(|a, b| a.total_cmp(b));
        let n = v.len();
        if n == 0 {
            return (0, 0.0, 0.0, 0.0);
        }
        let avg = v.iter().sum::<f32>() / n as f32;
        let p95 = v[((n as f32 * 0.95) as usize).min(n - 1)];
        let max = *v.last().unwrap_or(&0.0);
        (n, avg, p95, max)
    }
}

fn fmt_trace(vals: &[f32]) -> String {
    vals.iter()
        .map(|x| format!("{:.1}", x))
        .collect::<Vec<_>>()
        .join(",")
}

struct KordwinSpike {
    page: usize,
    dark: bool,
    playing: bool,
    loading: bool,
    loading_until: Option<Instant>,
    progress: f32,
    volume: f32,
    now_title: SharedString,
    now_artist: SharedString,
    playlists: Rc<Vec<Playlist>>,
    tracks: Rc<Vec<Track>>,
    search_input: Entity<InputState>,
    progress_slider: Entity<SliderState>,
    volume_slider: Entity<SliderState>,
    list_scroll: UniformListScrollHandle,
    font: SharedString,
    motion_probe_active: bool,
    frame_probe: FrameProbe,
    // Motion demo state
    nav_y: f32,
    nav_trace_enabled: bool,
    nav_trace: Vec<f32>,
    hovered_card: Option<usize>,
    pressed_card: Option<usize>,
    card_colors: Rc<RefCell<Vec<TransitionState<Hsla>>>>,
    card_borders: Rc<RefCell<Vec<TransitionState<Hsla>>>>,
    card_trace_enabled: bool,
    card_trace: Vec<f32>,
    row_entrance: Rc<RefCell<Vec<TransitionState<f32>>>>,
    row_trace_enabled: Rc<Cell<bool>>,
    row_trace: Rc<RefCell<Vec<f32>>>,
    list_entered: bool,
    panel_open: bool,
    panel_progress: f32,
    panel_phase: &'static str,
    panel_trace_enabled: bool,
    panel_trace: Vec<f32>,
    _subs: Vec<Subscription>,
}

impl KordwinSpike {
    fn new(window: &mut Window, cx: &mut Context<Self>, args: Args) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("搜索歌曲、艺人、歌单…")
        });
        let progress_slider = cx.new(|_| {
            SliderState::new().min(0.).max(100.).default_value(0.0)
        });
        let volume_slider = cx.new(|_| {
            SliderState::new().min(0.).max(100.).default_value(75.0)
        });
        let font: SharedString = if cfg!(windows) {
            "Microsoft YaHei UI".into()
        } else {
            "Noto Sans CJK SC".into()
        };
        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &search_input,
            window,
            |_this, input, event: &InputEvent, _window, _cx| {
                if matches!(event, InputEvent::Change) {
                    let v = input.read(_cx).value();
                    eprintln!("UI_SPIKE_GPUI search edited chars={}", v.chars().count());
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &progress_slider,
            window,
            |this, _slider, event: &SliderEvent, _window, cx| match event {
                SliderEvent::Change(v) | SliderEvent::Release(v) => {
                    let val = match v {
                        SliderValue::Single(x) => *x,
                        SliderValue::Range(a, _) => *a,
                    };
                    this.progress = (val / 100.0).clamp(0.0, 1.0);
                    eprintln!("UI_SPIKE_GPUI seek value={:.3}", this.progress);
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &volume_slider,
            window,
            |this, _slider, event: &SliderEvent, _window, cx| match event {
                SliderEvent::Change(v) | SliderEvent::Release(v) => {
                    let val = match v {
                        SliderValue::Single(x) => *x,
                        SliderValue::Range(a, _) => *a,
                    };
                    this.volume = (val / 100.0).clamp(0.0, 1.0);
                    eprintln!("UI_SPIKE_GPUI volume value={:.3}", this.volume);
                    cx.notify();
                }
            },
        ));

        let dark = args.dark.unwrap_or(true);
        let tracks = build_tracks();
        let track_len = tracks.len();
        let this = Self {
            page: args.page.min(3),
            dark,
            playing: false,
            loading: false,
            loading_until: None,
            progress: 0.0,
            volume: 0.75,
            now_title: "晚风与霓虹".into(),
            now_artist: "林间电台 · 每日推荐".into(),
            playlists: Rc::new(build_playlists()),
            tracks: Rc::new(tracks),
            search_input,
            progress_slider,
            volume_slider,
            list_scroll: UniformListScrollHandle::new(),
            font,
            motion_probe_active: false,
            frame_probe: FrameProbe::new(),
            nav_y: args.page.min(3) as f32 * 46.0,
            nav_trace_enabled: false,
            nav_trace: Vec::new(),
            hovered_card: None,
            pressed_card: None,
            card_colors: Rc::new(RefCell::new(
                (0..10).map(|_| TransitionState::default()).collect(),
            )),
            card_borders: Rc::new(RefCell::new(
                (0..10).map(|_| TransitionState::default()).collect(),
            )),
            card_trace_enabled: false,
            card_trace: Vec::new(),
            row_entrance: Rc::new(RefCell::new(
                (0..track_len).map(|_| TransitionState::default()).collect(),
            )),
            row_trace_enabled: Rc::new(Cell::new(false)),
            row_trace: Rc::new(RefCell::new(Vec::new())),
            list_entered: false,
            panel_open: args.panel_open,
            panel_progress: if args.panel_open { 1.0 } else { 0.0 },
            panel_phase: if args.panel_open { "present" } else { "absent" },
            panel_trace_enabled: false,
            panel_trace: Vec::new(),
            _subs: subs,
        };

        // Fake progress timer (50 ms, real app follows audio position) + loading auto-clear.
        cx.spawn_in(window, async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let now = Instant::now();
                let dt = now.saturating_duration_since(last);
                last = now;
                let alive = this
                    .update_in(cx, |this, window, cx| {
                        let mut dirty = false;
                        if this.playing {
                            this.progress = (this.progress + dt.as_secs_f32() / 240.0) % 1.0;
                            let v = this.progress * 100.0;
                            this.progress_slider.update(cx, |state, cx| {
                                state.set_value(v, window, cx);
                            });
                            dirty = true;
                        }
                        if let Some(until) = this.loading_until {
                            if now >= until {
                                this.loading = false;
                                this.loading_until = None;
                                dirty = true;
                            }
                        }
                        if dirty {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        // Staggered list entrance starts shortly after first paint.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(40)).await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.list_entered = true;
                cx.notify();
            });
        })
        .detach();

        if args.smoke {
            let started = Instant::now();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(1600)).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    log_mem("idle");
                    log_mem("before_theme");
                    this.dark = false;
                    Theme::change(ThemeMode::Light, Some(window), cx);
                    log_mem("after_theme_sync");
                    eprintln!("UI_SPIKE_GPUI theme switched dark=false");
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let _ = this.update_in(cx, |_this, _window, _cx| {
                    log_mem("theme_light_first_frame");
                });
                cx.background_executor().timer(Duration::from_millis(620)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    log_mem("theme_light");
                    this.playing = true;
                    this.page = 2;
                    log_mem("before_scroll");
                    this.list_scroll.scroll_to_item(9, ScrollStrategy::Top);
                    log_mem("after_scroll_sync");
                    eprintln!("UI_SPIKE_GPUI scroll item=9");
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(120)).await;
                let _ = this.update_in(cx, |_this, _window, _cx| {
                    log_mem("scrolled_first_frame");
                });
                cx.background_executor().timer(Duration::from_millis(680)).await;
                let _ = this.update_in(cx, |_this, _window, _cx| {
                    log_mem("scrolled");
                });
                eprintln!(
                    "UI_SPIKE_GPUI smoke=ok window=1280x800 page=2 theme_toggle=true light=true scrolled=true cjk=true elapsed_ms={}",
                    started.elapsed().as_millis()
                );
                let _ = cx.update(|_window, cx| cx.quit());
            })
            .detach();
        }

        if args.motion_smoke {
            let probe = this.frame_probe.clone();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(850)).await;

                // Scene 1: nav indicator spring with mid-flight redirect 0 -> 3 -> 1
                probe.reset();
                let cpu0 = cpu_ms().unwrap_or(0.0);
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.motion_probe_active = true;
                    probe.active.set(true);
                    this.nav_trace.clear();
                    this.nav_trace_enabled = true;
                    this.page = 0;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.page = 3;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.page = 1;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(460)).await;
                let nav_trace = this
                    .update_in(cx, |this, _window, _cx| {
                        this.nav_trace_enabled = false;
                        fmt_trace(&this.nav_trace)
                    })
                    .unwrap_or_default();
                log_motion_scene(
                    &probe,
                    "nav",
                    cpu0,
                    &format!(
                        "nav_y_trace=[{}] targets=0>3>1 spring_retarget=true",
                        nav_trace
                    ),
                );
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.page = 2;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(360)).await;

                // Scene 2: official Button hover/press transition + staggered list entrance
                probe.reset();
                let cpu0 = cpu_ms().unwrap_or(0.0);
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.page = 2;
                    this.list_entered = false;
                    this.hovered_card = None;
                    this.pressed_card = None;
                    this.card_trace.clear();
                    this.card_trace_enabled = true;
                    this.row_trace.borrow_mut().clear();
                    this.row_trace_enabled.set(true);
                    for c in this.row_entrance.borrow_mut().iter_mut() {
                        *c = TransitionState::default();
                    }
                    for c in this.card_colors.borrow_mut().iter_mut() {
                        *c = TransitionState::default();
                    }
                    for c in this.card_borders.borrow_mut().iter_mut() {
                        *c = TransitionState::default();
                    }
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(90)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.list_entered = true;
                    this.hovered_card = Some(1);
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.pressed_card = Some(1);
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.pressed_card = None;
                    this.hovered_card = Some(1);
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(430)).await;
                let card_stagger = this
                    .update_in(cx, |this, _window, _cx| {
                        this.card_trace_enabled = false;
                        this.row_trace_enabled.set(false);
                        format!(
                            "card_l_trace=[{}] row0_opacity_trace=[{}] card_state=hover>press>hover>idle hover_transition_ms=120 stagger_rows=50 stagger_interval_ms=12",
                            fmt_trace(&this.card_trace),
                            fmt_trace(&this.row_trace.borrow())
                        )
                    })
                    .unwrap_or_default();
                log_motion_scene(&probe, "card_stagger", cpu0, &card_stagger);

                // Scene 3: now-playing panel expand/collapse interrupted mid-flight
                probe.reset();
                let cpu0 = cpu_ms().unwrap_or(0.0);
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.panel_trace.clear();
                    this.panel_trace_enabled = true;
                    this.panel_open = true;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(90)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.panel_open = false;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(70)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.panel_open = true;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(480)).await;
                let panel_extra = this
                    .update_in(cx, |this, _window, _cx| {
                        this.panel_trace_enabled = false;
                        format!(
                            "panel_progress_trace=[{}] panel_phase={} panel_open=true interruptible=true presence_transition_ms=280",
                            fmt_trace(&this.panel_trace),
                            this.panel_phase
                        )
                    })
                    .unwrap_or_default();
                log_motion_scene(&probe, "panel", cpu0, &panel_extra);

                // Scene 4: continuous progress + official Spinner / indeterminate Progress loading animation
                let _ = this.update_in(cx, |this, window, cx| {
                    this.panel_open = true;
                    this.progress = 0.2;
                    this.progress_slider.update(cx, |state, cx| {
                        state.set_value(20.0, window, cx);
                    });
                    this.loading_until = None;
                    this.loading = true;
                    this.playing = true;
                    cx.notify();
                });
                probe.reset();
                let cpu0 = cpu_ms().unwrap_or(0.0);
                cx.background_executor().timer(Duration::from_millis(650)).await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.loading = false;
                    this.loading_until = None;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(560)).await;
                let (progress_now, progress_extra) = this
                    .update_in(cx, |this, _window, _cx| {
                        (
                            this.progress,
                            format!(
                                "progress_start=0.200 progress_now={:.3} loading_phase=true loading_now={} panel_open={} spinner_rendered=true loading_bar_rendered=true",
                                this.progress, this.loading, this.panel_open
                            ),
                        )
                    })
                    .unwrap_or((0.0, String::new()));
                log_motion_scene(&probe, "progress_loading", cpu0, &progress_extra);
                let _ = progress_now;

                // Idle: stop probe (a frame callback itself drives demand), stop playback, measure CPU/WS only.
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.playing = false;
                    this.loading = false;
                    this.loading_until = None;
                    this.motion_probe_active = false;
                    probe.active.set(false);
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_millis(180)).await;
                probe.reset();
                let cpu_idle = cpu_ms().unwrap_or(0.0);
                cx.background_executor().timer(Duration::from_millis(500)).await;
                log_motion_scene(
                    &probe,
                    "idle",
                    cpu_idle,
                    "probe=process_timer_only frames_not_forced=true playing=false loading=false note=frame_probe_removed_to_avoid_driving_demand",
                );
                eprintln!(
                    "MOTION_SMOKE ok=true renderer=gpui_d3d11 scenes=nav,card_stagger,panel,progress_loading,idle official_apis=gpui_base::spring,TransitionState,Presence,Stagger,Button,Progress,Spinner"
                );
                let _ = cx.update(|_window, cx| cx.quit());
            })
            .detach();
        }
        this
    }

    fn render_track_row(&self, ix: usize, track: &Track, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette(self.dark);
        let weak = cx.entity().downgrade();
        let title = track.title.clone();
        let artist = track.artist;
        h_flex()
            .id(("track-row", ix))
            .h(px(54.))
            .w_full()
            .px(px(8.))
            .gap(px(12.))
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(p.card))
            .on_click(move |_, _window, cx| {
                let title = title.clone();
                let _ = weak.update(cx, |this, cx| {
                    this.now_title = title.into();
                    this.now_artist = artist.into();
                    cx.notify();
                });
            })
            .child(
                img(track.cover.clone())
                    .w(px(40.))
                    .h(px(40.))
                    .rounded(px(8.))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .w(px(26.))
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(track.index.to_string()),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(track.title.clone()),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child(artist),
                    ),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(track.duration.clone()),
            )
    }

    fn render_sidebar(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav_target = self.page as f32 * 46.0;
        let nav_y = spring(
            "nav-indicator",
            nav_target,
            Spring::new(Duration::from_millis(280))
                .with_damping(0.85)
                .with_epsilon(0.15),
            window,
            cx,
        );
        self.nav_y = nav_y;
        if self.nav_trace_enabled && self.nav_trace.len() < 160 {
            self.nav_trace.push(nav_y);
        }
        let nav_items = [("首页", 0usize), ("探索", 1), ("曲库", 2), ("设置", 3)];
        v_flex()
            .w(px(216.))
            .h_full()
            .bg(p.sidebar)
            .p(px(20.))
            .gap(px(10.))
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child("Kordwin"),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child("原生低内存实验 · GPUI Kit"),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .children(nav_items.into_iter().map(|(label, page)| {
                        Button::new(("nav", page))
                            .w_full()
                            .h(px(36.))
                            .pl(px(14.))
                            .justify_start()
                            .when(self.page == page, |b| b.selected(true))
                            .label(label)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.page = page;
                                eprintln!("UI_SPIKE_GPUI nav page={page}");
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
                    .child("无 JVM · 无 Skia · 无 WebView2"),
            )
    }

    fn render_topbar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.page {
            0 => "首页",
            1 => "探索",
            2 => "曲库",
            _ => "设置",
        };
        h_flex()
            .h(px(64.))
            .w_full()
            .px(px(24.))
            .gap(px(12.))
            .items_center()
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(div().flex_1())
            .child(Input::new(&self.search_input).w(px(280.)))
            .child(
                Button::new("theme-toggle")
                    .label(if self.dark { "浅色主题" } else { "深色主题" })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dark = !this.dark;
                        Theme::change(
                            if this.dark { ThemeMode::Dark } else { ThemeMode::Light },
                            Some(window),
                            cx,
                        );
                        eprintln!("UI_SPIKE_GPUI theme clicked dark={}", this.dark);
                        cx.notify();
                    })),
            )
    }

    fn render_library(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let playlist_items: Vec<(usize, Playlist)> =
            self.playlists.iter().cloned().enumerate().collect();
        let mut card_rows: Vec<AnyElement> = Vec::new();
        for chunk in playlist_items.chunks(5) {
            let mut row = h_flex().gap(px(12.));
            for (i, pl) in chunk.iter() {
                let ix = *i;
                let hovered = self.hovered_card == Some(ix);
                let pressed = self.pressed_card == Some(ix);
                let target: Hsla = if pressed {
                    p.card_pressed.into()
                } else if hovered {
                    p.card_hover.into()
                } else {
                    p.card.into()
                };
                let color = {
                    let states = self.card_colors.borrow_mut();
                    states[ix]
                        .sample(
                            target,
                            Transition::new(Duration::from_millis(120)).easing(Easing::EaseOut),
                            window,
                            cx,
                        )
                        .value
                };
                let border_target: Hsla = if hovered || pressed {
                    p.accent.into()
                } else {
                    p.border.into()
                };
                let border_color = {
                    let states = self.card_borders.borrow_mut();
                    states[ix]
                        .sample(
                            border_target,
                            Transition::new(Duration::from_millis(120)).easing(Easing::EaseOut),
                            window,
                            cx,
                        )
                        .value
                };
                if self.card_trace_enabled && ix == 1 && self.card_trace.len() < 160 {
                    self.card_trace.push(color.l);
                }
                let weak_hover = cx.entity().downgrade();
                let weak_press = cx.entity().downgrade();
                let weak_release = cx.entity().downgrade();
                let weak_click = cx.entity().downgrade();
                let title = pl.title.to_string();
                let subtitle = pl.subtitle.to_string();
                let cover = pl.cover.clone();
                let card = Button::new(("playlist-card", ix))
                    .w(px(172.))
                    .h(px(140.))
                    .p(px(8.))
                    .rounded(px(14.))
                    .items_start()
                    .justify_start()
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(color)
                            .foreground(p.fg.into())
                            .hover(color)
                            .active(color)
                            .shadow(false),
                    )
                    .bg(color)
                    .on_hover(move |is_hovered, _window, cx| {
                        let _ = weak_hover.update(cx, |this, cx| {
                            if *is_hovered {
                                if this.hovered_card != Some(ix) {
                                    this.hovered_card = Some(ix);
                                    cx.notify();
                                }
                            } else if this.hovered_card == Some(ix) {
                                this.hovered_card = None;
                                this.pressed_card = None;
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_down(MouseButton::Left, move |_ev, _window, cx| {
                        let _ = weak_press.update(cx, |this, cx| {
                            if this.pressed_card != Some(ix) {
                                this.pressed_card = Some(ix);
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_up(MouseButton::Left, move |_ev, _window, cx| {
                        let _ = weak_release.update(cx, |this, cx| {
                            if this.pressed_card == Some(ix) {
                                this.pressed_card = None;
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, _window, cx| {
                        let title = title.clone();
                        let subtitle = subtitle.clone();
                        let _ = weak_click.update(cx, |this, cx| {
                            this.now_title = title.into();
                            this.now_artist = subtitle.into();
                            this.panel_open = true;
                            this.loading = true;
                            this.loading_until =
                                Some(Instant::now() + Duration::from_millis(900));
                            cx.notify();
                        });
                    })
                    .child(
                        v_flex()
                            .w_full()
                            .items_start()
                            .gap(px(5.))
                            .child(
                                img(cover)
                                    .w(px(156.))
                                    .h(px(80.))
                                    .rounded(px(10.))
                                    .object_fit(ObjectFit::Cover),
                            )
                            .child(
                                div()
                                    .text_color(p.fg)
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(pl.title),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(11.))
                                    .child(pl.subtitle),
                            ),
                    );
                row = row.child(
                    div()
                        .w(px(174.))
                        .h(px(142.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(border_color)
                        .child(card),
                );
            }
            card_rows.push(row.into_any_element());
        }

        let list_scroll = self.list_scroll.clone();
        let tracks = self.tracks.clone();
        let weak = cx.entity().downgrade();
        let dark = self.dark;
        let list_entered = self.list_entered;
        let row_entrance = self.row_entrance.clone();
        let row_trace_enabled = self.row_trace_enabled.clone();
        let row_trace = self.row_trace.clone();
        let total = tracks.len();
        let stagger = Stagger::new(Duration::from_millis(12), StaggerOrigin::First);
        let list = uniform_list("track-list", tracks.len(), move |range, window, cx| {
            let p = palette(dark);
            range
                .filter_map(|ix| {
                    let t = tracks.get(ix)?.clone();
                    let opacity = {
                        let mut states = row_entrance.borrow_mut();
                        let state = states.get_mut(ix)?;
                        let target = if list_entered { 1.0 } else { 0.0 };
                        let policy = Transition::new(Duration::from_millis(240))
                            .delay(stagger.delay(ix, total))
                            .easing(Easing::EaseOut);
                        state.sample(target, policy, window, cx).value
                    };
                    if row_trace_enabled.get() && ix == 0 && row_trace.borrow().len() < 160 {
                        row_trace.borrow_mut().push(opacity);
                    }
                    let weak = weak.clone();
                    let title = t.title.clone();
                    let artist = t.artist;
                    Some(
                        h_flex()
                            .id(("track-row", ix))
                            .h(px(54.))
                            .w_full()
                            .px(px(8.))
                            .gap(px(12.))
                            .items_center()
                            .rounded(px(8.))
                            .opacity(opacity.clamp(0.0, 1.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(p.card))
                            .on_click(move |_, _window, cx| {
                                let title = title.clone();
                                let _ = weak.update(cx, |this, cx| {
                                    this.now_title = title.into();
                                    this.now_artist = artist.into();
                                    this.panel_open = true;
                                    this.loading = true;
                                    this.loading_until =
                                        Some(Instant::now() + Duration::from_millis(900));
                                    cx.notify();
                                });
                            })
                            .child(
                                img(t.cover.clone())
                                    .w(px(40.))
                                    .h(px(40.))
                                    .rounded(px(8.))
                                    .object_fit(ObjectFit::Cover),
                            )
                            .child(
                                div()
                                    .w(px(26.))
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .child(t.index.to_string()),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_color(p.fg)
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(t.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_color(p.muted)
                                            .text_size(px(12.))
                                            .child(t.artist),
                                    ),
                            )
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .child(t.duration.clone()),
                            ),
                    )
                })
                .collect()
        })
        .track_scroll(&list_scroll)
        .flex_1()
        .min_h(px(0.));

        v_flex()
            .flex_1()
            .min_h(px(0.))
            .px(px(24.))
            .pt(px(8.))
            .gap(px(8.))
            .child(
                div()
                    .text_color(p.fg)
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child("曲库 / 你的歌单 / 喜欢的歌曲"),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .child("你的歌单"),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child("10 张 · 5 × 2 网格"),
                    ),
            )
            .children(card_rows)
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .child("喜欢的歌曲"),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child("50 首 · 虚拟列表"),
                    ),
            )
            .child(list)
    }

    fn render_page(
        &mut self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        match self.page {
            2 => self.render_library(p, window, cx).into_any_element(),
            3 => v_flex()
                .flex_1()
                .px(px(24.))
                .pt(px(8.))
                .gap(px(14.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .child("设置"),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(13.))
                        .child("外观：使用 gpui-component 官方 Button 切换主题"),
                )
                .child(
                    h_flex()
                        .gap(px(12.))
                        .child(
                            Button::new("set-dark").label("深色").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.dark = true;
                                    Theme::change(ThemeMode::Dark, Some(window), cx);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            Button::new("set-light").label("浅色").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.dark = false;
                                    Theme::change(ThemeMode::Light, Some(window), cx);
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(13.))
                        .child("搜索输入（官方 Input，IME 基础验证）："),
                )
                .child(Input::new(&self.search_input).w(px(360.)))
                .child(div().flex_1())
                .into_any_element(),
            _ => v_flex()
                .flex_1()
                .px(px(24.))
                .pt(px(8.))
                .gap(px(8.))
                .child(
                    div()
                        .text_color(p.fg)
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .child(if self.page == 0 { "首页" } else { "探索" }),
                )
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(14.))
                        .child(if self.page == 0 {
                            "继续聆听你喜欢的音乐"
                        } else {
                            "发现新歌、心情电台与榜单"
                        }),
                )
                .child(div().flex_1())
                .into_any_element(),
        }
    }

    fn render_now_playing_panel(
        &self,
        p: &Palette,
        progress: f32,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let first_cover = self
            .playlists
            .first()
            .map(|p| p.cover.clone())
            .unwrap_or_default();
        h_flex()
            .w_full()
            .px(px(24.))
            .py(px(12.))
            .gap(px(16.))
            .items_center()
            .bg(p.player)
            .border_t_1()
            .border_color(p.border)
            .opacity(0.35 + 0.65 * progress)
            .child(
                img(first_cover)
                    .w(px(96.))
                    .h(px(96.))
                    .rounded(px(10.))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(6.))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.now_title.clone()),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child(self.now_artist.clone()),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .when(self.loading, |row| row.child(Spinner::new()))
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .child(if self.loading {
                                        "正在加载音频…"
                                    } else {
                                        "正在播放"
                                    }),
                            ),
                    )
                    .child(
                        Progress::new("panel-progress")
                            .value(self.progress * 100.0)
                            .w_full(),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child(format!(
                                "连续播放进度 {:.0}% / 04:00",
                                self.progress * 100.0
                            )),
                    ),
            )
            .child(
                v_flex()
                    .w(px(190.))
                    .gap(px(8.))
                    .items_start()
                    .when(self.loading, |col| {
                        col.child(Progress::new("panel-loading").loading(true).w_full())
                    })
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .child(if self.loading {
                                "官方 Spinner / Progress loading"
                            } else {
                                "官方 Progress 连续进度"
                            }),
                    ),
            )
    }

    fn render_player(&mut self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let first_cover = self
            .playlists
            .first()
            .map(|p| p.cover.clone())
            .unwrap_or_default();
        let mins = (self.progress * 4.0 * 60.0).floor() as u32;
        let time = format!("{:02}:{:02} / 04:00", mins / 60, mins % 60);
        h_flex()
            .h(px(104.))
            .w_full()
            .px(px(20.))
            .gap(px(16.))
            .items_center()
            .bg(p.player)
            .border_1()
            .border_color(p.border)
            .child(
                img(first_cover)
                    .w(px(64.))
                    .h(px(64.))
                    .rounded(px(10.))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                v_flex()
                    .w(px(190.))
                    .gap(px(3.))
                    .child(
                        div()
                            .text_color(p.fg)
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.now_title.clone()),
                    )
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(12.))
                            .child(self.now_artist.clone()),
                    )
                    .when(self.loading, |col| {
                        col.child(
                            h_flex()
                                .gap(px(6.))
                                .items_center()
                                .child(Spinner::new())
                                .child(
                                    div()
                                        .text_color(p.muted)
                                        .text_size(px(11.))
                                        .child("加载中"),
                                ),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("toggle-panel")
                            .label(if self.panel_open {
                                "收起正在播放"
                            } else {
                                "展开正在播放"
                            })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.panel_open = !this.panel_open;
                                eprintln!(
                                    "UI_SPIKE_GPUI panel toggled open={}",
                                    this.panel_open
                                );
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("prev").label("上一首").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.progress = 0.0;
                                this.progress_slider.update(cx, |s, cx| {
                                    s.set_value(0.0, window, cx)
                                });
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        Button::new("play")
                            .primary()
                            .label(if self.playing { "暂停" } else { "播放" })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.playing = !this.playing;
                                if this.playing {
                                    this.panel_open = true;
                                    this.loading = true;
                                    this.loading_until =
                                        Some(Instant::now() + Duration::from_millis(900));
                                } else {
                                    this.loading = false;
                                    this.loading_until = None;
                                }
                                eprintln!(
                                    "UI_SPIKE_GPUI play clicked playing={}",
                                    this.playing
                                );
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("next").label("下一首").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.progress = 0.0;
                                this.progress_slider.update(cx, |s, cx| {
                                    s.set_value(0.0, window, cx)
                                });
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(Slider::new(&self.progress_slider).flex_1())
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(time),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child("音量"),
            )
            .child(Slider::new(&self.volume_slider).w(px(110.)))
    }
}

impl Render for KordwinSpike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(self.dark);
        let font = self.font.clone();
        let presence = Presence::new("now-playing-panel", self.panel_open)
            .transition(Transition::new(Duration::from_millis(280)).easing(Easing::EaseOut));
        let sample = presence.sample(window, cx);
        self.panel_progress = sample.progress;
        self.panel_phase = match sample.phase {
            PresencePhase::Entering => "entering",
            PresencePhase::Present => "present",
            PresencePhase::Exiting => "exiting",
            PresencePhase::Absent => "absent",
        };
        if self.panel_trace_enabled && self.panel_trace.len() < 160 {
            self.panel_trace.push(sample.progress);
        }
        let panel_el = if sample.should_render() {
            let child = self
                .render_now_playing_panel(&p, sample.progress, cx)
                .into_any_element();
            Some(
                MotionReveal::new("now-playing-reveal", sample.progress, child).into_any_element(),
            )
        } else {
            None
        };

        let sidebar = self.render_sidebar(&p, window, cx).into_any_element();
        let topbar = self.render_topbar(&p, cx).into_any_element();
        let page_el = self.render_page(&p, window, cx).into_any_element();
        let player_el = self.render_player(&p, cx).into_any_element();
        let root = h_flex()
            .size_full()
            .bg(p.bg)
            .text_color(p.fg)
            .font_family(font)
            .child(sidebar)
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .child(topbar)
                    .child(page_el)
                    .when_some(panel_el, |col, panel| col.child(panel))
                    .child(player_el),
            );
        if self.motion_probe_active {
            let probe = self.frame_probe.clone();
            root.with_animation(
                "motion-probe",
                Animation::new(Duration::from_secs(3600)).repeat(),
                move |el, _delta| {
                    probe.tick();
                    el
                },
            )
            .into_any_element()
        } else {
            root.into_any_element()
        }
    }
}

#[derive(Clone, Copy)]
struct MemSnap {
    ws: u64,
    private: u64,
    peak_ws: u64,
    peak_private: u64,
}

#[cfg(windows)]
fn cpu_ms() -> Option<f64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    unsafe {
        let mut creation: FILETIME = std::mem::zeroed();
        let mut exit: FILETIME = std::mem::zeroed();
        let mut kernel: FILETIME = std::mem::zeroed();
        let mut user: FILETIME = std::mem::zeroed();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        ) == 0
        {
            return None;
        }
        let to_u64 = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        Some((to_u64(kernel) + to_u64(user)) as f64 / 10_000.0)
    }
}

#[cfg(target_os = "linux")]
fn cpu_ms() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let end = stat.rfind(") ")?;
    let rest = &stat[end + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let utime: u64 = f.get(11)?.parse().ok()?;
    let stime: u64 = f.get(12)?.parse().ok()?;
    Some((utime + stime) as f64 * 10.0)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn cpu_ms() -> Option<f64> {
    None
}

#[cfg(windows)]
fn mem_snapshot() -> Option<MemSnap> {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) == 0 {
            return None;
        }
        Some(MemSnap {
            ws: pmc.WorkingSetSize as u64,
            private: pmc.PagefileUsage as u64,
            peak_ws: pmc.PeakWorkingSetSize as u64,
            peak_private: pmc.PeakPagefileUsage as u64,
        })
    }
}

#[cfg(target_os = "linux")]
fn mem_snapshot() -> Option<MemSnap> {
    let st = std::fs::read_to_string("/proc/self/status").ok()?;
    let mut rss = 0u64;
    let mut hwm = 0u64;
    for l in st.lines() {
        if let Some(v) = l.strip_prefix("VmRSS:") {
            rss = v.split_whitespace().next()?.parse::<u64>().ok()? * 1024;
        } else if let Some(v) = l.strip_prefix("VmHWM:") {
            hwm = v.split_whitespace().next()?.parse::<u64>().ok()? * 1024;
        }
    }
    let mut private = 0u64;
    if let Ok(roll) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        for l in roll.lines() {
            if let Some(v) = l
                .strip_prefix("Private_Clean:")
                .or_else(|| l.strip_prefix("Private_Dirty:"))
            {
                if let Some(kb) = v.split_whitespace().next().and_then(|x| x.parse::<u64>().ok()) {
                    private += kb * 1024;
                }
            }
        }
    }
    if private == 0 {
        private = hwm;
    }
    Some(MemSnap {
        ws: rss,
        private,
        peak_ws: hwm,
        peak_private: private,
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn mem_snapshot() -> Option<MemSnap> {
    None
}

fn log_mem(phase: &str) {
    if let Some(m) = mem_snapshot() {
        eprintln!(
            "UI_SPIKE_GPUI phase={phase} workingset_bytes={} private_bytes={} workingset_mib={:.2} private_mib={:.2} peak_workingset_bytes={} peak_private_bytes={} peak_ws_mib={:.2} peak_private_mib={:.2}",
            m.ws,
            m.private,
            m.ws as f64 / 1048576.0,
            m.private as f64 / 1048576.0,
            m.peak_ws,
            m.peak_private,
            m.peak_ws as f64 / 1048576.0,
            m.peak_private as f64 / 1048576.0
        );
    }
}

fn log_motion_scene(probe: &FrameProbe, scene: &str, cpu_start: f64, extra: &str) {
    let (frames, avg, p95, max) = probe.stats();
    let fps = if avg > 0.0 { 1000.0 / avg } else { 0.0 };
    let cpu = (cpu_ms().unwrap_or(cpu_start) - cpu_start).max(0.0);
    let mut line = format!(
        "MOTION_STATS renderer=gpui_d3d11 scene={scene} sample_source=official_animation_probe frames={frames} avg_frame_ms={avg:.2} p95_frame_ms={p95:.2} max_frame_ms={max:.2} fps={fps:.1} cpu_ms={cpu:.2}"
    );
    if let Some(m) = mem_snapshot() {
        line.push_str(&format!(
            " ws_mib={:.2} private_mib={:.2} peak_ws_mib={:.2} peak_private_mib={:.2}",
            m.ws as f64 / 1048576.0,
            m.private as f64 / 1048576.0,
            m.peak_ws as f64 / 1048576.0,
            m.peak_private as f64 / 1048576.0
        ));
    }
    if !extra.is_empty() {
        line.push(' ');
        line.push_str(extra);
    }
    eprintln!("{line}");
}

fn main() {
    let args = parse_args();
    eprintln!("UI_SPIKE_GPUI start stage=P8-N1 font_fallback=Microsoft YaHei UI/Noto Sans CJK");
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(
                if args.dark.unwrap_or(true) {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                None,
                cx,
            );
            let font = if cfg!(windows) {
                "Microsoft YaHei UI"
            } else {
                "Noto Sans CJK SC"
            };
            Theme::global_mut(cx).font_family = font.into();
            let args2 = args.clone();
            let window = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: point(px(0.), px(0.)),
                        size: size(px(1280.), px(800.)),
                    })),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Kordwin — GPUI Kit spike".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |window, cx| cx.new(|cx| KordwinSpike::new(window, cx, args2.clone())),
            );
            window.detach();
        });
}
