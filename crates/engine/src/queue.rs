//! P3-A queue state machine (pure logic, no IO — fully unit-testable offline).
//!
//! `QueueState` transitions are driven by two inputs:
//! - player **commands** (`QueueOp`) from the UI, and
//! - backend **events** (`PlayerEvent`) from the active backend.
//!
//! Illegal transitions return `StateError` (never panic); the state machine
//! never touches network or disk.

use serde::{Deserialize, Serialize};

/// Playback state (task spec D19 / P3-A).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueState {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Buffering,
    Error,
    Stopped,
}

/// Repeat modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

/// A queued track reference (structural data only; no secrets).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackRef {
    pub video_id: String,
    pub title: String,
    pub artists: String,
    pub duration_secs: Option<u32>,
    /// Best thumbnail base URL (structural data, not a secret).
    #[serde(default)]
    pub thumb_url: Option<String>,
}

impl TrackRef {
    pub fn new(video_id: &str, title: &str, artists: &str, duration_secs: Option<u32>) -> Self {
        Self {
            video_id: video_id.to_string(),
            title: title.to_string(),
            artists: artists.to_string(),
            duration_secs,
            thumb_url: None,
        }
    }

    /// Builder-style thumbnail attach.
    pub fn with_thumb(mut self, url: Option<String>) -> Self {
        self.thumb_url = url;
        self
    }
}

/// Player events (backend → controller → bus).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PlayerEvent {
    /// A track started loading/playing on the backend.
    Started {
        track: TrackRef,
    },
    Playing,
    Paused,
    Buffering,
    /// Periodic position tick (seconds).
    Progress {
        position_secs: f64,
        duration_secs: Option<f64>,
    },
    /// Current track finished naturally (backend auto-advance signal).
    Ended {
        track: TrackRef,
    },
    Error {
        message: String,
    },
    Stopped,
    VolumeChanged {
        volume: f32,
    },
}

/// UI-level queue commands.
#[derive(Clone, Debug, PartialEq)]
pub enum QueueOp {
    /// Play a track: if `index` given, jump there; else play first/next.
    Play {
        index: Option<usize>,
    },
    /// Append track(s) to the end of the queue (keeps current playing).
    Enqueue(Vec<TrackRef>),
    /// Remove a queued entry by index (current keeps playing; not the playing one).
    Remove(usize),
    Next,
    Prev,
    /// Toggle shuffle.
    Shuffle(bool),
    /// Set repeat mode.
    Repeat(RepeatMode),
    /// Seek current track to absolute seconds (clamped to [0, duration]).
    Seek(f64),
    Stop,
    PlayPause,
}

/// Illegal transition error (returned, never panic).
#[derive(Clone, Debug, PartialEq)]
pub struct StateError(pub String);

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Queue content + play order (shuffle support).
#[derive(Clone, Debug, Default)]
pub struct Queue {
    pub items: Vec<TrackRef>,
    /// Position in `items` of the current track (None = nothing loaded).
    pub pos: Option<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    /// Play order when shuffle is on: permutation of `0..items.len()`; the
    /// current track stays first so it is not interrupted by a shuffle toggle.
    order: Vec<usize>,
}

impl Queue {
    pub fn current(&self) -> Option<&TrackRef> {
        self.pos.map(|p| &self.items[p])
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn enqueue(&mut self, tracks: Vec<TrackRef>) -> usize {
        let start = self.items.len();
        self.items.extend(tracks);
        self.rebuild_order();
        start
    }

    pub fn remove(&mut self, index: usize) -> Result<TrackRef, StateError> {
        if index >= self.items.len() {
            return Err(StateError(format!("remove index {index} out of range")));
        }
        if Some(index) == self.pos {
            return Err(StateError("cannot remove the playing track".into()));
        }
        let removed = self.items.remove(index);
        // Fix current position after removal.
        if let Some(p) = self.pos.as_mut() {
            if *p > index {
                *p -= 1;
            }
        }
        self.rebuild_order();
        Ok(removed)
    }

    /// P5-D R2: restore persisted queue content + current index without
    /// starting playback. Out-of-range index → None; order is rebuilt.
    pub fn restore(
        &mut self,
        items: Vec<TrackRef>,
        pos: Option<usize>,
        shuffle: bool,
        repeat: RepeatMode,
    ) {
        self.items = items;
        self.pos = pos.filter(|&p| p < self.items.len());
        self.shuffle = false;
        self.repeat = repeat;
        self.rebuild_order();
        if shuffle {
            self.shuffle = true;
            self.rebuild_order();
        }
    }

    /// Shuffle toggle. When enabling, the current track stays first in the new
    /// random order; when disabling, order becomes identity.
    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.rebuild_order();
    }

