//! Adaptive M3 Expressive navigation: wide navigation rail and short bar.
//! The active indicator slides with a Spatial Spring and morphs between a
//! capsule and a squircle.

use egui::{Align2, FontId, Id, Rect, Sense, Stroke, Ui, Vec2};

use crate::color::ColorRoles;
use crate::components::common::{paint_focus, paint_state_layer, spring01, with_alpha};
use crate::components::icons::{paint_icon, Icon};
use crate::motion::MotionKind;
use crate::shape::{paint_morph_shape, paint_shape, ShapeKind};
use crate::theme::roles_ui;
use crate::typography::{font_id, paint_text, FontWeight, TypeRole};

pub struct NavItem<'a> {
    pub icon: Icon,
    pub label: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavLayout {
    WideRail,
    ShortBar,
}

/// Adaptive navigation entry point: wide rail when `wide` is true, otherwise a
/// compact short navigation bar. Returns true if the selection changed.
pub fn adaptive_navigation(
    ui: &mut Ui,
    id: Id,
    selected: &mut usize,
    items: &[NavItem<'_>],
    wide: bool,
    reduced_motion: bool,
) -> bool {
    if wide {
        navigation_rail(ui, id, selected, items, 96.0, reduced_motion)
    } else {
        short_navigation_bar(ui, id, selected, items, reduced_motion)
    }
}

/// Wide navigation rail (vertical). `width` is the rail width in logical px.
pub fn navigation_rail(
    ui: &mut Ui,
    id: Id,
    selected: &mut usize,
    items: &[NavItem<'_>],
    width: f32,
    reduced_motion: bool,
) -> bool {
    if items.is_empty() {
        return false;
    }
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let item_h = 76.0;
    let pad_y = 16.0;
    let total_h = item_h * items.len() as f32 + pad_y * 2.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(width, total_h), Sense::hover());
    let painter = ui.painter_at(outer);
    paint_shape(
        &painter,
        outer,
        ShapeKind::Asymmetric(crate::shape::Corners {
            tl: 0.0,
            tr: 28.0,
            br: 28.0,
            bl: 0.0,
        }),
        roles.surface_container_low,
        Stroke::NONE,
        ppp,
    );
    let mut changed = false;
    let sel_idx = (*selected).min(items.len() - 1);
    // Indicator vertical position springs as a single spatial object.
    let target_y = pad_y + sel_idx as f32 * item_h;
    let indicator_y = crate::motion::spatial_spring(
        ui.ctx(),
        id.with("rail_indicator_y"),
        target_y,
        reduced_motion,
    );
    // Alternate the silhouette as selection changes; the Spatial Spring makes
    // the capsule ↔ squircle morph continuous with the indicator slide.
    let shape_t = spring01(
        ui,
        id.with("rail_indicator_shape"),
        sel_idx.is_multiple_of(2),
        MotionKind::Spatial,
        reduced_motion,
    )
    .clamp(0.0, 1.0);
    let ind_rect = Rect::from_center_size(
        egui::pos2(outer.center().x, outer.min.y + indicator_y + item_h * 0.5),
        Vec2::new((width - 20.0).max(48.0), 58.0),
    );
    paint_morph_shape(
        &painter,
        ind_rect,
        ShapeKind::Squircle,
        ShapeKind::Capsule,
        shape_t,
        roles.secondary_container,
        Stroke::NONE,
        ppp,
    );
    paint_state_layer(
        &painter,
        ind_rect,
        ShapeKind::Capsule,
        roles.primary,
        0.06,
        ppp,
    );

    for (i, item) in items.iter().enumerate() {
        let rect = Rect::from_min_size(
            egui::pos2(outer.min.x, outer.min.y + pad_y + i as f32 * item_h),
            Vec2::new(width, item_h),
        );
        let item_id = id.with(("rail_item", i));
        let resp = ui.interact(rect, item_id, Sense::click());
        let hover = spring01(
            ui,
            item_id.with("hover"),
            resp.hovered(),
            MotionKind::Effect,
            reduced_motion,
        );
        let press = spring01(
            ui,
            item_id.with("press"),
            resp.is_pointer_button_down_on(),
            MotionKind::Spatial,
            reduced_motion,
        );
        let is_selected = i == sel_idx;
        let activated = resp.clicked()
            || (resp.has_focus()
                && ui.input(|inp| {
                    inp.key_pressed(egui::Key::Enter) || inp.key_pressed(egui::Key::Space)
                }));
        if activated && !is_selected {
            *selected = i;
            changed = true;
        }
        if resp.clicked() {
            resp.request_focus();
        }
        {
            let label = item.label.to_owned();
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone())
            });
        }
        let fg = if is_selected {
            roles.on_secondary_container
        } else {
            roles.on_surface_variant
        };
        // Hover/pressed state layer morphs between capsule and squircle.
        let state_t = (hover * 0.45 + press * 0.55).clamp(0.0, 1.0);
        let layer_rect = rect.shrink2(Vec2::new(12.0, 6.0));
        if state_t > 0.005 {
            if is_selected {
                paint_state_layer(
                    &painter,
                    layer_rect,
                    ShapeKind::Squircle,
                    roles.primary,
                    0.10 * state_t,
                    ppp,
                );
            } else {
                paint_morph_shape(
                    &painter,
                    layer_rect,
                    ShapeKind::Capsule,
                    ShapeKind::RoundedRect(14.0),
                    state_t,
                    with_alpha(roles.on_surface, 0.08 * state_t + 0.06 * press),
                    Stroke::NONE,
                    ppp,
                );
            }
        }
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.min.y + 28.0),
            Vec2::splat(26.0),
        );
        paint_icon(&painter, icon_rect, item.icon, fg, 2.0);
        let font = font_id(
            if is_selected {
                TypeRole::LabelMedium
            } else {
                TypeRole::LabelSmall
            },
            is_selected,
        );
        let galley = painter.layout_no_wrap(item.label.to_owned(), font, fg);
        let text_pos = rect.center().x - galley.size().x * 0.5;
        painter.galley(egui::pos2(text_pos, rect.min.y + 46.0), galley, fg);
        if resp.has_focus() {
            paint_focus(
                &painter,
                rect.shrink2(Vec2::new(8.0, 4.0)),
                ShapeKind::Squircle,
                &roles,
                ppp,
            );
        }
    }
    changed
}

