//! Material 3 Expressive color roles, HCT tonal palettes and dynamic seed extraction.
//!
//! Color math (CAM16 / HCT) is delegated to `material-colors` (MIT OR Apache-2.0),
//! which is a Rust port of Google's material-color-utilities. This module only
//! owns the M3E role mapping, tone ladder invariants, contrast helpers and pure
//! seed extraction from album-cover pixels.

pub mod tokens;

use egui::Color32;
use material_colors::color::Rgb;
use material_colors::dynamic_color::{DynamicScheme, Platform, SpecVersion, Variant};
use material_colors::hct::Hct;
use material_colors::palette::TonalPalette;

use tokens::{
    default_seed, ToneTable, DARK_TONES, HIGH_CONTRAST_LEVEL, HIGH_CONTRAST_TONES, LIGHT_TONES,
    MAX_PRIMARY_CHROMA, MIN_SEED_CHROMA, SUCCESS_CHROMA, SUCCESS_HUE, WARNING_CHROMA, WARNING_HUE,
};

/// Which tonal scheme to resolve. HighContrast stays tonal (no pure black).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneKind {
    Dark,
    Light,
    HighContrast,
}

impl ToneKind {
    pub fn is_dark(self) -> bool {
        !matches!(self, ToneKind::Light)
    }

    /// Direction of the surface-container lightness ladder.
    /// Dark modes ascend (lowest is darkest); light mode descends (lowest is lightest).
    pub fn container_ladder_is_ascending(self) -> bool {
        self.is_dark()
    }
}

/// Complete Material 3 color-role set used by every M3E component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorRoles {
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub surface: Color32,
    pub surface_dim: Color32,
    pub surface_bright: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub secondary: Color32,
    pub on_secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub tertiary: Color32,
    pub on_tertiary: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,
    pub error: Color32,
    pub on_error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,
    pub inverse_surface: Color32,
    pub inverse_on_surface: Color32,
    pub inverse_primary: Color32,
    pub scrim: Color32,
    pub primary_fixed: Color32,
    pub primary_fixed_dim: Color32,
    pub on_primary_fixed: Color32,
    pub on_primary_fixed_variant: Color32,
    pub secondary_fixed: Color32,
    pub secondary_fixed_dim: Color32,
    pub on_secondary_fixed: Color32,
    pub on_secondary_fixed_variant: Color32,
    pub tertiary_fixed: Color32,
    pub tertiary_fixed_dim: Color32,
    pub on_tertiary_fixed: Color32,
    pub on_tertiary_fixed_variant: Color32,
    pub surface_tint: Color32,
    pub focus_ring: Color32,
    pub success: Color32,
    pub on_success: Color32,
    pub success_container: Color32,
    pub on_success_container: Color32,
    pub warning: Color32,
    pub on_warning: Color32,
    pub warning_container: Color32,
    pub on_warning_container: Color32,
    pub shadow: Color32,
}

