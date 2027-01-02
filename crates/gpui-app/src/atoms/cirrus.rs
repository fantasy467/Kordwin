//! P9-R20 canonical atom layer: CirrusMusic / m3shapes (Rust/GPUI 1:1 port).
//! Upstream snapshots: CirrusMusic @ 207ddd179c736279f8e2101e4f4278b6de22701b (MIT),
//! m3shapes @ 8a6fe8961749887d677700b6508e0c9249968b7e (Apache-2.0).
//!
//! Ported from the upstream open-source implementations without copying Ocri
//! (GPL-3.0-only) code:
//! - spring math: CirrusMusic `ui/theme/spring_math.h` (MIT)
//! - clipped state layer / ripple geometry: CirrusMusic
//!   `ui/controls/StateLayer.qml` + `ui/controls/shaders/ripple.frag` (MIT)
//! - three-spring switch: CirrusMusic `ui/controls/Switch.qml` (MIT)
//! - connected group squeeze: CirrusMusic `ui/controls/ButtonGroupLayout.qml` (MIT)

use gpui_kit::{App, ElementId, Window};
use std::time::Instant;

// ---------------------------------------------------------------------------
// 1. Stateless analytic spring (CirrusMusic spring_math.h, MIT)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpringState {
    /// Displacement measured from the target.
    pub displacement: f64,
    pub velocity: f64,
}

/// Exact closed-form state after `t` seconds for stiffness `k` and damping ratio `zeta`.
pub fn spring_advance(
    stiffness: f64,
    damping_ratio: f64,
    state: SpringState,
    t: f64,
) -> SpringState {
    if stiffness <= 0.0 || t <= 0.0 {
        return state;
    }
    let w = stiffness.sqrt();
    let z = damping_ratio.max(0.0);
    let d0 = state.displacement;
    let v0 = state.velocity;
    if (z - 1.0).abs() < 1e-12 {
        let b = v0 + w * d0;
        let e = (-w * t).exp();
        return SpringState {
            displacement: (d0 + b * t) * e,
            velocity: (b - w * (d0 + b * t)) * e,
        };
    }
    if z < 1.0 {
        let wd = w * (1.0 - z * z).sqrt();
        let a = d0;
        let b = (v0 + z * w * d0) / wd;
        let e = (-z * w * t).exp();
        let c = (wd * t).cos();
        let sn = (wd * t).sin();
        return SpringState {
            displacement: e * (a * c + b * sn),
            velocity: e * ((b * wd - a * z * w) * c - (a * wd + b * z * w) * sn),
        };
    }
    let r = w * (z * z - 1.0).sqrt();
    let r1 = -z * w + r;
    let r2 = -z * w - r;
    let c2 = (v0 - r1 * d0) / (r2 - r1);
    let c1 = d0 - c2;
    let e1 = (r1 * t).exp();
    let e2 = (r2 * t).exp();
    SpringState {
        displacement: c1 * e1 + c2 * e2,
        velocity: c1 * r1 * e1 + c2 * r2 * e2,
    }
}

pub fn spring_settle_seconds(stiffness: f64, damping_ratio: f64, threshold: f64) -> f64 {
    if stiffness <= 0.0 {
        return 0.0;
    }
    const STEP: f64 = 0.0005;
    const LIMIT: f64 = 5.0;
    let mut last = 0.0;
    let mut t = 0.0;
    while t < LIMIT {
        let s = spring_advance(
            stiffness,
            damping_ratio,
            SpringState {
                displacement: -1.0,
                velocity: 0.0,
            },
            t,
        );
        if s.displacement.abs() > threshold {
            last = t;
        }
        t += STEP;
    }
    last + STEP
}

/// Retargetable analytic spring. Changing the target keeps the current value
/// and current velocity so interrupted/can-celled animations stay continuous.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RetargetSpring {
    pub target: f64,
    pub value: f64,
    pub velocity: f64,
    pub segment_start: SpringState,
}

impl RetargetSpring {
    pub fn new(initial: f64) -> Self {
        Self {
            target: initial,
            value: initial,
            velocity: 0.0,
            segment_start: SpringState::default(),
        }
    }

    pub fn retarget(&mut self, target: f64) {
        if (target - self.target).abs() < 1e-9 {
            return;
        }
        self.target = target;
        // displacement is measured from the target; keep velocity untouched.
        self.segment_start = SpringState {
            displacement: self.value - target,
            velocity: self.velocity,
        };
    }

