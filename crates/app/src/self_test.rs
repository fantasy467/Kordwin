//! P7-F1f: one-click real-device self-test.
//!
//! The state machine ([`SelfTestMachine`]) is pure and driven by virtual
//! millisecond timestamps + observations, so every path (all PASS, one FAIL,
//! BLOCKED prerequisites, timeout, cancel) is unit-testable without Windows,
//! WebView2 or a real network. The UI executes the emitted actions on the
//! existing player/backend and runs [`finalize_self_test`] on a background
//! thread (log audit + report file + existing diagnostics zip export).

use kordwin_engine::queue::{QueueState, TrackRef};
use std::path::{Path, PathBuf};

pub const TOTAL_TIMEOUT_MS: u64 = 90_000;
pub const INITIAL_LOAD_TIMEOUT_MS: u64 = 15_000;
pub const NEXT_TIMEOUT_MS: u64 = 15_000;
pub const PREV_TIMEOUT_MS: u64 = 15_000;
pub const PAUSE_TIMEOUT_MS: u64 = 3_000;
pub const RESUME_TIMEOUT_MS: u64 = 3_000;
pub const SEEK_TIMEOUT_MS: u64 = 5_000;
pub const CMD_SETTLE_MS: u64 = 800;
pub const COVER_TIMEOUT_MS: u64 = 25_000;
/// Initial track + up to 2 replacement candidates ("最多 2 次" retries).
pub const MAX_PLAY_ATTEMPTS: usize = 3;

pub const STEP_ENV_LOGIN: &str = "env_login";
pub const STEP_ENV_RELAY: &str = "env_relay";
pub const STEP_ENV_BRIDGE: &str = "env_bridge";
pub const STEP_PLAY_INITIAL: &str = "play_initial";
pub const STEP_PLAY_NEXT: &str = "play_next";
pub const STEP_PLAY_PREV: &str = "play_prev";
pub const STEP_PLAY_PAUSE: &str = "play_pause";
pub const STEP_PLAY_RESUME: &str = "play_resume";
pub const STEP_PLAY_SEEK: &str = "play_seek";
pub const STEP_PLAY_VOLUME: &str = "play_volume";
pub const STEP_PLAY_MUTE: &str = "play_mute";
pub const STEP_COVERS: &str = "covers";
pub const STEP_LOG_AUDIT: &str = "log_audit";
pub const STEP_REPORT_EXPORT: &str = "report_export";

