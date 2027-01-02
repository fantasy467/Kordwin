//! 2 s pre-buffer start threshold (P3 design pin): playback may only start
//! once at least `threshold_secs` of audio has been decoded/buffered.

/// Tracks buffered seconds against a start threshold.
#[derive(Debug)]
pub struct Prebuffer {
    threshold_secs: f64,
    buffered_secs: f64,
    ready: bool,
}

impl Prebuffer {
    pub fn new(threshold_secs: f64) -> Self {
        Self {
            threshold_secs,
            buffered_secs: 0.0,
            ready: false,
        }
    }

    pub fn with_default() -> Self {
        Self::new(2.0)
    }

    /// Report newly buffered seconds; flips `ready` once the threshold is met.
    pub fn push(&mut self, secs: f64) {
        self.buffered_secs += secs.max(0.0);
        if !self.ready && self.buffered_secs >= self.threshold_secs {
            self.ready = true;
        }
    }

    /// Whether playback may start (threshold met).
    pub fn ready(&self) -> bool {
        self.ready
    }

    pub fn buffered_secs(&self) -> f64 {
        self.buffered_secs
    }

    /// Seek resets the buffer (must re-prebuffer).
    pub fn reset(&mut self) {
        self.buffered_secs = 0.0;
        self.ready = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_only_after_2s() {
        let mut p = Prebuffer::with_default();
        assert!(!p.ready());
        p.push(1.0);
        assert!(!p.ready());
        p.push(0.9);
        assert!(!p.ready(), "1.9s < 2s threshold");
        p.push(0.1);
        assert!(p.ready(), "2.0s meets threshold");
        assert!((p.buffered_secs() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn seek_resets() {
        let mut p = Prebuffer::with_default();
        p.push(3.0);
        assert!(p.ready());
        p.reset();
        assert!(!p.ready());
        assert!((p.buffered_secs() - 0.0).abs() < 1e-9);
    }
}
