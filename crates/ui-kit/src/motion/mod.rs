//! Frame-driven spring physics engine for Material 3 Expressive motion.
//!
//! Replaces fixed-duration tweens and egui's built-in bool interpolation. Springs are
//! integrated from the real frame `stable_dt` (clamped to 50 ms to survive a
//! stalled frame), stored in `egui::Context` temp data by stable `Id`, can be
//! re-targeted at any time while preserving velocity, and only request a
//! repaint while at least one tracked spring has not settled.

use egui::{Color32, Context, Id, Pos2, Rgba, Vec2};

/// Maximum integration step per frame; larger deltas are clamped so a hitch
/// cannot launch the spring into numerical instability.
pub const MAX_DT: f32 = 0.05;
/// Internal semi-implicit Euler sub-step.
const SUBSTEP: f32 = 0.002;
const SETTLE_POSITION: f32 = 0.006;
const SETTLE_VELOCITY: f32 = 0.006;

/// A value type that can be interpolated component-wise by a spring.
pub trait SpringValue: Copy + Clone + Send + Sync + 'static {
    fn zero() -> Self;
    fn add_scaled(self, v: Self, s: f32) -> Self;
    fn sub(self, other: Self) -> Self;
    fn scale(self, s: f32) -> Self;
    /// Largest absolute component; used for settle thresholds.
    fn max_abs(self) -> f32;
    fn is_finite(self) -> bool;
    /// Clamp a new value so critical/high damping cannot cross the target.
    fn clamp_no_overshoot(self, old: Self, target: Self) -> Self;
}

fn clamp_scalar_no_overshoot(new: f32, old: f32, target: f32) -> f32 {
    if old <= target {
        new.min(target).max(old)
    } else {
        new.max(target).min(old)
    }
}

impl SpringValue for f32 {
    fn zero() -> Self {
        0.0
    }
    fn add_scaled(self, v: Self, s: f32) -> Self {
        self + v * s
    }
    fn sub(self, other: Self) -> Self {
        self - other
    }
    fn scale(self, s: f32) -> Self {
        self * s
    }
    fn max_abs(self) -> f32 {
        self.abs()
    }
    fn is_finite(self) -> bool {
        self.is_finite()
    }
    fn clamp_no_overshoot(self, old: Self, target: Self) -> Self {
        clamp_scalar_no_overshoot(self, old, target)
    }
}

impl SpringValue for Vec2 {
    fn zero() -> Self {
        Vec2::ZERO
    }
    fn add_scaled(self, v: Self, s: f32) -> Self {
        self + v * s
    }
    fn sub(self, other: Self) -> Self {
        self - other
    }
    fn scale(self, s: f32) -> Self {
        self * s
    }
    fn max_abs(self) -> f32 {
        self.x.abs().max(self.y.abs())
    }
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    fn clamp_no_overshoot(self, old: Self, target: Self) -> Self {
        Vec2::new(
            clamp_scalar_no_overshoot(self.x, old.x, target.x),
            clamp_scalar_no_overshoot(self.y, old.y, target.y),
        )
    }
}

impl SpringValue for Pos2 {
    fn zero() -> Self {
        Pos2::ZERO
    }
    fn add_scaled(self, v: Self, s: f32) -> Self {
        Pos2::new(self.x + v.x * s, self.y + v.y * s)
    }
    fn sub(self, other: Self) -> Self {
        Pos2::new(self.x - other.x, self.y - other.y)
    }
    fn scale(self, s: f32) -> Self {
        Pos2::new(self.x * s, self.y * s)
    }
    fn max_abs(self) -> f32 {
        self.x.abs().max(self.y.abs())
    }
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    fn clamp_no_overshoot(self, old: Self, target: Self) -> Self {
        Pos2::new(
            clamp_scalar_no_overshoot(self.x, old.x, target.x),
            clamp_scalar_no_overshoot(self.y, old.y, target.y),
        )
    }
}