    /// Internal play order (identity or shuffled permutation).
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    fn rebuild_order(&mut self) {
        let n = self.items.len();
        if !self.shuffle {
            self.order = (0..n).collect();
            return;
        }
        let mut rest: Vec<usize> = (0..n).collect();
        // Deterministic-ish shuffle is fine here; tests use fixed seeds via
        // reorder checks instead of RNG assertions.
        // Fisher–Yates with a simple LCG so behavior is reproducible.
        let mut seed: u64 = 0x9E3779B97F4A7C15
            ^ (n as u64).wrapping_mul(0x2545F4914F6CDD1D)
            ^ (self.pos.unwrap_or(0) as u64 + 1).wrapping_mul(0xD1B54A32D192ED03);
        let mut shuffled: Vec<usize> = Vec::with_capacity(n);
        while !rest.is_empty() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let idx = (seed as usize) % rest.len();
            shuffled.push(rest.remove(idx));
        }
        // Current track first (never interrupt the playing item on shuffle).
        if let Some(cur) = self.pos {
            if let Some(at) = shuffled.iter().position(|&x| x == cur) {
                shuffled.swap(0, at);
            }
        }
        self.order = shuffled;
    }

    /// Advance one step forward in the play order (respecting repeat).
    /// Returns the next index, or Err(None) meaning "queue ended" (repeat Off
    /// at the last item).
    pub fn next_index(&self) -> Result<usize, StateError> {
        let n = self.items.len();
        if n == 0 {
            return Err(StateError("queue is empty".into()));
        }
        let cur = self.pos.unwrap_or(0);
        let at = self.order.iter().position(|&x| x == cur).unwrap_or(0);
        if self.repeat == RepeatMode::One {
            return Ok(cur);
        }
        if at + 1 < self.order.len() {
            Ok(self.order[at + 1])
        } else if self.repeat == RepeatMode::All {
            Ok(self.order[0])
        } else {
            Err(StateError("queue ended (repeat off)".into()))
        }
    }

    /// Advance one step backward (wraps at start).
    pub fn prev_index(&self) -> Result<usize, StateError> {
        let n = self.items.len();
        if n == 0 {
            return Err(StateError("queue is empty".into()));
        }
        let cur = self.pos.unwrap_or(0);
        let at = self.order.iter().position(|&x| x == cur).unwrap_or(0);
        if at > 0 {
            Ok(self.order[at - 1])
        } else {
            Ok(*self.order.last().unwrap_or(&0))
        }
    }

    pub fn jump(&mut self, index: usize) -> Result<TrackRef, StateError> {
        if index >= self.items.len() {
            return Err(StateError(format!("jump index {index} out of range")));
        }
        self.pos = Some(index);
        Ok(self.items[index].clone())
    }
}

/// The queue state machine: commands + backend events → events to publish.
#[derive(Clone, Debug, Default)]
pub struct QueueCore {
    pub state: QueueState,
    pub queue: Queue,
    pub volume: f32,
    /// Last seek target (for backend re-sync after (re)load).
    last_error: Option<String>,
}

impl QueueCore {
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn set_error(&mut self, message: &str) {
        self.state = QueueState::Error;
        self.last_error = Some(message.to_string());
    }

