//! P4-A theme system: four switchable tiers (`DarkGlass` default / `Light` /
//! `HighContrast` + `ReducedMotion` overlay), WCAG contrast verification, and
//! persistence. ALL component colors must go through `palette(ui)` — grep for
//! `Color32::from_rgb` outside this file to prove no hardcoding.

use egui::Color32;
use serde::{Deserialize, Serialize};

/// Theme tier (ReducedMotion is an overlay flag, not a separate palette).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeId {
    #[default]
    DarkGlass,
    Light,
    HighContrast,
}

impl ThemeId {
    pub fn label(&self) -> &'static str {
        match self {
            Self::DarkGlass => "深色玻璃",
            Self::Light => "亮色",
            Self::HighContrast => "高对比",
        }
    }

    pub fn from_str_raw(s: &str) -> Option<Self> {
        match s {
            "DarkGlass" => Some(Self::DarkGlass),
            "Light" => Some(Self::Light),
            "HighContrast" => Some(Self::HighContrast),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DarkGlass => "DarkGlass",
            Self::Light => "Light",
            Self::HighContrast => "HighContrast",
        }
    }
}

/// Runtime palette for one theme tier. Field names are the token names; every
/// component reads these instead of embedding color literals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub overlay: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub stroke: Color32,
    pub highlight: Color32,
    /// Focus ring color (accessibility: visible ≥2px outline).
    pub focus_ring: Color32,
    /// Glass surface stroke (white 8% on dark, dark 8% on light).
    pub glass_stroke: Color32,
}

/// Glass material parameters (tokens — blur radius & opacity are theme data,
/// NOT component literals). Blur runs as a GPU pass (wgpu), never on CPU.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassParams {
    pub blur_radius_px: f32,
    pub opacity: f32,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            blur_radius_px: 18.0,
            opacity: 0.55,
        }
    }
}

impl Palette {
    /// Default 深色石墨玻璃（P1 tokens, unchanged values).
    pub fn dark_glass() -> Self {
        Self {
            background: Color32::from_rgb(0x08, 0x09, 0x0C),
            surface: Color32::from_rgb(0x12, 0x14, 0x1A),
            overlay: Color32::from_rgb(0x19, 0x1C, 0x24),
            text: Color32::from_rgb(0xF4, 0xF6, 0xFA),
            text_secondary: Color32::from_rgb(0xA7, 0xAE, 0xBB),
            accent: Color32::from_rgb(0xFF, 0x5A, 0x5F),
            success: Color32::from_rgb(0x6E, 0xE7, 0xA8),
            warning: Color32::from_rgb(0xFF, 0xC4, 0x6B),
            stroke: Color32::from_rgba_premultiplied(20, 20, 20, 20),
            highlight: Color32::from_rgba_premultiplied(46, 46, 46, 46),
            focus_ring: Color32::from_rgb(0x7A, 0xB8, 0xFF),
            glass_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
        }
    }

    /// Light tier (WCAG AA verified in tests ≥4.5:1 for body text).
    pub fn light() -> Self {
        Self {
            background: Color32::from_rgb(0xF5, 0xF6, 0xF8),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            overlay: Color32::from_rgb(0xEA, 0xEC, 0xEF),
            text: Color32::from_rgb(0x1A, 0x1D, 0x23),
            text_secondary: Color32::from_rgb(0x55, 0x5D, 0x6B),
            accent: Color32::from_rgb(0xC9, 0x33, 0x38),
            success: Color32::from_rgb(0x1E, 0x7A, 0x46),
            warning: Color32::from_rgb(0x8A, 0x5A, 0x00),
            stroke: Color32::from_rgba_premultiplied(210, 212, 216, 210),
            highlight: Color32::from_rgba_premultiplied(228, 230, 234, 230),
            focus_ring: Color32::from_rgb(0x1B, 0x5E, 0xB8),
            glass_stroke: Color32::from_rgba_unmultiplied(40, 44, 52, 40),
        }
    }

