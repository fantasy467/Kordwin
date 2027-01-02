//! P9-R20-FIX canonical widget implementations and painting layer.
//!
//! Every control visual (Switch, StateLayer, Ripple, Button, ConnectedButtonGroup
//! tab, Volume/Wave slider, list-row hover) is painted from this single module.
//! `main.rs` and `gallery.rs` keep only interaction/state adapters, layout and
//! probe logging; no local rounded/hover/ripple/SDF/path drawing lives there.
//! Geometry and animation kernels remain in the sibling CirrusMusic atoms.

use crate::atoms;
use crate::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use atoms::{GroupPosition, RoundedRadii, SwitchFrame};

fn paint_polygon_fixed(pts: Vec<(f32, f32)>, w: f32, h: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let bx = bounds.origin.x.as_f32();
            let by = bounds.origin.y.as_f32();
            let points: Vec<Point<Pixels>> = pts
                .iter()
                .map(|&(x, y)| point(px(bx + x), px(by + y)))
                .collect();
            let mut builder = PathBuilder::fill();
            builder.add_polygon(&points, true);
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .w(px(w))
    .h(px(h))
    .into_any_element()
}

/// Canonical anti-aliased four-radius rounded fill at fixed geometry.
pub fn rounded_fill(w: f32, h: f32, radii: RoundedRadii, color: Hsla) -> AnyElement {
    let pts = atoms::rounded_polygon_radii(w.max(1.0), h.max(1.0), radii, 8);
    paint_polygon_fixed(pts, w, h, color)
}

/// Canonical four-radius rounded fill that follows the laid-out parent bounds.
pub fn rounded_fill_bounds(radii: RoundedRadii, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            if w <= 0.5 || h <= 0.5 {
                return;
            }
            let bx = bounds.origin.x.as_f32();
            let by = bounds.origin.y.as_f32();
            let pts = atoms::rounded_polygon_radii(w, h, radii, 8);
            let points: Vec<Point<Pixels>> = pts
                .iter()
                .map(|&(x, y)| point(px(bx + x), px(by + y)))
                .collect();
            let mut builder = PathBuilder::fill();
            builder.add_polygon(&points, true);
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .w_full()
    .h_full()
    .into_any_element()
}

/// Canonical StateLayer overlay (hover only) clipped to four independent radii.
pub fn state_layer_overlay_fixed(
    w: f32,
    h: f32,
    radii: RoundedRadii,
    hover_color: Hsla,
    hovered: bool,
    hover_progress: f32,
) -> AnyElement {
    let a = atoms::state_layer::hover_layer_alpha(hovered, hover_progress);
    if a <= 0.0005 {
        return div().into_any_element();
    }
    rounded_fill(w, h, radii, hover_color.opacity(a))
}

/// StateLayer overlay that fills laid-out bounds; no square corner mask.
pub fn state_layer_overlay_bounds(
    radii: RoundedRadii,
    hover_color: Hsla,
    hovered: bool,
    hover_progress: f32,
) -> AnyElement {
    let a = atoms::state_layer::hover_layer_alpha(hovered, hover_progress);
    if a <= 0.0005 {
        return div().into_any_element();
    }
    rounded_fill_bounds(radii, hover_color.opacity(a))
}

/// StateLayer overlay with a uniform radius filling laid-out bounds.
pub fn state_layer_overlay_radius_bounds(
    radius: f32,
    hover_color: Hsla,
    hovered: bool,
    hover_progress: f32,
) -> AnyElement {
    state_layer_overlay_bounds(
        RoundedRadii::all(radius.max(0.0)),
        hover_color,
        hovered,
        hover_progress,
    )
}

/// List row hover StateLayer clipped to its four-radius host.
pub fn list_row_overlay(
    p: &Palette,
    radii: RoundedRadii,
    hovered: bool,
    hover_progress: f32,
) -> AnyElement {
    state_layer_overlay_bounds(radii, p.fg, hovered, hover_progress)
}