    /// Handle a UI command. Returns events to publish (may be empty).
    /// Err = illegal transition (state unchanged unless noted).
    pub fn apply_op(&mut self, op: QueueOp) -> Result<Vec<PlayerEvent>, StateError> {
        match op {
            QueueOp::Play { index } => self.op_play(index),
            QueueOp::Enqueue(tracks) => {
                // Append only: enqueueing must never interrupt the playing track.
                self.queue.enqueue(tracks);
                Ok(vec![])
            }
            QueueOp::Remove(index) => {
                self.queue.remove(index)?;
                Ok(vec![])
            }
            QueueOp::Next => self.op_next(),
            QueueOp::Prev => self.op_prev(),
            QueueOp::Shuffle(on) => {
                self.queue.set_shuffle(on);
                Ok(vec![])
            }
            QueueOp::Repeat(mode) => {
                self.queue.repeat = mode;
                Ok(vec![])
            }
            QueueOp::Seek(secs) => self.op_seek(secs),
            QueueOp::Stop => self.op_stop(),
            QueueOp::PlayPause => self.op_resume_or_pause(),
        }
    }

    /// P5-D R2: restore a persisted queue into an idle core (no playback
    /// starts; state becomes `Idle`, error cleared; volume restored if given).
    pub fn restore_queue(
        &mut self,
        items: Vec<TrackRef>,
        pos: Option<usize>,
        shuffle: bool,
        repeat: RepeatMode,
        volume: Option<f32>,
    ) {
        self.queue.restore(items, pos, shuffle, repeat);
        self.state = QueueState::Idle;
        self.last_error = None;
        if let Some(v) = volume.filter(|v| v.is_finite()) {
            self.volume = v.clamp(0.0, 1.0);
        }
    }

    fn op_play(&mut self, index: Option<usize>) -> Result<Vec<PlayerEvent>, StateError> {
        if self.queue.is_empty() {
            return Err(StateError("queue is empty: enqueue first".into()));
        }
        let track = match index {
            Some(i) => self.queue.jump(i)?,
            None => {
                let i = self.queue.pos.unwrap_or(self.queue.order()[0]);
                self.queue.jump(i)?
            }
        };
        self.state = QueueState::Loading;
        Ok(vec![PlayerEvent::Started { track }])
    }

    fn op_next(&mut self) -> Result<Vec<PlayerEvent>, StateError> {
        if self.queue.is_empty() {
            return Err(StateError("queue is empty: enqueue first".into()));
        }
        match self.queue.next_index() {
            Ok(i) => {
                let track = self.queue.jump(i)?;
                self.state = QueueState::Loading;
                Ok(vec![PlayerEvent::Started { track }])
            }
            Err(_) => {
                // Queue ended with repeat Off → graceful stop.
                self.state = QueueState::Stopped;
                Ok(vec![PlayerEvent::Stopped])
            }
        }
    }

    fn op_prev(&mut self) -> Result<Vec<PlayerEvent>, StateError> {
        if self.queue.is_empty() {
            return Err(StateError("queue is empty: enqueue first".into()));
        }
        let i = self.queue.prev_index()?;
        let track = self.queue.jump(i)?;
        self.state = QueueState::Loading;
        Ok(vec![PlayerEvent::Started { track }])
    }

    fn op_seek(&mut self, secs: f64) -> Result<Vec<PlayerEvent>, StateError> {
        if self.state == QueueState::Error {
            if self.queue.is_empty() {
                return Err(StateError("queue is empty".into()));
            }
            let i = self.queue.pos.unwrap_or(0);
            let track = self.queue.jump(i)?;
            self.state = QueueState::Loading;
            self.last_error = None;
            let clamped = secs.max(0.0);
            return Ok(vec![
                PlayerEvent::Started { track },
                PlayerEvent::Progress {
                    position_secs: clamped,
                    duration_secs: self
                        .queue
                        .current()
                        .and_then(|t| t.duration_secs.map(f64::from)),
                },
            ]);
        }
        if !matches!(
            self.state,
            QueueState::Playing | QueueState::Paused | QueueState::Buffering
        ) {
            return Err(StateError(format!(
                "seek illegal in state {:?}",
                self.state
            )));
        }
        if secs < 0.0 {
            return Ok(vec![PlayerEvent::Progress {
                position_secs: 0.0,
                duration_secs: self
                    .queue
                    .current()
                    .and_then(|t| t.duration_secs.map(f64::from)),
            }]);
        }
        let dur = self
            .queue
            .current()
            .and_then(|t| t.duration_secs.map(f64::from));
        if let Some(d) = dur {
            if secs > d {
                return Ok(vec![PlayerEvent::Progress {
                    position_secs: d,
                    duration_secs: Some(d),
                }]);
            }
        }
        Ok(vec![PlayerEvent::Progress {
            position_secs: secs,
            duration_secs: dur,
        }])
    }

