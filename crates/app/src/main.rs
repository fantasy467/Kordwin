//! Pearl desktop shell entry point (P1-A/B/C skeleton, Round 1).

mod boot;
mod shell;

use boot::Boot;
use eframe::egui;
use pearl_core::state::NetworkState;
use pearl_ui_kit::i18n::{t, Key};
use pearl_ui_kit::tokens::{apply_style, Tokens};
use pearl_ui_kit::widgets::{placeholder_page, status_capsule};
use shell::{Route, SettingsTab, ShellState};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default, Debug)]
struct Args {
    shot: Option<PathBuf>,
    shot_delay_ms: Option<u64>,
    auto_close_ms: Option<u64>,
    data_dir: Option<PathBuf>,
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
            _ => {}
        }
    }
    args
}

struct ShellApp {
    state: ShellState,
    network: NetworkState,
    boot: Boot,
    search_text: String,
    started: Instant,
    shot_path: Option<PathBuf>,
    shot_delay: Duration,
    shot_requested: bool,
    shot_saved: bool,
    shot_error: Option<String>,
    auto_close: Option<Duration>,
    _runtime: Option<pearl_proxy::runtime::ProxyRuntime>,
}

impl ShellApp {
    fn new(cc: &eframe::CreationContext<'_>, boot: Boot, args: &Args) -> Self {
        pearl_ui_kit::fonts::install_cjk_font(&cc.egui_ctx);
        apply_style(&cc.egui_ctx);
        let runtime = pearl_proxy::runtime::ProxyRuntime::new(2).ok();
        Self {
            state: ShellState::default(),
            network: NetworkState::local(pearl_core::state::StatusReason::NotProbed),
            boot,
            search_text: String::new(),
            started: Instant::now(),
            shot_path: args.shot.clone(),
            shot_delay: Duration::from_millis(args.shot_delay_ms.unwrap_or(1400)),
            shot_requested: false,
            shot_saved: false,
            shot_error: None,
            auto_close: args.auto_close_ms.map(Duration::from_millis),
            _runtime: runtime,
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("pearl_top")
            .exact_height(56.0)
            .frame(
                egui::Frame::new()
                    .fill(Tokens::SURFACE)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new(t(Key::AppTitle))
                            .size(20.0)
                            .strong()
                            .color(Tokens::TEXT),
                    );
                    ui.add_space(16.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_text)
                            .id(egui::Id::new("pearl_search_box"))
                            .hint_text(t(Key::SearchPlaceholder))
                            .desired_width(380.0),
                    );
                    if self.state.take_search_focus() {
                        resp.request_focus();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let capsule = status_capsule(ui, &self.network);
                        if capsule.clicked() {
                            self.state.on_status_capsule_click();
                        }
                    });
                });
            });
    }

    fn side_bar(&mut self, ctx: &egui::Context) {
        let width = if self.state.sidebar_collapsed {
            Tokens::SIDEBAR_COLLAPSED
        } else {
            Tokens::SIDEBAR_WIDTH
        };
        egui::SidePanel::left("pearl_nav")
            .resizable(false)
            .exact_width(width)
            .frame(
                egui::Frame::new()
                    .fill(Tokens::SURFACE)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    if self.state.sidebar_collapsed {
                        ui.label(
                            egui::RichText::new("P")
                                .size(20.0)
                                .strong()
                                .color(Tokens::ACCENT),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(t(Key::AppTitle))
                                .size(18.0)
                                .strong()
                                .color(Tokens::TEXT),
                        );
                        ui.add_space(6.0);
                    }
                    let routes = [
                        Route::Home,
                        Route::Explore,
                        Route::Library,
                        Route::Search,
                        Route::Settings(SettingsTab::Account),
                    ];
                    for r in routes {
                        let selected = match (self.state.route(), r) {
                            (Route::Settings(_), Route::Settings(_)) => true,
                            (a, b) => a == b,
                        };
                        let label = if self.state.sidebar_collapsed {
                            t(r.nav_label_key())
                                .chars()
                                .next()
                                .unwrap_or('?')
                                .to_string()
                        } else {
                            t(r.nav_label_key()).to_string()
                        };
                        let resp = ui.add_sized(
                            [ui.available_width(), 32.0],
                            egui::Button::new(egui::RichText::new(label).color(if selected {
                                Tokens::TEXT
                            } else {
                                Tokens::TEXT_SECONDARY
                            }))
                            .fill(if selected {
                                Tokens::OVERLAY
                            } else {
                                Tokens::SURFACE
                            })
                            .corner_radius(10),
                        );
                        if resp.clicked() {
                            match r {
                                Route::Settings(_) => {
                                    self.state.navigate(Route::Settings(SettingsTab::Account))
                                }
                                other => self.state.navigate(other),
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                        let toggle = if self.state.sidebar_collapsed {
                            t(Key::SidebarExpand)
                        } else {
                            t(Key::SidebarCollapse)
                        };
                        if ui.button(toggle).clicked() {
                            self.state.toggle_sidebar();
                        }
                        ui.label(
                            egui::RichText::new("v0.1.0 · P1")
                                .size(11.0)
                                .color(Tokens::TEXT_SECONDARY),
                        );
                    });
                });
            });
    }

    fn bottom_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("pearl_playback")
            .exact_height(Tokens::BOTTOM_BAR_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(Tokens::OVERLAY)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                    ))
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new("  ")
                            .size(40.0)
                            .background_color(Tokens::SURFACE),
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(t(Key::PlaybackPlaceholder)).color(Tokens::TEXT),
                        );
                        ui.label(
                            egui::RichText::new("— / —")
                                .size(12.0)
                                .color(Tokens::TEXT_SECONDARY),
                        );
                    });
                });
            });
    }

    fn central(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Tokens::BACKGROUND)
                    .inner_margin(egui::Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                if self.boot.store_error.is_some() {
                    egui::Frame::new()
                        .fill(Tokens::WARNING.linear_multiply(0.15))
                        .corner_radius(10)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(t(Key::StoreErrorBanner))
                                    .color(Tokens::WARNING),
                            );
                        });
                    ui.add_space(8.0);
                }
                match self.state.route() {
                    Route::Home => {
                        placeholder_page(ui, t(Key::PageHomeTitle), t(Key::PageHomeBody))
                    }
                    Route::Explore => {
                        placeholder_page(ui, t(Key::PageExploreTitle), t(Key::PageExploreBody))
                    }
                    Route::Library => {
                        placeholder_page(ui, t(Key::PageLibraryTitle), t(Key::PageLibraryBody))
                    }
                    Route::Search => {
                        placeholder_page(ui, t(Key::PageSearchTitle), t(Key::PageSearchBody))
                    }
                    Route::Settings(tab) => {
                        ui.heading(t(Key::SettingsTitle));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            for t_ in SettingsTab::ALL {
                                if ui.selectable_label(tab == t_, t(t_.label_key())).clicked() {
                                    self.state.navigate(Route::Settings(t_));
                                }
                            }
                        });
                        ui.add_space(10.0);
                        let body = if tab == SettingsTab::Network {
                            t(Key::SettingsNetworkPlaceholder)
                        } else if tab == SettingsTab::About {
                            "Pearl 0.1.0 · P1 骨架 · MIT"
                        } else {
                            t(Key::SettingsPlaceholder)
                        };
                        pearl_ui_kit::widgets::surface_frame().show(ui, |ui| {
                            ui.set_min_width(ui.available_width().min(640.0));
                            ui.label(egui::RichText::new(body).color(Tokens::TEXT_SECONDARY));
                        });
                    }
                }
            });
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();
        let (mut ctrl_k, mut ctrl_comma, mut back, mut forward) = (false, false, false, false);
        ctx.input_mut(|i| {
            ctrl_k = i.consume_key(egui::Modifiers::COMMAND, egui::Key::K);
            ctrl_comma = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma);
            back = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft);
            forward = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight);
            if !wants_kb && i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) {
                back = true;
            }
        });
        if ctrl_k {
            self.state.on_ctrl_k();
        }
        if ctrl_comma {
            self.state.on_ctrl_comma();
        }
        if back {
            self.state.back();
        }
        if forward {
            self.state.forward();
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
        let elapsed = self.started.elapsed();
        if !self.shot_requested && elapsed >= self.shot_delay {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.shot_requested = true;
        }
    }
}

impl eframe::App for ShellApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_shortcuts(ctx);
        self.top_bar(ctx);
        self.side_bar(ctx);
        self.bottom_bar(ctx);
        self.central(ctx);
        self.handle_screenshot(ctx);

        let elapsed = self.started.elapsed();
        let should_close = if self.shot_path.is_some() {
            self.shot_saved || self.shot_error.is_some() || elapsed > Duration::from_secs(15)
        } else if let Some(limit) = self.auto_close {
            elapsed >= limit
        } else {
            ctx.input(|i| i.viewport().close_requested())
        };
        if should_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(50));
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
    };
    let res = eframe::run_native(
        t(Key::AppTitle),
        options,
        Box::new(move |cc| Ok(Box::new(ShellApp::new(cc, boot, &args_clone)))),
    );
    if let Err(e) = res {
        log::error!("eframe run failed: {e}");
        eprintln!("Pearl failed to start UI: {e}");
        std::process::exit(1);
    }
    Ok(())
}
