use crate::i18n::{state_tip, status_label};
use crate::tokens::{palette, palette_ctx};
use egui::{Color32, FontId, Pos2, Sense, Stroke, StrokeKind, Vec2};
use pearl_core::state::{NetworkState, NetworkStatus};

/// Status capsule (本地 / 探测中 / 在线 / 离线) with tooltip reason. Clickable:
/// the caller navigates to 设置·网络与代理 when the response is clicked.
pub fn status_capsule(ui: &mut egui::Ui, state: &NetworkState) -> egui::Response {
    let label = status_label(state.status);
    let (dot, _) = match state.status {
        NetworkStatus::Local => (palette(ui).text_secondary, ()),
        NetworkStatus::Probing => (palette(ui).warning, ()),
        NetworkStatus::Online => (palette(ui).success, ()),
        NetworkStatus::Degraded => (palette(ui).warning, ()),
    };
    let width = 64.0 + label.chars().count() as f32 * 13.0;
    let size = Vec2::new(width, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() {
        palette(ui).overlay
    } else {
        palette(ui).surface
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 15.0, fill);
    painter.rect_stroke(
        rect,
        15.0,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
        StrokeKind::Inside,
    );
    let dot_center = Pos2::new(rect.min.x + 14.0, rect.center().y);
    painter.circle_filled(dot_center, 4.0, dot);
    painter.text(
        Pos2::new(rect.min.x + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        palette(ui).text,
    );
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
