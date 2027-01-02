#![allow(unused_imports)]
//! 1:1 port of CirrusMusic `ui/controls/Slider.qml`, `WaveLine.qml` and
//! `shaders/wave.frag` (MIT, commit 207ddd179c736279f8e2101e4f4278b6de22701b).
//! Slider: 6px gap before/after handle, 2px inner radius, round-handle dot
//! max(12, trackHeight+10), handle bar target pressed||focus ? 2 : 4,
//! handleX = left + 2 + pos*(avail-4), right-end 4x4 dot.
//! WaveLine: sine stroke 4px round caps, amplitude 3px, wavelength 32px,
//! speed 32px/s; playing waves on the played LEFT side and the unplayed RIGHT
//! side is a clean straight line; paused spring SLOW_EFFECTS (800/1.0) folds
//! amplitude to 0; dragging seeks without rebounding until real release.
pub use crate::components::{
    wave_side_y, wave_y, WAVE_AMPLITUDE, WAVE_SPEED_PX_S, WAVE_THICKNESS, WAVE_WAVELENGTH,
};
pub const SLIDER_GAP: f32 = 6.0;
pub const SLIDER_INNER_RADIUS: f32 = 2.0;
pub const SLIDER_HANDLE_WIDTH_IDLE: f32 = 4.0;
pub const SLIDER_HANDLE_WIDTH_PRESSED: f32 = 2.0;
pub const SLIDER_STOP_DOT: f32 = 4.0;
pub const WAVE_LINE_THICKNESS: f32 = 4.0;
pub const STOP_DOT: f32 = SLIDER_STOP_DOT;
pub const VOLUME_TRACK_HEIGHT: f32 = 4.0;
pub const VOLUME_HANDLE_HEIGHT: f32 = 16.0;
pub const WAVE_TRACK_THICKNESS: f32 = 3.5;
pub const WAVE_HANDLE_HEIGHT: f32 = 20.0;

/// Left/right geometry around the handle. The played wave ends `gap/2`
/// before handle_x and the unplayed straight line starts `gap/2` after it,
/// giving a real 6px physical separation between the two segments.
pub fn split_around_handle(handle_x: f32, w: f32) -> (f32, f32) {
    let half = SLIDER_GAP * 0.5;
    let left_end = (handle_x - half).clamp(0.0, w);
    let right_start = (handle_x + half).clamp(0.0, w);
    (left_end, right_start.max(left_end))
}

pub fn handle_width(pressed: bool, focused: bool) -> f32 {
    if pressed || focused {
        SLIDER_HANDLE_WIDTH_PRESSED
    } else {
        SLIDER_HANDLE_WIDTH_IDLE
    }
}

pub fn handle_x(width: f32, progress: f32) -> f32 {
    (2.0 + progress.clamp(0.0, 1.0) * (width - 4.0)).clamp(0.0, width)
}
