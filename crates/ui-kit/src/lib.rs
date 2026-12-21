//! Kordwin Material 3 Expressive UI kit (egui 0.31).
//!
//! P6-R1 replaces the legacy translucent look with pure tonal M3E foundations:
//! color roles + HCT dynamic color, dual typography scale, shape library,
//! a frame-driven spring motion engine and Painter-vector components.

pub mod color;
pub mod components;
pub mod fonts;
pub mod i18n;
pub mod i18n_en;
pub mod layout;
pub mod motion;
pub mod shape;
pub mod style;
pub mod theme;
pub mod typography;
pub mod widgets;

pub use color::{ColorRoles, ToneKind};
pub use i18n::{lang, set_lang, status_label, status_tip, t, t_lang, Key, Lang};
pub use style::{apply_style, install_style};
pub use theme::{ThemeId, ThemeState};
