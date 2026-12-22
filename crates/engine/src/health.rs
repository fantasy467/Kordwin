//! P3-B bridge circuit breaker.
//!
//! `BridgeHealth { Healthy, Degraded, Open }` — consecutive command timeouts
//! or page errors trip the breaker: `Healthy → Degraded → Open`, then after a
//! cooldown it half-opens (one probe allowed) and recovers to `Healthy` on
//! success. Pure logic, no IO; unit-testable offline.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BridgeHealth {
    #[default]
    Healthy,
    /// At least one failure, but the breaker is still closed.
    Degraded,
    /// Tripped: all bridge commands rejected until cooldown elapses.
    Open,
}

#[derive(Clone, Debug)]
pub struct HealthConfig {
    /// Consecutive failures that trip the breaker (task: 3).
    pub trip_after: u32,
    /// Cooldown before half-open probing (task: 30s; tests override).
    pub cooldown: Duration,
}

impl Default for HealthConfig {
    fn default() -> Self {
        Self {
            trip_after: 3,
            cooldown: Duration::from_secs(30),
        }
    }
}

pub struct BridgeHealthTracker {
    cfg: HealthConfig,
    health: BridgeHealth,
    consecutive_failures: u32,
    opened_at: Option<Instant>,
}

impl Default for BridgeHealthTracker {
    fn default() -> Self {
        Self::with_config(HealthConfig::default())
    }
}

impl BridgeHealthTracker {
    pub fn with_config(cfg: HealthConfig) -> Self {
        Self {
            cfg,
            health: BridgeHealth::Healthy,
            consecutive_failures: 0,
            opened_at: None,
        }
    }

    pub fn health(&self) -> BridgeHealth {
        self.health
    }

    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    /// Force the breaker back to Healthy (explicit retry / bridge restart).
    pub fn force_reset(&mut self) {
        self.consecutive_failures = 0;
        self.opened_at = None;
        self.health = BridgeHealth::Healthy;
    }

    /// Record a command success.
    pub fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.opened_at = None;
        self.health = BridgeHealth::Healthy;
    }

    /// Record a command timeout / page error.
    pub fn record_failure(&mut self) {
        self.consecutive_failures += 1;
        if self.consecutive_failures >= self.cfg.trip_after {
            self.health = BridgeHealth::Open;
            self.opened_at = Some(Instant::now());
        } else if self.health == BridgeHealth::Healthy {
            self.health = BridgeHealth::Degraded;
        }
    }

    /// Whether a bridge command may be attempted right now. While `Open`,
    /// commands are rejected until the cooldown elapses; the first command
    /// after cooldown is the half-open probe.
    pub fn can_attempt(&self) -> bool {
        match self.health {
            BridgeHealth::Open => self
                .opened_at
                .map(|t| t.elapsed() >= self.cfg.cooldown)
                .unwrap_or(false),
            _ => true,
        }
    }

    /// Call before dispatching a bridge command. Returns false (and does not
    /// touch counters) while the breaker is open and not yet cooled down.
    pub fn begin_attempt(&mut self) -> bool {
        if !self.can_attempt() {
            return false;
        }
        // Half-open: leaving Open state for a probe; state shows Degraded.
        if self.health == BridgeHealth::Open {
            self.health = BridgeHealth::Degraded;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn fast() -> BridgeHealthTracker {
        BridgeHealthTracker::with_config(HealthConfig {
            trip_after: 3,
            cooldown: Duration::from_millis(50),
        })
    }

    #[test]
    fn healthy_by_default_and_allows_attempts() {
        let mut h = fast();
        assert_eq!(h.health(), BridgeHealth::Healthy);
        assert!(h.begin_attempt());
    }

    #[test]
    fn one_failure_degrades_two_still_degraded() {
        let mut h = fast();
        h.record_failure();
        assert_eq!(h.health(), BridgeHealth::Degraded);
        h.record_failure();
        assert_eq!(h.health(), BridgeHealth::Degraded);
        assert!(h.begin_attempt());
    }

    #[test]
    fn three_failures_trip_open_and_reject() {
        let mut h = fast();
        for _ in 0..3 {
            h.record_failure();
        }
        assert_eq!(h.health(), BridgeHealth::Open);
        assert!(!h.begin_attempt(), "Open rejects commands before cooldown");
        assert!(!h.can_attempt());
    }

    #[test]
    fn success_resets_to_healthy() {
        let mut h = fast();
        h.record_failure();
        h.record_failure();
        h.record_success();
        assert_eq!(h.health(), BridgeHealth::Healthy);
        assert_eq!(h.consecutive_failures(), 0);
    }

    #[test]
    fn cooldown_elapses_then_half_open_probe_recovers() {
        let mut h = fast();
        for _ in 0..3 {
            h.record_failure();
        }
        assert_eq!(h.health(), BridgeHealth::Open);
        std::thread::sleep(Duration::from_millis(60));
        // Half-open probe allowed.
        assert!(h.begin_attempt());
        assert_eq!(h.health(), BridgeHealth::Degraded);
        // Probe success → Healthy.
        h.record_success();
        assert_eq!(h.health(), BridgeHealth::Healthy);
    }

    #[test]
    fn cooldown_probe_failure_reopens() {
        let mut h = fast();
        for _ in 0..3 {
            h.record_failure();
        }
        std::thread::sleep(Duration::from_millis(60));
        assert!(h.begin_attempt()); // half-open
        h.record_failure();
        assert_eq!(
            h.health(),
            BridgeHealth::Open,
            "failed probe reopens breaker"
        );
    }

    #[test]
    fn task_default_is_3_failures_30s() {
        let h = BridgeHealthTracker::default();
        assert_eq!(h.health(), BridgeHealth::Healthy);
        let cfg = HealthConfig::default();
        assert_eq!(cfg.trip_after, 3);
        assert_eq!(cfg.cooldown, Duration::from_secs(30));
    }
}
