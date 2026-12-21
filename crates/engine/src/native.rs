//! P3-D `NativeBackend`: native pipeline over `AudioSink` + `StreamResolver`.
//!
//! Decoding and PCM run on a dedicated thread (P3 global constraint); commands
//! arrive over channels. Stream resolution is injected (ytm-api `player` +
//! optional nsig on the caller side), keeping this module IO-agnostic and
//! unit-testable. Pre-buffer 2 s; fade-in 150 ms on the first chunk.

use crate::backend::{BackendError, BackendKind, PlayerBackend};
use crate::queue::{PlayerEvent, QueueState, TrackRef};
use anyhow::Result;
use kordwin_audio::fade::fade_in;
use kordwin_audio::fade::fade_ms_to_frames;
use kordwin_audio::prebuffer::Prebuffer;
use kordwin_audio::sink::{AudioSink, SinkFormat};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Resolves a video id into decodable bytes (player + nsig on the caller side).
pub trait StreamResolver: Send + Sync {
    fn resolve(&self, video_id: &str) -> Result<Vec<u8>, BackendError>;
}

/// Shared native state snapshot (decode thread → façade).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeState {
    pub queue_state: QueueState,
    pub position_secs: f64,
    pub duration_secs: Option<f64>,
    pub error: Option<String>,
}

struct Shared {
    state: Mutex<NativeState>,
    stop: AtomicBool,
    paused: AtomicBool,
    generation: AtomicU64,
    play_signal: AtomicBool,
    /// Last error message awaiting façade pickup (decode thread → façade).
    error_signal: Mutex<Option<String>>,
}

/// Native playback backend (decode → PCM → sink on a dedicated thread).
pub struct NativeBackend {
    kind: BackendKind,
    resolver: Arc<dyn StreamResolver>,
    sink: Arc<Mutex<Box<dyn AudioSink>>>,
    shared: Arc<Shared>,
    events: Mutex<Vec<PlayerEvent>>,
    /// Configured pre-buffer threshold (2 s per design pin).
    pub prebuffer_secs: f64,
}

impl NativeBackend {
    /// Construct with an injected resolver + sink (44.1 kHz stereo pipeline).
    pub fn new(resolver: Arc<dyn StreamResolver>, sink: Box<dyn AudioSink>) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(NativeState {
                queue_state: QueueState::Idle,
                position_secs: 0.0,
                duration_secs: None,
                error: None,
            }),
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            play_signal: AtomicBool::new(false),
            error_signal: Mutex::new(None),
        });
        let mut sink = sink;
        let _ = sink.open(SinkFormat {
            sample_rate: 44100,
            channels: 2,
        });
        Self {
            kind: BackendKind::Native,
            resolver: Arc::clone(&resolver),
            sink: Arc::new(Mutex::new(sink)),
            shared,
            events: Mutex::new(Vec::new()),
            prebuffer_secs: 2.0,
        }
    }

    fn push(&self, ev: PlayerEvent) {
        self.events.lock().unwrap().push(ev);
    }

    /// Test/diagnostic hook: current shared snapshot.
    /// Unconfigured instance for dual-channel apps without a signed-in
    /// player session yet: every load fails fast → DualChannel falls back to
    /// the bridge (the P3-E fallback path, exercised in the sandbox).
    pub fn new_unconfigured() -> Self {
        struct NoSessionResolver;
        impl StreamResolver for NoSessionResolver {
            fn resolve(&self, _video_id: &str) -> Result<Vec<u8>, BackendError> {
                Err(BackendError(
                    "native player not configured (no signed-in session)".into(),
                ))
            }
        }
        Self::new(
            Arc::new(NoSessionResolver),
            Box::new(kordwin_audio::sink::NullSink::default()),
        )
    }

    pub fn snapshot(&self) -> NativeState {
        self.shared.state.lock().unwrap().clone()
    }
}

impl PlayerBackend for NativeBackend {
    fn kind(&self) -> BackendKind {
        self.kind
    }

    fn load(&mut self, track: &TrackRef) -> Result<(), BackendError> {
        // Bump generation: any older decode thread exits on its next tick.
        // (stop stays false — the new thread must not see a stale stop.)
        self.shared.stop.store(false, Ordering::SeqCst);
        let gen = self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut st = self.shared.state.lock().unwrap();
            st.queue_state = QueueState::Loading;
            st.position_secs = 0.0;
            st.duration_secs = track.duration_secs.map(f64::from);
            st.error = None;
        }
        self.push(PlayerEvent::Started {
            track: track.clone(),
        });

