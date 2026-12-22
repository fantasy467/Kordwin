//! Kordwin desktop entry point (P1 Round 2: shell + network settings + welcome + perf hooks).
//!
//! P5-B: release builds on Windows use the GUI subsystem (no console window);
//! debug/test builds stay console for diagnostics. File logging, `--shot`,
//! `--perf-report`, `--export-diag` and UI "copy diagnostics" keep working.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use eframe::egui;
use kordwin_app::boot;
use kordwin_app::shell::{Route, SettingsTab};
use kordwin_app::ui::KordwinUi;
use kordwin_ui_kit::i18n::{t, Key};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default, Debug)]
struct Args {
    shot: Option<PathBuf>,
    shot_delay_ms: Option<u64>,
    auto_close_ms: Option<u64>,
    data_dir: Option<PathBuf>,
    screen: Option<String>,
    route_value: Option<String>,
    detail_kind: Option<String>,
    perf_report: Option<PathBuf>,
    /// Standalone login window (child-process mode): opens the wry login
    /// window, exports cookies to the store, prints the outcome, exits.
    login_window: bool,
    /// Local relay host:port passed by the parent for the real login window
    /// (mandatory: login page traffic must go through the local relay).
    login_proxy: Option<String>,
    /// Shared persistent WebView profile directory (login + playback bridge).
    bridge_profile: Option<PathBuf>,
    /// P3-B bridge child-process mode: URL + local relay address; stdio JSON protocol.
    bridge_url: Option<String>,
    bridge_fixture: bool,
    bridge_relay: Option<String>,
    bridge_visible: bool,
    // P4-A: screenshot / smoke overrides (never persisted).
    theme: Option<String>,
    /// Deterministic offline demo state: playing | loading | paused | error.
    demo: Option<String>,
    /// Open the shortcut help overlay on launch (screenshot).
    open_help: bool,
    /// P4-C: UI language override for screenshots/smoke (`zh` / `en`; not persisted).
    lang: Option<String>,
    /// P4-D: DPI scale override for screenshots/smoke (`1.0`–`2.0`, not persisted).
    dpi: Option<f32>,
    /// P6-R3: force reduced-motion for screenshots/smoke (not persisted).
    reduced_motion: bool,
    /// P5-C: export a local diagnostics bundle and exit (no UI / no DB).
    export_diag: bool,
    /// P5-C: explicit output path for `--export-diag`.
    diag_out: Option<PathBuf>,
    /// P5-C: deliberate panic to smoke-test the crash hook, then exit.
    crash_smoke: bool,
    /// P7-F1f: start the one-click self-test automatically after launch.
    self_test: bool,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--shot" => args.shot = it.next().map(PathBuf::from),
            "--shot-delay-ms" => args.shot_delay_ms = it.next().and_then(|v| v.parse().ok()),
            "--auto-close-ms" => args.auto_close_ms = it.next().and_then(|v| v.parse().ok()),
            "--data-dir" => args.data_dir = it.next().map(PathBuf::from),
            "--screen" => args.screen = it.next(),
            "--route-value" => args.route_value = it.next(),
            "--detail-kind" => args.detail_kind = it.next(),
            "--perf-report" => args.perf_report = it.next().map(PathBuf::from),
            "--login-window" => args.login_window = true,
            "--login-proxy" => args.login_proxy = it.next(),
            "--bridge-profile" => args.bridge_profile = it.next().map(PathBuf::from),
            "--bridge-url" => args.bridge_url = it.next(),
            #[cfg(feature = "dev-fixtures")]
            "--bridge-fixture" => args.bridge_fixture = true,
            "--bridge-relay" => args.bridge_relay = it.next(),
            "--bridge-visible" => args.bridge_visible = true,
            "--theme" => args.theme = it.next(),
            "--demo" => args.demo = it.next(),
            "--open-help" => args.open_help = true,
            "--lang" => args.lang = it.next(),
            "--dpi" => args.dpi = it.next().and_then(|v| v.parse::<f32>().ok()),
            "--reduced-motion" => args.reduced_motion = true,
            "--export-diag" => args.export_diag = true,
            "--diag-out" => args.diag_out = it.next().map(PathBuf::from),
            "--crash-smoke" => args.crash_smoke = true,
            "--self-test" => args.self_test = true,
            _ => {}
        }
    }
    args
}

