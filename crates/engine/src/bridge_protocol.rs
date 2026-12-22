//! P3-B bridge protocol layer (pure logic, offline-testable).
//! The wry window thread lives in `bridge_window` (feature `bridge`).
//!
//! Protocol:
//! - injected script exposes `window.__kordwin` (`load/play/pause/seek/setVolume/getState`)
//! - the page posts `{type:"state", state, position, duration, error}` via
//!   `window.ipc.postMessage` every 500 ms
//! - a single command is considered failed if no state confirmation arrives
//!   within `COMMAND_TIMEOUT` (3s) — this feeds `BridgeHealth`.

use crate::backend::{BackendError, BackendKind, PlayerBackend};
use crate::health::{BridgeHealthTracker, HealthConfig};
use crate::queue::{PlayerEvent, QueueState, TrackRef};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Single-command timeout (task spec: 3s).
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
/// State push period injected into the page (task spec: 500ms).
pub const STATE_PERIOD_MS: u64 = 500;

/// Commands sent UI/controller → bridge window thread.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeCmd {
    Load { video_id: String },
    Play,
    Pause,
    Seek { secs: f64 },
    SetVolume { volume: f32 },
    SetMuted { muted: bool },
    Stop,
}

/// Latest page state snapshot (from IPC `state` messages).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BridgeState {
    pub state: Option<QueueState>,
    pub position_secs: Option<f64>,
    pub duration_secs: Option<f64>,
    pub error: Option<String>,
    /// Real-page `<video>` reached its natural end (feeds `PlayerEvent::Ended`).
    pub ended: bool,
    pub updated_at: Option<Instant>,
}

impl BridgeState {
    /// Parse one IPC payload (`{type:"state", state, position, duration, error}`).
    /// Returns None for non-state messages. Page state strings map onto
    /// `QueueState`; unknown strings yield None (ignored, counted as parse-ok).
    pub fn parse_ipc(payload: &str) -> Option<BridgeState> {
        let v: Value = serde_json::from_str(payload).ok()?;
        if v.get("type").and_then(|x| x.as_str()) != Some("state") {
            return None;
        }
        let state_str = v.get("state").and_then(|x| x.as_str());
        let ended =
            v.get("ended").and_then(|x| x.as_bool()).unwrap_or(false) || state_str == Some("ended");
        let state = match state_str {
            Some("playing") => Some(QueueState::Playing),
            Some("paused") => Some(QueueState::Paused),
            Some("buffering") | Some("loading") => Some(QueueState::Buffering),
            Some("error") => Some(QueueState::Error),
            Some("stopped") | Some("ended") => Some(QueueState::Stopped),
            Some("idle") => Some(QueueState::Idle),
            _ => None,
        };
        let error = v
            .get("error")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
        Some(BridgeState {
            state,
            position_secs: v.get("position").and_then(|x| x.as_f64()),
            duration_secs: v.get("duration").and_then(|x| x.as_f64()),
            error,
            ended,
            updated_at: Some(Instant::now()),
        })
    }

    /// Convert a state snapshot delta into backend events (echo into the
    /// queue state machine).
    pub fn to_events(&self, prev: &BridgeState) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        if self.state != prev.state {
            match self.state {
                Some(QueueState::Playing) => out.push(PlayerEvent::Playing),
                Some(QueueState::Paused) => out.push(PlayerEvent::Paused),
                Some(QueueState::Buffering) => out.push(PlayerEvent::Buffering),
                Some(QueueState::Error) => {
                    out.push(PlayerEvent::Error {
                        message: self.error.clone().unwrap_or_else(|| "页面错误".into()),
                    });
                }
                Some(QueueState::Stopped) if !self.ended => out.push(PlayerEvent::Stopped),
                _ => {}
            }
        }
        if let (Some(pos), Some(dur)) = (self.position_secs, self.duration_secs) {
            if prev.position_secs != Some(pos) {
                out.push(PlayerEvent::Progress {
                    position_secs: pos,
                    duration_secs: Some(dur),
                });
            }
        }
        out
    }
}

