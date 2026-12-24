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
    let session = audio_config::load_session(data_dir);
    let po_token = audio_config::load_po_token(data_dir);
    let mut gen: u64 = 0;
    let mut queue: Vec<QueueItem> = Vec::new();
    let mut index: usize = 0;
    let mut active_generation: u64 = 0;

    loop {
        // Wait for a command while idle.
        let cmd = match rx.recv().await {
            Some(c) => c,
            None => break,
        };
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
                }
            }
            Cmd::ReloadProxy => {
                if let Err(e) = reload_proxy_now(data_dir, &mut egress, &mut relays).await {
                    log::warn!("audio proxy reload failed: {e}");
                }
            }
            Cmd::TogglePause | Cmd::Jump(_) => {}
            Cmd::Next | Cmd::Prev | Cmd::Seek(_) => {}
            Cmd::PlayQueue(mut items, mut start) => {
                if items.is_empty() {
                    continue;
                }
                loop {
                    queue = items;
                    index = start.min(queue.len().saturating_sub(1));
                    gen += 1;
                    active_generation = gen;
                    match play_from_index(
                        data_dir,
                        &mut egress,
                        &session,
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
    }
    Ok(())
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

#[allow(clippy::too_many_arguments)]
async fn play_from_index(
    data_dir: &Path,
    egress: &mut Arc<Egress>,
    session: &audio_config::SessionInfo,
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
                    log::warn!("audio resolve failed video={} error={}", item.video_id, e);
                    if let Ok(mut s) = snap.lock() {
                        s.error = Some("暂时无法播放这首歌，请稍后重试".into());
                        s.playing = false;
                        s.loading = false;
                    }
                    *index += 1;
                    continue;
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
            if let Ok(mut s) = snap.lock() {
                s.error = Some("音频加载失败，请稍后重试".into());
                s.playing = false;
                s.loading = false;
            }
            stop_dl.store(true, Ordering::Relaxed);
            shared.cancel();
            let _ = dl_task.await;
            *index += 1;
            continue;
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
        loop {
            if ctl.finished.load(Ordering::SeqCst) {
                break;
            }
            if let Some(err) = ctl.error() {
                if let Ok(mut s) = snap.lock() {
                    s.error = Some(format!("播放中断：{}", err));
                }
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
                    Some(Cmd::Stop) | Some(Cmd::Quit) => { stop_all = true; break; }
                    Some(Cmd::PlayQueue(items, start)) => {
                        pending_queue = Some((items, start));
                        break;
                    }
                    None => { stop_all = true; break; }
                }
            }
            if shared.error().is_some() {
                if let Ok(mut s) = snap.lock() {
                    s.error = Some("网络连接中断，已停止播放".into());
                }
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
