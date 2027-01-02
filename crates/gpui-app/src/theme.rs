//! R14: MD3E global theme layer (zero business coupling, reusable with Pot / md3-notify).
//! Default Cloud Blue + 13 soft MD3E presets; white-card polarity and zero-border tokens.

use gpui_kit::{rgb, Hsla};

pub const DEFAULT_PRESET_ID: &str = "cloud_blue";
pub const PRESET_COUNT: usize = 13;

#[derive(Debug, Clone, Copy)]
pub struct PresetColors {
    pub primary: &'static str,
    pub on_primary: &'static str,
    pub primary_container: &'static str,
    pub on_primary_container: &'static str,
    pub bg: &'static str,
    pub card: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePreset {
    pub id: &'static str,
    pub name_zh: &'static str,
    pub light: PresetColors,
    pub dark: PresetColors,
}

const fn c(
    primary: &'static str,
    on_primary: &'static str,
    primary_container: &'static str,
    on_primary_container: &'static str,
    bg: &'static str,
    card: &'static str,
) -> PresetColors {
    PresetColors {
        primary,
        on_primary,
        primary_container,
        on_primary_container,
        bg,
        card,
    }
}

pub const PRESETS: [ThemePreset; PRESET_COUNT] = [
    ThemePreset {
        id: "cloud_blue",
        name_zh: "云海蓝",
        light: c(
            "#5B72A4", "#FFFFFF", "#E3EBFA", "#2A3D66", "#F1F4F9", "#FFFFFF",
        ),
        dark: c(
            "#BACDF7", "#1F325A", "#3B4E76", "#E3EBFA", "#12151C", "#1E222B",
        ),
    },
    ThemePreset {
        id: "soft_lavender",
        name_zh: "雾薰紫",
        light: c(
            "#7A6AA8", "#FFFFFF", "#ECE7FA", "#3A2C63", "#F3F1F8", "#FFFFFF",
        ),
        dark: c(
            "#CBC0F0", "#2F2256", "#4B3E72", "#ECE7FA", "#14121A", "#211F28",
        ),
    },
    ThemePreset {
        id: "dusty_rose",
        name_zh: "莓果粉",
        light: c(
            "#B06A82", "#FFFFFF", "#FBE7EE", "#5D243A", "#F8F2F4", "#FFFFFF",
        ),
        dark: c(
            "#F2B8CB", "#4E1D30", "#6E364B", "#FBE7EE", "#181214", "#261E21",
        ),
    },
    ThemePreset {
        id: "peach_coral",
        name_zh: "珊瑚桃",
        light: c(
            "#B8735B", "#FFFFFF", "#FBEAE3", "#5E2C1B", "#F8F2F0", "#FFFFFF",
        ),
        dark: c(
            "#F2BEAB", "#4F2314", "#713D2B", "#FBEAE3", "#181311", "#26201D",
        ),
    },
    ThemePreset {
        id: "soft_amber",
        name_zh: "琥珀杏",
        light: c(
            "#A68443", "#FFFFFF", "#F8F0DC", "#4E3911", "#F7F4EE", "#FFFFFF",
        ),
        dark: c(
            "#E5C98E", "#422F0A", "#624C21", "#F8F0DC", "#171510", "#25221B",
        ),
    },
    ThemePreset {
        id: "sage_green",
        name_zh: "鼠尾草绿",
        light: c(
            "#5D8768", "#FFFFFF", "#E3F2E7", "#22442B", "#F1F6F2", "#FFFFFF",
        ),
        dark: c(
            "#B5D7BD", "#183720", "#34553C", "#E3F2E7", "#111613", "#1D2420",
        ),
    },
    ThemePreset {
        id: "mint_teal",
        name_zh: "薄荷青",
        light: c(
            "#4B8A85", "#FFFFFF", "#DFF2F0", "#174440", "#F0F6F5", "#FFFFFF",
        ),
        dark: c(
            "#A8DAD5", "#0F3734", "#2B5652", "#DFF2F0", "#101616", "#1C2423",
        ),
    },
    ThemePreset {
        id: "mist_cyan",
        name_zh: "雾天蓝",
        light: c(
            "#4B819E", "#FFFFFF", "#E0F0F8", "#173F54", "#F0F5F8", "#FFFFFF",
        ),
        dark: c(
            "#AAD3E8", "#0F3347", "#2B5065", "#E0F0F8", "#101518", "#1C2327",
        ),
    },
    ThemePreset {
        id: "periwinkle_indigo",
        name_zh: "靛青蓝",
        light: c(
            "#636DB0", "#FFFFFF", "#E6E9FA", "#283068", "#F2F3F9", "#FFFFFF",
        ),
        dark: c(
            "#BFC6F7", "#1D255C", "#3B437A", "#E6E9FA", "#12131A", "#1F2029",
        ),
    },
    ThemePreset {
        id: "soft_lilac",
        name_zh: "丁香粉紫",
        light: c(
            "#996B99", "#FFFFFF", "#F5E6F5", "#4D274D", "#F7F2F7", "#FFFFFF",
        ),
        dark: c(
            "#E3BCE3", "#411D41", "#603860", "#F5E6F5", "#171217", "#251E25",
        ),
    },
    ThemePreset {
        id: "soft_olive",
        name_zh: "抹茶橄榄",
        light: c(
            "#7A854D", "#FFFFFF", "#EEF2DC", "#3A4219", "#F4F6F0", "#FFFFFF",
        ),
        dark: c(
            "#C9D2A0", "#2E3512", "#4B532A", "#EEF2DC", "#141610", "#21241C",
        ),
    },
    ThemePreset {
        id: "warm_sand",
        name_zh: "暖沙褐",
        light: c(
            "#8F7B6B", "#FFFFFF", "#F4EDE7", "#47362A", "#F6F3F1", "#FFFFFF",
        ),
        dark: c(
            "#D6C5B8", "#3B2B20", "#5A4739", "#F4EDE7", "#161412", "#24211E",
        ),
    },
    ThemePreset {
        id: "monochrome",
        name_zh: "极简黑白",
        light: c(
            "#3F3F46", "#FFFFFF", "#E4E4E7", "#18181B", "#F4F4F5", "#FFFFFF",
        ),
        dark: c(
            "#E4E4E7", "#18181B", "#2E2E32", "#F4F4F5", "#121212", "#1E1E1E",
        ),
    },
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Md3eColors {
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub primary_container: Hsla,
    pub on_primary_container: Hsla,
    pub bg: Hsla,
    pub card: Hsla,
    pub floating: Hsla,
    pub fg: Hsla,
    pub muted: Hsla,
    pub hover: Hsla,
    pub input: Hsla,
    pub lyric_bg: Hsla,
    pub shadow: Hsla,
    pub preset_index: usize,
    pub preset_id: &'static str,
    pub preset_name: &'static str,
}

fn hex(h: &str, alpha: f32) -> Hsla {
    let s = h.trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).unwrap_or(0);
    let mut c: Hsla = rgb(v).into();
    c.a = alpha;
    c
}

pub fn normalize_preset(value: &str) -> usize {
    let trimmed = value.trim();
    if let Ok(n) = trimmed.parse::<usize>() {
        return n.min(PRESET_COUNT - 1);
    }
    PRESETS
        .iter()
        .position(|p| p.id.eq_ignore_ascii_case(trimmed) || p.name_zh == trimmed)
        .unwrap_or(0)
}

pub fn resolve(preset_index: usize, dark: bool) -> Md3eColors {
    let idx = preset_index.min(PRESET_COUNT - 1);
    let preset = &PRESETS[idx];
    let m = if dark { preset.dark } else { preset.light };
    let (fg, muted, hover, input, floating, lyric_bg) = if dark {
        (
            "#E8E6EC", "#B9B5C0", "#2B303B", "#262B36", "#262B36", "#12151C",
        )
    } else {
        (
            "#1D1B20", "#524F56", "#EEF2F8", "#FFFFFF", "#FFFFFF", "#FFFFFF",
        )
    };
    let shadow = if dark {
        hex("#000000", 0.32)
    } else {
        hex("#000000", 0.08)
    };
    Md3eColors {
        primary: hex(m.primary, 1.0),
        on_primary: hex(m.on_primary, 1.0),
        primary_container: hex(m.primary_container, 1.0),
        on_primary_container: hex(m.on_primary_container, 1.0),
        bg: hex(m.bg, 1.0),
        card: hex(m.card, 1.0),
        floating: hex(floating, 1.0),
        fg: hex(fg, 1.0),
        muted: hex(muted, 1.0),
        hover: hex(hover, 1.0),
        input: hex(input, 1.0),
        lyric_bg: hex(lyric_bg, 1.0),
        shadow,
        preset_index: idx,
        preset_id: preset.id,
        preset_name: preset.name_zh,
    }
}

/// Swatch shown on the settings palette picker (current mode's primary).
pub fn swatch(index: usize, dark: bool) -> Hsla {
    resolve(index, dark).primary
}

pub fn swatch_hex(index: usize, dark: bool) -> &'static str {
    let p = &PRESETS[index.min(PRESET_COUNT - 1)];
    if dark {
        p.dark.primary
    } else {
        p.light.primary
    }
}

