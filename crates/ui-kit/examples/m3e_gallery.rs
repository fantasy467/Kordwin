//! Kordwin M3E component gallery.
//!
//! Run with Xvfb for screenshots:
//! `cargo run -p kordwin-ui-kit --example m3e_gallery -- --mode dark --shot out/m3e-dark.png`
//! Modes: `dark` (DynamicDark), `light` (DynamicLight), `hc` (HighContrast),
//! optional `--reduced` overlay. Window is 1440×1180 logical px.

use eframe::egui;
use kordwin_ui_kit::color::tokens::{seed_rgb, SEED_PRESETS};
use kordwin_ui_kit::color::ColorRoles;
use kordwin_ui_kit::components::button::{card, expressive_button, icon_button, ButtonKind};
use kordwin_ui_kit::components::button_group::button_group;
use kordwin_ui_kit::components::fab::{fab_menu_in, toggle_fab, FabAction};
use kordwin_ui_kit::components::floating_toolbar::floating_toolbar;
use kordwin_ui_kit::components::icons::{paint_icon, Icon};
use kordwin_ui_kit::components::loading::loading_indicator;
use kordwin_ui_kit::components::nav::{navigation_rail, NavItem};
use kordwin_ui_kit::components::split_button::{split_button, SplitButtonAction};
use kordwin_ui_kit::components::wavy_progress::wavy_progress;
use kordwin_ui_kit::shape::{paint_morph_shape, paint_shape, Corners, ShapeKind};
use kordwin_ui_kit::theme::{
    min_contrast_ratio, roles_ctx, set_seed_color, set_theme, theme_state, ThemeId, ThemeState,
};
use kordwin_ui_kit::typography::{font_id, paint_text, TypeRole};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct GalleryApp {
    nav: usize,
    quality: usize,
    split_open: bool,
    fab_open: bool,
    fab_toggle: bool,
    playing: bool,
    progress: f32,
    volume: f32,
    selected_card: usize,
    seed_idx: usize,
    started: Instant,
    shot_path: Option<PathBuf>,
    shot_delay: Duration,
    shot_requested: bool,
}

impl GalleryApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        state: ThemeState,
        seed_idx: usize,
        shot_path: Option<PathBuf>,
        shot_delay: Duration,
    ) -> Self {
        kordwin_ui_kit::fonts::install_fonts(&cc.egui_ctx);
        set_theme(&cc.egui_ctx, state);
        set_seed_color(&cc.egui_ctx, seed_rgb(SEED_PRESETS[seed_idx].1));
        Self {
            nav: 0,
            quality: 0,
            split_open: false,
            fab_open: true,
            fab_toggle: true,
            playing: !state.reduced_motion,
            progress: 0.42,
            volume: 0.65,
            selected_card: 1,
            seed_idx,
            started: Instant::now(),
            shot_path,
            shot_delay,
            shot_requested: false,
        }
    }
}

fn section_title(ui: &egui::Ui, roles: &ColorRoles, title: &str, meta: &str) {
    let origin = ui.max_rect().min;
    paint_text(
        ui.painter(),
        origin,
        title,
        TypeRole::TitleLarge,
        true,
        roles.on_surface,
    );
    let w = ui
        .painter()
        .layout_no_wrap(
            title.to_owned(),
            font_id(TypeRole::TitleLarge, true),
            roles.on_surface,
        )
        .size()
        .x;
    paint_text(
        ui.painter(),
        origin + egui::vec2(w + 12.0, 6.0),
        meta,
        TypeRole::LabelSmall,
        false,
        roles.on_surface_variant,
    );
}

fn swatch(
    painter: &egui::Painter,
    rect: egui::Rect,
    color: egui::Color32,
    shape: ShapeKind,
    ppp: f32,
) {
    paint_shape(painter, rect, shape, color, egui::Stroke::NONE, ppp);
}

fn child_at(ui: &mut egui::Ui, rect: egui::Rect) -> egui::Ui {
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    )
}

fn card_at(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    selected: bool,
    reduced: bool,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    card(&mut child, id, rect.size(), selected, reduced, add)
}

