//! P9-R19: official MD3E loading indicator using the open-source m3shapes
//! shape definitions and rounded-polygon construction ported to Rust/GPUI.
//!
//! Source: `soramanew/m3shapes` (Apache-2.0, see LICENSES/m3shapes-Apache-2.0.txt):
//! - `src/shapes/materialshapes.cpp`, `src/shapes/shapes.cpp` (official 7 shape data)
//! - `src/core/roundedpolygon.cpp`, `src/core/cubic.cpp` (rounded polygon construction)
//! - `src/morph/featuremapping.cpp` + `morph.cpp` (corner feature matching and cubic interpolation)
//!
//! The seven-shape order, 650ms step, +90deg damped rotation (200/0.6) and
//! 4.666s uniform rotation follow CirrusMusic `ui/controls/LoadingIndicator.qml` (MIT).

use gpui_kit::{
    canvas, div, point, px, AnyElement, Hsla, IntoElement, ParentElement, PathBuilder, Pixels,
    Point, Styled, Window,
};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

pub const LOADING_OUTER: f32 = 48.0;
pub const LOADING_GLYPH: f32 = 38.0;
pub const LOADING_CYCLE_MS: f32 = 650.0;
pub const LOADING_STEP_RESPONSE_S: f32 = 0.2;
pub const LOADING_STEP_DAMPING: f32 = 0.6;
pub const LOADING_UNIFORM_PERIOD_MS: f32 = 4666.0;
pub const LOADING_SHAPES: usize = 7;
pub const LOADING_POINTS: usize = 192;
pub const LINEAR_BAR_HEIGHT: f32 = 2.0;
const EPS: f32 = 1e-4;

pub const LOADING_SHAPE_NAMES: [&str; LOADING_SHAPES] = [
    "SoftBurst",
    "Cookie9Sided",
    "Pentagon",
    "Pill",
    "Sunny",
    "Cookie4Sided",
    "Oval",
];

pub fn shape_name(shape: usize) -> &'static str {
    LOADING_SHAPE_NAMES[shape % LOADING_SHAPES]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingFrame {
    pub elapsed_ms: f32,
    pub cycle_index: u64,
    pub shape_a: usize,
    pub shape_b: usize,
    pub mix: f32,
    pub rotation_deg: f32,
    pub uniform_deg: f32,
}

pub fn step_spring(t_secs: f32) -> f32 {
    let zeta = LOADING_STEP_DAMPING;
    let w = TAU / LOADING_STEP_RESPONSE_S;
    let wd = w * (1.0 - zeta * zeta).sqrt();
    let t = t_secs.clamp(0.0, 0.65);
    if t >= PI / wd {
        return 1.0;
    }
    (1.0 - (-zeta * w * t).exp()
        * ((wd * t).cos() + zeta / (1.0 - zeta * zeta).sqrt() * (wd * t).sin()))
    .clamp(0.0, 1.0)
}

pub fn loading_frame(elapsed_ms: f32) -> LoadingFrame {
    let e = elapsed_ms.max(0.0);
    let cycle_index = (e / LOADING_CYCLE_MS).floor() as u64;
    let in_cycle = e.rem_euclid(LOADING_CYCLE_MS);
    let shape_a = (cycle_index as usize) % LOADING_SHAPES;
    let shape_b = (shape_a + 1) % LOADING_SHAPES;
    let raw = in_cycle / LOADING_CYCLE_MS;
    // Official m3shapes morph runs through the cycle; smooth ease between the
    // current official silhouette and the next.
    let m = ((raw - 0.15) / 0.85).clamp(0.0, 1.0);
    let mix = 0.5 - 0.5 * (PI * m).cos();
    let in_step_secs = in_cycle / 1000.0;
    let uniform_deg = 360.0 * e / LOADING_UNIFORM_PERIOD_MS;
    let step = step_spring(in_step_secs).clamp(0.0, 1.0);
    let rotation_deg = cycle_index as f32 * 90.0 + 90.0 * step + uniform_deg;
    LoadingFrame {
        elapsed_ms: e,
        cycle_index,
        shape_a,
        shape_b,
        mix,
        rotation_deg,
        uniform_deg,
    }
}

