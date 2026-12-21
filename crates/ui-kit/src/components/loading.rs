//! Morphing Loading Indicator — cyclic polygon interpolation + slow rotation.
//! Replaces the legacy ring spinner everywhere with painted polygon morphing.

use egui::{Id, Pos2, Sense, Shape, Stroke, Ui, Vec2};

use crate::components::common::allocate_interactive;
use crate::shape::{paint_shape, MorphShape};
use crate::theme::roles_ui;

const VERTICES: usize = 48;

fn unit_polygon(shape: MorphShape) -> Vec<Pos2> {
    let mut pts = Vec::with_capacity(VERTICES);
    for i in 0..VERTICES {
        let a = std::f32::consts::TAU * (i as f32) / VERTICES as f32;
        let (x, y) = match shape {
            MorphShape::Circle => (a.cos(), a.sin()),
            MorphShape::Squircle => {
                let c = a.cos();
                let s = a.sin();
                (
                    c.signum() * c.abs().powf(0.5),
                    s.signum() * s.abs().powf(0.5),
                )
            }
            MorphShape::Triangle => {
                // Resample a triangle outline to VERTICES points by angle.
                let k = (a + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
                let seg = (k / (std::f32::consts::TAU / 3.0)).floor() as usize % 3;
                let local = (k % (std::f32::consts::TAU / 3.0)) / (std::f32::consts::TAU / 3.0);
                let v0 = [(0.0, -1.0), (0.866, 0.5), (-0.866, 0.5)][seg];
                let v1 = [(0.0, -1.0), (0.866, 0.5), (-0.866, 0.5)][(seg + 1) % 3];
                (v0.0 + (v1.0 - v0.0) * local, v0.1 + (v1.1 - v0.1) * local)
            }
            MorphShape::Hexagon => {
                let k = a.rem_euclid(std::f32::consts::TAU);
                let seg = (k / (std::f32::consts::TAU / 6.0)).floor() as usize % 6;
                let local = (k % (std::f32::consts::TAU / 6.0)) / (std::f32::consts::TAU / 6.0);
                let v = |idx: usize| {
                    let ang = std::f32::consts::TAU * (idx as f32) / 6.0;
                    (ang.cos(), ang.sin())
                };
                let v0 = v(seg);
                let v1 = v(seg + 1);
                (v0.0 + (v1.0 - v0.0) * local, v0.1 + (v1.1 - v0.1) * local)
            }
        };
        pts.push(Pos2::new(x, y));
    }
    pts
}

/// Blend two normalized outlines by `t` (0..=1) and scale/rotate into `rect`.
pub fn morph_outline(
    rect: egui::Rect,
    from: MorphShape,
    to: MorphShape,
    t: f32,
    rotation: f32,
) -> Vec<Pos2> {
    let a = unit_polygon(from);
    let b = unit_polygon(to);
    let t = t.clamp(0.0, 1.0);
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let (sin, cos) = rotation.sin_cos();
    a.iter()
        .zip(b.iter())
        .map(|(p, q)| {
            let x = p.x + (q.x - p.x) * t;
            let y = p.y + (q.y - p.y) * t;
            Pos2::new(c.x + (x * cos - y * sin) * r, c.y + (x * sin + y * cos) * r)
        })
        .collect()
}

/// Paint the morphing loading indicator inside a square of `size`.
///
/// Under ReducedMotion the shape and rotation stay static (no repaint loop).
pub fn loading_indicator(ui: &mut Ui, id: Id, size: f32, reduced_motion: bool) {
    let roles = roles_ui(ui);
    let ppp = ui.ctx().pixels_per_point();
    let (rect, _) = allocate_interactive(ui, Vec2::splat(size.max(24.0)), id, Sense::hover());
    let seq = [
        MorphShape::Circle,
        MorphShape::Squircle,
        MorphShape::Hexagon,
        MorphShape::Triangle,
        MorphShape::Circle,
    ];
    let (from, to, t, rotation) = if reduced_motion {
        (MorphShape::Squircle, MorphShape::Squircle, 0.0, 0.0)
    } else {
        let time = ui.ctx().input(|i| i.time) as f32;
        let cycle = (time * 0.55).rem_euclid(seq.len() as f32 - 1.0);
        let idx = cycle.floor() as usize;
        let local = cycle - idx as f32;
        // Smoothstep local weight between two polygons.
        let t = local * local * (3.0 - 2.0 * local);
        ui.ctx().request_repaint();
        (seq[idx], seq[idx + 1], t, time * 0.9)
    };
    let outline = morph_outline(rect.shrink(size * 0.18), from, to, t, rotation);
    let painter = ui.painter();
    // Soft tonal halo layer + crisp outline stroke.
    let halo: Vec<Pos2> = outline
        .iter()
        .map(|p| rect.center() + (*p - rect.center()) * 1.18)
        .collect();
    painter.add(Shape::Path(egui::epaint::PathShape::convex_polygon(
        halo,
        roles.primary_container.gamma_multiply(0.55),
        Stroke::NONE,
    )));
    painter.add(Shape::Path(egui::epaint::PathShape::convex_polygon(
        outline,
        roles.surface_container_highest,
        Stroke::new(3.0_f32, roles.primary),
    )));
    let center_r = size * 0.07;
    paint_shape(
        painter,
        egui::Rect::from_center_size(rect.center(), Vec2::splat(center_r * 2.0)),
        crate::shape::ShapeKind::Squircle,
        roles.tertiary,
        Stroke::NONE,
        ppp,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_morph_outline_is_closed_and_inside_bounds() {
        let rect = egui::Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::splat(100.0));
        for (a, b, t) in [
            (MorphShape::Circle, MorphShape::Squircle, 0.0),
            (MorphShape::Squircle, MorphShape::Hexagon, 0.5),
            (MorphShape::Hexagon, MorphShape::Triangle, 1.0),
        ] {
            let pts = morph_outline(rect, a, b, t, 0.7);
            assert_eq!(pts.len(), VERTICES);
            for p in pts {
                assert!(p.x >= -4.0 && p.x <= 104.0, "x out of bounds {p:?}");
                assert!(p.y >= -4.0 && p.y <= 104.0, "y out of bounds {p:?}");
            }
        }
        assert_ne!(
            unit_polygon(MorphShape::Triangle),
            unit_polygon(MorphShape::Hexagon)
        );
    }
}
