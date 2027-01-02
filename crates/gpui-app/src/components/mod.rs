//! R14: reusable MD3E component/motion layer (zero business coupling).
//! Analytic damped-oscillator spring specs, wave line math, ripple geometry,
//! lyric highlight easing; the single app-wide loading component lives in
//! `loading_indicator.rs` and is re-exported below.

pub use crate::atoms::cirrus;
pub mod loading_indicator;
pub use cirrus::{
    button_group_deltas, group_button_corner_radii, ripple_clipped_radii, ui_spring,
    ui_switch_frame, GroupPosition, RoundedRadii, SwitchFrame,
};
pub use loading_indicator::MdLoadingIndicator;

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
pub const EXPRESSIVE_SLOW_SPATIAL: SpringSpec = SpringSpec {
    stiffness: 200.0,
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
pub const STANDARD_SLOW_SPATIAL: SpringSpec = SpringSpec {
    stiffness: 300.0,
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
/// Fixed global liked-heart color (#D94A5A) independent of theme accent.
pub const LIKE_RED_HEX: u32 = 0xD94A5A;

/// Like heart bounce scale: 1.0 -> 1.25 -> 1.0 over 320ms (sin-like bump
/// with a slight overshoot settle); reduced motion uses a shortened bump.
pub fn like_bounce_scale(elapsed_ms: f32, reduced_motion: bool) -> f32 {
    let dur = if reduced_motion { 120.0 } else { 320.0 };
    let t = (elapsed_ms / dur).clamp(0.0, 1.0);
    if t >= 1.0 {
        return 1.0;
    }
    // Smooth asymmetric bump: fast rise to 1.25 (~35%), gentle elastic settle.
    let bump = if t < 0.35 {
        let u = t / 0.35;
        1.0 - (1.0 - u) * (1.0 - u)
    } else {
        let u = (t - 0.35) / 0.65;
        (1.0 - u).powi(2) * (1.0 + 0.25 * (u * std::f32::consts::PI).sin())
    };
    let peak = if reduced_motion { 0.08 } else { 0.25 };
    1.0 + peak * bump
}

/// Convex rounded-rectangle polygon in y-down coordinates (CCW in math sense,
/// consistently ordered). Used for pixel-exact ripple clipping.
pub fn rounded_rect_polygon(w: f32, h: f32, r: f32, seg: usize) -> Vec<(f32, f32)> {
    let w = w.max(1.0);
    let h = h.max(1.0);
    let r = r.clamp(0.0, w.min(h) * 0.5);
    if r <= 0.001 {
        return vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
    }
    let mut pts = Vec::with_capacity(seg * 4 + 4);
    let centers = [
        (w - r, r, -std::f32::consts::FRAC_PI_2), // top-right
        (w - r, h - r, 0.0),                      // bottom-right
        (r, h - r, std::f32::consts::FRAC_PI_2),  // bottom-left
        (r, r, std::f32::consts::PI),             // top-left
    ];
    for &(cx, cy, start) in &centers {
        for i in 0..=seg {
            let a = start + std::f32::consts::FRAC_PI_2 * (i as f32 / seg as f32);
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

pub fn circle_polygon(cx: f32, cy: f32, radius: f32, seg: usize) -> Vec<(f32, f32)> {
    let seg = seg.max(12);
    (0..seg)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / seg as f32;
            (cx + radius * a.cos(), cy + radius * a.sin())
        })
        .collect()
}

/// Sutherland-Hodgman intersection of a convex subject polygon with a convex
/// clip polygon (works for either winding; uses signed area).
pub fn clip_convex_polygon(subject: &[(f32, f32)], clip: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if subject.is_empty() || clip.len() < 3 {
        return Vec::new();
    }
    let area: f32 = clip
        .iter()
        .zip(clip.iter().cycle().skip(1))
        .take(clip.len())
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum();
    let orient = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut out = subject.to_vec();
    for i in 0..clip.len() {
        if out.is_empty() {
            break;
        }
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        let edge = (b.0 - a.0, b.1 - a.1);
        let inside =
            |p: (f32, f32)| orient * (edge.0 * (p.1 - a.1) - edge.1 * (p.0 - a.0)) >= -1e-4;
        let mut input = out;
        out = Vec::with_capacity(input.len() + 2);
        let mut s = *input.last().unwrap();
        let mut s_in = inside(s);
        for &e in &input {
            let e_in = inside(e);
            if e_in != s_in {
                let dx = e.0 - s.0;
                let dy = e.1 - s.1;
                let denom = edge.0 * dy - edge.1 * dx;
                if denom.abs() > 1e-6 {
                    let num = edge.0 * (a.1 - s.1) - edge.1 * (a.0 - s.0);
                    let t = (num / denom).clamp(0.0, 1.0);
                    out.push((s.0 + (e.0 - s.0) * t, s.1 + (e.1 - s.1) * t));
                }
            }
            if e_in {
                out.push(e);
            }
            s = e;
            s_in = e_in;
        }
        input.clear();
    }
    out
}

/// Circular ripple centered at `(ox, oy)` clipped exactly to a rounded-rect
/// host contour (w x h, corner radius r). Returns points in host-local space.
pub fn ripple_clipped_polygon(
    w: f32,
    h: f32,
    r: f32,
    ox: f32,
    oy: f32,
    radius: f32,
) -> Vec<(f32, f32)> {
    let host = rounded_rect_polygon(w, h, r, 8);
    let circle = circle_polygon(ox, oy, radius.max(0.1), 48);
    clip_convex_polygon(&circle, &host)
}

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
pub fn play_radius(_playing: bool, progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    20.0 * (1.0 - p) + 12.0 * p
}

/// Lyrics current line interpolation: opacity .42->1, size 18->24.
pub fn lyric_highlight(progress: f32) -> (f32, f32) {
    let p = progress.clamp(0.0, 1.0);
    (0.42 + 0.58 * p, 18.0 + 6.0 * p)
}

/// NavigationRail.qml width: 96 collapsed <-> 272 expanded (Cirrus shell
/// minimumExpandedWidth = 272).
pub fn rail_width(expanded_progress: f32) -> f32 {
    96.0 + (272.0 - 96.0) * expanded_progress.clamp(0.0, 1.0)
}

/// Queue popover slide (R16): opacity 0..1 + x offset +340 -> 0 (legacy R14).
pub fn queue_offset_x(progress: f32) -> f32 {
    340.0 * (1.0 - progress.clamp(0.0, 1.0))
}
/// R16 queue popover: y +24px -> 0, scale 0.96 -> 1.0.
pub fn queue_offset_y(progress: f32) -> f32 {
    24.0 * (1.0 - progress.clamp(0.0, 1.0))
}
pub fn queue_scale(progress: f32) -> f32 {
    0.96 + 0.04 * progress.clamp(0.0, 1.0)
}
/// Continuous sine wave sample: amplitude 3px when playing, flattened to 0 as
/// `amp_progress` -> 0. Wavelength 32px, travels 32px/s. Rendered as an
/// antialiased continuous path (never bars).
/// R18 WaveLine split rule: the played LEFT side is a continuous sine wave;
/// the unplayed RIGHT side is strictly flat at the vertical centre.
pub fn wave_side_y(x: f32, width: f32, played_px: f32, t_secs: f32, amp_progress: f32) -> f32 {
    let played = played_px.clamp(0.0, 1.0);
    if played <= 0.0 {
        return 0.0;
    }
    if played >= 1.0 || x <= width * played + 0.001 {
        wave_y(x, width, t_secs, amp_progress)
    } else {
        0.0
    }
}

pub fn wave_y(x: f32, width: f32, t_secs: f32, amp_progress: f32) -> f32 {
    let _ = width;
    WAVE_AMPLITUDE
        * amp_progress.clamp(0.0, 1.0)
        * ((x / WAVE_WAVELENGTH) * std::f32::consts::TAU
            - t_secs * WAVE_SPEED_PX_S / WAVE_WAVELENGTH * std::f32::consts::TAU)
            .sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_specs_are_wired_to_analytic_parameters() {
        let presets = [
            ("ExpressiveFastSpatial", EXPRESSIVE_FAST_SPATIAL, 800.0, 0.6),
            (
                "ExpressiveDefaultSpatial",
                EXPRESSIVE_DEFAULT_SPATIAL,
                380.0,
                0.8,
            ),
            ("ExpressiveSlowSpatial", EXPRESSIVE_SLOW_SPATIAL, 200.0, 0.8),
            ("StandardFastSpatial", STANDARD_FAST_SPATIAL, 1400.0, 0.9),
            (
                "StandardDefaultSpatial",
                STANDARD_DEFAULT_SPATIAL,
                700.0,
                0.9,
            ),
            ("StandardSlowSpatial", STANDARD_SLOW_SPATIAL, 300.0, 0.9),
            ("FastEffects", FAST_EFFECTS, 3800.0, 1.0),
            ("DefaultEffects", DEFAULT_EFFECTS, 1600.0, 1.0),
            ("SlowEffects", SLOW_EFFECTS, 800.0, 1.0),
        ];
        assert_eq!(presets.len(), 9);
        for (name, spec, stiffness, damping) in presets {
            assert_eq!(spec.stiffness, stiffness, "{name} stiffness");
            assert_eq!(spec.damping, damping, "{name} damping");
        }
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
        assert!((rail_width(0.0) - 96.0).abs() < 1e-6);
        assert!((rail_width(1.0) - 272.0).abs() < 1e-6);
        assert!((queue_offset_x(0.0) - 340.0).abs() < 1e-6);
        assert!((queue_offset_x(1.0) - 0.0).abs() < 1e-6);
        assert!((queue_offset_y(0.0) - 24.0).abs() < 1e-6);
        assert!((queue_scale(0.0) - 0.96).abs() < 1e-5);
        assert!((queue_scale(1.0) - 1.0).abs() < 1e-5);
        assert!(wave_y(0.0, 100.0, 0.1, 0.0).abs() < 1e-6);
        assert!(wave_y(0.0, 100.0, 0.1, 1.0).abs() <= 3.0001);
        let (op, sz) = lyric_highlight(0.0);
        assert!((op - 0.42).abs() < 1e-5 && (sz - 18.0).abs() < 1e-5);
        // R18 ripple clipping: circle must never escape host rounded corners.
        let pts = ripple_clipped_polygon(42.0, 24.0, 12.0, 21.0, 12.0, 80.0);
        assert!(!pts.is_empty());
        for (x, y) in pts {
            assert!((-0.01..=42.01).contains(&x));
            assert!((-0.01..=24.01).contains(&y));
            // Every point must be inside the capsule: x=0..42, y=0..24; corner
            // clips mean points near x=0 must stay near y=12 (not square corner).
            if x < 12.0 && y < 12.0 {
                let dx = x - 12.0;
                let dy = y - 12.0;
                assert!(dx * dx + dy * dy <= 12.05 * 12.05);
            }
        }
        assert!((like_bounce_scale(0.0, false) - 1.0).abs() < 1e-5);
        assert!(like_bounce_scale(112.0, false) > 1.20);
        assert!((like_bounce_scale(400.0, false) - 1.0).abs() < 1e-5);
        let (op2, sz2) = lyric_highlight(1.0);
        assert!((op2 - 1.0).abs() < 1e-5 && (sz2 - 24.0).abs() < 1e-5);
    }
    #[test]
    fn r18_wave_left_sine_right_straight_and_paused_flat() {
        let w = 420.0f32;
        let split = 0.4f32;
        let mut left_nonzero = false;
        for i in 0..=w as usize / 2 {
            let x = i as f32 * 2.0;
            let y = wave_side_y(x, w, split, 0.37, 1.0);
            if x < w * split - 1.0 {
                if y.abs() > 0.05 {
                    left_nonzero = true;
                }
            } else if x > w * split + 1.0 {
                assert_eq!(y, 0.0, "right/unplayed side must be a flat line (x={x})");
            }
        }
        assert!(
            left_nonzero,
            "left/played side must contain visible sine wave"
        );
        // Paused: amplitude progress 0 collapses BOTH sides to a straight line.
        for i in 0..=w as usize / 2 {
            let x = i as f32 * 2.0;
            assert_eq!(wave_side_y(x, w, split, 0.37, 0.0), 0.0);
        }
        // Zero progress: whole track flat; full progress: whole track waves.
        for i in 0..=20 {
            let x = i as f32 * 10.0;
            assert_eq!(wave_side_y(x, w, 0.0, 0.37, 1.0), 0.0);
        }
        eprintln!(
            "R18_WAVE_MATH_ASSERT left_sine=true right_straight=true paused_flat=true zero_flat=true ok=true"
        );
    }
}