/// Short navigation bar (horizontal, compact widths / narrow windows).
pub fn short_navigation_bar(
    ui: &mut Ui,
    id: Id,
    selected: &mut usize,
    items: &[NavItem<'_>],
    reduced_motion: bool,
) -> bool {
    if items.is_empty() {
        return false;
    }
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let width = ui.available_width().max(260.0);
    let height = 78.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(outer);
    paint_shape(
        &painter,
        outer,
        ShapeKind::RoundedRect(26.0),
        roles.surface_container_low,
        Stroke::NONE,
        ppp,
    );
    let n = items.len() as f32;
    let cell_w = outer.width() / n;
    let mut changed = false;
    let sel_idx = (*selected).min(items.len() - 1);
    let target_x = outer.min.x + cell_w * (sel_idx as f32 + 0.5);
    let indicator_x = crate::motion::spatial_spring(
        ui.ctx(),
        id.with("bar_indicator_x"),
        target_x,
        reduced_motion,
    );
    let ind_rect = Rect::from_center_size(
        egui::pos2(indicator_x, outer.min.y + 28.0),
        Vec2::new((cell_w - 22.0).clamp(52.0, 72.0), 42.0),
    );
    paint_morph_shape(
        &painter,
        ind_rect,
        ShapeKind::Capsule,
        ShapeKind::Squircle,
        0.85,
        roles.secondary_container,
        Stroke::NONE,
        ppp,
    );
    for (i, item) in items.iter().enumerate() {
        let rect = Rect::from_min_size(
            egui::pos2(outer.min.x + cell_w * i as f32, outer.min.y),
            Vec2::new(cell_w, height),
        );
        let item_id = id.with(("bar_item", i));
        let resp = ui.interact(rect, item_id, Sense::click());
        let hover = spring01(
            ui,
            item_id.with("hover"),
            resp.hovered(),
            MotionKind::Effect,
            reduced_motion,
        );
        let is_selected = i == sel_idx;
        let activated = resp.clicked()
            || (resp.has_focus()
                && ui.input(|inp| {
                    inp.key_pressed(egui::Key::Enter) || inp.key_pressed(egui::Key::Space)
                }));
        if activated && !is_selected {
            *selected = i;
            changed = true;
        }
        if resp.clicked() {
            resp.request_focus();
        }
        {
            let label = item.label.to_owned();
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone())
            });
        }
        let fg = if is_selected {
            roles.on_secondary_container
        } else {
            roles.on_surface_variant
        };
        if hover > 0.01 && !is_selected {
            let r = Rect::from_center_size(rect.center(), Vec2::new(cell_w - 16.0, height - 10.0));
            paint_morph_shape(
                &painter,
                r,
                ShapeKind::Squircle,
                ShapeKind::RoundedRect(16.0),
                hover,
                with_alpha(roles.on_surface, 0.07 * hover),
                Stroke::NONE,
                ppp,
            );
        }
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.min.y + 28.0),
            Vec2::splat(24.0),
        );
        paint_icon(&painter, icon_rect, item.icon, fg, 2.0);
        let font: FontId = font_id(
            if is_selected {
                TypeRole::LabelMedium
            } else {
                TypeRole::LabelSmall
            },
            is_selected,
        );
        let galley = painter.layout_no_wrap(item.label.to_owned(), font, fg);
        painter.galley(
            egui::pos2(rect.center().x - galley.size().x * 0.5, rect.min.y + 50.0),
            galley,
            fg,
        );
        if resp.has_focus() {
            paint_focus(
                &painter,
                rect.shrink2(Vec2::new(8.0, 4.0)),
                ShapeKind::RoundedRect(22.0),
                &roles,
                ppp,
            );
        }
    }
    let _ = (paint_text, Align2::CENTER_CENTER, FontWeight::Medium);
    changed
}

/// Painted label helper only used for tooltip-like metadata in gallery.
pub fn paint_nav_meta(painter: &egui::Painter, pos: egui::Pos2, text: &str, roles: &ColorRoles) {
    paint_text(
        painter,
        pos,
        text,
        TypeRole::LabelSmall,
        false,
        roles.on_surface_variant,
    );
}
