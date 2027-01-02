//! P3-E dual-channel player (D21-4 stand-in acceptance):
//! native-first, automatic fallback to the bridge, per-channel circuit
//! breakers (reuse `BridgeHealthTracker`), and switch counters.
//!
//! `DualChannel` implements `PlayerBackend`, so `PlayerController` keeps the
//! queue/state machine untouched during a switch (queue & UI unchanged — the
//! fallback happens inside `load`/`play`, emitting the same event sequence).
//!
//! Acceptance口径: local fixture streams / MockBackend — the ≤400ms interrupt
//! / ≤300ms alignment numbers recorded here are STAND-IN numbers, not real
//! device results (real playback stays in G2/backlog per D21-3).

use crate::backend::{BackendError, BackendKind, PlayerBackend};
use crate::health::{BridgeHealth, BridgeHealthTracker, HealthConfig};
use crate::queue::{PlayerEvent, QueueState, TrackRef};

/// Which channel is currently serving playback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    Native,
    Bridge,
}

/// Dual-channel backend: native preferred, bridge fallback.
pub struct DualChannel {
    native: Box<dyn PlayerBackend>,
    bridge: Box<dyn PlayerBackend>,
    native_health: BridgeHealthTracker,
    bridge_health: BridgeHealthTracker,
    native_attempts: u64,
    fallback_count: u64,
    active: ChannelKind,
    /// Position captured when the native channel failed mid-track, restored on
    /// the bridge after load (≤300ms alignment, stand-in口径).
    last_native_pos: Option<f64>,
    /// Pending Error message when BOTH channels are unavailable.
    pending_error: Option<String>,
    /// Track the native channel was last asked to load (async-fallback anchor).
    current_track: Option<TrackRef>,
    /// Whether playback was running on the native channel (resume on switch).
    native_was_playing: bool,
}

impl std::fmt::Debug for DualChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DualChannel")
            .field("active", &self.active)
            .field("native_attempts", &self.native_attempts)
            .field("fallback_count", &self.fallback_count)
            .field("native_health", &self.native_health.health())
            .field("bridge_health", &self.bridge_health.health())
            .finish()
    }
}

impl DualChannel {
    /// Build with defaults (3 failures → Open, 30s cooldown).
    pub fn new(native: Box<dyn PlayerBackend>, bridge: Box<dyn PlayerBackend>) -> Self {
        Self::with_configs(
            native,
            bridge,
            HealthConfig::default(),
            HealthConfig::default(),
        )
    }

    pub fn with_configs(
        native: Box<dyn PlayerBackend>,
        bridge: Box<dyn PlayerBackend>,
        native_cfg: HealthConfig,
        bridge_cfg: HealthConfig,
    ) -> Self {
        Self {
            native,
            bridge,
            native_health: BridgeHealthTracker::with_config(native_cfg),
            bridge_health: BridgeHealthTracker::with_config(bridge_cfg),
            native_attempts: 0,
            fallback_count: 0,
            active: ChannelKind::Native,
            last_native_pos: None,
            pending_error: None,
            current_track: None,
            native_was_playing: false,
        }
    }

    pub fn active_channel(&self) -> ChannelKind {
        self.active
    }

    pub fn native_attempt_count(&self) -> u64 {
        self.native_attempts
    }

    pub fn fallback_count(&self) -> u64 {
        self.fallback_count
    }

    pub fn native_health(&self) -> BridgeHealth {
        self.native_health.health()
    }

    pub fn bridge_health(&self) -> BridgeHealth {
        self.bridge_health.health()
    }

    /// Prefer the native channel when its breaker allows; while `Open` the
    /// first command after the cooldown is the half-open probe.
    fn native_preferred(&mut self) -> bool {
        self.native_health.begin_attempt()
    }