macro_rules! roles {
    ($($field:ident),* $(,)?) => {
        impl ColorRoles {
            /// Channel-wise linear interpolation used by the Effect Spring.
            pub fn lerp(a: Self, b: Self, t: f32) -> Self {
                let t = t.clamp(0.0, 1.0);
                Self {
                    $($field: lerp_color(a.$field, b.$field, t),)*
                }
            }

            /// Add a translucent state layer on top of a base role.
            pub fn state_layer(base: Color32, layer: Color32, alpha: f32) -> Color32 {
                let a = alpha.clamp(0.0, 1.0);
                lerp_color(base, layer, a)
            }

            /// Borrow every role as `(name, color)` for tests and palette diagnostics.
            pub fn entries(&self) -> [(&'static str, Color32); 56] {
                [$((stringify!($field), self.$field),)*]
            }
        }
    };
}

roles!(
    surface_container_lowest,
    surface_container_low,
    surface_container,
    surface_container_high,
    surface_container_highest,
    surface,
    surface_dim,
    surface_bright,
    on_surface,
    on_surface_variant,
    surface_variant,
    outline,
    outline_variant,
    primary,
    on_primary,
    primary_container,
    on_primary_container,
    secondary,
    on_secondary,
    secondary_container,
    on_secondary_container,
    tertiary,
    on_tertiary,
    tertiary_container,
    on_tertiary_container,
    error,
    on_error,
    error_container,
    on_error_container,
    inverse_surface,
    inverse_on_surface,
    inverse_primary,
    scrim,
    primary_fixed,
    primary_fixed_dim,
    on_primary_fixed,
    on_primary_fixed_variant,
    secondary_fixed,
    secondary_fixed_dim,
    on_secondary_fixed,
    on_secondary_fixed_variant,
    tertiary_fixed,
    tertiary_fixed_dim,
    on_tertiary_fixed,
    on_tertiary_fixed_variant,
    surface_tint,
    focus_ring,
    success,
    on_success,
    success_container,
    on_success_container,
    warning,
    on_warning,
    warning_container,
    on_warning_container,
    shadow,
);

/// Convert a `material-colors` RGB into an opaque egui color.
pub fn rgb_to_color32(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.red, rgb.green, rgb.blue)
}

/// Convert an egui color back to `Rgb` (alpha is ignored).
pub fn color32_to_rgb(c: Color32) -> Rgb {
    Rgb::new(c.r(), c.g(), c.b())
}

/// Linear interpolation between two opaque colors in sRGB channel space.
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        let v = f32::from(x) + (f32::from(y) - f32::from(x)) * t;
        v.round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Everything needed to resolve roles from a seed and tone kind.
struct ResolvedPalettes {
    primary: TonalPalette,
    secondary: TonalPalette,
    tertiary: TonalPalette,
    neutral: TonalPalette,
    neutral_variant: TonalPalette,
    error: TonalPalette,
}

fn expressive_palettes(seed: Rgb, dark: bool, high_contrast: bool) -> ResolvedPalettes {
    let seed_hct = Hct::new(seed);
    let contrast = high_contrast.then_some(HIGH_CONTRAST_LEVEL);
    let scheme = DynamicScheme::from_spec(
        seed_hct,
        Variant::Expressive,
        dark,
        contrast,
        Platform::Phone,
        SpecVersion::Spec2025,
    );
    ResolvedPalettes {
        primary: scheme.primary_palette,
        secondary: scheme.secondary_palette,
        tertiary: scheme.tertiary_palette,
        neutral: scheme.neutral_palette,
        neutral_variant: scheme.neutral_variant_palette,
        error: scheme.error_palette,
    }
}

