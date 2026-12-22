//! M3E text field built on egui's TextEdit but fully skinned with tonal
//! surface containers, 16pt corners and a >=2px focus ring.

use egui::{Id, Margin, Response, Stroke, TextEdit, Ui};

use crate::components::common::paint_focus;
use crate::shape::ShapeKind;
use crate::theme::roles_ui;
use crate::typography::{font_id, TypeRole};

/// Tonal single-line text input. Returns the inner TextEdit response so callers
/// can chain `.labelled_by(label.id)` for AccessKit and kittest labels.
#[allow(clippy::too_many_arguments)]
pub fn text_field(
    ui: &mut Ui,
    id: Id,
    value: &mut String,
    hint: &str,
    width: f32,
    password: bool,
    desired_rows: usize,
) -> Response {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let mut resp = None;
    let frame = egui::Frame::new()
        .fill(roles.surface_container_high)
        .stroke(Stroke::NONE)
        .corner_radius(16)
        .inner_margin(Margin::symmetric(14, 10));
    let out = frame.show(ui, |ui| {
        let mut edit = if desired_rows > 1 {
            TextEdit::multiline(value)
                .desired_rows(desired_rows)
                .desired_width(width)
        } else {
            TextEdit::singleline(value).desired_width(width)
        };
        edit = edit
            .id(id)
            .frame(false)
            .hint_text(hint)
            .password(password)
            .font(font_id(TypeRole::BodyLarge, false))
            .text_color(roles.on_surface);
        let r = ui.add(edit);
        resp = Some(r.clone());
        r
    });
    if let Some(r) = resp {
        if r.has_focus() {
            paint_focus(
                ui.painter(),
                out.response.rect,
                ShapeKind::RoundedRect(16.0),
                &roles,
                ppp,
            );
        }
        r
    } else {
        out.response
    }
}

/// Compact M3E slider (capsule rail + primary active track + tonal knob).
/// Returns true while the value changed (drag / keyboard / click).
pub fn m3e_slider(ui: &mut Ui, id: Id, value: &mut f32, width: f32, reduced_motion: bool) -> bool {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::hover());
    let resp = ui.interact(rect, id, egui::Sense::click_and_drag());
    let _ = reduced_motion;
    let mut changed = false;
    if resp.is_pointer_button_down_on() || resp.dragged() {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let pad = 8.0;
            let x = (pos.x - rect.min.x - pad).clamp(0.0, (width - pad * 2.0).max(1.0));
            let v = (x / (width - pad * 2.0).max(1.0)).clamp(0.0, 1.0);
            if (*value - v).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    if resp.has_focus() {
        let delta = ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowLeft) {
                -0.05
            } else if i.key_pressed(egui::Key::ArrowRight) {
                0.05
            } else {
                0.0
            }
        });
        if delta != 0.0 {
            *value = (*value + delta).clamp(0.0, 1.0);
            changed = true;
        }
    }
    if changed {
        resp.request_focus();
    }
    let painter = ui.painter_at(rect.expand(4.0));
    let rail = egui::Rect::from_min_max(
        egui::Pos2::new(rect.min.x + 8.0, rect.center().y - 4.0),
        egui::Pos2::new(rect.max.x - 8.0, rect.center().y + 4.0),
    );
    crate::shape::paint_shape(
        &painter,
        rail,
        crate::shape::ShapeKind::Capsule,
        roles.surface_container_highest,
        Stroke::NONE,
        ppp,
    );
    let frac = value.clamp(0.0, 1.0);
    let fill_w = (rail.width() * frac).max(8.0);
    let fill = egui::Rect::from_min_size(rail.min, egui::vec2(fill_w, rail.height()));
    crate::shape::paint_shape(
        &painter,
        fill,
        crate::shape::ShapeKind::Capsule,
        roles.primary,
        Stroke::NONE,
        ppp,
    );
    let knob = egui::Pos2::new(rail.min.x + rail.width() * frac, rect.center().y);
    painter.circle_filled(knob, 9.0, roles.primary);
    painter.circle_filled(knob, 4.0, roles.on_primary);
    if resp.has_focus() {
        paint_focus(&painter, rect, ShapeKind::Capsule, &roles, ppp);
    }
    resp.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), "0..1"));
    changed
}