/// Canonical clipped ripple overlay. `hold_ms` is time since press (or frozen
/// probe time), `release_ms` is time since release (None while pressed).
pub fn ripple_overlay_at(
    w: f32,
    h: f32,
    radii: RoundedRadii,
    origin: (f32, f32),
    hold_ms: f32,
    release_ms: Option<f32>,
    color: Hsla,
) -> AnyElement {
    if release_ms.map(|x| x >= 150.0).unwrap_or(false) {
        return div().into_any_element();
    }
    let circle_r = atoms::state_layer::ripple_radius(w, h, origin.0, origin.1, hold_ms);
    let alpha = atoms::state_layer::ripple_alpha(hold_ms, release_ms);
    if alpha <= 0.001 {
        return div().into_any_element();
    }
    let poly =
        atoms::ripple_clipped_radii(w.max(1.0), h.max(1.0), radii, origin.0, origin.1, circle_r);
    if poly.len() < 3 {
        return div().into_any_element();
    }
    paint_polygon_fixed(poly, w, h, color.opacity(alpha))
}

/// Canonical uniform-radius ripple overlay.
pub fn ripple_overlay_radius_at(
    w: f32,
    h: f32,
    radius: f32,
    origin: (f32, f32),
    hold_ms: f32,
    release_ms: Option<f32>,
    color: Hsla,
) -> AnyElement {
    ripple_overlay_at(
        w,
        h,
        RoundedRadii::all(radius.max(0.0)),
        origin,
        hold_ms,
        release_ms,
        color,
    )
}

// ---------------------------------------------------------------------------
// Switch (CirrusMusic Switch.qml, compact 40x22 product gate)
// ---------------------------------------------------------------------------

/// Canonical Switch outline width: 2px when OFF (selection 0), 0px when ON
/// (selection 1); shared by switch_surface and the geometry probe.
pub fn switch_outline_width(selection: f32) -> f32 {
    atoms::switch::SWITCH_OUTLINE_WIDTH * (1.0 - selection.clamp(0.0, 1.0))
}

/// Canonical Switch surface. Caller supplies the sampled spring frame and
/// hover progress; returned stateful div still accepts real pointer listeners.
pub fn switch_surface(
    p: &Palette,
    id: &str,
    frame: SwitchFrame,
    hovered: bool,
    hover_progress: f32,
    ripple: AnyElement,
) -> Stateful<Div> {
    let sel = frame.selection.clamp(0.0, 1.0);
    let pos = frame.position.clamp(0.0, 1.0);
    let handle = frame.handle.clamp(
        atoms::switch::SWITCH_HANDLE_OFF - 1.0,
        atoms::switch::SWITCH_HANDLE_DOWN + 1.0,
    );
    let off_track = crate::mix_hsla(p.bg, p.muted, 0.14);
    let track_bg = crate::mix_hsla(off_track, p.accent, sel);
    let outline_a = (1.0 - sel).clamp(0.0, 1.0);
    let deep_gray = crate::mix_hsla(p.muted, p.fg, 0.35);
    let thumb_bg = crate::mix_hsla(deep_gray, p.on_accent, sel);
    let outline_w = switch_outline_width(sel);
    let tw = atoms::switch::SWITCH_TRACK_W;
    let th = atoms::switch::SWITCH_TRACK_H;
    let tr = atoms::switch::SWITCH_TRACK_RADIUS;
    let center_x =
        atoms::switch::SWITCH_HANDLE_CENTER_OFF + pos * atoms::switch::SWITCH_HANDLE_CENTER_SPAN;
    let left = center_x - handle * 0.5;
    let top = (th - handle) * 0.5;
    let radii = RoundedRadii::all(tr);
    let mut root = div()
        .id(id.to_string())
        .relative()
        .w(px(tw))
        .h(px(th))
        .cursor_pointer()
        .child(rounded_fill(tw, th, radii, track_bg));
    if outline_w > 0.01 {
        root = root
            .child(rounded_fill(tw, th, radii, deep_gray.opacity(outline_a)))
            .child(
                div()
                    .absolute()
                    .top(px(outline_w))
                    .left(px(outline_w))
                    .w(px(tw - 2.0 * outline_w))
                    .h(px(th - 2.0 * outline_w))
                    .child(rounded_fill(
                        tw - 2.0 * outline_w,
                        th - 2.0 * outline_w,
                        RoundedRadii::all((tr - outline_w).max(0.0)),
                        track_bg,
                    )),
            );
    }
    root.child(state_layer_overlay_fixed(
        tw,
        th,
        radii,
        p.fg,
        hovered,
        hover_progress,
    ))
    .child(
        div()
            .absolute()
            .left(px(left - outline_w))
            .top(px(top - outline_w))
            .w(px(handle))
            .h(px(handle))
            .rounded(px(handle * 0.5))
            .bg(thumb_bg),
    )
    .child(ripple)
}

