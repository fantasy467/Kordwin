use crate::boot::{Boot, WELCOME_DONE_KEY};
use crate::form::{FieldError, FormField, ManualKind, NetworkForm};
use crate::shell::{Route, SettingsTab, ShellState};
use eframe::egui;
use pearl_core::cred::CredStore;
use pearl_core::state::{NetworkState, NetworkStatus, StatusReason};
use pearl_proxy::{
    DiagnosisReport, Egress, EgressManager, ProxyConfig, ProxyConfigDoc, ProxyMode, RuleAction,
};
use pearl_store::Store;
use pearl_ui_kit::i18n::{state_tip, status_label, t, Key};
use pearl_ui_kit::tokens::Tokens;
use pearl_ui_kit::widgets::{placeholder_page, status_capsule, surface_frame};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

enum BgMsg {
    Saved(Result<ProxyConfig, String>),
    Diagnostics(DiagnosisReport),
}

/// All UI state and drawing for Pearl (P1 Round 2). Used by the eframe shell and by
/// egui_kittest interaction tests.
pub struct PearlUi {
    pub state: ShellState,
    pub network: NetworkState,
    pub form: NetworkForm,
    pub current_config: ProxyConfig,
    pub diagnostics: Option<DiagnosisReport>,
    pub copied_hint: bool,
    pub show_welcome: bool,
    pub store_error: Option<String>,
    pub save_status: Option<String>,
    pub pending_save: bool,
    pub pending_probe: bool,
    pub frames: u64,
    pub last_probe_frames: Option<u64>,
    pub last_probe_ms: Option<u128>,
    pub search_text: String,
    pub store: Option<Arc<Store>>,
    pub creds: Arc<dyn CredStore>,
    pub manager: Arc<EgressManager>,
    pub runtime: Option<pearl_proxy::runtime::ProxyRuntime>,
    handle: Option<tokio::runtime::Handle>,
    tx: Sender<BgMsg>,
    rx: Receiver<BgMsg>,
    probe_frames_start: Option<u64>,
    probe_started_at: Option<Instant>,
    pub data_dir: PathBuf,
    pub log_path: Option<PathBuf>,
    pub t_db_open_ms: f64,
    pub t_proxy_init_ms: f64,
    pub t_first_frame_ms: Option<f64>,
    pub t_interactive_ms: Option<f64>,
    process_start: Instant,
}

impl PearlUi {
    pub fn new(boot: Boot, process_start: Instant) -> Self {
        let creds: Arc<dyn CredStore> =
            Arc::from(pearl_platform_win::default_cred_store(&boot.data_dir));
        let runtime = pearl_proxy::runtime::ProxyRuntime::new(2).ok();
        let handle = runtime.as_ref().map(|r| r.handle());
        let system = pearl_platform_win::system_proxy_snapshot();

        let t_proxy = Instant::now();
        let initial_cfg = boot.proxy_doc.proxy.clone();
        let egress = Egress::build(initial_cfg.clone(), creds.as_ref(), system.clone(), 1)
            .unwrap_or_else(|e| {
                log::warn!("initial egress build failed ({e}); falling back to direct");
                Egress::build(ProxyConfig::default(), creds.as_ref(), system.clone(), 1)
                    .expect("direct egress must build")
            });
        let manager = Arc::new(EgressManager::new(egress, system));
        if initial_cfg.mode != ProxyMode::Direct {
            if let Some(h) = &handle {
                let _guard = h.enter();
                if let Err(e) = manager.apply(initial_cfg.clone(), creds.as_ref()) {
                    log::warn!("initial proxy apply failed: {e}");
                } else {
                    manager.set_state(NetworkState::local(StatusReason::NotProbed));
                }
            }
        }
        let t_proxy_init_ms = t_proxy.elapsed().as_secs_f64() * 1000.0;
        let form = NetworkForm::from_config(&initial_cfg, creds.as_ref());
        let (tx, rx) = mpsc::channel();
        let show_welcome = !boot.welcome_done;
        Self {
            state: ShellState::default(),
            network: NetworkState::local(StatusReason::NotProbed),
            form,
            current_config: initial_cfg,
            diagnostics: None,
            copied_hint: false,
            show_welcome,
            store_error: boot.store_error.clone(),
            save_status: None,
            pending_save: false,
            pending_probe: false,
            frames: 0,
            last_probe_frames: None,
            last_probe_ms: None,
            search_text: String::new(),
            store: boot.store.clone(),
            creds,
            manager,
            runtime,
            handle,
            tx,
            rx,
            probe_frames_start: None,
            probe_started_at: None,
            data_dir: boot.data_dir,
            log_path: boot.log_path,
            t_db_open_ms: boot.t_db_open_ms,
            t_proxy_init_ms,
            t_first_frame_ms: None,
            t_interactive_ms: None,
            process_start,
        }
    }

