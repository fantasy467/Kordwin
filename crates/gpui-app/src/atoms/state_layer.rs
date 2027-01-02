#![allow(unused_imports)]
//! 1:1 port of CirrusMusic `ui/controls/StateLayer.qml` + `shaders/ripple.frag`
//! (MIT, commit 207ddd179c736279f8e2101e4f4278b6de22701b).
//! Hover overlay alpha 0..0.08 (FAST_EFFECTS 3800/1.0); pressed ripple is a
//! four-independent-radius rounded-box SDF (`sdRoundBox` with vec4 radii),
//! pointer-origin circle radius max(w,h)*0.15 -> farthest-corner+10 over 225ms
//! OutCubic, fadeIn 75ms -> 0.10, fadeOut 150ms -> 0.
pub use crate::atoms::cirrus::{
    ripple_clipped_radii, ripple_coverage_point, rounded_box_sdf, rounded_polygon_radii,
    RoundedRadii,
};
pub use crate::components::{
    hover_layer_alpha, ripple_alpha, ripple_radius, FAST_EFFECTS, HOVER_LAYER_ALPHA, RIPPLE_ALPHA,
};
pub const RIPPLE_DURATION_MS: f32 = 225.0;
pub const RIPPLE_FADE_IN_MS: f32 = 75.0;
pub const RIPPLE_FADE_OUT_MS: f32 = 150.0;
pub const STATE_LAYER_HOVER_ALPHA: f32 = 0.08;
pub const STATE_LAYER_PRESS_ALPHA: f32 = 0.10;
