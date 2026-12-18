//! Pearl desktop entry point (P1 Round 2: shell + network settings + welcome + perf hooks).

use eframe::egui;
use pearl_app::boot;
use pearl_app::shell::{Route, SettingsTab};
use pearl_app::ui::PearlUi;
use pearl_ui_kit::i18n::{t, Key};
use pearl_ui_kit::tokens::{apply_style, Tokens};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default, Debug)]
struct Args {
    shot: Option<PathBuf>,
    shot_delay_ms: Option<u64>,
    auto_close_ms: Option<u64>,
    data_dir: Option<PathBuf>,
    screen: Option<String>,
    perf_report: Option<PathBuf>,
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
            "--perf-report" => args.perf_report = it.next().map(PathBuf::from),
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
        apply_style(&cc.egui_ctx);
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
        if self.perf_written {
            return;
        }
        let (Some(t_first), Some(t_inter)) = (self.ui.t_first_frame_ms, self.ui.t_interactive_ms)
        else {
            return;
        };
        let text = format!(
            "t_first_frame_ms={:.2}\nt_interactive_ms={:.2}\nt_db_open_ms={:.2}\nt_proxy_init_ms={:.2}\n",
            t_first, t_inter, self.ui.t_db_open_ms, self.ui.t_proxy_init_ms
        );
        if std::env::var("PEARL_PERF").ok().as_deref() == Some("1") {
            eprint!("{text}");
        }
        if let Some(path) = &self.perf_path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, text);
        }
        self.perf_written = true;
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
        if should_close {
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

fn main() -> anyhow::Result<()> {
    let process_start = Instant::now();
    let args = parse_args();
    if let Some(dir) = &args.data_dir {
        std::env::set_var("PEARL_DATA_DIR", dir);
    }
    let data_dir = pearl_core::paths::data_dir();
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
        perf_report: args.perf_report.clone(),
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
