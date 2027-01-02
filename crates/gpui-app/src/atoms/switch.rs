#![allow(unused_imports)]
//! 1:1 port of CirrusMusic `ui/controls/Switch.qml` (MIT, commit
//! 207ddd179c736279f8e2101e4f4278b6de22701b): three spring channels
//! (selection defaultEffects 1600/1.0; position+handle fastSpatial 800/0.6),
//! interrupted retarget preserves velocity, handle down?/on/off =
//! 28/24/16 on upstream 52x32 track with border 2*(1-selection).
//!
//! R20 product-gate override (documented in P9-R20-report.md): compact track
//! 40x22 and handles 24/20/14 so it fits the 52px settings rows; OFF keeps a
//! clear 2px outline + light surface + deep-gray handle; ON uses primary track
//! with zero outline + on-primary handle. All three springs and colour mixing
//! logic stay 1:1.
pub use crate::atoms::cirrus::{ui_switch_frame, SwitchFrame, SwitchSprings};
pub const SWITCH_TRACK_W: f32 = 40.0;
pub const SWITCH_TRACK_H: f32 = 22.0;
pub const SWITCH_TRACK_RADIUS: f32 = 11.0;
pub const SWITCH_HANDLE_OFF: f32 = 14.0;
pub const SWITCH_HANDLE_ON: f32 = 20.0;
pub const SWITCH_HANDLE_DOWN: f32 = 24.0;
pub const SWITCH_OUTLINE_WIDTH: f32 = 2.0;
pub const SWITCH_HANDLE_CENTER_OFF: f32 = 11.0;
pub const SWITCH_HANDLE_CENTER_SPAN: f32 = 15.0;
pub const SWITCH_UPSTREAM_TRACK_W: f32 = 52.0;
pub const SWITCH_UPSTREAM_TRACK_H: f32 = 32.0;