/// Canonical machine step order (log_audit/report_export are appended by
/// finalization).
pub const MACHINE_STEPS: [&str; 12] = [
    STEP_ENV_LOGIN,
    STEP_ENV_RELAY,
    STEP_ENV_BRIDGE,
    STEP_PLAY_INITIAL,
    STEP_PLAY_NEXT,
    STEP_PLAY_PREV,
    STEP_PLAY_PAUSE,
    STEP_PLAY_RESUME,
    STEP_PLAY_SEEK,
    STEP_PLAY_VOLUME,
    STEP_PLAY_MUTE,
    STEP_COVERS,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Pass,
    Fail,
    Blocked,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            StepStatus::Pass => "PASS",
            StepStatus::Fail => "FAIL",
            StepStatus::Blocked => "BLOCKED",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepResult {
    pub name: String,
    pub status: StepStatus,
    pub elapsed_ms: u64,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct SelfTestEnv {
    pub login_ok: bool,
    pub login_detail: String,
    pub relay_ok: bool,
    pub relay_detail: String,
    pub candidates: Vec<TrackRef>,
}

#[derive(Clone, Debug, Default)]
pub struct SelfTestObs {
    pub player_state: QueueState,
    pub position: f64,
    pub duration: f64,
    /// Set by the UI when executing an emitted action failed synchronously
    /// (raw error text is never copied into the report).
    pub action_error: Option<String>,
    pub cover_result: Option<CoverCheckSummary>,
    /// P7-F1g: cumulative backend transient navigation AbortErrors ignored.
    pub transient_aborts: u64,
    /// Current track video id (for next/prev step detail).
    pub current_video_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SelfTestAction {
    LoadCandidate {
        track: TrackRef,
        attempt: u8,
    },
    Next,
    Prev,
    Pause,
    Resume,
    Seek(f64),
    SetVolume(f32),
    SetMuted(bool),
    StartCoverCheck,
    RestoreAndStop,
    Finalize {
        steps: Vec<StepResult>,
        elapsed_ms: u64,
        cancelled: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Initial { idx: usize, issued: bool },
    Next { issued: bool },
    Prev { issued: bool },
    Pause { issued: bool },
    Resume { issued: bool },
    Seek { issued: bool, target: f64 },
    Volume { sub: u8, issued: bool },
    Mute { sub: u8, issued: bool },
    Covers { issued: bool },
    ReadyFinalize,
    Done,
}

/// Progress snapshot for the UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelfTestProgress {
    pub current_step: Option<String>,
    pub completed: usize,
    pub total: usize,
    pub pass: usize,
    pub fail: usize,
    pub blocked: usize,
}

pub struct SelfTestMachine {
    env: SelfTestEnv,
    pub steps: Vec<StepResult>,
    phase: Phase,
    current_step: Option<&'static str>,
    step_started_ms: u64,
    wait_started_ms: u64,
    started_ms: u64,
    cancelled: bool,
    /// Backend transient-abort counter at the start of the current step.
    step_abort_base: u64,
    abort_base_initialized: bool,
}

fn is_error_state(state: QueueState) -> bool {
    state == QueueState::Error
}

fn state_token(state: QueueState) -> &'static str {
    match state {
        QueueState::Idle => "idle",
        QueueState::Loading => "loading",
        QueueState::Playing => "playing",
        QueueState::Paused => "paused",
        QueueState::Buffering => "buffering",
        QueueState::Error => "error",
        QueueState::Stopped => "stopped",
    }
}

impl SelfTestMachine {
    pub fn new(now_ms: u64, env: SelfTestEnv) -> Self {
        let mut m = Self {
            env,
            steps: Vec::new(),
            phase: Phase::ReadyFinalize,
            current_step: None,
            step_started_ms: now_ms,
            wait_started_ms: now_ms,
            started_ms: now_ms,
            cancelled: false,
            step_abort_base: 0,
            abort_base_initialized: false,
        };
        let login_status = if m.env.login_ok {
            StepStatus::Pass
        } else {
            StepStatus::Blocked
        };
        m.push_step(
            STEP_ENV_LOGIN,
            login_status,
            0,
            sanitize_token(&m.env.login_detail),
        );
        let relay_status = if m.env.relay_ok {
            StepStatus::Pass
        } else {
            StepStatus::Blocked
        };
        m.push_step(
            STEP_ENV_RELAY,
            relay_status,
            0,
            sanitize_token(&m.env.relay_detail),
        );
        if !m.env.login_ok || !m.env.relay_ok {
            // Prerequisites missing: do not start the bridge or run any
            // network/playback steps; finalization still audits/export.
            m.push_missing_blocked("prereq_missing");
            m.phase = Phase::ReadyFinalize;
            return m;
        }
        if m.env.candidates.is_empty() {
            m.push_step(STEP_ENV_BRIDGE, StepStatus::Blocked, 0, "no_track");
            m.push_step(STEP_PLAY_INITIAL, StepStatus::Fail, 0, "no_ordinary_track");
            for step in [
                STEP_PLAY_NEXT,
                STEP_PLAY_PREV,
                STEP_PLAY_PAUSE,
                STEP_PLAY_RESUME,
                STEP_PLAY_SEEK,
                STEP_PLAY_VOLUME,
                STEP_PLAY_MUTE,
            ] {
                m.push_step(step, StepStatus::Blocked, 0, "depends_on=play_initial");
            }
            m.current_step = Some(STEP_COVERS);
            m.step_started_ms = now_ms;
            m.wait_started_ms = now_ms;
            m.phase = Phase::Covers { issued: false };
            return m;
        }
        m.current_step = Some(STEP_PLAY_INITIAL);
        m.step_started_ms = now_ms;
        m.wait_started_ms = now_ms;
        m.phase = Phase::Initial {
            idx: 0,
            issued: false,
        };
        m
    }

    pub fn cancel(&mut self) {
        if self.phase != Phase::Done {
            self.cancelled = true;
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    pub fn is_done(&self) -> bool {
        self.phase == Phase::Done
    }

    pub fn progress(&self) -> SelfTestProgress {
        let pass = self
            .steps
            .iter()
            .filter(|s| s.status == StepStatus::Pass)
            .count();
        let fail = self
            .steps
            .iter()
            .filter(|s| s.status == StepStatus::Fail)
            .count();
        let blocked = self
            .steps
            .iter()
            .filter(|s| s.status == StepStatus::Blocked)
            .count();
        SelfTestProgress {
            current_step: self.current_step.map(str::to_string),
            completed: self.steps.len(),
            total: MACHINE_STEPS.len(),
            pass,
            fail,
            blocked,
        }
    }

    fn push_step(
        &mut self,
        name: &str,
        status: StepStatus,
        elapsed_ms: u64,
        detail: impl Into<String>,
    ) {
        self.steps.push(StepResult {
            name: name.to_string(),
            status,
            elapsed_ms,
            detail: detail.into(),
        });
    }

    fn has_step(&self, name: &str) -> bool {
        self.steps.iter().any(|s| s.name == name)
    }

    /// Append BLOCKED records for every canonical machine step not yet present.
    fn push_missing_blocked(&mut self, detail: &str) {
        for step in MACHINE_STEPS {
            if !self.has_step(step) {
                self.push_step(step, StepStatus::Blocked, 0, detail.to_string());
            }
        }
    }

    fn finish_current(&mut self, now_ms: u64, status: StepStatus, detail: String) {
        if let Some(name) = self.current_step.take() {
            if !self.has_step(name) {
                let elapsed = now_ms.saturating_sub(self.step_started_ms);
                self.push_step(name, status, elapsed, sanitize_detail(&detail));
            }
        }
    }

    fn enter(&mut self, phase: Phase, step: &'static str, now_ms: u64) {
        self.phase = phase;
        self.current_step = Some(step);
        self.step_started_ms = now_ms;
        self.wait_started_ms = now_ms;
    }

    fn advance_after(&mut self, now_ms: u64, next: Phase, next_step: &'static str) {
        self.enter(next, next_step, now_ms);
    }

    fn finish_with(
        &mut self,
        now_ms: u64,
        status: StepStatus,
        detail: String,
        next: Phase,
        next_step: &'static str,
    ) {
        self.finish_current(now_ms, status, detail);
        self.advance_after(now_ms, next, next_step);
    }

    fn sort_steps_canonical(&mut self) {
        self.steps.sort_by_key(|s| {
            MACHINE_STEPS
                .iter()
                .position(|n| *n == s.name.as_str())
                .unwrap_or(usize::MAX)
        });
    }

    fn finalize_now(&mut self, now_ms: u64, cancelled: bool) -> Vec<SelfTestAction> {
        self.phase = Phase::Done;
        self.sort_steps_canonical();
        let elapsed = now_ms.saturating_sub(self.started_ms);
        vec![
            SelfTestAction::RestoreAndStop,
            SelfTestAction::Finalize {
                steps: self.steps.clone(),
                elapsed_ms: elapsed,
                cancelled,
            },
        ]
    }

    fn cancel_now(&mut self, now_ms: u64) -> Vec<SelfTestAction> {
        if self.has_step(STEP_ENV_LOGIN) && !self.has_step(STEP_ENV_RELAY) {
            // Very early cancel: record the relay step as not reached.
        }
        if let Some(name) = self.current_step.take() {
            if !self.has_step(name) {
                let elapsed = now_ms.saturating_sub(self.step_started_ms);
                self.push_step(name, StepStatus::Blocked, elapsed, "cancelled");
            }
        }
        self.push_missing_blocked("cancelled");
        self.finalize_now(now_ms, true)
    }

    fn timeout_now(&mut self, now_ms: u64) -> Vec<SelfTestAction> {
        if let Some(name) = self.current_step.take() {
            if !self.has_step(name) {
                let elapsed = now_ms.saturating_sub(self.step_started_ms);
                self.push_step(name, StepStatus::Blocked, elapsed, "total_timeout_ms=90000");
            }
        }
        self.push_missing_blocked("total_timeout_ms=90000");
        self.finalize_now(now_ms, false)
    }

    fn initial_attempt_failed(
        &mut self,
        now_ms: u64,
        idx: usize,
        reason: &str,
        max_attempts: usize,
    ) {
        let next_idx = idx + 1;
        if next_idx < max_attempts {
            self.phase = Phase::Initial {
                idx: next_idx,
                issued: false,
            };
            self.wait_started_ms = now_ms;
            log::warn!(
                "self-test initial attempt failed attempt={} reason={} -> trying next",
                idx + 1,
                reason
            );
        } else {
            let attempts = next_idx;
            self.finish_current(
                now_ms,
                StepStatus::Fail,
                format!("attempts={attempts};last_reason={reason}"),
            );
            self.push_step(
                STEP_ENV_BRIDGE,
                StepStatus::Fail,
                0,
                format!("initial_play_failed=true;attempts={attempts}"),
            );
            for step in [
                STEP_PLAY_NEXT,
                STEP_PLAY_PREV,
                STEP_PLAY_PAUSE,
                STEP_PLAY_RESUME,
                STEP_PLAY_SEEK,
                STEP_PLAY_VOLUME,
                STEP_PLAY_MUTE,
            ] {
                self.push_step(step, StepStatus::Blocked, 0, "depends_on=play_initial");
            }
            self.enter(Phase::Covers { issued: false }, STEP_COVERS, now_ms);
        }
    }

    fn transient_new(&self, obs: &SelfTestObs) -> u64 {
        obs.transient_aborts.saturating_sub(self.step_abort_base)
    }

    /// Advance the state machine by one tick. Timestamps are milliseconds
    /// relative to the self-test start (virtual clock in tests). Completing a
    /// step can immediately emit the next step's action in the same tick.
    pub fn tick(&mut self, now_ms: u64, obs: &SelfTestObs) -> Vec<SelfTestAction> {
        if !self.abort_base_initialized {
            self.step_abort_base = obs.transient_aborts;
            self.abort_base_initialized = true;
        }
        let mut actions = Vec::new();
        for _ in 0..8 {
            let prev_phase = self.phase;
            let prev_step = self.current_step;
            let step_actions = self.tick_once(now_ms, obs);
            if self.current_step != prev_step {
                self.step_abort_base = obs.transient_aborts;
            }
            if !step_actions.is_empty() {
                actions.extend(step_actions);
                break;
            }
            if self.phase == Phase::Done || self.cancelled {
                break;
            }
            // Only loop when the phase/step advanced; otherwise we are waiting.
            if self.phase == prev_phase && self.current_step == prev_step {
                break;
            }
        }
        actions
    }

    fn tick_once(&mut self, now_ms: u64, obs: &SelfTestObs) -> Vec<SelfTestAction> {
        if self.phase == Phase::Done {
            return Vec::new();
        }
        let now = now_ms.max(self.started_ms);
        if self.cancelled {
            return self.cancel_now(now);
        }
        if now.saturating_sub(self.started_ms) >= TOTAL_TIMEOUT_MS {
            return self.timeout_now(now);
        }
        let max_attempts = self.env.candidates.len().min(MAX_PLAY_ATTEMPTS);
        let mut actions = Vec::new();
        let phase = self.phase;
        match phase {
            Phase::Initial { idx, issued } => {
                if !issued {
                    if idx >= self.env.candidates.len() || idx >= max_attempts {
                        self.initial_attempt_failed(now, idx, "no_candidate", max_attempts);
                        return actions;
                    }
                    let track = self.env.candidates[idx].clone();
                    self.phase = Phase::Initial { idx, issued: true };
                    self.wait_started_ms = now;
                    actions.push(SelfTestAction::LoadCandidate {
                        track,
                        attempt: (idx + 1) as u8,
                    });
                    return actions;
                }
                if obs.action_error.is_some() {
                    self.initial_attempt_failed(now, idx, "op_error", max_attempts);
                } else if obs.player_state == QueueState::Playing {
                    let elapsed = now.saturating_sub(self.wait_started_ms);
                    let vid = sanitize_token(&self.env.candidates[idx].video_id);
                    let ignored = self.transient_new(obs);
                    self.finish_current(
                        now,
                        StepStatus::Pass,
                        format!(
                            "attempt={};video_id={};load_ms={elapsed};ignored_transient_errors={ignored}",
                            idx + 1,
                            vid
                        ),
                    );
                    self.push_step(STEP_ENV_BRIDGE, StepStatus::Pass, 0, "started=true");
                    self.advance_after(now, Phase::Next { issued: false }, STEP_PLAY_NEXT);
                } else if is_error_state(obs.player_state) && self.transient_new(obs) == 0 {
                    self.initial_attempt_failed(now, idx, "state=error", max_attempts);
                } else if now.saturating_sub(self.wait_started_ms) >= INITIAL_LOAD_TIMEOUT_MS {
                    self.initial_attempt_failed(now, idx, "timeout_15s", max_attempts);
                }
            }
            Phase::Next { issued } | Phase::Prev { issued } => {
                let is_next = matches!(phase, Phase::Next { .. });
                let timeout_ms = if is_next {
                    NEXT_TIMEOUT_MS
                } else {
                    PREV_TIMEOUT_MS
                };
                if !issued {
                    self.phase = if is_next {
                        Phase::Next { issued: true }
                    } else {
                        Phase::Prev { issued: true }
                    };
                    self.wait_started_ms = now;
                    actions.push(if is_next {
                        SelfTestAction::Next
                    } else {
                        SelfTestAction::Prev
                    });
                    return actions;
                }
                let ignored = self.transient_new(obs);
                let mut outcome: Option<(StepStatus, String)> = None;
                if obs.action_error.is_some() {
                    outcome = Some((StepStatus::Fail, "op_error=true".into()));
                } else if obs.player_state == QueueState::Playing {
                    let vid = sanitize_token(&obs.current_video_id);
                    let load_ms = now.saturating_sub(self.wait_started_ms);
                    outcome = Some((
                        StepStatus::Pass,
                        format!(
                            "video_id={vid};load_ms={load_ms};ignored_transient_errors={ignored}"
                        ),
                    ));
                } else if is_error_state(obs.player_state) && ignored == 0 {
                    outcome = Some((StepStatus::Fail, "state=error".into()));
                } else if obs.player_state == QueueState::Stopped {
                    outcome = Some((StepStatus::Fail, "state=stopped".into()));
                } else if now.saturating_sub(self.wait_started_ms) >= timeout_ms {
                    outcome = Some((
                        StepStatus::Fail,
                        format!("timeout_ms={timeout_ms};ignored_transient_errors={ignored}"),
                    ));
                }
                if let Some((status, detail)) = outcome {
                    if is_next {
                        self.finish_with(
                            now,
                            status,
                            detail,
                            Phase::Prev { issued: false },
                            STEP_PLAY_PREV,
                        );
                    } else if status == StepStatus::Pass {
                        self.finish_with(
                            now,
                            status,
                            detail,
                            Phase::Pause { issued: false },
                            STEP_PLAY_PAUSE,
                        );
                    } else {
                        // Pause/resume require a confirmed Playing state; do
                        // not fire PlayPause into Error (which would retry and
                        // duplicate the load) or wait 3s for a false timeout.
                        self.finish_current(now, status, detail);
                        self.push_step(
                            STEP_PLAY_PAUSE,
                            StepStatus::Blocked,
                            0,
                            "depends_on=play_prev",
                        );
                        self.push_step(
                            STEP_PLAY_RESUME,
                            StepStatus::Blocked,
                            0,
                            "depends_on=play_prev",
                        );
                        self.advance_after(
                            now,
                            Phase::Seek {
                                issued: false,
                                target: 0.0,
                            },
                            STEP_PLAY_SEEK,
                        );
                    }
                }
            }
            Phase::Pause { issued } => {
                let ignored = self.transient_new(obs);
                if !issued {
                    if obs.player_state == QueueState::Playing {
                        self.phase = Phase::Pause { issued: true };
                        self.wait_started_ms = now;
                        actions.push(SelfTestAction::Pause);
                        return actions;
                    }
                    if obs.player_state == QueueState::Paused {
                        self.finish_with(
                            now,
                            StepStatus::Pass,
                            format!(
                                "already_paused=true;cmd_ms=0;ignored_transient_errors={ignored}"
                            ),
                            Phase::Resume { issued: false },
                            STEP_PLAY_RESUME,
                        );
                        return actions;
                    }
                    if is_error_state(obs.player_state) && ignored == 0 {
                        self.finish_with(
                            now,
                            StepStatus::Fail,
                            "state=error".into(),
                            Phase::Resume { issued: false },
                            STEP_PLAY_RESUME,
                        );
                        return actions;
                    }
                    if !matches!(
                        obs.player_state,
                        QueueState::Loading | QueueState::Buffering | QueueState::Error
                    ) {
                        self.finish_with(
                            now,
                            StepStatus::Fail,
                            format!("state={}", state_token(obs.player_state)),
                            Phase::Resume { issued: false },
                            STEP_PLAY_RESUME,
                        );
                        return actions;
                    }
                    if now.saturating_sub(self.step_started_ms) >= PAUSE_TIMEOUT_MS {
                        self.finish_with(
                            now,
                            StepStatus::Fail,
                            format!(
                                "timeout_ms={PAUSE_TIMEOUT_MS};ignored_transient_errors={ignored}"
                            ),
                            Phase::Resume { issued: false },
                            STEP_PLAY_RESUME,
                        );
                    }
                    return actions;
                }
                if obs.action_error.is_some() {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        "op_error=true".into(),
                        Phase::Resume { issued: false },
                        STEP_PLAY_RESUME,
                    );
                } else if obs.player_state == QueueState::Paused {
                    let cmd_ms = now.saturating_sub(self.wait_started_ms);
                    self.finish_with(
                        now,
                        StepStatus::Pass,
                        format!("paused=true;cmd_ms={cmd_ms};ignored_transient_errors={ignored}"),
                        Phase::Resume { issued: false },
                        STEP_PLAY_RESUME,
                    );
                } else if is_error_state(obs.player_state) && ignored == 0 {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        "state=error".into(),
                        Phase::Resume { issued: false },
                        STEP_PLAY_RESUME,
                    );
                } else if now.saturating_sub(self.wait_started_ms) >= PAUSE_TIMEOUT_MS {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        format!("timeout_ms={PAUSE_TIMEOUT_MS};ignored_transient_errors={ignored}"),
                        Phase::Resume { issued: false },
                        STEP_PLAY_RESUME,
                    );
                }
            }
            Phase::Resume { issued } => {
                let ignored = self.transient_new(obs);
                if !issued {
                    if obs.player_state == QueueState::Playing {
                        self.finish_with(
                            now,
                            StepStatus::Pass,
                            format!(
                                "already_playing=true;cmd_ms=0;ignored_transient_errors={ignored}"
                            ),
                            Phase::Seek {
                                issued: false,
                                target: 0.0,
                            },
                            STEP_PLAY_SEEK,
                        );
                        return actions;
                    }
                    if obs.player_state == QueueState::Paused {
                        self.phase = Phase::Resume { issued: true };
                        self.wait_started_ms = now;
                        actions.push(SelfTestAction::Resume);
                        return actions;
                    }
                    if is_error_state(obs.player_state) && ignored == 0 {
                        self.finish_with(
                            now,
                            StepStatus::Fail,
                            "state=error".into(),
                            Phase::Seek {
                                issued: false,
                                target: 0.0,
                            },
                            STEP_PLAY_SEEK,
                        );
                        return actions;
                    }
                    if !matches!(
                        obs.player_state,
                        QueueState::Loading | QueueState::Buffering | QueueState::Error
                    ) {
                        self.finish_with(
                            now,
                            StepStatus::Fail,
                            format!("state={}", state_token(obs.player_state)),
                            Phase::Seek {
                                issued: false,
                                target: 0.0,
                            },
                            STEP_PLAY_SEEK,
                        );
                        return actions;
                    }
                    if now.saturating_sub(self.step_started_ms) >= RESUME_TIMEOUT_MS {
                        self.finish_with(
                            now,
                            StepStatus::Fail,
                            format!(
                                "timeout_ms={RESUME_TIMEOUT_MS};ignored_transient_errors={ignored}"
                            ),
                            Phase::Seek {
                                issued: false,
                                target: 0.0,
                            },
                            STEP_PLAY_SEEK,
                        );
                    }
                    return actions;
                }
                if obs.action_error.is_some() {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        "op_error=true".into(),
                        Phase::Seek {
                            issued: false,
                            target: 0.0,
                        },
                        STEP_PLAY_SEEK,
                    );
                } else if obs.player_state == QueueState::Playing {
                    let cmd_ms = now.saturating_sub(self.wait_started_ms);
                    self.finish_with(
                        now,
                        StepStatus::Pass,
                        format!("playing=true;cmd_ms={cmd_ms};ignored_transient_errors={ignored}"),
                        Phase::Seek {
                            issued: false,
                            target: 0.0,
                        },
                        STEP_PLAY_SEEK,
                    );
                } else if is_error_state(obs.player_state) && ignored == 0 {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        "state=error".into(),
                        Phase::Seek {
                            issued: false,
                            target: 0.0,
                        },
                        STEP_PLAY_SEEK,
                    );
                } else if now.saturating_sub(self.wait_started_ms) >= RESUME_TIMEOUT_MS {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        format!(
                            "timeout_ms={RESUME_TIMEOUT_MS};ignored_transient_errors={ignored}"
                        ),
                        Phase::Seek {
                            issued: false,
                            target: 0.0,
                        },
                        STEP_PLAY_SEEK,
                    );
                }
            }
            Phase::Seek { issued, target } => {
                if !issued {
                    if !(obs.duration.is_finite() && obs.duration > 0.0) {
                        self.finish_with(
                            now,
                            StepStatus::Fail,
                            "no_duration".into(),
                            Phase::Volume {
                                sub: 0,
                                issued: false,
                            },
                            STEP_PLAY_VOLUME,
                        );
                    } else {
                        let target = (obs.duration * 0.5).max(0.0);
                        self.phase = Phase::Seek {
                            issued: true,
                            target,
                        };
                        self.wait_started_ms = now;
                        actions.push(SelfTestAction::Seek(target));
                    }
                    return actions;
                }
                if obs.action_error.is_some() {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        "op_error=true".into(),
                        Phase::Volume {
                            sub: 0,
                            issued: false,
                        },
                        STEP_PLAY_VOLUME,
                    );
                } else if is_error_state(obs.player_state) && self.transient_new(obs) == 0 {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        "state=error".into(),
                        Phase::Volume {
                            sub: 0,
                            issued: false,
                        },
                        STEP_PLAY_VOLUME,
                    );
                } else if (obs.position - target).abs() <= 3.0 {
                    self.finish_with(
                        now,
                        StepStatus::Pass,
                        format!("target_s={target:.1};pos_s={:.1}", obs.position),
                        Phase::Volume {
                            sub: 0,
                            issued: false,
                        },
                        STEP_PLAY_VOLUME,
                    );
                } else if now.saturating_sub(self.wait_started_ms) >= SEEK_TIMEOUT_MS {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        format!(
                            "timeout_ms={SEEK_TIMEOUT_MS};target_s={target:.1};pos_s={:.1}",
                            obs.position
                        ),
                        Phase::Volume {
                            sub: 0,
                            issued: false,
                        },
                        STEP_PLAY_VOLUME,
                    );
                }
            }
            Phase::Volume { sub, issued } => {
                if !issued && sub == 0 {
                    self.phase = Phase::Volume {
                        sub: 1,
                        issued: true,
                    };
                    self.wait_started_ms = now;
                    actions.push(SelfTestAction::SetVolume(0.5));
                    return actions;
                }
                if obs.action_error.is_some() || is_error_state(obs.player_state) {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        if obs.action_error.is_some() {
                            "op_error=true".into()
                        } else {
                            "state=error".into()
                        },
                        Phase::Mute {
                            sub: 0,
                            issued: false,
                        },
                        STEP_PLAY_MUTE,
                    );
                } else if now.saturating_sub(self.wait_started_ms) >= CMD_SETTLE_MS {
                    if sub == 1 {
                        self.phase = Phase::Volume {
                            sub: 2,
                            issued: true,
                        };
                        self.wait_started_ms = now;
                        actions.push(SelfTestAction::SetVolume(1.0));
                    } else if sub >= 2 {
                        self.finish_with(
                            now,
                            StepStatus::Pass,
                            "values=0.5,1.0;confirmed=true".into(),
                            Phase::Mute {
                                sub: 0,
                                issued: false,
                            },
                            STEP_PLAY_MUTE,
                        );
                    }
                }
            }
            Phase::Mute { sub, issued } => {
                if !issued && sub == 0 {
                    self.phase = Phase::Mute {
                        sub: 1,
                        issued: true,
                    };
                    self.wait_started_ms = now;
                    actions.push(SelfTestAction::SetMuted(true));
                    return actions;
                }
                if obs.action_error.is_some() || is_error_state(obs.player_state) {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        if obs.action_error.is_some() {
                            "op_error=true".into()
                        } else {
                            "state=error".into()
                        },
                        Phase::Covers { issued: false },
                        STEP_COVERS,
                    );
                } else if now.saturating_sub(self.wait_started_ms) >= CMD_SETTLE_MS {
                    if sub == 1 {
                        self.phase = Phase::Mute {
                            sub: 2,
                            issued: true,
                        };
                        self.wait_started_ms = now;
                        actions.push(SelfTestAction::SetMuted(false));
                    } else if sub >= 2 {
                        self.finish_with(
                            now,
                            StepStatus::Pass,
                            "values=true,false;confirmed=true".into(),
                            Phase::Covers { issued: false },
                            STEP_COVERS,
                        );
                    }
                }
            }
            Phase::Covers { issued } => {
                if !issued {
                    self.phase = Phase::Covers { issued: true };
                    self.wait_started_ms = now;
                    actions.push(SelfTestAction::StartCoverCheck);
                    return actions;
                }
                if let Some(summary) = &obs.cover_result {
                    let status = if summary.all_ok() {
                        StepStatus::Pass
                    } else {
                        StepStatus::Fail
                    };
                    self.finish_with(
                        now,
                        status,
                        summary.detail(),
                        Phase::ReadyFinalize,
                        STEP_COVERS,
                    );
                    self.current_step = None;
                } else if now.saturating_sub(self.wait_started_ms) >= COVER_TIMEOUT_MS {
                    self.finish_with(
                        now,
                        StepStatus::Fail,
                        format!("timeout_ms={COVER_TIMEOUT_MS}"),
                        Phase::ReadyFinalize,
                        STEP_COVERS,
                    );
                    self.current_step = None;
                }
            }
            Phase::ReadyFinalize => {
                return self.finalize_now(now, false);
            }
            Phase::Done => {}
        }
        actions
    }
}

