//! Explicit egui 0.31 style bootstrap for Material 3 Expressive.
//!
//! `apply_style` overwrites spacing, interaction, visuals and text styles from
//! the M3E [`ColorRoles`] and type scale, and sets `animation_time = 0.0` so
//! egui's built-in linear tweening is disabled everywhere. Components must use
//! the spring engine in [`crate::motion`] instead.

use egui::style::{HandleShape, Selection, TextCursorStyle, WidgetVisuals, Widgets};
use egui::{Color32, Context, CornerRadius, CursorIcon, Margin, Shadow, Stroke, Visuals};

use crate::color::ColorRoles;
use crate::typography::egui_text_styles;

/// Build fully overridden egui visuals from M3E roles.
///
/// We start from the plain `Visuals::default()` value only to satisfy struct
/// completeness, then overwrite every color, stroke, corner radius, shadow and
/// interaction flag so no default gray, 1px border or drop shadow can leak.
pub fn m3e_visuals(roles: &ColorRoles, dark: bool) -> Visuals {
    let mut v = Visuals {
        dark_mode: dark,
        override_text_color: Some(roles.on_surface),
        ..Visuals::default()
    };
    v.widgets = Widgets {
        noninteractive: WidgetVisuals {
            bg_fill: roles.surface_container,
            weak_bg_fill: roles.surface_container_low,
            bg_stroke: Stroke::NONE,
            corner_radius: CornerRadius::same(12),
            fg_stroke: Stroke::new(1.0_f32, roles.on_surface),
            expansion: 0.0,
        },
        inactive: WidgetVisuals {
            bg_fill: roles.surface_container_high,
            weak_bg_fill: roles.surface_container_high,
            bg_stroke: Stroke::NONE,
            corner_radius: CornerRadius::same(16),
            // egui paints scrollbar handles from the inactive widget fg.
            fg_stroke: Stroke::new(1.0_f32, roles.on_surface_variant),
            expansion: 0.0,
        },
        hovered: WidgetVisuals {
            bg_fill: roles.surface_container_highest,
            weak_bg_fill: roles.surface_container_highest,
            bg_stroke: Stroke::NONE,
            corner_radius: CornerRadius::same(18),
            fg_stroke: Stroke::new(1.0_f32, roles.on_surface),
            expansion: 0.0,
        },
        active: WidgetVisuals {
            bg_fill: roles.primary_container,
            weak_bg_fill: roles.primary_container,
            // Keyboard focus ring for built-in widgets: >= 2px visible outline.
            bg_stroke: Stroke::new(2.0_f32, roles.focus_ring),
            corner_radius: CornerRadius::same(14),
            fg_stroke: Stroke::new(1.0_f32, roles.on_primary_container),
            expansion: 0.0,
        },
        open: WidgetVisuals {
            bg_fill: roles.secondary_container,
            weak_bg_fill: roles.secondary_container,
            bg_stroke: Stroke::NONE,
            corner_radius: CornerRadius::same(18),
            fg_stroke: Stroke::new(1.0_f32, roles.on_secondary_container),
            expansion: 0.0,
        },
    };
    v.selection = Selection {
        bg_fill: roles.primary_container,
        stroke: Stroke::new(2.0_f32, roles.primary),
    };
    v.hyperlink_color = roles.primary;
    v.faint_bg_color = roles.surface_container_low;
    v.extreme_bg_color = roles.surface_container_lowest;
    v.code_bg_color = roles.surface_container_high;
    v.warn_fg_color = roles.warning;
    v.error_fg_color = roles.error;
    v.window_corner_radius = CornerRadius::same(28);
    v.window_shadow = Shadow::NONE;
    v.window_fill = roles.surface_container_high;
    v.window_stroke = Stroke::NONE;
    v.window_highlight_topmost = false;
    v.menu_corner_radius = CornerRadius::same(20);
    v.panel_fill = roles.surface;
    v.popup_shadow = Shadow::NONE;
    v.resize_corner_size = 12.0;
    v.text_cursor = TextCursorStyle {
        stroke: Stroke::new(2.0_f32, roles.primary),
        preview: false,
        blink: true,
        on_duration: 0.5,
        off_duration: 0.5,
    };
    v.clip_rect_margin = 0.0;
    v.button_frame = true;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;
    v.striped = false;
    v.slider_trailing_fill = false;
    v.handle_shape = HandleShape::Circle;
    v.interact_cursor = Some(CursorIcon::PointingHand);
    v.image_loading_spinners = false;
    v
}

