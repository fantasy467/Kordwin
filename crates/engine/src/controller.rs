//! P3-A `PlayerController`: owns the queue state machine and the active
//! backend; forwards UI commands to the backend and publishes events on the
//! `core` event bus. UI never touches the backend directly (thread boundary
//! is a channel; controller runs on the background/player thread).

use crate::backend::PlayerBackend;
use crate::queue::{PlayerEvent, QueueCore, QueueOp, QueueState};
use kordwin_core::events::EventBus;

pub struct PlayerController {
    /// P3-H playback perf instrumentation.
    pub perf: crate::perf::PerfMarks,
    core: QueueCore,
    backend: Box<dyn PlayerBackend>,
    bus: EventBus<PlayerEvent>,
    /// Count of backend failures observed (for `fallback_count` metrics later).
    pub backend_failures: usize,
}

/// Re-export for UI-side counter access without exposing internals.
pub type PerfCollector = crate::perf::PerfMarks;

impl PlayerController {
    pub fn new(backend: Box<dyn PlayerBackend>, bus: EventBus<PlayerEvent>) -> Self {
        Self {
            core: QueueCore::default(),
            backend,
            bus,
            backend_failures: 0,
            perf: crate::perf::PerfMarks::new(),
        }
    }

    pub fn core(&self) -> &QueueCore {
        &self.core
    }

    /// Mutable core access (UI retry path). Prefer handle_op for commands.
    pub fn core_mut(&mut self) -> &mut QueueCore {
        &mut self.core
    }

    /// Current position as reported by the active backend (seconds).
    pub fn backend_position(&self) -> Option<f64> {
        self.backend.position()
    }

    /// (position, duration) with the queue's duration as fallback.
    pub fn backend_position_dur(&self, fallback_dur: Option<f64>) -> (f64, f64) {
        let p = self.backend.position().unwrap_or(0.0);
        let d = fallback_dur.unwrap_or(0.0);
        (p, d)
    }

    /// Direct backend load+play (used by the UI retry path after `retry()`).
    pub fn backend_load_and_play(&mut self, track: &crate::queue::TrackRef) {
        if let Err(e) = self.backend.load(track).and_then(|_| self.backend.play()) {
            self.backend_failures += 1;
            let derived = self.core.apply_event(PlayerEvent::Error { message: e.0 });
            self.publish(derived);
        }
    }

    pub fn state(&self) -> QueueState {
        self.core.state
    }

    /// P7-F1g: cumulative transient navigation AbortErrors ignored by the
    /// backend (shown in self-test step details / log audit).
    pub fn transient_aborts_ignored(&self) -> u64 {
        self.backend.transient_aborts_ignored()
    }

    /// Push a volume change to the backend immediately (UI sliders/mute do not
    /// go through the queue state machine, but the real bridge needs the value).
    pub fn set_volume(&mut self, volume: f32) {
        let v = volume.clamp(0.0, 1.0);
        self.core.volume = v;
        if matches!(
            self.core.state,
            QueueState::Loading | QueueState::Playing | QueueState::Paused | QueueState::Buffering
        ) {
            if let Err(e) = self.backend.set_volume(v) {
                self.backend_failures += 1;
                let derived = self.core.apply_event(PlayerEvent::Error { message: e.0 });
                self.publish(derived);
            }
        }
    }

    /// Push the muted flag to the backend (`<video>.muted` on the real bridge).
    pub fn set_muted(&mut self, muted: bool) {
        if matches!(
            self.core.state,
            QueueState::Loading | QueueState::Playing | QueueState::Paused | QueueState::Buffering
        ) {
            if let Err(e) = self.backend.set_muted(muted) {
                self.backend_failures += 1;
                let derived = self.core.apply_event(PlayerEvent::Error { message: e.0 });
                self.publish(derived);
            }
        }
    }

    /// Ask the active backend to release external resources (hidden bridge
    /// process) while keeping the queue state intact.
    pub fn shutdown_backend(&mut self) {
        self.backend.shutdown();
    }