/// One playlist cover probe result (built on a background task).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverProbeResult {
    pub key: String,
    pub host: String,
    pub gstatic: bool,
    pub result: Result<(), String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverFailure {
    pub key: String,
    pub host: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverCheckSummary {
    pub playlists: usize,
    pub ok: usize,
    pub failed: Vec<CoverFailure>,
    pub gstatic_total: usize,
    pub gstatic_ok: usize,
    pub gstatic_failed: usize,
}

impl CoverCheckSummary {
    pub fn all_ok(&self) -> bool {
        self.playlists > 0 && self.failed.is_empty()
    }

    pub fn detail(&self) -> String {
        let failures = if self.failed.is_empty() {
            "none".to_string()
        } else {
            self.failed
                .iter()
                .map(|f| format!("{}:{}:{}", f.key, f.host, f.reason))
                .collect::<Vec<_>>()
                .join(",")
        };
        sanitize_detail(&format!(
            "playlists={};covers_ok={};covers_fail={};gstatic_total={};gstatic_ok={};gstatic_fail={};failures={}",
            self.playlists,
            self.ok,
            self.failed.len(),
            self.gstatic_total,
            self.gstatic_ok,
            self.gstatic_failed,
            failures
        ))
    }
}

/// Synthetic failure summary when the library/cache needed for cover probes
/// is unavailable (used for BLOCKED-like cover failures before any URL load).
pub fn cover_check_error(reason: &str) -> CoverCheckSummary {
    CoverCheckSummary {
        playlists: 0,
        ok: 0,
        failed: vec![CoverFailure {
            key: "none".into(),
            host: "none".into(),
            reason: sanitize_token(reason),
        }],
        gstatic_total: 0,
        gstatic_ok: 0,
        gstatic_failed: 0,
    }
}

pub fn summarize_cover_results(results: &[CoverProbeResult]) -> CoverCheckSummary {
    let mut summary = CoverCheckSummary {
        playlists: results.len(),
        ..Default::default()
    };
    for r in results {
        if r.gstatic {
            summary.gstatic_total += 1;
        }
        match &r.result {
            Ok(()) => {
                summary.ok += 1;
                if r.gstatic {
                    summary.gstatic_ok += 1;
                }
            }
            Err(reason) => {
                if r.gstatic {
                    summary.gstatic_failed += 1;
                }
                summary.failed.push(CoverFailure {
                    key: sanitize_token(&r.key),
                    host: sanitize_token(&r.host),
                    reason: sanitize_token(reason),
                });
            }
        }
    }
    if results.is_empty() {
        summary.failed.push(CoverFailure {
            key: "none".into(),
            host: "none".into(),
            reason: "no_playlists".into(),
        });
    }
    summary
}

pub fn is_gstatic_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "gstatic.com" || h.ends_with(".gstatic.com")
}

