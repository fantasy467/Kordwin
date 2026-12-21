//! Toggle FAB and FAB Menu with Spatial Spring shape morph and staggered
//! child action reveal.

use egui::{Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::components::common::{
    allocate_interactive, keyboard_activate, paint_focus, paint_state_layer, spring01, text_galley,
    with_alpha,
};
use crate::components::icons::{paint_icon, Icon};
use crate::motion::{spring_value, MotionKind, MotionScheme};
use crate::shape::{paint_morph_shape, paint_shape, ShapeKind};
use crate::theme::roles_ui;
use crate::typography::TypeRole;

pub struct FabAction<'a> {
    pub icon: Icon,
    pub label: &'a str,
}

/// Simple toggle FAB: toggles `checked`, morphing capsule ↔ squircle and
/// swapping play/pause icon. Returns true when toggled.
pub fn toggle_fab(
    ui: &mut Ui,
    id: Id,
    icon_off: Icon,
    icon_on: Icon,
    checked: &mut bool,
    reduced_motion: bool,
) -> bool {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let size = 64.0;
    let (rect, resp) = allocate_interactive(ui, Vec2::splat(size), id, Sense::click());
    let hover = spring01(
        ui,
        id.with("hover"),
        resp.hovered(),
        MotionKind::Effect,
        reduced_motion,
    );
    let press = spring01(
        ui,
        id.with("press"),
        resp.is_pointer_button_down_on(),
        MotionKind::Spatial,
        reduced_motion,
    );
    let sel = spring_value(
        ui.ctx(),
        id.with("checked"),
        if *checked { 1.0_f32 } else { 0.0_f32 },
        MotionScheme::EXPRESSIVE.spatial,
        reduced_motion,
    )
    .clamp(0.0, 1.12);
    let mut toggled = false;
    if resp.clicked() || keyboard_activate(ui, &resp) {
        resp.request_focus();
        *checked = !*checked;
        toggled = true;
    }
    let painter = ui.painter_at(rect.expand(2.0));
    let shrink = press.clamp(0.0, 1.0) * 2.0;
    let body = rect.shrink(shrink);
    let from = ShapeKind::Capsule;
    let to = ShapeKind::RoundedRect(16.0);
    paint_morph_shape(
        &painter,
        body,
        from,
        to,
        (sel * 0.95).clamp(0.0, 1.0),
        roles.tertiary_container,
        Stroke::NONE,
        ppp,
    );
    paint_state_layer(
        &painter,
        body,
        ShapeKind::Capsule,
        roles.on_tertiary_container,
        hover * 0.10 + press * 0.10,
        ppp,
    );
    let icon = if sel > 0.5 { icon_on } else { icon_off };
    paint_icon(
        &painter,
        Rect::from_center_size(rect.center(), Vec2::splat(26.0)),
        icon,
        roles.on_tertiary_container,
        2.4,
    );
    if resp.has_focus() {
        paint_focus(&painter, rect, ShapeKind::Capsule, &roles, ppp);
    }
    toggled
}