    /// Try the native channel; on failure fall back to the bridge. Returns the
    /// backend error only when BOTH channels fail (Error UI surface).
    fn load_with_fallback(&mut self, track: &TrackRef) -> Result<(), String> {
        self.pending_error = None;
        // Native attempt (counted even when the breaker short-circuits it? No —
        // only real attempts count; an Open breaker means "not attempted").
        if self.native_preferred() {
            self.native_attempts += 1;
            match self.native.load(track) {
                Ok(()) => {
                    self.native_health.record_success();
                    self.active = ChannelKind::Native;
                    self.last_native_pos = None;
                    return Ok(());
                }
                Err(e) => {
                    self.native_health.record_failure();
                    self.last_native_pos = self.native.position();
                    log::warn!(
                        "native load failed → bridge fallback (failures={})",
                        self.native_health.consecutive_failures()
                    );
                    let _ = e;
                }
            }
        }
        self.fallback_count += 1;
        // Bridge is Open → Error UI, no attempt.
        if self.bridge_health.health() == BridgeHealth::Open {
            self.active = ChannelKind::Native; // no channel serving; UI shows error
            let msg = "播放通道不可用（原生失败，兜底通道熔断中）".to_string();
            self.pending_error = Some(msg.clone());
            return Err(msg);
        }
        match self.bridge.load(track) {
            Ok(()) => {
                self.active = ChannelKind::Bridge;
                self.bridge_health.record_success();
                // Position alignment on switch (≤300ms, stand-in口径): resume
                // where the native channel died.
                if let Some(pos) = self.last_native_pos.take() {
                    if pos > 0.3 {
                        let _ = self.bridge.seek(pos);
                    }
                }
                Ok(())
            }
            Err(e) => {
                self.bridge_health.record_failure();
                self.active = ChannelKind::Native;
                let msg = format!("播放通道不可用：兜底通道失败（{e}）");
                self.pending_error = Some(msg.clone());
                Err(msg)
            }
        }
    }

    /// Async takeover (native decoder thread died mid-play): load the SAME
    /// track on the bridge, resume at the captured position, keep playing.
    /// Returns Err(message) only when the bridge cannot serve either.
    fn take_over_by_bridge(&mut self, _reason: String) -> Result<Vec<PlayerEvent>, String> {
        self.fallback_count += 1;
        if self.bridge_health.health() == BridgeHealth::Open {
            self.active = ChannelKind::Native;
            return Err("播放通道不可用（原生失败，兜底通道熔断中）".to_string());
        }
        let Some(track) = self.current_track.clone() else {
            return Err("原生播放失败且无可回落曲目".to_string());
        };
        match self.bridge.load(&track) {
            Ok(()) => {
                self.active = ChannelKind::Bridge;
                self.bridge_health.record_success();
                if let Some(pos) = self.last_native_pos.take() {
                    if pos > 0.3 {
                        let _ = self.bridge.seek(pos);
                    }
                }
                let mut handoff = Vec::new();
                if self.native_was_playing {
                    let _ = self.bridge.play();
                    // Tell the controller the new channel is audible (queue
                    // Loading→Playing) — same event the native would have sent.
                    handoff.push(PlayerEvent::Playing);
                }
                Ok(handoff)
            }
            Err(e) => {
                self.bridge_health.record_failure();
                self.active = ChannelKind::Native;
                Err(format!("播放通道不可用：兜底通道失败（{e}）"))
            }
        }
    }

    /// Forward a control op to the active channel; a native-side failure here
    /// (mid-playback) also routes to the bridge.
    fn control_with_fallback(
        &mut self,
        op: &str,
        native_f: impl FnOnce(&mut Box<dyn PlayerBackend>) -> Result<(), BackendError>,
        bridge_f: impl FnOnce(&mut Box<dyn PlayerBackend>) -> Result<(), BackendError>,
    ) -> Result<(), BackendError> {
        if self.active == ChannelKind::Native && self.native_preferred() {
            if native_f(&mut self.native).is_ok() {
                return Ok(());
            }
            self.native_health.record_failure();
            self.fallback_count += 1;
            self.active = ChannelKind::Bridge;
        }
        if self.bridge_health.health() == BridgeHealth::Open {
            return Err(BackendError(format!("{op}: bridge circuit open")));
        }
        bridge_f(&mut self.bridge)
    }
}

impl PlayerBackend for DualChannel {
    fn kind(&self) -> BackendKind {
        match self.active {
            ChannelKind::Native => BackendKind::Native,
            ChannelKind::Bridge => BackendKind::Bridge,
        }
    }

