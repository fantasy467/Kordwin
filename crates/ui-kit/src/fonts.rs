//! Runtime multi-weight font registration with CJK system fallback.
//!
//! No font files are bundled (zero repo/binary size cost). At startup we load
//! one lightweight modern sans file per weight (Regular / Medium / SemiBold /
//! Bold) from the host OS, register one named egui family per weight, and
//! append a single shared CJK fallback chain so Chinese text never renders as
//! tofu on Linux or Windows. Missing weights degrade to the regular weight.

use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

use crate::typography::{FAMILY_BOLD, FAMILY_MEDIUM, FAMILY_REGULAR, FAMILY_SEMIBOLD};

const LATIN_REGULAR: &[&str] = &[
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
];
const LATIN_MEDIUM: &[&str] = &[
    "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "C:\\Windows\\Fonts\\seguisb.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
];
const LATIN_SEMIBOLD: &[&str] = &[
    "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "C:\\Windows\\Fonts\\seguisb.ttf",
    "C:\\Windows\\Fonts\\segoeuib.ttf",
];
const LATIN_BOLD: &[&str] = &[
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "C:\\Windows\\Fonts\\segoeuib.ttf",
];

const CJK_FALLBACK: &[&str] = &[
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "C:\\Windows\\Fonts\\msyh.ttc",
    "C:\\Windows\\Fonts\\msyh.ttf",
    "C:\\Windows\\Fonts\\simhei.ttf",
    "C:\\Windows\\Fonts\\simsun.ttc",
];

fn first_existing(candidates: &'static [&'static str]) -> Option<(&'static str, Vec<u8>)> {
    for &path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                return Some((path, bytes));
            }
        }
    }
    None
}

fn insert_font(fonts: &mut FontDefinitions, key: &str, bytes: Vec<u8>) -> bool {
    if fonts.font_data.contains_key(key) {
        return false;
    }
    fonts
        .font_data
        .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
    true
}

/// Install the multi-weight Kordwin families plus a shared CJK fallback into
/// `ctx`. Idempotent per egui context. Returns true when at least one runtime
/// font file was loaded.
pub fn install_fonts(ctx: &egui::Context) -> bool {
    if ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::new("kordwin_fonts_installed"))
            .unwrap_or(false)
    }) {
        return true;
    }
    let mut fonts = FontDefinitions::default();
    let mut loaded_any = false;
    let mut cjk_key: Option<String> = None;
    if let Some((_path, bytes)) = first_existing(CJK_FALLBACK) {
        if insert_font(&mut fonts, "kordwin-cjk-regular", bytes) {
            cjk_key = Some("kordwin-cjk-regular".to_owned());
            loaded_any = true;
        }
    }
    let weights: [(&str, &'static [&'static str]); 4] = [
        (FAMILY_REGULAR, LATIN_REGULAR),
        (FAMILY_MEDIUM, LATIN_MEDIUM),
        (FAMILY_SEMIBOLD, LATIN_SEMIBOLD),
        (FAMILY_BOLD, LATIN_BOLD),
    ];
    let mut latin_keys: Vec<(String, Option<String>)> = Vec::new();
    for (family_name, candidates) in weights {
        let mut key = None;
        if let Some((_path, bytes)) = first_existing(candidates) {
            let k = format!("{family_name}-latin");
            if insert_font(&mut fonts, &k, bytes) {
                key = Some(k);
                loaded_any = true;
            }
        }
        latin_keys.push((family_name.to_owned(), key));
    }
    let regular_latin = latin_keys.first().and_then(|(_, k)| k.clone());
    let builtin: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family_name, latin_key) in &latin_keys {
        let mut chain: Vec<String> = Vec::new();
        if let Some(k) = latin_key.as_ref().or(regular_latin.as_ref()) {
            chain.push(k.clone());
        }
        if let Some(k) = &cjk_key {
            chain.push(k.clone());
        }
        for key in &builtin {
            if !chain.contains(key) {
                chain.push(key.clone());
            }
        }
        if !chain.is_empty() {
            fonts.families.insert(
                FontFamily::Name(Arc::from(family_name.as_str())),
                chain.clone(),
            );
        }
        if family_name == FAMILY_REGULAR && !chain.is_empty() {
            fonts.families.insert(FontFamily::Proportional, chain);
        }
    }
    if let Some(chain) = fonts.families.get(&FontFamily::Proportional).cloned() {
        let mono = fonts.families.entry(FontFamily::Monospace).or_default();
        for key in chain {
            if !mono.contains(&key) {
                mono.push(key);
            }
        }
    }
    ctx.set_fonts(fonts);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("kordwin_fonts_installed"), true));
    loaded_any
}

/// Whether the M3E named font families are active in the current egui pass.
/// `Context::set_fonts` takes effect at the start of the next pass, so callers
/// that paint inside a pass must wait one frame after installing.
pub fn fonts_active(ctx: &egui::Context) -> bool {
    ctx.fonts(|f| {
        f.families()
            .into_iter()
            .any(|fam| matches!(fam, FontFamily::Name(name) if &*name == FAMILY_BOLD))
    })
}

/// Backwards-compatible alias used by the app shell and kittest setup.
pub fn install_cjk_font(ctx: &egui::Context) -> bool {
    install_fonts(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weight_candidate_tables_cover_linux_and_windows() {
        for (name, latin) in [
            ("regular", LATIN_REGULAR),
            ("medium", LATIN_MEDIUM),
            ("semibold", LATIN_SEMIBOLD),
            ("bold", LATIN_BOLD),
        ] {
            assert!(
                latin.iter().any(|p| p.contains("C:\\Windows\\Fonts")),
                "{name}: missing Windows latin candidate"
            );
            assert!(
                latin.iter().any(|p| p.contains("/usr/share/fonts")),
                "{name}: missing Linux latin candidate"
            );
        }
        assert!(CJK_FALLBACK.iter().any(|p| p.contains("NotoSansCJK")));
        assert!(CJK_FALLBACK
            .iter()
            .any(|p| p.contains("C:\\Windows\\Fonts")));
    }
}