// ---------------------------------------------------------------------------
// m3shapes core port: Point / Cubic / RoundedPolygonShape
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pt {
    x: f32,
    y: f32,
}
impl Pt {
    fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    fn add(self, o: Pt) -> Pt {
        Pt::new(self.x + o.x, self.y + o.y)
    }
    fn sub(self, o: Pt) -> Pt {
        Pt::new(self.x - o.x, self.y - o.y)
    }
    fn mul(self, s: f32) -> Pt {
        Pt::new(self.x * s, self.y * s)
    }
    fn div(self, s: f32) -> Pt {
        Pt::new(self.x / s, self.y / s)
    }
    fn dot(self, o: Pt) -> f32 {
        self.x * o.x + self.y * o.y
    }
    fn dist(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    fn dir(self) -> Pt {
        let d = self.dist();
        if d <= 0.0 {
            Pt::default()
        } else {
            self.div(d)
        }
    }
    fn rot90(self) -> Pt {
        Pt::new(-self.y, self.x)
    }
    fn clockwise(self, o: Pt) -> bool {
        self.x * o.y - self.y * o.x > 0.0
    }
}

fn interpolate(a: f32, b: f32, t: f32) -> f32 {
    (1.0 - t) * a + t * b
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Cubic {
    p0: Pt,
    c0: Pt,
    c1: Pt,
    p1: Pt,
}
impl Cubic {
    fn new(p0: Pt, c0: Pt, c1: Pt, p1: Pt) -> Self {
        Self { p0, c0, c1, p1 }
    }
    fn point(&self, t: f32) -> Pt {
        let u = 1.0 - t;
        let u2 = u * u;
        let u3 = u2 * u;
        let t2 = t * t;
        let t3 = t2 * t;
        Pt::new(
            self.p0.x * u3 + self.c0.x * 3.0 * t * u2 + self.c1.x * 3.0 * t2 * u + self.p1.x * t3,
            self.p0.y * u3 + self.c0.y * 3.0 * t * u2 + self.c1.y * 3.0 * t2 * u + self.p1.y * t3,
        )
    }
    fn straight(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let p0 = Pt::new(x0, y0);
        let p1 = Pt::new(x1, y1);
        Self::new(
            p0,
            Pt::new(
                interpolate(x0, x1, 1.0 / 3.0),
                interpolate(y0, y1, 1.0 / 3.0),
            ),
            Pt::new(
                interpolate(x0, x1, 2.0 / 3.0),
                interpolate(y0, y1, 2.0 / 3.0),
            ),
            p1,
        )
    }
    fn empty(x: f32, y: f32) -> Self {
        let p = Pt::new(x, y);
        Self::new(p, p, p, p)
    }
    fn reverse(&self) -> Self {
        Self::new(self.p1, self.c1, self.c0, self.p0)
    }
    fn zero_length(&self) -> bool {
        (self.p0.x - self.p1.x).abs() < EPS && (self.p0.y - self.p1.y).abs() < EPS
    }
    fn split(&self, t: f32) -> (Cubic, Cubic) {
        let u = 1.0 - t;
        let q = self.point(t);
        let first = Cubic::new(
            self.p0,
            self.p0.mul(u).add(self.c0.mul(t)),
            self.p0
                .mul(u * u)
                .add(self.c0.mul(2.0 * u * t))
                .add(self.c1.mul(t * t)),
            q,
        );
        let second = Cubic::new(
            q,
            self.c0
                .mul(u * u)
                .add(self.c1.mul(2.0 * u * t))
                .add(self.p1.mul(t * t)),
            self.c1.mul(u).add(self.p1.mul(t)),
            self.p1,
        );
        (first, second)
    }
    fn circular_arc(cx: f32, cy: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let p0 = Pt::new(x0, y0);
        let p1 = Pt::new(x1, y1);
        let c = Pt::new(cx, cy);
        let p0d = p0.sub(c).dir();
        let p1d = p1.sub(c).dir();
        let rp0 = p0d.rot90();
        let rp1 = p1d.rot90();
        let clockwise = rp0.dot(p1.sub(c)) >= 0.0;
        let cosa = p0d.dot(p1d);
        if cosa > 0.999 {
            return Cubic::straight(x0, y0, x1, y1);
        }
        let radius = p0.sub(c).dist();
        let k = radius * 4.0 / 3.0 * ((2.0 * (1.0 - cosa)).sqrt() - (1.0 - cosa * cosa).sqrt())
            / (1.0 - cosa)
            * if clockwise { 1.0 } else { -1.0 };
        Cubic::new(p0, p0.add(rp0.mul(k)), p1.sub(rp1.mul(k)), p1)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct CornerRounding {
    radius: f32,
    smoothing: f32,
}
impl CornerRounding {
    const fn new(radius: f32, smoothing: f32) -> Self {
        Self { radius, smoothing }
    }
    const UNROUNDED: Self = Self {
        radius: 0.0,
        smoothing: 0.0,
    };
}

#[derive(Clone, Copy, Debug)]
struct RoundedCorner {
    p0: Pt,
    p1: Pt,
    p2: Pt,
    d1: Pt,
    d2: Pt,
    corner_radius: f32,
    smoothing: f32,
    cos_angle: f32,
    sin_angle: f32,
    expected_round_cut: f32,
}
impl RoundedCorner {
    fn new(p0: Pt, p1: Pt, p2: Pt, rounding: CornerRounding) -> Self {
        let v01 = p0.sub(p1);
        let v21 = p2.sub(p1);
        let d01 = v01.dist();
        let d21 = v21.dist();
        if d01 > 0.0 && d21 > 0.0 {
            let d1 = v01.div(d01);
            let d2 = v21.div(d21);
            let cos_angle = d1.dot(d2);
            let sin_angle = (1.0 - cos_angle * cos_angle).max(0.0).sqrt();
            let expected_round_cut = if sin_angle > 1e-3 {
                rounding.radius * (cos_angle + 1.0) / sin_angle
            } else {
                0.0
            };
            Self {
                p0,
                p1,
                p2,
                d1,
                d2,
                corner_radius: rounding.radius,
                smoothing: rounding.smoothing,
                cos_angle,
                sin_angle,
                expected_round_cut,
            }
        } else {
            Self {
                p0,
                p1,
                p2,
                d1: Pt::default(),
                d2: Pt::default(),
                corner_radius: 0.0,
                smoothing: 0.0,
                cos_angle: 0.0,
                sin_angle: 0.0,
                expected_round_cut: 0.0,
            }
        }
    }
    fn expected_cut(&self) -> f32 {
        (1.0 + self.smoothing) * self.expected_round_cut
    }
    fn actual_smoothing(&self, allowed_cut: f32) -> f32 {
        let exp_cut = self.expected_cut();
        if allowed_cut > exp_cut {
            self.smoothing
        } else if allowed_cut > self.expected_round_cut {
            self.smoothing * (allowed_cut - self.expected_round_cut)
                / (exp_cut - self.expected_round_cut)
        } else {
            0.0
        }
    }
    fn flanking(
        &self,
        actual_round_cut: f32,
        actual_smoothing: f32,
        corner: Pt,
        side_start: Pt,
        circle_segment_intersection: Pt,
        other_intersection: Pt,
        circle_center: Pt,
        actual_r: f32,
    ) -> Cubic {
        let side_dir = side_start.sub(corner).dir();
        let curve_start = corner.add(side_dir.mul(actual_round_cut * (1.0 + actual_smoothing)));
        let p = Pt::new(
            interpolate(
                circle_segment_intersection.x,
                (circle_segment_intersection.x + other_intersection.x) * 0.5,
                actual_smoothing,
            ),
            interpolate(
                circle_segment_intersection.y,
                (circle_segment_intersection.y + other_intersection.y) * 0.5,
                actual_smoothing,
            ),
        );
        let curve_end = circle_center.add(p.sub(circle_center).dir().mul(actual_r));
        let circle_tangent = curve_end.sub(circle_center).rot90();
        let anchor_end = line_intersection(side_start, side_dir, curve_end, circle_tangent)
            .unwrap_or(circle_segment_intersection);
        let anchor_start = curve_start.add(anchor_end.mul(2.0)).div(3.0);
        Cubic::new(curve_start, anchor_start, anchor_end, curve_end)
    }
    fn cubics(&self, allowed_cut0: f32, allowed_cut1: f32) -> Vec<Cubic> {
        let allowed_cut = allowed_cut0.min(allowed_cut1);
        if self.expected_round_cut < EPS || allowed_cut < EPS || self.corner_radius < EPS {
            return vec![Cubic::straight(self.p1.x, self.p1.y, self.p1.x, self.p1.y)];
        }
        let actual_round_cut = allowed_cut.min(self.expected_round_cut);
        let smoothing0 = self.actual_smoothing(allowed_cut0);
        let smoothing1 = self.actual_smoothing(allowed_cut1);
        let actual_r = self.corner_radius * actual_round_cut / self.expected_round_cut;
        let center_distance = (actual_r * actual_r + actual_round_cut * actual_round_cut).sqrt();
        let center = self
            .p1
            .add(self.d1.add(self.d2).div(2.0).dir().mul(center_distance));
        let c0 = self.p1.add(self.d1.mul(actual_round_cut));
        let c2 = self.p1.add(self.d2.mul(actual_round_cut));
        let f0 = self.flanking(
            actual_round_cut,
            smoothing0,
            self.p1,
            self.p0,
            c0,
            c2,
            center,
            actual_r,
        );
        let f2 = self
            .flanking(
                actual_round_cut,
                smoothing1,
                self.p1,
                self.p2,
                c2,
                c0,
                center,
                actual_r,
            )
            .reverse();
        let arc = Cubic::circular_arc(center.x, center.y, f0.p1.x, f0.p1.y, f2.p0.x, f2.p0.y);
        vec![f0, arc, f2]
    }
}

fn line_intersection(p0: Pt, d0: Pt, p1: Pt, d1: Pt) -> Option<Pt> {
    let rd1 = d1.rot90();
    let den = d0.dot(rd1);
    if den.abs() < EPS {
        return None;
    }
    let num = p1.sub(p0).dot(rd1);
    if den.abs() < EPS * num.abs() {
        return None;
    }
    Some(p0.add(d0.mul(num / den)))
}

#[derive(Clone, Debug)]
struct RoundedPolyShape {
    center: Pt,
    cubics: Vec<Cubic>,
    corners: Vec<(f32, Pt)>, // corner feature center progress is computed later
    corner_points: Vec<Pt>,
}

impl RoundedPolyShape {
    fn from_vertices(vertices: &[(f32, f32)], rounding: &[CornerRounding]) -> Self {
        let n = vertices.len();
        let pts: Vec<Pt> = vertices.iter().map(|&(x, y)| Pt::new(x, y)).collect();
        let mut corners = Vec::with_capacity(n);
        for i in 0..n {
            let prev = pts[(i + n - 1) % n];
            let cur = pts[i];
            let next = pts[(i + 1) % n];
            corners.push(RoundedCorner::new(prev, cur, next, rounding[i]));
        }
        let mut cut_adjusts = Vec::with_capacity(n);
        for ix in 0..n {
            let r0 = &corners[ix];
            let r1 = &corners[(ix + 1) % n];
            let expected_round = r0.expected_round_cut + r1.expected_round_cut;
            let expected_cut = r0.expected_cut() + r1.expected_cut();
            let side = pts[ix].sub(pts[(ix + 1) % n]).dist();
            if expected_round > side && expected_round > 0.0 {
                cut_adjusts.push((side / expected_round, 0.0));
            } else if expected_cut > side && (expected_cut - expected_round).abs() > 1e-9 {
                cut_adjusts.push((
                    1.0,
                    (side - expected_round) / (expected_cut - expected_round),
                ));
            } else {
                cut_adjusts.push((1.0, 1.0));
            }
        }
        let mut corner_cubics = Vec::with_capacity(n);
        for i in 0..n {
            let mut allowed = [0.0f32; 2];
            for delta in 0..=1 {
                let (round_ratio, cut_ratio) = cut_adjusts[(i + n - 1 + delta) % n];
                let r = &corners[i];
                allowed[delta] = r.expected_round_cut * round_ratio
                    + (r.expected_cut() - r.expected_round_cut) * cut_ratio;
            }
            corner_cubics.push(corners[i].cubics(allowed[0], allowed[1]));
        }
        let mut all = Vec::new();
        let mut corner_points = Vec::new();
        for i in 0..n {
            let cc = &corner_cubics[i];
            if !cc.is_empty() {
                corner_points.push(cc[cc.len() / 2].point(0.5));
            }
            all.extend(cc.iter().copied());
            all.push(Cubic::straight(
                corner_cubics[i].last().unwrap().p1.x,
                corner_cubics[i].last().unwrap().p1.y,
                corner_cubics[(i + 1) % n][0].p0.x,
                corner_cubics[(i + 1) % n][0].p0.y,
            ));
        }
        let mut cubics = Vec::new();
        let mut first: Option<Cubic> = None;
        let mut last: Option<Cubic> = None;
        for c in all {
            if !c.zero_length() {
                if let Some(l) = last {
                    cubics.push(l);
                }
                last = Some(c);
                if first.is_none() {
                    first = Some(c);
                }
            } else if let Some(ref mut l) = last {
                l.p1 = c.p1;
            }
        }
        if let (Some(l), Some(f)) = (last, first) {
            cubics.push(Cubic::new(l.p0, l.c0, l.c1, f.p0));
        } else {
            let c = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.x, a.1 + p.y));
            let c = Pt::new(c.0 / n as f32, c.1 / n as f32);
            cubics.push(Cubic::empty(c.x, c.y));
        }
        let center_sum = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.x, a.1 + p.y));
        let center = Pt::new(center_sum.0 / n as f32, center_sum.1 / n as f32);
        Self {
            center,
            cubics,
            corners: Vec::new(),
            corner_points,
        }
    }
    fn transformed(&self, f: impl Fn(f32, f32) -> (f32, f32)) -> Self {
        let (cx, cy) = f(self.center.x, self.center.y);
        let tr = |p: Pt| {
            let (x, y) = f(p.x, p.y);
            Pt::new(x, y)
        };
        let cubics = self
            .cubics
            .iter()
            .map(|c| Cubic::new(tr(c.p0), tr(c.c0), tr(c.c1), tr(c.p1)))
            .collect();
        let corner_points = self.corner_points.iter().map(|&p| tr(p)).collect();
        Self {
            center: Pt::new(cx, cy),
            cubics,
            corners: self.corners.clone(),
            corner_points,
        }
    }
    fn bounds(&self) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for c in &self.cubics {
            for &p in &[c.p0, c.c0, c.c1, c.p1] {
                b.0 = b.0.min(p.x);
                b.1 = b.1.min(p.y);
                b.2 = b.2.max(p.x);
                b.3 = b.3.max(p.y);
            }
        }
        b
    }
    fn normalized(&self) -> Self {
        let (minx, miny, maxx, maxy) = self.bounds();
        let w = maxx - minx;
        let h = maxy - miny;
        let side = w.max(h);
        let ox = (side - w) * 0.5 - minx;
        let oy = (side - h) * 0.5 - miny;
        self.transformed(|x, y| ((x + ox) / side, (y + oy) / side))
    }
}

