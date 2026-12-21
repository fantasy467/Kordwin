//! Wavy Progress Indicator — the primary M3E playback progress control.
//!
//! Played portion is a sampled sine wave stroke whose phase flows with real
//! frame time; pausing flattens amplitude through an Effect Spring (critically
//! damped, never bounces). The track is a rounded tonal line. Supports pointer
//! seek/drag, hover time preview and Left/Right keyboard steps.

use egui::{Id, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

use crate::components::common::{allocate_interactive, paint_focus, with_alpha};
use crate::motion::{spring_value, MotionScheme};
use crate::shape::{paint_shape, ShapeKind};
use crate::theme::roles_ui;
use crate::typography::{font_id, TypeRole};

/// Default waveform geometry (logical px).
pub const WAVE_AMPLITUDE: f32 = 5.0;
pub const WAVE_WAVELENGTH: f32 = 28.0;
pub const WAVE_LINE_WIDTH: f32 = 4.0;
const PHASE_SPEED: f32 = 5.2;

fn format_mmss(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "0:00".to_owned();
    }
    let total = secs.round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Draw the wavy progress indicator.
///
/// Returns `Some(new_value)` when the user drags, clicks or uses arrow keys to
/// change the 0..=1 value. `duration_secs` powers the hover preview label.
pub fn wavy_progress(
    ui: &mut Ui,
    id: Id,
    value: f32,
    playing: bool,
    reduced_motion: bool,
    width: f32,
    duration_secs: Option<f64>,
) -> Option<f32> {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let height = 36.0;
    let (rect, resp) = allocate_interactive(
        ui,
        Vec2::new(width.max(120.0), height),
        id,
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    let x0 = rect.min.x + 8.0;
    let x1 = rect.max.x - 8.0;
    let cy = rect.center().y;
    let track_w = (x1 - x0).max(1.0);

    // Phase advances only while playing; reduced motion freezes the wave.
    let dt_now = ui.ctx().input(|i| i.stable_dt).clamp(0.0, 0.05);
    let phase = ui.ctx().data_mut(|d| {
        let p: &mut f32 = d.get_temp_mut_or_insert_with(id.with("phase"), || 0.0_f32);
        if playing && !reduced_motion {
            *p = (*p + dt_now * PHASE_SPEED) % std::f32::consts::TAU;
        }
        *p
    });
    if playing && !reduced_motion {
        ui.ctx().request_repaint();
    }

    // Effect spring flattens/stretches wave amplitude; never overshoots.
    let target_amp = if playing { WAVE_AMPLITUDE } else { 0.0 };
    let amp = spring_value(
        ui.ctx(),
        id.with("amplitude"),
        target_amp,
        MotionScheme::EXPRESSIVE.effect,
        reduced_motion,
    )
    .max(0.0);

    let mut new_value: Option<f32> = None;
    let preview_t = if let Some(pos) = ui.ctx().pointer_interact_pos() {
        if resp.hovered() || resp.dragged() {
            Some(((pos.x - x0) / track_w).clamp(0.0, 1.0))
        } else {
            None
        }
    } else {
        None
    };
    if resp.dragged() {
        if let Some(t) = preview_t {
            new_value = Some(t);
        }
    }
    if resp.clicked() {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            new_value = Some(((pos.x - x0) / track_w).clamp(0.0, 1.0));
        }
    }
    if resp.has_focus() {
        let step = ui.input(|i| {
            let left = i.key_pressed(egui::Key::ArrowLeft);
            let right = i.key_pressed(egui::Key::ArrowRight);
            if right {
                Some(0.02)
            } else if left {
                Some(-0.02)
            } else {
                None
            }
        });
        if let Some(delta) = step {
            new_value = Some((value + delta).clamp(0.0, 1.0));
        }
    }
    if new_value.is_some() {
        resp.request_focus();
    }
    let shown_value = new_value.unwrap_or(value).clamp(0.0, 1.0);
    resp.widget_info(|| egui::WidgetInfo::slider(true, f64::from(shown_value), ""));
    let played_w = track_w * shown_value;
    let end_x = x0 + played_w;

    // Unplayed rounded track.
    let track_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, cy),
        Vec2::new(track_w, WAVE_LINE_WIDTH + 1.0),
    );
    paint_shape(
        &painter,
        track_rect,
        ShapeKind::Capsule,
        roles.surface_container_highest,
        Stroke::NONE,
        ppp,
    );

    // Played waveform: sample the sine path every ~3 logical px.
    if played_w > 0.5 {
        let step = 3.0_f32.max(1.0 / ppp.max(1.0));
        let mut points: Vec<Pos2> = Vec::with_capacity((played_w / step) as usize + 2);
        let mut x = x0;
        while x < end_x {
            let theta = (x - x0) / WAVE_WAVELENGTH * std::f32::consts::TAU + phase;
            let taper = ((x - x0) / 14.0)
                .clamp(0.0, 1.0)
                .min(((end_x - x) / 14.0).clamp(0.25, 1.0));
            let y = cy + amp * theta.sin() * taper;
            points.push(Pos2::new(x, y));
            x += step;
        }
        let theta_end = (end_x - x0) / WAVE_WAVELENGTH * std::f32::consts::TAU + phase;
        points.push(Pos2::new(end_x, cy + amp * theta_end.sin() * 0.25));
        if points.len() >= 2 {
            if amp < 0.15 {
                // Straight express line when fully flattened.
                let line_rect = Rect::from_center_size(
                    Pos2::new(x0 + played_w * 0.5, cy),
                    Vec2::new(played_w.max(1.0), WAVE_LINE_WIDTH),
                );
                paint_shape(
                    &painter,
                    line_rect,
                    ShapeKind::Capsule,
                    roles.primary,
                    Stroke::NONE,
                    ppp,
                );
            } else {
                painter.add(Shape::line(
                    points,
                    Stroke::new(WAVE_LINE_WIDTH, roles.primary),
                ));
            }
        }
    }

    // Playhead knob with tonal halo.
    let knob_r = 7.0;
    if preview_t.is_some() || resp.has_focus() || resp.hovered() {
        let target = if preview_t.is_some() { 1.0 } else { 0.55 };
        let halo = spring_value(
            ui.ctx(),
            id.with("halo"),
            target,
            MotionScheme::EXPRESSIVE.effect,
            reduced_motion,
        )
        .clamp(0.0, 1.0);
        painter.circle_filled(
            Pos2::new(end_x, cy),
            knob_r * 1.8,
            with_alpha(roles.primary, 0.16 * halo),
        );
    }
    painter.circle_filled(Pos2::new(end_x, cy), knob_r, roles.primary);
    painter.circle_filled(Pos2::new(end_x, cy), knob_r * 0.42, roles.on_primary);

    // Hover/drag preview time bubble.
    if let Some(t) = preview_t {
        let preview_secs = duration_secs.map(|d| d * f64::from(t));
        let label = preview_secs
            .map(format_mmss)
            .unwrap_or_else(|| format!("{}%", (t * 100.0).round() as i32));
        let font = font_id(TypeRole::LabelSmall, true);
        let galley = painter.layout_no_wrap(label, font, roles.inverse_on_surface);
        let bubble_w = galley.size().x + 16.0;
        let bubble = Rect::from_center_size(
            Pos2::new(
                (x0 + track_w * t).clamp(rect.min.x + bubble_w * 0.5, rect.max.x - bubble_w * 0.5),
                rect.min.y - 16.0,
            ),
            Vec2::new(bubble_w, 22.0),
        );
        paint_shape(
            &painter,
            bubble,
            ShapeKind::Capsule,
            roles.inverse_surface,
            Stroke::NONE,
            ppp,
        );
        painter.galley(
            Pos2::new(
                bubble.center().x - galley.size().x * 0.5,
                bubble.center().y - galley.size().y * 0.5,
            ),
            galley,
            roles.inverse_on_surface,
        );
        // Thin vertical marker at preview position.
        let px = x0 + track_w * t;
        painter.line_segment(
            [Pos2::new(px, cy - 10.0), Pos2::new(px, cy + 10.0)],
            Stroke::new(2.0_f32, with_alpha(roles.primary, 0.75)),
        );
    }

    if resp.has_focus() {
        paint_focus(
            &painter,
            track_rect.expand(2.0),
            ShapeKind::Capsule,
            &roles,
            ppp,
        );
    }
    new_value
}

/// Helper for callers that only have a `Ui` and want a preview string without
/// painting (keeps format consistent with the component).
pub fn format_time(secs: f64) -> String {
    format_mmss(secs)
}
