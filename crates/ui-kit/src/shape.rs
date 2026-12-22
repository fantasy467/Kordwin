//! Material 3 Expressive shape library with vector path painting and morphing.
//!
//! Shapes are sampled into convex outlines in logical points and aligned to the
//! physical pixel grid (`pixels_per_point`) before antialiased tessellation by
//! egui's painter. This keeps edges crisp at 100%–200% Windows DPI scaling.

use egui::epaint::{PathShape, Stroke};
use egui::{Color32, Painter, Pos2, Rect, Shape, Vec2};
use std::f32::consts::{PI, TAU};

/// Per-corner radii (top-left, top-right, bottom-right, bottom-left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

impl Corners {
    pub const fn all(r: f32) -> Self {
        Self {
            tl: r,
            tr: r,
            br: r,
            bl: r,
        }
    }

    pub fn scaled(self, s: f32) -> Self {
        Self {
            tl: self.tl * s,
            tr: self.tr * s,
            br: self.br * s,
            bl: self.bl * s,
        }
    }
}

/// Primitive families used by the cyclic morphing loading indicator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MorphShape {
    Circle,
    Squircle,
    Triangle,
    Hexagon,
}

/// Expressive outline vocabulary. Shape morphing is done by sampling both
/// outlines with the same vertex count and interpolating vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeKind {
    Capsule,
    RoundedRect(f32),
    /// Superellipse (exponent 4) — the M3 expressive squircle family.
    Squircle,
    /// Regular polygon badge (hexagon, diamond, etc.).
    Badge {
        sides: u8,
        rotation: f32,
    },
    /// Per-corner radii for asymmetric, connected card/button silhouettes.
    Asymmetric(Corners),
}

impl ShapeKind {
    pub fn radius(self) -> Option<f32> {
        match self {
            Self::RoundedRect(r) => Some(r),
            Self::Asymmetric(c) => Some((c.tl + c.tr + c.br + c.bl) / 4.0),
            _ => None,
        }
    }

    /// Parameterized morph between two outline families. `t <= 0` returns
    /// `from`, `t >= 1` returns `to`; interpolates rounded-rect radius when
    /// both sides are radius-based, otherwise switches at the midpoint while
    /// [`paint_morph_shape`] provides true vertex interpolation for rendering.
    pub fn morph(from: Self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return from;
        }
        if t >= 1.0 {
            return to;
        }
        match (from, to) {
            (Self::RoundedRect(a), Self::RoundedRect(b)) => Self::RoundedRect(a + (b - a) * t),
            (Self::Capsule, Self::RoundedRect(_)) => Self::Capsule,
            (Self::RoundedRect(_), Self::Capsule) => Self::Capsule,
            (Self::Asymmetric(a), Self::Asymmetric(b)) => Self::Asymmetric(Corners {
                tl: a.tl + (b.tl - a.tl) * t,
                tr: a.tr + (b.tr - a.tr) * t,
                br: a.br + (b.br - a.br) * t,
                bl: a.bl + (b.bl - a.bl) * t,
            }),
            _ => {
                if t < 0.5 {
                    from
                } else {
                    to
                }
            }
        }
    }
}

fn snap(v: f32, ppp: f32) -> f32 {
    let p = if ppp.is_finite() && ppp > 0.0 {
        ppp
    } else {
        1.0
    };
    (v * p).round() / p
}

fn snap_rect(rect: Rect, ppp: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(snap(rect.min.x, ppp), snap(rect.min.y, ppp)),
        Pos2::new(snap(rect.max.x, ppp), snap(rect.max.y, ppp)),
    )
}

fn arc_points(
    out: &mut Vec<Pos2>,
    center: Pos2,
    rx: f32,
    ry: f32,
    start: f32,
    end: f32,
    segments: usize,
) {
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let a = start + (end - start) * t;
        out.push(Pos2::new(center.x + rx * a.cos(), center.y + ry * a.sin()));
    }
}

