//! Material 3 Expressive dual type scale: Regular + Emphasized.
//!
//! The scale is kept as data so components, style setup and tests share one
//! source of truth. CJK glyphs come from runtime system-font fallback; the
//! crate does not bundle large CJK font files.

use egui::{FontFamily, FontId, TextStyle};
use std::sync::Arc;

/// Named font families registered by [`crate::fonts::install_fonts`].
pub const FAMILY_REGULAR: &str = "kordwin-regular";
pub const FAMILY_MEDIUM: &str = "kordwin-medium";
pub const FAMILY_SEMIBOLD: &str = "kordwin-semibold";
pub const FAMILY_BOLD: &str = "kordwin-bold";

/// Font weight token. Families are registered separately because egui 0.31
/// `FontId` does not carry a variable-weight axis; a dedicated family per
/// weight gives real multi-weight rendering on both Linux and Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FontWeight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl FontWeight {
    pub fn numeric(self) -> u16 {
        match self {
            Self::Regular => 400,
            Self::Medium => 500,
            Self::SemiBold => 600,
            Self::Bold => 700,
        }
    }

    pub fn family_name(self) -> &'static str {
        match self {
            Self::Regular => FAMILY_REGULAR,
            Self::Medium => FAMILY_MEDIUM,
            Self::SemiBold => FAMILY_SEMIBOLD,
            Self::Bold => FAMILY_BOLD,
        }
    }
}

/// Semantic typography role on the M3 expressive scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeRole {
    DisplayLarge,
    DisplayMedium,
    DisplaySmall,
    HeadlineLarge,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
}

impl TypeRole {
    pub const ALL: [TypeRole; 15] = [
        Self::DisplayLarge,
        Self::DisplayMedium,
        Self::DisplaySmall,
        Self::HeadlineLarge,
        Self::HeadlineMedium,
        Self::HeadlineSmall,
        Self::TitleLarge,
        Self::TitleMedium,
        Self::TitleSmall,
        Self::BodyLarge,
        Self::BodyMedium,
        Self::BodySmall,
        Self::LabelLarge,
        Self::LabelMedium,
        Self::LabelSmall,
    ];
}

/// Resolved type style (size, line height, weight, tracking).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeStyle {
    pub size: f32,
    pub line_height: f32,
    pub weight: FontWeight,
    pub letter_spacing: f32,
}

impl TypeStyle {
    pub fn font_id(&self) -> FontId {
        FontId::new(
            self.size,
            FontFamily::Name(Arc::from(self.weight.family_name())),
        )
    }
}

/// Resolve a role and emphasis flag to concrete metrics.
///
/// Emphasized styles use heavier weight and slightly tighter tracking, while
/// display/headline sizes are intentionally larger than baseline M3 so song
/// titles and primary actions read with stronger hierarchy.
pub fn text_style(role: TypeRole, emphasized: bool) -> TypeStyle {
    let (size, line_height, regular_weight, emph_weight, tracking, emph_tracking) = match role {
        TypeRole::DisplayLarge => (
            60.0,
            66.0,
            FontWeight::Regular,
            FontWeight::Bold,
            -0.25,
            -0.6,
        ),
        TypeRole::DisplayMedium => (
            48.0,
            56.0,
            FontWeight::Regular,
            FontWeight::Bold,
            -0.15,
            -0.4,
        ),
        TypeRole::DisplaySmall => (
            40.0,
            48.0,
            FontWeight::Regular,
            FontWeight::SemiBold,
            0.0,
            -0.2,
        ),
        TypeRole::HeadlineLarge => (36.0, 44.0, FontWeight::Regular, FontWeight::Bold, 0.0, -0.2),
        TypeRole::HeadlineMedium => (
            30.0,
            38.0,
            FontWeight::Regular,
            FontWeight::SemiBold,
            0.0,
            -0.1,
        ),
        TypeRole::HeadlineSmall => (
            26.0,
            34.0,
            FontWeight::Regular,
            FontWeight::SemiBold,
            0.0,
            0.0,
        ),
        TypeRole::TitleLarge => (24.0, 30.0, FontWeight::Medium, FontWeight::Bold, 0.0, 0.0),
        TypeRole::TitleMedium => (
            18.0,
            26.0,
            FontWeight::Medium,
            FontWeight::SemiBold,
            0.1,
            0.0,
        ),
        TypeRole::TitleSmall => (
            15.0,
            22.0,
            FontWeight::Medium,
            FontWeight::SemiBold,
            0.1,
            0.05,
        ),
        TypeRole::BodyLarge => (
            16.0,
            24.0,
            FontWeight::Regular,
            FontWeight::SemiBold,
            0.15,
            0.1,
        ),
        TypeRole::BodyMedium => (
            14.0,
            20.0,
            FontWeight::Regular,
            FontWeight::SemiBold,
            0.25,
            0.15,
        ),
        TypeRole::BodySmall => (
            12.0,
            16.0,
            FontWeight::Regular,
            FontWeight::SemiBold,
            0.3,
            0.2,
        ),
        TypeRole::LabelLarge => (
            15.0,
            20.0,
            FontWeight::Medium,
            FontWeight::SemiBold,
            0.1,
            0.0,
        ),
        TypeRole::LabelMedium => (
            13.0,
            18.0,
            FontWeight::Medium,
            FontWeight::SemiBold,
            0.3,
            0.15,
        ),
        TypeRole::LabelSmall => (
            11.0,
            16.0,
            FontWeight::Medium,
            FontWeight::SemiBold,
            0.4,
            0.25,
        ),
    };
    TypeStyle {
        size,
        line_height,
        weight: if emphasized {
            emph_weight
        } else {
            regular_weight
        },
        letter_spacing: if emphasized { emph_tracking } else { tracking },
    }
}

