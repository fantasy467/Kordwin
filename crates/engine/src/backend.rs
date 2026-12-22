//! P3-A `PlayerBackend` trait: the dual-channel playback abstraction.
//! `BridgeBackend` (R1, feature `bridge`) and `NativeBackend` (R2) both
//! implement this. The trait is IO-free so controllers are unit-testable
//! with `MockBackend`.

use crate::queue::{PlayerEvent, QueueState, TrackRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendKind {
    /// Hidden webview bridge (default path; R1).
    Bridge,
    /// Native pipeline (player + nsig + audio sink; R2).
    Native,
}

/// Backend failure (boxed to keep the trait object-safe and simple).
#[derive(Debug)]
pub struct BackendError(pub String);

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One playable backend channel.
pub trait PlayerBackend: Send {
    fn kind(&self) -> BackendKind;

    /// Load a track (must not start audio by itself).
    fn load(&mut self, track: &TrackRef) -> Result<(), BackendError>;
    fn play(&mut self) -> Result<(), BackendError>;
    fn pause(&mut self) -> Result<(), BackendError>;
    /// Absolute seek in seconds; backend clamps internally.
    fn seek(&mut self, secs: f64) -> Result<(), BackendError>;
    fn set_volume(&mut self, volume: f32) -> Result<(), BackendError>;
    /// Set muted flag (bridge maps to the page `<video>.muted`).
    fn set_muted(&mut self, muted: bool) -> Result<(), BackendError> {
        let _ = muted;
        Ok(())
    }
    /// Release any external process/window owned by this backend (login window
    /// opening / proxy hot-switch / app shutdown). Default no-op.
    fn shutdown(&mut self) {}
    /// Drop transient session state (pending commands, breaker, child process)
    /// before an explicit retry. Default no-op.
    fn reset_session(&mut self) {}
    /// Current position in seconds, if the backend reports it.
    fn position(&self) -> Option<f64>;
    fn state(&self) -> QueueState;
    /// Stop playback and tear down the current track.
    fn stop(&mut self) -> Result<(), BackendError>;

    /// Drain pending events produced by the backend (progress ticks, errors…).
    fn poll_events(&mut self) -> Vec<PlayerEvent> {
        Vec::new()
    }

    /// P7-F1g: cumulative count of transient navigation AbortError events
    /// ignored while a host load was in flight (tests / self-test detail).
    fn transient_aborts_ignored(&self) -> u64 {
        0
    }

    /// Downcast hook for counters readback (DualChannel), default none.
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        None
    }
}

/// Deterministic test double: records every command, fails on demand, and
/// produces synthetic events. No network, no window. `auto_tick` makes the
/// mock advance position while "playing" (UI demo / progress rendering).
#[derive(Default)]
pub struct MockBackend {
    pub commands: Vec<String>,
    pub state: QueueState,
    pub position: Option<f64>,
    pub fail_on: Vec<String>,
    pub events: Vec<PlayerEvent>,
    pub auto_tick: bool,
    pub duration: f64,
}

impl MockBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mock that auto-advances position while playing (120s track).
    pub fn demo() -> Self {
        Self {
            auto_tick: true,
            duration: 120.0,
            ..Default::default()
        }
    }

    pub fn fail_on(&mut self, cmd: &str) {
        self.fail_on.push(cmd.to_string());
    }

    pub fn push_event(&mut self, ev: PlayerEvent) {
        self.events.push(ev);
    }

    fn record(&mut self, cmd: &str) -> Result<(), BackendError> {
        self.commands.push(cmd.to_string());
        if self.fail_on.iter().any(|f| f == cmd) {
            return Err(BackendError(format!("mock failure: {cmd}")));
        }
        Ok(())
    }
}

impl PlayerBackend for MockBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Bridge
    }

    fn load(&mut self, _track: &TrackRef) -> Result<(), BackendError> {
        self.record("load")?;
        self.state = QueueState::Loading;
        self.position = Some(0.0);
        Ok(())
    }

    fn play(&mut self) -> Result<(), BackendError> {
        self.record("play")?;
        self.state = QueueState::Playing;
        Ok(())
    }

    fn pause(&mut self) -> Result<(), BackendError> {
        self.record("pause")?;
        self.state = QueueState::Paused;
        Ok(())
    }

    fn seek(&mut self, secs: f64) -> Result<(), BackendError> {
        self.record("seek")?;
        self.position = Some(secs.max(0.0));
        Ok(())
    }

    fn set_volume(&mut self, _volume: f32) -> Result<(), BackendError> {
        self.record("set_volume")?;
        Ok(())
    }

    fn set_muted(&mut self, _muted: bool) -> Result<(), BackendError> {
        self.record("set_muted")?;
        Ok(())
    }

    fn position(&self) -> Option<f64> {
        self.position
    }

    fn state(&self) -> QueueState {
        self.state
    }

    fn stop(&mut self) -> Result<(), BackendError> {
        self.record("stop")?;
        self.state = QueueState::Stopped;
        self.position = None;
        Ok(())
    }

    fn poll_events(&mut self) -> Vec<PlayerEvent> {
        if self.auto_tick && self.state == QueueState::Playing {
            let pos = self.position.unwrap_or(0.0) + 0.5;
            self.position = Some(pos.min(self.duration));
            self.events.push(PlayerEvent::Progress {
                position_secs: self.position.unwrap_or(0.0),
                duration_secs: Some(self.duration),
            });
        }
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_records_commands_and_fails_on_demand() {
        let mut b = MockBackend::new();
        b.fail_on("play");
        let t = TrackRef::new("v1", "t", "a", None);
        assert!(b.load(&t).is_ok());
        let err = b.play().unwrap_err();
        assert!(err.0.contains("mock failure: play"));
        assert_eq!(b.commands, vec!["load".to_string(), "play".to_string()]);
    }

    #[test]
    fn mock_poll_events_drains() {
        let mut b = MockBackend::new();
        b.push_event(PlayerEvent::Playing);
        assert_eq!(b.poll_events(), vec![PlayerEvent::Playing]);
        assert!(b.poll_events().is_empty());
    }
}