fn rounded_rect_points(rect: Rect, corners: Corners) -> Vec<Pos2> {
    let w = rect.width().max(0.0);
    let h = rect.height().max(0.0);
    let max_r = w.min(h) * 0.5;
    let tl = corners.tl.clamp(0.0, max_r);
    let tr = corners.tr.clamp(0.0, max_r);
    let br = corners.br.clamp(0.0, max_r);
    let bl = corners.bl.clamp(0.0, max_r);
    let mut pts = Vec::with_capacity(48);
    // Clockwise starting along top edge after top-left corner.
    let segments = 8;
    arc_points(
        &mut pts,
        Pos2::new(rect.min.x + tl, rect.min.y + tl),
        tl,
        tl,
        PI,
        1.5 * PI,
        segments,
    );
    arc_points(
        &mut pts,
        Pos2::new(rect.max.x - tr, rect.min.y + tr),
        tr,
        tr,
        1.5 * PI,
        TAU,
        segments,
    );
    arc_points(
        &mut pts,
        Pos2::new(rect.max.x - br, rect.max.y - br),
        br,
        br,
        0.0,
        0.5 * PI,
        segments,
    );
    arc_points(
        &mut pts,
        Pos2::new(rect.min.x + bl, rect.max.y - bl),
        bl,
        bl,
        0.5 * PI,
        PI,
        segments,
    );
    pts
}

fn squircle_points(rect: Rect, segments: usize) -> Vec<Pos2> {
    // Superellipse |x/a|^4 + |y/b|^4 = 1, sampled uniformly in polar angle.
    // Exponent 4 yields soft, continuous curvature (not a plain rounded rect).
    let c = rect.center();
    let a = rect.width() * 0.5;
    let b = rect.height() * 0.5;
    let mut pts = Vec::with_capacity(segments);
    for i in 0..segments {
        let theta = TAU * (i as f32) / (segments as f32);
        let ct = theta.cos();
        let st = theta.sin();
        let x = a * ct.signum() * ct.abs().powf(0.5);
        let y = b * st.signum() * st.abs().powf(0.5);
        pts.push(Pos2::new(c.x + x, c.y + y));
    }
    pts
}

fn badge_points(rect: Rect, sides: u8, rotation: f32) -> Vec<Pos2> {
    let n = sides.clamp(3, 12) as usize;
    let c = rect.center();
    let a = rect.width() * 0.5;
    let b = rect.height() * 0.5;
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let ang = rotation - PI * 0.5 + TAU * (i as f32) / (n as f32);
        pts.push(Pos2::new(c.x + a * ang.cos(), c.y + b * ang.sin()));
    }
    pts
}

/// Sample an outline into a convex polygon in logical points, pixel-aligned to
/// `ppp`. The returned polygon has consistent clockwise winding.
pub fn sample_outline(rect: Rect, kind: ShapeKind, ppp: f32) -> Vec<Pos2> {
    let r = snap_rect(rect, ppp);
    match kind {
        ShapeKind::Capsule => {
            let radius = r.width().min(r.height()) * 0.5;
            rounded_rect_points(r, Corners::all(radius))
                .into_iter()
                .map(|p| Pos2::new(snap(p.x, ppp), snap(p.y, ppp)))
                .collect()
        }
        ShapeKind::RoundedRect(radius) => rounded_rect_points(r, Corners::all(radius.max(0.0)))
            .into_iter()
            .map(|p| Pos2::new(snap(p.x, ppp), snap(p.y, ppp)))
            .collect(),
        ShapeKind::Squircle => squircle_points(r, 72)
            .into_iter()
            .map(|p| Pos2::new(snap(p.x, ppp), snap(p.y, ppp)))
            .collect(),
        ShapeKind::Badge { sides, rotation } => badge_points(r, sides, rotation)
            .into_iter()
            .map(|p| Pos2::new(snap(p.x, ppp), snap(p.y, ppp)))
            .collect(),
        ShapeKind::Asymmetric(corners) => {
            let w = r.width().max(1.0);
            let h = r.height().max(1.0);
            let mut c = Corners {
                tl: corners.tl.max(0.0),
                tr: corners.tr.max(0.0),
                br: corners.br.max(0.0),
                bl: corners.bl.max(0.0),
            };
            // CSS-style proportional shrink so adjacent radii never overlap
            // an edge (which would create self-intersecting outlines).
            let mut scale = 1.0_f32;
            for (sum, side) in [
                (c.tl + c.tr, w),
                (c.bl + c.br, w),
                (c.tl + c.bl, h),
                (c.tr + c.br, h),
            ] {
                if sum > side && sum > 0.0 {
                    scale = scale.min(side / sum);
                }
            }
            c = c.scaled(scale);
            dedupe_closed(rounded_rect_points(r, c))
                .into_iter()
                .map(|p| Pos2::new(snap(p.x, ppp), snap(p.y, ppp)))
                .collect()
        }
    }
}