/// Convenience helper: a `TextStyle`-compatible font id for a role.
pub fn font_id(role: TypeRole, emphasized: bool) -> FontId {
    text_style(role, emphasized).font_id()
}

/// Build the egui text-style map from the M3 scale.
///
/// Only styles actually used by egui's built-in widgets are mapped; custom
/// components use [`font_id`] directly for their role.
pub fn egui_text_styles() -> std::collections::BTreeMap<TextStyle, FontId> {
    let mut map = std::collections::BTreeMap::new();
    map.insert(TextStyle::Heading, font_id(TypeRole::HeadlineMedium, true));
    map.insert(TextStyle::Body, font_id(TypeRole::BodyLarge, false));
    map.insert(TextStyle::Button, font_id(TypeRole::LabelLarge, false));
    map.insert(TextStyle::Small, font_id(TypeRole::BodySmall, false));
    map.insert(TextStyle::Monospace, FontId::monospace(13.0));
    map
}

/// Draw single-line text with M3 typography into a clipped rect; helper shared
/// by custom painted components.
pub fn paint_text(
    painter: &egui::Painter,
    pos: egui::Pos2,
    text: &str,
    role: TypeRole,
    emphasized: bool,
    color: egui::Color32,
) -> egui::Rect {
    let style = text_style(role, emphasized);
    let galley = painter.layout_no_wrap(text.to_owned(), style.font_id(), color);
    let rect = egui::Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_scale_hierarchy_and_line_heights_are_valid() {
        let groups: &[(&[TypeRole], &str)] = &[
            (
                &[
                    TypeRole::DisplayLarge,
                    TypeRole::DisplayMedium,
                    TypeRole::DisplaySmall,
                ],
                "display",
            ),
            (
                &[
                    TypeRole::HeadlineLarge,
                    TypeRole::HeadlineMedium,
                    TypeRole::HeadlineSmall,
                ],
                "headline",
            ),
            (
                &[
                    TypeRole::TitleLarge,
                    TypeRole::TitleMedium,
                    TypeRole::TitleSmall,
                ],
                "title",
            ),
            (
                &[
                    TypeRole::BodyLarge,
                    TypeRole::BodyMedium,
                    TypeRole::BodySmall,
                ],
                "body",
            ),
            (
                &[
                    TypeRole::LabelLarge,
                    TypeRole::LabelMedium,
                    TypeRole::LabelSmall,
                ],
                "label",
            ),
        ];
        for (roles, name) in groups {
            for r in *roles {
                let s = text_style(*r, false);
                let e = text_style(*r, true);
                assert!(s.size > 0.0, "{name}: non-positive size");
                assert!(s.line_height >= s.size, "{name}: line height below size");
                assert_eq!(s.line_height, e.line_height);
                assert!(
                    e.weight.numeric() >= s.weight.numeric(),
                    "{name}: emphasized not heavier"
                );
            }
            for pair in roles.windows(2) {
                assert!(
                    text_style(pair[0], false).size > text_style(pair[1], false).size,
                    "{name}: scale must strictly decrease"
                );
            }
        }
        assert!(
            text_style(TypeRole::DisplayLarge, false).size
                > text_style(TypeRole::HeadlineLarge, false).size
        );
        assert!(
            text_style(TypeRole::HeadlineLarge, false).size
                > text_style(TypeRole::TitleLarge, false).size
        );
        assert!(
            text_style(TypeRole::TitleLarge, false).size
                > text_style(TypeRole::BodyLarge, false).size
        );
        assert!(
            text_style(TypeRole::BodyLarge, false).size
                > text_style(TypeRole::LabelLarge, false).size
        );
    }

    #[test]
    fn text_style_helper_covers_every_role_and_emphasis_uses_real_weight() {
        for role in TypeRole::ALL {
            let r = text_style(role, false);
            let e = text_style(role, true);
            assert_ne!(
                r.weight,
                FontWeight::Bold,
                "{role:?} regular unexpectedly bold"
            );
            assert!(
                e.weight == FontWeight::SemiBold || e.weight == FontWeight::Bold,
                "{role:?} emphasized weight too light: {:?}",
                e.weight
            );
            assert_eq!(font_id(role, false), r.font_id());
            assert_eq!(
                r.font_id().family,
                FontFamily::Name(Arc::from(r.weight.family_name()))
            );
        }
        let map = egui_text_styles();
        assert_eq!(map.len(), 5);
        assert!(map.contains_key(&TextStyle::Heading));
    }
}