/// The injected `window.__kordwin` bridge script (also used by the fixture page).
/// Protocol contract lives here so page and Rust stay in sync.
pub fn bridge_init_script() -> String {
    r#"(function(){
  var DESIRED_KEY = '__kordwin_desired';
  window.__kordwinState = { state:'idle', position:0, duration:0, error:'', ended:false, videoId:'' };
  function isYtm(){ return /(^|\.)music\.youtube\.com$/.test(location.hostname); }
  function emit(){
    try {
      window.ipc.postMessage(JSON.stringify({
        type:'state',
        state: window.__kordwinState.state,
        position: window.__kordwinState.position || 0,
        duration: window.__kordwinState.duration || 0,
        error: window.__kordwinState.error || '',
        ended: !!window.__kordwinState.ended
      }));
    } catch(e) {}
  }
  function readDesired(){
    try { return JSON.parse(sessionStorage.getItem(DESIRED_KEY) || '{}') || {}; } catch(e) { return {}; }
  }
  function saveDesired(d){
    try { sessionStorage.setItem(DESIRED_KEY, JSON.stringify(d || {})); } catch(e) {}
  }
  function urlVideoId(){
    try { return new URLSearchParams(location.search).get('v') || ''; } catch(e) { return ''; }
  }
  // Deep query that pierces open shadow roots (YouTube Music renders its
  // player inside shadow DOM — plain querySelector never finds the <video>).
  window.__kordwinDeepQuery = function(selector, root){
    root = root || document;
    if (!root) return null;
    var el = root.querySelector ? root.querySelector(selector) : null;
    if (el) return el;
    var all = root.querySelectorAll ? root.querySelectorAll('*') : [];
    for (var i = 0; i < all.length; i++) {
      if (all[i].shadowRoot) {
        el = window.__kordwinDeepQuery(selector, all[i].shadowRoot);
        if (el) return el;
      }
    }
    return null;
  };
  function collectVideos(root, out){
    if (!root) return;
    if (root.querySelectorAll) {
      var vids = root.querySelectorAll('video');
      for (var i = 0; i < vids.length; i++) { if (out.indexOf(vids[i]) < 0) out.push(vids[i]); }
      var all = root.querySelectorAll('*');
      for (var j = 0; j < all.length; j++) {
        if (all[j].shadowRoot) collectVideos(all[j].shadowRoot, out);
      }
    }
  }
  window.__kordwinVideos = function(){
    var out = [];
    collectVideos(document, out);
    return out;
  };
  window.__kordwinVideo = function(){
    var vids = window.__kordwinVideos();
    if (!vids.length) return null;
    for (var i = 0; i < vids.length; i++) {
      var v = vids[i];
      if (v && ((isFinite(v.duration) && v.duration > 0) || !v.paused || v.readyState > 0)) return v;
    }
    return vids[0];
  };
  var attached = [];
  function bindVideo(v){
    if (!v || attached.indexOf(v) >= 0) return;
    attached.push(v);
    function upd(){ syncFromVideo(v); }
    ['loadedmetadata','durationchange','timeupdate','play','playing','pause','waiting','stalled','canplay','ended','error','seeked'].forEach(function(ev){
      try { v.addEventListener(ev, upd); } catch(e) {}
    });
  }
  function syncFromVideo(v){
    if (!v) return;
    var s = window.__kordwinState;
    if (isFinite(v.duration) && v.duration > 0) s.duration = v.duration;
    if (isFinite(v.currentTime)) s.position = v.currentTime;
    if (v.error) { s.state = 'error'; s.error = 'video error ' + (v.error.code || ''); return; }
    if (v.ended) { s.state = 'ended'; s.ended = true; return; }
    s.ended = false;
    if (s.state === 'buffering' && v.readyState < 3) return;
    if (v.readyState < 2 && v.paused) { if (s.state !== 'loading' && s.state !== 'idle') s.state = 'loading'; return; }
    s.state = v.paused ? 'paused' : 'playing';
    s.error = '';
  }
  function applyDesired(){
    if (!isYtm()) return false;
    var v = window.__kordwinVideo();
    if (!v) return false;
    bindVideo(v);
    var d = readDesired();
    var uv = urlVideoId();
    if (d.vid && uv && d.vid !== uv) return false;
    if (d.volume !== undefined && d.volume !== null) { try { v.volume = Math.max(0, Math.min(1, Number(d.volume))); } catch(e) {} }
    if (d.muted !== undefined && d.muted !== null) { try { v.muted = !!d.muted; } catch(e) {} }
    if (d.pos !== undefined && d.pos !== null && !v.seeking) {
      try { v.currentTime = Math.max(0, Number(d.pos) || 0); } catch(e) {}
      d.pos = null; saveDesired(d);
    }
    if (d.vid) window.__kordwinState.videoId = d.vid;
    if (d.playing === true && v.paused && !v.ended) {
      var p = v.play();
      if (p && p.catch) p.catch(function(e){ window.__kordwinState.error = String(e && e.message || e); });
    } else if (d.playing === false && !v.paused && window.__kordwinState.state === 'paused') {
      try { v.pause(); } catch(e) {}
    }
    return true;
  }
  window.__kordwinApplyDesired = applyDesired;
  // Real-page adapter: drive the YouTube <video> element when present
  // (the fixture page overrides these hooks with synthetic playback).
  window.KordwinOnLoad = window.KordwinOnLoad || function(videoId){
    var d = readDesired(); d.vid = videoId; saveDesired(d);
  };
  window.KordwinOnPlay = window.KordwinOnPlay || function(){
    var d = readDesired(); d.playing = true; saveDesired(d);
    var v = window.__kordwinVideo();
    if (v) { var p = v.play(); if (p && p.catch) p.catch(function(e){ window.__kordwinState.error = String(e && e.message || e); }); }
  };
  window.KordwinOnPause = window.KordwinOnPause || function(){
    var d = readDesired(); d.playing = false; saveDesired(d);
    var v = window.__kordwinVideo();
    if (v) { try { v.pause(); } catch(e) {} }
  };
  window.KordwinOnSeek = window.KordwinOnSeek || function(secs){
    var d = readDesired();
    if (isYtm()) { d.pos = secs; saveDesired(d); }
    var v = window.__kordwinVideo();
    if (v) { try { v.currentTime = secs; } catch(e) {} }
  };
  window.__kordwin = {
    load: function(videoId){
      window.__kordwinState = { state:'loading', position:0, duration:0, error:'', ended:false, videoId:videoId };
      var d = readDesired(); d.vid = videoId; d.playing = false; d.pos = 0; saveDesired(d);
      try { window.KordwinOnLoad && window.KordwinOnLoad(videoId); } catch(e) {}
      emit();
      if (isYtm()) {
        var uv = urlVideoId();
        if (uv !== videoId) {
          location.assign('https://music.youtube.com/watch?v=' + encodeURIComponent(videoId));
        } else {
          setTimeout(applyDesired, 250);
        }
      }
    },
    play: function(){
      window.__kordwinState.state = 'playing';
      try { window.KordwinOnPlay && window.KordwinOnPlay(); } catch(e) {}
      emit();
    },
    pause: function(){
      window.__kordwinState.state = 'paused';
      try { window.KordwinOnPause && window.KordwinOnPause(); } catch(e) {}
      emit();
    },
    seek: function(secs){
      window.__kordwinState.position = secs;
      try { window.KordwinOnSeek && window.KordwinOnSeek(secs); } catch(e) {}
      emit();
    },
    setVolume: function(v){
      var val = Math.max(0, Math.min(1, Number(v) || 0));
      var d = readDesired(); d.volume = val; saveDesired(d);
      var vid = window.__kordwinVideo();
      if (vid) { try { vid.volume = val; } catch(e) {} }
    },
    setMuted: function(m){
      var d = readDesired(); d.muted = !!m; saveDesired(d);
      var vid = window.__kordwinVideo();
      if (vid) { try { vid.muted = !!m; } catch(e) {} }
    },
    getState: function(){ return JSON.stringify(window.__kordwinState); }
  };
  if (isYtm()) {
    var initVid = urlVideoId();
    if (initVid) { window.__kordwinState.videoId = initVid; }
  }
  setInterval(function(){
    if (isYtm()) {
      var v = window.__kordwinVideo();
      if (v) { bindVideo(v); syncFromVideo(v); applyDesired(); }
      else if (window.__kordwinState.state !== 'idle') { window.__kordwinState.state = 'loading'; }
    }
    emit();
  }, 500);
  emit();
  try { window.ipc.postMessage(JSON.stringify({type:'bridge_ready'})); } catch(e) {}
})();"#
        .to_string()
}

