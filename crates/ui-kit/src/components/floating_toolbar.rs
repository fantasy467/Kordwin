//! Floating Toolbar — rounded capsule playback / batch bar floating above a
//! `surface_container` content plane. Pure tonal layering: no blur, no heavy
//! border; controls inside get generous breathing room.

use egui::{Id, Rect, Sense, Stroke, Ui, UiBuilder, Vec2};

use crate::components::common::spring01;
use crate::motion::MotionKind;
use crate::shape::{paint_shape, ShapeKind};
use crate::theme::roles_ui;

/// Standard floating toolbar at the bottom-center of the current screen.
pub fn floating_toolbar(
    ui: &mut Ui,
    id: Id,
    reduced_motion: bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    let screen = ui.ctx().screen_rect();
    let width = (screen.width() * 0.64).clamp(460.0, 780.0);
    let height = 76.0;
    let rect = Rect::from_center_size(
        egui::pos2(screen.center().x, screen.max.y - 28.0 - height * 0.5),
        Vec2::new(width, height),
    );
    floating_toolbar_in(ui, rect, id, reduced_motion, add_contents);
}

/// Floating toolbar inside an explicit rect (used by gallery / embedded demos).
pub fn floating_toolbar_in(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    reduced_motion: bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let hovered = ui.ctx().input(|i| {
        i.pointer
            .hover_pos()
            .map(|p| rect.contains(p))
            .unwrap_or(false)
    });
    let lift = spring01(
        ui,
        id.with("lift"),
        hovered,
        MotionKind::Spatial,
        reduced_motion,
    );
    let lifted = rect.translate(Vec2::new(0.0, -2.5 * lift.clamp(0.0, 1.2)));
    let painter = ui.painter_at(lifted.expand(4.0));
    // Soft tonal aura (a second tonal layer, not a blur/shadow).
    let aura = lifted.expand(4.0);
    paint_shape(
        &painter,
        aura,
        ShapeKind::Capsule,
        crate::components::common::with_alpha(roles.surface_container_highest, 0.55 + 0.15 * lift),
        Stroke::NONE,
        ppp,
    );
    paint_shape(
        &painter,
        lifted,
        ShapeKind::Capsule,
        roles.surface_container_high,
        Stroke::NONE,
        ppp,
    );
    paint_shape(
        &painter,
        lifted.shrink(1.0),
        ShapeKind::Capsule,
        crate::components::common::with_alpha(roles.surface_container_highest, 0.35),
        Stroke::NONE,
        ppp,
    );

    let inner = lifted.shrink2(Vec2::new(22.0, 12.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(lifted);
    add_contents(&mut child);
    let _ = id;
    let _ = Sense::hover();
}