// ---------------------------------------------------------------------------
// Button / ConnectedButtonGroup tab
// ---------------------------------------------------------------------------

/// Animate every connected tab corner independently through FAST spatial springs.
pub fn animated_group_radii(
    prefix: &str,
    target: RoundedRadii,
    window: &mut Window,
    cx: &mut App,
) -> RoundedRadii {
    let mut spring = |suffix: &str, value: f32| {
        atoms::ui_spring(
            format!("{prefix}-{suffix}"),
            value,
            crate::components::EXPRESSIVE_FAST_SPATIAL,
            0.1,
            window,
            cx,
        )
    };
    RoundedRadii {
        top_left: spring("rtl", target.top_left),
        top_right: spring("rtr", target.top_right),
        bottom_right: spring("rbr", target.bottom_right),
        bottom_left: spring("rbl", target.bottom_left),
    }
}

// ---------------------------------------------------------------------------
// P9-R21 M3E Button / IconButton / Chip canonical surfaces
// ---------------------------------------------------------------------------

/// Rounded-rect stroke helper (focus ring, outlined button border).
pub fn rounded_stroke(w: f32, h: f32, radii: RoundedRadii, width: f32, color: Hsla) -> AnyElement {
    let w = w.max(1.0);
    let h = h.max(1.0);
    let pts = atoms::rounded_polygon_radii(w, h, radii.clamped_for(w, h), 8);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let bx = bounds.origin.x.as_f32();
            let by = bounds.origin.y.as_f32();
            let points: Vec<Point<Pixels>> = pts
                .iter()
                .map(|&(x, y)| point(px(bx + x), px(by + y)))
                .collect();
            let mut builder = PathBuilder::stroke(px(width));
            for (i, pt) in points.iter().enumerate() {
                if i == 0 {
                    builder.move_to(*pt);
                } else {
                    builder.line_to(*pt);
                }
            }
            if let Some(first) = points.first() {
                builder.line_to(*first);
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .w(px(w))
    .h(px(h))
    .into_any_element()
}

pub struct M3eButtonSpec<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub icon: Option<IconName>,
    pub trailing_icon: Option<IconName>,
    pub w: f32,
    pub h: f32,
    pub radii: RoundedRadii,
    pub bg: Hsla,
    pub fg: Hsla,
    pub state_color: Hsla,
    pub icon_size: f32,
    pub font_size: f32,
    pub font_weight: FontWeight,
    pub hovered: bool,
    pub hover_progress: f32,
    pub focused: bool,
    pub pressed: bool,
    pub enabled: bool,
    pub outline: Option<(f32, Hsla)>,
    pub ripple: AnyElement,
    pub focus_color: Hsla,
}

