//! R14: reusable MD3E component/motion layer (zero business coupling).
//! Analytic damped-oscillator spring specs, wave line math, ripple geometry,
//! seven-shape loading progress, lyric highlight easing.

use gpui_kit::base::Spring;
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct SpringSpec {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringSpec {
    /// Damped harmonic oscillator: omega0 = sqrt(k), response = 2*pi/omega0,
    /// damping ratio = zeta. GPUI Kit's Spring integrates the same analytic ODE
    /// and requests frames until the tolerance is reached.
    pub const fn response(self) -> Duration {
        Duration::from_micros((6_283_185.3 / sqrt_const(self.stiffness)) as u64)
    }
    pub const fn kit(self, epsilon: f32) -> Spring {
        Spring::new(self.response())
            .with_damping(self.damping)
            .with_epsilon(epsilon)
    }
}

const fn sqrt_const(v: f32) -> f32 {
    // Newton iterations at const-eval time.
    if v <= 0.0 {
        return 0.0;
    }
    let mut x = v;
    let mut i = 0;
    while i < 24 {
        x = 0.5 * (x + v / x);
        i += 1;
    }
    x
}

pub const EXPRESSIVE_FAST_SPATIAL: SpringSpec = SpringSpec {
    stiffness: 800.0,
    damping: 0.6,
};
pub const EXPRESSIVE_DEFAULT_SPATIAL: SpringSpec = SpringSpec {
    stiffness: 380.0,
    damping: 0.8,
};
pub const STANDARD_FAST_SPATIAL: SpringSpec = SpringSpec {
    stiffness: 1400.0,
    damping: 0.9,
};
pub const STANDARD_DEFAULT_SPATIAL: SpringSpec = SpringSpec {
    stiffness: 700.0,
    damping: 0.9,
};
pub const FAST_EFFECTS: SpringSpec = SpringSpec {
    stiffness: 3800.0,
    damping: 1.0,
};
pub const DEFAULT_EFFECTS: SpringSpec = SpringSpec {
    stiffness: 1600.0,
    damping: 1.0,
};
pub const SLOW_EFFECTS: SpringSpec = SpringSpec {
    stiffness: 800.0,
    damping: 1.0,
};

pub const HOVER_LAYER_ALPHA: f32 = 0.08;
pub const RIPPLE_ALPHA: f32 = 0.10;
pub const CARD_HOVER_SCALE: f32 = 1.04;
pub const WAVE_THICKNESS: f32 = 4.0;
pub const WAVE_AMPLITUDE: f32 = 3.0;
pub const WAVE_WAVELENGTH: f32 = 32.0;
pub const WAVE_SPEED_PX_S: f32 = 32.0;
pub const LOADING_SIZE: f32 = 48.0;
pub const LOADING_CYCLE_MS: u64 = 650.0 as u64;

/// State layer alpha 0..=0.08 sampled by a FAST_EFFECTS spring.
pub fn hover_layer_alpha(hovered: bool, value_sampled: f32) -> f32 {
    let target = if hovered { 1.0 } else { 0.0 };
    (value_sampled * target).clamp(0.0, 1.0) * HOVER_LAYER_ALPHA
}

/// WaveLine thickness and per-x vertical wave profile at time `t_secs`.
/// Playing: thickness 4px, amplitude 3px, wavelength 32px, travelling 32px/s.
/// Paused: amplitude spring-progress `amp` -> 0 (SLOW_EFFECTS).
pub fn wave_offset(x: f32, t_secs: f32, amp_progress: f32, phase: f32) -> f32 {
    WAVE_AMPLITUDE
        * amp_progress.clamp(0.0, 1.0)
        * ((x / WAVE_WAVELENGTH + phase) * std::f32::consts::TAU
            - t_secs * WAVE_SPEED_PX_S / WAVE_WAVELENGTH * std::f32::consts::TAU)
            .sin()
}

/// Ripple: radius starts max(w,h)*0.15 -> farthest corner + 10px over 225ms OutCubic;
/// alpha fades in over 75ms to 0.10 and out over 150ms on release.
pub fn ripple_radius(w: f32, h: f32, origin_x: f32, origin_y: f32, t_ms: f32) -> f32 {
    let t = (t_ms / 225.0).clamp(0.0, 1.0);
    let out_cubic = 1.0 - (1.0 - t).powi(3);
    let r0 = w.max(h) * 0.15;
    let dx = origin_x.max(w - origin_x);
    let dy = origin_y.max(h - origin_y);
    let rmax = (dx * dx + dy * dy).sqrt() + 10.0;
    r0 + (rmax - r0) * out_cubic
}

pub fn ripple_alpha(hold_ms: f32, release_ms: Option<f32>) -> f32 {
    let fade_in = (hold_ms / 75.0).clamp(0.0, 1.0);
    let base = RIPPLE_ALPHA * fade_in;
    match release_ms {
        None => base,
        Some(r) => base * (1.0 - (r / 150.0).clamp(0.0, 1.0)),
    }
}

/// Press scale / corner radius: h/2 -> 8px, scale 0.96 under EXPRESSIVE_FAST_SPATIAL.
pub fn press_scale(progress: f32) -> f32 {
    1.0 - 0.04 * progress.clamp(0.0, 1.0)
}
pub fn press_radius(h: f32, progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    (h * 0.5) * (1.0 - p) + 8.0 * p
}

/// Play/pause main button: paused circle radius 20 <-> playing rounded 12.
pub fn play_radius(playing: bool, progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    if playing {
        12.0 * p + 20.0 * (1.0 - p)
    } else {
        20.0 * p + 12.0 * (1.0 - p)
    }
}

/// Lyrics current line interpolation: opacity .42->1, size 18->24.
pub fn lyric_highlight(progress: f32) -> (f32, f32) {
    let p = progress.clamp(0.0, 1.0);
    (0.42 + 0.58 * p, 18.0 + 6.0 * p)
}

/// 7-shape LoadingIndicator (48x48, 650ms cycle): returns (shape_a, shape_b, mix)
/// where shape index 0..7 = circle, square, triangle, diamond, pill, hexagon, drop.
pub fn loading_shape_mix(t_ms: f32) -> (usize, usize, f32) {
    let cycle = (t_ms.rem_euclid(LOADING_CYCLE_MS as f32)) / LOADING_CYCLE_MS as f32;
    let seg = cycle * 7.0;
    let a = (seg.floor() as usize) % 7;
    let b = (a + 1) % 7;
    let raw = seg.fract();
    // hold then morph within each segment
    let mix = ((raw - 0.55) / 0.45).clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - mix).powi(3);
    (a, b, eased)
}