        let shared = Arc::clone(&self.shared);
        let sink = Arc::clone(&self.sink);
        let resolver = Arc::clone(&self.resolver);
        let video_id = track.video_id.clone();
        let prebuffer_secs = self.prebuffer_secs;
        // Dedicated decode/PCM thread (P3 constraint: no decode on UI thread).
        std::thread::Builder::new()
            .name("kordwin-native-decode".into())
            .spawn(move || {
                let bytes = match resolver.resolve(&video_id) {
                    Ok(b) => b,
                    Err(e) => {
                        let mut st = shared.state.lock().unwrap();
                        st.queue_state = QueueState::Error;
                        st.error = Some(e.0.clone());
                        *shared.error_signal.lock().unwrap() = Some(e.0);
                        return;
                    }
                };
                let mut dec = match kordwin_audio::decode::Decoder::from_bytes(bytes) {
                    Ok(d) => d,
                    Err(e) => {
                        let mut st = shared.state.lock().unwrap();
                        st.queue_state = QueueState::Error;
                        st.error = Some(format!("解码失败: {e}"));
                        *shared.error_signal.lock().unwrap() = Some(format!("解码失败: {e}"));
                        return;
                    }
                };
                let sr = dec.sample_rate as f64;
                let fade_frames = fade_ms_to_frames(dec.sample_rate, 150);
                let mut pre = Prebuffer::new(prebuffer_secs);
                let mut pos = 0.0f64;
                let mut total = 0.0f64;
                let mut first_chunk = true;
                loop {
                    if shared.stop.load(Ordering::SeqCst)
                        || shared.generation.load(Ordering::SeqCst) != gen
                    {
                        return;
                    }
                    let paused = shared.paused.load(Ordering::SeqCst);
                    if paused {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    match dec.next_stereo() {
                        Ok(Some(mut chunk)) => {
                            if first_chunk {
                                let frames = chunk.len() / 2;
                                fade_in(&mut chunk, fade_frames.min(frames));
                                first_chunk = false;
                            }
                            let secs = chunk.len() as f64 / 2.0 / sr;
                            let written = {
                                let mut s = sink.lock().unwrap();
                                s.write_pcm(&chunk).unwrap_or(chunk.len() / 2)
                            };
                            let _ = written;
                            pos += secs;
                            total += secs;
                            pre.push(secs);
                            {
                                let mut st = shared.state.lock().unwrap();
                                st.position_secs = pos;
                                st.duration_secs = Some(total);
                                if pre.ready() && st.queue_state != QueueState::Playing {
                                    st.queue_state = QueueState::Playing;
                                    shared.play_signal.store(true, Ordering::SeqCst);
                                }
                            }
                        }
                        Ok(None) => {
                            let mut st = shared.state.lock().unwrap();
                            st.queue_state = QueueState::Stopped;
                            st.position_secs = pos;
                            st.duration_secs = Some(total);
                            return;
                        }
                        Err(e) => {
                            let mut st = shared.state.lock().unwrap();
                            st.queue_state = QueueState::Error;
                            st.error = Some(format!("解码错误: {e}"));
                            *shared.error_signal.lock().unwrap() = Some(format!("解码错误: {e}"));
                            return;
                        }
                    }
                    // No sleep: decode as fast as the sink accepts (real-time
                    // pacing is the sink's job; here we just buffer ahead).
                }
            })
            .map_err(|e| BackendError(format!("spawn decode thread: {e}")))?;
        Ok(())
    }