fn vertices_from_num_verts(n: usize, radius: f32, cx: f32, cy: f32) -> Vec<(f32, f32)> {
    (0..n)
        .map(|i| {
            let a = TAU / n as f32 * i as f32;
            (radius * a.cos() + cx, radius * a.sin() + cy)
        })
        .collect()
}
fn rotated(shape: &RoundedPolyShape, deg: f32) -> RoundedPolyShape {
    let r = deg.to_radians();
    let (s, c) = (r.sin(), r.cos());
    shape.transformed(|x, y| (x * c - y * s, x * s + y * c))
}
fn rect_shape(w: f32, h: f32, r: CornerRounding) -> RoundedPolyShape {
    let hw = w * 0.5;
    let hh = h * 0.5;
    RoundedPolyShape::from_vertices(&[(hw, hh), (-hw, hh), (-hw, -hh), (hw, -hh)], &[r; 4])
}
fn circle_shape(n: usize) -> RoundedPolyShape {
    let theta = PI / n as f32;
    let poly_r = 1.0 / theta.cos();
    let verts = vertices_from_num_verts(n, poly_r, 0.0, 0.0);
    RoundedPolyShape::from_vertices(&verts, &vec![CornerRounding::new(1.0, 0.0); n])
}
fn star_shape(n: usize, radius: f32, inner: f32, r: CornerRounding) -> RoundedPolyShape {
    let total = n * 2;
    let verts: Vec<(f32, f32)> = (0..total)
        .map(|i| {
            let angle = PI / n as f32 * i as f32;
            let rad = if i % 2 == 0 { radius } else { inner };
            (rad * angle.cos(), rad * angle.sin())
        })
        .collect();
    RoundedPolyShape::from_vertices(&verts, &vec![r; total])
}
fn custom_polygon(
    pnr: &[(f32, f32, f32, f32)],
    reps: usize,
    cx: f32,
    cy: f32,
    mirroring: bool,
) -> RoundedPolyShape {
    let mut out: Vec<(f32, f32, CornerRounding)> = Vec::new();
    if mirroring {
        let angles: Vec<f32> = pnr
            .iter()
            .map(|&(x, y, _, _)| (y - cy).atan2(x - cx).to_degrees())
            .collect();
        let dists: Vec<f32> = pnr
            .iter()
            .map(|&(x, y, _, _)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt())
            .collect();
        let actual_reps = reps * 2;
        let section = 360.0 / actual_reps as f32;
        for rep in 0..actual_reps {
            for index in 0..pnr.len() {
                let i = if rep % 2 == 0 {
                    index
                } else {
                    pnr.len() - 1 - index
                };
                if i > 0 || rep % 2 == 0 {
                    let a = if rep % 2 == 0 {
                        section * rep as f32 + angles[i]
                    } else {
                        section * rep as f32 + section - angles[i] + 2.0 * angles[0]
                    };
                    let rad = a.to_radians();
                    out.push((
                        rad.cos() * dists[i] + cx,
                        rad.sin() * dists[i] + cy,
                        CornerRounding::new(pnr[i].2, pnr[i].3),
                    ));
                }
            }
        }
    } else {
        for rep in 0..reps {
            let angle = (360.0 / reps as f32 * rep as f32).to_radians();
            for &(x, y, rad, smooth) in pnr {
                let dx = x - cx;
                let dy = y - cy;
                out.push((
                    dx * angle.cos() - dy * angle.sin() + cx,
                    dx * angle.sin() + dy * angle.cos() + cy,
                    CornerRounding::new(rad, smooth),
                ));
            }
        }
    }
    let verts: Vec<(f32, f32)> = out.iter().map(|&(x, y, _)| (x, y)).collect();
    let roundings: Vec<CornerRounding> = out.iter().map(|&(_, _, r)| r).collect();
    RoundedPolyShape::from_vertices(&verts, &roundings)
}