/// Local fixture stand-in page implementing the same `__kordwin` protocol with a
/// synthetic 120s track; also fetches one remote URL through the page network
/// stack so the relay counter proves the bridge's page traffic is proxied.
#[cfg(any(test, feature = "dev-fixtures"))]
pub fn fixture_bridge_html() -> String {
    r#"<!doctype html><html><head><meta charset="utf-8"><title>Kordwin Bridge Fixture</title></head>
<body style="font-family:sans-serif;background:#111;color:#eee"><h3>bridge fixture</h3><div id="st">idle</div>
<script>
// Proxy self-evidence: one page-initiated network fetch must go through the
// local relay (counted there). Failure is non-fatal for the fixture.
fetch('http://music.youtube.com/favicon.ico').catch(function(){});
window.KordwinOnLoad = function(videoId){
  window.__kordwinState.duration = 120;
  window.__kordwinState.videoId = videoId;
};
window.KordwinOnPlay = function(){ };
window.KordwinOnPause = function(){ };
window.KordwinOnSeek = function(s){ };
setInterval(function(){
  if (window.__kordwinState.state === 'playing') {
    window.__kordwinState.position = Math.min(window.__kordwinState.position + 0.5, window.__kordwinState.duration);
    document.getElementById('st').textContent = 'playing ' + window.__kordwinState.position.toFixed(1) + 's';
  } else if (window.__kordwinState.state === 'loading') {
    // Auto-transition to ready after load (fixture behavior).
    window.__kordwinState.state = 'paused';
    document.getElementById('st').textContent = 'paused (loaded)';
  } else {
    document.getElementById('st').textContent = window.__kordwinState.state;
  }
}, 500);
</script></body></html>"#
        .to_string()
}