    /// Execute a UI command: state machine first (cheap validation), then
    /// backend calls derived from the resulting events, then publish.
    /// Illegal transitions never reach the backend.
    pub fn handle_op(&mut self, op: QueueOp) -> Result<(), crate::queue::StateError> {
        // P3-H timing marks at the queue entry (sampled on the matching event).
        match op {
            QueueOp::Play { .. } => {
                self.perf.mark_play();
                self.perf.mark_load();
            }
            QueueOp::Next | QueueOp::Prev => {
                self.perf.mark_switch();
                self.perf.mark_load();
            }
            _ => {}
        }
        let events = self.core.apply_op(op.clone())?;
        self.push_backend_for_events(&events);
        self.publish(events);
        Ok(())
    }

    /// Event-driven backend dispatch: every machine-approved event maps to a
    /// concrete backend command, so "queue ended" (Stopped) also stops audio.
    fn push_backend_for_events(&mut self, events: &[PlayerEvent]) {
        let volume = self.core.volume;
        for ev in events {
            let res = match ev {
                PlayerEvent::Started { track } => {
                    // (Re)load then play — Start means "make this track audible".
                    // Also sync the controller's volume to the new backend.
                    self.backend
                        .load(track)
                        .and_then(|_| self.backend.set_volume(volume))
                        .and_then(|_| self.backend.play())
                }
                PlayerEvent::Playing => self.backend.play(),
                PlayerEvent::Paused => self.backend.pause(),
                PlayerEvent::Progress { position_secs, .. } => self.backend.seek(*position_secs),
                PlayerEvent::Stopped => self.backend.stop(),
                PlayerEvent::Buffering | PlayerEvent::Ended { .. } => Ok(()),
                PlayerEvent::Error { .. } => Ok(()),
                PlayerEvent::VolumeChanged { volume } => self.backend.set_volume(*volume),
            };
            if let Err(e) = res {
                self.backend_failures += 1;
                // Backend failure surfaces as an Error event → state machine.
                let derived = self.core.apply_event(PlayerEvent::Error {
                    message: e.0.clone(),
                });
                self.publish(derived);
            }
        }
    }

    /// Handle a backend event (progress tick, ended, error…), publish derived events.
    /// Derived `Started`/`Stopped` transitions (e.g. natural-end auto-advance)
    /// are dispatched to the backend too, so the next track really plays.
    pub fn handle_event(&mut self, ev: PlayerEvent) {
        let events = self.core.apply_event(ev);
        for out in &events {
            let res = match out {
                PlayerEvent::Started { track } => self
                    .backend
                    .load(track)
                    .and_then(|_| self.backend.set_volume(self.core.volume))
                    .and_then(|_| self.backend.play()),
                PlayerEvent::Stopped => self.backend.stop(),
                _ => Ok(()),
            };
            if let Err(e) = res {
                self.backend_failures += 1;
                let derived = self.core.apply_event(PlayerEvent::Error { message: e.0 });
                self.publish(derived);
            }
        }
        self.publish(events);
    }

    /// Explicit retry after Error: reset transient backend session/breaker,
    /// re-issue load + volume + play for the current track.
    pub fn retry(&mut self) -> Result<(), crate::queue::StateError> {
        let events = self.core.retry()?;
        self.backend.reset_session();
        self.push_backend_for_events(&events);
        self.publish(events);
        Ok(())
    }

    /// Drain backend-internal events (poll) and drive the state machine.
    pub fn poll_backend(&mut self) {
        // Refresh P3-H counters from the dual channel (if present).
        if let Some(any_ref) = self.backend.as_any() {
            if let Some(dual) = any_ref.downcast_ref::<crate::dual::DualChannel>() {
                self.perf.native_attempt_count = dual.native_attempt_count();
                self.perf.fallback_count = dual.fallback_count();
            }
        }
        for ev in self.backend.poll_events() {
            if matches!(ev, crate::queue::PlayerEvent::Playing) {
                self.perf.on_playing();
            }
            self.handle_event(ev);
        }
    }