/// Canonical CirrusMusic Button.qml surface (ButtonContainer + StateLayer +
/// FocusRing + Button content). Used by Button/IconButton, ConnectedButtonGroup,
/// StandardButtonGroup and gallery.
pub fn button_m3e_surface(spec: M3eButtonSpec<'_>) -> Stateful<Div> {
    let w = spec.w.max(spec.h).max(1.0);
    let h = spec.h.max(1.0);
    let radii = spec.radii.clamped_for(w, h);
    let gap = if spec.label.is_empty() { 0.0 } else { 6.0 };
    let mut root = div()
        .id(spec.id.to_string())
        .relative()
        .w(px(w))
        .h(px(h))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(gap))
        .overflow_hidden()
        .cursor_pointer();
    if spec.bg.a > 0.001 {
        root = root.child(rounded_fill(w, h, radii, spec.bg));
    }
    if let Some((ow, color)) = spec.outline {
        if ow > 0.01 {
            root = root.child(rounded_stroke(w, h, radii, ow, color));
        }
    }
    root = root.child(state_layer_overlay_fixed(
        w,
        h,
        radii,
        spec.state_color,
        spec.hovered && spec.enabled,
        spec.hover_progress,
    ));
    if let Some(ic) = spec.icon {
        root = root.child(
            Icon::new(ic)
                .with_size(px(spec.icon_size.max(12.0)))
                .text_color(spec.fg),
        );
    }
    if !spec.label.is_empty() {
        root = root.child(
            div()
                .text_color(spec.fg)
                .text_size(px(spec.font_size))
                .font_weight(crate::fonts::floor_weight(spec.font_weight))
                .truncate()
                .child(spec.label.to_string()),
        );
    }
    if let Some(t) = spec.trailing_icon {
        root = root.child(
            Icon::new(t)
                .with_size(px(spec.icon_size.max(12.0)))
                .text_color(spec.fg),
        );
    }
    if spec.focused {
        root = root.child(rounded_stroke(
            (w - 4.0).max(1.0),
            (h - 4.0).max(1.0),
            RoundedRadii {
                top_left: (radii.top_left - 2.0).max(0.0),
                top_right: (radii.top_right - 2.0).max(0.0),
                bottom_right: (radii.bottom_right - 2.0).max(0.0),
                bottom_left: (radii.bottom_left - 2.0).max(0.0),
            },
            2.0,
            spec.focus_color,
        ));
    }
    let _ = spec.pressed;
    root.child(spec.ripple)
}

pub struct ChipOptions<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub icon: Option<IconName>,
    pub selected: bool,
    pub hovered: bool,
    pub hover_progress: f32,
    pub focused: bool,
    pub pressed: bool,
    pub width: f32,
    pub height: f32,
    pub label_max_w: f32,
    pub ripple: AnyElement,
}

pub struct M3eChipSpec<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub icon: Option<IconName>,
    pub selected: bool,
    pub hovered: bool,
    pub hover_progress: f32,
    pub focused: bool,
    pub pressed: bool,
    pub width: f32,
    pub height: f32,
    pub label_max_w: f32,
    pub ripple: AnyElement,
}

