//! Pearl desktop entry point (P1 Round 2: shell + network settings + welcome + perf hooks).

use eframe::egui;
use pearl_app::boot;
use pearl_app::shell::{Route, SettingsTab};
use pearl_app::ui::PearlUi;
use pearl_ui_kit::i18n::{t, Key};
use pearl_ui_kit::tokens::Tokens;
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
    /// P3-B bridge child-process mode: URL (or --bridge-fixture for the
    /// local stand-in page) + local relay address; stdio JSON protocol.
    bridge_url: Option<String>,
    bridge_fixture: bool,
    bridge_relay: Option<String>,
    bridge_visible: bool,
    // P4-A: screenshot / smoke overrides (never persisted).
    theme: Option<String>,
    glass: Option<String>,
    /// Deterministic offline demo state: playing | loading | paused | error.
    demo: Option<String>,
    /// Open the shortcut help overlay on launch (screenshot).
    open_help: bool,
    /// P4-C: UI language override for screenshots/smoke (`zh` / `en`; not persisted).
    lang: Option<String>,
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
            "--bridge-url" => args.bridge_url = it.next(),
            "--bridge-fixture" => args.bridge_fixture = true,
            "--bridge-relay" => args.bridge_relay = it.next(),
            "--bridge-visible" => args.bridge_visible = true,
            "--theme" => args.theme = it.next(),
            "--glass" => args.glass = it.next(),
            "--demo" => args.demo = it.next(),
            "--open-help" => args.open_help = true,
            "--lang" => args.lang = it.next(),
            _ => {}
        }
    }
    args
}

struct ShellApp {
    ui: PearlUi,
    started: Instant,
    shot_path: Option<PathBuf>,
    shot_delay: Duration,
    shot_requested: bool,
    shot_saved: bool,
    shot_error: Option<String>,
    auto_close: Option<Duration>,
    perf_path: Option<PathBuf>,
    perf_written: bool,
}