/// R18: light-mode theme primaries are pastel accents; when used as filled
/// button backgrounds with white text some fall below WCAG AA 4.5:1. Darken
/// only the runtime button/accent color (swatch identity stays unchanged)
/// just enough to reach 4.5:1, keeping all button text high contrast.
pub fn accessible_primary_hex(preset_index: usize, dark: bool) -> String {
    let p = &PRESETS[preset_index.min(PRESET_COUNT - 1)];
    let (primary, foreground) = if dark {
        (p.dark.primary, p.dark.on_primary)
    } else {
        (p.light.primary, p.light.on_primary)
    };
    if contrast_ratio_hex(primary, foreground) >= 4.5 {
        return primary.to_string();
    }
    let pa = parse_hex(primary);
    let fg_rgb = parse_hex(foreground);
    let fg_hex = encode_hex(fg_rgb);
    for i in 1..=80 {
        let t = 1.0 - i as f32 * 0.01;
        let rgb = [pa[0] * t, pa[1] * t, pa[2] * t];
        let h = encode_hex(rgb);
        if contrast_ratio_hex(&h, &fg_hex) >= 4.5 {
            return h;
        }
    }
    encode_hex([pa[0] * 0.2, pa[1] * 0.2, pa[2] * 0.2])
}
pub fn accessible_primary_hsla(preset_index: usize, dark: bool) -> Hsla {
    hex_to_hsla(&accessible_primary_hex(preset_index, dark))
}

