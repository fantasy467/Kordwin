//! Central place for color literals and tonal tone tables.
//!
//! All raw hex values live in this module; the rest of the UI reads
//! [`crate::color::ColorRoles`] resolved from these seeds and tone tables.

use material_colors::color::Rgb;

/// Default dynamic seed (Kordwin teal) used when no album cover is available.
/// Hex literal kept centralized here so no component embeds a raw color.
pub const DEFAULT_SEED_HEX: &str = "#2EC4B6";
pub const DEFAULT_SEED_RGB: [u8; 3] = [0x2E, 0xC4, 0xB6];

/// Demo/gallery cover seed presets (teal, coral, indigo, amber).
pub const SEED_PRESETS: [(&str, [u8; 3]); 4] = [
    ("Teal", DEFAULT_SEED_RGB),
    ("Coral", [0xE6, 0x5A, 0x4F]),
    ("Indigo", [0x4F, 0x6B, 0xE6]),
    ("Amber", [0xE0, 0xA8, 0x3C]),
];

/// Semantic accent hues (CAM16 hue degrees) for non-scheme roles.
pub const SUCCESS_HUE: f64 = 148.0;
pub const SUCCESS_CHROMA: f64 = 42.0;
pub const WARNING_HUE: f64 = 78.0;
pub const WARNING_CHROMA: f64 = 70.0;

/// Neutral chroma used when the seed is nearly achromatic.
pub const MIN_SEED_CHROMA: f64 = 24.0;
/// Maximum chroma for the primary tonal palette (Material expressive range).
pub const MAX_PRIMARY_CHROMA: f64 = 48.0;
/// Contrast level passed to Material dynamic palettes for HighContrast mode.
pub const HIGH_CONTRAST_LEVEL: f64 = 1.0;

/// A tone table maps role names to HCT tone values (0..100).
#[derive(Clone, Copy)]
pub struct ToneTable {
    pub surface_container_lowest: i32,
    pub surface_container_low: i32,
    pub surface_container: i32,
    pub surface_container_high: i32,
    pub surface_container_highest: i32,
    pub surface_dim: i32,
    pub surface: i32,
    pub surface_bright: i32,
    pub on_surface: i32,
    pub on_surface_variant: i32,
    pub surface_variant: i32,
    pub outline: i32,
    pub outline_variant: i32,
    pub inverse_surface: i32,
    pub inverse_on_surface: i32,
    pub scrim: i32,
    pub primary: i32,
    pub on_primary: i32,
    pub primary_container: i32,
    pub on_primary_container: i32,
    pub primary_fixed: i32,
    pub primary_fixed_dim: i32,
    pub on_primary_fixed: i32,
    pub on_primary_fixed_variant: i32,
    pub secondary: i32,
    pub on_secondary: i32,
    pub secondary_container: i32,
    pub on_secondary_container: i32,
    pub tertiary: i32,
    pub on_tertiary: i32,
    pub tertiary_container: i32,
    pub on_tertiary_container: i32,
    pub error: i32,
    pub on_error: i32,
    pub error_container: i32,
    pub on_error_container: i32,
    pub success: i32,
    pub on_success: i32,
    pub success_container: i32,
    pub on_success_container: i32,
    pub warning: i32,
    pub on_warning: i32,
    pub warning_container: i32,
    pub on_warning_container: i32,
}

/// Expressive dark tonal palette: containers ascend from tone 4 to 20.
/// No surface uses pure black (tone 0); the darkest is tone 4.
pub const DARK_TONES: ToneTable = ToneTable {
    surface_container_lowest: 4,
    surface_container_low: 9,
    surface_container: 14,
    surface_container_high: 19,
    surface_container_highest: 24,
    surface_dim: 6,
    surface: 11,
    surface_bright: 32,
    on_surface: 94,
    on_surface_variant: 82,
    surface_variant: 30,
    outline: 62,
    outline_variant: 28,
    inverse_surface: 90,
    inverse_on_surface: 12,
    scrim: 4,
    primary: 82,
    on_primary: 18,
    primary_container: 30,
    on_primary_container: 92,
    primary_fixed: 90,
    primary_fixed_dim: 80,
    on_primary_fixed: 10,
    on_primary_fixed_variant: 30,
    secondary: 80,
    on_secondary: 18,
    secondary_container: 28,
    on_secondary_container: 90,
    tertiary: 82,
    on_tertiary: 18,
    tertiary_container: 30,
    on_tertiary_container: 92,
    error: 82,
    on_error: 18,
    error_container: 28,
    on_error_container: 92,
    success: 82,
    on_success: 18,
    success_container: 28,
    on_success_container: 92,
    warning: 84,
    on_warning: 18,
    warning_container: 30,
    on_warning_container: 94,
};

