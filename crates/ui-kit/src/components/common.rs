//! Shared painting helpers for M3E components.

use egui::{Color32, CornerRadius, Id, Painter, Rect, Response, Stroke, Ui};

use crate::color::ColorRoles;
use crate::motion::{spring_value, MotionKind, MotionScheme};
use crate::shape::{paint_focus_ring, paint_shape, ShapeKind};

/// Keyboard focus ring stroke width (logical px) — always >= 2px.
pub const FOCUS_RING_WIDTH: f32 = 2.0;

/// Apply alpha to a color without touching the theme.
pub fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

/// Draw a translucent M3 tonal state layer (hover/press/selected).
pub fn paint_state_layer(
    painter: &Painter,
    rect: Rect,
    kind: ShapeKind,
    color: Color32,
    alpha: f32,
    ppp: f32,
) {
    if alpha <= 0.002 {
        return;
    }
    paint_shape(
        painter,
        rect,
        kind,
        with_alpha(color, alpha),
        Stroke::NONE,
        ppp,
    );
}

/// Visible focus ring around `rect` using the theme focus-role color.
pub fn paint_focus(painter: &Painter, rect: Rect, kind: ShapeKind, roles: &ColorRoles, ppp: f32) {
    paint_focus_ring(painter, rect, kind, roles.focus_ring, ppp);
}

/// Allocate space for a custom widget and re-register its stable interactive id.
pub fn allocate_interactive(
    ui: &mut Ui,
    size: egui::Vec2,
    id: Id,
    sense: egui::Sense,
) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let resp = ui.interact(rect, id, sense);
    (rect, resp)
}

/// Spring progress helper returning 0..1 for a boolean target.
pub fn spring01(ui: &Ui, id: Id, target: bool, kind: MotionKind, reduced_motion: bool) -> f32 {
    let target = if target { 1.0 } else { 0.0 };
    spring_value(
        ui.ctx(),
        id,
        target,
        MotionScheme::EXPRESSIVE.token(kind),
        reduced_motion,
    )
    .clamp(0.0, 1.15)
}

/// Whether a focused custom control should activate from Enter/Space.
pub fn keyboard_activate(ui: &Ui, response: &Response) -> bool {
    response.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
}

/// Padded text metrics helper.
pub fn text_galley(
    ui: &Ui,
    text: &str,
    role: crate::typography::TypeRole,
    emphasized: bool,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let font = crate::typography::font_id(role, emphasized);
    ui.painter().layout_no_wrap(text.to_owned(), font, color)
}

/// Rounded rect corner radius helper for built-in frames.
pub fn corner(radius: u8) -> CornerRadius {
    CornerRadius::same(radius)
}