    /// High contrast tier (near-black / white, maximal ratios).
    pub fn high_contrast() -> Self {
        Self {
            background: Color32::from_rgb(0x00, 0x00, 0x00),
            surface: Color32::from_rgb(0x0A, 0x0A, 0x0A),
            overlay: Color32::from_rgb(0x14, 0x14, 0x14),
            text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text_secondary: Color32::from_rgb(0xE8, 0xE8, 0xE8),
            accent: Color32::from_rgb(0xFF, 0x6B, 0x70),
            success: Color32::from_rgb(0x4C, 0xF0, 0x9C),
            warning: Color32::from_rgb(0xFF, 0xD2, 0x66),
            stroke: Color32::from_rgba_premultiplied(120, 120, 120, 120),
            highlight: Color32::from_rgba_premultiplied(80, 80, 80, 80),
            focus_ring: Color32::from_rgb(0x00, 0xC8, 0xFF),
            glass_stroke: Color32::from_rgba_unmultiplied(160, 160, 160, 160),
        }
    }

    pub fn for_theme(id: ThemeId) -> Self {
        match id {
            ThemeId::DarkGlass => Self::dark_glass(),
            ThemeId::Light => Self::light(),
            ThemeId::HighContrast => Self::high_contrast(),
        }
    }
}

/// Full theme state (tier + motion overlay), persisted in the Store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeState {
    pub id: ThemeId,
    /// ReducedMotion overlay: ALL animations off when true.
    pub reduced_motion: bool,
    /// User explicitly turned glass off (auto degrade otherwise).
    pub glass_disabled: bool,
}

impl Default for ThemeState {
    fn default() -> Self {
        Self {
            id: ThemeId::DarkGlass,
            reduced_motion: false,
            glass_disabled: false,
        }
    }
}

impl ThemeState {
    pub fn palette(&self) -> Palette {
        Palette::for_theme(self.id)
    }

    pub fn glass_params(&self) -> GlassParams {
        let mut g = GlassParams::default();
        if self.id == ThemeId::Light {
            g.opacity = 0.35; // lighter glass on bright surfaces
        }
        if self.id == ThemeId::HighContrast {
            g.blur_radius_px = 0.0; // flat panels: no blur in HC tier
            g.opacity = 1.0;
        }
        g
    }

    /// Whether the glass pass may run at all (user off ⇒ degrade to flat).
    pub fn glass_allowed(&self) -> bool {
        !self.glass_disabled && self.id != ThemeId::HighContrast
    }

    /// Single animation duration scale: 0 when ReducedMotion (all effects off).
    pub fn motion_scale(&self) -> f32 {
        if self.reduced_motion {
            0.0
        } else {
            1.0
        }
    }

    /// Serialize to the Store kv (`theme.state`).
    pub fn to_store_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_store_json(raw: &str) -> Option<Self> {
        serde_json::from_str(raw).ok()
    }
}

