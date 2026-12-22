//! Expressive Button, IconButton and Card.
//! Hover, pressed and selected each drive independent shape morphing and
//! spring-faded state layers instead of abrupt color swaps.

use egui::{Id, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::color::lerp_color;
use crate::components::common::{
    allocate_interactive, keyboard_activate, paint_focus, paint_state_layer, spring01, text_galley,
    with_alpha,
};
use crate::components::icons::{paint_icon, Icon};
use crate::motion::{spring_value, MotionKind, MotionScheme};
use crate::shape::{paint_morph_shape, ShapeKind};
use crate::theme::roles_ui;
use crate::typography::TypeRole;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Filled,
    Tonal,
    Outlined,
    Text,
}

/// Expressive text button with optional leading vector icon.
#[allow(clippy::too_many_arguments)]
pub fn expressive_button(
    ui: &mut Ui,
    id: Id,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    selected: bool,
    enabled: bool,
    reduced_motion: bool,
) -> Response {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let (fg, base_fill, layer_color) = match kind {
        ButtonKind::Filled => (roles.on_primary, roles.primary, roles.on_primary),
        ButtonKind::Tonal => (
            roles.on_secondary_container,
            roles.secondary_container,
            roles.on_secondary_container,
        ),
        ButtonKind::Outlined => (
            roles.on_surface,
            roles.surface_container_high,
            roles.primary,
        ),
        ButtonKind::Text => (roles.primary, egui::Color32::TRANSPARENT, roles.primary),
    };
    let fg = if enabled { fg } else { with_alpha(fg, 0.38) };
    let galley = text_galley(ui, label, TypeRole::LabelLarge, true, fg);
    let icon_space = if icon.is_some() { 28.0 } else { 0.0 };
    let width = (galley.size().x + icon_space + 46.0).max(92.0);
    let height = 46.0;
    let (rect, resp) = allocate_interactive(
        ui,
        Vec2::new(width, height),
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    let pressed_raw = enabled && resp.is_pointer_button_down_on();
    let hover = spring01(
        ui,
        id.with("hover"),
        hovered,
        MotionKind::Effect,
        reduced_motion,
    );
    let press = spring01(
        ui,
        id.with("press"),
        pressed_raw,
        MotionKind::Spatial,
        reduced_motion,
    );
    let selected_p = spring_value(
        ui.ctx(),
        id.with("selected"),
        if selected { 1.0_f32 } else { 0.0_f32 },
        MotionScheme::EXPRESSIVE.spatial,
        reduced_motion,
    )
    .clamp(0.0, 1.1);
    if enabled && (resp.clicked() || keyboard_activate(ui, &resp)) {
        resp.request_focus();
    }
    {
        let info_label = label.to_owned();
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, info_label.clone())
        });
    }
    let painter = ui.painter_at(rect.expand(4.0));
    let shrink = press.clamp(0.0, 1.0) * 1.5;
    let body = rect.shrink(shrink);
    // Press / selection squeeze the silhouette from capsule toward a squircle.
    let target = if selected {
        ShapeKind::Squircle
    } else {
        ShapeKind::RoundedRect(13.0)
    };
    let morph_t = if selected {
        (selected_p * 0.92).clamp(0.0, 1.0)
    } else {
        (hover * 0.25 + press * 0.75).clamp(0.0, 1.0)
    };
    let base_fill = if enabled {
        base_fill
    } else {
        with_alpha(base_fill, 0.38)
    };
    paint_morph_shape(
        &painter,
        body,
        ShapeKind::Capsule,
        target,
        morph_t,
        base_fill,
        Stroke::NONE,
        ppp,
    );
    if kind == ButtonKind::Outlined && enabled {
        // Tonal inner layer gives depth without a harsh 1px border.
        paint_state_layer(
            &painter,
            body.shrink(1.0),
            ShapeKind::Capsule,
            roles.primary,
            0.04,
            ppp,
        );
    }
    // State layer: hover / press / selected fade through Effect/Spatial springs.
    let layer_alpha = if enabled {
        hover * 0.10 + press * 0.10 + selected_p * 0.12
    } else {
        0.0
    };
    paint_state_layer(
        &painter,
        body,
        ShapeKind::Capsule,
        layer_color,
        layer_alpha,
        ppp,
    );
    let content_w = galley.size().x + icon_space;
    let start_x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let icon_rect = Rect::from_center_size(
            egui::pos2(start_x + 11.0, rect.center().y),
            Vec2::splat(20.0),
        );
        paint_icon(&painter, icon_rect, ic, fg, 2.2);
    }
    painter.galley(
        egui::pos2(
            start_x + icon_space,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    if resp.has_focus() {
        paint_focus(&painter, rect, ShapeKind::Capsule, &roles, ppp);
    }
    resp
}

/// Expressive icon button; shape morphs between squircle and capsule on
/// hover/press/selection, with a fading state layer and visible focus ring.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui,
    id: Id,
    icon: Icon,
    selected: bool,
    enabled: bool,
    reduced_motion: bool,
    size: f32,
) -> Response {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let (rect, resp) = allocate_interactive(
        ui,
        Vec2::splat(size.max(36.0)),
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    let pressed_raw = enabled && resp.is_pointer_button_down_on();
    let hover = spring01(
        ui,
        id.with("hover"),
        hovered,
        MotionKind::Effect,
        reduced_motion,
    );
    let press = spring01(
        ui,
        id.with("press"),
        pressed_raw,
        MotionKind::Spatial,
        reduced_motion,
    );
    let sel = spring_value(
        ui.ctx(),
        id.with("selected"),
        if selected { 1.0_f32 } else { 0.0_f32 },
        MotionScheme::EXPRESSIVE.spatial,
        reduced_motion,
    )
    .clamp(0.0, 1.08);
    if enabled && (resp.clicked() || keyboard_activate(ui, &resp)) {
        resp.request_focus();
    }
    let painter = ui.painter_at(rect.expand(4.0));
    let t = if selected {
        sel.clamp(0.0, 1.0)
    } else {
        (hover * 0.35 + press * 0.65).clamp(0.0, 1.0)
    };
    let body = rect.shrink(press.clamp(0.0, 1.0) * 1.5);
    let target = if selected || sel > 0.2 {
        ShapeKind::RoundedRect(11.0)
    } else {
        ShapeKind::Squircle
    };
    let base = if selected || sel > 0.2 {
        roles.secondary_container
    } else {
        egui::Color32::TRANSPARENT
    };
    let base = if enabled {
        base
    } else {
        with_alpha(roles.on_surface, 0.10)
    };
    paint_morph_shape(
        &painter,
        body,
        ShapeKind::Squircle,
        target,
        t,
        base,
        Stroke::NONE,
        ppp,
    );
    let layer_color = if selected || sel > 0.2 {
        roles.on_secondary_container
    } else {
        roles.on_surface
    };
    let alpha = if enabled {
        hover * 0.10 + press * 0.10 + sel * 0.08
    } else {
        0.0
    };
    paint_state_layer(&painter, body, ShapeKind::Capsule, layer_color, alpha, ppp);
    let fg = if selected || sel > 0.2 {
        roles.on_secondary_container
    } else {
        roles.on_surface_variant
    };
    let fg = if enabled { fg } else { with_alpha(fg, 0.38) };
    paint_icon(
        &painter,
        Rect::from_center_size(rect.center(), Vec2::splat(size * 0.46)),
        icon,
        fg,
        2.2,
    );
    if resp.has_focus() {
        paint_focus(&painter, rect, ShapeKind::Capsule, &roles, ppp);
    }
    resp
}

/// Tonal expressive card with hover shape morph and pure surface-container
/// elevation (no shadow, no border).
pub fn card(
    ui: &mut Ui,
    id: Id,
    size: Vec2,
    selected: bool,
    reduced_motion: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    // Pointer state is derived from the card rect so child labels never steal
    // hover/press feedback; the interactive `Response` is registered after the
    // children so the whole card surface is clickable (labels included).
    let hovered = ui.rect_contains_pointer(rect);
    let pressed = hovered && ui.input(|i| i.pointer.primary_down());
    let hover = spring01(
        ui,
        id.with("hover"),
        hovered,
        MotionKind::Effect,
        reduced_motion,
    );
    let press = spring01(
        ui,
        id.with("press"),
        pressed,
        MotionKind::Spatial,
        reduced_motion,
    );
    let sel = spring_value(
        ui.ctx(),
        id.with("selected"),
        if selected { 1.0_f32 } else { 0.0_f32 },
        MotionScheme::EXPRESSIVE.spatial,
        reduced_motion,
    )
    .clamp(0.0, 1.06);
    // Tonal fill cross-fades smoothly with hover/selection springs instead of
    // snapping at a threshold.
    let hover_fill = lerp_color(
        roles.surface_container_low,
        roles.surface_container_high,
        hover.clamp(0.0, 1.0),
    );
    let fill = lerp_color(hover_fill, roles.secondary_container, sel.clamp(0.0, 1.0));
    let painter = ui.painter_at(rect.expand(2.0));
    let t = (hover * 0.16 + press * 0.55 + sel * 0.30).clamp(0.0, 1.0);
    // Wide list rows read as capsules, not squircles: morph corner radius
    // toward Capsule instead of tapering a 10:1 surface into a lens.
    let target_shape = if rect.width() > rect.height() * 2.8 {
        ShapeKind::Capsule
    } else {
        ShapeKind::Squircle
    };
    paint_morph_shape(
        &painter,
        rect.shrink(press.clamp(0.0, 1.0) * 1.5),
        ShapeKind::RoundedRect(26.0),
        target_shape,
        t,
        fill,
        Stroke::NONE,
        ppp,
    );
    if hover > 0.01 {
        let layer = if selected {
            roles.on_secondary_container
        } else {
            roles.on_surface
        };
        paint_state_layer(
            &painter,
            rect,
            ShapeKind::RoundedRect(26.0),
            layer,
            0.02 * hover,
            ppp,
        );
    }
    let inner = rect.shrink(18.0);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(rect);
    add_contents(&mut child);
    let resp = ui.interact(rect, id, Sense::click());
    if resp.clicked() {
        resp.request_focus();
    }
    if resp.has_focus() {
        paint_focus(&painter, rect, ShapeKind::RoundedRect(26.0), &roles, ppp);
    }
    resp
}
