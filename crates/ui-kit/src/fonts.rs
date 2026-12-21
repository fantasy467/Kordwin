use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

const CJK_CANDIDATES: [&str; 8] = [
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
    "C:\\Windows\\Fonts\\msyh.ttc",
    "C:\\Windows\\Fonts\\msyh.ttf",
    "C:\\Windows\\Fonts\\simhei.ttf",
    "C:\\Windows\\Fonts\\simsun.ttc",
    "C:\\Windows\\Fonts\\segoeui.ttf",
];

/// Load a CJK-capable font at runtime so Chinese text never renders as tofu.
/// Returns true when a font was installed.
pub fn install_cjk_font(ctx: &egui::Context) -> bool {
    for path in CJK_CANDIDATES {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert(
                "kordwin-cjk".to_owned(),
                Arc::new(FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "kordwin-cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("kordwin-cjk".to_owned());
            ctx.set_fonts(fonts);
            return true;
        }
    }
    false
}