impl SpringValue for Rgba {
    fn zero() -> Self {
        Rgba::TRANSPARENT
    }
    fn add_scaled(self, v: Self, s: f32) -> Self {
        let a = self.to_array();
        let b = v.to_array();
        Rgba::from_rgba_premultiplied(
            a[0] + b[0] * s,
            a[1] + b[1] * s,
            a[2] + b[2] * s,
            a[3] + b[3] * s,
        )
    }
    fn sub(self, other: Self) -> Self {
        let a = self.to_array();
        let b = other.to_array();
        Rgba::from_rgba_premultiplied(a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3])
    }
    fn scale(self, s: f32) -> Self {
        let a = self.to_array();
        Rgba::from_rgba_premultiplied(a[0] * s, a[1] * s, a[2] * s, a[3] * s)
    }
    fn max_abs(self) -> f32 {
        self.to_array().iter().fold(0.0_f32, |m, v| m.max(v.abs()))
    }
    fn is_finite(self) -> bool {
        self.to_array().iter().all(|v| v.is_finite())
    }
    fn clamp_no_overshoot(self, old: Self, target: Self) -> Self {
        let a = self.to_array();
        let o = old.to_array();
        let t = target.to_array();
        Rgba::from_rgba_premultiplied(
            clamp_scalar_no_overshoot(a[0], o[0], t[0]),
            clamp_scalar_no_overshoot(a[1], o[1], t[1]),
            clamp_scalar_no_overshoot(a[2], o[2], t[2]),
            clamp_scalar_no_overshoot(a[3], o[3], t[3]),
        )
    }
}

/// Physics token: response time (seconds) and damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionToken {
    pub response: f32,
    pub damping_ratio: f32,
}

impl MotionToken {
    /// Spatial spring: under-damped (ratio < 1) for natural expressive overshoot.
    pub const fn spatial() -> Self {
        Self {
            response: 0.48,
            damping_ratio: 0.62,
        }
    }

    /// Effect spring: critically damped (ratio >= 1), fast settle, never bounces.
    pub const fn effect() -> Self {
        Self {
            response: 0.24,
            damping_ratio: 1.0,
        }
    }

    fn stiffness(self) -> f32 {
        let w = std::f32::consts::TAU / self.response.max(0.05);
        w * w
    }

    fn damping(self) -> f32 {
        2.0 * self.damping_ratio.max(0.01) * (std::f32::consts::TAU / self.response.max(0.05))
    }
}

/// Which family of tokens a call belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionKind {
    Spatial,
    Effect,
}

/// Per-channel f32 spring for integer `Color32` values. `Color32` channels are
/// `u8`, so a dedicated f32-backed state avoids integer quantization while
/// preserving the exact `SpringState` physics and settle semantics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color32Spring {
    pub position: [f32; 4],
    pub velocity: [f32; 4],
    pub target: [f32; 4],
}

impl Color32Spring {
    pub fn new(value: Color32) -> Self {
        let p = rgb_channels(value);
        Self {
            position: p,
            velocity: [0.0; 4],
            target: p,
        }
    }

    pub fn set_target(&mut self, target: Color32) {
        self.target = rgb_channels(target);
    }

    pub fn snap(&mut self, target: Color32) {
        self.target = rgb_channels(target);
        self.position = self.target;
        self.velocity = [0.0; 4];
    }

    pub fn value(&self) -> Color32 {
        let ch = |i: usize| -> u8 { self.position[i].round().clamp(0.0, 255.0) as u8 };
        Color32::from_rgba_premultiplied(ch(0), ch(1), ch(2), ch(3))
    }

    pub fn is_settled(&self) -> bool {
        (0..4).all(|i| {
            (self.target[i] - self.position[i]).abs() <= SETTLE_POSITION * 20.0
                && self.velocity[i].abs() <= SETTLE_VELOCITY * 20.0
        })
    }

    pub fn advance(&mut self, dt: f32, token: MotionToken) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_DT)
        } else {
            MAX_DT
        };
        if dt <= 0.0 {
            return;
        }
        let steps = ((dt / SUBSTEP).ceil() as usize).clamp(1, 32);
        let h = dt / steps as f32;
        let k = token.stiffness();
        let c = token.damping();
        for _ in 0..steps {
            for i in 0..4 {
                let old = self.position[i];
                let acc = (self.target[i] - old) * k - self.velocity[i] * c;
                self.velocity[i] += acc * h;
                let mut next = old + self.velocity[i] * h;
                if token.damping_ratio >= 1.0 {
                    next = clamp_scalar_no_overshoot(next, old, self.target[i]);
                }
                self.position[i] = next;
            }
        }
        if self.is_settled() {
            self.position = self.target;
            self.velocity = [0.0; 4];
        }
    }
}