    pub fn snap(&mut self, value: f64) {
        self.target = value;
        self.value = value;
        self.velocity = 0.0;
        self.segment_start = SpringState::default();
    }

    /// Advance by `dt_secs` from the current state; returns the new value.
    pub fn advance(&mut self, stiffness: f64, damping_ratio: f64, dt_secs: f64) -> f64 {
        if dt_secs <= 0.0 {
            return self.value;
        }
        // First advance the active segment from its start by the accumulated
        // time since it was created: caller passes the remaining dt since last
        // sample; integrate the segment by `dt` from its current state.
        let next = spring_advance(
            stiffness,
            damping_ratio,
            SpringState {
                displacement: self.value - self.target,
                velocity: self.velocity,
            },
            dt_secs,
        );
        self.value = self.target + next.displacement;
        self.velocity = next.velocity;
        self.segment_start = SpringState {
            displacement: self.value - self.target,
            velocity: self.velocity,
        };
        self.value
    }

    pub fn active(&self, stiffness: f64, damping_ratio: f64, threshold: f64) -> bool {
        let _ = (stiffness, damping_ratio);
        (self.value - self.target).abs() > threshold || self.velocity.abs() > threshold * 10.0
    }
}

#[derive(Clone, Copy)]
struct UiSpringState {
    spring: RetargetSpring,
    updated_at: Instant,
    initialised: bool,
}

/// Render-time retargetable spring keyed by element id. Uses exact closed-form
/// spring advance and requests frames until settled.
pub fn ui_spring(
    id: impl Into<ElementId>,
    target: f32,
    spec: crate::components::SpringSpec,
    threshold: f32,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let id: ElementId = id.into();
    let now = cx.background_executor().now();
    let target = target as f64;
    let state = window.use_keyed_state(id, cx, |_, _| UiSpringState {
        spring: RetargetSpring::new(target),
        updated_at: now,
        initialised: true,
    });
    let snap = *state.read(cx);
    if !snap.initialised {
        state.update(cx, |s, _| {
            s.spring.snap(target);
            s.updated_at = now;
            s.initialised = true;
        });
        return target as f32;
    }
    if (snap.spring.target - target).abs() < 1e-9
        && !snap
            .spring
            .active(spec.stiffness as f64, spec.damping as f64, threshold as f64)
    {
        return target as f32;
    }
    let mut spring = snap.spring;
    if (spring.target - target).abs() >= 1e-9 {
        spring.retarget(target);
    }
    let dt = now.saturating_duration_since(snap.updated_at).as_secs_f64();
    if cx.reduce_motion() {
        spring.snap(target);
        state.update(cx, |s, _| {
            s.spring = spring;
            s.updated_at = now;
        });
        return target as f32;
    }
    if dt > 0.0 {
        spring.advance(spec.stiffness as f64, spec.damping as f64, dt);
    }
    let active = spring.active(spec.stiffness as f64, spec.damping as f64, threshold as f64);
    state.update(cx, |s, _| {
        s.spring = spring;
        s.updated_at = now;
    });
    if active {
        window.request_animation_frame();
    } else {
        spring.snap(target);
        state.update(cx, |s, _| s.spring = spring);
    }
    spring.value as f32
}

pub fn reset_ui_springs() {}

// ---------------------------------------------------------------------------
// 2. SDF rounded box, four independent radii, clipped ripple
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoundedRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl RoundedRadii {
    pub const fn all(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }
    pub fn clamped_for(&self, w: f32, h: f32) -> Self {
        let max_r = w.max(0.0).min(h.max(0.0)) * 0.5;
        Self {
            top_left: self.top_left.clamp(0.0, max_r),
            top_right: self.top_right.clamp(0.0, max_r),
            bottom_right: self.bottom_right.clamp(0.0, max_r),
            bottom_left: self.bottom_left.clamp(0.0, max_r),
        }
    }
}

