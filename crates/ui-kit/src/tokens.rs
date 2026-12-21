use egui::Color32;

/// Design tokens from the Kordwin plan (§6 石墨玻璃).
pub struct Tokens;

impl Tokens {
    pub const BACKGROUND: Color32 = Color32::from_rgb(0x08, 0x09, 0x0C);
    pub const SURFACE: Color32 = Color32::from_rgb(0x12, 0x14, 0x1A);
    pub const OVERLAY: Color32 = Color32::from_rgb(0x19, 0x1C, 0x24);
    pub const TEXT: Color32 = Color32::from_rgb(0xF4, 0xF6, 0xFA);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA7, 0xAE, 0xBB);
    pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x5A, 0x5F);
    pub const SUCCESS: Color32 = Color32::from_rgb(0x6E, 0xE7, 0xA8);
    pub const WARNING: Color32 = Color32::from_rgb(0xFF, 0xC4, 0x6B);
    /// White 8% stroke.
    pub const STROKE: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);
    /// White 18% highlight (kept separate for glass surfaces in P4).
    pub const HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(46, 46, 46, 46);
    pub const SIDEBAR_WIDTH: f32 = 200.0;
    pub const SIDEBAR_COLLAPSED: f32 = 64.0;
    pub const BOTTOM_BAR_HEIGHT: f32 = 72.0;
    pub const WINDOW_DEFAULT: [f32; 2] = [1280.0, 800.0];
    pub const WINDOW_MIN: [f32; 2] = [960.0, 600.0];
    pub const MOTION_QUICK_MS: u32 = 105;
    pub const MOTION_NORMAL_MS: u32 = 185;
    pub const MOTION_SLOW_MS: u32 = 295;
}

/// Apply Kordwin dark visuals to an egui context.
pub fn apply_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Tokens::BACKGROUND;
    visuals.window_fill = Tokens::SURFACE;
    visuals.extreme_bg_color = Tokens::BACKGROUND;
    visuals.faint_bg_color = Tokens::SURFACE;
    visuals.override_text_color = Some(Tokens::TEXT);
    visuals.widgets.noninteractive.bg_fill = Tokens::SURFACE;
    visuals.widgets.noninteractive.fg_stroke.color = Tokens::TEXT_SECONDARY;
    visuals.widgets.inactive.bg_fill = Tokens::SURFACE;
    visuals.widgets.inactive.fg_stroke.color = Tokens::TEXT;
    visuals.widgets.hovered.bg_fill = Tokens::OVERLAY;
    visuals.widgets.hovered.fg_stroke.color = Tokens::TEXT;
    visuals.widgets.active.bg_fill = Tokens::OVERLAY;
    visuals.widgets.active.fg_stroke.color = Tokens::TEXT;
    visuals.selection.bg_fill = Tokens::ACCENT.linear_multiply(0.35);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(28.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    ctx.set_style(style);
}

pub use crate::i18n::{lang, set_lang, t_lang, Lang};
pub use crate::layout::{self, LogicalRect, Rect2, Size2};
pub use crate::motion::{
    anim_progress, decay, ease_out, fade_alpha, DUR_BAR_MS, DUR_DRAWER_MS, DUR_OVERLAY_MS,
    DUR_PAGE_MS, DUR_TOAST_MS,
};
pub use crate::theme::{
    contrast_pairs, contrast_ratio, detect_system_reduced_motion, glass_composite_contrast,
    glass_worst_case_contrasts, palette, palette_ctx, resolve_glass, set_theme, ContrastPair,
    FlatReason, GlassMode, GlassParams, Palette, ThemeId, ThemeState,
};
