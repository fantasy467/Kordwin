//! 150 ms fade-in/out sample processing (P3 design pin).

/// Apply a linear fade-in over `fade_frames` frames (stereo interleaved).
/// Frame `i < fade_frames` is scaled by `i / fade_frames`.
pub fn fade_in(samples: &mut [f32], fade_frames: usize) {
    let n = fade_frames.max(1);
    for f in 0..n {
        let gain = f as f32 / n as f32;
        for s in samples[f * 2..(f + 1) * 2].iter_mut() {
            *s *= gain;
        }
    }
}

/// Apply a linear fade-out over the last `fade_frames` frames.
/// The final frame reaches 0.
pub fn fade_out(samples: &mut [f32], fade_frames: usize) {
    let len = samples.len() / 2;
    let n = fade_frames.min(len).max(1);
    for i in 0..n {
        let frame = len - n + i;
        let gain = (n - 1 - i) as f32 / n as f32;
        for s in samples[frame * 2..(frame + 1) * 2].iter_mut() {
            *s *= gain;
        }
    }
}

/// Convert milliseconds to frame count at a sample rate (stereo interleaved
/// uses frames, not samples).
pub fn fade_ms_to_frames(sample_rate: u32, ms: u32) -> usize {
    (sample_rate as u64 * ms as u64 / 1000) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: usize = 44100;
    const FADE_150MS: usize = 150 * SR / 1000; // 6615 frames

    #[test]
    fn fade_in_ramps_from_zero() {
        let mut v = vec![1.0f32; FADE_150MS * 2 * 2];
        fade_in(&mut v, FADE_150MS);
        assert!(v[0].abs() < 1e-4, "first sample ~0, got {}", v[0]);
        assert!((v[2] - 1.0 / FADE_150MS as f32).abs() < 1e-3);
        // After the fade window, samples are untouched (1.0).
        assert!((v[(FADE_150MS + 10) * 2] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn fade_out_ramps_to_zero() {
        let mut v = vec![1.0f32; FADE_150MS * 2 * 2];
        fade_out(&mut v, FADE_150MS);
        let last = v[v.len() - 1];
        assert!(last.abs() < 1e-4, "last sample ~0, got {last}");
        assert!((v[0] - 1.0).abs() < 1e-4, "first sample untouched");
    }

    #[test]
    fn fade_window_matches_150ms() {
        assert_eq!(FADE_150MS, 6615, "150ms at 44.1kHz = 6615 frames");
    }
}