fn official_shape(index: usize) -> RoundedPolyShape {
    let cr15 = CornerRounding::new(0.15, 0.0);
    let cr50 = CornerRounding::new(0.5, 0.0);
    match index % LOADING_SHAPES {
        0 => custom_polygon(
            &[(0.193, 0.277, 0.053, 0.0), (0.176, 0.055, 0.053, 0.0)],
            10,
            0.5,
            0.5,
            false,
        )
        .normalized(),
        1 => rotated(&star_shape(9, 1.0, 0.8, cr50), -90.0).normalized(),
        2 => custom_polygon(
            &[
                (0.500, -0.009, 0.172, 0.0),
                (1.030, 0.365, 0.164, 0.0),
                (0.828, 0.970, 0.169, 0.0),
            ],
            1,
            0.5,
            0.5,
            true,
        )
        .normalized(),
        3 => custom_polygon(
            &[
                (0.961, 0.039, 0.426, 0.0),
                (1.001, 0.428, 0.0, 0.0),
                (1.000, 0.609, 1.0, 0.0),
            ],
            2,
            0.5,
            0.5,
            true,
        )
        .normalized(),
        4 => star_shape(8, 1.0, 0.8, cr15).normalized(),
        5 => custom_polygon(
            &[(1.237, 1.236, 0.258, 0.0), (0.500, 0.918, 0.233, 0.0)],
            4,
            0.5,
            0.5,
            false,
        )
        .normalized(),
        _ => rotated(&circle_shape(8).transformed(|x, y| (x, y * 0.64)), -45.0).normalized(),
    }
}

fn sample_dense(shape: &RoundedPolyShape, n: usize) -> Vec<(f32, f32)> {
    let mut lengths = Vec::with_capacity(shape.cubics.len());
    let mut total = 0.0f32;
    for c in &shape.cubics {
        let mut len = 0.0f32;
        let mut prev = c.point(0.0);
        for i in 1..=12 {
            let p = c.point(i as f32 / 12.0);
            len += p.sub(prev).dist();
            prev = p;
        }
        lengths.push(len);
        total += len;
    }
    if total <= 1e-9 {
        return vec![(0.0, 0.0); n];
    }
    (0..n)
        .map(|k| {
            let target = k as f32 / n as f32 * total;
            let mut acc = 0.0f32;
            for (ci, c) in shape.cubics.iter().enumerate() {
                if acc + lengths[ci] >= target || ci == shape.cubics.len() - 1 {
                    let local = ((target - acc) / lengths[ci].max(1e-9)).clamp(0.0, 1.0);
                    // refine by linear sub-sampling to uniform arc length
                    let steps = 16;
                    let mut prev = c.point(0.0);
                    let cum = 0.0f32;
                    let mut seg_total = 0.0f32;
                    let mut pts = Vec::new();
                    for s in 0..=steps {
                        let p = c.point(s as f32 / steps as f32);
                        if let Some(&pp) = pts.last() {
                            seg_total += p.sub(pp).dist();
                        }
                        pts.push(p);
                        let _ = prev;
                        prev = p;
                    }
                    let want = local * seg_total;
                    let mut a = pts[0];
                    let mut bp = pts[0];
                    let mut acc2 = 0.0f32;
                    for s in 1..=steps {
                        let seg = pts[s].sub(pts[s - 1]).dist();
                        if acc2 + seg >= want {
                            let f = ((want - acc2) / seg.max(1e-9)).clamp(0.0, 1.0);
                            bp = Pt::new(
                                interpolate(pts[s - 1].x, pts[s].x, f),
                                interpolate(pts[s - 1].y, pts[s].y, f),
                            );
                            break;
                        }
                        acc2 += seg;
                        a = pts[s];
                    }
                    let _ = a;
                    let p = if acc2 + 1e-9 >= want { bp } else { pts[steps] };
                    return (p.x, p.y);
                }
                acc += lengths[ci];
            }
            let c = shape.cubics.last().unwrap();
            let p = c.p1;
            (p.x, p.y)
        })
        .collect()
}

struct OfficialShapes {
    sampled: Vec<Vec<(f32, f32)>>,
    /// Arc-length progress (0..1) of each shape's corner features.
    corner_progress: Vec<Vec<f32>>,
    /// Cumulative cyclic sample shift aligning each consecutive shape pair
    /// (0->1->...->6->0) so a cycle boundary is exactly continuous.
    align_shift: Vec<usize>,
}