impl eframe::App for GalleryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let roles = roles_ctx(ctx);
        let state = theme_state(ctx);
        let reduced = state.reduced_motion;
        let ppp = ctx.pixels_per_point();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(roles.surface))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                ui.painter().rect_filled(screen, 0.0, roles.surface);
                let rail_rect =
                    egui::Rect::from_min_size(screen.min, egui::vec2(108.0, screen.height()));
                let content_rect =
                    egui::Rect::from_min_max(egui::pos2(rail_rect.max.x, screen.min.y), screen.max);
                ui.painter()
                    .rect_filled(rail_rect, 0.0, roles.surface_container_low);
                ui.painter()
                    .rect_filled(content_rect, 0.0, roles.surface_container);

                // Wide navigation rail.
                let mut rail_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rail_rect.shrink2(egui::vec2(6.0, 14.0)))
                        .layout(egui::Layout::top_down(egui::Align::Center)),
                );
                paint_text(
                    rail_ui.painter(),
                    egui::pos2(rail_rect.center().x - 24.0, 16.0),
                    "Kordwin",
                    TypeRole::LabelMedium,
                    true,
                    roles.primary,
                );
                rail_ui.add_space(28.0);
                let items = [
                    NavItem {
                        icon: Icon::Home,
                        label: "首页",
                    },
                    NavItem {
                        icon: Icon::Explore,
                        label: "探索",
                    },
                    NavItem {
                        icon: Icon::Library,
                        label: "曲库",
                    },
                    NavItem {
                        icon: Icon::Search,
                        label: "搜索",
                    },
                    NavItem {
                        icon: Icon::Settings,
                        label: "设置",
                    },
                ];
                navigation_rail(
                    &mut rail_ui,
                    egui::Id::new("gallery_rail"),
                    &mut self.nav,
                    &items,
                    96.0,
                    reduced,
                );

                let x0 = content_rect.min.x + 28.0;
                let w = content_rect.width() - 56.0;
                let y0 = 18.0;

                // Header.
                paint_text(
                    ui.painter(),
                    egui::pos2(x0, y0),
                    "Material 3 Expressive",
                    TypeRole::DisplayMedium,
                    true,
                    roles.on_surface,
                );
                paint_text(
                    ui.painter(),
                    egui::pos2(x0, y0 + 60.0),
                    "Kordwin · egui 0.31 · wgpu · 动态色彩 · 弹簧物理 · 纯 Tonal 分层",
                    TypeRole::BodyLarge,
                    false,
                    roles.on_surface_variant,
                );
                let controls_rect = egui::Rect::from_min_size(
                    egui::pos2(x0 + w - 610.0, y0 + 4.0),
                    egui::vec2(610.0, 50.0),
                );
                let mut header_ui = child_at(ui, controls_rect);
                header_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (id, label) in [
                        (ThemeId::HighContrast, "高对比"),
                        (ThemeId::DynamicLight, "亮色"),
                        (ThemeId::DynamicDark, "暗色"),
                    ] {
                        let mut st = state;
                        st.id = id;
                        let resp = expressive_button(
                            ui,
                            egui::Id::new(("g_theme", label)),
                            label,
                            None,
                            if state.id == id {
                                ButtonKind::Filled
                            } else {
                                ButtonKind::Tonal
                            },
                            state.id == id,
                            true,
                            reduced,
                        );
                        if resp.clicked() {
                            set_theme(ui.ctx(), st);
                        }
                    }
                    let mut rm_state = state;
                    rm_state.reduced_motion = !state.reduced_motion;
                    let resp = expressive_button(
                        ui,
                        egui::Id::new("g_reduced"),
                        if reduced {
                            "减少动态：开"
                        } else {
                            "减少动态：关"
                        },
                        None,
                        if reduced {
                            ButtonKind::Filled
                        } else {
                            ButtonKind::Outlined
                        },
                        reduced,
                        true,
                        reduced,
                    );
                    if resp.clicked() {
                        set_theme(ui.ctx(), rm_state);
                    }
                });

                // ---- Row 1: Dynamic color palette ----
                let palette_rect =
                    egui::Rect::from_min_size(egui::pos2(x0, 110.0), egui::vec2(w, 184.0));
                card_at(
                    ui,
                    palette_rect,
                    egui::Id::new("card_palette"),
                    false,
                    reduced,
                    |ui| {
                        let r = roles_ctx(ui.ctx());
                        let origin = ui.max_rect().min;
                        section_title(
                            ui,
                            &r,
                            "Dynamic Color · HCT 调色板",
                            &format!(
                                "seed={} · min_contrast={:.2}:1",
                                SEED_PRESETS[self.seed_idx].0,
                                min_contrast_ratio(&r)
                            ),
                        );
                        let p = ui.painter().clone();
                        let sw = [
                            ("primary", r.primary),
                            ("primary_ctr", r.primary_container),
                            ("secondary", r.secondary),
                            ("secondary_ctr", r.secondary_container),
                            ("tertiary", r.tertiary),
                            ("tertiary_ctr", r.tertiary_container),
                            ("surface_low", r.surface_container_low),
                            ("surface", r.surface_container),
                            ("surface_high", r.surface_container_high),
                            ("surface_highest", r.surface_container_highest),
                        ];
                        for (i, (name, col)) in sw.iter().enumerate() {
                            let rect = egui::Rect::from_min_size(
                                origin + egui::vec2(i as f32 * 116.0, 36.0),
                                egui::vec2(104.0, 44.0),
                            );
                            let kind = match i % 4 {
                                0 => ShapeKind::Squircle,
                                1 => ShapeKind::Capsule,
                                2 => ShapeKind::RoundedRect(14.0),
                                _ => ShapeKind::Badge {
                                    sides: 6,
                                    rotation: 0.25,
                                },
                            };
                            swatch(&p, rect, *col, kind, ppp);
                            paint_text(
                                &p,
                                rect.min + egui::vec2(0.0, 48.0),
                                name,
                                TypeRole::LabelSmall,
                                false,
                                r.on_surface_variant,
                            );
                        }
                        let seed_rect = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, 102.0),
                            egui::vec2(680.0, 46.0),
                        );
                        let mut seed_ui = child_at(ui, seed_rect);
                        for (i, (name, rgb)) in SEED_PRESETS.iter().enumerate() {
                            let sel = i == self.seed_idx;
                            let resp = expressive_button(
                                &mut seed_ui,
                                egui::Id::new(("seed", i)),
                                name,
                                None,
                                if sel {
                                    ButtonKind::Filled
                                } else {
                                    ButtonKind::Tonal
                                },
                                sel,
                                true,
                                reduced,
                            );
                            if resp.clicked() {
                                self.seed_idx = i;
                                set_seed_color(ui.ctx(), seed_rgb(*rgb));
                            }
                        }
                        let report = format!(
                            "关键 on_* 对比度 ≥ 4.5:1 · min {:.2}:1",
                            min_contrast_ratio(&r)
                        );
                        paint_text(
                            &p,
                            origin + egui::vec2(710.0, 116.0),
                            &report,
                            TypeRole::LabelSmall,
                            false,
                            r.on_surface_variant,
                        );
                    },
                );

                // ---- Row 2: Typography + Shape library ----
                let row2_y = 306.0;
                let half_w = (w - 14.0) * 0.5;
                card_at(
                    ui,
                    egui::Rect::from_min_size(egui::pos2(x0, row2_y), egui::vec2(half_w, 236.0)),
                    egui::Id::new("card_typo"),
                    false,
                    reduced,
                    |ui| {
                        let r = roles_ctx(ui.ctx());
                        let origin = ui.max_rect().min;
                        section_title(
                            ui,
                            &r,
                            "Typography · 双字阶",
                            "Display / Headline / Title / Body / Label",
                        );
                        let p = ui.painter().clone();
                        paint_text(
                            &p,
                            origin + egui::vec2(0.0, 32.0),
                            "Kordwin 音乐",
                            TypeRole::DisplaySmall,
                            true,
                            r.on_surface,
                        );
                        paint_text(
                            &p,
                            origin + egui::vec2(0.0, 82.0),
                            "沉浸播放 · 歌词与队列",
                            TypeRole::HeadlineSmall,
                            true,
                            r.on_surface,
                        );
                        paint_text(
                            &p,
                            origin + egui::vec2(0.0, 120.0),
                            "标题 TitleLarge / 强调",
                            TypeRole::TitleLarge,
                            true,
                            r.primary,
                        );
                        paint_text(
                            &p,
                            origin + egui::vec2(0.0, 152.0),
                            "正文 BodyLarge：弹簧动画与清晰中文回退。",
                            TypeRole::BodyLarge,
                            false,
                            r.on_surface_variant,
                        );
                        paint_text(
                            &p,
                            origin + egui::vec2(0.0, 178.0),
                            "强调 BodyLarge Emphasized / 标签 LABEL",
                            TypeRole::BodyLarge,
                            true,
                            r.on_surface,
                        );
                    },
                );
                let shape_x = x0 + half_w + 14.0;
                let shape_rect = egui::Rect::from_min_size(
                    egui::pos2(shape_x, row2_y),
                    egui::vec2(half_w, 236.0),
                );
                card_at(
                    ui,
                    shape_rect,
                    egui::Id::new("card_shapes"),
                    false,
                    reduced,
                    |ui| {
                        let r = roles_ctx(ui.ctx());
                        let origin = ui.max_rect().min;
                        section_title(
                            ui,
                            &r,
                            "Shape Library",
                            "Capsule / Rounded / Squircle / Badge / Asymmetric",
                        );
                        let p = ui.painter().clone();
                        let shapes = [
                            (ShapeKind::Capsule, r.primary_container),
                            (ShapeKind::RoundedRect(18.0), r.secondary_container),
                            (ShapeKind::Squircle, r.tertiary_container),
                            (
                                ShapeKind::Badge {
                                    sides: 6,
                                    rotation: 0.2,
                                },
                                r.primary,
                            ),
                            (
                                ShapeKind::Asymmetric(Corners {
                                    tl: 30.0,
                                    tr: 6.0,
                                    br: 30.0,
                                    bl: 6.0,
                                }),
                                r.secondary,
                            ),
                        ];
                        for (i, (kind, col)) in shapes.iter().enumerate() {
                            let rect = egui::Rect::from_min_size(
                                origin + egui::vec2(i as f32 * 108.0, 34.0),
                                egui::vec2(92.0, 56.0),
                            );
                            swatch(&p, rect, *col, *kind, ppp);
                        }
                        for (i, (kind, col)) in shapes.iter().enumerate() {
                            let rect = egui::Rect::from_min_size(
                                origin + egui::vec2(i as f32 * 108.0, 100.0),
                                egui::vec2(92.0, 56.0),
                            );
                            paint_morph_shape(
                                &p,
                                rect,
                                *kind,
                                ShapeKind::Squircle,
                                0.72,
                                *col,
                                egui::Stroke::NONE,
                                ppp,
                            );
                        }
                        paint_text(
                            &p,
                            origin + egui::vec2(0.0, 168.0),
                            "Spatial Spring morph(t) · 像素对齐",
                            TypeRole::LabelSmall,
                            false,
                            r.on_surface_variant,
                        );
                    },
                );

                // ---- Row 3: Controls ----
                card_at(
                    ui,
                    egui::Rect::from_min_size(egui::pos2(x0, 554.0), egui::vec2(w, 282.0)),
                    egui::Id::new("card_controls"),
                    false,
                    reduced,
                    |ui| {
                        let r = roles_ctx(ui.ctx());
                        let origin = ui.max_rect().min;
                        section_title(
                            ui,
                            &r,
                            "Components · 按钮 / 联动组 / 拆分按钮 / 加载",
                            "Painter 矢量绘制 · 形状变形 · 状态层",
                        );
                        let row1 = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, 32.0),
                            egui::vec2(w - 36.0, 46.0),
                        );
                        let mut ui1 = child_at(ui, row1);
                        let _ = expressive_button(
                            &mut ui1,
                            egui::Id::new("btn_filled"),
                            "播放",
                            Some(Icon::Play),
                            ButtonKind::Filled,
                            false,
                            true,
                            reduced,
                        );
                        let _ = expressive_button(
                            &mut ui1,
                            egui::Id::new("btn_tonal"),
                            "收藏",
                            Some(Icon::Heart),
                            ButtonKind::Tonal,
                            false,
                            true,
                            reduced,
                        );
                        let _ = expressive_button(
                            &mut ui1,
                            egui::Id::new("btn_selected"),
                            "已选中",
                            Some(Icon::Check),
                            ButtonKind::Filled,
                            true,
                            true,
                            reduced,
                        );
                        let _ = expressive_button(
                            &mut ui1,
                            egui::Id::new("btn_outlined"),
                            "导入配置",
                            Some(Icon::Import),
                            ButtonKind::Outlined,
                            false,
                            true,
                            reduced,
                        );
                        let _ = expressive_button(
                            &mut ui1,
                            egui::Id::new("btn_text"),
                            "文本按钮",
                            None,
                            ButtonKind::Text,
                            false,
                            true,
                            reduced,
                        );
                        ui1.add_space(10.0);
                        let _ = icon_button(
                            &mut ui1,
                            egui::Id::new("ib_play"),
                            Icon::Play,
                            false,
                            true,
                            reduced,
                            46.0,
                        );
                        let _ = icon_button(
                            &mut ui1,
                            egui::Id::new("ib_heart"),
                            Icon::Heart,
                            true,
                            true,
                            reduced,
                            46.0,
                        );
                        let _ = icon_button(
                            &mut ui1,
                            egui::Id::new("ib_settings"),
                            Icon::Settings,
                            false,
                            true,
                            reduced,
                            46.0,
                        );

                        let row2 = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, 86.0),
                            egui::vec2(w - 36.0, 46.0),
                        );
                        let mut ui2 = child_at(ui, row2);
                        let mut quality = self.quality;
                        if button_group(
                            &mut ui2,
                            egui::Id::new("quality_group"),
                            &["标准", "高品", "无损"],
                            &mut quality,
                            reduced,
                        ) {
                            self.quality = quality;
                        }
                        ui2.add_space(14.0);
                        let action = split_button(
                            &mut ui2,
                            egui::Id::new("split_play"),
                            "播放全部",
                            &["加入队列", "随机播放", "下载"],
                            &mut self.split_open,
                            reduced,
                        );
                        if action == SplitButtonAction::Primary {
                            self.playing = true;
                        }
                        ui2.add_space(14.0);
                        ui2.vertical(|ui| {
                            ui.horizontal(|ui| {
                                loading_indicator(ui, egui::Id::new("load_a"), 44.0, reduced);
                                loading_indicator(ui, egui::Id::new("load_b"), 32.0, reduced);
                                ui.add_space(4.0);
                                paint_text(
                                    ui.painter(),
                                    ui.cursor().min + egui::vec2(0.0, 12.0),
                                    "多边形 Morph Loading（非圆环 Spinner）",
                                    TypeRole::LabelMedium,
                                    false,
                                    r.on_surface_variant,
                                );
                            });
                        });

                        let p = ui.painter().clone();
                        paint_text(
                        &p,
                        origin + egui::vec2(0.0, 140.0),
                        "Wavy Progress · 播放中（点击/拖拽/方向键可调，暂停时 Effect Spring 拉平）",
                        TypeRole::LabelMedium,
                        true,
                        r.on_surface_variant,
                    );
                        let wavy_rect = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, 158.0),
                            egui::vec2(780.0, 36.0),
                        );
                        let mut wavy_ui = child_at(ui, wavy_rect);
                        if let Some(v) = wavy_progress(
                            &mut wavy_ui,
                            egui::Id::new("gallery_wavy"),
                            self.progress,
                            self.playing,
                            reduced,
                            760.0,
                            Some(214.0),
                        ) {
                            self.progress = v;
                        }
                        let row3 = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, 200.0),
                            egui::vec2(w - 36.0, 46.0),
                        );
                        let mut ui3 = child_at(ui, row3);
                        let mut playing = self.playing;
                        let btn = expressive_button(
                            &mut ui3,
                            egui::Id::new("toggle_playing"),
                            if playing {
                                "暂停 / 拉平波形"
                            } else {
                                "播放 / 波形起伏"
                            },
                            Some(if playing { Icon::Pause } else { Icon::Play }),
                            ButtonKind::Filled,
                            false,
                            true,
                            reduced,
                        );
                        if btn.clicked() {
                            playing = !playing;
                            self.playing = playing;
                        }
                        ui3.add_space(12.0);
                        let _ = wavy_progress(
                            &mut ui3,
                            egui::Id::new("mini_volume"),
                            self.volume,
                            false,
                            true,
                            190.0,
                            None,
                        );
                    },
                );

                // ---- Row 4: Track cards + Toggle FAB / FAB Menu ----
                let row4_y = 848.0;
                let track_w = 386.0;
                let tracks = [
                    ("Neon Skyline", "Kordwin Sessions", "3:42"),
                    ("Glass Bloom", "Tonal Dreams", "4:08"),
                ];
                for (i, (title, artist, dur)) in tracks.iter().enumerate() {
                    let selected = self.selected_card == i;
                    let card_rect = egui::Rect::from_min_size(
                        egui::pos2(x0 + i as f32 * (track_w + 14.0), row4_y),
                        egui::vec2(track_w, 196.0),
                    );
                    let resp = card_at(
                        ui,
                        card_rect,
                        egui::Id::new(("track_card", i)),
                        selected,
                        reduced,
                        |ui| {
                            let r = roles_ctx(ui.ctx());
                            let origin = ui.max_rect().min;
                            let p = ui.painter().clone();
                            let art = egui::Rect::from_min_size(origin, egui::vec2(92.0, 92.0));
                            swatch(
                                &p,
                                art,
                                if selected {
                                    r.tertiary_container
                                } else {
                                    r.primary_container
                                },
                                ShapeKind::Squircle,
                                ppp,
                            );
                            paint_icon(
                                &p,
                                egui::Rect::from_center_size(art.center(), egui::vec2(38.0, 38.0)),
                                Icon::Play,
                                if selected {
                                    r.on_tertiary_container
                                } else {
                                    r.on_primary_container
                                },
                                2.4,
                            );
                            let tx = origin.x + 110.0;
                            paint_text(
                                &p,
                                egui::pos2(tx, origin.y + 8.0),
                                title,
                                TypeRole::TitleMedium,
                                true,
                                if selected {
                                    r.on_secondary_container
                                } else {
                                    r.on_surface
                                },
                            );
                            paint_text(
                                &p,
                                egui::pos2(tx, origin.y + 38.0),
                                artist,
                                TypeRole::BodyMedium,
                                false,
                                if selected {
                                    r.on_secondary_container
                                } else {
                                    r.on_surface_variant
                                },
                            );
                            paint_text(
                                &p,
                                egui::pos2(tx, origin.y + 66.0),
                                dur,
                                TypeRole::LabelSmall,
                                false,
                                if selected {
                                    r.on_secondary_container
                                } else {
                                    r.on_surface_variant
                                },
                            );
                        },
                    );
                    if resp.clicked() {
                        self.selected_card = i;
                    }
                }
                let fab_w = w - 2.0 * (track_w + 14.0) - 14.0;
                let fab_rect = egui::Rect::from_min_size(
                    egui::pos2(x0 + 2.0 * (track_w + 14.0), row4_y),
                    egui::vec2(fab_w.max(360.0), 220.0),
                );
                card_at(
                    ui,
                    fab_rect,
                    egui::Id::new("card_fab"),
                    false,
                    reduced,
                    |ui| {
                        let r = roles_ctx(ui.ctx());
                        let origin = ui.max_rect().min;
                        let p = ui.painter().clone();
                        paint_text(
                            &p,
                            origin,
                            "FAB Menu",
                            TypeRole::TitleLarge,
                            true,
                            r.on_surface,
                        );
                        paint_text(
                            &p,
                            origin + egui::vec2(0.0, 32.0),
                            "Toggle FAB · 子项错峰弹入",
                            TypeRole::LabelSmall,
                            false,
                            r.on_surface_variant,
                        );
                        let inner_w = ui.max_rect().width();
                        let area = egui::Rect::from_min_size(
                            origin + egui::vec2((inner_w - 266.0).max(220.0), 0.0),
                            egui::vec2(220.0, 182.0),
                        );
                        let actions = [
                            FabAction {
                                icon: Icon::Plus,
                                label: "新建歌单",
                            },
                            FabAction {
                                icon: Icon::Import,
                                label: "导入配置",
                            },
                        ];
                        let _ = fab_menu_in(
                            ui,
                            area,
                            egui::Id::new("gallery_fab"),
                            &mut self.fab_open,
                            &actions,
                            reduced,
                        );
                        let toggle_rect = egui::Rect::from_min_size(
                            origin + egui::vec2(36.0, 96.0),
                            egui::vec2(64.0, 64.0),
                        );
                        let mut toggle_ui =
                            ui.new_child(egui::UiBuilder::new().max_rect(toggle_rect));
                        let mut checked = self.fab_toggle;
                        if toggle_fab(
                            &mut toggle_ui,
                            egui::Id::new("gallery_toggle_fab"),
                            Icon::Play,
                            Icon::Pause,
                            &mut checked,
                            reduced,
                        ) {
                            self.fab_toggle = checked;
                        }
                        paint_text(
                            &p,
                            origin + egui::vec2(44.0, 166.0),
                            "Toggle FAB",
                            TypeRole::LabelSmall,
                            false,
                            r.on_surface_variant,
                        );
                    },
                );

                // Floating playback toolbar.
                let play_now = self.playing;
                let mut next_playing = self.playing;
                floating_toolbar(ui, egui::Id::new("gallery_floating"), reduced, |ui| {
                    let r = roles_ctx(ui.ctx());
                    let _ = icon_button(
                        ui,
                        egui::Id::new("ft_prev"),
                        Icon::Prev,
                        false,
                        true,
                        reduced,
                        42.0,
                    );
                    let play = icon_button(
                        ui,
                        egui::Id::new("ft_play"),
                        if play_now { Icon::Pause } else { Icon::Play },
                        true,
                        true,
                        reduced,
                        48.0,
                    );
                    if play.clicked() {
                        next_playing = !play_now;
                    }
                    let _ = icon_button(
                        ui,
                        egui::Id::new("ft_next"),
                        Icon::Next,
                        false,
                        true,
                        reduced,
                        42.0,
                    );
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        paint_text(
                            ui.painter(),
                            ui.cursor().min,
                            "Neon Skyline",
                            TypeRole::LabelLarge,
                            true,
                            r.on_surface,
                        );
                        ui.add_space(18.0);
                        let _ = wavy_progress(
                            ui,
                            egui::Id::new("ft_wavy"),
                            self.progress,
                            play_now,
                            reduced,
                            300.0,
                            Some(222.0),
                        );
                    });
                    ui.add_space(8.0);
                    let _ = icon_button(
                        ui,
                        egui::Id::new("ft_queue"),
                        Icon::Queue,
                        false,
                        true,
                        reduced,
                        40.0,
                    );
                    let _ = icon_button(
                        ui,
                        egui::Id::new("ft_vol"),
                        Icon::Volume,
                        false,
                        true,
                        reduced,
                        40.0,
                    );
                    let _ = icon_button(
                        ui,
                        egui::Id::new("ft_like"),
                        Icon::Heart,
                        false,
                        true,
                        reduced,
                        40.0,
                    );
                });
                if next_playing != play_now {
                    self.playing = next_playing;
                }
            });
        if let Some(path) = self.shot_path.clone() {
            if let Some(img) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            }) {
                let (iw, ih) = (img.size[0] as u32, img.size[1] as u32);
                let mut bytes = Vec::with_capacity((iw * ih * 4) as usize);
                for px in &img.pixels {
                    bytes.extend_from_slice(&px.to_array());
                }
                if let Some(buf) = image::RgbaImage::from_raw(iw, ih, bytes) {
                    let _ =
                        std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")));
                    let _ = buf.save(&path);
                    eprintln!("screenshot saved: {} ({}x{})", path.display(), iw, ih);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !self.shot_requested && self.started.elapsed() >= self.shot_delay {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.shot_requested = true;
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        if self.started.elapsed() > Duration::from_secs(30) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn parse_args() -> (ThemeState, usize, Option<PathBuf>, Duration) {
    let mut state = ThemeState::default();
    let mut seed_idx = 0usize;
    let mut shot_path: Option<PathBuf> = None;
    let mut shot_delay = Duration::from_millis(1500);
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--mode" => {
                let v = it.next().unwrap_or_default();
                state.id = match v.as_str() {
                    "light" => ThemeId::DynamicLight,
                    "hc" | "highcontrast" => ThemeId::HighContrast,
                    _ => ThemeId::DynamicDark,
                };
            }
            "--reduced" => state.reduced_motion = true,
            "--seed" => {
                let name = it.next().unwrap_or_default();
                seed_idx = SEED_PRESETS
                    .iter()
                    .position(|(n, _)| n.eq_ignore_ascii_case(&name))
                    .unwrap_or(0);
            }
            "--shot" => shot_path = it.next().map(PathBuf::from),
            "--shot-delay-ms" => {
                shot_delay =
                    Duration::from_millis(it.next().and_then(|v| v.parse().ok()).unwrap_or(1500))
            }
            _ => {}
        }
    }
    (state, seed_idx, shot_path, shot_delay)
}

fn main() -> eframe::Result<()> {
    let (state, seed_idx, shot_path, shot_delay) = parse_args();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 1180.0])
            .with_min_inner_size([1200.0, 900.0])
            .with_title("Kordwin M3E Gallery"),
        ..Default::default()
    };
    eframe::run_native(
        "Kordwin M3E Gallery",
        options,
        Box::new(move |cc| {
            Ok(Box::new(GalleryApp::new(
                cc, state, seed_idx, shot_path, shot_delay,
            )))
        }),
    )
}