struct ShellApp {
    ui: KordwinUi,
    started: Instant,
    shot_path: Option<PathBuf>,
    shot_delay: Duration,
    shot_requested: bool,
    shot_saved: bool,
    shot_error: Option<String>,
    auto_close: Option<Duration>,
    perf_path: Option<PathBuf>,
    perf_written: bool,
    /// P5-C: throttle for `logs/perf-report.txt` (bundled by diagnostics export).
    last_disk_perf: Option<Instant>,
    /// P4-D perf smoke: per-frame UI-thread CPU samples (ms).
    ui_frame_ms: Vec<f64>,
    /// Native tray/hotkey pump events (Windows only).
    #[cfg(windows)]
    native_rx: Option<std::sync::mpsc::Receiver<kordwin_platform_win::native_shell::PumpEvent>>,
    /// SMTC controller kept alive for the app lifetime (Windows only).
    #[cfg(windows)]
    smtc: Option<kordwin_platform_win::media_session::windows_impl::SmtcController>,
    #[cfg(windows)]
    smtc_rx: Option<std::sync::mpsc::Receiver<kordwin_platform_win::media_session::SmtcButton>>,
}

impl ShellApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        mut ui: KordwinUi,
        args: &Args,
        started: Instant,
    ) -> Self {
        kordwin_ui_kit::install_style(&cc.egui_ctx);
        if let Some(rs) = &cc.wgpu_render_state {
            let info = rs.adapter.get_info();
            ui.gpu_adapter_desc = Some(format!(
                "{} | {:?} | {:?}",
                info.name, info.backend, info.device_type
            ));
        }
        // P4-A CLI overrides for screenshots/smoke (not persisted to Store).
        if let Some(th) = args.theme.as_deref() {
            use kordwin_ui_kit::theme::{ThemeId, ThemeState};
            let mut st: ThemeState = ui.theme;
            match th {
                "dark" => st.id = ThemeId::DynamicDark,
                "light" => st.id = ThemeId::DynamicLight,
                "hc" | "highcontrast" => st.id = ThemeId::HighContrast,
                "reduced" => st.reduced_motion = true,
                _ => {}
            }
            ui.theme = st;
        }
        kordwin_ui_kit::theme::set_theme(&cc.egui_ctx, ui.theme);
        if let Some(dpi) = args.dpi {
            let z = kordwin_ui_kit::layout::clamp_dpi_scale(dpi);
            cc.egui_ctx.set_zoom_factor(z);
            log::info!("dpi override: zoom_factor={z}");
        }
        log::info!(
            "p6 theme={:?} reduced_motion={}",
            ui.theme.id,
            ui.theme.reduced_motion
        );
        if let Some(l) = args
            .lang
            .as_deref()
            .and_then(kordwin_ui_kit::i18n::Lang::parse)
        {
            kordwin_ui_kit::set_lang(l);
        }
        if args.reduced_motion {
            ui.theme.reduced_motion = true;
        }
        if let Some(demo) = args.demo.as_deref() {
            ui.seed_demo(demo);
        }
        if args.open_help {
            ui.help_open = true;
        }
        match args.screen.as_deref() {
            Some("main") => {
                ui.show_welcome = false;
                if ui.home_page.is_none() {
                    ui.seed_demo_home();
                }
                ui.state.navigate(Route::Home);
            }
            Some("network") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Settings(SettingsTab::Network));
                ui.form.mode = kordwin_proxy::ProxyMode::Manual;
                ui.form.host = "127.0.0.1".into();
                ui.form.port = "1080".into();
                ui.form.auth_on = true;
                ui.form.username = "kordwin".into();
            }
            Some("explore") => {
                ui.show_welcome = false;
                ui.seed_demo_explore();
                ui.state.navigate(Route::Explore);
            }
            Some("search") => {
                ui.show_welcome = false;
                if let Some(q) = args.route_value.as_deref() {
                    ui.seed_demo_search(q);
                } else {
                    ui.search.input = "夜航星图".into();
                    ui.search.debounce_at = Some(Instant::now() + Duration::from_millis(50));
                }
                ui.state.navigate(Route::Search);
            }
            Some("library") | Some("library-authed") => {
                ui.show_welcome = false;
                ui.seed_demo_library(kordwin_ytm_auth::SessionState::Authenticated);
                ui.state.navigate(Route::Library);
            }
            Some("library-anon") => {
                ui.show_welcome = false;
                ui.session = kordwin_ytm_auth::SessionState::Anonymous;
                ui.library = None;
                ui.state.navigate(Route::Library);
            }
            Some("library-expired") => {
                ui.show_welcome = false;
                ui.seed_demo_library(kordwin_ytm_auth::SessionState::Expired);
                ui.state.navigate(Route::Library);
            }
            Some("queue-open") => {
                ui.show_welcome = false;
                if ui.home_page.is_none() {
                    ui.seed_demo_home();
                }
                ui.state.navigate(Route::Home);
                ui.queue_open = true;
            }
            Some("settings-account") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Settings(SettingsTab::Account));
            }
            Some("settings-playback") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Settings(SettingsTab::Playback));
            }
            Some("detail-playlist") => {
                ui.show_welcome = false;
                ui.seed_demo_detail(kordwin_app::shell::DetailKind::Playlist);
                ui.state.navigate(Route::Detail(
                    kordwin_app::shell::DetailKind::Playlist,
                    "demo-playlist".to_string(),
                ));
            }
            Some("detail-album") => {
                ui.show_welcome = false;
                ui.seed_demo_detail(kordwin_app::shell::DetailKind::Album);
                ui.state.navigate(Route::Detail(
                    kordwin_app::shell::DetailKind::Album,
                    "demo-album".to_string(),
                ));
            }
            Some("onboard-welcome") => {
                ui.goto_onboard_step(kordwin_app::ui::OnboardStep::Welcome);
            }
            Some("nowplaying") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::NowPlaying);
            }
            Some("appearance") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Settings(SettingsTab::Appearance));
            }
            Some("about") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Settings(SettingsTab::About));
            }
            Some("onboard-proxy") => {
                ui.goto_onboard_step(kordwin_app::ui::OnboardStep::Proxy);
            }
            Some("onboard-import") => {
                ui.goto_onboard_step(kordwin_app::ui::OnboardStep::PearImport);
            }
            Some("detail") => {
                ui.show_welcome = false;
                let kind = match args.detail_kind.as_deref() {
                    Some("album") => kordwin_app::shell::DetailKind::Album,
                    Some("artist") => kordwin_app::shell::DetailKind::Artist,
                    Some("track") => kordwin_app::shell::DetailKind::Track,
                    _ => kordwin_app::shell::DetailKind::Playlist,
                };
                if let Some(id) = &args.route_value {
                    ui.state.navigate(Route::Detail(kind, id.clone()));
                }
            }
            Some("welcome") | None => {}
            _ => {}
        }
        // P7-F1f: `--self-test` opens About and starts the same one-click
        // self-test the button triggers (production build, not a fixture).
        if args.self_test {
            ui.show_welcome = false;
            ui.state.navigate(Route::Settings(SettingsTab::About));
            ui.start_self_test();
            log::info!("self-test auto-start requested via --self-test");
        }
        Self {
            ui,
            started,
            shot_path: args.shot.clone(),
            shot_delay: Duration::from_millis(args.shot_delay_ms.unwrap_or(1400)),
            shot_requested: false,
            shot_saved: false,
            shot_error: None,
            auto_close: args.auto_close_ms.map(Duration::from_millis),
            perf_path: args.perf_report.clone(),
            perf_written: false,
            last_disk_perf: None,
            ui_frame_ms: Vec::new(),
            #[cfg(windows)]
            native_rx: {
                let (tx, rx) = std::sync::mpsc::channel();
                match kordwin_platform_win::native_shell::spawn_pump(tx) {
                    Ok(_handle) => Some(rx),
                    Err(e) => {
                        log::warn!("native tray/hotkey pump unavailable: {e}");
                        None
                    }
                }
            },
            #[cfg(windows)]
            smtc: None,
            #[cfg(windows)]
            smtc_rx: None,
        }
    }

    /// Mean / p95 of per-frame UI-thread CPU time (ms) sampled this session.
    fn ui_frame_stats(&self) -> (f64, f64, usize) {
        let n = self.ui_frame_ms.len();
        if n == 0 {
            return (0.0, 0.0, 0);
        }
        let mean = self.ui_frame_ms.iter().sum::<f64>() / n as f64;
        let mut v = self.ui_frame_ms.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let k = (n - 1) as f64 * 0.95;
        let i = k.floor() as usize;
        let j = (i + 1).min(n - 1);
        let p95 = v[i] + (v[j] - v[i]) * (k - i as f64);
        (mean, p95, n)
    }

    /// Drain native tray/hotkey/SMTC events (Windows only).
    #[cfg(windows)]
    fn pump_native(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if self.smtc.is_none() {
            if let Ok(h) = frame.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    match kordwin_platform_win::media_session::windows_impl::SmtcController::attach_with_events(
                        w.hwnd.get(),
                        tx,
                    ) {
                        Ok(c) => {
                            self.smtc = Some(c);
                            self.smtc_rx = Some(rx);
                        }
                        Err(e) => log::warn!("SMTC attach unavailable: {e}"),
                    }
                }
            }
        }
        let events: Vec<_> = self
            .native_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for ev in events {
            self.ui.handle_pump_event(ctx, ev);
        }
        let buttons: Vec<_> = self
            .smtc_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for b in buttons {
            self.ui.handle_smtc_button(ctx, b);
        }
    }

    fn write_perf_if_ready(&mut self) {
        let (Some(t_first), Some(t_inter)) = (self.ui.t_first_frame_ms, self.ui.t_interactive_ms)
        else {
            return;
        };
        let f = |v: Option<f64>| v.unwrap_or(0.0);
        let (ui_mean, ui_p95, ui_n) = self.ui_frame_stats();
        let text = format!(
            "t_first_frame_ms={:.2}\nt_interactive_ms={:.2}\nt_db_open_ms={:.2}\nt_proxy_init_ms={:.2}\n\
             t_home_content_ms={:.2}\nt_page_cached_ms={:.2}\nt_page_network_ms={:.2}\nt_list_frame_ms={:.2}\n\
             ui_frame_cpu_ms_mean={:.4}\nui_frame_cpu_ms_p95={:.4}\nui_frame_samples={}\n",
            t_first,
            t_inter,
            self.ui.t_db_open_ms,
            self.ui.t_proxy_init_ms,
            f(self.ui.t_home_content_ms),
            f(self.ui.t_page_cached_ms),
            f(self.ui.t_page_network_ms),
            f(self.ui.last_list_frame_ms),
            ui_mean,
            ui_p95,
            ui_n,
        );
        // Only write to the file (no stderr spam); rewritten each frame so late
        // page/list metrics are captured before auto-close.
        if let Some(path) = &self.perf_path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, &text);
            self.perf_written = true;
        } else if std::env::var("KORDWIN_PERF").ok().as_deref() == Some("1") && !self.perf_written {
            eprint!("{text}");
            self.perf_written = true;
        }
        // P5-C: keep a throttled copy at <data_dir>/logs/perf-report.txt so the
        // diagnostics bundle always carries the latest perf smoke numbers.
        let due = self
            .last_disk_perf
            .map(|t| t.elapsed() >= Duration::from_millis(900))
            .unwrap_or(true);
        if due {
            let dir = self.ui.data_dir.join("logs");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("perf-report.txt"), &text);
            self.last_disk_perf = Some(Instant::now());
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot_path.clone() else {
            return;
        };
        if let Some(img) = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        }) {
            match save_color_image_png(&path, &img) {
                Ok(()) => self.shot_saved = true,
                Err(e) => self.shot_error = Some(e.to_string()),
            }
        }
        if !self.shot_requested && self.started.elapsed() >= self.shot_delay {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.shot_requested = true;
        }
    }
}

