//! P3-H playback performance instrumentation: `t_first_audio_ms`,
//! `t_track_switch_ms`, `t_buffer_ms` samples + operational counters, with
//! median/p95 reporting. All timings collected on the Linux stand-in口径 in
//! this round (native resolver fails → bridge fallback); real-device numbers
//! are a G2 item.

use std::time::Instant;

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = s.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

fn p95(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = s.len();
    if n == 0 {
        return 0.0;
    }
    let k = ((n - 1) as f64 * 0.95).round() as usize;
    s[k.min(n - 1)]
}

/// Timing + counter collector wired into `PlayerController`.
#[derive(Default)]
pub struct PerfMarks {
    /// Play op → first Playing event.
    first_audio_ms: Vec<f64>,
    /// Next/Prev op → next Playing event (track switch latency).
    track_switch_ms: Vec<f64>,
    /// Load op → Playing event (includes the 2s pre-buffer gate on native).
    buffer_ms: Vec<f64>,
    /// Bridge command timeouts surfaced from the bridge child (3s cap).
    pub bridge_cmd_timeout_count: u64,
    /// Native channel attempts (from `DualChannel`).
    pub native_attempt_count: u64,
    /// Fallback switches (from `DualChannel`).
    pub fallback_count: u64,
    // pending timers
    t_play: Option<Instant>,
    t_switch: Option<Instant>,
    t_load: Option<Instant>,
}

impl PerfMarks {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark the start of a Play op (queue entry point of a NEW play action).
    pub fn mark_play(&mut self) {
        self.t_play = Some(Instant::now());
    }

    /// Mark the start of a Next/Prev op.
    pub fn mark_switch(&mut self) {
        self.t_switch = Some(Instant::now());
    }

    /// Mark the start of a load-bearing op (Enqueue+Play / Track switch).
    pub fn mark_load(&mut self) {
        self.t_load = Some(Instant::now());
    }

    /// Close the open timers on a Playing event (first audio / switch done /
    /// buffering finished). Idempotent per sample.
    pub fn on_playing(&mut self) {
        if let Some(t) = self.t_play.take() {
            self.first_audio_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        if let Some(t) = self.t_switch.take() {
            self.track_switch_ms
                .push(t.elapsed().as_secs_f64() * 1000.0);
        }
        if let Some(t) = self.t_load.take() {
            self.buffer_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }

    pub fn sample_count(&self) -> usize {
        self.first_audio_ms.len()
    }

    /// Full report (median/p95 over the collected stand-in samples).
    pub fn report(&self) -> PerfReport {
        PerfReport {
            first_audio_median_ms: median(&self.first_audio_ms),
            first_audio_p95_ms: p95(&self.first_audio_ms),
            track_switch_median_ms: median(&self.track_switch_ms),
            track_switch_p95_ms: p95(&self.track_switch_ms),
            buffer_median_ms: median(&self.buffer_ms),
            buffer_p95_ms: p95(&self.buffer_ms),
            bridge_cmd_timeout_count: self.bridge_cmd_timeout_count,
            native_attempt_count: self.native_attempt_count,
            fallback_count: self.fallback_count,
            samples: self.first_audio_ms.len(),
            first_audio_raw_ms: self.first_audio_ms.clone(),
            track_switch_raw_ms: self.track_switch_ms.clone(),
            buffer_raw_ms: self.buffer_ms.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PerfReport {
    pub first_audio_median_ms: f64,
    pub first_audio_p95_ms: f64,
    pub track_switch_median_ms: f64,
    pub track_switch_p95_ms: f64,
    pub buffer_median_ms: f64,
    pub buffer_p95_ms: f64,
    pub bridge_cmd_timeout_count: u64,
    pub native_attempt_count: u64,
    pub fallback_count: u64,
    pub samples: usize,
    pub first_audio_raw_ms: Vec<f64>,
    pub track_switch_raw_ms: Vec<f64>,
    pub buffer_raw_ms: Vec<f64>,
}

impl PerfReport {
    /// Compact console block (Linux stand-in口径 label required by D21).
    pub fn print(&self) {
        println!("PERF (Linux stand-in口径: native resolver fails → fixture bridge)");
        println!(
            "  t_first_audio_ms  n={:>2} median={:.1} p95={:.1} raw={:?}",
            self.samples,
            self.first_audio_median_ms,
            self.first_audio_p95_ms,
            self.first_audio_raw_ms
                .iter()
                .map(|v| v.round())
                .collect::<Vec<_>>()
        );
        println!(
            "  t_track_switch_ms n={:>2} median={:.1} p95={:.1} raw={:?}",
            self.track_switch_raw_ms.len(),
            self.track_switch_median_ms,
            self.track_switch_p95_ms,
            self.track_switch_raw_ms
                .iter()
                .map(|v| v.round())
                .collect::<Vec<_>>()
        );
        println!(
            "  t_buffer_ms       n={:>2} median={:.1} p95={:.1} raw={:?}",
            self.buffer_raw_ms.len(),
            self.buffer_median_ms,
            self.buffer_p95_ms,
            self.buffer_raw_ms
                .iter()
                .map(|v| v.round())
                .collect::<Vec<_>>()
        );
        println!(
            "  counters bridge_timeouts={} native_attempts={} fallbacks={}",
            self.bridge_cmd_timeout_count, self.native_attempt_count, self.fallback_count
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_and_p95_computations() {
        let mut m = PerfMarks::new();
        // 10 samples: 100..190 (Play → Playing closed each round).
        for i in 0..10u64 {
            m.mark_play();
            // Synthesize elapsed by pushing directly via a Playing round-trip.
            m.first_audio_ms.push(100.0 + i as f64 * 10.0);
        }
        let r = m.report();
        assert_eq!(r.samples, 10);
        assert_eq!(r.first_audio_median_ms, 145.0);
        // p95 over [100..190] sorted: index (9*0.95).round()=9 → 190.
        assert_eq!(r.first_audio_p95_ms, 190.0);
        println!(
            "PERF stats=PASS median={} p95={}",
            r.first_audio_median_ms, r.first_audio_p95_ms
        );
    }

    #[test]
    fn timers_close_on_playing_and_are_idempotent() {
        let mut m = PerfMarks::new();
        m.mark_play();
        m.mark_switch();
        m.mark_load();
        m.on_playing();
        // Second Playing with no open timers must not add samples.
        let n = m.sample_count();
        m.on_playing();
        assert_eq!(m.sample_count(), n, "idempotent per sample");
        assert!(m.report().first_audio_median_ms > 0.0);
        println!("PERF timers=PASS");
    }
}
