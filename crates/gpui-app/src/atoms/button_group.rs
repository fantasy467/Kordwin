#![allow(unused_imports)]
//! 1:1 port of CirrusMusic `ui/controls/ButtonGroupLayout.qml`,
//! `ButtonContainer.qml`, `ConnectedButtonGroup.qml` and `Button.qml`
//! (MIT, commit 207ddd179c736279f8e2101e4f4278b6de22701b).
//! 2px gap; pressed item expands +15%; neighbours shrink with
//! shrink_limit=max(0, 2*(side_padding-4)) so inner side padding >=4px stays;
//! outer corners h/2; inner corners toggled ? h/2 : down ? 4 : 8.
pub use crate::atoms::cirrus::{button_group_deltas, group_button_corner_radii, GroupPosition};
pub const BUTTON_GROUP_GAP: f32 = 2.0;
pub const BUTTON_GROUP_EXPAND_RATIO: f32 = 0.15;
pub const BUTTON_SIDE_PADDING_MIN: f32 = 4.0;
pub fn shrink_limit(side_padding: f32) -> f32 {
    (2.0 * (side_padding - BUTTON_SIDE_PADDING_MIN)).max(0.0)
}
pub fn inner_corner_radius(h: f32, toggled: bool, down: bool) -> f32 {
    if toggled {
        h * 0.5
    } else if down {
        4.0
    } else {
        8.0
    }
}
