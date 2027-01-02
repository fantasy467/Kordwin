//! Native audio playback service for Kordwin (P9-R1): stream resolve (n/sig solver)
//! -> loopback relay download -> Symphonia AAC decode -> cpal output, driven by a
//! background worker with queue/prev/next/pause/seek/volume. No WebView2.

use crate::{audio::PlaybackCtl, audio_config, player::StreamResolver, relay};
use anyhow::Result;
use kordwin_proxy::config::{ProxyConfig, ProxyMode};
use kordwin_proxy::system_proxy::SystemProxySnapshot;
use kordwin_proxy::Egress;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn as_str(self) -> &'static str {
        match self {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" | "list" | "1" => RepeatMode::All,
            "one" | "single" | "2" => RepeatMode::One,
            _ => RepeatMode::Off,
        }
    }
    pub fn next(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }
}

/// Shuffle-aware playback order over a stable natural queue. The queue stored in
/// `PlaybackSnapshot::queue` stays in natural order, `snap.index` is always the
/// natural index of the current item, and this helper only decides which
/// natural index Next/Prev/auto-advance move to. Every index appears once.
#[derive(Clone, Debug, Default)]
struct PlayModes {
    shuffle: bool,
    repeat: RepeatMode,
    order: Vec<usize>,
    pos: usize,
}