fn rotation_offset_between(fa: &[f32], fb: &[f32]) -> usize {
    if fa.is_empty() || fb.is_empty() {
        return 0;
    }
    let mut sx = 0.0f32;
    let mut sy = 0.0f32;
    for &pa in fa {
        let best = fb
            .iter()
            .copied()
            .min_by(|x, y| {
                let dx = ((*x - pa + 1.0) % 1.0).min((pa - *x + 1.0) % 1.0);
                let dy = ((*y - pa + 1.0) % 1.0).min((pa - *y + 1.0) % 1.0);
                dx.partial_cmp(&dy).unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(0.0);
        let delta = (best - pa).rem_euclid(1.0);
        sx += (delta * TAU).cos();
        sy += (delta * TAU).sin();
    }
    let ang = sy.atan2(sx).rem_euclid(TAU) / TAU;
    ((ang * LOADING_POINTS as f32).round() as usize) % LOADING_POINTS
}
static OFFICIAL: OnceLock<OfficialShapes> = OnceLock::new();
fn official_shapes() -> &'static OfficialShapes {
    OFFICIAL.get_or_init(|| {
        let mut raw_sampled = Vec::new();
        let mut corner_progress = Vec::new();
        for idx in 0..LOADING_SHAPES {
            let sh = official_shape(idx);
            let mut total = 0.0f32;
            let mut lens = Vec::new();
            for c in &sh.cubics {
                let mut len = 0.0;
                let mut prev = c.point(0.0);
                for s in 1..=12 {
                    let p = c.point(s as f32 / 12.0);
                    len += p.sub(prev).dist();
                    prev = p;
                }
                lens.push(len);
                total += len;
            }
            let mut cum = 0.0f32;
            let mut prog = Vec::new();
            for (ci, c) in sh.cubics.iter().enumerate() {
                cum += lens[ci];
                let mid = (cum - lens[ci] * 0.5) / total.max(1e-9);
                for cp in &sh.corner_points {
                    let d = cp.sub(c.point(0.5)).dist();
                    if d < 0.08 {
                        prog.push(mid);
                    }
                }
            }
            prog.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            prog.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            raw_sampled.push(sample_dense(&sh, LOADING_POINTS));
            corner_progress.push(prog);
        }
        let mut align_shift = vec![0usize; LOADING_SHAPES];
        for s in 1..LOADING_SHAPES {
            let off = rotation_offset_between(&corner_progress[s - 1], &corner_progress[s]);
            align_shift[s] = (align_shift[s - 1] + off) % LOADING_POINTS;
        }
        let sampled: Vec<Vec<(f32, f32)>> = raw_sampled
            .iter()
            .enumerate()
            .map(|(s, pts)| {
                let sh = align_shift[s];
                let rotated: Vec<(f32, f32)> = (0..LOADING_POINTS)
                    .map(|i| pts[(i + sh) % LOADING_POINTS])
                    .collect();
                // Re-fit the phase-aligned silhouette into the unit square
                // (uniform scale + centered translation) so every frame stays
                // inside the component's declared bounds.
                let (minx, maxx) = rotated
                    .iter()
                    .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
                let (miny, maxy) = rotated
                    .iter()
                    .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
                let w = (maxx - minx).max(1e-4);
                let h = (maxy - miny).max(1e-4);
                let side = w.max(h);
                let ox = (side - w) * 0.5;
                let oy = (side - h) * 0.5;
                rotated
                    .into_iter()
                    .map(|(x, y)| ((x - minx + ox) / side, (y - miny + oy) / side))
                    .collect()
            })
            .collect();
        OfficialShapes {
            sampled,
            corner_progress,
            align_shift,
        }
    })
}

/// Arc-length sampling of the official material shape silhouette, normalized
/// to the unit square with 192 evenly spaced contour points.
pub fn shape_points(shape: usize) -> Vec<(f32, f32)> {
    official_shapes().sampled[shape % LOADING_SHAPES].clone()
}

/// Cyclic sample offset between aligned contours a and b: raw corner-feature
/// alignment adjusted by the cumulative per-shape sample phases.
fn shape_rotation_offset(a: usize, b: usize) -> usize {
    let os = official_shapes();
    let ai = a % LOADING_SHAPES;
    let bi = b % LOADING_SHAPES;
    if ai == bi || (ai + 1) % LOADING_SHAPES == bi {
        // Consecutive pairs are already phase-aligned by align_shift; the
        // wrap pair 6->0 closes the loop with zero offset so the cycle
        // boundary (previous mix=1 == next mix=0) is exact.
        return 0;
    }
    let raw = rotation_offset_between(&os.corner_progress[ai], &os.corner_progress[bi]);
    (raw + os.align_shift[ai] + LOADING_POINTS - os.align_shift[bi]) % LOADING_POINTS
}

// ---------------------------------------------------------------------------
// R20 1:1 m3shapes morph pipeline (commit 8a6fe8961749887d677700b6508e0c9249968b7e)
// LengthMeasurer -> MeasuredPolygon -> DoubleMapper -> featureMapper ->
// cutAndShift -> cutAtProgress -> 8-coordinate cubic interpolation -> close.
// ---------------------------------------------------------------------------
const M3_ANGLE_EPSILON: f32 = 1e-3;
const M3_DISTANCE_EPSILON: f32 = 1e-3;
const M3_SEGMENTS: usize = 16;

fn positive_modulo(x: f32, m: f32) -> f32 {
    ((x % m) + m) % m
}

#[derive(Clone, Copy, Debug)]
struct ProgressableFeature {
    progress: f32,
    point: Pt,
    convex: bool,
}

#[derive(Clone, Copy)]
struct LengthMeasurer;

impl LengthMeasurer {
    fn measure_cubic(&self, c: &Cubic) -> f32 {
        self.closest_progress_to(c, f32::INFINITY).1
    }
    fn find_cubic_cut_point(&self, c: &Cubic, m: f32) -> f32 {
        self.closest_progress_to(c, m).0
    }
    /// `polygonmeasure.cpp::LengthMeasurer::closestProgressTo`: walk
    /// `Segments` equal-parameter samples, accumulate Euclidean segment
    /// lengths until `threshold` is reached and return (progress, length).
    fn closest_progress_to(&self, cubic: &Cubic, threshold: f32) -> (f32, f32) {
        let mut total = 0.0f32;
        let mut remainder = threshold;
        let mut prev = cubic.p0;
        for i in 1..=M3_SEGMENTS {
            let progress = i as f32 / M3_SEGMENTS as f32;
            let point = cubic.point(progress);
            let segment = point.sub(prev).dist();
            if segment >= remainder {
                let t = progress - (1.0 - remainder / segment.max(1e-12)) / M3_SEGMENTS as f32;
                return (t.clamp(0.0, 1.0), threshold);
            }
            remainder -= segment;
            total += segment;
            prev = point;
        }
        (1.0, total)
    }
}

#[derive(Clone, Copy, Debug)]
struct MeasuredCubic {
    cubic: Cubic,
    start_outline_progress: f32,
    end_outline_progress: f32,
    measured_size: f32,
}

impl MeasuredCubic {
    fn new(cubic: Cubic, start: f32, end: f32, measured_size: f32) -> Self {
        Self {
            cubic,
            start_outline_progress: start,
            end_outline_progress: end.max(start),
            measured_size,
        }
    }
    fn update_progress_range(&mut self, start: f32, end: f32) {
        self.start_outline_progress = start;
        self.end_outline_progress = end.max(start);
    }
    /// `polygonmeasure.cpp::MeasuredCubic::cutAtProgress`.
    fn cut_at_progress(
        &self,
        cut_outline_progress: f32,
        measurer: &LengthMeasurer,
    ) -> (MeasuredCubic, MeasuredCubic) {
        let bounded =
            cut_outline_progress.clamp(self.start_outline_progress, self.end_outline_progress);
        let outline_progress_size =
            (self.end_outline_progress - self.start_outline_progress).max(1e-9);
        let progress_from_start = bounded - self.start_outline_progress;
        let relative_progress = progress_from_start / outline_progress_size;
        let t = measurer.find_cubic_cut_point(&self.cubic, relative_progress * self.measured_size);
        let (c1, c2) = self.cubic.split(t.clamp(0.0, 1.0));
        (
            MeasuredCubic::new(
                c1,
                self.start_outline_progress,
                bounded,
                measurer.measure_cubic(&c1),
            ),
            MeasuredCubic::new(
                c2,
                bounded,
                self.end_outline_progress,
                measurer.measure_cubic(&c2),
            ),
        )
    }
}

#[derive(Clone, Debug)]
struct MeasuredPolygon {
    features: Vec<ProgressableFeature>,
    cubics: Vec<MeasuredCubic>,
}

impl MeasuredPolygon {
    /// `MeasuredPolygon::measurePolygon` + constructor: filter empty cubics,
    /// normalize cumulative outline progress 0..1, bind each corner feature to
    /// the midpoint progress of its representative cubic.
    fn measure_polygon(shape: &RoundedPolyShape) -> Self {
        let mut measures = vec![0.0f32];
        for c in &shape.cubics {
            measures.push(measures[measures.len() - 1] + LengthMeasurer.measure_cubic(c));
        }
        let total = measures.last().copied().unwrap_or(0.0).max(1e-9);
        let outline_progress: Vec<f32> = measures.iter().map(|m| m / total).collect();
        let mut cubics = Vec::new();
        let mut start_progress = 0.0f32;
        for (i, c) in shape.cubics.iter().enumerate() {
            if outline_progress[i + 1] - outline_progress[i] > M3_DISTANCE_EPSILON {
                cubics.push(MeasuredCubic::new(
                    *c,
                    start_progress,
                    outline_progress[i + 1],
                    LengthMeasurer.measure_cubic(c),
                ));
                start_progress = outline_progress[i + 1];
            }
        }
        if let Some(last) = cubics.last_mut() {
            let s = last.start_outline_progress;
            last.update_progress_range(s, 1.0);
        } else {
            cubics.push(MeasuredCubic::new(Cubic::empty(0.0, 0.0), 0.0, 1.0, 1.0));
        }
        // Polygon winding sign from the ordered corner points.
        let area2: f32 = (0..shape.corner_points.len())
            .map(|i| {
                let a = shape.corner_points[i];
                let b = shape.corner_points[(i + 1) % shape.corner_points.len()];
                a.x * b.y - b.x * a.y
            })
            .sum();
        let mut features = Vec::new();
        let n = shape.corner_points.len();
        for ci in 0..n {
            let cp = shape.corner_points[ci];
            let mut best_idx = 0usize;
            let mut best_d = f32::MAX;
            for (idx, c) in shape.cubics.iter().enumerate() {
                let d = cp.sub(c.point(0.5)).dist();
                if d < best_d {
                    best_d = d;
                    best_idx = idx;
                }
            }
            let progress = positive_modulo(
                (outline_progress[best_idx] + outline_progress[best_idx + 1]) * 0.5,
                1.0,
            );
            let prev = shape.corner_points[(ci + n - 1) % n];
            let next = shape.corner_points[(ci + 1) % n];
            let cross = (cp.x - prev.x) * (next.y - cp.y) - (cp.y - prev.y) * (next.x - cp.x);
            let convex = if area2 >= 0.0 {
                cross >= 0.0
            } else {
                cross <= 0.0
            };
            features.push(ProgressableFeature {
                progress,
                point: cp,
                convex,
            });
        }
        Self { features, cubics }
    }

    /// `MeasuredPolygon::cutAndShift`: cut the cubic containing `cutting_point`,
    /// rotate cubic order so the cut piece starts the outline, recompute the
    /// cyclic outline progress, and shift every feature progress by -cut.
    fn cut_and_shift(&self, cutting_point: f32) -> Self {
        let cut = cutting_point.clamp(0.0, 1.0);
        if cut < M3_DISTANCE_EPSILON || self.cubics.is_empty() {
            return self.clone();
        }
        let mut target_index = 0usize;
        for (i, c) in self.cubics.iter().enumerate() {
            if cut >= c.start_outline_progress && cut <= c.end_outline_progress {
                target_index = i;
                break;
            }
        }
        let target = self.cubics[target_index];
        let (b1, b2) = target.cut_at_progress(cut, &LengthMeasurer);
        let m = self.cubics.len();
        let mut ret_cubics = vec![b2.cubic];
        for i in 1..m {
            ret_cubics.push(self.cubics[(i + target_index) % m].cubic);
        }
        ret_cubics.push(b1.cubic);
        let mut ret_progress = Vec::with_capacity(m + 2);
        ret_progress.push(0.0f32);
        for index in 1..m + 1 {
            let cubic_index = (target_index + index - 1) % m;
            ret_progress.push(positive_modulo(
                self.cubics[cubic_index].end_outline_progress - cut,
                1.0,
            ));
        }
        ret_progress.push(1.0f32);
        // Rebuild through MeasuredPolygon::new semantics (non-empty filtering).
        let mut ret = MeasuredPolygon {
            features: self
                .features
                .iter()
                .map(|f| ProgressableFeature {
                    progress: positive_modulo(f.progress - cut, 1.0),
                    ..*f
                })
                .collect(),
            cubics: Vec::new(),
        };
        let mut start = 0.0f32;
        for (i, c) in ret_cubics.iter().enumerate() {
            if ret_progress[i + 1] - ret_progress[i] > M3_DISTANCE_EPSILON {
                ret.cubics.push(MeasuredCubic::new(
                    *c,
                    start,
                    ret_progress[i + 1],
                    LengthMeasurer.measure_cubic(c),
                ));
                start = ret_progress[i + 1];
            }
        }
        if let Some(last) = ret.cubics.last_mut() {
            let s = last.start_outline_progress;
            last.update_progress_range(s, 1.0);
        }
        ret
    }
}

fn progress_in_range(progress: f32, from: f32, to: f32) -> bool {
    if to >= from {
        progress >= from && progress <= to
    } else {
        progress >= from || progress <= to
    }
}

fn progress_distance(p1: f32, p2: f32) -> f32 {
    let diff = (p1 - p2).abs();
    diff.min(1.0 - diff)
}

#[derive(Clone, Debug)]
struct DoubleMapper {
    source_values: Vec<f32>,
    target_values: Vec<f32>,
}

fn linear_map(x_values: &[f32], y_values: &[f32], x: f32) -> f32 {
    if x_values.is_empty() {
        return x;
    }
    let n = x_values.len();
    let mut segment_start = 0usize;
    for i in 0..n {
        let next = (i + 1) % n;
        if progress_in_range(x, x_values[i], x_values[next]) {
            segment_start = i;
            break;
        }
    }
    let segment_end = (segment_start + 1) % n;
    let segment_size_x = positive_modulo(x_values[segment_end] - x_values[segment_start], 1.0);
    let segment_size_y = positive_modulo(y_values[segment_end] - y_values[segment_start], 1.0);
    let position = if segment_size_x < 0.001 {
        0.5
    } else {
        positive_modulo(x - x_values[segment_start], 1.0) / segment_size_x
    };
    positive_modulo(y_values[segment_start] + segment_size_y * position, 1.0)
}

impl DoubleMapper {
    fn new(mappings: &[(f32, f32)]) -> Self {
        let mut source: Vec<f32> = mappings.iter().map(|m| positive_modulo(m.0, 1.0)).collect();
        let mut target: Vec<f32> = mappings.iter().map(|m| positive_modulo(m.1, 1.0)).collect();
        source.dedup_by(|a, b| progress_distance(*a, *b) < M3_DISTANCE_EPSILON);
        target.dedup_by(|a, b| progress_distance(*a, *b) < M3_DISTANCE_EPSILON);
        if source.len() < 2 || target.len() < 2 || source.len() != target.len() {
            return Self::identity();
        }
        Self {
            source_values: source,
            target_values: target,
        }
    }
    fn identity() -> Self {
        Self {
            source_values: vec![0.0, 0.5],
            target_values: vec![0.0, 0.5],
        }
    }
    fn map(&self, x: f32) -> f32 {
        linear_map(&self.source_values, &self.target_values, x)
    }
    fn map_back(&self, x: f32) -> f32 {
        linear_map(&self.target_values, &self.source_values, x)
    }
}

fn feature_dist_squared(f1: &ProgressableFeature, f2: &ProgressableFeature) -> f32 {
    if f1.convex != f2.convex {
        return f32::MAX;
    }
    f1.point.sub(f2.point).dist().powi(2)
}

struct MappingHelper {
    mapping: Vec<(f32, f32)>,
    used1: Vec<usize>,
    used2: Vec<usize>,
}

impl MappingHelper {
    fn add_mapping(
        &mut self,
        f1: &ProgressableFeature,
        f2: &ProgressableFeature,
        i1: usize,
        i2: usize,
    ) {
        if self.used1.contains(&i1) || self.used2.contains(&i2) {
            return;
        }
        let mut insertion = self.mapping.len();
        for (ix, pair) in self.mapping.iter().enumerate() {
            if f1.progress < pair.0 {
                insertion = ix;
                break;
            }
        }
        let n = self.mapping.len();
        if n >= 1 {
            let before_idx = (insertion + n - 1) % n;
            let after_idx = insertion % n;
            let (before1, before2) = self.mapping[before_idx];
            let (after1, after2) = self.mapping[after_idx];
            if progress_distance(f1.progress, before1) < M3_DISTANCE_EPSILON
                || progress_distance(f1.progress, after1) < M3_DISTANCE_EPSILON
                || progress_distance(f2.progress, before2) < M3_DISTANCE_EPSILON
                || progress_distance(f2.progress, after2) < M3_DISTANCE_EPSILON
            {
                return;
            }
            if n > 1 && !progress_in_range(f2.progress, before2, after2) {
                return;
            }
        }
        self.mapping.insert(insertion, (f1.progress, f2.progress));
        self.used1.push(i1);
        self.used2.push(i2);
    }
}

/// `featuremapping.cpp::featureMapper` + greedy `doMapping`.
fn feature_mapper(
    features1: &[ProgressableFeature],
    features2: &[ProgressableFeature],
) -> DoubleMapper {
    let mut list: Vec<(f32, usize, usize)> = Vec::new();
    for (i1, f1) in features1.iter().enumerate() {
        for (i2, f2) in features2.iter().enumerate() {
            let d = feature_dist_squared(f1, f2);
            if d < f32::MAX {
                list.push((d, i1, i2));
            }
        }
    }
    list.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if list.is_empty() {
        return DoubleMapper::identity();
    }
    if list.len() == 1 {
        let (_, i1, i2) = list[0];
        let p1 = features1[i1].progress;
        let p2 = features2[i2].progress;
        return DoubleMapper::new(&[
            (p1, p2),
            (
                positive_modulo(p1 + 0.5, 1.0),
                positive_modulo(p2 + 0.5, 1.0),
            ),
        ]);
    }
    let mut helper = MappingHelper {
        mapping: Vec::new(),
        used1: Vec::new(),
        used2: Vec::new(),
    };
    for (_, i1, i2) in list {
        helper.add_mapping(&features1[i1], &features2[i2], i1, i2);
    }
    if helper.mapping.len() < 2 {
        return DoubleMapper::identity();
    }
    DoubleMapper::new(&helper.mapping)
}

/// `Morph::match`: map features, cut/shift polygon2 at map(0), then match and
/// split cubics at every combined progress boundary.
fn m3_morph_match(p1: &RoundedPolyShape, p2: &RoundedPolyShape) -> Vec<(Cubic, Cubic)> {
    let measurer = LengthMeasurer;
    let measured1 = MeasuredPolygon::measure_polygon(p1);
    let measured2 = MeasuredPolygon::measure_polygon(p2);
    let double_mapper = feature_mapper(&measured1.features, &measured2.features);
    let cut_point = double_mapper.map(0.0);
    let bs1 = measured1;
    let bs2 = measured2.cut_and_shift(cut_point);
    let mut result = Vec::new();
    let mut i1 = 0usize;
    let mut i2 = 0usize;
    let mut b1_opt = if i1 < bs1.cubics.len() {
        let c = bs1.cubics[i1];
        i1 += 1;
        Some(c)
    } else {
        None
    };
    let mut b2_opt = if i2 < bs2.cubics.len() {
        let c = bs2.cubics[i2];
        i2 += 1;
        Some(c)
    } else {
        None
    };
    let mut guard = 0usize;
    while let (Some(b1), Some(b2)) = (b1_opt, b2_opt) {
        guard += 1;
        if guard > 512 {
            break;
        }
        let b1a = if i1 == bs1.cubics.len() {
            1.0
        } else {
            b1.end_outline_progress
        };
        let b2a = if i2 == bs2.cubics.len() {
            1.0
        } else {
            double_mapper.map_back(positive_modulo(b2.end_outline_progress + cut_point, 1.0))
        };
        let minb = b1a.min(b2a);
        let mut seg1 = b1;
        let mut seg2 = b2;
        if b1a > minb + M3_ANGLE_EPSILON {
            let (cut1, cut2) = b1.cut_at_progress(minb, &measurer);
            seg1 = cut1;
            b1_opt = Some(cut2);
        } else if i1 < bs1.cubics.len() {
            b1_opt = Some(bs1.cubics[i1]);
            i1 += 1;
        } else {
            b1_opt = None;
        }
        if b2a > minb + M3_ANGLE_EPSILON {
            let local = positive_modulo(double_mapper.map(minb) - cut_point, 1.0);
            let (cut1, cut2) = b2.cut_at_progress(local, &measurer);
            seg2 = cut1;
            b2_opt = Some(cut2);
        } else if i2 < bs2.cubics.len() {
            b2_opt = Some(bs2.cubics[i2]);
            i2 += 1;
        } else {
            b2_opt = None;
        }
        result.push((seg1.cubic, seg2.cubic));
    }
    result
}

type M3CubicMatch = Vec<(Cubic, Cubic)>;
type M3MatchCache = std::sync::Mutex<Vec<Option<M3CubicMatch>>>;
static M3_MATCH_CACHE: OnceLock<M3MatchCache> = OnceLock::new();

fn m3_matched(a: usize, b: usize) -> Vec<(Cubic, Cubic)> {
    let ai = a % LOADING_SHAPES;
    let bi = b % LOADING_SHAPES;
    let cache = M3_MATCH_CACHE.get_or_init(|| std::sync::Mutex::new(vec![None; 49]));
    {
        let g = match cache.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if let Some(v) = &g[ai * LOADING_SHAPES + bi] {
            return v.clone();
        }
    }
    let p1 = official_shape(ai);
    let p2 = official_shape(bi);
    let matched = m3_morph_match(&p1, &p2);
    if let Ok(mut g) = cache.lock() {
        g[ai * LOADING_SHAPES + bi] = Some(matched.clone());
    }
    matched
}

/// `Morph::asCubics(progress)`: interpolate all 8 coordinates of every matched
/// cubic pair, then force last.anchor1 == first.anchor0 to close the outline.
fn m3_morph_cubics(a: usize, b: usize, mix: f32) -> Vec<Cubic> {
    let pairs = m3_matched(a, b);
    let m = mix.clamp(0.0, 1.0);
    let mut result: Vec<Cubic> = pairs
        .iter()
        .map(|(s, e)| {
            let points = [
                interpolate(s.p0.x, e.p0.x, m),
                interpolate(s.p0.y, e.p0.y, m),
                interpolate(s.c0.x, e.c0.x, m),
                interpolate(s.c0.y, e.c0.y, m),
                interpolate(s.c1.x, e.c1.x, m),
                interpolate(s.c1.y, e.c1.y, m),
                interpolate(s.p1.x, e.p1.x, m),
                interpolate(s.p1.y, e.p1.y, m),
            ];
            Cubic::new(
                Pt::new(points[0], points[1]),
                Pt::new(points[2], points[3]),
                Pt::new(points[4], points[5]),
                Pt::new(points[6], points[7]),
            )
        })
        .collect();
    if let (Some(first), Some(last)) = (result.first().copied(), result.last().copied()) {
        let last_index = result.len() - 1;
        result[last_index] = Cubic::new(last.p0, last.c0, last.c1, first.p0);
    }
    result
}

fn morph_shape_points(a: usize, b: usize, mix: f32) -> Vec<(f32, f32)> {
    let cubics = m3_morph_cubics(a, b, mix);
    let per_cubic = 8usize;
    let mut pts = Vec::with_capacity(cubics.len() * per_cubic + 1);
    for c in &cubics {
        for k in 0..per_cubic {
            let p = c.point(k as f32 / per_cubic as f32);
            pts.push((p.x, p.y));
        }
    }
    if let Some(first) = pts.first().copied() {
        pts.push(first);
    }
    pts
}

fn paint_points(
    window: &mut Window,
    center: Point<Pixels>,
    unit: f32,
    pts: &[(f32, f32)],
    angle_deg: f32,
    color: Hsla,
) {
    let rad = angle_deg.to_radians();
    let (s, c) = (rad.sin(), rad.cos());
    let out: Vec<Point<Pixels>> = pts
        .iter()
        .map(|&(x, y)| {
            let rx = x - 0.5;
            let ry = y - 0.5;
            let tx = rx * c - ry * s;
            let ty = rx * s + ry * c;
            point(
                px(center.x.as_f32() + tx * unit * 2.0),
                px(center.y.as_f32() + ty * unit * 2.0),
            )
        })
        .collect();
    let mut builder = PathBuilder::fill();
    builder.add_polygon(&out, true);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

pub struct MdLoadingIndicator {
    pub elapsed_ms: f32,
    pub color: Hsla,
    pub reduced_motion: bool,
    pub size: f32,
}

impl MdLoadingIndicator {
    pub fn new(elapsed_ms: f32, color: Hsla) -> Self {
        Self {
            elapsed_ms,
            color,
            reduced_motion: false,
            size: LOADING_OUTER,
        }
    }
    pub fn sized(mut self, size: f32) -> Self {
        self.size = size.max(16.0);
        self
    }
    pub fn reduced_motion(mut self, on: bool) -> Self {
        self.reduced_motion = on;
        self
    }
    pub fn frame(&self) -> LoadingFrame {
        loading_frame(self.elapsed_ms)
    }
    /// Render at the configured outer diameter (default 48x48 / 38x38 glyph).
    pub fn render(self) -> AnyElement {
        let elapsed = self.elapsed_ms;
        let color = self.color;
        let reduced = self.reduced_motion;
        let size = self.size;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let center = bounds.origin + point(px(size * 0.5), px(size * 0.5));
                let unit = size * (LOADING_GLYPH / LOADING_OUTER) * 0.5;
                if reduced {
                    let pts = shape_points(0);
                    paint_points(window, center, unit, &pts, 0.0, color);
                    return;
                }
                let f = loading_frame(elapsed);
                let pts = morph_shape_points(f.shape_a, f.shape_b, f.mix);
                paint_points(window, center, unit, &pts, f.rotation_deg, color);
            },
        )
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .into_any_element()
    }
}

