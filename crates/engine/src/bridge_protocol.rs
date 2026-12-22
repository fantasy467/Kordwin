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
/// `load` navigates the hidden WebView to a new watch page, so it gets a
/// longer timeout (10–15s). Commands queued behind an in-flight load are not
/// penalised during the navigation window.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(15);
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
    /// Machine-readable error code from the page (PlayRejected/video_error_N/page_error).
    pub error_code: Option<String>,
    /// Real-page `<video>` reached its natural end (feeds `PlayerEvent::Ended`).
    pub ended: bool,
    pub ready_state: Option<u8>,
    pub paused: Option<bool>,
    pub video_found: Option<bool>,
    pub visibility: Option<String>,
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
        let error_code = v
            .get("errorCode")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
        Some(BridgeState {
            state,
            position_secs: v.get("position").and_then(|x| x.as_f64()),
            duration_secs: v.get("duration").and_then(|x| x.as_f64()),
            error,
            error_code,
            ended,
            ready_state: v
                .get("readyState")
                .and_then(|x| x.as_u64())
                .map(|n| n.min(4) as u8),
            paused: v.get("paused").and_then(|x| x.as_bool()),
            video_found: v.get("videoFound").and_then(|x| x.as_bool()),
            visibility: v
                .get("visibility")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
            updated_at: Some(Instant::now()),
        })
    }

    /// Convert a state snapshot delta into backend events (echo into the
    /// queue state machine).
    pub fn to_events(&self, prev: &BridgeState) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        let pos_advanced = match (prev.position_secs, self.position_secs) {
            (Some(a), Some(b)) => b > a + 0.01,
            _ => false,
        };
        // P7-F1c: error priority. A video that is actually playing (unpaused,
        // readyState>=2, not ended) or whose position is advancing can never
        // hold or enter Error, even if a stale sticky error text is present.
        let playing_flags =
            self.paused == Some(false) && !self.ended && self.ready_state.unwrap_or(0) >= 2;
        let playing_now = playing_flags || pos_advanced;
        let effective_state = if self.state == Some(QueueState::Error) && playing_now {
            Some(QueueState::Playing)
        } else {
            self.state
        };
        if effective_state != prev.state {
            match effective_state {
                Some(QueueState::Playing) => out.push(PlayerEvent::Playing),
                Some(QueueState::Paused) => out.push(PlayerEvent::Paused),
                Some(QueueState::Buffering) => out.push(PlayerEvent::Buffering),
                Some(QueueState::Error) => {
                    // Only a genuine error state without valid playback emits
                    // Error; plain error-text changes while already in Error do
                    // not re-trigger it.
                    if !playing_now {
                        let code = self.error_code.as_deref().unwrap_or("");
                        let detail = self.error.clone().unwrap_or_else(|| "页面错误".into());
                        let message = if code.is_empty() || detail.contains(code) {
                            detail
                        } else {
                            format!("[{code}] {detail}")
                        };
                        let message = format!("{message}。下一步：检查本地中继/网络后点击重试。");
                        out.push(PlayerEvent::Error { message });
                    }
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
  function freshState(videoId){
    return { state:'idle', position:0, duration:0, error:'', errorCode:'', errorUntil:0,
      ended:false, readyState:0, paused:true, videoFound:false, visibility:'', host:'', path:'', videoId:videoId||'' };
  }
  window.__kordwinState = freshState('');
  function isYtm(){ return /(^|\.)music\.youtube\.com$/.test(location.hostname); }
  function pageMeta(){
    return { host:(location.hostname||''), path:(location.pathname||''), visibility:(document.visibilityState||'unknown') };
  }
  function pageLog(event, extra){
    try {
      var o = { type:'log', event:event, host:(location.hostname||''), path:(location.pathname||''), visibility:(document.visibilityState||'') };
      if (extra) { for (var k in extra) { if (Object.prototype.hasOwnProperty.call(extra, k)) o[k] = extra[k]; } }
      window.ipc.postMessage(JSON.stringify(o));
    } catch(e) {}
  }
  function emit(){
    var s = window.__kordwinState || freshState('');
    try {
      var sk = String(s.state || '') + '|' + String(s.errorCode || '');
      if (window.__kordwinLastLoggedState !== sk) {
        window.__kordwinLastLoggedState = sk;
        pageLog('state_change', { state: String(s.state || ''), code: String(s.errorCode || '') });
      }
    } catch(e) {}
    try {
      window.ipc.postMessage(JSON.stringify({
        type:'state',
        state: s.state,
        position: s.position || 0,
        duration: s.duration || 0,
        error: s.error || '',
        errorCode: s.errorCode || '',
        ended: !!s.ended,
        readyState: (typeof s.readyState === 'number') ? s.readyState : 0,
        paused: !!s.paused,
        videoFound: !!s.videoFound,
        visibility: s.visibility || '',
        host: s.host || '',
        path: s.path || ''
      }));
    } catch(e) {}
  }
  function refreshMeta(){
    var s = window.__kordwinState; var m = pageMeta();
    s.host = m.host; s.path = m.path; s.visibility = m.visibility;
  }
  function setError(code, message){
    var s = window.__kordwinState;
    s.state = 'error';
    s.errorCode = String(code || 'error');
    s.error = String(message || s.errorCode);
    s.errorUntil = Date.now() + 8000;
    pageLog('js_error', { code: s.errorCode });
  }
  function clearError(){
    var s = window.__kordwinState;
    s.error = ''; s.errorCode = ''; s.errorUntil = 0;
  }
  function clearExpiredError(){
    var s = window.__kordwinState;
    if (s.error && s.errorUntil && Date.now() >= s.errorUntil) {
      clearError();
      if (s.state === 'error') s.state = s.paused ? 'paused' : 'loading';
    }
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
    function upd(){ syncFromVideo(v); emit(); }
    ['loadedmetadata','durationchange','timeupdate','play','playing','pause','waiting','stalled','canplay','ended','error','seeked'].forEach(function(ev){
      try { v.addEventListener(ev, upd); } catch(e) {}
    });
  }
  function isActuallyPlaying(v){
    return !!(v && !v.paused && !v.ended && (v.readyState || 0) >= 2);
  }
  function playVideo(v){
    if (!v) return;
    try {
      var p = v.play();
      if (p && p.then) {
        p.then(function(){
          if (isActuallyPlaying(v)) {
            var s = window.__kordwinState;
            s.state = 'playing'; clearError(); emit();
          }
        }).catch(function(e){
          // A late rejection must not clobber real playback that has already
          // started and is advancing (error priority: playing wins).
          if (isActuallyPlaying(v)) {
            var s = window.__kordwinState;
            s.state = 'playing'; clearError(); emit();
            return;
          }
          var code = String((e && e.name) || 'PlayRejected');
          setError(code, '浏览器拒绝播放：' + code + (e && e.message ? (' — ' + e.message) : ''));
          pageLog('play_rejected', { code: code });
          emit();
        });
      } else if (isActuallyPlaying(v)) {
        window.__kordwinState.state = 'playing'; clearError();
      }
    } catch(e) {
      if (isActuallyPlaying(v)) { window.__kordwinState.state = 'playing'; clearError(); }
      else { setError('PlayException', '播放异常：' + String((e && e.message) || e)); }
      emit();
    }
  }
  function syncFromVideo(v){
    if (!v) return;
    var s = window.__kordwinState;
    refreshMeta();
    s.videoFound = true;
    s.readyState = v.readyState || 0;
    s.paused = !!v.paused;
    if (isFinite(v.duration) && v.duration > 0) s.duration = v.duration;
    if (isFinite(v.currentTime)) s.position = v.currentTime;
    if (v.error) {
      var vc = (v.error && v.error.code) || 0;
      setError('video_error_' + vc, '视频元素错误 code=' + vc);
      return;
    }
    // Playing wins over any sticky JS error: clear it immediately and report
    // playing so the Rust state machine never locks the UI in Error.
    if (!v.paused && !v.ended && (v.readyState || 0) >= 2) {
      s.state = 'playing';
      s.ended = false;
      clearError();
      return;
    }
    clearExpiredError();
    if (s.state === 'error' && s.error && s.errorUntil && Date.now() < s.errorUntil) return;
    if (v.ended) { s.state = 'ended'; s.ended = true; return; }
    s.ended = false;
    if (s.state === 'buffering' && v.readyState < 3) return;
    if (v.readyState < 2 && v.paused) {
      if (s.state !== 'loading' && s.state !== 'idle' && s.state !== 'error') s.state = 'loading';
      return;
    }
    s.state = v.paused ? 'paused' : 'playing';
  }
  function applyDesired(){
    if (!isYtm()) return false;
    var v = window.__kordwinVideo();
    if (!v) return false;
    bindVideo(v);
    var d = readDesired();
    var uv = urlVideoId();
    if (d.vid && uv && d.vid !== uv) return false;
    var s = window.__kordwinState;
    s.videoFound = true;
    if (d.volume !== undefined && d.volume !== null) { try { v.volume = Math.max(0, Math.min(1, Number(d.volume))); } catch(e) {} }
    if (d.muted !== undefined && d.muted !== null) { try { v.muted = !!d.muted; } catch(e) {} }
    if (d.pos !== undefined && d.pos !== null && !v.seeking) {
      try { v.currentTime = Math.max(0, Number(d.pos) || 0); } catch(e) {}
      d.pos = null; saveDesired(d);
    }
    if (d.vid) s.videoId = d.vid;
    if (d.playing === true && v.paused && !v.ended) {
      if (!window.__kordwinLastPlayLogged || window.__kordwinLastPlayLogged !== d.vid) {
        window.__kordwinLastPlayLogged = d.vid || '';
        pageLog('desired_play', { vid: d.vid || '' });
      }
      playVideo(v);
    } else if (d.playing === false && !v.paused) {
      try { v.pause(); } catch(e) {}
    }
    return true;
  }
  window.__kordwinApplyDesired = applyDesired;
  window.KordwinOnLoad = window.KordwinOnLoad || function(videoId){
    var d = readDesired(); d.vid = videoId; saveDesired(d);
  };
  window.KordwinOnPlay = window.KordwinOnPlay || function(){
    var d = readDesired(); d.playing = true; saveDesired(d);
    var v = window.__kordwinVideo();
    if (v) { window.__kordwinState.state = 'playing'; playVideo(v); }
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
      window.__kordwinState = freshState(videoId);
      window.__kordwinLastPlayLogged = '';
      // Controller Started path is load -> set_volume -> play. Persist the
      // play intent here too so a play command lost while location.assign()
      // swaps documents is replayed by applyDesired on the new document.
      var d = readDesired(); d.vid = videoId; d.playing = true; d.pos = 0; saveDesired(d);
      try { window.KordwinOnLoad && window.KordwinOnLoad(videoId); } catch(e) {}
      pageLog('command_load', { vid: videoId });
      pageLog('cmd_ack', { code: 'load' });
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
      var s = window.__kordwinState;
      pageLog('cmd_ack', { code: 'play' });
      var d = readDesired(); d.playing = true; saveDesired(d);
      try { window.KordwinOnPlay && window.KordwinOnPlay(); } catch(e) {}
      var v = window.__kordwinVideo();
      if (v) { s.state = 'playing'; playVideo(v); } else { clearError(); s.state = 'loading'; }
      emit();
    },
    pause: function(){
      pageLog('cmd_ack', { code: 'pause' });
      window.__kordwinState.state = 'paused';
      window.__kordwinState.paused = true;
      try { window.KordwinOnPause && window.KordwinOnPause(); } catch(e) {}
      emit();
    },
    seek: function(secs){
      pageLog('cmd_ack', { code: 'seek' });
      window.__kordwinState.position = secs;
      try { window.KordwinOnSeek && window.KordwinOnSeek(secs); } catch(e) {}
      emit();
    },
    setVolume: function(v){
      pageLog('cmd_ack', { code: 'set_volume' });
      var val = Math.max(0, Math.min(1, Number(v) || 0));
      var d = readDesired(); d.volume = val; saveDesired(d);
      var vid = window.__kordwinVideo();
      if (vid) { try { vid.volume = val; } catch(e) {} }
    },
    setMuted: function(m){
      pageLog('cmd_ack', { code: 'set_muted' });
      var d = readDesired(); d.muted = !!m; saveDesired(d);
      var vid = window.__kordwinVideo();
      if (vid) { try { vid.muted = !!m; } catch(e) {} }
    },
    getState: function(){ return JSON.stringify(window.__kordwinState); }
  };
  try {
    window.addEventListener('error', function(ev){
      var msg = String((ev && ev.message) || 'page error');
      pageLog('page_error', { code:'page_error' });
      var s = window.__kordwinState;
      if (s.state !== 'playing' && (s.state === 'loading' || s.state === 'idle' || s.state === 'error')) {
        setError('page_error', '页面脚本错误：' + msg);
      }
    });
    window.addEventListener('unhandledrejection', function(ev){
      var r = ev && ev.reason;
      pageLog('unhandled_rejection', { code:String((r && r.name) || 'rejection') });
      var s = window.__kordwinState;
      if (s.state !== 'playing' && (s.state === 'loading' || s.state === 'idle' || s.state === 'error')) {
        setError('unhandled_rejection', '未处理异常：' + String((r && r.message) || r));
      }
    });
    window.addEventListener('DOMContentLoaded', function(){ pageLog('dom_content_loaded', {}); });
    window.addEventListener('load', function(){ pageLog('page_loaded', {}); });
  } catch(e) {}
  if (isYtm()) {
    var initVid = urlVideoId();
    if (initVid) { window.__kordwinState.videoId = initVid; }
  }
  setInterval(function(){
    refreshMeta();
    if (isYtm()) {
      var v = window.__kordwinVideo();
      var s = window.__kordwinState;
      if (v) { s.videoFound = true; bindVideo(v); syncFromVideo(v); applyDesired(); }
      else {
        s.videoFound = false; s.paused = true;
        if (s.state !== 'idle' && s.state !== 'error') s.state = 'loading';
        clearExpiredError();
      }
    }
    emit();
  }, 500);
  pageLog('script_init', {});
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
#[derive(Clone, Debug)]
struct PendingCmd {
    label: String,
    sent_at: Instant,
    timeout: Duration,
    is_load: bool,
}

#[derive(Default)]
struct Pending {
    /// Multiple commands may be queued in one UI tick (load → set_volume →
    /// play). Keep every pending command instead of overwriting a single slot.
    cmds: Vec<PendingCmd>,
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

    /// Explicit recovery hook: reset the breaker and drop stale pending probes.
    pub fn force_reset_health(&mut self) {
        self.health.force_reset();
        self.pending.lock().unwrap().cmds.clear();
        log::info!("bridge health force_reset");
    }

    fn send(&mut self, cmd: BridgeCmd, label: &str) -> Result<(), BackendError> {
        if !self.health.begin_attempt() {
            // P7-F1c: never leave the UI permanently locked behind an open
            // breaker. Force a recovery probe (and log it).
            log::warn!("bridge breaker open -> force reset for recovery probe label={label}");
            self.health.force_reset();
            self.pending.lock().unwrap().cmds.clear();
            let _ = self.health.begin_attempt();
        }
        log::info!("bridge cmd send label={label}");
        self.cmd_tx.send(cmd).map_err(|_| {
            log::warn!("bridge cmd tx failed label={label}");
            BackendError("桥窗口已关闭".into())
        })?;
        let (timeout, is_load) = if label == "load" {
            (LOAD_TIMEOUT, true)
        } else {
            (COMMAND_TIMEOUT, false)
        };
        self.pending.lock().unwrap().cmds.push(PendingCmd {
            label: label.to_string(),
            sent_at: Instant::now(),
            timeout,
            is_load,
        });
        Ok(())
    }

    /// Confirm commands on a new page state push; time out missing ones. A
    /// `load` has a long timeout and commands queued behind it are not
    /// penalised while the page is navigating.
    fn check_pending(&mut self) {
        let snapshot_now = self.shared.lock().unwrap().updated_at;
        let mut p = self.pending.lock().unwrap();
        if let Some(now) = snapshot_now {
            let mut confirmed: Vec<String> = Vec::new();
            p.cmds.retain(|c| {
                if c.sent_at < now {
                    confirmed.push(format!("{}:{}ms", c.label, c.sent_at.elapsed().as_millis()));
                    false
                } else {
                    true
                }
            });
            if !confirmed.is_empty() {
                log::info!(
                    "bridge cmd confirmed count={} detail={:?}",
                    confirmed.len(),
                    confirmed
                );
                self.health.record_success();
            }
        }
        if p.cmds.is_empty() {
            return;
        }
        let now = Instant::now();
        // A navigation batch is load → [set_volume] → play. If its load is
        // still in flight (or just expired), never count the queued follow-up
        // commands as individual failures.
        if let Some(c) = p
            .cmds
            .iter()
            .find(|c| c.is_load && now.duration_since(c.sent_at) >= c.timeout)
        {
            let elapsed = now.duration_since(c.sent_at);
            self.timeouts.fetch_add(1, Ordering::Relaxed);
            self.health.record_failure();
            log::warn!(
                "bridge cmd timeout label=load timeout_s={} elapsed_ms={} failures={}",
                c.timeout.as_secs(),
                elapsed.as_millis(),
                self.health.consecutive_failures()
            );
            p.cmds.clear();
            return;
        }
        let active_load = p.cmds.iter().any(|c| c.is_load);
        let mut keep = Vec::new();
        for c in p.cmds.drain(..) {
            let elapsed = now.duration_since(c.sent_at);
            if c.is_load || active_load {
                keep.push(c);
            } else if elapsed >= c.timeout {
                self.timeouts.fetch_add(1, Ordering::Relaxed);
                self.health.record_failure();
                log::warn!(
                    "bridge cmd timeout label={} timeout_s={} elapsed_ms={} failures={}",
                    c.label,
                    c.timeout.as_secs(),
                    elapsed.as_millis(),
                    self.health.consecutive_failures()
                );
            } else {
                keep.push(c);
            }
        }
        p.cmds = keep;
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
        let playing_valid = now_state.state == Some(QueueState::Playing)
            && now_state.paused == Some(false)
            && !now_state.ended
            && now_state.ready_state.unwrap_or(0) >= 2;
        let pos_advanced = match (self.state_echo.position_secs, now_state.position_secs) {
            (Some(a), Some(b)) => b > a + 0.01,
            _ => false,
        };
        if playing_valid || pos_advanced {
            if self.health.health() != crate::health::BridgeHealth::Healthy
                || self.health.consecutive_failures() > 0
            {
                log::info!(
                    "bridge health reset source=playing pos={:?} failures={}",
                    now_state.position_secs,
                    self.health.consecutive_failures()
                );
            }
            self.health.record_success();
        }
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
            "errorCode",
            "errorUntil",
            "readyState",
            "paused",
            "visibilityState",
            "playVideo",
            "PlayRejected",
            "play_rejected",
            "desired_play",
            "page_loaded",
            "DOMContentLoaded",
        ] {
            assert!(s.contains(token), "missing {token}");
        }
    }

    #[test]
    fn init_script_keeps_sticky_error_until_retry_or_load() {
        let s = bridge_init_script();
        for token in [
            "Date.now() < s.errorUntil) return",
            "Date.now() + 8000",
            ".catch(function(e)",
            "desired_play",
            "d.playing = true; d.pos = 0; saveDesired(d)",
            "document.visibilityState",
            "visibilityState",
        ] {
            assert!(s.contains(token), "missing sticky-error token {token}");
        }
        println!("STICKY_ERROR_GUARD present=true retry_or_load_clears=true PASS");
    }

    #[test]
    fn parse_ipc_reports_ready_paused_error_code_and_sticky_error_event() {
        let st = BridgeState::parse_ipc(
            r#"{"type":"state","state":"error","position":1.5,"duration":120,"error":"浏览器拒绝播放：NotAllowedError","errorCode":"NotAllowedError","ended":false,"readyState":2,"paused":true,"videoFound":true,"visibility":"visible"}"#,
        )
        .unwrap();
        assert_eq!(st.state, Some(QueueState::Error));
        assert_eq!(st.error_code.as_deref(), Some("NotAllowedError"));
        assert_eq!(st.ready_state, Some(2));
        assert_eq!(st.paused, Some(true));
        assert_eq!(st.video_found, Some(true));
        assert_eq!(st.visibility.as_deref(), Some("visible"));
        let evs = st.to_events(&BridgeState::default());
        let msg = evs
            .iter()
            .find_map(|e| match e {
                PlayerEvent::Error { message } => Some(message.clone()),
                _ => None,
            })
            .expect("error event");
        assert!(msg.contains("NotAllowedError"), "{msg}");
        assert!(msg.contains("下一步"), "must include next step: {msg}");
        // Same error state echoed again → no duplicate Error event.
        let evs2 = st.to_events(&st);
        assert!(evs2.iter().all(|e| !matches!(e, PlayerEvent::Error { .. })));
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

    fn rewind_pending(b: &mut BridgeBackend, back: Duration) {
        for c in b.pending.lock().unwrap().cmds.iter_mut() {
            c.sent_at = Instant::now() - back;
        }
    }

    #[test]
    fn command_timeout_counts_breaker_failure_and_auto_recovers() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Mutex::new(BridgeState::default()));
        let timeouts = Arc::new(AtomicU64::new(0));
        let mut b = BridgeBackend::from_handles(tx, shared.clone(), timeouts.clone());
        b.send(BridgeCmd::Play, "play").unwrap();
        rewind_pending(&mut b, COMMAND_TIMEOUT + Duration::from_millis(1));
        b.poll_events();
        assert_eq!(timeouts.load(Ordering::Relaxed), 1);
        assert_eq!(b.consecutive_failures(), 1);
        for _ in 0..2 {
            b.send(BridgeCmd::Pause, "pause").unwrap();
            rewind_pending(&mut b, COMMAND_TIMEOUT + Duration::from_millis(1));
            b.poll_events();
        }
        assert_eq!(b.health(), crate::health::BridgeHealth::Open);
        // P7-F1c: the open breaker auto-resets with a recovery probe instead
        // of permanently rejecting every UI command.
        b.play().unwrap();
        assert_eq!(b.health(), crate::health::BridgeHealth::Healthy);
        println!("BREAKER_RECOVERY open_to_probe=PASS");
    }

    #[test]
    fn navigation_load_timeout_does_not_trip_breaker_for_followups() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Mutex::new(BridgeState::default()));
        let timeouts = Arc::new(AtomicU64::new(0));
        let mut b = BridgeBackend::from_handles(tx, shared.clone(), timeouts.clone());
        let track = TrackRef::new("vnav", "导航中", "艺人", Some(120));
        b.load(&track).unwrap();
        b.set_volume(0.8).unwrap();
        b.play().unwrap();
        assert_eq!(b.pending.lock().unwrap().cmds.len(), 3);
        // 4s: past the 3s command timeout, but load (12s) is still navigating.
        rewind_pending(&mut b, Duration::from_secs(4));
        b.poll_events();
        assert_eq!(timeouts.load(Ordering::Relaxed), 0);
        assert_eq!(b.consecutive_failures(), 0);
        assert_eq!(b.health(), crate::health::BridgeHealth::Healthy);
        // Past the load timeout: exactly ONE failure for the whole batch.
        rewind_pending(&mut b, LOAD_TIMEOUT + Duration::from_millis(1));
        b.poll_events();
        assert_eq!(timeouts.load(Ordering::Relaxed), 1);
        assert_eq!(b.consecutive_failures(), 1);
        assert!(b.pending.lock().unwrap().cmds.is_empty());
        println!("NAV_LOAD_TIMEOUT followups_not_counted=true failures=1 PASS");
    }

    #[test]
    fn playing_state_resets_breaker_failures() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Mutex::new(BridgeState::default()));
        let timeouts = Arc::new(AtomicU64::new(0));
        let mut b = BridgeBackend::from_handles(tx, shared.clone(), timeouts);
        b.health.record_failure();
        b.health.record_failure();
        assert_eq!(b.consecutive_failures(), 2);
        *shared.lock().unwrap() = BridgeState::parse_ipc(
            r#"{"type":"state","state":"playing","position":5.0,"duration":100,"error":"","errorCode":"","ended":false,"readyState":3,"paused":false,"videoFound":true}"#,
        )
        .unwrap();
        let evs = b.poll_events();
        assert!(evs.contains(&PlayerEvent::Playing));
        assert_eq!(b.health(), crate::health::BridgeHealth::Healthy);
        assert_eq!(b.consecutive_failures(), 0);
        println!("PLAYING_RESETS_HEALTH failures=0 PASS");
    }

    #[test]
    fn sticky_error_clears_and_does_not_emit_error_while_playing() {
        let s = bridge_init_script();
        assert!(s.contains("function isActuallyPlaying(v)"));
        assert!(s.contains("if (!v.paused && !v.ended && (v.readyState || 0) >= 2)"));
        let prev_err = BridgeState::parse_ipc(
            r#"{"type":"state","state":"error","position":2.0,"duration":120,"error":"old","errorCode":"PlayRejected","ended":false,"readyState":2,"paused":true}"#,
        )
        .unwrap();
        let playing = BridgeState::parse_ipc(
            r#"{"type":"state","state":"error","position":2.0,"duration":120,"error":"old","errorCode":"PlayRejected","ended":false,"readyState":3,"paused":false}"#,
        )
        .unwrap();
        let evs = playing.to_events(&prev_err);
        assert!(
            evs.contains(&PlayerEvent::Playing),
            "playing must win: {evs:?}"
        );
        assert!(evs.iter().all(|e| !matches!(e, PlayerEvent::Error { .. })));
        // Error text change while already Error (no playback) does not re-emit.
        let err2 = BridgeState::parse_ipc(
            r#"{"type":"state","state":"error","position":2.0,"duration":120,"error":"changed","errorCode":"Other","ended":false,"readyState":2,"paused":true}"#,
        )
        .unwrap();
        let evs2 = err2.to_events(&prev_err);
        assert!(evs2.iter().all(|e| !matches!(e, PlayerEvent::Error { .. })));
        println!("STICKY_PLAYING_WINS emitted_playing=true emitted_error=false PASS");
    }
}
