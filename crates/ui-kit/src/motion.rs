//! P4-C motion tokens: every animation is a single 0..1 progress scaled by
//! `ThemeState::motion_scale()`. ReducedMotion ⇒ scale 0 ⇒ progress is always 1
//! (the end state is rendered immediately, zero animation frames).

/// Single transition durations (ms). All ≤ 200ms (P4-C design pin).
pub const DUR_PAGE_MS: u32 = 160;
pub const DUR_DRAWER_MS: u32 = 180;
pub const DUR_BAR_MS: u32 = 120;
pub const DUR_TOAST_MS: u32 = 150;
pub const DUR_OVERLAY_MS: u32 = 120;

/// All durations must respect the ≤200ms budget.
pub const ALL_DURATIONS_MS: [u32; 5] = [
    DUR_PAGE_MS,
    DUR_DRAWER_MS,
    DUR_BAR_MS,
    DUR_TOAST_MS,
    DUR_OVERLAY_MS,
];

/// Cubic ease-out on [0,1].
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// Progress 0..1 of an animation that started `elapsed_ms` ago and lasts
/// `dur_ms` (scaled by `motion_scale`). Reduced motion (scale ≤ 0) returns 1.0
/// immediately at elapsed 0 — animations are completely off.
pub fn anim_progress(elapsed_ms: f64, dur_ms: u32, motion_scale: f32) -> f32 {
    if motion_scale <= 0.0 || dur_ms == 0 {
        return 1.0;
    }
    let d = dur_ms as f64 * motion_scale as f64;
    if d <= 0.0 {
        return 1.0;
    }
    ease_out((elapsed_ms / d).clamp(0.0, 1.0) as f32)
}

/// Opacity/alpha ramp: 0 → 1 with progress.
pub fn fade_alpha(elapsed_ms: f64, dur_ms: u32, motion_scale: f32) -> f32 {
    anim_progress(elapsed_ms, dur_ms, motion_scale)
}

/// Decay tail: 1 → 0 (e.g. playback-bar state flash).
pub fn decay(elapsed_ms: f64, dur_ms: u32, motion_scale: f32) -> f32 {
    1.0 - anim_progress(elapsed_ms, dur_ms, motion_scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeState;

    #[test]
    fn all_durations_within_200ms() {
        for d in ALL_DURATIONS_MS {
            assert!(d <= 200, "duration {d}ms exceeds 200ms budget");
            assert!(d > 0);
        }
        println!(
            "MOTION durations_ms={ALL_DURATIONS_MS:?} max={} PASS",
            ALL_DURATIONS_MS.iter().max().unwrap()
        );
    }

    #[test]
    fn reduced_motion_makes_every_animation_instant() {
        let rm = ThemeState {
            reduced_motion: true,
            ..Default::default()
        };
        let scale = rm.motion_scale();
        assert_eq!(scale, 0.0);
        for d in ALL_DURATIONS_MS {
            assert_eq!(anim_progress(0.0, d, scale), 1.0, "elapsed 0 reduced");
            assert_eq!(anim_progress(1.0, d, scale), 1.0);
            assert_eq!(decay(0.0, d, scale), 0.0, "flash off under reduced motion");
        }
        // Normal motion: starts at 0 and reaches 1 at duration.
        let normal = ThemeState::default().motion_scale();
        assert_eq!(normal, 1.0);
        assert_eq!(anim_progress(0.0, DUR_PAGE_MS, normal), 0.0);
        assert_eq!(anim_progress(DUR_PAGE_MS as f64, DUR_PAGE_MS, normal), 1.0);
        let mid = anim_progress((DUR_PAGE_MS as f64) / 2.0, DUR_PAGE_MS, normal);
        assert!(mid > 0.5 && mid < 1.0, "eased midpoint {mid}");
        println!("MOTION reduced_motion=instant normal_mid={mid:.3} PASS");
    }
}