/// Watch-page URL for the real page path.
pub fn watch_url(video_id: &str) -> String {
    format!("https://music.youtube.com/watch?v={video_id}")
}

/// Pending-command timeout bookkeeping shared between the window thread and
/// the backend façade.
#[derive(Default)]
struct Pending {
    cmd: Option<(String, Instant)>,
    /// Last state snapshot seen (to detect confirmation).
    last_update: Option<Instant>,
}

/// Backend façade on the controller side: sends commands to the window thread,
/// reads shared state snapshots, tracks command timeouts and feeds the breaker.
pub struct BridgeBackend {
    kind: BackendKind,
    cmd_tx: std::sync::mpsc::Sender<BridgeCmd>,
    shared: Arc<Mutex<BridgeState>>,
    pending: Arc<Mutex<Pending>>,
    health: BridgeHealthTracker,
    state_echo: BridgeState,
    current_track: Option<TrackRef>,
    pub timeouts: Arc<AtomicU64>,
}

impl BridgeBackend {
    /// Build from handles created by `spawn_bridge_window`.
    pub fn from_handles(
        cmd_tx: std::sync::mpsc::Sender<BridgeCmd>,
        shared: Arc<Mutex<BridgeState>>,
        timeouts: Arc<AtomicU64>,
    ) -> Self {
        Self {
            kind: BackendKind::Bridge,
            cmd_tx,
            shared,
            pending: Arc::new(Mutex::new(Pending::default())),
            health: BridgeHealthTracker::with_config(HealthConfig::default()),
            state_echo: BridgeState::default(),
            current_track: None,
            timeouts,
        }
    }

    pub fn health(&self) -> crate::health::BridgeHealth {
        self.health.health()
    }

    pub fn consecutive_failures(&self) -> u32 {
        self.health.consecutive_failures()
    }

    fn send(&mut self, cmd: BridgeCmd, label: &str) -> Result<(), BackendError> {
        if !self.health.begin_attempt() {
            return Err(BackendError("桥熔断打开，命令被拒绝".into()));
        }
        self.cmd_tx
            .send(cmd)
            .map_err(|_| BackendError("桥窗口已关闭".into()))?;
        self.pending.lock().unwrap().cmd = Some((label.to_string(), Instant::now()));
        Ok(())
    }

