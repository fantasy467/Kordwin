use crate::i18n::{state_tip, status_label};
use crate::tokens::{palette, palette_ctx};
use egui::{FontId, Pos2, Sense, Stroke, StrokeKind, Vec2};
use pearl_core::state::{NetworkState, NetworkStatus};

/// Status capsule (本地 / 探测中 / 在线 / 离线) with tooltip reason. Clickable:
/// the caller navigates to 设置·网络与代理 when the response is clicked.
pub fn status_capsule(ui: &mut egui::Ui, state: &NetworkState) -> egui::Response {
    let label = status_label(state.status);
    let pal = palette(ui);
    let dot = match state.status {
        NetworkStatus::Local => pal.text_secondary,
        NetworkStatus::Probing => pal.warning,
        NetworkStatus::Online => pal.success,
        NetworkStatus::Degraded => pal.warning,
    };
    let width = 64.0 + label.chars().count() as f32 * 13.0;
    let size = Vec2::new(width, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() || resp.has_focus() {
        pal.overlay
    } else {
        pal.surface
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 15.0, fill);
    painter.rect_stroke(
        rect,
        15.0,
        Stroke::new(1.0_f32, pal.glass_stroke),
        StrokeKind::Inside,
    );
    // Visible focus ring (≥2px) for keyboard users.
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            17.0,
            Stroke::new(2.0_f32, pal.focus_ring),
            StrokeKind::Outside,
        );
    }
    let dot_center = Pos2::new(rect.min.x + 14.0, rect.center().y);
    painter.circle_filled(dot_center, 4.0, dot);
    painter.text(
        Pos2::new(rect.min.x + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        pal.text,
    );
    // Expose the painted capsule label to accessibility/kittest (custom widget).
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let tip = state_tip(state);
    let resp = resp.on_hover_text(tip);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Simple panel surface frame helper.
pub fn surface_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::new()
        .fill(palette_ctx(ctx).surface)
        .stroke(Stroke::new(1.0_f32, palette_ctx(ctx).glass_stroke))
        .corner_radius(14)
        .inner_margin(16.0)
}

/// Page title + placeholder body used by the P1 shell skeleton.
pub fn placeholder_page(ui: &mut egui::Ui, title: &str, body: &str) {
    ui.add_space(8.0);
    ui.heading(title);
    ui.add_space(12.0);
    surface_frame(ui.ctx()).show(ui, |ui| {
        ui.set_min_width(ui.available_width().min(640.0));
        ui.label(egui::RichText::new(body).color(palette(ui).text_secondary));
    });
}