    pub fn handle(&self) -> Option<tokio::runtime::Handle> {
        self.handle.clone()
    }

    fn persist_welcome_done(&self) {
        let Some(store) = self.store.clone() else {
            return;
        };
        if let Some(h) = &self.handle {
            h.spawn_blocking(move || {
                let _ = store.set(WELCOME_DONE_KEY, "1");
            });
        }
    }

    fn start_probe_only(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.pending_probe = true;
        self.probe_started_at = Some(Instant::now());
        self.probe_frames_start = Some(self.frames);
        self.network = NetworkState::probing();
        self.manager.set_state(NetworkState::probing());
        let manager = self.manager.clone();
        let tx = self.tx.clone();
        let timeout = self.current_config.timeout_ms;
        handle.spawn(async move {
            let report = manager.run_diagnostics(timeout).await;
            let _ = tx.send(BgMsg::Diagnostics(report));
        });
    }

    fn spawn_save(&mut self) {
        let errs = self.form.validate();
        if !errs.is_empty() {
            self.form.errors = errs;
            self.save_status = None;
            return;
        }
        let Some(store) = self.store.clone() else {
            self.form.errors = vec![FieldError::new(FormField::General, t(Key::ErrNoStore))];
            return;
        };
        let Some(handle) = self.handle.clone() else {
            self.form.errors = vec![FieldError::new(FormField::General, t(Key::ErrSaveFailed))];
            return;
        };
        self.form.errors.clear();
        self.save_status = None;
        self.pending_save = true;
        self.pending_probe = true;
        self.probe_started_at = Some(Instant::now());
        self.probe_frames_start = Some(self.frames);
        self.network = NetworkState::probing();
        self.manager.set_state(NetworkState::probing());

        let form = self.form.clone();
        let creds = self.creds.clone();
        let manager = self.manager.clone();
        let tx = self.tx.clone();
        let existing_auth = self.current_config.auth.clone();
        let h2 = handle.clone();
        let mgr_block = manager.clone();
        handle.spawn(async move {
            let join = tokio::task::spawn_blocking(move || -> Result<ProxyConfig, String> {
                let _guard = h2.enter();
                let cfg = form
                    .build_config(existing_auth, creds.as_ref())
                    .map_err(|e| e.message)?;
                let doc = ProxyConfigDoc::new(cfg.clone());
                let json = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
                store
                    .set(crate::boot::PROXY_CONFIG_KEY, &json)
                    .map_err(|e| format!("{e:#}"))?;
                log::info!("proxy config saved: {}", cfg.redacted_summary());
                mgr_block
                    .apply(cfg.clone(), creds.as_ref())
                    .map_err(|e| format!("{e:#}"))?;
                Ok(cfg)
            });
            match join.await {
                Ok(Ok(cfg)) => {
                    let timeout = cfg.timeout_ms;
                    let _ = tx.send(BgMsg::Saved(Ok(cfg)));
                    let report = manager.run_diagnostics(timeout).await;
                    let _ = tx.send(BgMsg::Diagnostics(report));
                }
                Ok(Err(e)) => {
                    let _ = tx.send(BgMsg::Saved(Err(e)));
                }
                Err(e) => {
                    let _ = tx.send(BgMsg::Saved(Err(format!("后台任务失败: {e}"))));
                }
            }
        });
    }

    fn spawn_retest(&mut self) {
        if self.pending_probe {
            return;
        }
        self.save_status = None;
        self.start_probe_only();
    }