    fn load(&mut self, track: &TrackRef) -> Result<(), BackendError> {
        self.current_track = Some(track.clone());
        self.native_was_playing = false;
        self.load_with_fallback(track).map_err(BackendError)
    }

    fn play(&mut self) -> Result<(), BackendError> {
        // Remember playback intent so an ASYNC native death resumes on the
        // bridge (position-aligned hand-off).
        self.native_was_playing = true;
        // On a mid-playback native→bridge switch, control_with_fallback
        // forwards the op to the now-active bridge — one call covers both.
        self.control_with_fallback("play", |b| b.play(), |b| b.play())
    }

    fn pause(&mut self) -> Result<(), BackendError> {
        // A paused stream must NOT auto-resume on an async native death — the
        // bridge takeover keeps it paused (user intent preserved).
        self.native_was_playing = false;
        self.control_with_fallback("pause", |b| b.pause(), |b| b.pause())
    }

    fn seek(&mut self, secs: f64) -> Result<(), BackendError> {
        self.control_with_fallback("seek", |b| b.seek(secs), |b| b.seek(secs))
    }

    fn set_volume(&mut self, volume: f32) -> Result<(), BackendError> {
        // Volume applies to BOTH channels so a mid-track switch keeps loudness.
        let r1 = self.native.set_volume(volume);
        let r2 = self.bridge.set_volume(volume);
        r1.and(r2)
    }

    fn position(&self) -> Option<f64> {
        match self.active {
            ChannelKind::Native => self.native.position(),
            ChannelKind::Bridge => self.bridge.position(),
        }
    }

    fn state(&self) -> QueueState {
        match self.active {
            ChannelKind::Native => self.native.state(),
            ChannelKind::Bridge => self.bridge.state(),
        }
    }

    fn stop(&mut self) -> Result<(), BackendError> {
        let n = self.native.stop();
        let b = self.bridge.stop();
        self.active = ChannelKind::Native;
        self.last_native_pos = None;
        n.and(b)
    }

    /// Native events first (older), then bridge; health bookkeeping on the
    /// way: a Playing/Progress from native = success, native Error = failure.
    fn poll_events(&mut self) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        for ev in self.native.poll_events() {
            match &ev {
                PlayerEvent::Playing | PlayerEvent::Progress { .. } => {
                    self.native_health.record_success();
                }
                PlayerEvent::Error { message } => {
                    // Async native death (decoder/resolver thread). Attempt the
                    // bridge takeover of the SAME track; swallow the error when
                    // the takeover succeeds (queue & UI unchanged, D21-4).
                    self.native_health.record_failure();
                    self.last_native_pos = self.native.position();
                    match self.take_over_by_bridge(message.clone()) {
                        Ok(handoff) => {
                            out.extend(handoff);
                            continue; // error swallowed, bridge serves
                        }
                        Err(msg) => self.pending_error = Some(msg),
                    }
                }
                _ => {}
            }
            out.push(ev);
        }
        for ev in self.bridge.poll_events() {
            if matches!(ev, PlayerEvent::Playing | PlayerEvent::Progress { .. }) {
                self.bridge_health.record_success();
            }
            out.push(ev);
        }
        if let Some(msg) = self.pending_error.take() {
            out.push(PlayerEvent::Error { message: msg });
        }
        out
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MockBackend;
    use std::time::Duration;

    fn tr(id: &str) -> TrackRef {
        TrackRef::new(id, &format!("曲目 {id}"), "测试艺人", Some(120))
    }

    fn zero() -> HealthConfig {
        HealthConfig {
            trip_after: 1,
            cooldown: Duration::from_secs(0),
        }
    }

    /// Test double: fails the FIRST `load`, then behaves like a normal mock.
    struct FailOnceBackend {
        inner: MockBackend,
        failed: bool,
    }

    impl FailOnceBackend {
        fn new() -> Self {
            Self {
                inner: MockBackend::demo(),
                failed: false,
            }
        }
    }