impl eframe::App for ShellApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        self.pump_native(ctx, _frame);
        let t_ui = Instant::now();
        self.ui.ui(ctx);
        self.ui_frame_ms.push(t_ui.elapsed().as_secs_f64() * 1000.0);
        self.write_perf_if_ready();
        self.handle_screenshot(ctx);

        let elapsed = self.started.elapsed();
        let should_close = if self.shot_path.is_some() {
            self.shot_saved || self.shot_error.is_some() || elapsed > Duration::from_secs(20)
        } else if let Some(limit) = self.auto_close {
            elapsed >= limit
        } else {
            ctx.input(|i| i.viewport().close_requested())
        };
        let perf_wait = (self.perf_path.is_some() || std::env::var("KORDWIN_PERF").is_ok())
            && !self.perf_written
            && elapsed <= Duration::from_secs(20);
        if should_close && !perf_wait {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.ui.pending_save
            || self.ui.pending_probe
            || self.shot_path.is_some()
            || self.auto_close.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
}

fn save_color_image_png(path: &std::path::Path, img: &egui::ColorImage) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let (w, h) = (img.size[0] as u32, img.size[1] as u32);
    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
    for px in &img.pixels {
        let [r, g, b, a] = px.to_array();
        bytes.extend_from_slice(&[r, g, b, a]);
    }
    let buf = image::RgbaImage::from_raw(w, h, bytes)
        .ok_or_else(|| anyhow::anyhow!("ColorImage size mismatch"))?;
    buf.save(path)?;
    Ok(())
}

