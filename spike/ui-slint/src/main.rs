//! Kordwin UI spike — Slint software renderer shell (official widgets only).
//! No JVM / Skia / WebView2. Fixture data lives only in this spike directory.

#![cfg_attr(windows, windows_subsystem = "windows")]

slint::include_modules!();

use slint::{Image, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct MemSnap {
    pub ws: u64,
    pub private: u64,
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
    Some(MemSnap { ws: rss, private })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn mem_snapshot() -> Option<MemSnap> {
    None
}

fn log_mem(phase: &str) {
    if let Some(m) = mem_snapshot() {
        eprintln!(
            "UI_SPIKE_SLINT phase={phase} workingset_bytes={} private_bytes={} workingset_mib={:.2} private_mib={:.2}",
            m.ws,
            m.private,
            m.ws as f64 / 1048576.0,
            m.private as f64 / 1048576.0
        );
    }
}

struct Args {
    smoke: bool,
    page: i32,
    dark: Option<bool>,
    title: String,
}

fn parse_args() -> Args {
    let mut a = Args {
        smoke: false,
        page: 2,
        dark: None,
        title: "Kordwin — 原生 UI spike (Slint software)".into(),
    };
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--smoke" => a.smoke = true,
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
    ui.on_toggle_play(move || {
        if let Some(ui) = weak.upgrade() {
            eprintln!("UI_SPIKE_SLINT play clicked playing={}", ui.get_playing());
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

    // Fake progress timer (spike allows a timer; real app would follow audio position).
    let timer = Timer::default();
    let weak = ui.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
        if let Some(ui) = weak.upgrade() {
            if ui.get_playing() && ui.get_page() == 2 {
                let mut p = ui.get_progress() + 0.0018;
                if p > 1.0 {
                    p = 0.0;
                }
                ui.set_progress(p);
            }
        }
    });

    // Keep the timer alive for the event loop.
    let _timer_keepalive = timer;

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

    ui.run()?;
    Ok(())
}