fn dedupe_closed(points: Vec<Pos2>) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(last) = out.last() {
            if (p - *last).length_sq() < 1e-6 {
                continue;
            }
        }
        out.push(p);
    }
    if out.len() > 1 {
        let first = out[0];
        while let Some(last) = out.last() {
            if out.len() > 2 && (*last - first).length_sq() < 1e-6 {
                out.pop();
            } else {
                break;
            }
        }
    }
    out
}

/// Resample a closed clockwise polygon uniformly by arc length, starting at
/// the top-center intersection so distinct shape families share a consistent
/// morph parameterization without coarse polar-angle chamfers on wide rects.
fn resample_closed(pts: &[Pos2], rect: Rect, ppp: f32, n: usize) -> Vec<Pos2> {
    if pts.len() < 3 || n < 3 {
        return pts.to_vec();
    }
    let cx = rect.center().x;
    let cy = rect.center().y;
    // Locate the upward crossing at top-center, then start walking clockwise
    // from the following vertex while keeping the crossing as the first point.
    let mut best: Option<(Pos2, usize, f32)> = None;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let (lo, hi) = if a.x <= b.x { (a.x, b.x) } else { (b.x, a.x) };
        if cx < lo - 1e-4 || cx > hi + 1e-4 || (b.x - a.x).abs() < 1e-6 {
            continue;
        }
        let u = ((cx - a.x) / (b.x - a.x)).clamp(0.0, 1.0);
        let y = a.y + (b.y - a.y) * u;
        if y > cy + 1e-3 {
            continue;
        }
        if best.is_none_or(|(_, _, by)| y < by) {
            best = Some((Pos2::new(cx, y), i, u));
        }
    }
    let start = match best {
        Some((p, i, u)) => (p, i, u),
        None => {
            let i = pts
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)))
                .map(|(i, _)| i)
                .unwrap_or(0);
            (pts[i], i, 0.0)
        }
    };
    // Build the perimeter polyline starting from `start` at vertex `i` + `u`.
    let mut ring: Vec<Pos2> = Vec::with_capacity(pts.len() + 2);
    let (sp, si, su) = start;
    if su < 1.0 - 1e-4 {
        ring.push(sp);
        ring.push(pts[(si + 1) % pts.len()]);
        for k in 2..=pts.len() {
            ring.push(pts[(si + k) % pts.len()]);
        }
    } else {
        ring.push(sp);
        for k in 1..pts.len() {
            ring.push(pts[(si + k) % pts.len()]);
        }
    }
    // Cumulative arc length along the open polyline (closed by last -> first).
    let mut cum: Vec<f32> = Vec::with_capacity(ring.len() + 1);
    cum.push(0.0);
    for w in ring.windows(2) {
        let d = (w[1] - w[0]).length();
        cum.push(cum.last().copied().unwrap_or(0.0) + d);
    }
    let perimeter = cum.last().copied().unwrap_or(0.0) + (ring[0] - *ring.last().unwrap()).length();
    if perimeter <= 1e-4 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(n);
    let mut seg = 0usize;
    for k in 0..n {
        let target = perimeter * (k as f32) / (n as f32);
        let p = if target <= cum[cum.len() - 1] {
            while seg + 1 < cum.len() && cum[seg + 1] < target {
                seg += 1;
            }
            let a = ring[seg];
            let b = ring[(seg + 1) % ring.len()];
            let span = (cum[seg + 1] - cum[seg]).max(1e-6);
            let f = ((target - cum[seg]) / span).clamp(0.0, 1.0);
            a + (b - a) * f
        } else {
            let a = ring[ring.len() - 1];
            let b = ring[0];
            let span = (perimeter - cum[cum.len() - 1]).max(1e-6);
            let f = ((target - cum[cum.len() - 1]) / span).clamp(0.0, 1.0);
            a + (b - a) * f
        };
        out.push(Pos2::new(snap(p.x, ppp), snap(p.y, ppp)));
    }
    out
}