fn rgb_channels(c: Color32) -> [f32; 4] {
    [
        f32::from(c.r()),
        f32::from(c.g()),
        f32::from(c.b()),
        f32::from(c.a()),
    ]
}

/// Step a `Color32` spring stored in context temp data.
pub fn spring_color32(
    ctx: &Context,
    id: Id,
    target: Color32,
    token: MotionToken,
    reduced_motion: bool,
) -> Color32 {
    let dt = ctx.input(|i| i.stable_dt);
    spring_color32_dt(ctx, id, target, token, reduced_motion, dt)
}

/// Deterministic-dt variant used by tests.
pub fn spring_color32_dt(
    ctx: &Context,
    id: Id,
    target: Color32,
    token: MotionToken,
    reduced_motion: bool,
    dt: f32,
) -> Color32 {
    let (value, active) = ctx.data_mut(|d| {
        let s: &mut Color32Spring =
            d.get_temp_mut_or_insert_with(id, || Color32Spring::new(target));
        if reduced_motion {
            s.snap(target);
            (s.value(), false)
        } else {
            s.set_target(target);
            s.advance(dt, token);
            (s.value(), !s.is_settled())
        }
    });
    bump_stats(ctx, |st| {
        if active {
            st.active_springs += 1;
            st.repaint_requests += 1;
        } else {
            st.settled_springs += 1;
        }
    });
    if active {
        ctx.request_repaint();
    }
    value
}

/// Expressive motion scheme (default). A standard scheme is also provided for
/// denser surfaces that should feel slightly calmer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionScheme {
    pub spatial: MotionToken,
    pub effect: MotionToken,
}

impl MotionScheme {
    pub const EXPRESSIVE: Self = Self {
        spatial: MotionToken::spatial(),
        effect: MotionToken::effect(),
    };

    pub const STANDARD: Self = Self {
        spatial: MotionToken {
            response: 0.40,
            damping_ratio: 0.72,
        },
        effect: MotionToken {
            response: 0.20,
            damping_ratio: 1.0,
        },
    };

    pub fn token(&self, kind: MotionKind) -> MotionToken {
        match kind {
            MotionKind::Spatial => self.spatial,
            MotionKind::Effect => self.effect,
        }
    }
}

impl Default for MotionScheme {
    fn default() -> Self {
        Self::EXPRESSIVE
    }
}

/// One-dimensional (generic value) damped harmonic oscillator state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringState<T: SpringValue> {
    pub value: T,
    pub velocity: T,
    pub target: T,
}

impl<T: SpringValue> SpringState<T> {
    pub fn new(value: T) -> Self {
        Self {
            value,
            velocity: Self::zero(),
            target: value,
        }
    }

    fn zero() -> T {
        T::zero()
    }

    pub fn set_target(&mut self, target: T) {
        self.target = target;
    }

    /// Snap immediately to the target (reduced-motion path).
    pub fn snap(&mut self, target: T) {
        self.value = target;
        self.target = target;
        self.velocity = Self::zero();
    }

    pub fn is_settled(&self, _token: MotionToken) -> bool {
        if !self.value.is_finite() || !self.velocity.is_finite() {
            return false;
        }
        let dv = self.target.sub(self.value).max_abs();
        let vv = self.velocity.max_abs();
        dv <= SETTLE_POSITION && vv <= SETTLE_VELOCITY
    }