    fn op_stop(&mut self) -> Result<Vec<PlayerEvent>, StateError> {
        if matches!(self.state, QueueState::Idle | QueueState::Stopped) {
            return Err(StateError(format!(
                "stop illegal in state {:?}",
                self.state
            )));
        }
        self.state = QueueState::Stopped;
        Ok(vec![PlayerEvent::Stopped])
    }

    fn op_resume_or_pause(&mut self) -> Result<Vec<PlayerEvent>, StateError> {
        match self.state {
            QueueState::Playing => {
                self.state = QueueState::Paused;
                Ok(vec![PlayerEvent::Paused])
            }
            QueueState::Paused => {
                self.state = QueueState::Playing;
                Ok(vec![PlayerEvent::Playing])
            }
            QueueState::Error => {
                // Never lock the transport in Error: pressing play retries the
                // current track (same flow as retry, without resetting the UI).
                if self.queue.is_empty() {
                    return Err(StateError("queue is empty".into()));
                }
                let i = self.queue.pos.unwrap_or(0);
                let track = self.queue.jump(i)?;
                self.state = QueueState::Loading;
                self.last_error = None;
                Ok(vec![PlayerEvent::Started { track }])
            }
            s => Err(StateError(format!("play/pause illegal in state {s:?}"))),
        }
    }

    /// Handle a backend event; drives the state machine. Returns events to
    /// publish (backend events are echoed + derived transitions).
    pub fn apply_event(&mut self, ev: PlayerEvent) -> Vec<PlayerEvent> {
        match ev {
            PlayerEvent::Playing => {
                self.last_error = None;
                if matches!(
                    self.state,
                    QueueState::Loading
                        | QueueState::Buffering
                        | QueueState::Paused
                        | QueueState::Error
                ) {
                    self.state = QueueState::Playing;
                    vec![PlayerEvent::Playing]
                } else {
                    vec![]
                }
            }
            PlayerEvent::Paused => {
                if self.state == QueueState::Playing {
                    self.state = QueueState::Paused;
                    vec![PlayerEvent::Paused]
                } else {
                    vec![]
                }
            }
            PlayerEvent::Buffering => {
                if matches!(self.state, QueueState::Playing | QueueState::Loading) {
                    self.state = QueueState::Buffering;
                    vec![PlayerEvent::Buffering]
                } else {
                    vec![]
                }
            }
            PlayerEvent::Progress { .. } => {
                // Progress is legal while audible/loaded; real playback progress
                // also proves the bridge recovered from a transient Error.
                if self.state == QueueState::Error {
                    self.state = QueueState::Playing;
                    self.last_error = None;
                    vec![PlayerEvent::Playing, ev]
                } else if matches!(
                    self.state,
                    QueueState::Playing | QueueState::Paused | QueueState::Buffering
                ) {
                    if self.state == QueueState::Playing {
                        self.last_error = None;
                    }
                    vec![ev]
                } else {
                    vec![]
                }
            }
            PlayerEvent::Ended { track } => {
                // Auto-advance like Next; if queue ends with repeat Off → Stopped.
                if matches!(self.state, QueueState::Playing | QueueState::Buffering) {
                    let mut out = vec![PlayerEvent::Ended { track }];
                    match self.op_next() {
                        Ok(evs) => out.extend(evs),
                        Err(_) => {
                            self.state = QueueState::Stopped;
                            out.push(PlayerEvent::Stopped);
                        }
                    }
                    out
                } else {
                    vec![]
                }
            }
            PlayerEvent::Error { message } => {
                // While actually Playing, a transient command/bridge error must
                // not lock the page: keep Playing and remember the message; the
                // next Playing/Progress tick clears it. Other audible/loading
                // states still surface the error UI.
                if self.state == QueueState::Playing {
                    self.last_error = Some(message);
                    vec![]
                } else if !matches!(self.state, QueueState::Idle | QueueState::Stopped) {
                    self.set_error(&message);
                    vec![PlayerEvent::Error { message }]
                } else {
                    vec![]
                }
            }
            PlayerEvent::Started { .. } => vec![],
            PlayerEvent::Stopped => {
                if !matches!(self.state, QueueState::Stopped) {
                    self.state = QueueState::Stopped;
                    vec![PlayerEvent::Stopped]
                } else {
                    vec![]
                }
            }
            PlayerEvent::VolumeChanged { volume } => {
                self.volume = volume;
                vec![PlayerEvent::VolumeChanged { volume }]
            }
        }
    }

