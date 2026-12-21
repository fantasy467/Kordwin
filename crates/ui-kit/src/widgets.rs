//! Refactored M3E state/loading/status helpers used by app pages.
//!
//! Replaces the legacy palette/border panel branch with pure tonal surface
//! containers, M3E typography and the morphing loading indicator. No
//! translucent layers, no 1px stroke and no legacy ring progress widgets.

use egui::{Id, Pos2, Sense, Stroke, Vec2};
use kordwin_core::state::{NetworkState, NetworkStatus};

use crate::color::ColorRoles;
use crate::components::common::{paint_focus, with_alpha};
use crate::components::loading::loading_indicator;
use crate::i18n::{state_tip, status_label, t, Key};
use crate::shape::{paint_shape, ShapeKind};
use crate::theme::{roles_ctx, roles_ui};
use crate::typography::{font_id, paint_text, TypeRole};

/// Status capsule (本地 / 探测中 / 在线 / 离线) with tooltip reason.
pub fn status_capsule(ui: &mut egui::Ui, state: &NetworkState) -> egui::Response {
    let label = status_label(state.status);
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let dot = match state.status {
        NetworkStatus::Local => roles.on_surface_variant,
        NetworkStatus::Probing => roles.warning,
        NetworkStatus::Online => roles.success,
        NetworkStatus::Degraded => roles.error,
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        font_id(TypeRole::LabelMedium, true),
        roles.on_surface,
    );
    let width = galley.size().x + 44.0;
    let height = 32.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter_at(rect.expand(3.0));
    let fill = if resp.hovered() || resp.has_focus() {
        roles.surface_container_highest
    } else {
        roles.surface_container_high
    };
    let shape = crate::shape::ShapeKind::Capsule;
    paint_shape(&painter, rect, shape, fill, Stroke::NONE, ppp);
    if resp.hovered() {
        crate::components::common::paint_state_layer(
            &painter,
            rect,
            shape,
            roles.on_surface,
            0.08,
            ppp,
        );
    }
    if resp.has_focus() {
        paint_focus(&painter, rect, shape, &roles, ppp);
    }
    painter.circle_filled(Pos2::new(rect.min.x + 15.0, rect.center().y), 4.5, dot);
    painter.galley(
        Pos2::new(rect.min.x + 27.0, rect.center().y - galley.size().y * 0.5),
        galley,
        roles.on_surface,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let tip = state_tip(state);
    resp.on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Tonal panel surface frame helper (surface-container-low, 26px radius).
pub fn surface_frame(ctx: &egui::Context) -> egui::Frame {
    let roles = roles_ctx(ctx);
    egui::Frame::new()
        .fill(roles.surface_container_low)
        .stroke(Stroke::NONE)
        .corner_radius(26)
        .inner_margin(20.0)
}

/// Page title + placeholder body used by the shell skeleton.
pub fn placeholder_page(ui: &mut egui::Ui, title: &str, body: &str) {
    let roles = roles_ui(ui);
    ui.add_space(8.0);
    paint_text(
        ui.painter(),
        ui.cursor().min,
        title,
        TypeRole::HeadlineMedium,
        true,
        roles.on_surface,
    );
    ui.add_space(36.0);
    surface_frame(ui.ctx()).show(ui, |ui| {
        ui.set_min_width(ui.available_width().min(640.0));
        ui.label(egui::RichText::new(body).color(roles.on_surface_variant));
    });
}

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

    pub fn body<R>(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let roles = roles_ui(ui);
        ui.set_min_width(ui.available_width().clamp(360.0, 560.0));
        let title_color = if self.tone == Tone::Warning {
            roles.error
        } else {
            roles.on_surface
        };
        ui.label(
            egui::RichText::new(self.title)
                .font(font_id(TypeRole::TitleLarge, true))
                .color(title_color),
        );
        if !self.body.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(self.body)
                    .font(font_id(TypeRole::BodyMedium, false))
                    .color(roles.on_surface_variant),
            );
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
                    .font(font_id(TypeRole::LabelMedium, false))
                    .color(roles.on_surface_variant),
            );
        }
        if let Some(d) = self.detail.filter(|d| !d.trim().is_empty()) {
            egui::CollapsingHeader::new(t(Key::StateDetailsToggle))
                .id_salt(("kordwin_state_detail", self.title))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(d)
                                .font(font_id(TypeRole::BodySmall, false))
                                .color(roles.on_surface_variant),
                        )
                        .wrap(),
                    );
                });
        }
        ui.add_space(8.0);
        add(ui)
    }
}

/// Unified loading block: morphing polygon indicator + strong label.
pub fn loading_block(ui: &mut egui::Ui, label: &str) -> egui::InnerResponse<()> {
    surface_frame(ui.ctx()).show(ui, |ui| loading_body(ui, label))
}

/// Loading content without the outer frame.
pub fn loading_body(ui: &mut egui::Ui, label: &str) {
    let roles = roles_ui(ui);
    let reduced = ui.ctx().data(|d| {
        d.get_temp::<bool>(Id::new("kordwin_reduced_motion_hint"))
            .unwrap_or(false)
    });
    ui.set_min_width(ui.available_width().clamp(360.0, 560.0));
    ui.horizontal(|ui| {
        loading_indicator(ui, Id::new(("kordwin_loading_block", label)), 42.0, reduced);
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(label)
                .font(font_id(TypeRole::TitleMedium, true))
                .color(roles.on_surface),
        );
    });
    let _ = (ColorRoles::lerp, with_alpha, ShapeKind::Capsule);
}
