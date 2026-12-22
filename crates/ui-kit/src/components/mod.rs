//! Material 3 Expressive component library painted with egui's Painter.
//!
//! Every component reads [`crate::theme::roles_ui`] and drives animation
//! through [`crate::motion`] springs; no component embeds a raw color.

pub mod button;
pub mod button_group;
pub mod common;
pub mod controls;
pub mod fab;
pub mod floating_toolbar;
pub mod icons;
pub mod loading;
pub mod nav;
pub mod split_button;
pub mod wavy_progress;

pub use button::{card, expressive_button, icon_button, ButtonKind};
pub use button_group::button_group;
pub use controls::{m3e_slider, text_field};
pub use fab::{fab_menu, fab_menu_in, toggle_fab, FabAction};
pub use floating_toolbar::{floating_toolbar, floating_toolbar_in};
pub use icons::{paint_icon, Icon};
pub use loading::loading_indicator;
pub use nav::{adaptive_navigation, navigation_rail, short_navigation_bar, NavItem, NavLayout};
pub use split_button::{split_button, SplitButtonAction};
pub use wavy_progress::wavy_progress;