    /// Retry after error: re-issue play of the current track.
    pub fn retry(&mut self) -> Result<Vec<PlayerEvent>, StateError> {
        if self.state != QueueState::Error {
            return Err(StateError(format!(
                "retry illegal in state {:?}",
                self.state
            )));
        }
        if self.queue.is_empty() {
            return Err(StateError("queue is empty".into()));
        }
        let i = self.queue.pos.unwrap_or(0);
        let track = self.queue.jump(i)?;
        self.state = QueueState::Loading;
        self.last_error = None;
        Ok(vec![PlayerEvent::Started { track }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(id: &str, dur: Option<u32>) -> TrackRef {
        TrackRef::new(id, &format!("曲目 {id}"), "测试艺人", dur)
    }

    fn seed3() -> (QueueCore, Vec<TrackRef>) {
        let mut c = QueueCore::default();
        let tracks = vec![
            tr("v1", Some(180)),
            tr("v2", Some(200)),
            tr("v3", Some(150)),
        ];
        let _ = c.apply_op(QueueOp::Enqueue(tracks.clone())).unwrap();
        (c, tracks)
    }

    fn start_playing(c: &mut QueueCore) {
        let _ = c.apply_op(QueueOp::Play { index: Some(0) }).unwrap();
        let _ = c.apply_event(PlayerEvent::Playing);
    }

    // ---- P3-A required: ≥12 tests ----

    #[test]
    fn t01_idle_play_is_illegal_without_queue() {
        let mut c = QueueCore::default();
        let err = c.apply_op(QueueOp::Play { index: None }).unwrap_err();
        assert!(err.0.contains("empty"));
        assert_eq!(c.state, QueueState::Idle);
    }

    #[test]
    fn t02_play_transitions_idle_to_loading_then_playing() {
        let (mut c, tracks) = seed3();
        let evs = c.apply_op(QueueOp::Play { index: Some(1) }).unwrap();
        assert_eq!(c.state, QueueState::Loading);
        assert_eq!(
            evs,
            vec![PlayerEvent::Started {
                track: tracks[1].clone()
            }]
        );
        let evs = c.apply_event(PlayerEvent::Playing);
        assert_eq!(evs, vec![PlayerEvent::Playing]);
        assert_eq!(c.state, QueueState::Playing);
    }

    #[test]
    fn t03_pause_resume_roundtrip() {
        let (mut c, _) = seed3();
        start_playing(&mut c);
        let evs = c.apply_op(QueueOp::PlayPause).unwrap();
        assert_eq!(evs, vec![PlayerEvent::Paused]);
        assert_eq!(c.state, QueueState::Paused);
        let evs = c.apply_op(QueueOp::PlayPause).unwrap();
        assert_eq!(evs, vec![PlayerEvent::Playing]);
        assert_eq!(c.state, QueueState::Playing);
    }

    #[test]
    fn t04_pause_when_idle_is_illegal() {
        let mut c = QueueCore::default();
        let err = c.apply_op(QueueOp::PlayPause).unwrap_err();
        assert!(err.0.contains("illegal"));
        assert_eq!(c.state, QueueState::Idle);
    }

    #[test]
    fn t05_seek_when_idle_is_illegal() {
        let mut c = QueueCore::default();
        let err = c.apply_op(QueueOp::Seek(30.0)).unwrap_err();
        assert!(err.0.contains("illegal"));
    }

    #[test]
    fn t06_queue_order_is_fifo() {
        let (mut c, tracks) = seed3();
        start_playing(&mut c);
        // next → v2, next → v3
        let evs = c.apply_op(QueueOp::Next).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Started {
                track: tracks[1].clone()
            }
        );
        let evs = c.apply_op(QueueOp::Next).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Started {
                track: tracks[2].clone()
            }
        );
    }

    #[test]
    fn t07_next_at_end_repeat_off_stops() {
        let (mut c, _) = seed3();
        start_playing(&mut c);
        let _ = c.apply_op(QueueOp::Next).unwrap();
        let _ = c.apply_op(QueueOp::Next).unwrap();
        assert_eq!(c.queue.pos, Some(2));
        let evs = c.apply_op(QueueOp::Next).unwrap();
        assert_eq!(evs, vec![PlayerEvent::Stopped]);
        assert_eq!(c.state, QueueState::Stopped);
    }

    #[test]
    fn t08_next_at_end_repeat_all_wraps() {
        let (mut c, tracks) = seed3();
        let _ = c.apply_op(QueueOp::Repeat(RepeatMode::All));
        start_playing(&mut c);
        let _ = c.apply_op(QueueOp::Next).unwrap();
        let _ = c.apply_op(QueueOp::Next).unwrap();
        let evs = c.apply_op(QueueOp::Next).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Started {
                track: tracks[0].clone()
            }
        );
        assert_eq!(c.state, QueueState::Loading);
    }