/// Real login window child-process flow: opens the real YouTube Music /
/// Google sign-in page in a persistent WebView profile through the local
/// relay, reads cookies from the WebView cookie manager (HttpOnly included)
/// and merges YouTube-domain cookies into the platform CookieStore.
/// Outcome is printed without cookie values.
fn run_login_flow(data_dir: &std::path::Path, login_proxy: Option<&str>) -> anyhow::Result<()> {
    use std::sync::Arc;
    let proxy_addr =
        match login_proxy {
            Some(raw) => Some(raw.parse().map_err(|_| {
                anyhow::anyhow!("bad --login-proxy address (expected 127.0.0.1:port)")
            })?),
            None => None,
        };
    if proxy_addr.is_none() {
        println!("LOGIN_WINDOW_OUTCOME=ERROR");
        anyhow::bail!(
            "本地中继未就绪：登录窗口必须经本地中继，请先在「设置 · 网络与代理」配置并保存代理"
        );
    }
    let store: Arc<dyn kordwin_ytm_auth::CookieStore> =
        Arc::from(kordwin_ytm_auth::default_store(data_dir)?);
    let opts = kordwin_ytm_auth::login_window::LoginOptions {
        profile_dir: kordwin_ytm_auth::login_window::webview_profile_dir(data_dir),
        proxy_addr,
        ..Default::default()
    };
    match kordwin_ytm_auth::login_window::run_login_window(store, opts) {
        Ok(outcome) => {
            println!("LOGIN_WINDOW_OUTCOME={outcome:?}");
            Ok(())
        }
        Err(e) => {
            println!("LOGIN_WINDOW_OUTCOME=ERROR");
            Err(e)
        }
    }
}