/// Apply the complete M3E style to an egui context.
pub fn apply_style(ctx: &Context, roles: &ColorRoles, dark: bool) {
    crate::fonts::install_fonts(ctx);
    let mut style = egui::Style::default();
    style.animation_time = 0.0;
    style.spacing = egui::style::Spacing {
        item_spacing: egui::vec2(10.0, 10.0),
        window_margin: Margin::same(20),
        button_padding: egui::vec2(18.0, 10.0),
        menu_margin: Margin::same(8),
        indent: 18.0,
        interact_size: egui::vec2(40.0, 40.0),
        slider_width: 240.0,
        slider_rail_height: 16.0,
        combo_width: 240.0,
        text_edit_width: 280.0,
        icon_width: 20.0,
        icon_width_inner: 10.0,
        icon_spacing: 8.0,
        default_area_size: egui::vec2(600.0, 420.0),
        tooltip_width: 320.0,
        menu_width: 220.0,
        menu_spacing: 6.0,
        indent_ends_with_horizontal_line: false,
        combo_height: 280.0,
        // Formal M3E scrollbar: 8pt rounded handle, always allocated when needed,
        // high-contrast handle color taken from the active ColorRoles.
        scroll: egui::style::ScrollStyle {
            floating: false,
            bar_width: 6.0,
            handle_min_length: 32.0,
            bar_inner_margin: 3.0,
            bar_outer_margin: 2.0,
            floating_width: 6.0,
            floating_allocated_width: 0.0,
            foreground_color: true,
            dormant_background_opacity: 0.0,
            dormant_handle_opacity: 0.48,
            ..egui::style::ScrollStyle::default()
        },
    };
    style.interaction = egui::style::Interaction {
        interact_radius: 4.0,
        resize_grab_radius_side: 5.0,
        resize_grab_radius_corner: 10.0,
        show_tooltips_only_when_still: true,
        tooltip_delay: 0.35,
        tooltip_grace_time: 0.2,
        selectable_labels: false,
        multi_widget_text_select: false,
    };
    style.visuals = m3e_visuals(roles, dark);
    style.text_styles = egui_text_styles();
    ctx.set_style(style);
}

/// Install the app-wide M3E style: registers fonts and applies the current
/// theme runtime (DynamicDark by default) so egui never leaks default visuals.
pub fn install_style(ctx: &Context) {
    crate::fonts::install_fonts(ctx);
    let state = crate::theme::theme_state(ctx);
    let seed = crate::theme::current_seed(ctx);
    let roles = state.roles(seed);
    apply_style(ctx, &roles, state.id.is_dark());
}

/// Transparent helper color shared by painted state layers.
pub fn transparent() -> Color32 {
    Color32::TRANSPARENT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::tokens::default_seed;
    use crate::color::{dynamic_roles, ToneKind};
    use egui::TextStyle;

    #[test]
    fn style_override_disables_egui_tweening_and_removes_default_chrome() {
        let ctx = Context::default();
        let roles = dynamic_roles(default_seed(), ToneKind::Dark);
        apply_style(&ctx, &roles, true);
        let style = ctx.style();
        assert_eq!(
            style.animation_time, 0.0,
            "egui built-in tween must be disabled"
        );
        assert_eq!(style.visuals.panel_fill, roles.surface);
        assert_eq!(style.visuals.window_fill, roles.surface_container_high);
        assert_eq!(style.visuals.override_text_color, Some(roles.on_surface));
        assert_eq!(style.visuals.window_stroke.width, 0.0);
        assert_eq!(style.visuals.window_shadow, Shadow::NONE);
        assert_eq!(style.visuals.popup_shadow, Shadow::NONE);
        for w in [
            &style.visuals.widgets.noninteractive,
            &style.visuals.widgets.inactive,
            &style.visuals.widgets.hovered,
            &style.visuals.widgets.open,
        ] {
            assert_eq!(w.bg_stroke.width, 0.0, "hard 1px widget border leaked");
        }
        assert!(
            style.visuals.widgets.active.bg_stroke.width >= 2.0,
            "focused/active widgets must keep a >=2px focus ring"
        );
        assert!(style.visuals.selection.stroke.width >= 2.0);
        assert_eq!(style.spacing.interact_size, egui::vec2(40.0, 40.0));
        assert_eq!(style.text_styles[&TextStyle::Body].size, 16.0);
        assert_eq!(style.text_styles[&TextStyle::Heading].size, 30.0);
    }

    #[test]
    fn light_and_high_contrast_styles_use_their_own_roles() {
        let ctx = Context::default();
        for kind in [ToneKind::Light, ToneKind::HighContrast] {
            let roles = dynamic_roles(default_seed(), kind);
            apply_style(&ctx, &roles, kind.is_dark());
            let s = ctx.style();
            assert_eq!(s.visuals.panel_fill, roles.surface);
            assert_eq!(s.visuals.dark_mode, kind.is_dark());
            assert_eq!(s.animation_time, 0.0);
            assert_ne!(s.visuals.panel_fill, Color32::BLACK);
            assert_ne!(s.visuals.panel_fill, Color32::WHITE);
        }
    }
}