    #[test]
    fn t09_repeat_one_replays_current() {
        let (mut c, tracks) = seed3();
        let _ = c.apply_op(QueueOp::Repeat(RepeatMode::One));
        start_playing(&mut c);
        let evs = c.apply_op(QueueOp::Next).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Started {
                track: tracks[0].clone()
            }
        );
        assert_eq!(c.queue.pos, Some(0));
    }

    #[test]
    fn t10_prev_wraps_to_end() {
        let (mut c, tracks) = seed3();
        start_playing(&mut c);
        let evs = c.apply_op(QueueOp::Prev).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Started {
                track: tracks[2].clone()
            }
        );
        assert_eq!(c.queue.pos, Some(2));
    }

    #[test]
    fn t11_shuffle_keeps_current_first_and_covers_all() {
        let (mut c, _) = seed3();
        start_playing(&mut c);
        let _ = c.apply_op(QueueOp::Shuffle(true));
        let order = c.queue.order().to_vec();
        assert_eq!(order[0], 0, "current track must stay first on shuffle");
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(sorted, vec![0, 1, 2], "shuffle is a permutation");
        // Toggling off restores identity.
        let _ = c.apply_op(QueueOp::Shuffle(false));
        assert_eq!(c.queue.order(), &[0, 1, 2]);
    }

    #[test]
    fn t12_seek_clamps_to_duration_bounds() {
        let (mut c, _) = seed3();
        start_playing(&mut c); // v1 duration 180s
                               // Negative → clamp to 0.
        let evs = c.apply_op(QueueOp::Seek(-5.0)).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Progress {
                position_secs: 0.0,
                duration_secs: Some(180.0)
            }
        );
        // Beyond duration → clamp to duration.
        let evs = c.apply_op(QueueOp::Seek(999.0)).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Progress {
                position_secs: 180.0,
                duration_secs: Some(180.0)
            }
        );
        // Legal inside range.
        let evs = c.apply_op(QueueOp::Seek(42.5)).unwrap();
        assert_eq!(
            evs[0],
            PlayerEvent::Progress {
                position_secs: 42.5,
                duration_secs: Some(180.0)
            }
        );
    }

    #[test]
    fn t13_backend_failure_transitions_to_error() {
        let (mut c, _) = seed3();
        let _ = c.apply_op(QueueOp::Play { index: Some(0) }).unwrap();
        assert_eq!(c.state, QueueState::Loading);
        let evs = c.apply_event(PlayerEvent::Error {
            message: "backend boom".into(),
        });
        assert_eq!(
            evs[0],
            PlayerEvent::Error {
                message: "backend boom".into()
            }
        );
        assert_eq!(c.state, QueueState::Error);
        assert_eq!(c.last_error(), Some("backend boom"));
        // P7-F1c: real playback (Playing/Progress) auto-recovers from Error.
        let evs = c.apply_event(PlayerEvent::Playing);
        assert_eq!(evs, vec![PlayerEvent::Playing]);
        assert_eq!(c.state, QueueState::Playing);
        assert_eq!(c.last_error(), None);
    }

    #[test]
    fn t13b_progress_recovers_from_error_and_playing_ignores_transient_error() {
        let (mut c, _) = seed3();
        start_playing(&mut c);
        // A transient command failure while already Playing must not lock UI.
        let evs = c.apply_event(PlayerEvent::Error {
            message: "transient command failure".into(),
        });
        assert!(
            evs.is_empty(),
            "Playing must not enter Error on transient error"
        );
        assert_eq!(c.state, QueueState::Playing);
        assert_eq!(c.last_error(), Some("transient command failure"));
        let evs = c.apply_event(PlayerEvent::Progress {
            position_secs: 12.0,
            duration_secs: Some(180.0),
        });
        assert_eq!(evs.len(), 1);
        assert_eq!(c.state, QueueState::Playing);
        assert_eq!(c.last_error(), None, "Progress clears transient error");

        // Progress from Error clears last_error and resumes Playing.
        let (mut c2, _) = seed3();
        let _ = c2.apply_op(QueueOp::Play { index: Some(0) }).unwrap();
        let _ = c2.apply_event(PlayerEvent::Error {
            message: "boom".into(),
        });
        assert_eq!(c2.state, QueueState::Error);
        let evs = c2.apply_event(PlayerEvent::Progress {
            position_secs: 3.0,
            duration_secs: Some(180.0),
        });
        assert_eq!(evs[0], PlayerEvent::Playing);
        assert_eq!(c2.state, QueueState::Playing);
        assert_eq!(c2.last_error(), None);
    }

    #[test]
    fn t13c_transport_controls_are_usable_from_error() {
        let (mut c, tracks) = seed3();
        let _ = c.apply_op(QueueOp::Play { index: Some(1) }).unwrap();
        let _ = c.apply_event(PlayerEvent::Error {
            message: "boom".into(),
        });
        assert_eq!(c.state, QueueState::Error);
        // Play/Pause in Error retries the current track instead of rejecting.
        let evs = c.apply_op(QueueOp::PlayPause).unwrap();
        assert_eq!(
            evs,
            vec![PlayerEvent::Started {
                track: tracks[1].clone()
            }]
        );
        assert_eq!(c.state, QueueState::Loading);
        assert_eq!(c.last_error(), None);
        // Seek in Error also re-issues load + seek instead of locking.
        let _ = c.apply_event(PlayerEvent::Error {
            message: "boom2".into(),
        });
        let evs = c.apply_op(QueueOp::Seek(30.0)).unwrap();
        assert!(matches!(evs[0], PlayerEvent::Started { .. }));
        assert_eq!(
            evs[1],
            PlayerEvent::Progress {
                position_secs: 30.0,
                duration_secs: Some(200.0)
            }
        );
        println!("TRANSPORT_FROM_ERROR play_pause=retry seek=retry PASS");
    }

    #[test]
    fn t14_retry_after_error_reloads_current() {
        let (mut c, tracks) = seed3();
        let _ = c.apply_op(QueueOp::Play { index: Some(2) }).unwrap();
        let _ = c.apply_event(PlayerEvent::Error {
            message: "x".into(),
        });
        let evs = c.retry().unwrap();
        assert_eq!(
            evs,
            vec![PlayerEvent::Started {
                track: tracks[2].clone()
            }]
        );
        assert_eq!(c.state, QueueState::Loading);
    }

    #[test]
    fn t15_stop_from_playing_and_event_sequence() {
        let (mut c, _) = seed3();
        start_playing(&mut c);
        let evs = c.apply_op(QueueOp::Stop).unwrap();
        assert_eq!(evs, vec![PlayerEvent::Stopped]);
        assert_eq!(c.state, QueueState::Stopped);
        // Double stop is illegal.
        assert!(c.apply_op(QueueOp::Stop).is_err());
    }

    #[test]
    fn t16_ended_auto_advances_and_stops_at_end() {
        let (mut c, tracks) = seed3();
        start_playing(&mut c);
        let evs = c.apply_event(PlayerEvent::Ended {
            track: tracks[0].clone(),
        });
        // Ended echo + Started(next)
        assert_eq!(evs.len(), 2);
        assert_eq!(
            evs[1],
            PlayerEvent::Started {
                track: tracks[1].clone()
            }
        );
        // Play to the last track and let it end → Stopped.
        let _ = c.apply_op(QueueOp::Next).unwrap();
        let _ = c.apply_event(PlayerEvent::Playing);
        let evs = c.apply_event(PlayerEvent::Ended {
            track: tracks[2].clone(),
        });
        assert_eq!(evs.last(), Some(&PlayerEvent::Stopped));
        assert_eq!(c.state, QueueState::Stopped);
    }

    #[test]
    fn t17_buffering_between_playing() {
        let (mut c, _) = seed3();
        start_playing(&mut c);
        let evs = c.apply_event(PlayerEvent::Buffering);
        assert_eq!(evs, vec![PlayerEvent::Buffering]);
        assert_eq!(c.state, QueueState::Buffering);
        let evs = c.apply_event(PlayerEvent::Playing);
        assert_eq!(evs, vec![PlayerEvent::Playing]);
        assert_eq!(c.state, QueueState::Playing);
    }

    #[test]
    fn t18_remove_keeps_current_and_fixes_positions() {
        let (mut c, _) = seed3();
        start_playing(&mut c); // pos 0
                               // Remove index 2 (not playing) → ok.
        c.apply_op(QueueOp::Remove(2)).unwrap();
        assert_eq!(c.queue.len(), 2);
        // Remove playing (index 0) → illegal.
        assert!(c.apply_op(QueueOp::Remove(0)).is_err());
        // Jump next still works.
        let _ = c.apply_op(QueueOp::Next).unwrap();
        assert_eq!(c.queue.pos, Some(1));
    }

    #[test]
    fn t19_jump_out_of_range_is_illegal() {
        let (mut c, _) = seed3();
        assert!(c.apply_op(QueueOp::Play { index: Some(9) }).is_err());
        assert_eq!(c.state, QueueState::Idle);
    }

    #[test]
    fn t20_volume_roundtrip_event() {
        let mut c = QueueCore::default();
        let evs = c.apply_event(PlayerEvent::VolumeChanged { volume: 0.4 });
        assert_eq!(evs, vec![PlayerEvent::VolumeChanged { volume: 0.4 }]);
        assert!((c.volume - 0.4).abs() < 1e-6);
    }
}