impl ShellApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        mut ui: PearlUi,
        args: &Args,
        started: Instant,
    ) -> Self {
        pearl_ui_kit::fonts::install_cjk_font(&cc.egui_ctx);
        // P4-A CLI overrides for screenshots/smoke (not persisted to Store).
        if let Some(th) = args.theme.as_deref() {
            use pearl_ui_kit::tokens::{ThemeId, ThemeState};
            let mut st: ThemeState = ui.theme.clone();
            match th {
                "dark" => st.id = ThemeId::DarkGlass,
                "light" => st.id = ThemeId::Light,
                "hc" | "highcontrast" => st.id = ThemeId::HighContrast,
                "reduced" => st.reduced_motion = true,
                _ => {}
            }
            ui.theme = st;
        }
        if let Some(gm) = args.glass.as_deref() {
            if let Some(m) = pearl_ui_kit::tokens::GlassMode::parse(gm) {
                ui.glass_mode = m;
            }
        }
        pearl_ui_kit::tokens::set_theme(&cc.egui_ctx, ui.theme.clone());
        let glass_rt = pearl_app::glass::GlassRuntime::init(cc, &ui.theme, ui.glass_mode);
        ui.glass_adapter_software = glass_rt.adapter_software;
        ui.glass_ready = glass_rt.ready();
        log::info!(
            "p4 theme={:?} reduced_motion={} glass_mode={} glass_ready={} decision={:?} adapter={}",
            ui.theme.id,
            ui.theme.reduced_motion,
            ui.glass_mode.as_str(),
            ui.glass_ready,
            glass_rt.decision,
            glass_rt.adapter_desc
        );
        ui.glass = Some(glass_rt);
        if let Some(l) = args
            .lang
            .as_deref()
            .and_then(pearl_ui_kit::tokens::Lang::parse)
        {
            pearl_ui_kit::tokens::set_lang(l);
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
                ui.state.navigate(Route::Home);
            }
            Some("network") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Settings(SettingsTab::Network));
                ui.form.mode = pearl_proxy::ProxyMode::Manual;
                ui.form.host = "127.0.0.1".into();
                ui.form.port = "1080".into();
                ui.form.auth_on = true;
                ui.form.username = "pearl".into();
            }
            Some("explore") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Explore);
            }
            Some("search") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Search);
                if let Some(q) = &args.route_value {
                    ui.search.input = q.clone();
                    ui.search.debounce_at = Some(Instant::now() + Duration::from_millis(50));
                }
            }
            Some("library") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Library);
            }
            Some("nowplaying") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::NowPlaying);
            }
            Some("appearance") => {
                ui.show_welcome = false;
                ui.state.navigate(Route::Settings(SettingsTab::Appearance));
            }
            Some("detail") => {
                ui.show_welcome = false;
                let kind = match args.detail_kind.as_deref() {
                    Some("album") => pearl_app::shell::DetailKind::Album,
                    Some("artist") => pearl_app::shell::DetailKind::Artist,
                    Some("track") => pearl_app::shell::DetailKind::Track,
                    _ => pearl_app::shell::DetailKind::Playlist,
                };
                if let Some(id) = &args.route_value {
                    ui.state.navigate(Route::Detail(kind, id.clone()));
                }
            }
            Some("welcome") | None => {}
            _ => {}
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
        }
    }

    fn write_perf_if_ready(&mut self) {
        let (Some(t_first), Some(t_inter)) = (self.ui.t_first_frame_ms, self.ui.t_interactive_ms)
        else {
            return;
        };
        let f = |v: Option<f64>| v.unwrap_or(0.0);
        let text = format!(
            "t_first_frame_ms={:.2}\nt_interactive_ms={:.2}\nt_db_open_ms={:.2}\nt_proxy_init_ms={:.2}\n\
             t_home_content_ms={:.2}\nt_page_cached_ms={:.2}\nt_page_network_ms={:.2}\nt_list_frame_ms={:.2}\n",
            t_first,
            t_inter,
            self.ui.t_db_open_ms,
            self.ui.t_proxy_init_ms,
            f(self.ui.t_home_content_ms),
            f(self.ui.t_page_cached_ms),
            f(self.ui.t_page_network_ms),
            f(self.ui.last_list_frame_ms),
        );
        // Only write to the file (no stderr spam); rewritten each frame so late
        // page/list metrics are captured before auto-close.
        if let Some(path) = &self.perf_path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, text);
            self.perf_written = true;
        } else if std::env::var("PEARL_PERF").ok().as_deref() == Some("1") && !self.perf_written {
            eprint!("{text}");
            self.perf_written = true;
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
        self.ui.ui(ctx);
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
        let perf_wait = (self.perf_path.is_some() || std::env::var("PEARL_PERF").is_ok())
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

/// Login window child-process flow: local fixture page (sandbox) exports the
/// cookie jar over IPC, written to the CookieStore. Outcome is printed without
/// cookie values. Real Google login stays a G2 manual check.
fn run_login_flow(data_dir: &std::path::Path) -> anyhow::Result<()> {
    use std::sync::Arc;
    let store = Arc::new(pearl_ytm_auth::LinuxCookieStore::new(data_dir));
    let opts = pearl_ytm_auth::login_window::LoginOptions::default();
    match pearl_ytm_auth::login_window::run_login_window(store, opts) {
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
    let process_start = Instant::now();
    let args = parse_args();
    if let Some(dir) = &args.data_dir {
        std::env::set_var("PEARL_DATA_DIR", dir);
    }
    let data_dir = pearl_core::paths::data_dir();
    // Standalone login window child-process mode: no instance lock, no DB, no
    // egui loop (avoids tao/eframe event-loop conflicts in the same process).
    if args.login_window {
        return run_login_flow(&data_dir);
    }
    // P3-B bridge child-process mode (stdio JSON protocol; main-thread wry).
    if args.bridge_fixture || args.bridge_url.is_some() {
        let relay = args
            .bridge_relay
            .ok_or_else(|| anyhow::anyhow!("--bridge-window needs --bridge-relay host:port"))?;
        let args_p = pearl_engine::bridge_process::BridgeArgs {
            url: args.bridge_url.clone(),
            fixture: args.bridge_fixture,
            relay_addr: relay
                .parse()
                .map_err(|_| anyhow::anyhow!("bad --bridge-relay address"))?,
            visible: args.bridge_visible,
        };
        return pearl_engine::bridge_process::run_bridge_process(&args_p);
    }
    let boot = boot::boot(data_dir);
    if boot.instance_lock.is_none() {
        println!("{}", t(Key::SecondInstanceExit));
        return Ok(());
    }
    if let Some(err) = &boot.proxy_config_error {
        log::warn!("proxy config warning: {err}");
    }
    let ui = PearlUi::new(boot, process_start);
    let started = Instant::now();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(Tokens::WINDOW_DEFAULT)
            .with_min_inner_size(Tokens::WINDOW_MIN)
            .with_title(t(Key::AppTitle)),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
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
        bridge_url: None,
        bridge_fixture: false,
        bridge_relay: None,
        bridge_visible: false,
        theme: args.theme.clone(),
        glass: args.glass.clone(),
        demo: args.demo.clone(),
        open_help: args.open_help,
        lang: args.lang.clone(),
    };
    let res = eframe::run_native(
        t(Key::AppTitle),
        options,
        Box::new(move |cc| Ok(Box::new(ShellApp::new(cc, ui, &args_clone, started)))),
    );
    if let Err(e) = res {
        log::error!("eframe run failed: {e}");
        eprintln!("Pearl failed to start UI: {e}");
        std::process::exit(1);
    }
    Ok(())
}
