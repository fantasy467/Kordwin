//! Kordwin UI kit: design tokens (graphite glass palette), zh-CN i18n table,
//! CJK font loader and small reusable widgets.

pub mod fonts;
pub mod i18n;
pub mod i18n_en;
pub mod layout;
pub mod motion;
pub mod theme;
pub mod tokens;
pub mod widgets;

pub use i18n::{lang, set_lang, status_label, status_tip, t, t_lang, Key, Lang};
pub use tokens::{apply_style, Tokens};