fn main() -> anyhow::Result<()> {
    // Must run before any monitor/DPI query or window creation (Windows):
    // PerMonitorV2 keeps the UI crisp on 125%–200% displays.
    kordwin_platform_win::init_dpi_awareness();
    let process_start = Instant::now();
    let args = parse_args();
    if let Some(dir) = &args.data_dir {
        std::env::set_var("KORDWIN_DATA_DIR", dir);
    }
    let data_dir = kordwin_core::paths::data_dir();
    // P5-C: install the panic hook first so every later panic is recorded to
    // <data_dir>/logs/crash-<ts>.txt (redacted, local only).
    kordwin_app::crash::install(&data_dir);
    if args.crash_smoke {
        panic!("deliberate crash smoke test (--crash-smoke)");
    }
    // P5-C: headless local diagnostics bundle export (no UI, no DB, no lock).
    if args.export_diag {
        let out = args
            .diag_out
            .clone()
            .unwrap_or_else(|| kordwin_app::diag::default_export_path(&data_dir));
        match kordwin_app::diag::export_diagnostics(&data_dir, &out, None) {
            Ok(sum) => {
                log::info!(
                    "diagnostics bundle exported path={} bytes={} files={}",
                    sum.zip_path.display(),
                    sum.bytes,
                    sum.files.len()
                );
                println!(
                    "DIAG_EXPORT=OK path={} bytes={} files={}",
                    sum.zip_path.display(),
                    sum.bytes,
                    sum.files.len()
                );
                return Ok(());
            }
            Err(e) => {
                log::error!("diagnostics bundle export failed: {e}");
                eprintln!("DIAG_EXPORT=FAIL {e}");
                std::process::exit(1);
            }
        }
    }
    // Standalone login window child-process mode: no instance lock, no DB, no
    // egui loop (avoids tao/eframe event-loop conflicts in the same process).
    if args.login_window {
        return run_login_flow(&data_dir, args.login_proxy.as_deref());
    }
    // P3-B bridge child-process mode (stdio JSON protocol; main-thread wry).
    if args.bridge_fixture || args.bridge_url.is_some() {
        let relay = args
            .bridge_relay
            .ok_or_else(|| anyhow::anyhow!("--bridge-window needs --bridge-relay host:port"))?;
        let args_p = kordwin_engine::bridge_process::BridgeArgs {
            url: args.bridge_url.clone(),
            fixture: args.bridge_fixture,
            relay_addr: relay
                .parse()
                .map_err(|_| anyhow::anyhow!("bad --bridge-relay address"))?,
            visible: args.bridge_visible,
            profile: args.bridge_profile.clone(),
        };
        return kordwin_engine::bridge_process::run_bridge_process(&args_p);
    }
    let log_hint = data_dir.join("logs").join("kordwin.log");
    let boot = boot::boot(data_dir);
    if boot.instance_lock.is_none() {
        // GUI-subsystem release builds have no console; log only (never
        // risk a panicking stdout write in a windowless process).
        log::info!("{}", t(Key::SecondInstanceExit));
        #[cfg(debug_assertions)]
        println!("{}", t(Key::SecondInstanceExit));
        return Ok(());
    }
    if let Some(err) = &boot.proxy_config_error {
        log::warn!("proxy config warning: {err}");
    }
    let ui = KordwinUi::new(boot, process_start);
    let started = Instant::now();
    // P4-D: size the window from the primary monitor's work area + DPI so
    // 125–200% displays never get an oversized window/minimum.
    let (win_size, win_min) = match kordwin_platform_win::monitor::primary_monitor() {
        Some(m) => {
            use kordwin_ui_kit::layout::{initial_window_logical, Size2, DEFAULT_LOGICAL};
            let work = Size2::new(m.work.w as f32, m.work.h as f32);
            let (inner, min) = initial_window_logical(DEFAULT_LOGICAL, work, m.scale());
            log::info!(
                "primary monitor {} dpi={} scale={:.2} work={}x{} → logical window {}x{} min {}x{}",
                m.device,
                m.dpi,
                m.scale(),
                m.work.w,
                m.work.h,
                inner.w,
                inner.h,
                min.w,
                min.h
            );
            ([inner.w, inner.h], [min.w, min.h])
        }
        None => ([1280.0, 800.0], [960.0, 600.0]),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(win_size)
            .with_min_inner_size(win_min)
            .with_title(t(Key::AppTitle)),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    // Windows: prefer Direct3D 12 by default. egui-wgpu compiles wgpu with
    // default-features=false, so without the explicitly enabled `dx12`
    // feature the release binary only had Vulkan — which crashed inside
    // AMD's amdvlk64.dll on Radeon RX 6650 XT. An explicit WGPU_BACKEND env
    // var still overrides the backend for diagnostics.
    #[cfg(windows)]
    let options = {
        let mut options = options;
        let env_override = std::env::var("WGPU_BACKEND")
            .ok()
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);
        let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
        if !env_override {
            setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
        }
        let backend = setup.instance_descriptor.backends;
        log::info!("eframe starting: wgpu backends={backend:?}");
        options.wgpu_options = eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(setup),
            ..Default::default()
        };
        options
    };
    #[cfg(not(windows))]
    log::info!("eframe starting: wgpu default backends");
    let args_clone = Args {
        shot: args.shot.clone(),
        shot_delay_ms: args.shot_delay_ms,
        auto_close_ms: args.auto_close_ms,
        data_dir: args.data_dir.clone(),
        screen: args.screen.clone(),
        route_value: args.route_value.clone(),
        detail_kind: args.detail_kind.clone(),
        perf_report: args.perf_report.clone(),
        login_window: false,
        login_proxy: None,
        bridge_profile: None,
        bridge_url: None,
        bridge_fixture: false,
        bridge_relay: None,
        bridge_visible: false,
        theme: args.theme.clone(),
        demo: args.demo.clone(),
        open_help: args.open_help,
        lang: args.lang.clone(),
        dpi: args.dpi,
        reduced_motion: args.reduced_motion,
        export_diag: args.export_diag,
        diag_out: args.diag_out.clone(),
        crash_smoke: args.crash_smoke,
        self_test: args.self_test,
    };
    let res = eframe::run_native(
        t(Key::AppTitle),
        options,
        Box::new(move |cc| Ok(Box::new(ShellApp::new(cc, ui, &args_clone, started)))),
    );
    if let Err(e) = res {
        log::error!("eframe run failed: {e}");
        let msg = format!(
            "Kordwin 无法启动图形界面：{e}\n\n请查看日志：{}\n可尝试设置环境变量 WGPU_BACKEND=vulkan 后重新启动。",
            log_hint.display()
        );
        kordwin_platform_win::show_error_dialog(t(Key::AppTitle), &msg);
        #[cfg(debug_assertions)]
        eprintln!("Kordwin failed to start UI: {e}");
        std::process::exit(1);
    }
    Ok(())
}