    /// Advance by `dt` seconds (clamped to [`MAX_DT`]) using semi-implicit
    /// Euler with fixed sub-steps. Keeps velocity across target changes.
    pub fn advance(&mut self, dt: f32, token: MotionToken) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_DT)
        } else {
            MAX_DT
        };
        if dt <= 0.0 {
            return;
        }
        if !self.value.is_finite() || !self.velocity.is_finite() {
            self.value = self.target;
            self.velocity = Self::zero();
            return;
        }
        if token.damping_ratio >= 1.0 && self.is_settled(token) {
            self.value = self.target;
            self.velocity = Self::zero();
            return;
        }
        let steps = ((dt / SUBSTEP).ceil() as usize).clamp(1, 32);
        let h = dt / steps as f32;
        let k = token.stiffness();
        let c = token.damping();
        for _ in 0..steps {
            let old = self.value;
            let acc = self
                .target
                .sub(self.value)
                .scale(k)
                .sub(self.velocity.scale(c));
            self.velocity = self.velocity.add_scaled(acc, h);
            let mut next = self.value.add_scaled(self.velocity, h);
            if token.damping_ratio >= 1.0 {
                next = next.clamp_no_overshoot(old, self.target);
            }
            self.value = next;
        }
        if token.damping_ratio >= 1.0 {
            if self.target.sub(self.value).max_abs() <= SETTLE_POSITION
                && self.velocity.max_abs() <= SETTLE_VELOCITY
            {
                self.value = self.target;
                self.velocity = Self::zero();
            }
        } else if self.target.sub(self.value).max_abs() <= SETTLE_POSITION
            && self.velocity.max_abs() <= SETTLE_VELOCITY
        {
            self.value = self.target;
            self.velocity = Self::zero();
        }
    }
}

/// Statistics for verifying that settled springs issue zero repaint requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MotionStats {
    pub repaint_requests: u64,
    pub active_springs: u64,
    pub settled_springs: u64,
}

/// Read accumulated motion telemetry from `ctx`.
pub fn motion_stats(ctx: &Context) -> MotionStats {
    ctx.data_mut(|d| *d.get_temp_mut_or_default::<MotionStats>(Id::new("kordwin_motion_stats")))
}

fn bump_stats(ctx: &Context, f: impl FnOnce(&mut MotionStats)) {
    ctx.data_mut(|d| {
        let stats = d.get_temp_mut_or_default::<MotionStats>(Id::new("kordwin_motion_stats"));
        f(stats);
    });
}

/// Step a spring stored in egui temp data by an explicit `dt` (used by tests
/// and deterministic tooling). Public `spring_value` reads `stable_dt`.
pub fn spring_value_dt<T: SpringValue>(
    ctx: &Context,
    id: Id,
    target: T,
    token: MotionToken,
    reduced_motion: bool,
    dt: f32,
) -> T {
    if reduced_motion {
        let value = ctx.data_mut(|d| {
            let s: &mut SpringState<T> =
                d.get_temp_mut_or_insert_with(id, || SpringState::new(target));
            s.snap(target);
            s.value
        });
        bump_stats(ctx, |s| {
            s.settled_springs += 1;
        });
        return value;
    }
    let (value, active) = ctx.data_mut(|d| {
        let s: &mut SpringState<T> = d.get_temp_mut_or_insert_with(id, || SpringState::new(target));
        s.set_target(target);
        s.advance(dt, token);
        let active = !s.is_settled(token);
        (s.value, active)
    });
    bump_stats(ctx, |s| {
        if active {
            s.active_springs += 1;
            s.repaint_requests += 1;
        } else {
            s.settled_springs += 1;
        }
    });
    if active {
        ctx.request_repaint();
    }
    value
}

/// Step a spring stored in egui temp data using real `stable_dt` (clamped to
/// 50 ms). Only requests a repaint while the spring is not settled.
pub fn spring_value<T: SpringValue>(
    ctx: &Context,
    id: Id,
    target: T,
    token: MotionToken,
    reduced_motion: bool,
) -> T {
    let dt = ctx.input(|i| i.stable_dt);
    spring_value_dt(ctx, id, target, token, reduced_motion, dt)
}

/// Convenience: spatial spring with the default expressive scheme.
pub fn spatial_spring<T: SpringValue>(ctx: &Context, id: Id, target: T, reduced_motion: bool) -> T {
    spring_value(
        ctx,
        id,
        target,
        MotionScheme::EXPRESSIVE.spatial,
        reduced_motion,
    )
}