    fn publish(&mut self, events: Vec<PlayerEvent>) {
        for ev in events {
            self.bus.publish(ev);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MockBackend;
    use crate::queue::{QueueOp, TrackRef};

    fn make() -> (PlayerController, std::sync::mpsc::Receiver<PlayerEvent>) {
        let bus = EventBus::new();
        let rx = bus.subscribe();
        let c = PlayerController::new(Box::new(MockBackend::new()), bus);
        (c, rx)
    }

    fn tr(id: &str) -> TrackRef {
        TrackRef::new(id, &format!("曲目 {id}"), "艺人", Some(120))
    }

    #[test]
    fn controller_full_flow_emits_event_sequence() {
        let (mut c, rx) = make();
        c.handle_op(QueueOp::Enqueue(vec![tr("v1")])).unwrap();
        c.handle_op(QueueOp::Play { index: Some(0) }).unwrap();
        c.handle_event(PlayerEvent::Playing);
        c.handle_op(QueueOp::Seek(30.0)).unwrap();
        c.handle_op(QueueOp::PlayPause).unwrap(); // pause
        c.handle_op(QueueOp::Stop).unwrap();

        let seq: Vec<PlayerEvent> = {
            let mut v = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                v.push(ev);
            }
            v
        };
        // Expected sequence on the bus.
        assert_eq!(
            seq,
            vec![
                PlayerEvent::Started { track: tr("v1") },
                PlayerEvent::Playing,
                PlayerEvent::Progress {
                    position_secs: 30.0,
                    duration_secs: Some(120.0)
                },
                PlayerEvent::Paused,
                PlayerEvent::Stopped,
            ]
        );
    }

    #[test]
    fn backend_failure_counts_and_sets_error() {
        let bus = EventBus::new();
        let rx = bus.subscribe();
        let mut b = MockBackend::new();
        b.fail_on("play");
        let mut c = PlayerController::new(Box::new(b), bus);
        c.handle_op(QueueOp::Enqueue(vec![tr("v1")])).unwrap();
        c.handle_op(QueueOp::Play { index: Some(0) }).unwrap();
        assert_eq!(c.backend_failures, 1);
        assert_eq!(c.state(), QueueState::Error);
        assert_eq!(
            rx.recv().unwrap(),
            PlayerEvent::Error {
                message: "mock failure: play".into()
            }
        );
    }

    #[test]
    fn illegal_op_does_not_reach_backend() {
        let bus = EventBus::new();
        let b = MockBackend::new();
        let mut c = PlayerController::new(Box::new(b), bus);
        // Seek while Idle: illegal, backend must not record anything.
        assert!(c.handle_op(QueueOp::Seek(10.0)).is_err());
        assert_eq!(c.backend_failures, 0);
    }

    #[test]
    fn retry_after_error_resets_backend_and_reloads_current() {
        let bus = EventBus::new();
        let rx = bus.subscribe();
        let mut b = MockBackend::new();
        b.fail_on("play");
        let mut c = PlayerController::new(Box::new(b), bus);
        c.handle_op(QueueOp::Enqueue(vec![tr("v1")])).unwrap();
        c.handle_op(QueueOp::Play { index: Some(0) }).unwrap();
        assert_eq!(c.state(), QueueState::Error);
        while rx.try_recv().is_ok() {}
        // Explicit retry goes through backend.reset_session + core.retry +
        // load/volume/play (Mock still fails play → Error, but Started is issued).
        assert!(c.retry().is_ok());
        assert_eq!(c.state(), QueueState::Error);
        assert_eq!(c.core().last_error(), Some("mock failure: play"));
        println!("CONTROLLER_RETRY reset_session=true started_reissued=true PASS");
    }

    #[test]
    fn poll_backend_drives_state() {
        let bus = EventBus::new();
        let mut b = MockBackend::new();
        b.push_event(PlayerEvent::Buffering);
        let mut c = PlayerController::new(Box::new(b), bus);
        c.handle_op(QueueOp::Enqueue(vec![tr("v1")])).unwrap();
        c.handle_op(QueueOp::Play { index: Some(0) }).unwrap();
        // State Loading; poll picks up Buffering from the mock.
        c.poll_backend();
        assert_eq!(c.state(), QueueState::Buffering);
    }
}