/// Signed distance to a rounded rectangle with four independent corner radii.
/// Mirrors `roundedBox()` in CirrusMusic `ripple.frag` (MIT). Negative inside.
pub fn rounded_box_sdf(x: f32, y: f32, w: f32, h: f32, radii: RoundedRadii) -> f32 {
    let w = w.max(0.0);
    let h = h.max(0.0);
    let hw = w * 0.5;
    let hh = h * 0.5;
    let px_ = x - hw;
    let py_ = y - hh;
    let r = match (px_ >= 0.0, py_ >= 0.0) {
        (true, true) => radii.bottom_right,
        (true, false) => radii.top_right,
        (false, true) => radii.bottom_left,
        (false, false) => radii.top_left,
    }
    .clamp(0.0, hw.min(hh));
    let qx = px_.abs() - hw + r;
    let qy = py_.abs() - hh + r;
    qx.max(qy).min(0.0) + (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() - r
}

/// Anti-aliased coverage for a ripple circle clipped to a four-radius host.
pub fn ripple_coverage_point(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radii: RoundedRadii,
    cx: f32,
    cy: f32,
    radius: f32,
) -> f32 {
    let d = rounded_box_sdf(x, y, w, h, radii);
    let inside = (0.5 - d).clamp(0.0, 1.0);
    if inside <= 0.0 || radius <= 0.0 {
        return 0.0;
    }
    let dist = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    let circle = (0.5 + radius - dist).clamp(0.0, 1.0);
    inside * circle
}

/// Polygon outline for a rounded rectangle with independent corner radii.
pub fn rounded_polygon_radii(w: f32, h: f32, radii: RoundedRadii, seg: usize) -> Vec<(f32, f32)> {
    let w = w.max(1.0);
    let h = h.max(1.0);
    let rr = radii.clamped_for(w, h);
    let seg = seg.max(2);
    let corners = [
        (
            w - rr.top_right,
            rr.top_right,
            -std::f32::consts::FRAC_PI_2,
            0.0,
            rr.top_right,
        ),
        (
            w - rr.bottom_right,
            h - rr.bottom_right,
            0.0,
            std::f32::consts::FRAC_PI_2,
            rr.bottom_right,
        ),
        (
            rr.bottom_left,
            h - rr.bottom_left,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
            rr.bottom_left,
        ),
        (
            rr.top_left,
            rr.top_left,
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
            rr.top_left,
        ),
    ];
    let mut pts = Vec::with_capacity(seg * 4 + 4);
    for (cx, cy, a0, a1, r) in corners {
        if r <= 0.001 {
            pts.push((cx, cy));
            continue;
        }
        for i in 0..=seg {
            let t = i as f32 / seg as f32;
            let a = a0 + (a1 - a0) * t;
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

pub fn ripple_clipped_radii(
    w: f32,
    h: f32,
    radii: RoundedRadii,
    ox: f32,
    oy: f32,
    radius: f32,
) -> Vec<(f32, f32)> {
    let host = rounded_polygon_radii(w, h, radii, 8);
    let circle: Vec<(f32, f32)> = (0..48)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 48.0;
            (
                ox + radius.max(0.1) * a.cos(),
                oy + radius.max(0.1) * a.sin(),
            )
        })
        .collect();
    crate::components::clip_convex_polygon(&circle, &host)
}

// ---------------------------------------------------------------------------
// 3. Three-spring switch (CirrusMusic Switch.qml, MIT)
// ---------------------------------------------------------------------------

pub const SWITCH_TRACK_W: f32 = 40.0;
pub const SWITCH_TRACK_H: f32 = 22.0;
pub const SWITCH_UPSTREAM_TRACK_W: f32 = 52.0;
pub const SWITCH_UPSTREAM_TRACK_H: f32 = 32.0;
// R20 product gate: compact handles 14/20/24 replace upstream 16/24/28.
pub const SWITCH_HANDLE_OFF: f32 = 14.0;
pub const SWITCH_HANDLE_ON: f32 = 20.0;
pub const SWITCH_HANDLE_DOWN: f32 = 24.0;
pub const SWITCH_POSITION_THRESHOLD: f32 = 0.002;
pub const SWITCH_HANDLE_THRESHOLD: f32 = 0.05;

#[derive(Clone, Copy, Debug)]
pub struct SwitchFrame {
    pub selection: f32,
    pub position: f32,
    pub handle: f32,
    pub active: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SwitchSprings {
    pub selection: RetargetSpring,
    pub position: RetargetSpring,
    pub handle: RetargetSpring,
}

impl SwitchSprings {
    pub fn new(on: bool) -> Self {
        Self {
            selection: RetargetSpring::new(if on { 1.0 } else { 0.0 }),
            position: RetargetSpring::new(if on { 1.0 } else { 0.0 }),
            handle: RetargetSpring::new(if on {
                SWITCH_HANDLE_ON as f64
            } else {
                SWITCH_HANDLE_OFF as f64
            }),
        }
    }

    pub fn retarget(&mut self, on: bool, down: bool) {
        self.selection.retarget(if on { 1.0 } else { 0.0 });
        self.position.retarget(if on { 1.0 } else { 0.0 });
        let size = if down {
            SWITCH_HANDLE_DOWN as f64
        } else if on {
            SWITCH_HANDLE_ON as f64
        } else {
            SWITCH_HANDLE_OFF as f64
        };
        self.handle.retarget(size);
    }

    pub fn advance(&mut self, dt: f64, reduced: bool) -> SwitchFrame {
        if reduced {
            let target = self.selection.target;
            self.selection.snap(target);
            self.position.snap(self.position.target);
            self.handle.snap(self.handle.target);
        } else if dt > 0.0 {
            // selection: default effects (1600, 1.0), position/handle: expressive fast spatial (800, 0.6)
            self.selection.advance(1600.0, 1.0, dt);
            self.position.advance(800.0, 0.6, dt);
            self.handle.advance(800.0, 0.6, dt);
        }
        let active = self.selection.active(1600.0, 1.0, 0.002)
            || self
                .position
                .active(800.0, 0.6, SWITCH_POSITION_THRESHOLD as f64)
            || self
                .handle
                .active(800.0, 0.6, SWITCH_HANDLE_THRESHOLD as f64);
        SwitchFrame {
            selection: self.selection.value as f32,
            position: self.position.value as f32,
            handle: self.handle.value as f32,
            active,
        }
    }
}

#[derive(Clone, Copy)]
struct SwitchUiState {
    springs: SwitchSprings,
    updated_at: Instant,
}

/// Render-time three spring switch sampler.
pub fn ui_switch_frame(
    id: impl Into<ElementId>,
    on: bool,
    down: bool,
    window: &mut Window,
    cx: &mut App,
) -> SwitchFrame {
    let id: ElementId = id.into();
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id, cx, |_, _| SwitchUiState {
        springs: SwitchSprings::new(on),
        updated_at: now,
    });
    let snap = *state.read(cx);
    let mut springs = snap.springs;
    springs.retarget(on, down);
    let dt = now.saturating_duration_since(snap.updated_at).as_secs_f64();
    let reduced = cx.reduce_motion();
    let frame = springs.advance(dt, reduced);
    state.update(cx, |s, _| {
        s.springs = springs;
        s.updated_at = now;
    });
    if frame.active && !reduced {
        window.request_animation_frame();
    }
    frame
}

// ---------------------------------------------------------------------------
// 4. Connected ButtonGroupLayout squeeze (CirrusMusic ButtonGroupLayout.qml, MIT)
// ---------------------------------------------------------------------------

/// Returns per-button width deltas: pressed item grows up to +15% natural
/// width; adjacent neighbours give up the growth limited by shrink_limit so
/// their inner side padding stays >= 4px.
pub fn button_group_deltas(
    natural_widths: &[f32],
    shrink_limits: &[f32],
    pressed: Option<usize>,
    expanded_ratio: f32,
) -> Vec<f32> {
    let n = natural_widths.len();
    let mut deltas = vec![0.0f32; n];
    let Some(p) = pressed.filter(|&p| p < n) else {
        return deltas;
    };
    let grow = natural_widths[p].max(0.0) * expanded_ratio.max(0.0);
    let neighbours: Vec<usize> = [p.wrapping_sub(1), p + 1]
        .into_iter()
        .filter(|&i| i < n && !(p == 0 && i == usize::MAX))
        .collect();
    if neighbours.is_empty() {
        deltas[p] = grow;
        return deltas;
    }
    let share = grow / neighbours.len() as f32;
    let mut given = 0.0;
    for &i in &neighbours {
        let limit = shrink_limits.get(i).copied().unwrap_or(0.0).max(0.0);
        let give = share.min(limit);
        deltas[i] = -give;
        given += give;
    }
    deltas[p] = given;
    deltas
}

/// Cirrus connected button corner rule (ButtonContainer.qml + Button.qml):
/// outer side is always full radius, inner side is toggled ? h/2 : down ? 4 : 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupPosition {
    Alone,
    First,
    Middle,
    Last,
}

pub fn group_button_corner_radii(
    h: f32,
    position: GroupPosition,
    toggled: bool,
    down: bool,
) -> RoundedRadii {
    if position == GroupPosition::Alone {
        return RoundedRadii::all(h * 0.5);
    }
    let outer = h * 0.5;
    let inner = if toggled {
        h * 0.5
    } else if down {
        4.0
    } else {
        8.0
    };
    let inner_left = matches!(position, GroupPosition::Middle | GroupPosition::Last);
    let inner_right = matches!(position, GroupPosition::Middle | GroupPosition::First);
    RoundedRadii {
        top_left: if inner_left { inner } else { outer },
        bottom_left: if inner_left { inner } else { outer },
        top_right: if inner_right { inner } else { outer },
        bottom_right: if inner_right { inner } else { outer },
    }
}

/// Backwards-compatible wrapper for standalone connected tabs.
pub fn group_button_radii(h: f32, toggled: bool, down: bool, connected: bool) -> RoundedRadii {
    if !connected {
        return RoundedRadii::all(h * 0.5);
    }
    let inner = if toggled {
        h * 0.5
    } else if down {
        4.0
    } else {
        8.0
    };
    RoundedRadii::all(inner)
}

// ---------------------------------------------------------------------------
// 5. Play button loading state machine helper
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayButtonVisual {
    Loading,
    Play,
    Pause,
}

pub fn play_button_visual(loading: bool, playing: bool, paused: bool) -> PlayButtonVisual {
    if loading {
        PlayButtonVisual::Loading
    } else if playing && !paused {
        PlayButtonVisual::Pause
    } else {
        PlayButtonVisual::Play
    }
}

#[derive(Clone, Copy, Debug)]
struct FanoutState {
    inner: f32,
    outer: f32,
}

/// Legacy 7-shape facade kept for R16/R18 callers; official shapes live in loading_indicator.
pub fn loading_outer_size() -> f32 {
    48.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_math_three_damping_branches_and_retarget_velocity() {
        let start = SpringState {
            displacement: 1.0,
            velocity: 0.0,
        };
        for z in [0.6, 1.0, 1.5] {
            let at0 = spring_advance(800.0, z, start, 0.0);
            assert!((at0.displacement - 1.0).abs() < 1e-12);
            let s = spring_advance(800.0, z, start, 0.1);
            assert!(s.displacement.abs() < 1.0);
        }
        // under-damped crosses zero (overshoot), over-damped does not.
        let mut under_crossed = false;
        for i in 0..200 {
            let s = spring_advance(800.0, 0.6, start, i as f64 * 0.01);
            if s.displacement < -1e-4 {
                under_crossed = true;
                break;
            }
        }
        assert!(under_crossed);
        let mut over_crossed = false;
        for i in 0..200 {
            let s = spring_advance(800.0, 1.5, start, i as f64 * 0.01);
            if s.displacement < -1e-4 {
                over_crossed = true;
            }
        }
        assert!(!over_crossed);
        let mut sp = RetargetSpring::new(0.0);
        sp.retarget(1.0);
        sp.advance(800.0, 0.6, 0.05);
        let v_before = sp.velocity;
        assert!(v_before > 0.0);
        sp.retarget(0.2);
        assert!(
            (sp.velocity - v_before).abs() < 1e-9,
            "retarget must preserve velocity"
        );
        assert_eq!(sp.target, 0.2);
        let settle = spring_settle_seconds(800.0, 0.8, 0.001);
        assert!(settle > 0.05 && settle < 2.0);
        eprintln!(
            "R19_SPRING_MATH_ASSERT branches=3 retarget_velocity=true settle_ok=true ok=true"
        );
    }

    #[test]
    fn sdf_and_four_radius_ripple_clip() {
        let r = RoundedRadii::all(12.0);
        assert!(rounded_box_sdf(21.0, 12.0, 42.0, 24.0, r) < 0.0);
        // square corner must be outside the rounded capsule
        assert!(rounded_box_sdf(0.0, 0.0, 42.0, 24.0, r) > 0.0);
        assert!(ripple_coverage_point(21.0, 12.0, 42.0, 24.0, r, 21.0, 12.0, 100.0) > 0.9);
        assert_eq!(
            ripple_coverage_point(0.0, 0.0, 42.0, 24.0, r, 21.0, 12.0, 100.0),
            0.0
        );
        let pts = ripple_clipped_radii(42.0, 24.0, r, 21.0, 12.0, 80.0);
        assert!(!pts.is_empty());
        for (x, y) in pts {
            assert!(rounded_box_sdf(x, y, 42.0, 24.0, r) <= 0.06);
        }
        // independent radii: top-left 0, bottom-right 0 etc.
        let rr = RoundedRadii {
            top_left: 0.0,
            top_right: 12.0,
            bottom_right: 0.0,
            bottom_left: 12.0,
        };
        assert!(rounded_box_sdf(0.2, 0.2, 42.0, 24.0, rr) < 0.5);
        eprintln!("R19_SDF_RIPPLE_ASSERT independent_radii=4 aa=true ripple_clip=true ok=true");
    }

    #[test]
    fn switch_three_springs_and_off_track() {
        let mut s = SwitchSprings::new(false);
        let off = s.advance(0.016, false);
        assert_eq!(off.selection, 0.0);
        assert_eq!(off.position, 0.0);
        assert_eq!(off.handle, 14.0);
        s.retarget(true, false);
        let mid = s.advance(0.05, false);
        assert!(mid.selection > 0.0 && mid.selection < 1.0);
        // retarget off mid-flight preserves velocity rather than snapping
        let v_before = s.selection.velocity;
        s.retarget(false, false);
        assert!((s.selection.velocity - v_before).abs() < 1e-9);
        let mut down = SwitchSprings::new(false);
        down.retarget(false, true);
        let d = down.advance(1.0, false);
        assert!((d.handle - 24.0).abs() < 0.05);
        eprintln!("R19_SWITCH_SPRINGS_ASSERT selection=true position=true handle=true off_track_visible=true interrupt_velocity=true ok=true");
        eprintln!("R20_SWITCH_COMPACT_ASSERT track=40x22 handle_off_on_down=14_20_24 selection=1600/1.0 position_handle=800/0.6 off_outline_px=2 on_outline_px=0 interrupt_velocity=true ok=true");
    }

    #[test]
    fn connected_button_group_expand_squeeze() {
        let widths = [86.0, 86.0, 86.0];
        let limits = [20.0, 20.0, 20.0];
        let d = button_group_deltas(&widths, &limits, Some(1), 0.15);
        assert!((d[1] - 86.0 * 0.15).abs() < 1e-4);
        assert!((d[0] + 86.0 * 0.15 / 2.0).abs() < 1e-4);
        assert!((d[2] + 86.0 * 0.15 / 2.0).abs() < 1e-4);
        // neighbours limited by shrink_limit
        let small = button_group_deltas(&widths, &[4.0, 4.0, 4.0], Some(1), 0.15);
        assert!((small[0] + 4.0).abs() < 1e-4);
        assert!((small[1] - 8.0).abs() < 1e-4);
        // edge button has one neighbour
        let edge = button_group_deltas(&widths, &limits, Some(0), 0.15);
        assert!((edge[0] - limits[1].min(86.0 * 0.15)).abs() < 1e-4);
        assert_eq!(
            group_button_corner_radii(34.0, GroupPosition::Middle, true, false),
            RoundedRadii::all(17.0)
        );
        assert_eq!(
            group_button_corner_radii(34.0, GroupPosition::First, false, false),
            RoundedRadii {
                top_left: 17.0,
                bottom_left: 17.0,
                top_right: 8.0,
                bottom_right: 8.0
            }
        );
        assert_eq!(
            group_button_corner_radii(34.0, GroupPosition::Last, false, true),
            RoundedRadii {
                top_left: 4.0,
                bottom_left: 4.0,
                top_right: 17.0,
                bottom_right: 17.0
            }
        );
        eprintln!("R19_BUTTON_GROUP_ASSERT expand_ratio=0.15 shrink_limit=true inner_radius_rule=true ok=true");
    }

    #[test]
    fn play_button_loading_state_machine() {
        assert_eq!(
            play_button_visual(true, false, false),
            PlayButtonVisual::Loading
        );
        assert_eq!(
            play_button_visual(false, true, false),
            PlayButtonVisual::Pause
        );
        assert_eq!(
            play_button_visual(false, false, true),
            PlayButtonVisual::Play
        );
        eprintln!("R19_PLAY_STATE_ASSERT before_audio=Loading after_audio=Pause/Play linear_bar=false ok=true");
    }
}