/// Build the full tonal role set for `seed` and `kind`.
///
/// Surfaces are pure tonal steps (lowest/low/default/high/highest); there is
/// no translucency, shadow, or outline dependency in the role mapping.
pub fn dynamic_roles(seed: Rgb, kind: ToneKind) -> ColorRoles {
    let dark = kind.is_dark();
    let high = matches!(kind, ToneKind::HighContrast);
    let table: ToneTable = match kind {
        ToneKind::Dark => DARK_TONES,
        ToneKind::Light => LIGHT_TONES,
        ToneKind::HighContrast => HIGH_CONTRAST_TONES,
    };
    let palettes = expressive_palettes(seed, dark, high);
    let seed_hct = Hct::new(seed);
    // Expressive palettes can rotate hue away from the seed; keep chroma within
    // a pleasant range while letting the secondary/tertiary palettes carry
    // expressive hue shifts from Material's variant.
    let primary_fallback = TonalPalette::of(
        seed_hct.get_hue(),
        seed_hct
            .get_chroma()
            .clamp(MIN_SEED_CHROMA, MAX_PRIMARY_CHROMA),
    );
    let p = if palettes.primary.chroma() >= 4.0 {
        palettes.primary
    } else {
        primary_fallback
    };
    let s = palettes.secondary;
    let t = palettes.tertiary;
    let n = palettes.neutral;
    let nv = palettes.neutral_variant;
    let e = palettes.error;
    let success = TonalPalette::of(SUCCESS_HUE, SUCCESS_CHROMA);
    let warning = TonalPalette::of(WARNING_HUE, WARNING_CHROMA);

    let c = |palette: &TonalPalette, tone: i32| rgb_to_color32(palette.tone(tone));
    let role = |tone: i32, pal: ToneChoice| match pal {
        ToneChoice::Primary => c(&p, tone),
        ToneChoice::Secondary => c(&s, tone),
        ToneChoice::Tertiary => c(&t, tone),
        ToneChoice::Error => c(&e, tone),
        ToneChoice::Neutral => c(&n, tone),
        ToneChoice::NeutralVariant => c(&nv, tone),
        ToneChoice::Success => c(&success, tone),
        ToneChoice::Warning => c(&warning, tone),
    };

    ColorRoles {
        surface_container_lowest: role(table.surface_container_lowest, ToneChoice::Neutral),
        surface_container_low: role(table.surface_container_low, ToneChoice::Neutral),
        surface_container: role(table.surface_container, ToneChoice::Neutral),
        surface_container_high: role(table.surface_container_high, ToneChoice::Neutral),
        surface_container_highest: role(table.surface_container_highest, ToneChoice::Neutral),
        surface: role(table.surface, ToneChoice::Neutral),
        surface_dim: role(table.surface_dim, ToneChoice::Neutral),
        surface_bright: role(table.surface_bright, ToneChoice::Neutral),
        on_surface: role(table.on_surface, ToneChoice::Neutral),
        on_surface_variant: role(table.on_surface_variant, ToneChoice::NeutralVariant),
        surface_variant: role(table.surface_variant, ToneChoice::NeutralVariant),
        outline: role(table.outline, ToneChoice::NeutralVariant),
        outline_variant: role(table.outline_variant, ToneChoice::NeutralVariant),
        primary: role(table.primary, ToneChoice::Primary),
        on_primary: role(table.on_primary, ToneChoice::Primary),
        primary_container: role(table.primary_container, ToneChoice::Primary),
        on_primary_container: role(table.on_primary_container, ToneChoice::Primary),
        secondary: role(table.secondary, ToneChoice::Secondary),
        on_secondary: role(table.on_secondary, ToneChoice::Secondary),
        secondary_container: role(table.secondary_container, ToneChoice::Secondary),
        on_secondary_container: role(table.on_secondary_container, ToneChoice::Secondary),
        tertiary: role(table.tertiary, ToneChoice::Tertiary),
        on_tertiary: role(table.on_tertiary, ToneChoice::Tertiary),
        tertiary_container: role(table.tertiary_container, ToneChoice::Tertiary),
        on_tertiary_container: role(table.on_tertiary_container, ToneChoice::Tertiary),
        error: role(table.error, ToneChoice::Error),
        on_error: role(table.on_error, ToneChoice::Error),
        error_container: role(table.error_container, ToneChoice::Error),
        on_error_container: role(table.on_error_container, ToneChoice::Error),
        inverse_surface: role(table.inverse_surface, ToneChoice::Neutral),
        inverse_on_surface: role(table.inverse_on_surface, ToneChoice::Neutral),
        inverse_primary: role(if dark { 40 } else { 80 }, ToneChoice::Primary),
        scrim: role(table.scrim, ToneChoice::Neutral),
        primary_fixed: role(table.primary_fixed, ToneChoice::Primary),
        primary_fixed_dim: role(table.primary_fixed_dim, ToneChoice::Primary),
        on_primary_fixed: role(table.on_primary_fixed, ToneChoice::Primary),
        on_primary_fixed_variant: role(table.on_primary_fixed_variant, ToneChoice::Primary),
        secondary_fixed: role(table.primary_fixed, ToneChoice::Secondary),
        secondary_fixed_dim: role(table.primary_fixed_dim, ToneChoice::Secondary),
        on_secondary_fixed: role(table.on_primary_fixed, ToneChoice::Secondary),
        on_secondary_fixed_variant: role(table.on_primary_fixed_variant, ToneChoice::Secondary),
        tertiary_fixed: role(table.primary_fixed, ToneChoice::Tertiary),
        tertiary_fixed_dim: role(table.primary_fixed_dim, ToneChoice::Tertiary),
        on_tertiary_fixed: role(table.on_primary_fixed, ToneChoice::Tertiary),
        on_tertiary_fixed_variant: role(table.on_primary_fixed_variant, ToneChoice::Tertiary),
        surface_tint: role(table.primary, ToneChoice::Primary),
        focus_ring: role(if dark { 90 } else { 36 }, ToneChoice::Primary),
        success: role(table.success, ToneChoice::Success),
        on_success: role(table.on_success, ToneChoice::Success),
        success_container: role(table.success_container, ToneChoice::Success),
        on_success_container: role(table.on_success_container, ToneChoice::Success),
        warning: role(table.warning, ToneChoice::Warning),
        on_warning: role(table.on_warning, ToneChoice::Warning),
        warning_container: role(table.warning_container, ToneChoice::Warning),
        on_warning_container: role(table.on_warning_container, ToneChoice::Warning),
        shadow: role(table.scrim, ToneChoice::Neutral),
    }
}