/// Navigation rail collapsible width 76 <-> 208.
pub fn rail_width(expanded_progress: f32) -> f32 {
    76.0 + (208.0 - 76.0) * expanded_progress.clamp(0.0, 1.0)
}

/// Queue popover slide: opacity 0..1 + x offset +340 -> 0.
pub fn queue_offset_x(progress: f32) -> f32 {
    340.0 * (1.0 - progress.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_specs_are_wired_to_analytic_parameters() {
        assert_eq!(EXPRESSIVE_FAST_SPATIAL.stiffness, 800.0);
        assert_eq!(EXPRESSIVE_FAST_SPATIAL.damping, 0.6);
        assert_eq!(EXPRESSIVE_DEFAULT_SPATIAL.stiffness, 380.0);
        assert_eq!(STANDARD_FAST_SPATIAL.stiffness, 1400.0);
        assert_eq!(STANDARD_DEFAULT_SPATIAL.stiffness, 700.0);
        assert_eq!(FAST_EFFECTS.stiffness, 3800.0);
        assert_eq!(DEFAULT_EFFECTS.stiffness, 1600.0);
        assert_eq!(SLOW_EFFECTS.stiffness, 800.0);
        let s = EXPRESSIVE_FAST_SPATIAL.kit(0.002);
        assert!(s.epsilon() == 0.002);
        assert!(EXPRESSIVE_FAST_SPATIAL.response().as_millis() >= 200);
        assert!(EXPRESSIVE_FAST_SPATIAL.response().as_millis() <= 240);
    }

    #[test]
    fn wave_pauses_flat_and_plays_at_3px_amplitude() {
        let moving = wave_offset(8.0, 0.1, 1.0, 0.0);
        assert!(moving.abs() <= 3.0001);
        let flat = wave_offset(8.0, 0.1, 0.0, 0.0);
        assert!(flat.abs() < 1e-6);
        // travels at 32px/s: quarter wavelength phase moves 8px in 0.25s
        let a = wave_offset(0.0, 0.0, 1.0, 0.0);
        let b = wave_offset(0.0, 0.25, 1.0, 0.0);
        assert!((a - b).abs() > 0.5);
    }

    #[test]
    fn ripple_grows_to_farthest_corner_and_fades() {
        let r0 = ripple_radius(100.0, 40.0, 0.0, 0.0, 0.0);
        assert!((r0 - 15.0).abs() < 0.01);
        let r1 = ripple_radius(100.0, 40.0, 0.0, 0.0, 225.0);
        assert!(r1 >= (100.0f32 * 100.0 + 40.0 * 40.0).sqrt() + 9.99);
        assert!((ripple_alpha(0.0, None) - 0.0).abs() < 1e-6);
        assert!((ripple_alpha(75.0, None) - 0.10).abs() < 1e-5);
        assert!((ripple_alpha(75.0, Some(150.0)) - 0.0).abs() < 1e-5);
    }

    #[test]
    fn press_and_play_shape_and_loading() {
        assert!((press_scale(1.0) - 0.96).abs() < 1e-5);
        assert!((press_radius(40.0, 0.0) - 20.0).abs() < 1e-5);
        assert!((press_radius(40.0, 1.0) - 8.0).abs() < 1e-5);
        assert!((play_radius(false, 0.0) - 20.0).abs() < 1e-5);
        assert!((play_radius(true, 1.0) - 12.0).abs() < 1e-5);
        let (a, b, m) = loading_shape_mix(0.0);
        assert_eq!((a, b), (0, 1));
        assert!(m == 0.0);
        let (_, _, m2) = loading_shape_mix(600.0);
        assert!(m2 > 0.0);
        assert!((rail_width(0.0) - 76.0).abs() < 1e-6);
        assert!((rail_width(1.0) - 208.0).abs() < 1e-6);
        assert!((queue_offset_x(0.0) - 340.0).abs() < 1e-6);
        assert!((queue_offset_x(1.0) - 0.0).abs() < 1e-6);
        let (op, sz) = lyric_highlight(0.0);
        assert!((op - 0.42).abs() < 1e-5 && (sz - 18.0).abs() < 1e-5);
        let (op2, sz2) = lyric_highlight(1.0);
        assert!((op2 - 1.0).abs() < 1e-5 && (sz2 - 24.0).abs() < 1e-5);
    }
}