pub fn linear_phase(elapsed_ms: f32) -> f32 {
    let cycle = 1150.0f32;
    (elapsed_ms.rem_euclid(cycle)) / cycle
}

/// 2px indeterminate linear progress bar for inline / short loads. The play
/// buttons no longer use this; it stays for generic inline row loads.
pub fn md_linear_indicator(elapsed_ms: f32, color: Hsla, track: Hsla, width: f32) -> AnyElement {
    let phase = linear_phase(elapsed_ms);
    let seg_w = (width * 0.34).max(8.0);
    let travel = width + seg_w;
    let left = phase * travel - seg_w;
    div()
        .relative()
        .w(px(width))
        .h(px(LINEAR_BAR_HEIGHT))
        .rounded(px(LINEAR_BAR_HEIGHT * 0.5))
        .bg(track)
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(left))
                .w(px(seg_w))
                .h(px(LINEAR_BAR_HEIGHT))
                .rounded(px(LINEAR_BAR_HEIGHT * 0.5))
                .bg(color),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r20_m3shapes_literal_morph_pipeline() {
        // Consecutive official pair: LengthMeasurer/DoubleMapper/cutAndShift/
        // cutAtProgress/8-point interpolation/closure all execute.
        let matched = m3_morph_match(&official_shape(0), &official_shape(1));
        assert!(!matched.is_empty());
        let cubics = m3_morph_cubics(0, 1, 0.5);
        assert!(!cubics.is_empty());
        let first = cubics[0];
        let last = cubics[cubics.len() - 1];
        assert!((last.p1.x - first.p0.x).abs() < 1e-6 && (last.p1.y - first.p0.y).abs() < 1e-6);
        let pts = morph_shape_points(0, 1, 0.5);
        assert!(pts.len() >= 32);
        assert!((pts[0].0 - pts[pts.len() - 1].0).abs() < 1e-6);
        assert_eq!(
            LengthMeasurer
                .closest_progress_to(&cubics[0], f32::INFINITY)
                .0,
            1.0
        );
        let mapper = DoubleMapper::new(&[(0.0, 0.25), (0.5, 0.75)]);
        assert!((mapper.map(0.0) - 0.25).abs() < 1e-5);
        assert!((mapper.map_back(0.25) - 0.0).abs() < 1e-5);
        eprintln!("R20_M3SHAPES_MORPH_ASSERT source=m3shapes@8a6fe896 length_measurer=true double_mapper=true feature_mapper=true cut_and_shift=true cut_at_progress=true interpolate8=true close_last_to_first=true shapes=7 ok=true");
    }

    #[test]
    fn loading_sizes_and_official_shape_order() {
        assert_eq!(LOADING_OUTER, 48.0);
        assert_eq!(LOADING_GLYPH, 38.0);
        assert_eq!(LOADING_CYCLE_MS, 650.0);
        assert_eq!(
            LOADING_SHAPE_NAMES,
            [
                "SoftBurst",
                "Cookie9Sided",
                "Pentagon",
                "Pill",
                "Sunny",
                "Cookie4Sided",
                "Oval"
            ]
        );
        assert_eq!(loading_frame(0.0).shape_a, 0);
        assert_eq!(loading_frame(649.0).shape_a, 0);
        assert_eq!(loading_frame(650.0).shape_a, 1);
        assert_eq!(loading_frame(650.0 * 6.0 + 10.0).shape_a, 6);
        assert_eq!(loading_frame(650.0 * 7.0).shape_a, 0);
        for shape in 0..LOADING_SHAPES {
            let pts = shape_points(shape);
            assert_eq!(pts.len(), LOADING_POINTS);
            assert!(
                pts.iter()
                    .all(|(x, y)| (-0.05..=1.05).contains(x) && (-0.05..=1.05).contains(y)),
                "official shape {shape} must fit unit square"
            );
            let (minx, maxx) = pts
                .iter()
                .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            let (miny, maxy) = pts
                .iter()
                .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
            assert!(maxx - minx > 0.5 && maxy - miny > 0.5);
        }
        eprintln!("R19_M3SHAPES_ASSERT source=m3shapes shapes=7 points={LOADING_POINTS} normalized=true ok=true");
    }

    #[test]
    fn r16_loading_cycle_rotation_is_continuous_and_monotonic() {
        let a = loading_frame(1234.5);
        let b = loading_frame(1234.5);
        assert_eq!(a, b);
        assert!(step_spring(0.0).abs() < 1e-6);
        assert!((step_spring(0.65) - 1.0).abs() < 0.002);
        assert_eq!(loading_frame(0.0).uniform_deg, 0.0);
        assert!((loading_frame(4666.0).uniform_deg - 360.0).abs() < 0.1);
        let mut last = 0.0f32;
        for i in 0..4550 {
            let deg = loading_frame(i as f32).rotation_deg;
            assert!(
                deg >= last - 1e-3,
                "rotation backtracked at {i}: {deg} < {last}"
            );
            last = deg;
        }
    }

    #[test]
    fn loading_morph_is_smooth_without_vertex_jump() {
        // R20 m3shapes morph changes cubic count/start index per matched pair
        // (cutAndShift + feature boundary splits), so continuity is measured as
        // symmetric nearest-outline distance instead of fixed-index zip.
        fn contour_distance(a: &[(f32, f32)], b: &[(f32, f32)]) -> f32 {
            let mut worst = 0.0f32;
            for &(ax, ay) in a {
                let mut best = f32::MAX;
                for &(bx, by) in b {
                    let d = ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt();
                    if d < best {
                        best = d;
                    }
                }
                worst = worst.max(best);
            }
            worst
        }
        let mut prev = morph_shape_points(0, 0, 0.0);
        for step in 1..=420 {
            let f = loading_frame(step as f32 * 10.0);
            let cur = morph_shape_points(f.shape_a, f.shape_b, f.mix);
            let max_delta = contour_distance(&prev, &cur).max(contour_distance(&cur, &prev));
            assert!(max_delta < 0.06, "morph jump {max_delta} at step {step}");
            prev = cur;
        }
    }
}
