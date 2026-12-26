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

#[cfg(test)]
mod tests {
    use super::*;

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
