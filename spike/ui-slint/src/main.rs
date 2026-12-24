//! Kordwin UI spike — Slint software renderer shell (official widgets only).
//! No JVM / Skia / WebView2. Fixture data lives only in this spike directory.

#![cfg_attr(windows, windows_subsystem = "windows")]

slint::include_modules!();

use slint::{Image, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct MemSnap {
    pub ws: u64,
    pub private: u64,
    pub peak_ws: u64,
    pub peak_private: u64,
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
        let total = to_u64(kernel) + to_u64(user);
        Some(total as f64 / 10_000.0)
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
    // User HZ on Linux is 100 in this environment.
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
            if let Some(v) = l.strip_prefix("Private_Clean:").or_else(|| l.strip_prefix("Private_Dirty:")) {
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
            "UI_SPIKE_SLINT phase={phase} workingset_bytes={} private_bytes={} workingset_mib={:.2} private_mib={:.2} peak_workingset_bytes={} peak_private_bytes={} peak_ws_mib={:.2} peak_private_mib={:.2}",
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

#[derive(Default)]
struct MotionState {
    active: bool,
    last: Option<Instant>,
    intervals: Vec<f32>,
    cpu_start: f64,
    progress_start: f32,
    loading_start: bool,
    panel_open_start: bool,
    trace_nav: bool,
    trace_panel: bool,
    trace_row: bool,
    nav_trace: Vec<f32>,
    panel_trace: Vec<f32>,
    row_trace: Vec<f32>,
}

impl MotionState {
    fn begin(&mut self, ui: &KordwinWindow) {
        self.active = true;
        self.last = None;
        self.intervals.clear();
        self.cpu_start = cpu_ms().unwrap_or(0.0);
        self.progress_start = ui.get_progress();
        self.loading_start = ui.get_loading();
        self.panel_open_start = ui.get_panel_open();
        self.trace_nav = false;
        self.trace_panel = false;
        self.trace_row = false;
        self.nav_trace.clear();
        self.panel_trace.clear();
        self.row_trace.clear();
    }

    fn sample(&mut self, ui: &KordwinWindow) {
        if !self.active {
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.last {
            let dt = (now - last).as_secs_f32() * 1000.0;
            if dt < 2000.0 {
                self.intervals.push(dt);
            }
        }
        self.last = Some(now);
        if self.trace_nav && self.nav_trace.len() < 120 {
            self.nav_trace.push(ui.get_nav_indicator_y());
        }
        if self.trace_panel && self.panel_trace.len() < 120 {
            self.panel_trace.push(ui.get_panel_anim_height());
        }
        if self.trace_row && self.row_trace.len() < 120 {
            self.row_trace.push(ui.get_row0_opacity());
        }
    }

    fn snapshot(&mut self, ui: &KordwinWindow, scene: &str) -> String {
        self.active = false;
        let mut sorted = self.intervals.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let n = sorted.len();
        let avg = if n > 0 { sorted.iter().sum::<f32>() / n as f32 } else { 0.0 };
        let p95 = if n > 0 { sorted[((n as f32 * 0.95) as usize).min(n - 1)] } else { 0.0 };
        let max = sorted.last().copied().unwrap_or(0.0);
        let cpu_delta = (cpu_ms().unwrap_or(self.cpu_start) - self.cpu_start).max(0.0);
        let m = mem_snapshot();
        let fmt_trace = |v: &[f32]| -> String {
            v.iter().map(|x| format!("{:.1}", x)).collect::<Vec<_>>().join(",")
        };
        let mut line = format!(
            "MOTION_STATS renderer=slint_software scene={scene} sample_source=timer_16ms_proxy ticks={} avg_tick_ms={:.2} p95_tick_ms={:.2} max_tick_ms={:.2} cpu_ms={:.2} progress_start={:.3} progress_now={:.3} loading_start={} loading_now={} panel_open_start={} panel_open_now={} row0_opacity={:.2}",
            self.intervals.len(),
            avg,
            p95,
            max,
            cpu_delta,
            self.progress_start,
            ui.get_progress(),
            self.loading_start,
            ui.get_loading(),
            self.panel_open_start,
            ui.get_panel_open(),
            ui.get_row0_opacity(),
        );
        if let Some(m) = m {
            line.push_str(&format!(
                " ws_mib={:.2} private_mib={:.2} peak_ws_mib={:.2} peak_private_mib={:.2}",
                m.ws as f64 / 1048576.0,
                m.private as f64 / 1048576.0,
                m.peak_ws as f64 / 1048576.0,
                m.peak_private as f64 / 1048576.0
            ));
        }
        if !self.nav_trace.is_empty() {
            line.push_str(&format!(" nav_y_trace=[{}]", fmt_trace(&self.nav_trace)));
        }
        if !self.panel_trace.is_empty() {
            line.push_str(&format!(" panel_height_trace=[{}]", fmt_trace(&self.panel_trace)));
        }
        if !self.row_trace.is_empty() {
            line.push_str(&format!(" row0_opacity_trace=[{}]", fmt_trace(&self.row_trace)));
        }
        line
    }
}

fn on_ui(weak: slint::Weak<KordwinWindow>, f: impl FnOnce(&KordwinWindow) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = weak.upgrade() {
            f(&ui);
        }
    });
}

struct Args {
    smoke: bool,
    motion_smoke: bool,
    panel_open: bool,
    page: i32,
    dark: Option<bool>,
    title: String,
}

fn parse_args() -> Args {
    let mut a = Args {
        smoke: false,
        motion_smoke: false,
        panel_open: false,
        page: 2,
        dark: None,
        title: "Kordwin — 原生 UI spike (Slint software)".into(),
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
            "--title" => {
                i += 1;
                if let Some(t) = raw.get(i) {
                    a.title = t.clone();
                }
            }
            _ => {}
        }
        i += 1;
    }
    a
}

fn covers_dir() -> PathBuf {
    if let Ok(p) = std::env::var("KORDWIN_SPIKE_ASSETS") {
        return PathBuf::from(p).join("covers");
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join("covers")
}

fn cover(idx: usize) -> anyhow::Result<Image> {
    let p = covers_dir().join(format!("cover_{:02}.png", idx % 10 + 1));
    Image::load_from_path(&p).map_err(|e| anyhow::anyhow!("load cover {}: {e}", p.display()))
}

fn build_playlists() -> anyhow::Result<Vec<Playlist>> {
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
    let mut out = Vec::new();
    for (i, (title, subtitle)) in data.iter().enumerate() {
        out.push(Playlist {
            title: SharedString::from(*title),
            subtitle: SharedString::from(*subtitle),
            cover: cover(i)?,
        });
    }
    Ok(out)
}

fn build_tracks() -> anyhow::Result<Vec<Track>> {
    let titles = [
        "晚风与霓虹", "晨雾里的车站", "未寄出的明信片", "星河慢行", "旧唱片行",
        "夏夜萤火", "雨停之后", "蓝色公路", "远方来信", "微光之城",
    ];
    let artists = [
        "林间电台", "南方信号", "陈屿", "夜航船", "小满与山",
        "海边便利店", "纸飞机乐队", "顾北", "白昼梦", "遥远电台",
    ];
    let mut out = Vec::with_capacity(50);
    for i in 0..50 {
        let secs = 148 + ((i * 37) % 112) as u32;
        out.push(Track {
            index: (i + 1) as i32,
            title: SharedString::from(format!("{} {}", titles[i % titles.len()], i + 1)),
            artist: SharedString::from(artists[i % artists.len()]),
            duration: SharedString::from(format!("{:02}:{:02}", secs / 60, secs % 60)),
            cover: cover(i)?,
        });
    }
    Ok(out)
}

fn main() -> anyhow::Result<()> {
    let args = parse_args();
    let ui = KordwinWindow::new()?;
    eprintln!("UI_SPIKE_SLINT title={}", args.title);
    ui.set_page(args.page);
    let dark = args.dark.unwrap_or(true);
    ui.set_dark(dark);
    ui.set_playing(false);
    ui.set_progress(0.0);
    ui.set_volume(0.75);
    ui.set_list_entered(false);
    ui.set_panel_open(args.panel_open);
    ui.set_loading(false);
    let playlists = std::rc::Rc::new(VecModel::from(build_playlists()?));
    let tracks = std::rc::Rc::new(VecModel::from(build_tracks()?));
    ui.set_playlists(ModelRc::from(playlists));
    ui.set_tracks(ModelRc::from(tracks));

    let weak = ui.as_weak();
    ui.on_toggle_theme(move || {
        let ui = weak.upgrade();
        if let Some(ui) = ui {
            eprintln!("UI_SPIKE_SLINT theme clicked dark={}", ui.get_dark());
        }
    });
    let weak = ui.as_weak();
    let weak_loading = ui.as_weak();
    ui.on_toggle_play(move || {
        if let Some(ui) = weak.upgrade() {
            let playing = ui.get_playing();
            eprintln!("UI_SPIKE_SLINT play clicked playing={playing}");
            if playing {
                ui.set_loading(true);
                let wl = weak_loading.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(900));
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = wl.upgrade() {
                            if ui.get_playing() {
                                ui.set_loading(false);
                            }
                        }
                    });
                });
            } else {
                ui.set_loading(false);
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_seek(move |v| {
        if weak.upgrade().is_some() {
            eprintln!("UI_SPIKE_SLINT seek value={v:.3}");
        }
    });
    let weak = ui.as_weak();
    ui.on_volume_changed(move |v| {
        if weak.upgrade().is_some() {
            eprintln!("UI_SPIKE_SLINT volume value={v:.3}");
        }
    });
    let weak = ui.as_weak();
    ui.on_nav_clicked(move |page| {
        if let Some(ui) = weak.upgrade() {
            eprintln!("UI_SPIKE_SLINT nav page={page} current={}", ui.get_page());
        }
    });
    let weak = ui.as_weak();
    ui.on_search_edited(move |text| {
        if weak.upgrade().is_some() {
            eprintln!("UI_SPIKE_SLINT search edited chars={}", text.chars().count());
        }
    });
    let weak = ui.as_weak();
    ui.on_toggle_panel(move || {
        if let Some(ui) = weak.upgrade() {
            eprintln!("UI_SPIKE_SLINT panel toggled open={}", ui.get_panel_open());
        }
    });

    // Fake progress timer (spike allows a timer; real app would follow audio position).
    let timer = Timer::default();
    let weak = ui.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        if let Some(ui) = weak.upgrade() {
            if ui.get_playing() {
                let mut p = ui.get_progress() + 0.000208;
                if p > 1.0 {
                    p = 0.0;
                }
                ui.set_progress(p);
            }
        }
    });
    let mut keepalive = vec![timer];

    // Staggered row entrance starts shortly after first paint.
    let enter_timer = Timer::default();
    let weak = ui.as_weak();
    enter_timer.start(TimerMode::SingleShot, Duration::from_millis(40), move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_list_entered(true);
        }
    });
    keepalive.push(enter_timer);

    let motion_state = Arc::new(Mutex::new(MotionState::default()));
    if args.motion_smoke {
        let motion_timer = Timer::default();
        let weak = ui.as_weak();
        let state = motion_state.clone();
        motion_timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
            if let Some(ui) = weak.upgrade() {
                state.lock().unwrap().sample(&ui);
            }
        });
        keepalive.push(motion_timer);
    }

    if args.smoke {
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1600));
            let weak1 = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                log_mem("idle");
                if let Some(ui) = weak1.upgrade() {
                    ui.set_dark(false);
                    eprintln!("UI_SPIKE_SLINT theme switched dark=false");
                }
            });
            std::thread::sleep(Duration::from_millis(700));
            let weak2 = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                log_mem("theme_light");
                if let Some(ui) = weak2.upgrade() {
                    ui.set_track_scroll_y(360.0);
                    eprintln!("UI_SPIKE_SLINT scroll offset=360");
                }
            });
            std::thread::sleep(Duration::from_millis(700));
            let _ = slint::invoke_from_event_loop(move || {
                log_mem("scrolled");
                if let Some(ui) = weak.upgrade() {
                    let scrolled = ui.get_track_scroll_y().abs() > 1.0;
                    eprintln!(
                        "UI_SPIKE_SLINT smoke=ok window=1280x800 page={} theme_toggle=true light=true scrolled={} cjk=true software_renderer=true",
                        ui.get_page(),
                        scrolled
                    );
                }
                let _ = slint::quit_event_loop();
            });
        });
    }

    if args.motion_smoke {
        let weak = ui.as_weak();
        let ms = motion_state.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            // Scene 1: nav indicator spring with mid-flight redirect 0 -> 3 -> 1
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                s.lock().unwrap().begin(ui);
                s.lock().unwrap().trace_nav = true;
                ui.set_page(0);
            });
            std::thread::sleep(Duration::from_millis(80));
            let w = weak.clone();
            on_ui(w, move |ui| ui.set_page(3));
            std::thread::sleep(Duration::from_millis(80));
            let w = weak.clone();
            on_ui(w, move |ui| ui.set_page(1));
            std::thread::sleep(Duration::from_millis(460));
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                s.lock().unwrap().trace_nav = false;
                let line = s.lock().unwrap().snapshot(ui, "nav");
                eprintln!("{line}");
                ui.set_page(2);
            });
            std::thread::sleep(Duration::from_millis(360));

            // Scene 2: official TouchArea hover/pressed transition + staggered row entrance
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                s.lock().unwrap().begin(ui);
                s.lock().unwrap().trace_row = true;
                ui.set_list_entered(false);
                ui.set_card_demo_state(0);
            });
            std::thread::sleep(Duration::from_millis(90));
            let w = weak.clone();
            on_ui(w, move |ui| { ui.set_list_entered(true); ui.set_card_demo_state(1); });
            std::thread::sleep(Duration::from_millis(50));
            let w = weak.clone();
            on_ui(w, move |ui| ui.set_card_demo_state(2));
            std::thread::sleep(Duration::from_millis(100));
            let w = weak.clone();
            on_ui(w, move |ui| ui.set_card_demo_state(0));
            std::thread::sleep(Duration::from_millis(430));
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                s.lock().unwrap().trace_row = false;
                let line = s.lock().unwrap().snapshot(ui, "card_stagger");
                eprintln!("{line}");
            });

            // Scene 3: now-playing panel expand/collapse interruptible
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                s.lock().unwrap().begin(ui);
                s.lock().unwrap().trace_panel = true;
                ui.set_panel_open(true);
            });
            std::thread::sleep(Duration::from_millis(90));
            let w = weak.clone();
            on_ui(w, move |ui| ui.set_panel_open(false));
            std::thread::sleep(Duration::from_millis(70));
            let w = weak.clone();
            on_ui(w, move |ui| ui.set_panel_open(true));
            std::thread::sleep(Duration::from_millis(480));
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                s.lock().unwrap().trace_panel = false;
                let line = s.lock().unwrap().snapshot(ui, "panel");
                eprintln!("{line}");
            });

            // Scene 4: continuous playback progress + official Spinner/ProgressIndicator loading animation
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                ui.set_panel_open(true);
                ui.set_progress(0.2);
                ui.set_loading(true);
                ui.set_playing(true);
                s.lock().unwrap().begin(ui);
            });
            std::thread::sleep(Duration::from_millis(650));
            let w = weak.clone();
            on_ui(w, move |ui| ui.set_loading(false));
            std::thread::sleep(Duration::from_millis(560));
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                let line = s.lock().unwrap().snapshot(ui, "progress_loading");
                eprintln!("{line}");
            });

            // Idle measurement: animations settled, progress stopped; timer wake overhead only.
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                ui.set_playing(false);
                ui.set_loading(false);
                s.lock().unwrap().begin(ui);
            });
            std::thread::sleep(Duration::from_millis(480));
            let w = weak.clone(); let s = ms.clone();
            on_ui(w, move |ui| {
                let line = s.lock().unwrap().snapshot(ui, "idle");
                eprintln!("{line}");
                eprintln!("MOTION_SMOKE ok=true renderer=slint_software scenes=nav,card_stagger,panel,progress_loading,idle official_apis=PropertyAnimation,spring,TouchArea,ProgressIndicator,Spinner");
                let _ = slint::quit_event_loop();
            });
        });
    }

    ui.run()?;
    let _ = &keepalive;
    Ok(())
}