/// Canonical CirrusMusic Chip.qml surface: 32px high, 8px corners, filter
/// selected fills SecondaryContainer (Palette primary_container) and shows the
/// check glyph; unselected is outlined 1px.
pub fn chip_surface(p: &Palette, spec: M3eChipSpec<'_>) -> Stateful<Div> {
    let h = spec.height.max(24.0);
    let w = spec.width.max(h);
    let sel = if spec.selected { 1.0 } else { 0.0 };
    let bg = p.primary_container.opacity(sel);
    let fg = crate::mix_hsla(p.muted, p.on_primary_container, sel);
    let icon_color = crate::mix_hsla(p.accent, p.on_primary_container, sel);
    let radii = RoundedRadii::all(8.0);
    let label_w = if spec.label_max_w > 0.0 {
        spec.label_max_w
    } else {
        (w - 28.0).max(0.0)
    };
    let mut root = div()
        .id(spec.id.to_string())
        .relative()
        .w(px(w))
        .h(px(h))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .overflow_hidden()
        .cursor_pointer();
    if sel > 0.01 {
        root = root.child(rounded_fill(w, h, radii, bg));
    } else {
        root = root.child(rounded_stroke(w, h, radii, 1.0, p.muted.opacity(0.55)));
    }
    root = root
        .child(state_layer_overlay_fixed(
            w,
            h,
            radii,
            if spec.selected {
                p.on_primary_container
            } else {
                p.muted
            },
            spec.hovered,
            spec.hover_progress,
        ))
        .when_some(
            spec.icon.or(if spec.selected {
                Some(IconName::Check)
            } else {
                None
            }),
            |r, ic| r.child(Icon::new(ic).with_size(px(18.)).text_color(icon_color)),
        )
        .child(
            div()
                .max_w(px(label_w))
                .text_color(fg)
                .text_size(px(14.))
                .font_weight(crate::fonts::floor_weight(FontWeight::MEDIUM))
                .truncate()
                .child(spec.label.to_string()),
        );
    if spec.focused {
        root = root.child(rounded_stroke(
            w - 4.0,
            h - 4.0,
            RoundedRadii::all(6.0),
            2.0,
            p.accent,
        ));
    }
    let _ = spec.pressed;
    root.child(spec.ripple)
}

// ---------------------------------------------------------------------------
// Volume / Wave slider (CirrusMusic Slider.qml + WaveLine)
// ---------------------------------------------------------------------------

/// Canonical volume slider: 4px active/inactive track halves with 6px gap,
/// 4x4 end stop dot, 2px/4px × 16px handle bar, inner radius 2, no track hover.
pub fn volume_slider_surface(
    id: &str,
    width: f32,
    height: f32,
    pos: f32,
    pressed: bool,
    active: Hsla,
    inactive: Hsla,
    dot: Hsla,
) -> Stateful<Div> {
    let pos = pos.clamp(0.0, 1.0);
    let hx = atoms::slider_wave::handle_x(width, pos);
    let (active_end, inactive_start) = atoms::slider_wave::split_around_handle(hx, width);
    let handle_w = atoms::slider_wave::handle_width(pressed, false);
    let cy = height * 0.5;
    let track_h = atoms::slider_wave::VOLUME_TRACK_HEIGHT;
    let handle_h = atoms::slider_wave::VOLUME_HANDLE_HEIGHT;
    let dot_sz = atoms::slider_wave::STOP_DOT;
    div()
        .id(id.to_string())
        .relative()
        .w(px(width))
        .h(px(height))
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left(px(inactive_start))
                .top(px(cy - track_h * 0.5))
                .w(px((width - inactive_start).max(0.0)))
                .h(px(track_h))
                .rounded(px(atoms::slider_wave::SLIDER_INNER_RADIUS))
                .bg(inactive),
        )
        .child(
            div()
                .absolute()
                .left(px(0.))
                .top(px(cy - track_h * 0.5))
                .w(px(active_end.max(0.0)))
                .h(px(track_h))
                .rounded(px(atoms::slider_wave::SLIDER_INNER_RADIUS))
                .bg(active),
        )
        .child(
            div()
                .absolute()
                .left(px((width - dot_sz).max(0.0)))
                .top(px(cy - dot_sz * 0.5))
                .w(px(dot_sz))
                .h(px(dot_sz))
                .rounded(px(dot_sz * 0.5))
                .bg(dot),
        )
        .child(
            div()
                .absolute()
                .left(px(hx - handle_w * 0.5))
                .top(px(cy - handle_h * 0.5))
                .w(px(handle_w))
                .h(px(handle_h))
                .rounded(px(1.))
                .bg(active),
        )
}

pub struct WaveSliderSpec<'a> {
    pub id: &'a str,
    /// Some(fixed logical width) or None for a flex_1 fill-width host.
    pub width: Option<f32>,
    pub height: f32,
    pub pos: f32,
    pub pressed: bool,
    /// 3px cap when playing; folds to 0 via SLOW_EFFECTS when paused.
    pub wave_amp: f32,
    pub wave_t: f32,
    pub active: Hsla,
    pub inactive: Hsla,
    pub dot: Hsla,
    pub ripple: AnyElement,
    /// When set, replaces the wave track with the caller's inline loading bar
    /// (the handle/ripple remain the canonical slider chrome).
    pub loading_fill: Option<AnyElement>,
}