    /// Check pending command: if the page pushed a state update after the
    /// command was sent, the command is confirmed; if 3s pass with no update,
    /// it is a timeout → breaker failure.
    fn check_pending(&mut self) {
        let snapshot_now = self.shared.lock().unwrap().updated_at;
        let mut p = self.pending.lock().unwrap();
        if let Some((_, sent_at)) = &p.cmd {
            if snapshot_now.map(|t| t > *sent_at).unwrap_or(false) {
                // Confirmed by a page state push.
                p.cmd = None;
                p.last_update = snapshot_now;
                self.health.record_success();
                return;
            }
            if sent_at.elapsed() >= COMMAND_TIMEOUT {
                p.cmd = None;
                self.timeouts.fetch_add(1, Ordering::Relaxed);
                self.health.record_failure();
            }
        }
    }
}

impl PlayerBackend for BridgeBackend {
    fn kind(&self) -> BackendKind {
        self.kind
    }

    fn load(&mut self, track: &TrackRef) -> Result<(), BackendError> {
        self.current_track = Some(track.clone());
        self.send(
            BridgeCmd::Load {
                video_id: track.video_id.clone(),
            },
            "load",
        )
    }

    fn play(&mut self) -> Result<(), BackendError> {
        self.send(BridgeCmd::Play, "play")
    }

    fn pause(&mut self) -> Result<(), BackendError> {
        self.send(BridgeCmd::Pause, "pause")
    }

    fn seek(&mut self, secs: f64) -> Result<(), BackendError> {
        self.send(BridgeCmd::Seek { secs }, "seek")
    }

    fn set_volume(&mut self, volume: f32) -> Result<(), BackendError> {
        self.send(BridgeCmd::SetVolume { volume }, "set_volume")
    }

    fn set_muted(&mut self, muted: bool) -> Result<(), BackendError> {
        self.send(BridgeCmd::SetMuted { muted }, "set_muted")
    }

    fn position(&self) -> Option<f64> {
        self.shared.lock().unwrap().position_secs
    }

    fn state(&self) -> QueueState {
        self.shared
            .lock()
            .unwrap()
            .state
            .unwrap_or(QueueState::Idle)
    }

    fn stop(&mut self) -> Result<(), BackendError> {
        self.send(BridgeCmd::Stop, "stop")
    }