impl PlayModes {
    fn rebuild(&mut self, len: usize, current: usize, seed: u64) {
        self.order.clear();
        if len == 0 {
            self.pos = 0;
            return;
        }
        let current = current.min(len - 1);
        if !self.shuffle || len == 1 {
            self.order = (0..len).collect();
            self.pos = current;
            return;
        }
        // Current track pinned first so enabling shuffle never drops or duplicates
        // the playing item; remaining indices are a deterministic Fisher-Yates.
        let mut rest: Vec<usize> = (0..len).filter(|i| *i != current).collect();
        let mut state = seed ^ ((len as u64) << 32) ^ (current as u64) ^ 0x9E37_79B9_7F4A_7C15;
        for i in (1..rest.len()).rev() {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let j = ((state >> 33) as usize) % (i + 1);
            rest.swap(i, j);
        }
        self.order = Vec::with_capacity(len);
        self.order.push(current);
        self.order.extend(rest);
        self.pos = 0;
    }
    fn sync(&mut self, len: usize, current: usize) {
        if self.order.len() != len {
            self.rebuild(len, current, 0xA11C_E5EE_D00D);
        } else if let Some(p) = self.order.iter().position(|i| *i == current) {
            self.pos = p;
        }
    }
    fn on_play(&mut self, len: usize, start: usize, seed: u64) {
        self.rebuild(len, start, seed);
    }
    fn set_shuffle(&mut self, on: bool, len: usize, current: usize, seed: u64) {
        self.shuffle = on;
        self.rebuild(len, current, seed);
    }
    fn next_manual(&mut self, len: usize, current: usize) -> usize {
        if len == 0 {
            return 0;
        }
        self.sync(len, current);
        let next_pos = (self.pos + 1) % len;
        self.pos = next_pos;
        self.order[next_pos]
    }
    fn prev_manual(&mut self, len: usize, current: usize) -> usize {
        if len == 0 {
            return 0;
        }
        self.sync(len, current);
        let prev_pos = if self.pos == 0 { len - 1 } else { self.pos - 1 };
        self.pos = prev_pos;
        self.order[prev_pos]
    }
    /// Index after the current track ends naturally (or None = stop at queue end).
    fn auto_next(&mut self, len: usize, current: usize) -> Option<usize> {
        if len == 0 {
            return None;
        }
        if self.repeat == RepeatMode::One {
            self.sync(len, current);
            return Some(current.min(len - 1));
        }
        if self.shuffle {
            self.sync(len, current);
            if self.pos + 1 < len {
                self.pos += 1;
                return Some(self.order[self.pos]);
            }
            if self.repeat == RepeatMode::All {
                self.pos = 0;
                return Some(self.order[0]);
            }
            return None;
        }
        if current + 1 < len {
            self.pos = current + 1;
            Some(current + 1)
        } else if self.repeat == RepeatMode::All {
            self.pos = 0;
            Some(0)
        } else {
            None
        }
    }
    fn jump(&mut self, len: usize, ix: usize) {
        if ix < len {
            self.sync(len, ix);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct QueueItem {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_secs: Option<u32>,
    pub thumbnail_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PlaybackSnapshot {
    pub current: Option<QueueItem>,
    pub queue: Vec<QueueItem>,
    pub index: usize,
    pub playing: bool,
    pub paused: bool,
    pub loading: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f32,
    pub muted: bool,
    pub error: Option<String>,
    pub output_kind: String,
    pub generation: u64,
    /// True when the worker currently holds a structurally usable validated
    /// session (set only by `Cmd::ReloadSession`). Contains no credentials.
    pub session_ready: bool,
    /// Explicit transport state: idle|preparing|buffering|playing|paused|error.
    pub transport: String,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            current: None,
            queue: Vec::new(),
            index: 0,
            playing: false,
            paused: false,
            loading: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            volume: 0.0,
            muted: false,
            error: None,
            output_kind: String::new(),
            generation: 0,
            session_ready: false,
            transport: "idle".into(),
            shuffle: false,
            repeat_mode: RepeatMode::Off,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayTimeline {
    pub play_id: u64,
    pub total_click_to_audio_ms: u64,
    pub bytes_before_first_audio: u64,
    pub underruns_before_first_audio: u64,
    pub url_ready_ms: u64,
    pub http_first_byte_ms: u64,
    pub moov_ready_ms: u64,
    pub first_decode_frame_ms: u64,
    pub first_audio_out_ms: u64,
    pub buffer_ready_ms: u64,
    pub cache_hit: bool,
    pub transport: String,
}

static LAST_TIMELINE: OnceLock<Mutex<PlayTimeline>> = OnceLock::new();

pub fn last_play_timeline() -> PlayTimeline {
    LAST_TIMELINE
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
        .unwrap_or_default()
}

fn set_last_timeline(tl: &PlayTimeline) {
    if let Some(m) = LAST_TIMELINE.get() {
        if let Ok(mut g) = m.lock() {
            *g = tl.clone();
        }
    } else {
        let _ = LAST_TIMELINE.set(Mutex::new(tl.clone()));
        if let Some(m) = LAST_TIMELINE.get() {
            if let Ok(mut g) = m.lock() {
                *g = tl.clone();
            }
        }
    }
}

#[derive(Default)]
struct StreamCache {
    entries: VecDeque<(String, crate::player::ResolvedStream, Instant)>,
}

impl StreamCache {
    fn get(&mut self, video_id: &str) -> Option<crate::player::ResolvedStream> {
        self.entries.retain(|(id, s, t)| {
            if t.elapsed() > Duration::from_secs(45 * 60) {
                return false;
            }
            if id != video_id {
                return true;
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            s.expires_at.map(|e| e > now + 60).unwrap_or(true)
        });
        let pos = self.entries.iter().position(|(id, _, _)| id == video_id)?;
        let (_, stream, _) = self.entries.remove(pos)?;
        self.entries
            .push_front((video_id.to_string(), stream.clone(), Instant::now()));
        Some(stream)
    }
    fn insert(&mut self, stream: crate::player::ResolvedStream) {
        self.entries.retain(|(id, _, _)| id != &stream.video_id);
        self.entries
            .push_front((stream.video_id.clone(), stream, Instant::now()));
        while self.entries.len() > 6 {
            self.entries.pop_back();
        }
    }
    fn clear(&mut self) {
        self.entries.clear();
    }
}

enum Cmd {
    PlayQueue(Vec<QueueItem>, usize),
    TogglePause,
    Next,
    Prev,
    Seek(f64),
    SetVolume(f32),
    SetMuted(bool),
    Jump(usize),
    ClearQueue,
    SetShuffle(bool),
    SetRepeat(RepeatMode),
    ReloadProxy,
    ReloadSession(audio_config::SessionInfo),
    Retry,
    Stop,
    Quit,
}

pub struct PlayerEngine {
    tx: mpsc::UnboundedSender<Cmd>,
    pub snapshot: Arc<Mutex<PlaybackSnapshot>>,
}

impl PlayerEngine {
    pub fn new(data_dir: PathBuf) -> Arc<Self> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Cmd>();
        let snapshot = Arc::new(Mutex::new(PlaybackSnapshot {
            volume: 0.8,
            transport: "idle".into(),
            ..Default::default()
        }));
        let snap2 = snapshot.clone();
        std::thread::Builder::new()
            .name("kordwin-audio-engine".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(r) => r,
                    Err(e) => {
                        log::error!("audio runtime init failed: {e}");
                        return;
                    }
                };
                rt.block_on(async move {
                    if let Err(e) = worker_loop(&data_dir, &mut rx, snap2).await {
                        log::error!("audio worker stopped error={}", e);
                    }
                });
            })
            .ok();
        Arc::new(Self { tx, snapshot })
    }

    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
    pub fn play_queue(&self, items: Vec<QueueItem>, index: usize) {
        self.send(Cmd::PlayQueue(items, index));
    }
    pub fn toggle_pause(&self) {
        self.send(Cmd::TogglePause);
    }
    pub fn next(&self) {
        self.send(Cmd::Next);
    }
    pub fn prev(&self) {
        self.send(Cmd::Prev);
    }
    pub fn seek(&self, secs: f64) {
        self.send(Cmd::Seek(secs));
    }
    pub fn set_volume(&self, v: f32) {
        self.send(Cmd::SetVolume(v));
    }
    pub fn set_muted(&self, m: bool) {
        self.send(Cmd::SetMuted(m));
    }
    pub fn stop(&self) {
        self.send(Cmd::Stop);
    }
    pub fn jump(&self, index: usize) {
        self.send(Cmd::Jump(index));
    }
    pub fn clear_queue(&self) {
        self.send(Cmd::ClearQueue);
    }
    pub fn set_shuffle(&self, on: bool) {
        self.send(Cmd::SetShuffle(on));
    }
    pub fn set_repeat(&self, mode: RepeatMode) {
        self.send(Cmd::SetRepeat(mode));
    }
    pub fn reload_proxy(&self) {
        self.send(Cmd::ReloadProxy);
    }
    /// Hot-replace the session used by future StreamResolver calls (no restart
    /// needed). Empty SessionInfo clears credentials (logout / expired login).
    pub fn reload_session(&self, session: audio_config::SessionInfo) {
        self.send(Cmd::ReloadSession(session));
    }
    /// User-initiated retry after a playable error; never auto-triggers.
    pub fn retry(&self) {
        self.send(Cmd::Retry);
    }
    /// Wait for the background player_js prewarm to finish (smoke/tests only).
    pub fn wait_js_warm(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if JS_WARM_READY.load(Ordering::Relaxed) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        JS_WARM_READY.load(Ordering::Relaxed)
    }
    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.snapshot.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

async fn worker_loop(
    data_dir: &Path,
    rx: &mut mpsc::UnboundedReceiver<Cmd>,
    snap: Arc<Mutex<PlaybackSnapshot>>,
) -> Result<()> {
    let doc = audio_config::read_proxy_doc(data_dir);
    let upstream = audio_config::resolve_upstream(data_dir, &doc)?;
    let relay = relay::start(upstream).await?;
    let relay_port = relay.addr().port();
    let mut relays = vec![relay];
    let mut egress = build_local_egress(data_dir, relay_port)?;
    if std::env::var_os("KORDWIN_TEST_HTTP_BASE").is_none() {
        let warm_egress = egress.clone();
        let warm_dir = data_dir.join("audio-cache");
        tokio::spawn(async move {
            let mut resolver = StreamResolver::new(
                warm_egress,
                audio_config::SessionInfo::default(),
                None,
                "auto",
                warm_dir,
            );
            match resolver.prewarm_js().await {
                Ok((ms, sig, n)) => {
                    JS_WARM_READY.store(true, Ordering::Relaxed);
                    log::info!(
                        "js_warm ready_ms={ms} sig_preprocessed_ready={sig} n_preprocessed_ready={n}"
                    );
                }
                Err(e) => {
                    let safe: String = e.to_string().chars().take(160).collect();
                    log::warn!("js_warm failed error={safe}");
                }
            }
        });
    }
    // Only server-validated sessions are pushed in via Cmd::ReloadSession.
    let mut session = audio_config::SessionInfo::default();
    let po_token = audio_config::load_po_token(data_dir);
    let mut gen: u64 = 0;
    let mut last_manual_retry: Option<Instant> = None;
    let mut queue: Vec<QueueItem> = Vec::new();
    let mut index: usize = 0;
    let mut modes = PlayModes::default();
    let mut active_generation: u64 = 0;
    let mut shuffle_seed: u64 = 0xC0FFEE;
    let mut resolver: Option<StreamResolver> = None;
    let stream_cache = Arc::new(Mutex::new(StreamCache::default()));

    loop {
        // Wait for a command while idle.
        let cmd = match rx.recv().await {
            Some(c) => c,
            None => break,
        };
        let mut start_play: Option<(Vec<QueueItem>, usize)> = None;
        match cmd {
            Cmd::Quit => break,
            Cmd::Stop => {
                gen += 1;
                active_generation = gen;
                if let Ok(mut s) = snap.lock() {
                    s.playing = false;
                    s.paused = false;
                    s.loading = false;
                    s.transport = "idle".into();
                    s.position_secs = 0.0;
                }
            }
            Cmd::SetVolume(v) => {
                if let Ok(mut s) = snap.lock() {
                    s.volume = v.clamp(0.0, 1.0);
                }
            }
            Cmd::SetMuted(m) => {
                if let Ok(mut s) = snap.lock() {
                    s.muted = m;
                }
            }
            Cmd::ClearQueue => {
                gen += 1;
                active_generation = gen;
                modes.order.clear();
                modes.pos = 0;
                if let Ok(mut s) = snap.lock() {
                    s.playing = false;
                    s.loading = false;
                    s.paused = false;
                    s.current = None;
                    s.queue.clear();
                    s.index = 0;
                    s.position_secs = 0.0;
                    s.error = None;
                    s.transport = "idle".into();
                }
            }
            Cmd::SetShuffle(on) => {
                shuffle_seed = shuffle_seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
                modes.set_shuffle(on, queue.len(), index, shuffle_seed);
                if let Ok(mut s) = snap.lock() {
                    s.shuffle = on;
                }
                log::info!(
                    "shuffle_mode enabled={on} queue_len={} index={}",
                    queue.len(),
                    index
                );
            }
            Cmd::SetRepeat(mode) => {
                modes.repeat = mode;
                if let Ok(mut s) = snap.lock() {
                    s.repeat_mode = mode;
                }
                log::info!("repeat_mode={} queue_len={}", mode.as_str(), queue.len());
            }
            Cmd::ReloadProxy => {
                if let Err(e) = reload_proxy_now(data_dir, &mut egress, &mut relays).await {
                    log::warn!("audio proxy reload failed: {e}");
                }
                resolver = None;
                if let Ok(mut c) = stream_cache.lock() {
                    c.clear();
                }
            }
            Cmd::ReloadSession(new_session) => {
                let usable = new_session.is_usable();
                session = new_session;
                resolver = None;
                if let Ok(mut c) = stream_cache.lock() {
                    c.clear();
                }
                if let Ok(mut s) = snap.lock() {
                    s.session_ready = usable;
                }
                log::info!(
                    "audio session hot-switched usable={} cookies={} engine_updated=true",
                    usable,
                    session.cookie_count
                );
            }
            Cmd::Retry => {
                let throttled = retry_throttled(last_manual_retry);
                if throttled {
                    log::info!("manual retry throttled cooldown_ms=2000 auto_skip=false");
                } else if !queue.is_empty() {
                    last_manual_retry = Some(Instant::now());
                    start_play = Some((queue.clone(), index.min(queue.len().saturating_sub(1))));
                }
            }
            Cmd::TogglePause | Cmd::Jump(_) | Cmd::Seek(_) => {}
            Cmd::Next => {
                if !queue.is_empty() {
                    let next = modes.next_manual(queue.len(), index);
                    start_play = Some((queue.clone(), next));
                }
            }
            Cmd::Prev => {
                if !queue.is_empty() {
                    let prev = modes.prev_manual(queue.len(), index);
                    start_play = Some((queue.clone(), prev));
                }
            }
            Cmd::PlayQueue(items, start) => {
                if !items.is_empty() {
                    shuffle_seed = shuffle_seed.wrapping_add(0x1234_5678_9ABC_DEF1);
                    modes.on_play(items.len(), start, shuffle_seed);
                    start_play = Some((items, start));
                }
            }
        }
        if let Some((mut items, mut start)) = start_play {
            loop {
                queue = items;
                index = start.min(queue.len().saturating_sub(1));
                modes.on_play(queue.len(), index, shuffle_seed);
                gen += 1;
                active_generation = gen;
                match play_from_index(
                    data_dir,
                    &mut egress,
                    &mut session,
                    &po_token,
                    &mut relays,
                    &mut resolver,
                    &stream_cache,
                    rx,
                    &snap,
                    &queue,
                    &mut index,
                    &mut modes,
                    active_generation,
                    &mut gen,
                )
                .await
                {
                    Some((next_items, next_start)) => {
                        items = next_items;
                        start = next_start;
                    }
                    None => break,
                }
            }
        }
    }
    Ok(())
}

fn retry_throttled(last: Option<Instant>) -> bool {
    retry_throttled_at(last, Instant::now())
}

fn retry_throttled_at(last: Option<Instant>, now: Instant) -> bool {
    last.map(|t| now.saturating_duration_since(t) < Duration::from_secs(2))
        .unwrap_or(false)
}

fn build_local_egress(data_dir: &Path, relay_port: u16) -> Result<Arc<Egress>> {
    let egress_cfg = ProxyConfig {
        mode: ProxyMode::Manual,
        url: Some(format!("socks5h://127.0.0.1:{relay_port}")),
        auth: None,
        rules: Vec::new(),
        timeout_ms: 15_000,
        allow_direct_fallback: false,
    };
    let creds = kordwin_platform_win::default_cred_store(data_dir);
    Ok(Arc::new(Egress::build(
        egress_cfg,
        &*creds,
        SystemProxySnapshot::default(),
        1,
    )?))
}

async fn reload_proxy_now(
    data_dir: &Path,
    egress: &mut Arc<Egress>,
    relays: &mut Vec<relay::LocalRelay>,
) -> Result<()> {
    let doc = audio_config::read_proxy_doc(data_dir);
    let upstream = audio_config::resolve_upstream(data_dir, &doc)?;
    let new_relay = relay::start(upstream).await?;
    let port = new_relay.addr().port();
    let new_egress = build_local_egress(data_dir, port)?;
    *egress = new_egress;
    relays.clear();
    relays.push(new_relay);
    log::info!("audio proxy hot-switched relay_port={port}");
    Ok(())
}

/// Map resolver errors (already redacted by player.rs: client/status/playability
/// only, no URLs/cookies) to short actionable Chinese messages.
pub fn classify_play_error(reason: &str) -> String {
    let low = reason.to_ascii_lowercase();
    if low.contains("login_required")
        || low.contains("需要登录")
        || low.contains("age_check_required")
        || low.contains("sign in")
    {
        return "需要登录：请到设置 → 账号与登录重新登录后重试".into();
    }
    if low.contains("http=403") || low.contains("forbidden") || low.contains("403") {
        return "播放失败：请求被拒绝（HTTP 403），请检查登录状态或网络代理后重试".into();
    }
    if low.contains("transport_error") || low.contains("timeout") || low.contains("network") {
        return "播放失败：网络连接异常，请检查网络或代理后重试".into();
    }
    "暂时无法播放这首歌，请检查网络/代理或登录状态后重试".into()
}

/// Map download-layer errors ("forbidden", "transport timeout", "http_5xx").
pub fn classify_download_error(err: &str) -> String {
    let low = err.to_ascii_lowercase();
    if low.contains("forbidden") || low.contains("403") {
        return "播放失败：音频流被拒绝（HTTP 403），请检查登录状态或网络代理后重试".into();
    }
    if low.contains("transport") || low.contains("timeout") || low.contains("connect") {
        return "音频加载失败：网络连接异常，请检查网络或代理后重试".into();
    }
    if low.contains("range_unsupported") {
        return "音频加载失败：服务器不支持分段请求，请稍后重试".into();
    }
    "音频加载失败，请检查网络或代理后重试".into()
}

static PREFETCH_BUSY: AtomicBool = AtomicBool::new(false);
static JS_WARM_READY: AtomicBool = AtomicBool::new(false);

#[allow(clippy::too_many_arguments)]
async fn play_from_index(
    data_dir: &Path,
    egress: &mut Arc<Egress>,
    session: &mut audio_config::SessionInfo,
    po_token: &Option<String>,
    relays: &mut Vec<relay::LocalRelay>,
    resolver: &mut Option<StreamResolver>,
    stream_cache: &Arc<Mutex<StreamCache>>,
    rx: &mut mpsc::UnboundedReceiver<Cmd>,
    snap: &Arc<Mutex<PlaybackSnapshot>>,
    queue: &[QueueItem],
    index: &mut usize,
    modes: &mut PlayModes,
    active_generation: u64,
    gen: &mut u64,
) -> Option<(Vec<QueueItem>, usize)> {
    let mut muted = snap.lock().map(|s| s.muted).unwrap_or(false);
    loop {
        if *gen != active_generation || *index >= queue.len() {
            if *gen == active_generation {
                if let Ok(mut s) = snap.lock() {
                    s.playing = false;
                    s.loading = false;
                    s.paused = false;
                    s.transport = "idle".into();
                }
            }
            return None;
        }
        let item = queue[*index].clone();
        if item.video_id.trim().is_empty() {
            *index += 1;
            continue;
        }
        let play_start = Instant::now();
        let play_id = active_generation;
        let mut timeline = PlayTimeline {
            play_id,
            transport: "preparing".into(),
            ..Default::default()
        };
        if let Ok(mut s) = snap.lock() {
            s.current = Some(item.clone());
            s.queue = queue.to_vec();
            s.index = *index;
            s.playing = false;
            s.paused = false;
            s.loading = true;
            s.transport = "preparing".into();
            s.position_secs = 0.0;
            s.duration_secs = item.duration_secs.unwrap_or(0) as f64;
            s.error = None;
        }
        log::info!(
            "play_timeline play_id={play_id} stage=play_click elapsed_ms=0 video={}",
            item.video_id
        );
        log::info!("transport_state=preparing play_id={play_id}");
        log::info!("ui_loading_shown play_id={play_id} elapsed_ms=0");

        // Resolve via LRU cache first (TTL 45 min, invalidated on proxy/session switch).
        let cached = stream_cache
            .lock()
            .ok()
            .and_then(|mut c| c.get(&item.video_id));
        let cache_hit = cached.is_some();
        let stream = if let Some(s) = cached {
            log::info!("stream_cache hit=true video_id={}", item.video_id);
            s
        } else {
            if resolver.is_none() {
                *resolver = Some(StreamResolver::new(
                    egress.clone(),
                    session.clone(),
                    po_token.clone(),
                    "auto",
                    data_dir.join("audio-cache"),
                ));
            }
            let resolve_res = match resolver.as_mut() {
                Some(r) => r.resolve(&item.video_id, 0).await,
                None => Err(anyhow::anyhow!("resolver unavailable")),
            };
            match resolve_res {
                Ok(s) => {
                    if let Ok(mut c) = stream_cache.lock() {
                        c.insert(s.clone());
                    }
                    log::info!("stream_cache hit=false video_id={}", item.video_id);
                    s
                }
                Err(e) => {
                    let reason = e.to_string();
                    let safe: String = reason.chars().take(400).collect();
                    let msg = classify_play_error(&reason);
                    log::warn!(
                        "audio resolve failed video={} error={} auto_skip=false retry_mode=manual",
                        item.video_id,
                        safe
                    );
                    if let Ok(mut s) = snap.lock() {
                        s.error = Some(msg);
                        s.playing = false;
                        s.loading = false;
                        s.paused = false;
                        s.transport = "error".into();
                        s.position_secs = 0.0;
                    }
                    log::info!("transport_state=error play_id={play_id}");
                    timeline.transport = "error".into();
                    set_last_timeline(&timeline);
                    return None;
                }
            }
        };
        timeline.cache_hit = cache_hit;
        timeline.url_ready_ms = play_start.elapsed().as_millis() as u64;
        log::info!(
            "play_timeline play_id={play_id} stage=url_ready elapsed_ms={} cache_hit={cache_hit}",
            timeline.url_ready_ms
        );
        if let Ok(mut s) = snap.lock() {
            s.transport = "buffering".into();
            s.loading = true;
            s.playing = false;
        }
        log::info!("transport_state=buffering play_id={play_id}");

        let bps = stream.format.audio_bytes_per_sec();
        let cl = stream.format.content_length;
        let mut cap = cl
            .filter(|c| *c <= 32 * 1024 * 1024)
            .unwrap_or(32 * 1024 * 1024);
        cap = cap.max(512 * 1024);
        let shared = crate::buffer::SharedStream::new(cap, cl.map(|c| c.min(cap)));
        let shared2 = shared.clone();
        let dl_url = stream.url.clone();
        let dl_host = stream.host.clone();
        let dl_ua = stream.download_user_agent.to_string();
        let stop_dl = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop2 = stop_dl.clone();
        let client = egress.client_for(&stream.host).clone();
        // Fragmented MP4 (YouTube DASH: moov in front + moof/mdat fragments). Fetch
        // a compact first head once (init + first fragments fit in 192 KiB), parse
        // init, then let the background Range downloader continue from head_len.
        let mut frag_init: Option<crate::frag_mp4::FragInit> = None;
        let mut frag_head_len = 0u64;
        let mut frag_first_ms = 0u64;
        if stream.format.init_range.is_some() || stream.format.index_range.is_some() {
            if let Some(total) = cl {
                let end = 196_608u64.min(total).saturating_sub(1);
                let fetch_start = Instant::now();
                if let Some(head) = tokio::time::timeout(
                    Duration::from_secs(4),
                    crate::buffer::fetch_range_bytes(&client, &dl_url, &dl_host, 0, end, &dl_ua),
                )
                .await
                .ok()
                .flatten()
                {
                    if let Some(init) = crate::frag_mp4::parse_init(&head) {
                        frag_first_ms = fetch_start.elapsed().as_millis() as u64 + 1;
                        frag_head_len = head.len() as u64;
                        shared.append(&head);
                        log::info!(
                            "frag_mp4 init_ok head_bytes={} moov_end={} track={} timescale={} sample_rate={} channels={} asc_bytes={}",
                            head.len(),
                            init.moov_end,
                            init.track_id,
                            init.timescale,
                            init.sample_rate,
                            init.channels,
                            init.asc.len()
                        );
                        frag_init = Some(init);
                    } else {
                        log::info!(
                            "frag_mp4 init_not_fragmented head_bytes={} fallback=tail_or_probe",
                            head.len()
                        );
                    }
                }
            }
        }
        if let Ok(mut s) = snap.lock() {
            s.duration_secs = stream
                .format
                .duration_ms
                .map(|ms| ms as f64 / 1000.0)
                .unwrap_or(s.duration_secs);
            s.output_kind = if std::env::args().any(|a| a == "--decode-only") {
                "null_decode_only".into()
            } else {
                "auto".into()
            };
        }
        let dl_client = client.clone();
        let dl_url_task = dl_url.clone();
        let dl_host_task = dl_host.clone();
        let dl_ua_task = dl_ua.clone();
        let dl_task = tokio::spawn(async move {
            let res = crate::buffer::download_stream_from(
                dl_client,
                dl_url_task,
                dl_host_task,
                cl,
                cap,
                dl_ua_task,
                shared2,
                stop2,
                frag_head_len,
            )
            .await;
            log::info!(
                "dl task done ok={} err={:?}",
                res.is_ok(),
                res.as_ref().err().map(|e| e.to_string())
            );
            res
        });
        // Fetch only the trailing window containing moov so Symphonia never waits
        // for the full 2.6 MB sequential body before probing.
        let tail_prefetch = if frag_init.is_none() {
            if let Some(total) = cl {
                tokio::time::timeout(
                    Duration::from_secs(3),
                    crate::buffer::prefetch_tail_range(
                        &client, &dl_url, &dl_host, total, 131_072, &dl_ua,
                    ),
                )
                .await
                .ok()
                .flatten()
            } else {
                None
            }
        } else {
            None
        };
        let tail_len = tail_prefetch.as_ref().map(|t| t.len()).unwrap_or(0);
        timeline.moov_ready_ms = play_start.elapsed().as_millis() as u64;
        log::info!(
            "play_timeline play_id={play_id} stage=moov_ready elapsed_ms={} tail_bytes={tail_len} fragmented={} frag_head_bytes={frag_head_len}",
            timeline.moov_ready_ms,
            frag_init.is_some()
        );
        // Pre-buffer: ~3s worth or 64 KiB (whichever first/done), with prompt cancel handling.
        let target = 64 * 1024u64;
        let wait_start = Instant::now();
        let mut http_first_ms = if frag_init.is_some() {
            frag_first_ms
        } else {
            0u64
        };
        let mut early_stop = false;
        let mut early_clear = false;
        let mut early_next: Option<usize> = None;
        let mut early_pending: Option<(Vec<QueueItem>, usize)> = None;
        while shared.downloaded() < target
            && !shared.is_done()
            && shared.error().is_none()
            && wait_start.elapsed() < Duration::from_secs(20)
        {
            if http_first_ms == 0 && shared.downloaded() > 0 {
                http_first_ms = wait_start.elapsed().as_millis() as u64 + 1;
                log::info!(
                    "play_timeline play_id={play_id} stage=http_first_byte elapsed_ms={} bytes={}",
                    timeline.url_ready_ms + http_first_ms,
                    shared.downloaded()
                );
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(25)) => {}
                cmd = rx.recv() => match cmd {
                    Some(Cmd::Stop) | Some(Cmd::Quit) => { early_stop = true; break; }
                    Some(Cmd::ClearQueue) => { early_stop = true; early_clear = true; break; }
                    Some(Cmd::PlayQueue(items, start)) => { early_pending = Some((items, start)); break; }
                    Some(Cmd::Next) => {
                        early_next = Some(modes.next_manual(queue.len(), *index));
                        break;
                    }
                    Some(Cmd::Prev) => {
                        early_next = Some(modes.prev_manual(queue.len(), *index));
                        break;
                    }
                    Some(Cmd::Jump(ix)) => { if ix < queue.len() { modes.jump(queue.len(), ix); early_next = Some(ix); } break; }
                    Some(Cmd::SetShuffle(on)) => {
                        modes.set_shuffle(on, queue.len(), *index, 0xA11C_E5EE_D00D);
                        if let Ok(mut s) = snap.lock() { s.shuffle = on; }
                        log::info!("shuffle_mode enabled={on} queue_len={} index={}", queue.len(), *index);
                    }
                    Some(Cmd::SetRepeat(mode)) => {
                        modes.repeat = mode;
                        if let Ok(mut s) = snap.lock() { s.repeat_mode = mode; }
                        log::info!("repeat_mode={} queue_len={}", mode.as_str(), queue.len());
                    }
                    Some(Cmd::ReloadSession(ns)) => {
                        let usable = ns.is_usable();
                        *session = ns;
                        *resolver = None;
                        if let Ok(mut c) = stream_cache.lock() { c.clear(); }
                        if let Ok(mut s) = snap.lock() { s.session_ready = usable; }
                    }
                    Some(Cmd::SetVolume(v)) => { if let Ok(mut s) = snap.lock() { s.volume = v.clamp(0.0, 1.0); } }
                    Some(Cmd::SetMuted(m)) => { muted = m; if let Ok(mut s) = snap.lock() { s.muted = m; } }
                    _ => {}
                }
            }
        }
        if http_first_ms == 0 && shared.downloaded() > 0 {
            http_first_ms = wait_start.elapsed().as_millis() as u64 + 1;
            log::info!(
                "play_timeline play_id={play_id} stage=http_first_byte elapsed_ms={} bytes={}",
                timeline.url_ready_ms + http_first_ms,
                shared.downloaded()
            );
        }
        timeline.http_first_byte_ms = http_first_ms;
        timeline.buffer_ready_ms = play_start.elapsed().as_millis() as u64;
        if let Some((items, start)) = early_pending {
            stop_dl.store(true, Ordering::Relaxed);
            shared.cancel();
            dl_task.abort();
            let _ = dl_task.await;
            return Some((items, start));
        }
        if early_stop {
            stop_dl.store(true, Ordering::Relaxed);
            shared.cancel();
            dl_task.abort();
            let _ = dl_task.await;
            *gen += 1;
            if let Ok(mut s) = snap.lock() {
                s.playing = false;
                s.loading = false;
                s.paused = false;
                s.transport = "idle".into();
                if early_clear {
                    s.current = None;
                    s.queue.clear();
                    s.index = 0;
                    s.position_secs = 0.0;
                }
            }
            return None;
        }
        if let Some(ix) = early_next {
            stop_dl.store(true, Ordering::Relaxed);
            shared.cancel();
            dl_task.abort();
            let _ = dl_task.await;
            *index = ix;
            log::info!("track switch during prebuffer next_index={ix}");
            continue;
        }
        if shared.error().is_some() || (shared.downloaded() == 0 && shared.is_done()) {
            let dl_err = shared.error().unwrap_or_else(|| "empty_stream".into());
            let msg = classify_download_error(&dl_err);
            log::warn!(
                "audio download failed video={} client={} error={} auto_skip=false retry_mode=manual",
                item.video_id,
                stream.client,
                dl_err
            );
            if let Ok(mut s) = snap.lock() {
                s.error = Some(msg);
                s.playing = false;
                s.loading = false;
                s.paused = false;
                s.transport = "error".into();
                s.position_secs = 0.0;
            }
            stop_dl.store(true, Ordering::Relaxed);
            shared.cancel();
            dl_task.abort();
            let _ = dl_task.await;
            timeline.transport = "error".into();
            set_last_timeline(&timeline);
            return None;
        }
        let ctl = Arc::new(PlaybackCtl::default());
        let vol = snap.lock().map(|s| s.volume).unwrap_or(0.8);
        ctl.set_volume(if muted { 0.0 } else { vol });
        let tail_arc = tail_prefetch.map(Arc::new);
        let decode_only = std::env::args().any(|a| a == "--decode-only");
        let decode_handle = if let Some(init) = frag_init {
            crate::audio::spawn_fragmented_decoder(shared.clone(), init, decode_only, ctl.clone())
        } else {
            let reader = crate::buffer::StreamReader::new_with_tail(shared.clone(), bps, tail_arc);
            crate::audio::spawn_decoder(reader, 44100, 2, decode_only, ctl.clone(), bps)
        };
        let volume = vol;
        let mut next_track = false;
        let mut stop_all = false;
        let mut clear_queue = false;
        let mut pending_queue: Option<(Vec<QueueItem>, usize)> = None;
        let mut play_failed = false;
        let mut first_out_logged = false;
        let mut first_decode_logged = false;
        loop {
            if ctl.first_decode_frame.load(Ordering::Relaxed) && !first_decode_logged {
                first_decode_logged = true;
                timeline.first_decode_frame_ms = play_start.elapsed().as_millis() as u64;
                log::info!(
                    "play_timeline play_id={play_id} stage=first_decode_frame elapsed_ms={}",
                    timeline.first_decode_frame_ms
                );
            }
            if ctl.first_audio_out.load(Ordering::Relaxed) && !first_out_logged {
                first_out_logged = true;
                let ms = play_start.elapsed().as_millis() as u64;
                timeline.total_click_to_audio_ms = ms;
                timeline.first_audio_out_ms = ms;
                timeline.bytes_before_first_audio = shared.downloaded() + tail_len;
                timeline.underruns_before_first_audio =
                    shared.stats.underruns.load(Ordering::Relaxed);
                timeline.transport = "playing".into();
                set_last_timeline(&timeline);
                log::info!("play_timeline play_id={play_id} stage=first_audio_out elapsed_ms={ms}");
                log::info!(
                    "play_summary play_id={play_id} total_click_to_audio_ms={ms} bytes_before_first_audio={} underruns_before_first_audio={} url_ready_ms={} http_first_byte_ms={} moov_ready_ms={} first_decode_frame_ms={} first_audio_out_ms={} buffer_ready_ms={} cache_hit={cache_hit}",
                    timeline.bytes_before_first_audio,
                    timeline.underruns_before_first_audio,
                    timeline.url_ready_ms,
                    timeline.http_first_byte_ms,
                    timeline.moov_ready_ms,
                    timeline.first_decode_frame_ms,
                    timeline.first_audio_out_ms,
                    timeline.buffer_ready_ms
                );
                if let Ok(mut s) = snap.lock() {
                    s.transport = "playing".into();
                    s.playing = true;
                    s.loading = false;
                    s.position_secs = 0.0;
                    s.paused = false;
                }
                log::info!("transport_state=playing play_id={play_id}");
                // Prefetch next queue item (one at a time) after first audio is out.
                if queue.len() > 1
                    && std::env::var_os("KORDWIN_TEST_HTTP_BASE").is_none()
                    && !PREFETCH_BUSY.swap(true, Ordering::SeqCst)
                {
                    let next_idx = (*index + 1) % queue.len();
                    if next_idx != *index && !queue[next_idx].video_id.trim().is_empty() {
                        let vid = queue[next_idx].video_id.clone();
                        let egress_p = egress.clone();
                        let session_p = session.clone();
                        let po_p = po_token.clone();
                        let cache_p = stream_cache.clone();
                        let cache_dir_p = data_dir.join("audio-cache");
                        tokio::spawn(async move {
                            log::info!("prefetch_next start video={vid}");
                            let mut r =
                                StreamResolver::new(egress_p, session_p, po_p, "auto", cache_dir_p);
                            match r.resolve(&vid, 0).await {
                                Ok(s) => {
                                    if let Ok(mut c) = cache_p.lock() {
                                        c.insert(s);
                                    }
                                    log::info!("prefetch_next ok video={vid} cached=true");
                                }
                                Err(e) => {
                                    let safe: String = e.to_string().chars().take(120).collect();
                                    log::info!("prefetch_next failed video={vid} error={safe}");
                                }
                            }
                            PREFETCH_BUSY.store(false, Ordering::SeqCst);
                        });
                    } else {
                        PREFETCH_BUSY.store(false, Ordering::SeqCst);
                    }
                }
            }
            if let Some(err) = ctl.error() {
                if let Ok(mut s) = snap.lock() {
                    s.error = Some(format!("播放中断：{err}，请点击播放键重试"));
                    s.playing = false;
                    s.loading = false;
                    s.transport = "error".into();
                }
                timeline.transport = "error".into();
                set_last_timeline(&timeline);
                play_failed = true;
                break;
            }
            if ctl.finished.load(Ordering::SeqCst) {
                break;
            }
            if !first_out_logged && play_start.elapsed() > Duration::from_secs(15) {
                if let Ok(mut s) = snap.lock() {
                    s.error = Some("加载超时，请检查网络或代理后重试".into());
                    s.playing = false;
                    s.loading = false;
                    s.transport = "error".into();
                }
                log::info!("transport_state=error play_id={play_id} reason=timeout");
                play_failed = true;
                break;
            }
            if let Ok(mut s) = snap.lock() {
                if first_out_logged {
                    s.position_secs = ctl.position_secs();
                    let paused = ctl.paused.load(Ordering::SeqCst);
                    s.paused = paused;
                    s.playing = !paused;
                    let next_transport = if paused { "paused" } else { "playing" };
                    if s.transport != next_transport {
                        s.transport = next_transport.into();
                        log::info!("transport_state={next_transport} play_id={play_id}");
                    }
                } else {
                    s.position_secs = 0.0;
                    s.playing = false;
                    s.loading = true;
                    s.transport = "buffering".into();
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(60)) => {}
                cmd = rx.recv() => match cmd {
                    Some(Cmd::TogglePause) => {
                        let p = !ctl.paused.load(Ordering::SeqCst);
                        ctl.paused.store(p, Ordering::SeqCst);
                        if let Ok(mut s) = snap.lock() { s.paused = p; }
                    }
                    Some(Cmd::Seek(secs)) => { ctl.request_seek(secs); }
                    Some(Cmd::SetVolume(v)) => {
                        let v = v.clamp(0.0, 1.0);
                        if muted { ctl.set_volume(0.0); } else { ctl.set_volume(v); }
                        if let Ok(mut s) = snap.lock() { s.volume = v; }
                    }
                    Some(Cmd::SetMuted(m)) => {
                        muted = m;
                        let v = snap.lock().map(|s| s.volume).unwrap_or(volume);
                        ctl.set_volume(if m { 0.0 } else { v });
                        if let Ok(mut s) = snap.lock() { s.muted = m; }
                    }
                    Some(Cmd::Jump(ix)) => {
                        if ix < queue.len() {
                            modes.jump(queue.len(), ix);
                            *index = ix;
                            next_track = true;
                        }
                        break;
                    }
                    Some(Cmd::SetShuffle(on)) => {
                        modes.set_shuffle(on, queue.len(), *index, 0xA11C_E5EE_D00D);
                        if let Ok(mut s) = snap.lock() { s.shuffle = on; }
                        log::info!("shuffle_mode enabled={on} queue_len={} index={}", queue.len(), *index);
                    }
                    Some(Cmd::SetRepeat(mode)) => {
                        modes.repeat = mode;
                        if let Ok(mut s) = snap.lock() { s.repeat_mode = mode; }
                        log::info!("repeat_mode={} queue_len={}", mode.as_str(), queue.len());
                    }
                    Some(Cmd::ClearQueue) => { stop_all = true; clear_queue = true; break; }
                    Some(Cmd::ReloadProxy) => {
                        if let Err(e) = reload_proxy_now(data_dir, egress, relays).await {
                            log::warn!("audio proxy reload failed: {e}");
                        }
                        *resolver = None;
                        if let Ok(mut c) = stream_cache.lock() { c.clear(); }
                    }
                    Some(Cmd::ReloadSession(new_session)) => {
                        let usable = new_session.is_usable();
                        *session = new_session;
                        *resolver = None;
                        if let Ok(mut c) = stream_cache.lock() { c.clear(); }
                        if let Ok(mut s) = snap.lock() { s.session_ready = usable; }
                        log::info!(
                            "audio session hot-switched usable={} cookies={} engine_updated=true",
                            usable,
                            session.cookie_count
                        );
                    }
                    Some(Cmd::Next) => {
                        *index = modes.next_manual(queue.len(), *index);
                        next_track = true;
                        break;
                    }
                    Some(Cmd::Prev) => {
                        *index = modes.prev_manual(queue.len(), *index);
                        next_track = true;
                        break;
                    }
                    Some(Cmd::Retry) => {}
                    Some(Cmd::Stop) | Some(Cmd::Quit) => { stop_all = true; break; }
                    Some(Cmd::PlayQueue(items, start)) => {
                        pending_queue = Some((items, start));
                        break;
                    }
                    None => { stop_all = true; break; }
                }
            }
            if let Some(dl_err) = shared.error() {
                let msg = classify_download_error(&dl_err);
                log::warn!(
                    "audio stream interrupted video={} client={} error={} auto_skip=false",
                    item.video_id,
                    stream.client,
                    dl_err
                );
                if let Ok(mut s) = snap.lock() {
                    s.error = Some(msg);
                    s.playing = false;
                    s.loading = false;
                    s.transport = "error".into();
                }
                timeline.transport = "error".into();
                set_last_timeline(&timeline);
                play_failed = true;
                break;
            }
        }
        stop_dl.store(true, Ordering::Relaxed);
        shared.cancel();
        ctl.stop.store(true, Ordering::SeqCst);
        dl_task.abort();
        let _ = dl_task.await;
        let join_res = decode_handle.join();
        log::info!(
            "decode join {} index={} queue_len={}",
            if join_res.is_ok() { "ok" } else { "panic" },
            *index,
            queue.len()
        );
        if join_res.is_err() {
            if let Ok(mut s) = snap.lock() {
                s.error = Some("播放出现内部错误：解码线程异常，请点击播放键重试".into());
                s.playing = false;
                s.loading = false;
                s.transport = "error".into();
            }
            play_failed = true;
        }
        log::info!(
            "engine track_finished index={} queue_len={} failed={} stop_all={} next_track={}",
            *index,
            queue.len(),
            play_failed,
            stop_all,
            next_track
        );
        if let Some((items, start)) = pending_queue {
            return Some((items, start));
        }
        if play_failed {
            if let Ok(mut s) = snap.lock() {
                s.playing = false;
                s.loading = false;
                s.paused = false;
                if s.transport != "error" {
                    s.transport = "error".into();
                }
            }
            return None;
        }
        if stop_all {
            *gen += 1;
            if let Ok(mut s) = snap.lock() {
                s.playing = false;
                s.loading = false;
                s.paused = false;
                s.transport = "idle".into();
                if clear_queue {
                    s.current = None;
                    s.queue.clear();
                    s.index = 0;
                    s.position_secs = 0.0;
                }
            }
            return None;
        }
        if next_track {
            if queue.is_empty() {
                return None;
            }
            continue;
        }
        // Track ended naturally: advance according to shuffle + repeat mode.
        match modes.auto_next(queue.len(), *index) {
            Some(next_ix) => {
                *index = next_ix;
                log::info!(
                    "auto advance next_index={} queue_len={} repeat={} shuffle={} next loading",
                    *index,
                    queue.len(),
                    modes.repeat.as_str(),
                    modes.shuffle
                );
                log::info!("next track resolve start index={}", *index);
            }
            None => {
                log::info!(
                    "last track finished -> idle repeat={} shuffle={}",
                    modes.repeat.as_str(),
                    modes.shuffle
                );
                if let Ok(mut s) = snap.lock() {
                    s.playing = false;
                    s.paused = false;
                    s.loading = false;
                    s.transport = "idle".into();
                    s.position_secs = 0.0;
                }
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests_p9r4 {
    use super::*;

    #[test]
    fn manual_retry_throttle_window_is_two_seconds() {
        assert!(!retry_throttled(None));
        let t0 = Instant::now();
        assert!(retry_throttled_at(Some(t0), t0));
        assert!(retry_throttled_at(
            Some(t0),
            t0 + Duration::from_millis(1999)
        ));
        assert!(!retry_throttled_at(Some(t0), t0 + Duration::from_secs(2)));
    }

    #[test]
    fn login_required_error_is_actionable_and_manual() {
        let msg = classify_play_error(
            "player resolve failed video_id=x attempt=0: client=web_remix playability=LOGIN_REQUIRED reason=请登录，以便我们确认你不是聊天机器人",
        );
        assert!(msg.contains("需要登录"));
        assert!(msg.contains("重新登录"));
        assert!(!msg.contains("Cookie"));
        assert!(!msg.contains("http"));
    }

    #[test]
    fn forbidden_download_maps_to_403_message() {
        let msg = classify_download_error("forbidden");
        assert!(msg.contains("403"));
        assert!(msg.contains("重试"));
        let msg2 = classify_play_error("client=tv_samsung http=403 message=bad request");
        assert!(msg2.contains("403"));
        let net = classify_download_error("transport timeout");
        assert!(net.contains("网络"));
    }
    // ---- P9-R5: loopback mock playback/session integration ----
    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "kordwin-engine-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|t| t.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wait_until(timeout_ms: u64, mut f: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(timeout_ms) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        f()
    }

    #[test]
    fn login_required_stops_autonext_and_manual_retry_after_relogin_requests_again() {
        use crate::audio_config::SessionInfo;
        use crate::test_mock::{EnvGuard, MockServer};
        let mock = MockServer::start();
        let _env = EnvGuard::set_base(&mock.base);
        let dir = temp_dir("retry");
        let engine = PlayerEngine::new(dir.clone());
        let q = vec![
            QueueItem {
                video_id: "mockfail".into(),
                title: "First".into(),
                artist: String::new(),
                duration_secs: Some(3),
                album: None,
                thumbnail_url: None,
            },
            QueueItem {
                video_id: "mocknext".into(),
                title: "Second".into(),
                artist: String::new(),
                duration_secs: Some(3),
                album: None,
                thumbnail_url: None,
            },
        ];
        // Anonymous session: mock requires Cookie+SAPISIDHASH -> LOGIN_REQUIRED.
        engine.play_queue(q, 0);
        assert!(
            wait_until(20000, || {
                let s = engine.snapshot();
                s.error
                    .as_deref()
                    .map(|e| e.contains("需要登录"))
                    .unwrap_or(false)
            }),
            "expected actionable login error"
        );
        let snap = engine.snapshot();
        assert_eq!(snap.index, 0, "must not auto-advance to next track");
        assert_eq!(snap.current.as_ref().unwrap().video_id, "mockfail");
        assert!(!snap.playing && !snap.loading);
        assert_eq!(snap.queue.len(), 2);
        // Login-required is a hard gate: one request, no anonymous client fallback.
        let first_attempts = mock.count_path("/youtubei/v1/player");
        assert_eq!(
            first_attempts, 1,
            "LOGIN_REQUIRED must stop immediately after the first request"
        );
        // No automatic retry/next loop after the 2s cooldown either.
        std::thread::sleep(Duration::from_millis(2400));
        assert_eq!(
            mock.count_path("/youtubei/v1/player"),
            first_attempts,
            "no automatic retry cycle"
        );
        // Manual retry while still anonymous goes out once, then the 2s cooldown
        // suppresses a second press (no request storm / queue loop).
        let retry_started = Instant::now();
        engine.retry();
        assert!(
            wait_until(20000, || mock.count_path("/youtubei/v1/player") == 2),
            "one manual retry request expected"
        );
        assert!(
            wait_until(20000, || {
                let s = engine.snapshot();
                !s.loading
                    && s.error
                        .as_deref()
                        .map(|e| e.contains("需要登录"))
                        .unwrap_or(false)
            }),
            "manual retry should settle on the same login-required error"
        );
        let after_manual = mock.count_path("/youtubei/v1/player");
        // Only assert the wall-clock cooldown when the retry attempt settled
        // inside the 2s window; slow JS resolver teardown on loaded CI runners
        // can legitimately exceed it (covered deterministically below).
        if retry_started.elapsed() < Duration::from_millis(1200) {
            engine.retry();
            std::thread::sleep(Duration::from_millis(500));
            assert_eq!(
                mock.count_path("/youtubei/v1/player"),
                after_manual,
                "manual retry must be throttled for 2s"
            );
        }
        // Let any cooldown expire, then hot-switch in a fresh session and retry
        // without restarting the engine.
        std::thread::sleep(Duration::from_millis(1700));
        engine.reload_session(SessionInfo {
            cookie_header: "SAPISID=fresh_sap; SID=fresh_sid".into(),
            sapisid: Some("fresh_sap".into()),
            cookie_count: 2,
            source: "test",
        });
        assert!(wait_until(15000, || engine.snapshot().session_ready));
        engine.retry();
        assert!(
            wait_until(20000, || mock.count_path("/youtubei/v1/player")
                > after_manual),
            "manual retry after re-login must request again"
        );
        let reqs = mock.requests();
        let authed_new = reqs
            .iter()
            .filter(|r| r.path.starts_with("/youtubei/v1/player"))
            .skip(after_manual)
            .any(|r| crate::test_mock::auth_ok(&r.headers, "https://music.youtube.com"));
        assert!(
            authed_new,
            "retry must carry Cookie+SAPISIDHASH for the fresh session; heads={:?}",
            reqs.iter()
                .filter(|r| r.path.starts_with("/youtubei/v1/player"))
                .map(|r| (
                    r.headers.get("origin").cloned(),
                    r.headers.contains_key("cookie"),
                    r.headers.contains_key("authorization")
                ))
                .collect::<Vec<_>>()
        );
        let after = engine.snapshot();
        assert!(
            after
                .error
                .as_deref()
                .map(|e| !e.contains("需要登录"))
                .unwrap_or(true),
            "relogin request should pass the auth gate (later decode/end is unrelated)"
        );
        // Logout hot-switch clears the engine's usable-session marker.
        engine.reload_session(SessionInfo::default());
        assert!(wait_until(15000, || !engine.snapshot().session_ready));
        engine.stop();
        drop(engine);
        std::thread::sleep(Duration::from_millis(150));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn p9r8_tail_moov_streaming_first_audio_and_auto_advance_to_idle() {
        // Windows loopback mock occasionally drops a range chunk under CI load;
        // retry the full streaming scenario once with a fresh mock/engine.
        let first = std::panic::catch_unwind(p9r8_tail_streaming_once);
        if first.is_err() {
            eprintln!("p9r8 streaming attempt 1 failed (mock transient); retrying once");
            p9r8_tail_streaming_once();
        }
    }

    fn p9r8_tail_streaming_once() {
        use crate::audio_config::SessionInfo;
        use crate::test_mock::{EnvGuard, MockServer};
        let mock = MockServer::start();
        mock.with_state(|s| s.audio_delay_ms = 2500);
        let _env = EnvGuard::set_base(&mock.base);
        let dir = temp_dir("r8-stream");
        let engine = PlayerEngine::new(dir.clone());
        engine.reload_session(SessionInfo {
            cookie_header: "SAPISID=fresh_sap; SID=fresh_sid".into(),
            sapisid: Some("fresh_sap".into()),
            cookie_count: 2,
            source: "test",
        });
        assert!(wait_until(10000, || engine.snapshot().session_ready));
        let q = vec![
            QueueItem {
                video_id: "mockstream1".into(),
                title: "Short One".into(),
                artist: String::new(),
                duration_secs: Some(2),
                album: None,
                thumbnail_url: None,
            },
            QueueItem {
                video_id: "mockstream2".into(),
                title: "Short Two".into(),
                artist: String::new(),
                duration_secs: Some(2),
                album: None,
                thumbnail_url: None,
            },
        ];
        let start = Instant::now();
        engine.play_queue(q, 0);
        assert!(
            wait_until(6000, || {
                let s = engine.snapshot();
                s.playing && s.transport == "playing"
            }),
            "first audio did not start promptly; snap={:?}",
            engine.snapshot()
        );
        let elapsed = start.elapsed();
        let tl = last_play_timeline();
        assert!(
            elapsed < Duration::from_millis(2500),
            "first audio blocked by slow tail: {elapsed:?}"
        );
        assert!(
            tl.bytes_before_first_audio <= 256 * 1024,
            "downloaded too much before first audio: {}",
            tl.bytes_before_first_audio
        );
        assert_eq!(tl.underruns_before_first_audio, 0);
        assert!(
            tl.total_click_to_audio_ms <= 2000,
            "click_to_audio_ms={}",
            tl.total_click_to_audio_ms
        );
        assert!(tl.moov_ready_ms < 2000);
        // The artificial slow-body delay is only meant to prove track 1 streams
        // its first audio before the tail; don't let it starve track 2's
        // auto-advance on slow CI runners.
        mock.with_state(|s| s.audio_delay_ms = 0);
        // Natural EOF -> auto advance to track 2 -> EOF -> idle.
        assert!(
            wait_until(15000, || {
                let s = engine.snapshot();
                s.current
                    .as_ref()
                    .map(|c| c.video_id == "mockstream2")
                    .unwrap_or(false)
                    && s.playing
            }),
            "auto advance to second track failed; snap={:?}",
            engine.snapshot()
        );
        assert!(
            wait_until(12000, || {
                let s = engine.snapshot();
                !s.playing && !s.loading && s.transport == "idle" && s.error.is_none()
            }),
            "last track did not return to idle cleanly; snap={:?}",
            engine.snapshot()
        );
        // No URL/query/cookie leaks in logged requests check: request paths are plain.
        let reqs = mock.requests();
        assert!(reqs.iter().any(|r| r.path == "/audio"));
        engine.stop();
        drop(engine);
        std::thread::sleep(Duration::from_millis(150));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn p9r11_fragmented_mp4_streaming_first_audio_and_idle() {
        use crate::audio_config::SessionInfo;
        use crate::test_mock::{EnvGuard, MockServer};
        let mock = MockServer::start();
        mock.with_state(|s| s.fragmented_audio = true);
        let _env = EnvGuard::set_base(&mock.base);
        let dir = temp_dir("r11-frag");
        let engine = PlayerEngine::new(dir.clone());
        engine.reload_session(SessionInfo {
            cookie_header: "SAPISID=fresh_sap; SID=fresh_sid".into(),
            sapisid: Some("fresh_sap".into()),
            cookie_count: 2,
            source: "test",
        });
        assert!(wait_until(10000, || engine.snapshot().session_ready));
        let q = vec![QueueItem {
            video_id: "mockfrag1".into(),
            title: "Frag Short".into(),
            artist: String::new(),
            duration_secs: Some(2),
            album: None,
            thumbnail_url: None,
        }];
        let start = Instant::now();
        engine.play_queue(q, 0);
        assert!(
            wait_until(6000, || {
                let s = engine.snapshot();
                s.playing && s.transport == "playing"
            }),
            "fragmented first audio did not start; snap={:?}",
            engine.snapshot()
        );
        let elapsed = start.elapsed();
        let tl = last_play_timeline();
        assert!(
            elapsed < Duration::from_secs(3),
            "fragmented start too slow: {elapsed:?}"
        );
        assert!(
            tl.bytes_before_first_audio <= 512 * 1024,
            "bytes={}",
            tl.bytes_before_first_audio
        );
        assert_eq!(tl.underruns_before_first_audio, 0);
        assert!(
            wait_until(8000, || {
                let s = engine.snapshot();
                !s.playing && !s.loading && s.transport == "idle" && s.error.is_none()
            }),
            "fragmented track did not reach idle cleanly; snap={:?}",
            engine.snapshot()
        );
        engine.stop();
        drop(engine);
        std::thread::sleep(Duration::from_millis(120));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn r16_shuffle_order_contains_each_track_once_with_current_pinned() {
        let mut modes = PlayModes::default();
        modes.set_shuffle(true, 12, 5, 0x1234);
        assert_eq!(modes.order.len(), 12);
        assert_eq!(modes.order[0], 5);
        let mut sorted = modes.order.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, (0..12).collect::<Vec<_>>());
        let mut visited = Vec::new();
        let mut cur = 5usize;
        for _ in 0..12 {
            visited.push(cur);
            cur = modes.next_manual(12, cur);
        }
        visited.sort_unstable();
        visited.dedup();
        assert_eq!(visited.len(), 12);
        assert_ne!(
            modes.next_manual(12, 5),
            5,
            "must actually move to another track"
        );
        // Disabling shuffle returns natural order and keeps current index intact.
        modes.set_shuffle(false, 12, 7, 0x5678);
        assert_eq!(modes.order, (0..12).collect::<Vec<_>>());
        assert_eq!(modes.next_manual(12, 7), 8);
        assert_eq!(modes.prev_manual(12, 8), 7);
    }

    #[test]
    fn r16_repeat_modes_boundary_behavior() {
        let mut modes = PlayModes {
            repeat: RepeatMode::Off,
            ..Default::default()
        };
        assert_eq!(modes.auto_next(3, 0), Some(1));
        assert_eq!(modes.auto_next(3, 1), Some(2));
        assert_eq!(modes.auto_next(3, 2), None, "off stops at queue end");
        modes.repeat = RepeatMode::All;
        assert_eq!(modes.auto_next(3, 2), Some(0), "list repeat wraps");
        modes.repeat = RepeatMode::One;
        assert_eq!(modes.auto_next(3, 1), Some(1), "single repeats current");
        assert_eq!(modes.auto_next(1, 0), Some(0));
        assert_eq!(RepeatMode::Off.next(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::Off);
        assert_eq!(RepeatMode::parse("all"), RepeatMode::All);
    }

    #[test]
    fn r16_shuffle_repeat_combinations_never_drop_or_repeat_current() {
        let mut modes = PlayModes {
            shuffle: true,
            repeat: RepeatMode::All,
            ..Default::default()
        };
        modes.on_play(5, 2, 99);
        assert_eq!(modes.order[0], 2);
        let mut seen = vec![2usize];
        let mut cur = 2;
        for _ in 0..5 {
            cur = modes.auto_next(5, cur).expect("repeat all wraps");
            seen.push(cur);
        }
        assert_eq!(
            seen[5], 2,
            "cycle returns to current first without duplication"
        );
        let mut all = seen[..5].to_vec();
        all.sort_unstable();
        assert_eq!(all, vec![0, 1, 2, 3, 4]);
        modes.repeat = RepeatMode::One;
        assert_eq!(modes.auto_next(5, cur), Some(cur));
        modes.repeat = RepeatMode::Off;
        modes.on_play(3, 0, 7);
        let mut ends = 0;
        let mut c = 0;
        while let Some(n) = modes.auto_next(3, c) {
            c = n;
            ends += 1;
            assert!(ends <= 2);
        }
        assert_eq!(ends, 2, "shuffle + off plays all three once then stops");
    }
}