/// Canonical WaveLine progress slider: left played continuous sine wave
/// (thickness 3.5, amp 3 -> 0), right straight line, 4x4 stop dot, 6px gap
/// around a 2px/4px × 20px handle, no whole-track hover rectangle.
pub fn wave_slider_surface(spec: WaveSliderSpec<'_>) -> Stateful<Div> {
    let pos = spec.pos.clamp(0.0, 1.0);
    let pressed = spec.pressed;
    let wave_amp = spec.wave_amp;
    let wave_t = spec.wave_t;
    let active = spec.active;
    let inactive = spec.inactive;
    let dot_color = spec.dot;
    let handle_w = atoms::slider_wave::handle_width(pressed, false);
    let track_thickness = atoms::slider_wave::WAVE_TRACK_THICKNESS;
    let handle_h = atoms::slider_wave::WAVE_HANDLE_HEIGHT;
    let mut root = div().id(spec.id.to_string()).relative().cursor_pointer();
    root = if let Some(w) = spec.width {
        root.w(px(w))
    } else {
        root.flex_1().min_w(px(0.))
    };
    let track: AnyElement = if let Some(loading) = spec.loading_fill {
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .child(div().w_full().px(px(1.)).child(loading))
            .into_any_element()
    } else {
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                let ox = bounds.origin.x.as_f32();
                let cy = bounds.origin.y.as_f32() + h * 0.5;
                if w <= 1.0 {
                    return;
                }
                let played_px = (pos * w).clamp(0.0, w);
                let (left_end, right_start) = atoms::slider_wave::split_around_handle(played_px, w);
                let mut base = PathBuilder::stroke(px(track_thickness));
                if right_start < w - 0.01 {
                    base.move_to(point(px(ox + right_start), px(cy)));
                    base.line_to(point(px(ox + w), px(cy)));
                }
                if let Ok(path) = base.build() {
                    window.paint_path(path, inactive);
                }
                let dot_c = point(px(ox + w - 2.), px(cy));
                let mut dot = PathBuilder::fill();
                let dot_pts: Vec<Point<Pixels>> = (0..16)
                    .map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / 16.0;
                        point(
                            px(dot_c.x.as_f32() + 2.0 * a.cos()),
                            px(dot_c.y.as_f32() + 2.0 * a.sin()),
                        )
                    })
                    .collect();
                dot.add_polygon(&dot_pts, true);
                if let Ok(path) = dot.build() {
                    window.paint_path(path, dot_color);
                }
                if played_px > 0.002 && left_end > 0.01 {
                    let step = 2.0f32;
                    let n = ((left_end / step).ceil().max(1.0)) as usize;
                    let mut accent_path = PathBuilder::stroke(px(track_thickness));
                    for i in 0..=n {
                        let x = (i as f32 * step).min(left_end);
                        let y = cy + atoms::slider_wave::wave_y(x, w, wave_t, wave_amp);
                        let pt = point(px(ox + x), px(y));
                        if i == 0 {
                            accent_path.move_to(pt);
                        } else {
                            accent_path.line_to(pt);
                        }
                    }
                    if let Ok(path) = accent_path.build() {
                        window.paint_path(path, active);
                    }
                }
            },
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .w_full()
        .h_full()
        .into_any_element()
    };
    root.h(px(spec.height))
        .child(track)
        .child(
            div()
                .absolute()
                .left(relative(pos))
                .top(px((spec.height - handle_h) * 0.5))
                .ml(px(-handle_w * 0.5))
                .w(px(handle_w))
                .h(px(handle_h))
                .rounded(px(2.))
                .bg(active),
        )
        .child(spec.ripple)
}