/// Convenience: effect spring with the default expressive scheme.
pub fn effect_spring<T: SpringValue>(ctx: &Context, id: Id, target: T, reduced_motion: bool) -> T {
    spring_value(
        ctx,
        id,
        target,
        MotionScheme::EXPRESSIVE.effect,
        reduced_motion,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spatial_spring_overshoots_then_converges() {
        let token = MotionScheme::EXPRESSIVE.spatial;
        let mut s = SpringState::new(0.0_f32);
        s.set_target(100.0);
        let mut peak = 0.0_f32;
        for _ in 0..600 {
            s.advance(1.0 / 60.0, token);
            peak = peak.max(s.value);
        }
        assert!(peak > 101.0, "expected expressive overshoot, peak={peak}");
        assert!(s.is_settled(token), "spring did not settle: {:?}", s);
        assert!((s.value - 100.0).abs() < 0.05, "final={}", s.value);
    }

    #[test]
    fn effect_spring_never_overshoots_and_settles_fast() {
        let token = MotionScheme::EXPRESSIVE.effect;
        assert!(token.damping_ratio >= 1.0);
        let mut s = SpringState::new(0.0_f32);
        s.set_target(1.0);
        for _ in 0..240 {
            s.advance(1.0 / 60.0, token);
            assert!(
                (-0.001..=1.001).contains(&s.value),
                "effect overshot: {}",
                s.value
            );
        }
        assert!(s.is_settled(token));
        assert!((s.value - 1.0).abs() < 0.01);
    }

    #[test]
    fn retarget_mid_flight_keeps_velocity_continuous() {
        let token = MotionScheme::EXPRESSIVE.spatial;
        let mut s = SpringState::new(0.0_f32);
        s.set_target(100.0);
        for _ in 0..10 {
            s.advance(1.0 / 60.0, token);
        }
        let v_before = s.velocity;
        assert!(v_before > 0.0, "expected moving spring before retarget");
        let x_before = s.value;
        s.set_target(-50.0);
        assert_eq!(s.velocity, v_before, "target change must preserve velocity");
        s.advance(1.0 / 240.0, token);
        assert!((s.value - x_before).abs() < 2.0);
        for _ in 0..600 {
            s.advance(1.0 / 60.0, token);
        }
        assert!((s.value + 50.0).abs() < 0.05, "final {}", s.value);
    }

    #[test]
    fn huge_dt_is_clamped_and_stable() {
        let token = MotionScheme::EXPRESSIVE.spatial;
        let mut a = SpringState::new(0.0_f32);
        a.set_target(10.0);
        a.advance(MAX_DT, token);
        let mut b = SpringState::new(0.0_f32);
        b.set_target(10.0);
        b.advance(5.0, token);
        assert_eq!(a.value, b.value);
        assert!(a.value.is_finite() && a.velocity.is_finite());
        assert!(a.value.abs() < 20.0, "unstable step: {}", a.value);
        // NaN dt must not poison spring state.
        let mut c = SpringState::new(1.0_f32);
        c.set_target(2.0);
        c.advance(f32::NAN, token);
        assert!(c.value.is_finite() && c.velocity.is_finite());
    }

    #[test]
    fn reduced_motion_snaps_in_one_step_without_repaint() {
        let ctx = Context::default();
        let id = Id::new("test_reduced_motion");
        let before = motion_stats(&ctx);
        let v = spring_value_dt(
            &ctx,
            id,
            42.0_f32,
            MotionScheme::EXPRESSIVE.spatial,
            true,
            1.0 / 60.0,
        );
        assert_eq!(v, 42.0);
        let after = motion_stats(&ctx);
        assert_eq!(
            after.repaint_requests, before.repaint_requests,
            "reduced motion requested repaint"
        );
        assert_eq!(after.active_springs, before.active_springs);
        assert_eq!(after.settled_springs, before.settled_springs + 1);
    }

    #[test]
    fn settled_spring_requests_zero_repaints() {
        let ctx = Context::default();
        let id = Id::new("test_settle_repaint");
        // First frame with target equal to initial value is already settled.
        let _ = spring_value_dt(
            &ctx,
            id,
            5.0_f32,
            MotionScheme::EXPRESSIVE.effect,
            false,
            1.0 / 60.0,
        );
        let base = motion_stats(&ctx).repaint_requests;
        for _ in 0..10 {
            let _ = spring_value_dt(
                &ctx,
                id,
                5.0_f32,
                MotionScheme::EXPRESSIVE.effect,
                false,
                1.0 / 60.0,
            );
        }
        assert_eq!(
            motion_stats(&ctx).repaint_requests,
            base,
            "settled spring kept repainting"
        );

        // Now make it active, then let it settle; after settling no further repaints.
        let _ = spring_value_dt(
            &ctx,
            id,
            90.0_f32,
            MotionScheme::EXPRESSIVE.effect,
            false,
            1.0 / 60.0,
        );
        assert!(motion_stats(&ctx).repaint_requests > base);
        for _ in 0..240 {
            let _ = spring_value_dt(
                &ctx,
                id,
                90.0_f32,
                MotionScheme::EXPRESSIVE.effect,
                false,
                1.0 / 60.0,
            );
        }
        let settled = motion_stats(&ctx).repaint_requests;
        for _ in 0..30 {
            let _ = spring_value_dt(
                &ctx,
                id,
                90.0_f32,
                MotionScheme::EXPRESSIVE.effect,
                false,
                1.0 / 60.0,
            );
        }
        assert_eq!(
            motion_stats(&ctx).repaint_requests,
            settled,
            "repaint after settle"
        );
    }

    #[test]
    fn color_channel_interpolation_supports_rgba_and_color32() {
        let token = MotionScheme::EXPRESSIVE.effect;
        let a = Rgba::from_rgba_unmultiplied(0.1, 0.2, 0.3, 1.0);
        let b = Rgba::from_rgba_unmultiplied(0.9, 0.8, 0.7, 1.0);
        let mut s = SpringState::new(a);
        s.set_target(b);
        for _ in 0..120 {
            s.advance(1.0 / 60.0, token);
            // Effect spring must interpolate channels without overshoot.
            assert!(s.value.r() >= a.r() - 0.001 && s.value.r() <= b.r() + 0.001);
        }
        assert!(s.is_settled(token));
        assert!((s.value.r() - b.r()).abs() < 0.02);
        assert!((s.value.g() - b.g()).abs() < 0.02);
        assert!((s.value.b() - b.b()).abs() < 0.02);
        assert!((s.value.a() - 1.0).abs() < 0.02);
    }

    #[test]
    fn color32_spring_interpolates_each_channel_without_overshoot() {
        let token = MotionScheme::EXPRESSIVE.effect;
        let mut s = Color32Spring::new(Color32::from_rgb(10, 20, 30));
        s.set_target(Color32::from_rgb(200, 180, 160));
        let mut last = s.value();
        for _ in 0..120 {
            s.advance(1.0 / 60.0, token);
            let v = s.value();
            assert!(v.r() >= last.r() && v.r() <= 200);
            assert!(v.g() >= last.g() && v.g() <= 180);
            assert!(v.b() >= last.b() && v.b() <= 160);
            last = v;
        }
        assert!(s.is_settled());
        assert!((last.r() as i32 - 200).abs() <= 2);
    }

    #[test]
    fn velocity_and_position_types_work() {
        let token = MotionScheme::EXPRESSIVE.effect;
        let mut p = SpringState::new(Pos2::new(0.0, 10.0));
        p.set_target(Pos2::new(100.0, 50.0));
        for _ in 0..120 {
            p.advance(1.0 / 60.0, token);
        }
        assert!((p.value.x - 100.0).abs() < 0.1 && (p.value.y - 50.0).abs() < 0.1);
        let mut v = SpringState::new(Vec2::new(0.0, 0.0));
        v.set_target(Vec2::new(6.0, -4.0));
        for _ in 0..120 {
            v.advance(1.0 / 60.0, token);
        }
        assert!((v.value.x - 6.0).abs() < 0.1 && (v.value.y + 4.0).abs() < 0.1);
    }
}
