#![allow(unused_imports)]
//! P9-R20 canonical CirrusMusic (MIT) / m3shapes (Apache-2.0) atom layer.
//!
//! Every visual atom in the app and the `--gallery` acceptance page resolves
//! through this module. Source files keep their upstream commit, path and any
//! R20 product-gate override in the header comments. App-level
//! `components::cirrus` re-exports `crate::atoms::cirrus`, so there is exactly
//! one implementation and no legacy egui/egui-kit widget path.
pub mod button_group;
pub mod cirrus;
pub mod loading;
pub mod m3e;
pub mod slider_wave;
pub mod spring_math;
pub mod state_layer;
pub mod switch;
pub mod widgets;

pub use cirrus::{
    button_group_deltas, group_button_corner_radii, ripple_clipped_radii, rounded_polygon_radii,
    ui_spring, ui_switch_frame, GroupPosition, RoundedRadii, SwitchFrame, SwitchSprings,
};
pub use spring_math::{spring_advance, spring_settle_seconds, RetargetSpring, SpringState};
