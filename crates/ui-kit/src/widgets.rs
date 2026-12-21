use crate::i18n::{state_tip, status_label, t, Key};
use crate::tokens::{palette, palette_ctx};
use egui::{FontId, Pos2, Sense, Stroke, StrokeKind, Vec2};
use kordwin_core::state::{NetworkState, NetworkStatus};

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

/// Visual tone of a unified state block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Warning,
}

/// Unified state block (empty / error share one layout):
/// title (what) → body (what happened) → hint (next step) → collapsible
/// diagnostic details (technical text never shown by default) → action row.
pub struct StateBlock<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub hint: Option<&'a str>,
    pub tone: Tone,
    pub detail: Option<&'a str>,
}

impl<'a> StateBlock<'a> {
    pub fn empty(title: &'a str, hint: &'a str) -> Self {
        Self {
            title,
            body: "",
            hint: Some(hint),
            tone: Tone::Neutral,
            detail: None,
        }
    }

    pub fn error(title: &'a str, body: &'a str, next: &'a str, detail: Option<&'a str>) -> Self {
        Self {
            title,
            body,
            hint: Some(next),
            tone: Tone::Warning,
            detail,
        }
    }

    pub fn show<R>(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        surface_frame(ui.ctx())
            .show(ui, |ui| self.body(ui, add))
            .inner
    }

    /// Content-only variant (for use inside an existing card / glass panel).
    pub fn body<R>(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        {
            {
                ui.set_min_width(ui.available_width().clamp(360.0, 560.0));
                let pal = palette(ui);
                let title_color = if self.tone == Tone::Warning {
                    pal.warning
                } else {
                    pal.text
                };
                ui.label(
                    egui::RichText::new(self.title)
                        .strong()
                        .size(16.0)
                        .color(title_color),
                );
                if !self.body.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(self.body).color(pal.text_secondary));
                }
                if let Some(h) = self.hint.filter(|h| !h.is_empty()) {
                    ui.add_space(2.0);
                    let text = if self.tone == Tone::Warning {
                        format!("{}{}", t(Key::StateNextStepPrefix), h)
                    } else {
                        h.to_string()
                    };
                    ui.label(
                        egui::RichText::new(text)
                            .size(12.0)
                            .color(pal.text_secondary),
                    );
                }
                if let Some(d) = self.detail.filter(|d| !d.trim().is_empty()) {
                    egui::CollapsingHeader::new(t(Key::StateDetailsToggle))
                        .id_salt(("kordwin_state_detail", self.title))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(d).size(11.0).color(pal.text_secondary),
                                )
                                .wrap(),
                            );
                        });
                }
                ui.add_space(8.0);
                add(ui)
            }
        }
    }
}

/// Unified loading block: strong label + indeterminate progress bar.
/// Pure UI drawing (no IO / no decode); frames drive it while visible.
pub fn loading_block(ui: &mut egui::Ui, label: &str) -> egui::InnerResponse<()> {
    surface_frame(ui.ctx()).show(ui, |ui| loading_body(ui, label))
}

/// Loading content without the outer frame (inside themed/glass cards).
pub fn loading_body(ui: &mut egui::Ui, label: &str) {
    ui.set_min_width(ui.available_width().clamp(360.0, 560.0));
    ui.label(egui::RichText::new(label).strong().color(palette(ui).text));
    ui.add_space(4.0);
    ui.add(egui::ProgressBar::new(0.0));
}