/// Sample a convex outline uniformly by arc length (clockwise from top-center)
/// for morphing. Both shapes use identical vertex counts so vertex
/// interpolation stays convex and free of coarse angular chamfers.
pub fn sample_morph_outline(rect: Rect, kind: ShapeKind, ppp: f32, n: usize) -> Vec<Pos2> {
    let pts = dedupe_closed(sample_outline(rect, kind, ppp));
    resample_closed(&pts, rect, ppp, n)
}

/// Interpolated outline between two shapes, sampled to a common duplicate-free
/// vertex count (128) by arc length for clean convex tessellation.
pub fn morph_points(rect: Rect, from: ShapeKind, to: ShapeKind, t: f32, ppp: f32) -> Vec<Pos2> {
    let t = t.clamp(0.0, 1.0);
    const N: usize = 128;
    let a = sample_morph_outline(rect, from, ppp, N);
    let b = sample_morph_outline(rect, to, ppp, N);
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| Pos2::new(x.x + (y.x - x.x) * t, x.y + (y.y - x.y) * t))
        .collect()
}

fn paint_polygon(painter: &Painter, points: Vec<Pos2>, fill: Color32, stroke: Stroke) {
    if points.len() < 3 {
        return;
    }
    let shape = PathShape::convex_polygon(points, fill, stroke);
    painter.add(Shape::Path(shape));
}

/// Paint a filled and/or stroked M3E shape aligned to `ppp`.
pub fn paint_shape(
    painter: &Painter,
    rect: Rect,
    kind: ShapeKind,
    fill: Color32,
    stroke: Stroke,
    ppp: f32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let points = sample_outline(rect, kind, ppp);
    paint_polygon(painter, points, fill, stroke);
}

/// Paint a shape morphing from `from` to `to` by parameter `t` (0..=1).
#[allow(clippy::too_many_arguments)]
pub fn paint_morph_shape(
    painter: &Painter,
    rect: Rect,
    from: ShapeKind,
    to: ShapeKind,
    t: f32,
    fill: Color32,
    stroke: Stroke,
    ppp: f32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    // Static endpoints use the exact dense vector outline; morph resampling is
    // only needed while a spring is actually in flight.
    if t <= 1e-4 {
        paint_shape(painter, rect, from, fill, stroke, ppp);
        return;
    }
    if t >= 1.0 - 1e-4 {
        paint_shape(painter, rect, to, fill, stroke, ppp);
        return;
    }
    let points = morph_points(rect, from, to, t, ppp);
    paint_polygon(painter, points, fill, stroke);
}

/// Paint a radial/linear-free tonal edge band using a second shape outline;
/// used for visible keyboard focus rings (>=2px) without drop shadows.
pub fn paint_focus_ring(painter: &Painter, rect: Rect, kind: ShapeKind, color: Color32, ppp: f32) {
    let expanded = rect.expand(2.0);
    paint_shape(
        painter,
        expanded,
        kind,
        Color32::TRANSPARENT,
        Stroke::new(2.0_f32, color),
        ppp,
    );
}

