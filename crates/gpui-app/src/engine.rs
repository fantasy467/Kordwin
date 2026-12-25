//! Native audio playback service for Kordwin (P9-R1): stream resolve (n/sig solver)
//! -> loopback relay download -> Symphonia AAC decode -> cpal output, driven by a
//! background worker with queue/prev/next/pause/seek/volume. No WebView2.

use crate::{audio::PlaybackCtl, audio_config, player::StreamResolver, relay};
use anyhow::Result;
use kordwin_proxy::config::{ProxyConfig, ProxyMode};
use kordwin_proxy::system_proxy::SystemProxySnapshot;
use kordwin_proxy::Egress;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

#[derive(Clone, Debug, Default)]
pub struct QueueItem {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<u32>,
    pub thumbnail_url: Option<String>,
}

#[derive(Clone, Debug, Default)]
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
    // Only server-validated sessions are pushed in via Cmd::ReloadSession.
    let mut session = audio_config::SessionInfo::default();
    let po_token = audio_config::load_po_token(data_dir);
    let mut gen: u64 = 0;
    let mut last_manual_retry: Option<Instant> = None;
    let mut queue: Vec<QueueItem> = Vec::new();
    let mut index: usize = 0;
    let mut active_generation: u64 = 0;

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
                if let Ok(mut s) = snap.lock() {
                    s.playing = false;
                    s.loading = false;
                    s.paused = false;
                    s.current = None;
                    s.queue.clear();
                    s.index = 0;
                    s.position_secs = 0.0;
                    s.error = None;
                }
            }
            Cmd::ReloadProxy => {
                if let Err(e) = reload_proxy_now(data_dir, &mut egress, &mut relays).await {
                    log::warn!("audio proxy reload failed: {e}");
                }
            }
            Cmd::ReloadSession(new_session) => {
                let usable = new_session.is_usable();
                session = new_session;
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
                    let next = if index + 1 >= queue.len() {
                        0
                    } else {
                        index + 1
                    };
                    start_play = Some((queue.clone(), next));
                }
            }
            Cmd::Prev => {
                if !queue.is_empty() {
                    let prev = if index == 0 {
                        queue.len() - 1
                    } else {
                        index - 1
                    };
                    start_play = Some((queue.clone(), prev));
                }
            }
            Cmd::PlayQueue(items, start) => {
                if !items.is_empty() {
                    start_play = Some((items, start));
                }
            }
        }
        if let Some((mut items, mut start)) = start_play {
            loop {
                queue = items;
                index = start.min(queue.len().saturating_sub(1));
                gen += 1;
                active_generation = gen;
                match play_from_index(
                    data_dir,
                    &mut egress,
                    &mut session,
                    &po_token,
                    &mut relays,
                    rx,
                    &snap,
                    &queue,
                    &mut index,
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

#[allow(clippy::too_many_arguments)]
async fn play_from_index(
    data_dir: &Path,
    egress: &mut Arc<Egress>,
    session: &mut audio_config::SessionInfo,
    po_token: &Option<String>,
    relays: &mut Vec<relay::LocalRelay>,
    rx: &mut mpsc::UnboundedReceiver<Cmd>,
    snap: &Arc<Mutex<PlaybackSnapshot>>,
    queue: &[QueueItem],
    index: &mut usize,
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
                }
            }
            return None;
        }
        let item = queue[*index].clone();
        if item.video_id.trim().is_empty() {
            *index += 1;
            continue;
        }
        if let Ok(mut s) = snap.lock() {
            s.current = Some(item.clone());
            s.queue = queue.to_vec();
            s.index = *index;
            s.playing = true;
            s.paused = false;
            s.loading = true;
            s.position_secs = 0.0;
            s.duration_secs = item.duration_secs.unwrap_or(0) as f64;
            s.error = None;
        }
        let attempt = 0u32;
        let skip_track = false;
        // Keep JS runtime + EJS cache scoped to resolution and drop before playback.
        let stream = {
            let mut resolver = StreamResolver::new(
                egress.clone(),
                session.clone(),
                po_token.clone(),
                "auto",
                data_dir.join("audio-cache"),
            );
            match resolver.resolve(&item.video_id, 0).await {
                Ok(s) => s,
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
                        s.position_secs = 0.0;
                    }
                    return None;
                }
            }
        };
        let _ = attempt;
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
        let dl_task = tokio::spawn(async move {
            let _ = crate::buffer::download_stream(
                client, dl_url, dl_host, cl, cap, dl_ua, shared2, stop2,
            )
            .await;
        });
        // Pre-buffer: wait until 3s equivalent or 64KB (or full/error/timeout).
        let target = 64 * 1024u64;
        let wait_start = Instant::now();
        while shared.downloaded() < target
            && !shared.is_done()
            && shared.error().is_none()
            && wait_start.elapsed() < Duration::from_secs(20)
        {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        if shared.error().is_some() || shared.downloaded() == 0 && shared.is_done() {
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
                s.position_secs = 0.0;
            }
            stop_dl.store(true, Ordering::Relaxed);
            shared.cancel();
            let _ = dl_task.await;
            return None;
        }
        let ctl = Arc::new(PlaybackCtl::default());
        let vol = snap.lock().map(|s| s.volume).unwrap_or(0.8);
        ctl.set_volume(if muted { 0.0 } else { vol });
        let reader = crate::buffer::StreamReader::new(shared.clone(), bps);
        let decode_handle = crate::audio::spawn_decoder(
            reader,
            44100,
            2,
            std::env::args().any(|a| a == "--decode-only"),
            ctl.clone(),
            bps,
        );
        if let Ok(mut s) = snap.lock() {
            s.loading = false;
        }
        let volume = vol;
        let mut next_track = false;
        let mut stop_all = false;
        let mut clear_queue = false;
        let mut pending_queue: Option<(Vec<QueueItem>, usize)> = None;
        let mut play_failed = false;
        loop {
            if ctl.finished.load(Ordering::SeqCst) {
                break;
            }
            if let Some(err) = ctl.error() {
                if let Ok(mut s) = snap.lock() {
                    s.error = Some(format!("播放中断：{err}，请点击播放键重试"));
                    s.playing = false;
                    s.loading = false;
                }
                play_failed = true;
                break;
            }
            if let Ok(mut s) = snap.lock() {
                s.position_secs = ctl.position_secs();
                s.paused = ctl.paused.load(Ordering::SeqCst);
                s.playing = true;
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
                            *index = ix;
                            next_track = true;
                        }
                        break;
                    }
                    Some(Cmd::ClearQueue) => { stop_all = true; clear_queue = true; break; }
                    Some(Cmd::ReloadProxy) => {
                        if let Err(e) = reload_proxy_now(data_dir, egress, relays).await {
                            log::warn!("audio proxy reload failed: {e}");
                        }
                    }
                    Some(Cmd::ReloadSession(new_session)) => {
                        let usable = new_session.is_usable();
                        *session = new_session;
                        if let Ok(mut s) = snap.lock() {
                            s.session_ready = usable;
                        }
                        log::info!(
                            "audio session hot-switched usable={} cookies={} engine_updated=true",
                            usable,
                            session.cookie_count
                        );
                    }
                    Some(Cmd::Next) => {
                        *index = if *index + 1 >= queue.len() { 0 } else { *index + 1 };
                        next_track = true;
                        break;
                    }
                    Some(Cmd::Prev) => {
                        *index = if *index == 0 { queue.len().saturating_sub(1) } else { *index - 1 };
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
                }
                play_failed = true;
                break;
            }
        }
        stop_dl.store(true, Ordering::Relaxed);
        shared.cancel();
        ctl.stop.store(true, Ordering::SeqCst);
        let _ = decode_handle.join();
        let _ = dl_task.await;
        if let Some((items, start)) = pending_queue {
            return Some((items, start));
        }
        if play_failed {
            if let Ok(mut s) = snap.lock() {
                s.playing = false;
                s.loading = false;
                s.paused = false;
            }
            return None;
        }
        if stop_all {
            *gen += 1;
            if let Ok(mut s) = snap.lock() {
                s.playing = false;
                s.loading = false;
                s.paused = false;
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
        // Track ended: advance.
        *index += 1;
        if *index >= queue.len() {
            if let Ok(mut s) = snap.lock() {
                s.playing = false;
                s.paused = false;
                s.loading = false;
                s.position_secs = 0.0;
            }
            return None;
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
                thumbnail_url: None,
            },
            QueueItem {
                video_id: "mocknext".into(),
                title: "Second".into(),
                artist: String::new(),
                duration_secs: Some(3),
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
}