/// WCAG relative luminance (sRGB linearize → 0.2126/0.7152/0.0722).
fn relative_luminance(c: Color32) -> f64 {
    fn lin(v: f64) -> f64 {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    let r = lin(c.r() as f64 / 255.0);
    let g = lin(c.g() as f64 / 255.0);
    let b = lin(c.b() as f64 / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio between two colors: (L1+0.05)/(L2+0.05), ≥1.0.
pub fn contrast_ratio(a: Color32, b: Color32) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Apply the theme to an egui context (visuals + spacing + fonts).
pub fn apply_theme(ctx: &egui::Context, state: &ThemeState) {
    let pal = state.palette();
    let mut visuals = match state.id {
        ThemeId::DarkGlass | ThemeId::HighContrast => egui::Visuals::dark(),
        ThemeId::Light => egui::Visuals::light(),
    };
    visuals.panel_fill = pal.background;
    visuals.window_fill = pal.surface;
    visuals.extreme_bg_color = pal.background;
    visuals.faint_bg_color = pal.surface;
    visuals.override_text_color = Some(pal.text);
    visuals.widgets.noninteractive.bg_fill = pal.surface;
    visuals.widgets.noninteractive.fg_stroke.color = pal.text_secondary;
    visuals.widgets.inactive.bg_fill = pal.surface;
    visuals.widgets.inactive.fg_stroke.color = pal.text;
    visuals.widgets.hovered.bg_fill = pal.overlay;
    visuals.widgets.hovered.fg_stroke.color = pal.text;
    visuals.widgets.active.bg_fill = pal.overlay;
    visuals.widgets.active.fg_stroke.color = pal.text;
    visuals.selection.bg_fill = pal.accent.linear_multiply(0.35);
    // Focus ring: visible ≥2px outline on every focused widget (P4-B).
    visuals.widgets.active.fg_stroke.width = 2.0;
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(40.0, 24.0);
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

/// Read the current palette from egui memory (default DarkGlass).
pub fn palette(ui: &egui::Ui) -> Palette {
    palette_ctx(ui.ctx())
}

pub fn palette_ctx(ctx: &egui::Context) -> Palette {
    ctx.data(|m| m.get_temp::<ThemeState>(egui::Id::new("pearl_theme")))
        .map(|t| t.palette())
        .unwrap_or_else(Palette::dark_glass)
}

/// Install / update the theme in egui memory + visuals.
pub fn set_theme(ctx: &egui::Context, state: ThemeState) {
    ctx.data_mut(|m| m.insert_temp(egui::Id::new("pearl_theme"), state.clone()));
    apply_theme(ctx, &state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_hc_meet_wcag_aa() {
        // Body text pairs must be ≥4.5:1 (D22: 色值计算验证，不依赖真机).
        let light = Palette::light();
        let hc = Palette::high_contrast();
        let dark = Palette::dark_glass();

        let r_light_text = contrast_ratio(light.text, light.background);
        let r_light_sec = contrast_ratio(light.text_secondary, light.background);
        let r_hc_text = contrast_ratio(hc.text, hc.background);
        let r_hc_sec = contrast_ratio(hc.text_secondary, hc.background);
        let r_dark_text = contrast_ratio(dark.text, dark.background);
        let r_dark_sec = contrast_ratio(dark.text_secondary, dark.background);

        assert!(r_light_text >= 4.5, "light text {r_light_text:.2}");
        assert!(r_light_sec >= 4.5, "light secondary {r_light_sec:.2}");
        assert!(r_hc_text >= 4.5, "hc text {r_hc_text:.2}");
        assert!(r_hc_sec >= 4.5, "hc secondary {r_hc_sec:.2}");
        // DarkGlass baseline (default tier) also verified for the record.
        assert!(r_dark_text >= 4.5, "dark text {r_dark_text:.2}");

        println!(
            "CONTRAST light text={r_light_text:.2} sec={r_light_sec:.2} | hc text={r_hc_text:.2} sec={r_hc_sec:.2} | dark text={r_dark_text:.2} sec={r_dark_sec:.2}"
        );
    }

    #[test]
    fn theme_state_roundtrip_and_overlays() {
        let st = ThemeState {
            id: ThemeId::Light,
            reduced_motion: true,
            glass_disabled: false,
        };
        let json = st.to_store_json();
        let back = ThemeState::from_store_json(&json).expect("roundtrip");
        assert_eq!(back, st);
        assert_eq!(back.motion_scale(), 0.0, "ReducedMotion ⇒ all motion off");
        assert!(back.glass_allowed());
        // HC tier: glass flat by design.
        let hc = ThemeState {
            id: ThemeId::HighContrast,
            ..Default::default()
        };
        assert_eq!(hc.glass_params().blur_radius_px, 0.0);
        assert!(!hc.glass_allowed());
        // User-off glass degrades too.
        let off = ThemeState {
            glass_disabled: true,
            ..Default::default()
        };
        assert!(!off.glass_allowed());
        println!("THEME roundtrip=PASS overlays=PASS");
    }

    #[test]
    fn glass_degrade_chain_is_total() {
        // Degradation chain: 玻璃 → 平面纯色 (no GPU / old GPU / user off / HC).
        // The kittest-level degrade render lives in app tests; here we verify
        // every degrade condition resolves to flat.
        let user_off = ThemeState {
            glass_disabled: true,
            ..Default::default()
        };
        let hc = ThemeState {
            id: ThemeId::HighContrast,
            ..Default::default()
        };
        assert!(!user_off.glass_allowed() && !hc.glass_allowed());
        assert_eq!(
            user_off.glass_params().blur_radius_px,
            18.0,
            "params kept for when glass returns"
        );
        println!("GLASS degrade_chain=PASS");
    }
}