    impl PlayerBackend for FailOnceBackend {
        fn kind(&self) -> BackendKind {
            BackendKind::Native
        }
        fn load(&mut self, track: &TrackRef) -> Result<(), BackendError> {
            if !self.failed {
                self.failed = true;
                return Err(BackendError("fail-once: first load".into()));
            }
            self.inner.load(track)
        }
        fn play(&mut self) -> Result<(), BackendError> {
            self.inner.play()
        }
        fn pause(&mut self) -> Result<(), BackendError> {
            self.inner.pause()
        }
        fn seek(&mut self, secs: f64) -> Result<(), BackendError> {
            self.inner.seek(secs)
        }
        fn set_volume(&mut self, v: f32) -> Result<(), BackendError> {
            self.inner.set_volume(v)
        }
        fn position(&self) -> Option<f64> {
            self.inner.position()
        }
        fn state(&self) -> QueueState {
            self.inner.state()
        }
        fn stop(&mut self) -> Result<(), BackendError> {
            self.inner.stop()
        }
        fn poll_events(&mut self) -> Vec<PlayerEvent> {
            self.inner.poll_events()
        }
    }

    #[test]
    fn native_failure_falls_back_to_bridge_and_counts() {
        let mut d = DualChannel::with_configs(
            Box::new(FailOnceBackend::new()),
            Box::new(MockBackend::demo()),
            zero(),
            zero(),
        );
        d.load(&tr("v1")).expect("bridge fallback must succeed");
        assert_eq!(d.active_channel(), ChannelKind::Bridge);
        assert_eq!(d.native_attempt_count(), 1, "native was attempted once");
        assert_eq!(d.fallback_count(), 1);
        assert_eq!(d.native_health(), BridgeHealth::Open);
        assert_eq!(d.bridge_health(), BridgeHealth::Healthy);
        // Queue & UI unchanged: the bridge reports Loading from load().
        assert_eq!(d.state(), QueueState::Loading);
        // play on the bridge channel works; state reaches Playing.
        d.play().unwrap();
        let _ = d.poll_events();
        assert_eq!(d.state(), QueueState::Playing);
        println!(
            "DUAL fallback=PASS attempts=1 fallbacks=1 active={:?}",
            d.active_channel()
        );
    }

    #[test]
    fn bridge_open_surfaces_error_event() {
        // Bridge that always fails its load → after the first switch it is Open.
        struct FailBridge;
        impl PlayerBackend for FailBridge {
            fn kind(&self) -> BackendKind {
                BackendKind::Bridge
            }
            fn load(&mut self, _t: &TrackRef) -> Result<(), BackendError> {
                Err(BackendError("bridge down".into()))
            }
            fn play(&mut self) -> Result<(), BackendError> {
                Ok(())
            }
            fn pause(&mut self) -> Result<(), BackendError> {
                Ok(())
            }
            fn seek(&mut self, _: f64) -> Result<(), BackendError> {
                Ok(())
            }
            fn set_volume(&mut self, _: f32) -> Result<(), BackendError> {
                Ok(())
            }
            fn position(&self) -> Option<f64> {
                None
            }
            fn state(&self) -> QueueState {
                QueueState::Idle
            }
            fn stop(&mut self) -> Result<(), BackendError> {
                Ok(())
            }
        }
        struct AlwaysFailBackend;
        impl PlayerBackend for AlwaysFailBackend {
            fn kind(&self) -> BackendKind {
                BackendKind::Native
            }
            fn load(&mut self, _: &TrackRef) -> Result<(), BackendError> {
                Err(BackendError("native down".into()))
            }
            fn play(&mut self) -> Result<(), BackendError> {
                Ok(())
            }
            fn pause(&mut self) -> Result<(), BackendError> {
                Ok(())
            }
            fn seek(&mut self, _: f64) -> Result<(), BackendError> {
                Ok(())
            }
            fn set_volume(&mut self, _: f32) -> Result<(), BackendError> {
                Ok(())
            }
            fn position(&self) -> Option<f64> {
                None
            }
            fn state(&self) -> QueueState {
                QueueState::Idle
            }
            fn stop(&mut self) -> Result<(), BackendError> {
                Ok(())
            }
        }
        let mut d = DualChannel::with_configs(
            Box::new(AlwaysFailBackend),
            Box::new(FailBridge),
            zero(),
            zero(),
        );
        // Round 1: native fails, bridge fails → Error, both breakers Open.
        let err = d.load(&tr("v1")).expect_err("both fail → error");
        assert!(!err.0.is_empty(), "{err}");
        assert_eq!(d.native_health(), BridgeHealth::Open);
        assert_eq!(d.bridge_health(), BridgeHealth::Open);
        // Round 2 (cooldown 0): both breakers half-open, both probes fail again
        // → the error EVENT must surface for the Error UI.
        d.load(&tr("v2")).expect_err("still both failing");
        let evs = d.poll_events();
        assert!(
            evs.iter().any(|e| matches!(e, PlayerEvent::Error { .. })),
            "Error UI event expected, got {evs:?}"
        );
        println!("DUAL bridge_open_error=PASS");
    }