    /// Drain background results (called at the start of every UI frame).
    pub fn poll_background(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMsg::Saved(Ok(cfg)) => {
                    self.pending_save = false;
                    self.current_config = cfg;
                    let preserve_rules = self.form.rules.clone();
                    self.form = NetworkForm::from_config(&self.current_config, self.creds.as_ref());
                    if preserve_rules == self.current_config.rules {
                        self.form.rules = preserve_rules;
                    }
                    self.form.errors.clear();
                    self.save_status = Some(t(Key::SaveOk).to_string());
                    self.network = self.manager.state();
                }
                BgMsg::Saved(Err(e)) => {
                    self.pending_save = false;
                    self.pending_probe = false;
                    let msg = format!("{}{}", t(Key::SaveFailedPrefix), e);
                    self.form.errors = vec![FieldError::new(FormField::General, msg.clone())];
                    self.save_status = Some(msg);
                    self.network = self.manager.state();
                }
                BgMsg::Diagnostics(rep) => {
                    self.pending_probe = false;
                    self.last_probe_frames = self
                        .probe_frames_start
                        .map(|s| self.frames.saturating_sub(s));
                    self.last_probe_ms = self
                        .probe_started_at
                        .take()
                        .map(|t0| t0.elapsed().as_millis());
                    self.network = self.manager.state();
                    if self.network.status == NetworkStatus::Online {
                        self.show_welcome = false;
                    }
                    self.diagnostics = Some(rep);
                    self.copied_hint = false;
                }
            }
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        self.poll_background();
        if self.t_first_frame_ms.is_none() {
            self.t_first_frame_ms = Some(self.process_start.elapsed().as_secs_f64() * 1000.0);
        }
        self.handle_shortcuts(ctx);
        self.top_bar(ctx);
        self.side_bar(ctx);
        self.bottom_bar(ctx);
        self.central(ctx);
        if self.t_interactive_ms.is_none() {
            self.t_interactive_ms = Some(self.process_start.elapsed().as_secs_f64() * 1000.0);
        }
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
                                    self.state.navigate(Route::Settings(SettingsTab::Network))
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
                if self.store_error.is_some() {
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
                if self.state.route() == Route::Home && self.show_welcome {
                    self.welcome_page(ui);
                } else {
                    match self.state.route() {
                        Route::Home => {
                            ui.heading(t(Key::PageHomeTitle));
                            ui.add_space(12.0);
                            surface_frame().show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(t(Key::HomeEmptyCache))
                                        .color(Tokens::TEXT_SECONDARY),
                                );
                            });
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
                        Route::Settings(tab) => self.settings_page(ui, tab),
                    }
                }
            });
    }

    fn welcome_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(24.0);
        surface_frame().show(ui, |ui| {
            ui.set_min_width(560.0_f32.min(ui.available_width()));
            ui.heading(t(Key::WelcomeTitle));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(t(Key::WelcomeBody)).color(Tokens::TEXT_SECONDARY));
            ui.add_space(14.0);
            let mut action: Option<u8> = None;
            ui.horizontal(|ui| {
                if ui.button(t(Key::WelcomeRetry)).clicked() {
                    action = Some(0);
                }
                if ui.button(t(Key::WelcomeSetProxy)).clicked() {
                    action = Some(1);
                }
                if ui.button(t(Key::WelcomeBrowseCache)).clicked() {
                    action = Some(2);
                }
            });
            match action {
                Some(0) => self.start_probe_only(),
                Some(1) => {
                    self.show_welcome = false;
                    self.state.navigate(Route::Settings(SettingsTab::Network));
                    self.persist_welcome_done();
                }
                Some(2) => {
                    self.show_welcome = false;
                    self.state.navigate(Route::Home);
                    self.persist_welcome_done();
                }
                _ => {}
            }
        });
    }

    fn error_for(&self, field: FormField) -> Option<&str> {
        self.form
            .errors
            .iter()
            .find(|e| e.field == field)
            .map(|e| e.message.as_str())
    }

    fn settings_page(&mut self, ui: &mut egui::Ui, tab: SettingsTab) {
        ui.heading(t(Key::SettingsTitle));
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(140.0);
                for t_ in SettingsTab::ALL {
                    if ui.selectable_label(tab == t_, t(t_.label_key())).clicked() {
                        self.state.navigate(Route::Settings(t_));
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_min_width(600.0_f32.min(ui.available_width()));
                if tab == SettingsTab::Network {
                    self.network_page(ui);
                } else if tab == SettingsTab::About {
                    surface_frame().show(ui, |ui| {
                        ui.label("Pearl 0.1.0 · P1 · MIT");
                        ui.label(
                            egui::RichText::new(format!("数据目录：{}", self.data_dir.display()))
                                .color(Tokens::TEXT_SECONDARY),
                        );
                    });
                } else {
                    surface_frame().show(ui, |ui| {
                        ui.label(t(Key::SettingsPlaceholder));
                    });
                }
            });
        });
    }

    fn status_line_text(&self) -> String {
        let mut s = format!(
            "{}{}",
            t(Key::StatusLinePrefix),
            status_label(self.network.status)
        );
        match self.network.status {
            NetworkStatus::Probing => s.push_str(&format!(" · {}", t(Key::ProbingEllipsis))),
            NetworkStatus::Local if self.network.reason == StatusReason::NotProbed => {
                s = format!("{}{}", t(Key::StatusLinePrefix), t(Key::LocalWaiting));
            }
            _ => {}
        }
        if let Some(ip) = &self.network.egress_ip {
            if !ip.is_empty() {
                s.push_str(&format!(" · {}{}", t(Key::ExitIpPrefix), ip));
            }
        } else if self.network.status != NetworkStatus::Probing {
            s.push_str(&format!(" · {}", state_tip(&self.network)));
        }
        s
    }

    fn network_page(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new(self.status_line_text()).color(Tokens::TEXT_SECONDARY));
        ui.add_space(6.0);

        // Mode segment
        ui.horizontal(|ui| {
            for (m, key) in [
                (ProxyMode::Direct, Key::ModeDirect),
                (ProxyMode::System, Key::ModeSystem),
                (ProxyMode::Manual, Key::ModeManual),
            ] {
                if ui.selectable_label(self.form.mode == m, t(key)).clicked() {
                    self.form.mode = m;
                    self.form.errors.clear();
                }
            }
        });

        if self.form.mode == ProxyMode::Manual {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for k in ManualKind::ALL {
                    let lab = match k {
                        ManualKind::Socks5 => t(Key::ManualKindSocks5),
                        ManualKind::Http => t(Key::ManualKindHttp),
                        ManualKind::Https => t(Key::ManualKindHttps),
                    };
                    if ui.selectable_label(self.form.kind == k, lab).clicked() {
                        self.form.kind = k;
                        self.form.errors.clear();
                    }
                }
            });
            ui.horizontal(|ui| {
                let lab = ui.label(t(Key::FieldAddress));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.host)
                        .hint_text("127.0.0.1")
                        .desired_width(180.0),
                )
                .labelled_by(lab.id);
                let plab = ui.label(t(Key::FieldPort));
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.port)
                        .hint_text("1080")
                        .desired_width(70.0),
                )
                .labelled_by(plab.id);
            });
            if let Some(e) = self.error_for(FormField::Address) {
                ui.label(egui::RichText::new(e).color(Tokens::WARNING));
            }
            if let Some(e) = self.error_for(FormField::Port) {
                ui.label(egui::RichText::new(e).color(Tokens::WARNING));
            }
            ui.checkbox(&mut self.form.auth_on, t(Key::AuthToggle));
            if self.form.auth_on {
                ui.horizontal(|ui| {
                    let ulab = ui.label(t(Key::FieldUsername));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form.username)
                            .hint_text("user")
                            .desired_width(140.0),
                    )
                    .labelled_by(ulab.id);
                    let pwlab = ui.label(t(Key::FieldPassword));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form.password)
                            .password(true)
                            .desired_width(140.0),
                    )
                    .labelled_by(pwlab.id);
                });
                if self.form.has_saved_credential {
                    ui.label(
                        egui::RichText::new(t(Key::SavedCredHint))
                            .color(Tokens::SUCCESS)
                            .size(12.0),
                    );
                }
                if let Some(e) = self.error_for(FormField::Username) {
                    ui.label(egui::RichText::new(e).color(Tokens::WARNING));
                }
            }
        }

        if let Some(e) = self.error_for(FormField::General) {
            ui.label(egui::RichText::new(e).color(Tokens::WARNING));
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let save_btn = ui.add_enabled(
                !self.pending_save,
                egui::Button::new(egui::RichText::new(t(Key::BtnSaveApply)).strong()),
            );
            if save_btn.clicked() {
                self.spawn_save();
            }
            if ui.button(t(Key::BtnRetest)).clicked() {
                if self.pending_save {
                    // wait until save finishes
                } else {
                    self.spawn_retest();
                }
            }
            if let Some(st) = &self.save_status {
                let color = if st.starts_with(t(Key::SaveOk)) {
                    Tokens::SUCCESS
                } else {
                    Tokens::WARNING
                };
                ui.label(egui::RichText::new(st).color(color));
            }
        });

        ui.add_space(8.0);
        surface_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t(Key::DiagTitle)).strong());
                if self.diagnostics.is_some() {
                    if ui.button(t(Key::BtnCopyDiag)).clicked() {
                        if let Some(rep) = &self.diagnostics {
                            let text = rep.copy_text(&self.current_config);
                            ui.ctx().copy_text(text);
                        }
                        self.copied_hint = true;
                    }
                    if self.copied_hint {
                        ui.label(egui::RichText::new(t(Key::CopiedHint)).color(Tokens::SUCCESS));
                    }
                }
            });
            match &self.diagnostics {
                Some(rep) => {
                    for tgt in &rep.targets {
                        let status_word = if tgt.ok {
                            t(Key::DiagOk)
                        } else {
                            t(Key::DiagFail)
                        };
                        let code = tgt.failure.map(|f| f.code()).unwrap_or("ok");
                        ui.label(format!(
                            "{} · {} · {} · HTTP {} · {} ms",
                            tgt.name,
                            status_word,
                            code,
                            tgt.http_status
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| "-".into()),
                            tgt.total_ms
                        ));
                        ui.label(
                            egui::RichText::new(format!(
                                "  {}{}  {}{}",
                                t(Key::DiagReasonPrefix),
                                tgt.reason_zh,
                                t(Key::DiagSuggestPrefix),
                                tgt.suggestion_zh
                            ))
                            .size(12.0)
                            .color(Tokens::TEXT_SECONDARY),
                        );
                    }
                }
                None => {
                    ui.label(egui::RichText::new(t(Key::DiagEmpty)).color(Tokens::TEXT_SECONDARY));
                }
            }
        });

        ui.add_space(8.0);
        surface_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t(Key::RulesTitle)).strong());
                ui.label(
                    egui::RichText::new(t(Key::RulesDefaultNote)).color(Tokens::TEXT_SECONDARY),
                );
            });
            if self.form.has_direct_rule() {
                ui.label(
                    egui::RichText::new(t(Key::DirectRuleRisk))
                        .color(Tokens::WARNING)
                        .strong(),
                );
            }
            let mut remove_idx = None;
            for (i, rule) in self.form.rules.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(&rule.pattern);
                    let action = if rule.action == RuleAction::Direct {
                        t(Key::RuleDirect)
                    } else {
                        t(Key::RuleProxy)
                    };
                    ui.label(egui::RichText::new(action).color(Tokens::TEXT_SECONDARY));
                    if ui.small_button(t(Key::RuleDelete)).clicked() {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                self.form.rules.remove(i);
            }
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.form.rule_input)
                        .hint_text(t(Key::RulePatternHint))
                        .desired_width(180.0),
                );
                ui.selectable_value(
                    &mut self.form.rule_action,
                    RuleAction::Proxy,
                    t(Key::RuleProxy),
                );
                ui.selectable_value(
                    &mut self.form.rule_action,
                    RuleAction::Direct,
                    t(Key::RuleDirect),
                );
                if ui.button(t(Key::RuleAdd)).clicked() {
                    self.form.add_rule();
                }
            });
        });

        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(t(Key::NetworkBottomNote))
                .size(12.0)
                .color(Tokens::TEXT_SECONDARY),
        );
    }
}