/// Expressive light tonal palette: containers descend from tone 99 to 91.
/// Surface tones stop at 99 so no large pure white sheet is used as a base.
pub const LIGHT_TONES: ToneTable = ToneTable {
    surface_container_lowest: 99,
    surface_container_low: 97,
    surface_container: 95,
    surface_container_high: 93,
    surface_container_highest: 91,
    surface_dim: 88,
    surface: 97,
    surface_bright: 99,
    on_surface: 12,
    on_surface_variant: 32,
    surface_variant: 88,
    outline: 52,
    outline_variant: 76,
    inverse_surface: 24,
    inverse_on_surface: 94,
    scrim: 8,
    primary: 40,
    on_primary: 99,
    primary_container: 90,
    on_primary_container: 12,
    primary_fixed: 90,
    primary_fixed_dim: 80,
    on_primary_fixed: 10,
    on_primary_fixed_variant: 30,
    secondary: 40,
    on_secondary: 99,
    secondary_container: 88,
    on_secondary_container: 12,
    tertiary: 42,
    on_tertiary: 99,
    tertiary_container: 88,
    on_tertiary_container: 12,
    error: 40,
    on_error: 99,
    error_container: 90,
    on_error_container: 12,
    success: 38,
    on_success: 99,
    success_container: 88,
    on_success_container: 12,
    warning: 38,
    on_warning: 99,
    warning_container: 90,
    on_warning_container: 12,
};

/// High-contrast tonal dark palette: brighter text/secondary roles and
/// stronger container separation, still tonal (no pure black background).
pub const HIGH_CONTRAST_TONES: ToneTable = ToneTable {
    surface_container_lowest: 6,
    surface_container_low: 11,
    surface_container: 16,
    surface_container_high: 21,
    surface_container_highest: 26,
    surface_dim: 8,
    surface: 13,
    surface_bright: 32,
    on_surface: 99,
    on_surface_variant: 90,
    surface_variant: 34,
    outline: 78,
    outline_variant: 44,
    inverse_surface: 95,
    inverse_on_surface: 12,
    scrim: 6,
    primary: 92,
    on_primary: 8,
    primary_container: 32,
    on_primary_container: 100,
    primary_fixed: 94,
    primary_fixed_dim: 86,
    on_primary_fixed: 8,
    on_primary_fixed_variant: 30,
    secondary: 90,
    on_secondary: 10,
    secondary_container: 32,
    on_secondary_container: 100,
    tertiary: 92,
    on_tertiary: 10,
    tertiary_container: 32,
    on_tertiary_container: 100,
    error: 90,
    on_error: 10,
    error_container: 30,
    on_error_container: 100,
    success: 90,
    on_success: 10,
    success_container: 30,
    on_success_container: 100,
    warning: 92,
    on_warning: 12,
    warning_container: 32,
    on_warning_container: 100,
};

/// Resolve the default seed to an RGB value without reading a file.
pub const fn default_seed() -> Rgb {
    Rgb::new(
        DEFAULT_SEED_RGB[0],
        DEFAULT_SEED_RGB[1],
        DEFAULT_SEED_RGB[2],
    )
}

/// Convert a preset triplet to an RGB seed.
pub const fn seed_rgb(rgb: [u8; 3]) -> Rgb {
    Rgb::new(rgb[0], rgb[1], rgb[2])
}