enum ToneChoice {
    Primary,
    Secondary,
    Tertiary,
    Error,
    Neutral,
    NeutralVariant,
    Success,
    Warning,
}

/// WCAG 2.x relative luminance of an sRGB color.
pub fn relative_luminance(c: Color32) -> f32 {
    fn channel(v: u8) -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// WCAG contrast ratio between two opaque colors (>= 1.0).
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Pure, deterministic album-cover seed extraction.
///
/// `rgba` is tightly packed RGBA8 pixels of dimensions `width * height`.
/// Pixels are sampled on a stride grid, quantized into 5-bit RGB buckets and
/// weighted by chroma and mid-tone luminance so near-black/near-white grays
/// do not win over a vivid cover accent. If no saturated pixel exists we fall
/// back to the weighted average of mid-tone pixels, then to [`tokens::default_seed`].
pub fn extract_seed_from_rgba(rgba: &[u8], width: usize, height: usize) -> Rgb {
    if width == 0 || height == 0 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return default_seed();
    }
    const BUCKETS: usize = 32 * 32 * 32;
    let mut weights = vec![0.0_f32; BUCKETS];
    let mut sums = vec![[0.0_f32; 4]; BUCKETS];
    let step_px = ((width * height) / 4096).max(1);
    let mut idx = 0usize;
    let mut sampled = 0usize;
    while idx < width * height {
        let o = idx * 4;
        let (r, g, b, a) = (rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]);
        idx += step_px;
        if a < 96 {
            continue;
        }
        let rf = f32::from(r) / 255.0;
        let gf = f32::from(g) / 255.0;
        let bf = f32::from(b) / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        let lum = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
        // Mid-tone and saturated pixels are preferred; dark/white vignette
        // bands still contribute a little so monochrome covers resolve cleanly.
        let lum_weight = 1.0 - ((lum - 0.52).abs() / 0.52).clamp(0.0, 1.0);
        let weight = (0.05 + sat * 2.5 + lum_weight * 0.35) * (f32::from(a) / 255.0);
        let bucket = (usize::from(r >> 3) << 10) | (usize::from(g >> 3) << 5) | usize::from(b >> 3);
        weights[bucket] += weight;
        let s = &mut sums[bucket];
        s[0] += rf * weight;
        s[1] += gf * weight;
        s[2] += bf * weight;
        s[3] += weight;
        sampled += 1;
    }
    if sampled == 0 {
        return default_seed();
    }
    let mut best = 0usize;
    let mut best_w = 0.0_f32;
    for (i, w) in weights.iter().enumerate() {
        if *w > best_w {
            best_w = *w;
            best = i;
        }
    }
    if best_w <= 0.0 {
        return default_seed();
    }
    let s = sums[best];
    Rgb::new(
        ((s[0] / s[3]) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((s[1] / s[3]) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((s[2] / s[3]) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn min_pair_contrast(pairs: &[(&'static str, Color32, Color32)]) -> (f32, &'static str) {
        let mut min = f32::MAX;
        let mut worst = "";
        for (name, fg, bg) in pairs {
            let c = contrast_ratio(*fg, *bg);
            if c < min {
                min = c;
                worst = name;
            }
        }
        (min, worst)
    }

    fn role_pairs(r: &ColorRoles) -> Vec<(&'static str, Color32, Color32)> {
        vec![
            (
                "on_surface/surface_container_lowest",
                r.on_surface,
                r.surface_container_lowest,
            ),
            (
                "on_surface/surface_container",
                r.on_surface,
                r.surface_container,
            ),
            (
                "on_surface/surface_container_highest",
                r.on_surface,
                r.surface_container_highest,
            ),
            (
                "on_surface_variant/surface_container",
                r.on_surface_variant,
                r.surface_container,
            ),
            ("on_primary/primary", r.on_primary, r.primary),
            (
                "on_primary_container/primary_container",
                r.on_primary_container,
                r.primary_container,
            ),
            ("on_secondary/secondary", r.on_secondary, r.secondary),
            (
                "on_secondary_container/secondary_container",
                r.on_secondary_container,
                r.secondary_container,
            ),
            ("on_tertiary/tertiary", r.on_tertiary, r.tertiary),
            (
                "on_tertiary_container/tertiary_container",
                r.on_tertiary_container,
                r.tertiary_container,
            ),
            ("on_error/error", r.on_error, r.error),
            (
                "on_error_container/error_container",
                r.on_error_container,
                r.error_container,
            ),
            ("on_success/success", r.on_success, r.success),
            (
                "on_success_container/success_container",
                r.on_success_container,
                r.success_container,
            ),
            ("on_warning/warning", r.on_warning, r.warning),
            (
                "on_warning_container/warning_container",
                r.on_warning_container,
                r.warning_container,
            ),
            (
                "inverse_on_surface/inverse_surface",
                r.inverse_on_surface,
                r.inverse_surface,
            ),
        ]
    }

    #[test]
    fn color_roles_meet_wcag_aa_for_dark_light_and_high_contrast() {
        let seeds = [
            default_seed(),
            Rgb::new(220, 80, 70),
            Rgb::new(40, 90, 220),
            Rgb::new(230, 190, 40),
            Rgb::new(180, 180, 180),
        ];
        for seed in seeds {
            for kind in [ToneKind::Dark, ToneKind::Light, ToneKind::HighContrast] {
                let roles = dynamic_roles(seed, kind);
                let pairs = role_pairs(&roles);
                let (min, worst) = min_pair_contrast(&pairs);
                assert!(
                    min >= 4.5,
                    "seed {seed:?} kind {kind:?} worst {worst} = {min:.2} < 4.5"
                );
                if matches!(kind, ToneKind::HighContrast) {
                    let (hcm, hcw) = min_pair_contrast(&[
                        (
                            "on_surface/surface_container",
                            roles.on_surface,
                            roles.surface_container,
                        ),
                        ("on_primary/primary", roles.on_primary, roles.primary),
                        (
                            "on_primary_container/primary_container",
                            roles.on_primary_container,
                            roles.primary_container,
                        ),
                    ]);
                    assert!(hcm >= 7.0, "HC pair {hcw} = {hcm:.2} < 7.0");
                }
                for (name, c) in roles.entries() {
                    assert_ne!(
                        c,
                        Color32::from_rgb(0, 0, 0),
                        "pure black leaked into {name}"
                    );
                }
                for (name, c) in [
                    ("surface_container_lowest", roles.surface_container_lowest),
                    ("surface_container_low", roles.surface_container_low),
                    ("surface_container", roles.surface_container),
                    ("surface_container_high", roles.surface_container_high),
                    ("surface_container_highest", roles.surface_container_highest),
                    ("surface", roles.surface),
                ] {
                    assert!(
                        c != Color32::from_rgb(255, 255, 255),
                        "pure white sheet leaked into {name} kind {kind:?}"
                    );
                    assert_ne!(
                        c,
                        Color32::from_rgb(0, 0, 0),
                        "pure black sheet leaked into {name}"
                    );
                }
            }
        }
    }

    #[test]
    fn surface_container_tone_ladder_is_monotonic_in_each_mode() {
        let seed = default_seed();
        for (kind, ascending) in [
            (ToneKind::Dark, true),
            (ToneKind::Light, false),
            (ToneKind::HighContrast, true),
        ] {
            let r = dynamic_roles(seed, kind);
            assert_eq!(kind.container_ladder_is_ascending(), ascending);
            let ladder = [
                r.surface_container_lowest,
                r.surface_container_low,
                r.surface_container,
                r.surface_container_high,
                r.surface_container_highest,
            ];
            for pair in ladder.windows(2) {
                let a = relative_luminance(pair[0]);
                let b = relative_luminance(pair[1]);
                if ascending {
                    assert!(a < b, "kind {kind:?} expected luminance {a:.4} < {b:.4}");
                } else {
                    assert!(a > b, "kind {kind:?} expected luminance {a:.4} > {b:.4}");
                }
            }
            // Container separation must remain visible (not collapsed to one tone).
            let lo = relative_luminance(ladder[0]);
            let hi = relative_luminance(ladder[4]);
            assert!(
                (lo - hi).abs() > 0.03,
                "container ladder too flat for {kind:?}"
            );
        }
    }

    #[test]
    fn seed_extraction_prefers_vivid_cover_accent() {
        // Synthetic 8x8 cover: mostly dark gray with a vivid coral block.
        let mut rgba = Vec::with_capacity(8 * 8 * 4);
        for y in 0..8 {
            for x in 0..8 {
                if (2..6).contains(&x) && (2..6).contains(&y) {
                    rgba.extend_from_slice(&[240, 90, 70, 255]);
                } else {
                    rgba.extend_from_slice(&[20, 20, 22, 255]);
                }
            }
        }
        let seed = extract_seed_from_rgba(&rgba, 8, 8);
        assert!(
            seed.red > 200 && seed.green < 130 && seed.blue < 110,
            "seed {seed:?}"
        );
    }

    #[test]
    fn seed_extraction_handles_empty_invalid_and_alpha_zero() {
        assert_eq!(extract_seed_from_rgba(&[], 0, 0), default_seed());
        assert_eq!(
            extract_seed_from_rgba(&[1, 2, 3, 255], 4, 4),
            default_seed()
        );
        let transparent = vec![255_u8; 4 * 4 * 4];
        let mut transparent = transparent;
        for px in transparent.as_chunks_mut::<4>().0 {
            px[3] = 0;
        }
        assert_eq!(extract_seed_from_rgba(&transparent, 4, 4), default_seed());
    }

    #[test]
    fn seed_extraction_is_deterministic() {
        let mut rgba = Vec::new();
        for i in 0..64u8 {
            rgba.extend_from_slice(&[i.wrapping_mul(37), i.wrapping_mul(91), 200, 255]);
        }
        let a = extract_seed_from_rgba(&rgba, 8, 8);
        let b = extract_seed_from_rgba(&rgba, 8, 8);
        assert_eq!(a, b);
    }

    #[test]
    fn color_lerp_hits_endpoints_and_midpoint() {
        let a = Color32::from_rgb(10, 20, 30);
        let b = Color32::from_rgb(210, 220, 230);
        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        assert_eq!(lerp_color(a, b, 0.5), Color32::from_rgb(110, 120, 130));
    }
}