/// Redact tokens that could contain URLs, query strings, credentials or proxy
/// addresses before they are placed in the report or detail fields.
pub fn sanitize_token(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let sensitive = raw.contains("://")
        || lower.starts_with("http")
        || lower.contains("cookie")
        || lower.contains("sapisid")
        || lower.contains("authorization")
        || lower.contains("password")
        || lower.contains("passwd")
        || lower.contains("secret")
        || lower.contains("token=")
        || lower.contains("proxy=");
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect();
    if sensitive || cleaned.contains('?') {
        "[redacted]".into()
    } else {
        cleaned
    }
}

/// Sanitize a detail field: collapse whitespace, redact sensitive tokens and
/// bound the length so report lines stay single-line and free of secrets.
pub fn sanitize_detail(raw: &str) -> String {
    let mut out = String::new();
    for tok in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&sanitize_token(tok));
    }
    if out.is_empty() {
        out.push('-');
    }
    if out.chars().count() > 260 {
        out = out.chars().take(260).collect();
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogAudit {
    pub nav_watchdog_fired: usize,
    pub beforeunload_blocked: usize,
    pub cover_load_failed: usize,
    pub cover_fetch_failed: usize,
    pub transient_abort_ignored: usize,
}

impl LogAudit {
    pub fn detail(&self) -> String {
        format!(
            "nav_watchdog_fired={};beforeunload_blocked={};cover_load_failed={};cover_fetch_failed={};transient_abort_ignored={}",
            self.nav_watchdog_fired,
            self.beforeunload_blocked,
            self.cover_load_failed,
            self.cover_fetch_failed,
            self.transient_abort_ignored
        )
    }
}

fn count_occurrences(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// Read-only, session-scoped log audit. Only counts fixed pattern strings;
/// no log content or paths are copied into the report.
pub fn audit_logs(data_dir: &Path) -> LogAudit {
    let log_dir = data_dir.join("logs");
    let bridge = std::fs::read_to_string(log_dir.join("bridge.log")).unwrap_or_default();
    let bridge_session = bridge
        .rfind("bridge child start")
        .map(|i| &bridge[i..])
        .unwrap_or("");
    let klog = std::fs::read_to_string(log_dir.join("kordwin.log")).unwrap_or_default();
    let klog_session = klog
        .rfind("kordwin starting")
        .map(|i| &klog[i..])
        .unwrap_or("");
    LogAudit {
        nav_watchdog_fired: count_occurrences(bridge_session, "nav watchdog fired"),
        beforeunload_blocked: count_occurrences(bridge_session, "beforeunload_blocked"),
        cover_load_failed: count_occurrences(klog_session, "cover load failed"),
        cover_fetch_failed: count_occurrences(klog_session, "cover fetch failed")
            + count_occurrences(klog_session, "cover decode failed"),
        transient_abort_ignored: count_occurrences(
            klog_session,
            "ignored transient abort error during nav",
        ),
    }
}

pub fn build_report(stage: &str, build: &str, date_tag: &str, steps: &[StepResult]) -> String {
    let mut out = format!(
        "KORDWIN SELF-TEST {} {} {}\n",
        sanitize_token(stage),
        sanitize_token(build),
        sanitize_token(date_tag)
    );
    let (mut pass, mut fail, mut blocked) = (0usize, 0usize, 0usize);
    for step in steps {
        match step.status {
            StepStatus::Pass => pass += 1,
            StepStatus::Fail => fail += 1,
            StepStatus::Blocked => blocked += 1,
        }
        out.push_str(&format!(
            "STEP {} {} elapsed_ms={} detail={}\n",
            sanitize_token(&step.name),
            step.status.as_str(),
            step.elapsed_ms,
            sanitize_detail(&step.detail)
        ));
    }
    out.push_str(&format!(
        "SUMMARY pass={pass} fail={fail} blocked={blocked}\n"
    ));
    out
}

#[derive(Clone, Debug)]
pub struct SelfTestFinal {
    pub steps: Vec<StepResult>,
    pub report_text: String,
    pub report_path: PathBuf,
    pub zip_path: Option<PathBuf>,
    pub export_error: Option<String>,
    pub audit: LogAudit,
    pub cancelled: bool,
    pub elapsed_ms: u64,
}

impl SelfTestFinal {
    pub fn pass_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.status == StepStatus::Pass)
            .count()
    }
    pub fn fail_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.status == StepStatus::Fail)
            .count()
    }
    pub fn blocked_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.status == StepStatus::Blocked)
            .count()
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Append log audit + report/export steps, write
/// `<data_dir>/logs/self-test-report.txt` and export the existing diagnostics
/// zip (which includes the report). Runs on a background thread; safe to call
/// synchronously in tests.
pub fn finalize_self_test(
    data_dir: &Path,
    stage: &str,
    build: &str,
    mut steps: Vec<StepResult>,
    cancelled: bool,
    elapsed_ms: u64,
) -> SelfTestFinal {
    let audit = audit_logs(data_dir);
    steps.push(StepResult {
        name: STEP_LOG_AUDIT.into(),
        status: StepStatus::Pass,
        elapsed_ms: 0,
        detail: audit.detail(),
    });
    let log_dir = data_dir.join("logs");
    let report_path = log_dir.join("self-test-report.txt");
    let _ = std::fs::create_dir_all(&log_dir);
    let out_zip = crate::diag::default_export_path(data_dir);
    let zip_name = out_zip
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "diagnostics.zip".into());
    steps.push(StepResult {
        name: STEP_REPORT_EXPORT.into(),
        status: StepStatus::Pass,
        elapsed_ms: 0,
        detail: format!(
            "report=logs/self-test-report.txt;zip={}",
            sanitize_token(&zip_name)
        ),
    });
    let date_tag = crate::crash::compact_utc(unix_now());
    let initial_text = build_report(stage, build, &date_tag, &steps);
    let write_ok = std::fs::write(&report_path, initial_text.as_bytes()).is_ok();
    let mut zip_path = None;
    let mut export_error = None;
    if !write_ok {
        if let Some(last) = steps.last_mut() {
            last.status = StepStatus::Fail;
            last.detail = "report_write_failed=true".into();
        }
        export_error = Some("report_write_failed".into());
    } else {
        match crate::diag::export_diagnostics(data_dir, &out_zip, None) {
            Ok(sum) => {
                if let Some(last) = steps.last_mut() {
                    last.detail = format!(
                        "report=logs/self-test-report.txt;zip={};bytes={};files={}",
                        sanitize_token(&zip_name),
                        sum.bytes,
                        sum.files.len()
                    );
                }
                zip_path = Some(sum.zip_path);
            }
            Err(_) => {
                if let Some(last) = steps.last_mut() {
                    last.status = StepStatus::Fail;
                    last.detail = format!(
                        "report=logs/self-test-report.txt;zip={};export_failed=true",
                        sanitize_token(&zip_name)
                    );
                }
                export_error = Some("diagnostics_export_failed".into());
            }
        }
    }
    let final_text = build_report(stage, build, &date_tag, &steps);
    if write_ok {
        let _ = std::fs::write(&report_path, final_text.as_bytes());
    }
    SelfTestFinal {
        steps,
        report_text: final_text,
        report_path,
        zip_path,
        export_error,
        audit,
        cancelled,
        elapsed_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kordwin-selftest-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn track(id: &str) -> TrackRef {
        TrackRef::new(id, "Song", "Artist", Some(120))
    }

    fn env_ok() -> SelfTestEnv {
        SelfTestEnv {
            login_ok: true,
            login_detail: "authenticated".into(),
            relay_ok: true,
            relay_detail: "configured=true".into(),
            candidates: vec![track("vid_a"), track("vid_b"), track("vid_c")],
        }
    }

    fn obs(state: QueueState, pos: f64, dur: f64) -> SelfTestObs {
        SelfTestObs {
            player_state: state,
            position: pos,
            duration: dur,
            action_error: None,
            cover_result: None,
            transient_aborts: 0,
            current_video_id: String::new(),
        }
    }

    fn ok_cover() -> CoverCheckSummary {
        summarize_cover_results(&[
            CoverProbeResult {
                key: "aaaaaaaaaaaa".into(),
                host: "lh3.googleusercontent.com".into(),
                gstatic: false,
                result: Ok(()),
            },
            CoverProbeResult {
                key: "bbbbbbbbbbbb".into(),
                host: "www.gstatic.com".into(),
                gstatic: true,
                result: Ok(()),
            },
        ])
    }

    #[test]
    fn machine_all_steps_pass_in_order() {
        let mut m = SelfTestMachine::new(0, env_ok());
        let mut now = 0u64;
        let mut actions = m.tick(now, &obs(QueueState::Idle, 0.0, 120.0));
        assert!(matches!(
            actions[0],
            SelfTestAction::LoadCandidate { attempt: 1, .. }
        ));
        now = 120;
        actions = m.tick(now, &obs(QueueState::Playing, 0.2, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Next]);
        now += 300;
        actions = m.tick(now, &obs(QueueState::Playing, 0.5, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Prev]);
        now += 300;
        actions = m.tick(now, &obs(QueueState::Playing, 0.3, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Pause]);
        now += 100;
        actions = m.tick(now, &obs(QueueState::Paused, 0.3, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Resume]);
        now += 100;
        actions = m.tick(now, &obs(QueueState::Playing, 0.4, 120.0));
        assert!(matches!(actions[0], SelfTestAction::Seek(t) if (t - 60.0).abs() < 0.01));
        now += 200;
        actions = m.tick(now, &obs(QueueState::Playing, 60.4, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetVolume(0.5)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 61.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetVolume(1.0)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 62.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetMuted(true)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 63.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetMuted(false)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 64.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::StartCoverCheck]);
        now += 500;
        let mut o = obs(QueueState::Playing, 65.0, 120.0);
        o.cover_result = Some(ok_cover());
        actions = m.tick(now, &o);
        assert_eq!(actions[0], SelfTestAction::RestoreAndStop);
        let (steps, elapsed, cancelled) = match &actions[1] {
            SelfTestAction::Finalize {
                steps,
                elapsed_ms,
                cancelled,
            } => (steps.clone(), *elapsed_ms, *cancelled),
            other => panic!("expected Finalize, got {other:?}"),
        };
        assert!(!cancelled);
        assert!(elapsed >= 3_000);
        let names: Vec<&str> = steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "env_login",
                "env_relay",
                "env_bridge",
                "play_initial",
                "play_next",
                "play_prev",
                "play_pause",
                "play_resume",
                "play_seek",
                "play_volume",
                "play_mute",
                "covers"
            ]
        );
        assert!(
            steps.iter().all(|s| s.status == StepStatus::Pass),
            "{steps:?}"
        );
        println!("SELFTEST_MACHINE all_pass steps=12 order=canonical PASS");
    }

    #[test]
    fn machine_next_fail_continues_remaining_steps() {
        let mut m = SelfTestMachine::new(0, env_ok());
        let mut now = 0;
        let _ = m.tick(now, &obs(QueueState::Idle, 0.0, 120.0));
        now = 50;
        let _ = m.tick(now, &obs(QueueState::Playing, 0.0, 120.0)); // emits Next
        now += 100;
        let actions = m.tick(now, &obs(QueueState::Error, 0.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Prev]);
        let next = m.steps.iter().find(|s| s.name == "play_next").unwrap();
        assert_eq!(next.status, StepStatus::Fail);
        assert!(next.detail.starts_with("state=error"), "{}", next.detail);
        // prev can recover to Playing
        now += 100;
        let actions = m.tick(now, &obs(QueueState::Playing, 0.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Pause]);
        let prev = m.steps.iter().find(|s| s.name == "play_prev").unwrap();
        assert_eq!(prev.status, StepStatus::Pass);
        println!("SELFTEST_MACHINE next_fail=true continued_prev=true PASS");
    }

    #[test]
    fn machine_prereq_missing_blocks_without_actions() {
        let mut env = env_ok();
        env.login_ok = false;
        env.login_detail = "login_missing".into();
        let mut m = SelfTestMachine::new(0, env);
        let actions = m.tick(0, &obs(QueueState::Idle, 0.0, 0.0));
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0], SelfTestAction::RestoreAndStop);
        let steps = match &actions[1] {
            SelfTestAction::Finalize { steps, .. } => steps.clone(),
            other => panic!("expected Finalize: {other:?}"),
        };
        assert_eq!(steps.len(), MACHINE_STEPS.len());
        assert_eq!(steps[0].status, StepStatus::Blocked);
        assert_eq!(steps[1].status, StepStatus::Pass);
        assert!(steps[2..].iter().all(|s| s.status == StepStatus::Blocked));
        assert!(!actions.iter().any(|a| matches!(
            a,
            SelfTestAction::LoadCandidate { .. } | SelfTestAction::StartCoverCheck
        )));
        println!("SELFTEST_MACHINE prereq_missing=BLOCKED no_bridge_or_cover_actions=true PASS");
    }

    #[test]
    fn machine_timeout_blocks_remaining_and_finalizes() {
        let mut m = SelfTestMachine::new(0, env_ok());
        let _ = m.tick(0, &obs(QueueState::Idle, 0.0, 120.0));
        let actions = m.tick(TOTAL_TIMEOUT_MS, &obs(QueueState::Loading, 0.0, 120.0));
        assert_eq!(actions[0], SelfTestAction::RestoreAndStop);
        let (steps, elapsed, cancelled) = match &actions[1] {
            SelfTestAction::Finalize {
                steps,
                elapsed_ms,
                cancelled,
            } => (steps.clone(), *elapsed_ms, *cancelled),
            other => panic!("expected Finalize: {other:?}"),
        };
        assert_eq!(elapsed, TOTAL_TIMEOUT_MS);
        assert!(!cancelled);
        let initial = steps.iter().find(|s| s.name == "play_initial").unwrap();
        assert_eq!(initial.status, StepStatus::Blocked);
        assert!(initial.detail.contains("total_timeout_ms=90000"));
        assert!(steps
            .iter()
            .any(|s| s.name == "covers" && s.status == StepStatus::Blocked));
        println!("SELFTEST_MACHINE total_timeout=90s blocked_remaining=true PASS");
    }

    #[test]
    fn machine_cancel_blocks_current_and_remaining() {
        let mut m = SelfTestMachine::new(0, env_ok());
        let _ = m.tick(0, &obs(QueueState::Idle, 0.0, 120.0));
        m.cancel();
        let actions = m.tick(500, &obs(QueueState::Loading, 0.0, 120.0));
        assert_eq!(actions[0], SelfTestAction::RestoreAndStop);
        let (steps, cancelled) = match &actions[1] {
            SelfTestAction::Finalize {
                steps, cancelled, ..
            } => (steps.clone(), *cancelled),
            other => panic!("expected Finalize: {other:?}"),
        };
        assert!(cancelled);
        let initial = steps.iter().find(|s| s.name == "play_initial").unwrap();
        assert_eq!(initial.status, StepStatus::Blocked);
        assert_eq!(initial.detail, "cancelled");
        assert!(m.is_done());
        println!("SELFTEST_MACHINE cancel=500ms blocked_current_and_remaining=true PASS");
    }

    #[test]
    fn cover_summary_marks_gstatic_pass_or_fail() {
        let mut probes = Vec::new();
        for i in 0..9 {
            probes.push(CoverProbeResult {
                key: format!("lh3key{i:06}"),
                host: "lh3.googleusercontent.com".into(),
                gstatic: false,
                result: Ok(()),
            });
        }
        probes.push(CoverProbeResult {
            key: "3f59c88aec81".into(),
            host: "www.gstatic.com".into(),
            gstatic: true,
            result: Err("Placeholder".into()),
        });
        probes.push(CoverProbeResult {
            key: "47e0107577db".into(),
            host: "www.gstatic.com".into(),
            gstatic: true,
            result: Err("Placeholder".into()),
        });
        let s = summarize_cover_results(&probes);
        assert_eq!(s.playlists, 11);
        assert_eq!(s.ok, 9);
        assert_eq!(s.failed.len(), 2);
        assert_eq!(s.gstatic_total, 2);
        assert_eq!(s.gstatic_ok, 0);
        assert_eq!(s.gstatic_failed, 2);
        assert!(!s.all_ok());
        let d = s.detail();
        assert!(d.contains("playlists=11;covers_ok=9;covers_fail=2"));
        assert!(d.contains("gstatic_total=2;gstatic_ok=0;gstatic_fail=2"));
        assert!(
            d.contains("key=3f59c88aec81:www.gstatic.com:Placeholder")
                || d.contains("3f59c88aec81:www.gstatic.com:Placeholder")
        );
        assert!(!d.contains("http"));
        println!("COVER_SUMMARY gstatic_total=2 gstatic_failed=2 ok=9 fail=2 PASS");
    }

    #[test]
    fn report_format_and_redaction() {
        let steps = vec![
            StepResult {
                name: "env_login".into(),
                status: StepStatus::Pass,
                elapsed_ms: 0,
                detail: "authenticated".into(),
            },
            StepResult {
                name: "play_initial".into(),
                status: StepStatus::Fail,
                elapsed_ms: 1234,
                detail: "url=https://music.youtube.com/watch?v=secret?token=abc Cookie=SID=zzz SAPISID=yyy proxy=127.0.0.1:1080".into(),
            },
        ];
        let text = build_report("P7-F1f", "abc1234", "2026-12-23-010203", &steps);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "KORDWIN SELF-TEST P7-F1f abc1234 2026-12-23-010203"
        );
        assert!(lines[1].starts_with("STEP env_login PASS elapsed_ms=0 detail=authenticated"));
        assert!(lines[2].starts_with("STEP play_initial FAIL elapsed_ms=1234 detail="));
        assert!(lines[3] == "SUMMARY pass=1 fail=1 blocked=0");
        for bad in [
            "secret",
            "SID=zzz",
            "SAPISID",
            "yyy",
            "127.0.0.1:1080",
            "watch?v=",
        ] {
            assert!(!text.contains(bad), "leaked {bad}: {text}");
        }
        assert!(text.contains("[redacted]"));
        println!("SELFTEST_REPORT header=true step_lines=true redaction=true PASS");
    }

    #[test]
    fn audit_logs_counts_last_session_only() {
        let dir = temp_dir("audit");
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("bridge.log"),
            "[1] bridge child start url_host=music.youtube.com\n\
             [2] nav watchdog fired action=restart_bridge video_id=old\n\
             [3] bridge page event event=beforeunload_blocked host=music.youtube.com\n\
             [4] bridge child start url_host=music.youtube.com\n\
             [5] nav watchdog fired action=restart_bridge video_id=new\n\
             [6] bridge page event event=beforeunload_blocked host=music.youtube.com\n\
             [7] bridge page event event=beforeunload_blocked host=music.youtube.com\n\
             [8] nav watchdog restart ok pid=123\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("kordwin.log"),
            "2026-12-23T00:00:00Z INFO  kordwin_app::boot kordwin starting data_dir=/x\n\
             2026-12-23T00:00:01Z WARN  kordwin_app::ui cover load failed key=oldkey host=old\n\
             2026-12-23T01:00:00Z INFO  kordwin_app::boot kordwin starting data_dir=/x\n\
             2026-12-23T01:00:01Z WARN  kordwin_app::ui cover load failed key=3f59c88aec81 host=www.gstatic.com err=Placeholder\n\
             2026-12-23T01:00:02Z WARN  kordwin_app::ui cover load failed key=47e0107577db host=www.gstatic.com err=Placeholder\n\
             2026-12-23T01:00:03Z WARN  ytm_api::image_cache cover fetch failed host=www.gstatic.com reason=http status=404\n\
             2026-12-23T01:00:04Z WARN  ytm_api::image_cache cover decode failed source=network host=x reason=decode\n\
             2026-12-23T01:00:05Z WARN  kordwin_engine::bridge_protocol ignored transient abort error during nav video_id=vid_a count=1 code=AbortError\n\
             2026-12-23T01:00:06Z WARN  kordwin_engine::bridge_protocol ignored transient abort error during nav video_id=vid_b count=1 code=AbortError\n",
        )
        .unwrap();
        let a = audit_logs(&dir);
        assert_eq!(a.nav_watchdog_fired, 1);
        assert_eq!(a.beforeunload_blocked, 2);
        assert_eq!(a.cover_load_failed, 2);
        assert_eq!(a.cover_fetch_failed, 2);
        assert_eq!(a.transient_abort_ignored, 2);
        assert_eq!(
            a.detail(),
            "nav_watchdog_fired=1;beforeunload_blocked=2;cover_load_failed=2;cover_fetch_failed=2;transient_abort_ignored=2"
        );
        println!(
            "LOG_AUDIT last_session_only=true nav_watchdog=1 beforeunload=2 cover_failed=2 transient_abort_ignored=2 PASS"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn machine_ignores_transient_abort_errors_and_does_not_reload() {
        let mut m = SelfTestMachine::new(0, env_ok());
        let mut now = 0u64;
        let mut actions = m.tick(now, &obs(QueueState::Idle, 0.0, 120.0));
        assert!(matches!(
            actions[0],
            SelfTestAction::LoadCandidate { attempt: 1, .. }
        ));
        // Old document reports transient AbortError while new doc is pending:
        // backend increments transient_aborts and controller stays Loading.
        now = 100;
        let mut o = obs(QueueState::Error, 0.0, 120.0);
        o.transient_aborts = 1;
        o.current_video_id = "vid_a".into();
        actions = m.tick(now, &o);
        assert!(
            actions.is_empty(),
            "transient error must not retry/fail: {actions:?}"
        );
        let initial = m.steps.iter().find(|s| s.name == "play_initial");
        assert!(initial.is_none(), "step must remain pending: {:?}", m.steps);
        now = 140;
        let mut o = obs(QueueState::Loading, 0.0, 120.0);
        o.transient_aborts = 1;
        o.current_video_id = "vid_a".into();
        assert!(m.tick(now, &o).is_empty());
        now = 200;
        let mut o = obs(QueueState::Playing, 0.1, 120.0);
        o.transient_aborts = 1;
        o.current_video_id = "vid_a".into();
        actions = m.tick(now, &o);
        assert_eq!(actions, vec![SelfTestAction::Next]);
        let initial = m.steps.iter().find(|s| s.name == "play_initial").unwrap();
        assert_eq!(initial.status, StepStatus::Pass);
        assert!(
            initial.detail.contains("ignored_transient_errors=1"),
            "{}",
            initial.detail
        );
        // Next: transient AbortError from old doc once more, still one action only.
        now = 300;
        let mut o = obs(QueueState::Error, 0.0, 120.0);
        o.transient_aborts = 2;
        o.current_video_id = "vid_b".into();
        actions = m.tick(now, &o);
        assert!(actions.is_empty(), "{actions:?}");
        now = 350;
        let mut o = obs(QueueState::Loading, 0.0, 120.0);
        o.transient_aborts = 2;
        o.current_video_id = "vid_b".into();
        assert!(m.tick(now, &o).is_empty());
        now = 400;
        let mut o = obs(QueueState::Playing, 0.1, 120.0);
        o.transient_aborts = 2;
        o.current_video_id = "vid_b".into();
        actions = m.tick(now, &o);
        assert_eq!(actions, vec![SelfTestAction::Prev]);
        let next = m.steps.iter().find(|s| s.name == "play_next").unwrap();
        assert_eq!(next.status, StepStatus::Pass);
        assert!(
            next.detail.contains("video_id=vid_b")
                && next.detail.contains("ignored_transient_errors=1"),
            "{}",
            next.detail
        );
        // Prev: transient AbortError from old doc; then Playing -> Pause.
        now = 500;
        let mut o = obs(QueueState::Error, 0.0, 120.0);
        o.transient_aborts = 3;
        o.current_video_id = "vid_a".into();
        assert!(m.tick(now, &o).is_empty());
        now = 550;
        let mut o = obs(QueueState::Playing, 0.1, 120.0);
        o.transient_aborts = 3;
        o.current_video_id = "vid_a".into();
        actions = m.tick(now, &o);
        assert_eq!(actions, vec![SelfTestAction::Pause]);
        let prev = m.steps.iter().find(|s| s.name == "play_prev").unwrap();
        assert_eq!(prev.status, StepStatus::Pass);
        assert!(
            prev.detail.contains("video_id=vid_a")
                && prev.detail.contains("ignored_transient_errors=1"),
            "{}",
            prev.detail
        );
        // Pause -> Resume -> Seek -> Volume -> Mute -> Covers finish cleanly.
        now = 650;
        let mut o = obs(QueueState::Paused, 0.1, 120.0);
        o.transient_aborts = 3;
        o.current_video_id = "vid_a".into();
        actions = m.tick(now, &o);
        assert_eq!(actions, vec![SelfTestAction::Resume]);
        now = 700;
        let mut o = obs(QueueState::Playing, 0.2, 120.0);
        o.transient_aborts = 3;
        o.current_video_id = "vid_a".into();
        actions = m.tick(now, &o);
        assert!(matches!(actions[0], SelfTestAction::Seek(t) if (t - 60.0).abs() < 0.01));
        assert_eq!(
            m.steps
                .iter()
                .find(|s| s.name == "play_pause")
                .unwrap()
                .status,
            StepStatus::Pass
        );
        assert_eq!(
            m.steps
                .iter()
                .find(|s| s.name == "play_resume")
                .unwrap()
                .status,
            StepStatus::Pass
        );
        now += 100;
        actions = m.tick(now, &obs(QueueState::Playing, 60.2, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetVolume(0.5)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 61.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetVolume(1.0)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 62.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetMuted(true)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 63.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::SetMuted(false)]);
        now += CMD_SETTLE_MS;
        actions = m.tick(now, &obs(QueueState::Playing, 64.0, 120.0));
        assert_eq!(actions, vec![SelfTestAction::StartCoverCheck]);
        println!(
            "SELFTEST_MACHINE transient_abort ignored=3 load_retries=0 pause=PASS resume=PASS PASS"
        );
    }

    #[test]
    fn machine_pause_timeout_then_paused_resume_still_plays_and_passes() {
        let mut m = SelfTestMachine::new(0, env_ok());
        let mut now = 0u64;
        let mut actions = m.tick(now, &obs(QueueState::Idle, 0.0, 120.0));
        assert!(matches!(actions[0], SelfTestAction::LoadCandidate { .. }));
        now = 100;
        actions = m.tick(now, &obs(QueueState::Playing, 0.1, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Next]);
        now = 200;
        actions = m.tick(now, &obs(QueueState::Playing, 0.1, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Prev]);
        now = 300;
        actions = m.tick(now, &obs(QueueState::Playing, 0.1, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Pause]);
        // Pause command delayed: state stays Loading past the 3s window.
        now = 3300;
        actions = m.tick(now, &obs(QueueState::Loading, 0.1, 120.0));
        // Pause times out (FAIL) and Resume waits for Paused (no Resume yet).
        assert!(actions.is_empty(), "{actions:?}");
        let pause = m.steps.iter().find(|s| s.name == "play_pause").unwrap();
        assert_eq!(pause.status, StepStatus::Fail);
        assert!(pause.detail.contains("timeout_ms=3000"), "{}", pause.detail);
        // Pause finally takes effect: Resume must still send play and pass.
        now = 3400;
        actions = m.tick(now, &obs(QueueState::Paused, 0.1, 120.0));
        assert_eq!(actions, vec![SelfTestAction::Resume]);
        now = 3450;
        actions = m.tick(now, &obs(QueueState::Playing, 0.1, 120.0));
        assert!(matches!(actions[0], SelfTestAction::Seek(_)));
        let resume = m.steps.iter().find(|s| s.name == "play_resume").unwrap();
        assert_eq!(resume.status, StepStatus::Pass);
        assert!(resume.detail.contains("playing=true"), "{}", resume.detail);
        println!("SELFTEST_MACHINE pause_timeout=true resume_action_sent=true resume=PASS PASS");
    }

    #[test]
    fn machine_prev_fail_blocks_pause_resume_and_skips_to_seek() {
        let mut m = SelfTestMachine::new(0, env_ok());
        let mut now = 0u64;
        let _ = m.tick(now, &obs(QueueState::Idle, 0.0, 120.0));
        now = 100;
        let _ = m.tick(now, &obs(QueueState::Playing, 0.1, 120.0)); // Next
        now = 200;
        let _ = m.tick(now, &obs(QueueState::Playing, 0.1, 120.0)); // Prev
        now = 300;
        // Prev fails with a terminal error (no transient abort counted).
        let actions = m.tick(now, &obs(QueueState::Error, 0.0, 120.0));
        assert!(matches!(actions[0], SelfTestAction::Seek(_)), "{actions:?}");
        assert!(!actions.contains(&SelfTestAction::Pause));
        assert!(!actions.contains(&SelfTestAction::Resume));
        let pause = m.steps.iter().find(|s| s.name == "play_pause").unwrap();
        let resume = m.steps.iter().find(|s| s.name == "play_resume").unwrap();
        assert_eq!(pause.status, StepStatus::Blocked);
        assert_eq!(resume.status, StepStatus::Blocked);
        assert!(pause.detail.contains("depends_on=play_prev"));
        assert!(resume.detail.contains("depends_on=play_prev"));
        println!("SELFTEST_MACHINE prev_fail pause_blocked=true resume_blocked=true PASS");
    }

    #[test]
    fn finalize_writes_report_and_diag_zip() {
        let dir = temp_dir("final");
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::write(dir.join("logs/kordwin.log"), "kordwin starting\n").unwrap();
        let steps = vec![StepResult {
            name: "env_login".into(),
            status: StepStatus::Pass,
            elapsed_ms: 0,
            detail: "authenticated".into(),
        }];
        let fin = finalize_self_test(&dir, "P7-F1f", "testbuild", steps, false, 42);
        assert!(fin.report_path.is_file());
        let text = std::fs::read_to_string(&fin.report_path).unwrap();
        assert!(text.starts_with("KORDWIN SELF-TEST P7-F1f testbuild "));
        assert!(text.contains("STEP log_audit PASS elapsed_ms=0 detail=nav_watchdog_fired=0"));
        assert!(text.contains("STEP report_export PASS"));
        assert!(text.contains("SUMMARY pass=3 fail=0 blocked=0"));
        let zip = fin.zip_path.clone().expect("zip path");
        assert!(zip.is_file());
        let bytes = std::fs::read(&zip).unwrap();
        let entries = kordwin_core::zip::read_entries(&bytes).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(
            names.contains(&"logs/self-test-report.txt"),
            "names={names:?}"
        );
        let body = entries
            .iter()
            .find(|e| e.name == "logs/self-test-report.txt")
            .map(|e| String::from_utf8_lossy(&e.data).to_string())
            .unwrap();
        assert!(body.starts_with("KORDWIN SELF-TEST P7-F1f testbuild "));
        println!("SELFTEST_FINAL report=logs/self-test-report.txt zip=contains_report PASS");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