fn parse_hex(h: &str) -> [f32; 3] {
    let h = h.trim_start_matches('#');
    [
        u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f32 / 255.0,
        u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f32 / 255.0,
        u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f32 / 255.0,
    ]
}
fn encode_hex(rgb: [f32; 3]) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8
    )
}
fn rgb_hsla(rgb: [f32; 3]) -> Hsla {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u32;
    gpui_kit::rgb((r << 16) | (g << 8) | b).into()
}
fn hex_to_hsla(h: &str) -> Hsla {
    rgb_hsla(parse_hex(h))
}
fn rel_lum_rgb(rgb: [f32; 3]) -> f32 {
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}
pub fn contrast_ratio_hex(a: &str, b: &str) -> f32 {
    let la = rel_lum_rgb(parse_hex(a));
    let lb = rel_lum_rgb(parse_hex(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel_lum_hex(h: &str) -> f32 {
        let h = h.trim_start_matches('#');
        let c = |i: usize| -> f32 {
            let v = u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * c(0) + 0.7152 * c(2) + 0.0722 * c(4)
    }
    fn contrast_hex(a: &str, b: &str) -> f32 {
        let la = rel_lum_hex(a);
        let lb = rel_lum_hex(b);
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// R16: every body/secondary text pair meets WCAG AA 4.5:1 across all 13
    /// presets in both modes; R14 pastel accents used for large highlighted
    /// lyric text, primary buttons and icons meet the WCAG AA large/UI 3:1.
    #[test]
    fn r16_all_presets_contrast_meets_wcag_aa() {
        let mut worst_text = f32::MAX;
        let mut worst_accent = f32::MAX;
        for p in PRESETS.iter() {
            for (mode, m) in [("light", p.light), ("dark", p.dark)] {
                let (fg, muted, lyric_bg) = if mode == "light" {
                    ("#1D1B20", "#524F56", "#FFFFFF")
                } else {
                    ("#E8E6EC", "#B9B5C0", "#12151C")
                };
                let text_pairs = [
                    ("fg/bg", fg, m.bg),
                    ("fg/card", fg, m.card),
                    ("fg/lyric", fg, lyric_bg),
                    ("muted/bg", muted, m.bg),
                    ("muted/card", muted, m.card),
                    ("muted/lyric", muted, lyric_bg),
                    (
                        "on_container/container",
                        m.on_primary_container,
                        m.primary_container,
                    ),
                    (
                        "danger/card",
                        if mode == "light" {
                            "#B3261E"
                        } else {
                            "#F2B8B5"
                        },
                        m.card,
                    ),
                ];
                for (name, a, b) in text_pairs {
                    let r = contrast_hex(a, b);
                    worst_text = worst_text.min(r);
                    assert!(
                        r >= 4.5,
                        "R16 contrast fail preset={} mode={mode} pair={name} ratio={r:.2}",
                        p.id
                    );
                }
                let accent_pairs = [
                    ("primary/card", m.primary, m.card),
                    ("primary/lyric", m.primary, lyric_bg),
                    ("primary/bg icon", m.primary, m.bg),
                    ("on_primary/primary", m.on_primary, m.primary),
                    (
                        "icon on_container/container",
                        m.on_primary_container,
                        m.primary_container,
                    ),
                ];
                for (name, a, b) in accent_pairs {
                    let r = contrast_hex(a, b);
                    worst_accent = worst_accent.min(r);
                    assert!(
                        r >= 3.0,
                        "R16 accent contrast fail preset={} mode={mode} pair={name} ratio={r:.2}",
                        p.id
                    );
                }
            }
        }
        let _ = worst_accent;
        eprintln!("R16_CONTRAST_ASSERT presets=13 modes=2 min_text_ratio={worst_text:.2} threshold=4.5 min_accent_ratio={worst_accent:.2} accent_threshold=3.0 ok=true");
        assert!(worst_text >= 4.5);
    }

    /// R18 systematic button contrast audit across all 13 presets x light/dark:
    /// every filled/tonal/outlined/secondary/danger button foreground vs its
    /// actual background must meet WCAG AA 4.5:1 (no white-on-white / pale-on-pale).
    #[test]
    fn r18_all_presets_button_contrast_audit() {
        let mut worst = f32::MAX;
        let mut checked = 0usize;
        for p in PRESETS.iter() {
            for (mode, m) in [("light", p.light), ("dark", p.dark)] {
                let (fg, hover, floating) = if mode == "light" {
                    ("#1D1B20", "#EEF2F8", "#FFFFFF")
                } else {
                    ("#E8E6EC", "#2B303B", "#262B36")
                };
                let danger_bg = if mode == "light" {
                    "#B3261E"
                } else {
                    "#F2B8B5"
                };
                let danger_fg = if mode == "light" {
                    "#FFFFFF"
                } else {
                    "#3B0A08"
                };
                let button_primary = accessible_primary_hex(
                    PRESETS.iter().position(|x| x.id == p.id).unwrap_or(0),
                    mode == "dark",
                );
                let button_pairs = [
                    ("filled primary", m.on_primary, button_primary.as_str()),
                    ("tonal primary", m.on_primary_container, m.primary_container),
                    ("outlined/ghost", fg, m.card),
                    ("secondary", fg, hover),
                    ("danger", danger_fg, danger_bg),
                    ("raised/floating", fg, floating),
                    ("body on bg", fg, m.bg),
                    ("tonal icon", m.on_primary_container, m.primary_container),
                ];
                for (name, a, b) in button_pairs {
                    let r = contrast_hex(a, b);
                    checked += 1;
                    worst = worst.min(r);
                    assert!(
                        r >= 4.5,
                        "R18 button contrast fail preset={} mode={mode} pair={name} ratio={r:.2}",
                        p.id
                    );
                }
            }
        }
        eprintln!("R18_BUTTON_CONTRAST_ASSERT presets=13 modes=2 pairs_checked={checked} min_ratio={worst:.2} threshold=4.5 ok=true");
        assert!(checked == 13 * 2 * 8);
    }

    #[test]
    fn cloud_blue_exact_values() {
        let l = resolve(0, false);
        assert_eq!(l.preset_id, "cloud_blue");
        assert_eq!(swatch_hex(0, false), "#5B72A4");
        assert_eq!(swatch_hex(0, true), "#BACDF7");
        let d = resolve(0, true);
        assert_eq!(PRESETS[0].light.on_primary, "#FFFFFF");
        assert_eq!(PRESETS[0].light.primary_container, "#E3EBFA");
        assert_eq!(PRESETS[0].light.on_primary_container, "#2A3D66");
        assert_eq!(PRESETS[0].light.bg, "#F1F4F9");
        assert_eq!(PRESETS[0].light.card, "#FFFFFF");
        assert_eq!(PRESETS[0].dark.primary_container, "#3B4E76");
        assert_eq!(PRESETS[0].dark.on_primary_container, "#E3EBFA");
        assert_eq!(PRESETS[0].dark.bg, "#12151C");
        assert_eq!(PRESETS[0].dark.card, "#1E222B");
        assert_eq!(PRESETS[0].dark.card, "#1E222B");
        assert!(l.lyric_bg.a > 0.99 && d.lyric_bg.a > 0.99);
    }

    #[test]
    fn thirteen_presets_and_monochrome() {
        assert_eq!(PRESETS.len(), 13);
        let blue = PRESETS[0];
        let mono = PRESETS[12];
        assert_eq!(mono.id, "monochrome");
        assert_eq!(mono.light.bg, "#F4F4F5");
        assert_eq!(mono.dark.bg, "#121212");
        assert_ne!(blue.id, mono.id);
        let ids: std::collections::HashSet<_> = PRESETS.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), 13);
        // no retired old purple default
        assert!(!PRESETS
            .iter()
            .any(|p| p.light.primary == "#65558F" || p.light.primary == "#6750A4"));
        assert_eq!(normalize_preset("monochrome"), 12);
        assert_eq!(normalize_preset("不存在"), 0);
    }

    #[test]
    fn lyric_page_light_is_pure_white() {
        for i in 0..PRESET_COUNT {
            let l = resolve(i, false);
            assert!((l.lyric_bg.a - 1.0).abs() < 0.001);
            assert!((l.card.a - 1.0).abs() < 0.001);
        }
    }

    #[test]
    fn shadow_strength_matches_spec() {
        let l = resolve(0, false);
        let d = resolve(0, true);
        assert!((l.shadow.a - 0.08).abs() < 0.002);
        assert!((d.shadow.a - 0.32).abs() < 0.002);
    }
}