    fn poll_events(&mut self) -> Vec<PlayerEvent> {
        self.check_pending();
        let now_state = self.shared.lock().unwrap().clone();
        let mut events = now_state.to_events(&self.state_echo);
        if now_state.ended && !self.state_echo.ended {
            if let Some(track) = self.current_track.clone() {
                events.push(PlayerEvent::Ended { track });
            }
        }
        self.state_echo = now_state;
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ipc_state_payloads() {
        let s = BridgeState::parse_ipc(
            r#"{"type":"state","state":"playing","position":12.5,"duration":120,"error":""}"#,
        )
        .unwrap();
        assert_eq!(s.state, Some(QueueState::Playing));
        assert_eq!(s.position_secs, Some(12.5));
        assert_eq!(s.duration_secs, Some(120.0));
        assert!(s.error.is_none());

        let e = BridgeState::parse_ipc(
            r#"{"type":"state","state":"error","position":0,"duration":0,"error":"boom"}"#,
        )
        .unwrap();
        assert_eq!(e.state, Some(QueueState::Error));
        assert_eq!(e.error.as_deref(), Some("boom"));

        assert!(BridgeState::parse_ipc(r#"{"type":"bridge_ready"}"#).is_none());
        assert!(BridgeState::parse_ipc("not json").is_none());
    }

    #[test]
    fn state_delta_to_events() {
        let prev = BridgeState::default();
        let now = BridgeState::parse_ipc(
            r#"{"type":"state","state":"playing","position":3.0,"duration":100,"error":""}"#,
        )
        .unwrap();
        let evs = now.to_events(&prev);
        assert!(evs.contains(&PlayerEvent::Playing));
        assert!(evs.iter().any(|e| matches!(
            e,
            PlayerEvent::Progress { position_secs, .. } if *position_secs == 3.0
        )));
        // Same state again → no duplicate Playing, only progress if changed.
        let evs2 = now.to_events(&now);
        assert!(evs2.iter().all(|e| !matches!(e, PlayerEvent::Playing)));
    }

    #[test]
    fn init_script_exposes_kordwin_api() {
        let s = bridge_init_script();
        for token in [
            "__kordwin",
            "load",
            "play",
            "pause",
            "seek",
            "setVolume",
            "setMuted",
            "getState",
            "postMessage",
            "music.youtube.com/watch?v=",
            "location.assign",
            "currentTime",
            ".play()",
            ".pause()",
            "shadowRoot",
            "ended",
        ] {
            assert!(s.contains(token), "missing {token}");
        }
    }

    #[test]
    fn fixture_html_implements_protocol_and_relay_probe() {
        let h = fixture_bridge_html();
        assert!(h.contains("__kordwinState"));
        assert!(
            h.contains("fetch('http://music.youtube.com/favicon.ico')"),
            "relay self-evidence fetch missing"
        );
        assert!(!h.contains("fixture_cookie_"), "must not contain sentinel");
    }

    #[test]
    fn watch_url_shape() {
        assert_eq!(
            watch_url("abc123"),
            "https://music.youtube.com/watch?v=abc123"
        );
    }

    #[test]
    fn bridge_backend_reports_state_and_position() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Mutex::new(BridgeState::default()));
        let timeouts = Arc::new(AtomicU64::new(0));
        let mut b = BridgeBackend::from_handles(tx, shared.clone(), timeouts.clone());
        assert_eq!(b.state(), QueueState::Idle);
        *shared.lock().unwrap() = BridgeState::parse_ipc(
            r#"{"type":"state","state":"playing","position":9.0,"duration":100,"error":""}"#,
        )
        .unwrap();
        assert_eq!(b.state(), QueueState::Playing);
        assert_eq!(b.position(), Some(9.0));
        // Progress event surfaced via poll.
        let evs = b.poll_events();
        assert!(evs.iter().any(|e| matches!(
            e,
            PlayerEvent::Progress {
                position_secs: 9.0,
                ..
            }
        )));
    }

    #[test]
    fn ended_payload_emits_ended_for_current_track() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Mutex::new(BridgeState::default()));
        let timeouts = Arc::new(AtomicU64::new(1));
        let mut b = BridgeBackend::from_handles(tx, shared.clone(), timeouts);
        let track = TrackRef::new("v-ending", "尾曲", "艺人", Some(10));
        b.load(&track).unwrap();
        // Playing first, then natural end.
        *shared.lock().unwrap() = BridgeState::parse_ipc(
            r#"{"type":"state","state":"playing","position":9.8,"duration":10,"error":"","ended":false}"#,
        )
        .unwrap();
        let _ = b.poll_events();
        *shared.lock().unwrap() = BridgeState::parse_ipc(
            r#"{"type":"state","state":"ended","position":10,"duration":10,"error":"","ended":true}"#,
        )
        .unwrap();
        let evs = b.poll_events();
        assert!(evs
            .iter()
            .any(|e| matches!(e, PlayerEvent::Ended { track: tr } if tr.video_id == "v-ending")));
        // Repeated ended snapshots do not re-emit Ended.
        let evs2 = b.poll_events();
        assert!(evs2.iter().all(|e| !matches!(e, PlayerEvent::Ended { .. })));
    }

    #[test]
    fn command_timeout_counts_breaker_failure() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Mutex::new(BridgeState::default()));
        let timeouts = Arc::new(AtomicU64::new(0));
        let mut b = BridgeBackend::from_handles(tx, shared.clone(), timeouts.clone());
        // Send play: pending set with Instant::now(). Simulate no page update…
        b.send(BridgeCmd::Play, "play").unwrap();
        // …force the sent_at backwards to simulate 3+ seconds.
        {
            let mut p = b.pending.lock().unwrap();
            p.cmd = Some((
                "play".into(),
                Instant::now() - COMMAND_TIMEOUT - Duration::from_millis(1),
            ));
        }
        b.poll_events();
        assert_eq!(timeouts.load(Ordering::Relaxed), 1);
        assert_eq!(b.consecutive_failures(), 1);
        // After 3 timeouts the breaker opens and rejects further commands.
        for _ in 0..2 {
            b.send(BridgeCmd::Pause, "pause").unwrap();
            {
                let mut p = b.pending.lock().unwrap();
                p.cmd = Some((
                    "pause".into(),
                    Instant::now() - COMMAND_TIMEOUT - Duration::from_millis(1),
                ));
            }
            b.poll_events();
        }
        assert_eq!(b.health(), crate::health::BridgeHealth::Open);
        let err = b.play().unwrap_err();
        assert!(err.0.contains("熔断"));
    }
}