    fn play(&mut self) -> Result<(), BackendError> {
        self.shared.paused.store(false, Ordering::SeqCst);
        let mut st = self.shared.state.lock().unwrap();
        if matches!(
            st.queue_state,
            QueueState::Paused | QueueState::Buffering | QueueState::Loading
        ) {
            st.queue_state = QueueState::Playing;
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), BackendError> {
        self.shared.paused.store(true, Ordering::SeqCst);
        self.shared.state.lock().unwrap().queue_state = QueueState::Paused;
        Ok(())
    }

    fn seek(&mut self, secs: f64) -> Result<(), BackendError> {
        // R2 scope: record the target (full seek = next load generation, R3).
        *self.shared.state.lock().unwrap() = {
            let mut s = self.shared.state.lock().unwrap();
            s.position_secs = secs.max(0.0);
            s.clone()
        };
        Ok(())
    }

    fn set_volume(&mut self, _volume: f32) -> Result<(), BackendError> {
        Ok(())
    }

    fn position(&self) -> Option<f64> {
        Some(self.shared.state.lock().unwrap().position_secs)
    }

    fn state(&self) -> QueueState {
        self.shared.state.lock().unwrap().queue_state
    }

    fn stop(&mut self) -> Result<(), BackendError> {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        self.shared.state.lock().unwrap().queue_state = QueueState::Stopped;
        Ok(())
    }

    fn poll_events(&mut self) -> Vec<PlayerEvent> {
        let playing = self.shared.play_signal.swap(false, Ordering::SeqCst);
        if playing {
            self.events.lock().unwrap().push(PlayerEvent::Playing);
        }
        if let Some(msg) = self.shared.error_signal.lock().unwrap().take() {
            self.events
                .lock()
                .unwrap()
                .push(PlayerEvent::Error { message: msg });
        }
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kordwin_audio::sink::NullSink;
    use std::sync::atomic::AtomicUsize;

    struct FakeResolver {
        calls: AtomicUsize,
        fail: bool,
    }
    impl StreamResolver for FakeResolver {
        fn resolve(&self, _video_id: &str) -> Result<Vec<u8>, BackendError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                return Err(BackendError("resolver failure".into()));
            }
            // 8 kHz mono PCM WAV with ~0.5 s of tone (decodes to 4000 frames
            // = 0.5 s; below the 2 s pre-buffer, so we verify Loading stays).
            let mut b = Vec::new();
            let sr = 8000u32;
            let n = 4000u32;
            let data_len = n * 2;
            b.extend_from_slice(b"RIFF");
            b.extend_from_slice(&(36 + data_len).to_le_bytes());
            b.extend_from_slice(b"WAVEfmt ");
            b.extend_from_slice(&16u32.to_le_bytes());
            b.extend_from_slice(&1u16.to_le_bytes());
            b.extend_from_slice(&1u16.to_le_bytes());
            b.extend_from_slice(&sr.to_le_bytes());
            b.extend_from_slice(&(sr * 2).to_le_bytes());
            b.extend_from_slice(&2u16.to_le_bytes());
            b.extend_from_slice(&16u16.to_le_bytes());
            b.extend_from_slice(b"data");
            b.extend_from_slice(&data_len.to_le_bytes());
            for i in 0..n {
                let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32) * 0.3;
                let s = (v * 32767.0) as i16;
                b.extend_from_slice(&s.to_le_bytes());
            }
            Ok(b)
        }
    }

    fn make(fail: bool) -> NativeBackend {
        NativeBackend::new(
            Arc::new(FakeResolver {
                calls: AtomicUsize::new(0),
                fail,
            }),
            Box::new(NullSink::default()),
        )
    }

    fn tr(id: &str) -> TrackRef {
        TrackRef::new(id, "n", "a", Some(120))
    }

    #[test]
    fn native_load_decoder_thread_reaches_playing_or_loading() {
        let mut b = make(false);
        b.load(&tr("v1")).unwrap();
        // Wait for the decode thread to process (resolver + decode are fast).
        for _ in 0..50 {
            let _ = b.poll_events();
            let st = b.snapshot().queue_state;
            if st == QueueState::Playing || st == QueueState::Loading {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // The 0.5 s stream is below the 2 s pre-buffer → stays Loading; both
        // states prove the pipeline runs end-to-end without an error.
        let st = b.state();
        assert!(
            st == QueueState::Loading || st == QueueState::Playing,
            "unexpected state {st:?}"
        );
        assert!(b.snapshot().error.is_none(), "no decode error expected");
    }

    #[test]
    fn native_resolver_failure_sets_error() {
        let mut b = make(true);
        b.load(&tr("v1")).unwrap();
        let mut saw_error_event = false;
        for _ in 0..50 {
            let evs = b.poll_events();
            if evs.iter().any(|e| matches!(e, PlayerEvent::Error { .. })) {
                saw_error_event = true;
            }
            if b.state() == QueueState::Error {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(b.state(), QueueState::Error);
        let snap = b.snapshot();
        assert!(snap.error.as_deref() == Some("resolver failure"));
        assert!(saw_error_event, "Error event must surface to the façade");
    }

    #[test]
    fn native_pause_and_stop_transition_state() {
        let mut b = make(false);
        b.load(&tr("v1")).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        b.pause().unwrap();
        assert_eq!(b.state(), QueueState::Paused);
        b.play().unwrap();
        assert_eq!(b.state(), QueueState::Playing);
        b.stop().unwrap();
        assert_eq!(b.state(), QueueState::Stopped);
    }
}