    #[test]
    fn recovers_to_native_after_cooldown() {
        let mut d = DualChannel::with_configs(
            Box::new(FailOnceBackend::new()),
            Box::new(MockBackend::demo()),
            zero(),
            zero(),
        );
        // Round 1: native fails → bridge serves, native breaker Open.
        d.load(&tr("v1")).expect("bridge fallback");
        assert_eq!(d.active_channel(), ChannelKind::Bridge);
        assert_eq!(d.native_health(), BridgeHealth::Open);
        d.play().unwrap();
        let _ = d.poll_events();
        assert_eq!(d.bridge_health(), BridgeHealth::Healthy);
        // Round 2: cooldown(0) elapsed → native half-open probe succeeds
        // (FailOnceBackend only fails its first load) → back to Native.
        d.load(&tr("v2")).expect("half-open probe succeeds");
        assert_eq!(d.active_channel(), ChannelKind::Native);
        assert_eq!(d.native_health(), BridgeHealth::Healthy);
        println!("DUAL recover=PASS native restored after cooldown probe");
    }

    #[test]
    fn switch_preserves_position_alignment() {
        // Stand-in口径 (D21-4): the SAME track falls back mid-playback — the
        // bridge must resume at the captured native position (≤300ms target;
        // synthetic fixture positions here, NOT real-device numbers).
        struct MidPlayFailBackend {
            inner: MockBackend,
            fail_next_load: bool,
        }
        impl PlayerBackend for MidPlayFailBackend {
            fn kind(&self) -> BackendKind {
                BackendKind::Native
            }
            fn load(&mut self, t: &TrackRef) -> Result<(), BackendError> {
                if self.fail_next_load {
                    self.fail_next_load = false;
                    return Err(BackendError("mid-play death".into()));
                }
                self.inner.load(t)
            }
            fn play(&mut self) -> Result<(), BackendError> {
                self.inner.play()
            }
            fn pause(&mut self) -> Result<(), BackendError> {
                self.inner.pause()
            }
            fn seek(&mut self, s: f64) -> Result<(), BackendError> {
                self.inner.seek(s)
            }
            fn set_volume(&mut self, v: f32) -> Result<(), BackendError> {
                self.inner.set_volume(v)
            }
            fn position(&self) -> Option<f64> {
                self.inner.position()
            }
            fn state(&self) -> QueueState {
                self.inner.state()
            }
            fn stop(&mut self) -> Result<(), BackendError> {
                self.inner.stop()
            }
            fn poll_events(&mut self) -> Vec<PlayerEvent> {
                self.inner.poll_events()
            }
        }
        let mut native = MidPlayFailBackend {
            inner: MockBackend::demo(),
            fail_next_load: false,
        };
        // Warm-up: native loads and "plays" to 12.0 (controller retries the
        // SAME load on a backend failure, so this is one-track continuity).
        native.inner.load(&tr("warm")).unwrap();
        native.inner.play().unwrap();
        native.inner.seek(12.0).unwrap();
        native.fail_next_load = true;
        let mut d = DualChannel::new(Box::new(native), Box::new(MockBackend::demo()));
        // Controller retries the same track: native dies → bridge resumes.
        d.load(&tr("warm"))
            .expect("bridge takes over the same track");
        assert_eq!(d.active_channel(), ChannelKind::Bridge);
        assert_eq!(d.fallback_count(), 1);
        // Position alignment: bridge resumed at the captured 12.0 (demo tick
        // tolerance ±0.5s).
        let pos = d.position().expect("bridge position after switch");
        assert!((12.0..12.7).contains(&pos), "aligned at ~12.0, got {pos}");
        println!("DUAL switch_align=PASS bridge resumes at {pos:.1}s");
    }