/// Compute a centered rect of size `size` inside `bounds` (helper for layouts).
pub fn centered_rect(bounds: Rect, size: Vec2) -> Rect {
    Rect::from_center_size(bounds.center(), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(120.0, 48.0))
    }

    #[test]
    fn every_shape_samples_a_closed_convex_outline() {
        let kinds = [
            ShapeKind::Capsule,
            ShapeKind::RoundedRect(12.0),
            ShapeKind::Squircle,
            ShapeKind::Badge {
                sides: 6,
                rotation: 0.0,
            },
            ShapeKind::Badge {
                sides: 12,
                rotation: 0.2,
            },
            ShapeKind::Asymmetric(Corners {
                tl: 24.0,
                tr: 4.0,
                br: 20.0,
                bl: 6.0,
            }),
        ];
        for kind in kinds {
            let pts = sample_outline(rect(), kind, 1.25);
            assert!(pts.len() >= 6, "{kind:?} produced too few points");
            let r = rect().expand(1.0);
            for p in &pts {
                assert!(r.contains(*p), "{kind:?} point outside rect: {p:?}");
            }
        }
    }

    #[test]
    fn sampling_is_pixel_aligned_for_fractional_dpi() {
        let r = Rect::from_min_max(Pos2::new(10.3, 20.7), Pos2::new(130.8, 68.2));
        let ppp = 1.25;
        let pts = sample_outline(r, ShapeKind::RoundedRect(8.0), ppp);
        for p in pts {
            let sx = p.x * ppp;
            let sy = p.y * ppp;
            assert!(
                (sx - sx.round()).abs() < 0.02,
                "x not pixel aligned at {ppp}: {p:?}"
            );
            assert!(
                (sy - sy.round()).abs() < 0.02,
                "y not pixel aligned at {ppp}: {p:?}"
            );
        }
    }

    #[test]
    fn shape_morph_hits_endpoints_and_interpolates_midpoint() {
        let r = rect();
        let a = ShapeKind::morph(
            ShapeKind::RoundedRect(4.0),
            ShapeKind::RoundedRect(24.0),
            0.5,
        );
        assert_eq!(a, ShapeKind::RoundedRect(14.0));
        let p0 = morph_points(r, ShapeKind::Capsule, ShapeKind::Squircle, 0.0, 1.0);
        let p1 = morph_points(r, ShapeKind::Capsule, ShapeKind::Squircle, 1.0, 1.0);
        let pm = morph_points(r, ShapeKind::Capsule, ShapeKind::Squircle, 0.5, 1.0);
        assert_eq!(p0.len(), 128);
        assert_eq!(p1.len(), 128);
        assert_eq!(pm.len(), 128);
        for ((x, y), m) in p0.iter().zip(p1.iter()).zip(pm.iter()) {
            assert!((m.x - (x.x + y.x) * 0.5).abs() < 0.001);
            assert!((m.y - (x.y + y.y) * 0.5).abs() < 0.001);
        }
    }

    #[test]
    fn asymmetric_corners_round_only_requested_corners() {
        let r = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 60.0));
        let pts = sample_outline(
            r,
            ShapeKind::Asymmetric(Corners {
                tl: 20.0,
                tr: 0.0,
                br: 0.0,
                bl: 20.0,
            }),
            1.0,
        );
        assert!(pts
            .iter()
            .any(|p| (p.x - 0.0).abs() < 2.0 && (p.y - 20.0).abs() < 20.0));
        assert!(pts
            .iter()
            .any(|p| (p.x - 100.0).abs() < 0.5 && (p.y - 0.0).abs() < 0.5));
    }

    #[test]
    fn morph_between_every_family_stays_inside_rect() {
        let r = Rect::from_min_size(Pos2::new(148.0, 360.0), Vec2::new(88.0, 58.0));
        let kinds = [
            ShapeKind::Capsule,
            ShapeKind::RoundedRect(18.0),
            ShapeKind::Squircle,
            ShapeKind::Badge {
                sides: 6,
                rotation: 0.2,
            },
            ShapeKind::Asymmetric(Corners {
                tl: 30.0,
                tr: 6.0,
                br: 30.0,
                bl: 6.0,
            }),
        ];
        for from in kinds {
            for t in [0.0, 0.35, 0.5, 1.0] {
                let pts = morph_points(r, from, ShapeKind::Squircle, t, 1.0);
                for p in pts {
                    assert!(
                        p.x >= r.min.x - 0.1 && p.x <= r.max.x + 0.1,
                        "{from:?} t={t} x={} out of {:?}",
                        p.x,
                        r
                    );
                    assert!(
                        p.y >= r.min.y - 0.1 && p.y <= r.max.y + 0.1,
                        "{from:?} t={t} y={} out of {:?}",
                        p.y,
                        r
                    );
                }
            }
        }
    }

    #[test]
    fn badge_and_squircle_stay_inside_bounds() {
        let r = rect();
        for (kind, min_pts) in [
            (
                ShapeKind::Badge {
                    sides: 6,
                    rotation: 0.0,
                },
                6,
            ),
            (ShapeKind::Squircle, 72),
        ] {
            let pts = sample_outline(r, kind, 1.0);
            assert!(pts.len() >= min_pts);
            for p in pts {
                assert!(p.x >= r.min.x - 0.01 && p.x <= r.max.x + 0.01);
                assert!(p.y >= r.min.y - 0.01 && p.y <= r.max.y + 0.01);
            }
        }
        assert!(ShapeKind::Capsule.radius().is_none());
        assert_eq!(ShapeKind::RoundedRect(9.0).radius(), Some(9.0));
    }
}
