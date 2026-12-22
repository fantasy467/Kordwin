//! Split Button — primary action + trailing menu trigger. Opening the menu
//! morphs the container silhouette (capsule → rounded panel) and rotates the
//! chevron with a Spatial Spring.

use egui::{Area, Frame, Id, Order, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::components::common::{
    allocate_interactive, keyboard_activate, paint_focus, paint_state_layer, spring01, text_galley,
};
use crate::motion::MotionKind;
use crate::shape::{paint_morph_shape, paint_shape, ShapeKind};
use crate::theme::roles_ui;
use crate::typography::{paint_text, TypeRole};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitButtonAction {
    None,
    Primary,
    Toggle,
    Item(usize),
}

/// Draw a split button; returns the chosen action for this frame.
pub fn split_button(
    ui: &mut Ui,
    id: Id,
    label: &str,
    items: &[&str],
    open: &mut bool,
    reduced_motion: bool,
) -> SplitButtonAction {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let galley = text_galley(ui, label, TypeRole::LabelLarge, true, roles.on_primary);
    let trigger_w = 46.0;
    let width = (galley.size().x + trigger_w + 48.0).max(190.0);
    let height = 46.0;
    let (rect, _) = allocate_interactive(ui, Vec2::new(width, height), id, Sense::hover());
    let main_rect = Rect::from_min_max(rect.min, Pos2::new(rect.max.x - trigger_w, rect.max.y));
    let trig_rect = Rect::from_min_max(Pos2::new(rect.max.x - trigger_w, rect.min.y), rect.max);
    let main_resp = ui.interact(main_rect, id.with("main"), Sense::click());
    let trig_resp = ui.interact(trig_rect, id.with("trigger"), Sense::click());
    main_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.to_string())
    });
    let trig_label = format!("{label} ▾");
    trig_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, trig_label.clone())
    });
    let open_p = spring01(
        ui,
        id.with("open"),
        *open,
        MotionKind::Spatial,
        reduced_motion,
    );
    let hover_main = spring01(
        ui,
        id.with("hover_main"),
        main_resp.hovered(),
        MotionKind::Effect,
        reduced_motion,
    );
    let hover_trig = spring01(
        ui,
        id.with("hover_trig"),
        trig_resp.hovered(),
        MotionKind::Effect,
        reduced_motion,
    );
    let press_main = spring01(
        ui,
        id.with("press_main"),
        main_resp.is_pointer_button_down_on(),
        MotionKind::Spatial,
        reduced_motion,
    );

    let mut action = SplitButtonAction::None;
    if main_resp.clicked() || keyboard_activate(ui, &main_resp) {
        main_resp.request_focus();
        action = SplitButtonAction::Primary;
    }
    if trig_resp.clicked() || keyboard_activate(ui, &trig_resp) {
        trig_resp.request_focus();
        *open = !*open;
        action = SplitButtonAction::Toggle;
    }

    let painter = ui.painter_at(rect.expand(2.0));
    let container_shape_t = (open_p * 0.85 + press_main * 0.15).clamp(0.0, 1.0);
    let shrink = press_main * 1.5;
    let body = rect.shrink(shrink);
    paint_morph_shape(
        &painter,
        body,
        ShapeKind::Capsule,
        ShapeKind::RoundedRect(16.0),
        container_shape_t,
        roles.primary,
        Stroke::NONE,
        ppp,
    );
    // State layers on each half.
    paint_state_layer(
        &painter,
        main_rect.shrink(2.0),
        ShapeKind::Capsule,
        roles.on_primary,
        hover_main * 0.10 + press_main * 0.10,
        ppp,
    );
    paint_state_layer(
        &painter,
        trig_rect.shrink(2.0),
        ShapeKind::Capsule,
        roles.on_primary,
        hover_trig * 0.12,
        ppp,
    );
    // Divider fades in with width so the two halves read as connected.
    painter.line_segment(
        [
            Pos2::new(trig_rect.min.x, rect.min.y + 11.0),
            Pos2::new(trig_rect.min.x, rect.max.y - 11.0),
        ],
        Stroke::new(
            1.0_f32,
            crate::components::common::with_alpha(roles.on_primary, 0.24),
        ),
    );
    painter.galley(
        Pos2::new(
            main_rect.center().x - galley.size().x * 0.5,
            main_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        roles.on_primary,
    );

    // Rotating chevron derived from open_p.
    let c = trig_rect.center();
    let angle = open_p.clamp(0.0, 1.0) * std::f32::consts::PI;
    let rot = |p: Vec2| -> Pos2 {
        let (s, co) = angle.sin_cos();
        c + Vec2::new(p.x * co - p.y * s, p.x * s + p.y * co)
    };
    let chev = vec![
        rot(Vec2::new(-7.0, -3.5)),
        rot(Vec2::new(0.0, 3.5)),
        rot(Vec2::new(7.0, -3.5)),
    ];
    painter.add(egui::Shape::line(
        chev,
        Stroke::new(2.4_f32, roles.on_primary),
    ));

    // Focus ring around the focused half (>=2px).
    if main_resp.has_focus() {
        paint_focus(&painter, main_rect, ShapeKind::Capsule, &roles, ppp);
    }
    if trig_resp.has_focus() {
        paint_focus(&painter, trig_rect, ShapeKind::Capsule, &roles, ppp);
    }

    if *open && !items.is_empty() {
        let ctx = ui.ctx().clone();
        let menu_pos = Pos2::new(rect.min.x, rect.max.y + 8.0);
        let menu_w = rect.width().max(190.0);
        let mut chosen: Option<usize> = None;
        Area::new(id.with("menu_area"))
            .order(Order::Foreground)
            .fixed_pos(menu_pos)
            .show(&ctx, |ui| {
                Frame::NONE
                    .fill(roles.surface_container_high)
                    .corner_radius(20)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.set_min_width(menu_w - 16.0);
                        for (i, item) in items.iter().enumerate() {
                            let (row, _) = ui.allocate_exact_size(
                                Vec2::new(menu_w - 16.0, 38.0),
                                Sense::click(),
                            );
                            let item_id = id.with(("menu_item", i));
                            let resp = ui.interact(row, item_id, Sense::click());
                            let hover = resp.hovered();
                            let p = ui.painter_at(row);
                            paint_shape(
                                &p,
                                row,
                                ShapeKind::RoundedRect(12.0),
                                roles.surface_container_highest,
                                Stroke::NONE,
                                ppp,
                            );
                            if hover {
                                paint_state_layer(
                                    &p,
                                    row,
                                    ShapeKind::RoundedRect(12.0),
                                    roles.primary,
                                    0.10,
                                    ppp,
                                );
                            }
                            paint_text(
                                &p,
                                Pos2::new(row.min.x + 14.0, row.center().y - 8.0),
                                item,
                                TypeRole::LabelLarge,
                                false,
                                roles.on_surface,
                            );
                            if resp.clicked() || keyboard_activate(ui, &resp) {
                                resp.request_focus();
                                chosen = Some(i);
                            }
                            if resp.has_focus() {
                                paint_focus(&p, row, ShapeKind::RoundedRect(12.0), &roles, ppp);
                            }
                        }
                    });
            });
        if let Some(i) = chosen {
            *open = false;
            action = SplitButtonAction::Item(i);
        }
    }
    action
}