    #[test]
    fn async_native_death_falls_back_mid_play() {
        // NativeBackend shape: load/play succeed SYNCHRONOUSLY; the resolver/
        // decoder failure arrives ASYNC via poll_events (Error event). The
        // dual must take over on the bridge, swallow the error, and emit the
        // Playing hand-off — queue & UI unchanged (D21-4).
        struct AsyncFailBackend {
            inner: MockBackend,
            fail_on_first_poll: bool,
            polled: bool,
        }
        impl PlayerBackend for AsyncFailBackend {
            fn kind(&self) -> BackendKind {
                BackendKind::Native
            }
            fn load(&mut self, t: &TrackRef) -> Result<(), BackendError> {
                self.inner.load(t)
            }
            fn play(&mut self) -> Result<(), BackendError> {
                self.inner.play()
            }
            fn pause(&mut self) -> Result<(), BackendError> {
                self.inner.pause()
            }
            fn seek(&mut self, s: f64) -> Result<(), BackendError> {
                self.inner.seek(s)
            }
            fn set_volume(&mut self, v: f32) -> Result<(), BackendError> {
                self.inner.set_volume(v)
            }
            fn position(&self) -> Option<f64> {
                self.inner.position()
            }
            fn state(&self) -> QueueState {
                self.inner.state()
            }
            fn stop(&mut self) -> Result<(), BackendError> {
                self.inner.stop()
            }
            fn poll_events(&mut self) -> Vec<PlayerEvent> {
                if self.fail_on_first_poll && !self.polled {
                    self.polled = true;
                    self.inner.seek(12.0).unwrap(); // died at 12.0s
                    return vec![PlayerEvent::Error {
                        message: "resolver failure".into(),
                    }];
                }
                self.inner.poll_events()
            }
        }
        let mut d = DualChannel::with_configs(
            Box::new(AsyncFailBackend {
                inner: MockBackend::demo(),
                fail_on_first_poll: true,
                polled: false,
            }),
            Box::new(MockBackend::demo()),
            zero(),
            zero(),
        );
        d.load(&tr("v1"))
            .expect("native load ok (async failure later)");
        d.play().expect("native play ok");
        // First poll: native reports async Error → bridge takeover.
        let evs = d.poll_events();
        assert_eq!(d.active_channel(), ChannelKind::Bridge);
        assert_eq!(d.fallback_count(), 1);
        assert!(
            !evs.iter().any(|e| matches!(e, PlayerEvent::Error { .. })),
            "the native Error must be swallowed on successful takeover, got {evs:?}"
        );
        assert!(
            evs.iter().any(|e| matches!(e, PlayerEvent::Playing)),
            "hand-off Playing event expected"
        );
        // Position alignment: bridge resumed at the captured 12.0 (the demo
        // bridge auto-ticks +0.5s per poll, so allow the tick offset).
        let pos = d.position().expect("bridge position after takeover");
        assert!((12.0..12.7).contains(&pos), "aligned at ~12.0, got {pos}");
        // State reaches Playing via the bridge.
        assert_eq!(d.state(), QueueState::Playing);
        println!("DUAL async_fallback=PASS error swallowed, bridge at {pos:.1}s");
    }

    #[test]
    fn counters_accumulate_across_multiple_switches() {
        let mut d = DualChannel::new(
            Box::new(FailOnceBackend::new()),
            Box::new(MockBackend::demo()),
        );
        // Round 1 fails natively (fallback=1); rounds 2-3 are native-direct.
        for i in 0..3 {
            d.load(&tr(&format!("v{i}"))).expect("always servable");
        }
        assert_eq!(d.native_attempt_count(), 3);
        assert_eq!(d.fallback_count(), 1);
        println!(
            "DUAL counters attempts={} fallbacks={}",
            d.native_attempt_count(),
            d.fallback_count()
        );
    }
}