/// FAB Menu placed inside an explicit anchor rect (bottom-right of rect).
/// Clicking the main FAB toggles `open`; actions reveal upward with staggered
/// springs. Returns the chosen action index when a child is clicked.
pub fn fab_menu_in(
    ui: &mut Ui,
    area: Rect,
    id: Id,
    open: &mut bool,
    actions: &[FabAction<'_>],
    reduced_motion: bool,
) -> Option<usize> {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let fab_size = 64.0;
    let fab_rect = Rect::from_min_size(
        Pos2::new(area.max.x - fab_size, area.max.y - fab_size),
        Vec2::splat(fab_size),
    );
    let main_id = id.with("main");
    let resp = ui.interact(fab_rect, main_id, Sense::click());
    let hover = spring01(
        ui,
        main_id.with("hover"),
        resp.hovered(),
        MotionKind::Effect,
        reduced_motion,
    );
    let press = spring01(
        ui,
        main_id.with("press"),
        resp.is_pointer_button_down_on(),
        MotionKind::Spatial,
        reduced_motion,
    );
    let open_spring = spring01(
        ui,
        id.with("open"),
        *open,
        MotionKind::Spatial,
        reduced_motion,
    );
    if resp.clicked() || keyboard_activate(ui, &resp) {
        resp.request_focus();
        *open = !*open;
        let now = ui.ctx().input(|i| i.time);
        ui.ctx().data_mut(|d| {
            let started = d.get_temp_mut_or_insert_with(id.with("opened_at"), move || now);
            *started = now;
        });
    }
    let now = ui.ctx().input(|i| i.time);
    let mut chosen: Option<usize> = None;
    let painter = ui.painter_at(area.expand(4.0));
    // Children are laid out upward from the FAB with staggered spring offsets.
    let opened_at: f64 = ui.ctx().data_mut(|d| {
        let started = d.get_temp_mut_or_insert_with(id.with("opened_at"), move || now);
        *started
    });
    for (i, action) in actions.iter().enumerate() {
        let delay = i as f64 * 0.045;
        let target = if *open && (reduced_motion || now - opened_at >= delay) {
            1.0
        } else {
            0.0
        };
        let p = spring_value(
            ui.ctx(),
            id.with(("child_p", i)),
            target,
            MotionScheme::EXPRESSIVE.spatial,
            reduced_motion,
        )
        .clamp(0.0, 1.15);
        let opacity = spring_value(
            ui.ctx(),
            id.with(("child_alpha", i)),
            target,
            MotionScheme::EXPRESSIVE.effect,
            reduced_motion,
        )
        .clamp(0.0, 1.0);
        let galley = text_galley(
            ui,
            action.label,
            TypeRole::LabelMedium,
            true,
            roles.on_secondary_container,
        );
        let label_w = galley.size().x + 24.0;
        let y = fab_rect.min.y - 18.0 - (i as f32 + 1.0) * 50.0 + (1.0 - p) * 26.0;
        let btn_rect =
            Rect::from_center_size(Pos2::new(fab_rect.center().x - 8.0, y), Vec2::splat(46.0));
        let label_rect = Rect::from_min_size(
            Pos2::new(btn_rect.min.x - 10.0 - label_w, btn_rect.center().y - 16.0),
            Vec2::new(label_w, 32.0),
        );
        if p > 0.01 && opacity > 0.02 {
            paint_shape(
                &painter,
                label_rect,
                ShapeKind::Capsule,
                with_alpha(roles.surface_container_highest, opacity),
                Stroke::NONE,
                ppp,
            );
            painter.galley(
                Pos2::new(
                    label_rect.min.x + 12.0,
                    label_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                with_alpha(roles.on_secondary_container, opacity),
            );
            paint_morph_shape(
                &painter,
                btn_rect,
                ShapeKind::Squircle,
                ShapeKind::Capsule,
                p.clamp(0.0, 1.0),
                with_alpha(roles.secondary_container, opacity),
                Stroke::NONE,
                ppp,
            );
            paint_icon(
                &painter,
                Rect::from_center_size(btn_rect.center(), Vec2::splat(22.0)),
                action.icon,
                with_alpha(roles.on_secondary_container, opacity),
                2.2,
            );
        }
        if *open && p > 0.5 {
            let child_id = id.with(("child", i));
            let child_resp = ui.interact(label_rect.union(btn_rect), child_id, Sense::click());
            if child_resp.clicked() || keyboard_activate(ui, &child_resp) {
                child_resp.request_focus();
                chosen = Some(i);
            }
            if child_resp.hovered() {
                paint_state_layer(
                    &painter,
                    btn_rect,
                    ShapeKind::Capsule,
                    roles.primary,
                    0.10,
                    ppp,
                );
            }
            if child_resp.has_focus() {
                paint_focus(&painter, btn_rect, ShapeKind::Capsule, &roles, ppp);
            }
        }
    }

    // Main FAB: rotates + morphs when open; pressed squishes.
    let shrink = press.clamp(0.0, 1.0) * 2.0;
    let body = fab_rect.shrink(shrink);
    paint_morph_shape(
        &painter,
        body,
        ShapeKind::Capsule,
        ShapeKind::RoundedRect(16.0),
        (open_spring * 0.85).clamp(0.0, 1.0),
        roles.tertiary_container,
        Stroke::NONE,
        ppp,
    );
    paint_state_layer(
        &painter,
        body,
        ShapeKind::Capsule,
        roles.on_tertiary_container,
        hover * 0.10 + press * 0.10,
        ppp,
    );
    let c = fab_rect.center();
    let angle = open_spring.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_4;
    let (s, co) = angle.sin_cos();
    let rot = |v: Vec2| -> Pos2 { c + Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co) };
    let icon_stroke = Stroke::new(2.6_f32, roles.on_tertiary_container);
    painter.add(egui::Shape::line(
        vec![rot(Vec2::new(-11.0, 0.0)), rot(Vec2::new(11.0, 0.0))],
        icon_stroke,
    ));
    painter.add(egui::Shape::line(
        vec![rot(Vec2::new(0.0, -11.0)), rot(Vec2::new(0.0, 11.0))],
        icon_stroke,
    ));
    if resp.has_focus() {
        paint_focus(&painter, fab_rect, ShapeKind::Capsule, &roles, ppp);
    }
    chosen
}

/// Convenience FAB menu anchored at bottom-right of the available rectangle.
pub fn fab_menu(
    ui: &mut Ui,
    id: Id,
    open: &mut bool,
    actions: &[FabAction<'_>],
    reduced_motion: bool,
) -> Option<usize> {
    let area = ui.available_rect_before_wrap();
    let area = Rect::from_min_size(
        Pos2::new(area.max.x - 260.0, area.max.y - 260.0),
        Vec2::splat(260.0),
    );
    fab_menu_in(ui, area, id, open, actions, reduced_motion)
}
