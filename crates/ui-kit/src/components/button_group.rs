//! Button Groups (connected button group) — selection changes both the
//! silhouette (rounded ↔ squared) and width via Spatial Springs, and adjacent
//! buttons actually reflow because each item's animated width feeds the next
//! item's x position.

use egui::{Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::components::common::{
    allocate_interactive, keyboard_activate, paint_focus, paint_state_layer, spring01, text_galley,
    with_alpha,
};
use crate::motion::{spring_value, MotionKind, MotionScheme};
use crate::shape::{paint_morph_shape, paint_shape, ShapeKind};
use crate::theme::roles_ui;
use crate::typography::TypeRole;

/// Connected expressive button group. Returns true when selection changes.
pub fn button_group(
    ui: &mut Ui,
    id: Id,
    options: &[&str],
    selected: &mut usize,
    reduced_motion: bool,
) -> bool {
    if options.is_empty() {
        return false;
    }
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let height = 46.0;
    let pad = 16.0;
    let sel = (*selected).min(options.len() - 1);
    let mut natural: Vec<f32> = options
        .iter()
        .map(|o| {
            let g = text_galley(ui, o, TypeRole::LabelLarge, true, roles.on_surface);
            (g.size().x + 38.0).max(76.0)
        })
        .collect();
    let avail = ui.available_width();
    let sum: f32 = natural.iter().sum();
    let tight = sum + pad * 2.0 > avail && avail > 150.0;
    if tight {
        let scale = ((avail - pad * 2.0) / sum).clamp(0.62, 1.0);
        for w in &mut natural {
            *w = (*w * scale).max(48.0);
        }
    }
    let mut widths = Vec::with_capacity(options.len());
    for (i, w) in natural.iter().enumerate() {
        let target = if tight {
            if i == sel {
                w * 1.06 + 2.0
            } else {
                *w
            }
        } else if i == sel {
            w * 1.18 + 10.0
        } else {
            *w
        };
        let animated = spring_value(
            ui.ctx(),
            id.with(("width", i)),
            target,
            MotionScheme::EXPRESSIVE.spatial,
            reduced_motion,
        );
        widths.push(animated.max(48.0));
    }
    let total_w: f32 = widths.iter().sum::<f32>() + pad * 2.0;
    let (outer, _) = allocate_interactive(ui, Vec2::new(total_w, height), id, Sense::hover());
    let painter = ui.painter_at(outer);
    paint_shape(
        &painter,
        outer,
        ShapeKind::Capsule,
        roles.surface_container_high,
        Stroke::NONE,
        ppp,
    );
    let mut changed = false;
    let mut x = outer.min.x + pad;
    for (i, label) in options.iter().enumerate() {
        let w = widths[i];
        let rect =
            Rect::from_min_size(Pos2::new(x, outer.min.y + 5.0), Vec2::new(w, height - 10.0));
        let item_id = id.with(("item", i));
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
        let is_sel = i == sel;
        let sel_p = spring_value(
            ui.ctx(),
            item_id.with("selected"),
            if is_sel { 1.0_f32 } else { 0.0_f32 },
            MotionScheme::EXPRESSIVE.spatial,
            reduced_motion,
        )
        .clamp(0.0, 1.0);
        let activated = resp.clicked() || keyboard_activate(ui, &resp);
        if activated {
            resp.request_focus();
            if !is_sel {
                *selected = i;
                changed = true;
            }
        }
        {
            let item_label = (*label).to_owned();
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, item_label.clone())
            });
        }
        // Selected button morphs rounded ↔ squared; pressed squishes further.
        let from = ShapeKind::Capsule;
        let to = ShapeKind::RoundedRect(9.0 + 6.0 * (1.0 - press));
        let mut shape_t = if is_sel || sel_p > 0.02 {
            sel_p * 0.72
        } else {
            (hover * 0.35 + press * 0.5).clamp(0.0, 0.9)
        };
        if is_sel {
            shape_t = shape_t.max(0.72);
        }
        if sel_p > 0.01 {
            paint_morph_shape(
                &painter,
                rect,
                from,
                to,
                shape_t,
                roles.secondary_container,
                Stroke::NONE,
                ppp,
            );
            paint_state_layer(
                &painter,
                rect,
                ShapeKind::RoundedRect(14.0),
                roles.primary,
                0.05 * sel_p,
                ppp,
            );
        } else if hover > 0.01 || press > 0.01 {
            paint_morph_shape(
                &painter,
                rect,
                from,
                to,
                shape_t,
                with_alpha(roles.on_surface, 0.06 * hover + 0.08 * press),
                Stroke::NONE,
                ppp,
            );
        }
        let fg = if is_sel {
            roles.on_secondary_container
        } else {
            roles.on_surface_variant
        };
        let galley = text_galley(ui, label, TypeRole::LabelLarge, is_sel, fg);
        painter.galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
        if resp.has_focus() {
            paint_focus(&painter, rect, ShapeKind::RoundedRect(14.0), &roles, ppp);
        }
        x += w;
    }
    changed
}