#[cfg(test)]
mod restore_tests {
    use super::*;

    #[test]
    fn restore_queue_roundtrip_without_playback() {
        let items = vec![
            TrackRef::new("v1", "Track 1", "A", Some(100)),
            TrackRef::new("v2", "Track 2", "B", Some(200)),
            TrackRef::new("v3", "Track 3", "C", None),
        ];
        let mut c = QueueCore::default();
        c.restore_queue(items.clone(), Some(1), false, RepeatMode::All, Some(0.6));
        assert_eq!(c.state, QueueState::Idle);
        assert_eq!(c.queue.items, items);
        assert_eq!(c.queue.pos, Some(1));
        assert_eq!(c.queue.current().unwrap().video_id, "v2");
        assert_eq!(c.queue.repeat, RepeatMode::All);
        assert_eq!(c.queue.order(), &[0, 1, 2]);
        assert!((c.volume - 0.6).abs() < 1e-6);
        // Out-of-range index is dropped, volume clamped, empty queue tolerated.
        c.restore_queue(items.clone(), Some(9), true, RepeatMode::Off, Some(5.0));
        assert_eq!(c.queue.pos, None);
        assert_eq!(c.queue.items.len(), 3);
        assert_eq!(c.queue.order().len(), 3);
        assert_eq!(c.volume, 1.0);
        c.restore_queue(vec![], None, false, RepeatMode::Off, None);
        assert!(c.queue.is_empty());
        assert_eq!(c.state, QueueState::Idle);
        println!("QUEUE restore items/pos/shuffle/repeat/volume=PASS");
    }
}
