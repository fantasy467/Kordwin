//! Pre-buffer state machine + shared streaming byte buffer + Range downloader.
use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const HIGH_WATER_SECS: f64 = 3.0;
pub const LOW_WATER_SECS: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferPhase {
    Buffering,
    Ready,
    Playing,
    Underrun,
}

#[derive(Clone, Debug)]
pub struct BufferState {
    pub high_secs: f64,
    pub low_secs: f64,
    pub buffered_secs: f64,
    pub peak_secs: f64,
    pub phase: BufferPhase,
    pub underruns: u64,
}

impl BufferState {
    pub fn new(high_secs: f64, low_secs: f64) -> Self {
        Self {
            high_secs,
            low_secs,
            buffered_secs: 0.0,
            peak_secs: 0.0,
            phase: BufferPhase::Buffering,
            underruns: 0,
        }
    }
    pub fn push(&mut self, secs: f64) {
        self.buffered_secs += secs.max(0.0);
        self.peak_secs = self.peak_secs.max(self.buffered_secs);
        match self.phase {
            BufferPhase::Buffering if self.buffered_secs >= self.high_secs => {
                self.phase = BufferPhase::Ready;
            }
            BufferPhase::Underrun if self.buffered_secs >= self.low_secs => {
                self.phase = BufferPhase::Ready;
            }
            _ => {}
        }
    }
    /// Consume decoded audio; returns true when an underrun transition just happened.
    pub fn consume(&mut self, secs: f64) -> bool {
        let secs = secs.max(0.0);
        if self.phase == BufferPhase::Ready && secs > 0.0 {
            self.phase = BufferPhase::Playing;
        }
        if self.buffered_secs >= secs {
            self.buffered_secs -= secs;
            false
        } else {
            self.buffered_secs = 0.0;
            let fresh = self.phase != BufferPhase::Underrun;
            if fresh {
                self.underruns += 1;
            }
            self.phase = BufferPhase::Underrun;
            fresh
        }
    }
    pub fn mark_ready_if_done(&mut self) {
        if self.phase == BufferPhase::Buffering {
            self.phase = BufferPhase::Ready;
        }
    }
}

/// Pure byte estimate for a seek target (used by buffer tests / coarse seeks).
pub fn seek_target_bytes(
    target_secs: f64,
    duration_secs: Option<f64>,
    content_length: Option<u64>,
    bitrate_bps: u64,
) -> u64 {
    if let (Some(dur), Some(len)) = (duration_secs, content_length) {
        if dur > 0.0 {
            let ratio = (target_secs.max(0.0) / dur).clamp(0.0, 1.0);
            return ((len as f64) * ratio) as u64;
        }
    }
    let bps = (bitrate_bps as f64 / 8.0).max(1.0);
    (bps * target_secs.max(0.0)) as u64
}

#[derive(Default)]
pub struct StreamStats {
    pub bytes_downloaded: AtomicU64,
    pub chunks: AtomicU64,
    pub requests: AtomicU64,
    pub underruns: AtomicU64,
    pub peak_buffer_bytes: AtomicU64,
    pub http_403: AtomicU64,
    pub seek_waits: AtomicU64,
}

struct Inner {
    data: Vec<u8>,
    done: bool,
    error: Option<String>,
    cap_bytes: u64,
    content_length: Option<u64>,
    cancelled: bool,
}

pub struct SharedStream {
    inner: Mutex<Inner>,
    cv: Condvar,
    pub stats: StreamStats,
}

impl SharedStream {
    pub fn new(cap_bytes: u64, content_length: Option<u64>) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                data: Vec::new(),
                done: false,
                error: None,
                cap_bytes,
                content_length,
                cancelled: false,
            }),
            cv: Condvar::new(),
            stats: StreamStats::default(),
        })
    }
    pub fn append(&self, bytes: &[u8]) {
        let mut g = self.inner.lock().unwrap();
        let remaining = g.cap_bytes.saturating_sub(g.data.len() as u64) as usize;
        let take = remaining.min(bytes.len());
        if take > 0 {
            g.data.extend_from_slice(&bytes[..take]);
            let len = g.data.len() as u64;
            self.stats.bytes_downloaded.store(len, Ordering::Relaxed);
            self.stats
                .peak_buffer_bytes
                .fetch_max(len, Ordering::Relaxed);
        }
        if bytes.len() > take || g.data.len() as u64 >= g.cap_bytes {
            g.done = true;
        }
        self.stats.chunks.fetch_add(1, Ordering::Relaxed);
        self.cv.notify_all();
    }
    pub fn finish_ok(&self) {
        let mut g = self.inner.lock().unwrap();
        g.done = true;
        self.cv.notify_all();
    }
    pub fn fail(&self, msg: impl Into<String>) {
        let mut g = self.inner.lock().unwrap();
        g.error = Some(msg.into());
        g.done = true;
        self.cv.notify_all();
    }
    pub fn cancel(&self) {
        let mut g = self.inner.lock().unwrap();
        g.cancelled = true;
        self.cv.notify_all();
    }
    pub fn downloaded(&self) -> u64 {
        self.stats.bytes_downloaded.load(Ordering::Relaxed)
    }
    pub fn is_done(&self) -> bool {
        self.inner.lock().unwrap().done
    }
    pub fn error(&self) -> Option<String> {
        self.inner.lock().unwrap().error.clone()
    }
    pub fn data_len(&self) -> usize {
        self.inner.lock().unwrap().data.len()
    }
    pub fn wait_for_bytes(&self, bytes: u64, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut g = self.inner.lock().unwrap();
        loop {
            if g.data.len() as u64 >= bytes || g.done || g.cancelled {
                return g.data.len() as u64 >= bytes;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (ng, _) = self.cv.wait_timeout(g, deadline - now).unwrap();
            g = ng;
        }
    }
}

pub struct StreamReader {
    shared: Arc<SharedStream>,
    pos: u64,
    bytes_per_sec: f64,
    low_log_at: Mutex<Option<Instant>>,
}

impl StreamReader {
    pub fn new(shared: Arc<SharedStream>, bytes_per_sec: f64) -> Self {
        Self {
            shared,
            pos: 0,
            bytes_per_sec: bytes_per_sec.max(1.0),
            low_log_at: Mutex::new(None),
        }
    }
    pub fn position(&self) -> u64 {
        self.pos
    }
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut waited_underrun = false;
        loop {
            let mut g = self.shared.inner.lock().unwrap();
            let len = g.data.len() as u64;
            if self.pos < len {
                let start = self.pos as usize;
                let n = ((len - self.pos) as usize).min(buf.len());
                buf[..n].copy_from_slice(&g.data[start..start + n]);
                self.pos += n as u64;
                return Ok(n);
            }
            if g.done || g.cancelled {
                return Ok(0);
            }
            if !waited_underrun {
                waited_underrun = true;
                self.shared.stats.underruns.fetch_add(1, Ordering::Relaxed);
                let mut last = self.low_log_at.lock().unwrap();
                if last
                    .map(|t| t.elapsed() >= Duration::from_secs(1))
                    .unwrap_or(true)
                {
                    *last = Some(Instant::now());
                    log::warn!(
                        "buffer underrun decoded_bytes={} buffered_bytes=0 buffered_secs=0.0",
                        self.pos
                    );
                }
            }
            let (ng, _) = self
                .shared
                .cv
                .wait_timeout(g, Duration::from_millis(200))
                .unwrap();
            g = ng;
            if g.cancelled {
                return Ok(0);
            }
            let _ = self.bytes_per_sec;
        }
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let target: u64 = match pos {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(d) => self.pos.saturating_add_signed(d),
            SeekFrom::End(d) => {
                let mut waited = false;
                loop {
                    let g = self.shared.inner.lock().unwrap();
                    if g.done || g.cancelled {
                        break (g.data.len() as i64).saturating_add(d).max(0) as u64;
                    }
                    if let Some(cl) = g.content_length {
                        if g.data.len() as u64 >= cl {
                            break (g.data.len() as i64).saturating_add(d).max(0) as u64;
                        }
                    } else if g.data.len() as u64 >= g.cap_bytes {
                        break (g.data.len() as i64).saturating_add(d).max(0) as u64;
                    }
                    if !waited {
                        waited = true;
                        self.shared.stats.seek_waits.fetch_add(1, Ordering::Relaxed);
                        log::info!("seek buffering target=end (waiting for stream tail)");
                    }
                    let (ng, _) = self
                        .shared
                        .cv
                        .wait_timeout(g, Duration::from_millis(200))
                        .unwrap();
                    drop(ng);
                }
            }
        };
        // Wait until target is downloaded (or stream finished/cancelled).
        let mut logged = false;
        loop {
            let mut g = self.shared.inner.lock().unwrap();
            if g.data.len() as u64 >= target || g.done || g.cancelled {
                self.pos = target.min(g.data.len() as u64);
                return Ok(self.pos);
            }
            if !logged {
                logged = true;
                self.shared.stats.seek_waits.fetch_add(1, Ordering::Relaxed);
                log::info!(
                    "seek buffering target_bytes={} buffered_bytes={} (sequential stream)",
                    target,
                    g.data.len()
                );
            }
            let (ng, _) = self
                .shared
                .cv
                .wait_timeout(g, Duration::from_millis(200))
                .unwrap();
            g = ng;
        }
    }
}

impl symphonia::core::io::MediaSource for StreamReader {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        let g = self.shared.inner.lock().unwrap();
        g.content_length.or(Some(g.cap_bytes))
    }
}

#[derive(Debug)]
pub enum DownloadError {
    Forbidden(u16),
    RangeUnsupported(u16),
    Cancelled,
    Http(u16),
    Transport(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadError::Forbidden(s) => write!(f, "stream http {s} (403/410)"),
            DownloadError::RangeUnsupported(s) => write!(f, "range unsupported http {s}"),
            DownloadError::Cancelled => write!(f, "cancelled"),
            DownloadError::Http(s) => write!(f, "http status {s}"),
            DownloadError::Transport(e) => write!(f, "transport error {e}"),
        }
    }
}

/// Sequential Range downloader. The URL is never logged; only host/status/offset.
pub async fn download_stream(
    client: reqwest::Client,
    url: String,
    host: String,
    content_length: Option<u64>,
    cap_bytes: u64,
    user_agent: String,
    shared: Arc<SharedStream>,
    stop: Arc<AtomicBool>,
) -> Result<u64, DownloadError> {
    let total = content_length
        .map(|l| l.min(cap_bytes))
        .unwrap_or(cap_bytes);
    let mut offset = 0u64;
    const CHUNK: u64 = 64 * 1024;
    while offset < total {
        if stop.load(Ordering::Relaxed) {
            shared.finish_ok();
            return Err(DownloadError::Cancelled);
        }
        let end = (offset + CHUNK - 1).min(total - 1);
        shared.stats.requests.fetch_add(1, Ordering::Relaxed);
        let resp = match client
            .get(&url)
            .header("Range", format!("bytes={offset}-{end}"))
            .header("User-Agent", &user_agent)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                // reqwest error strings may contain URL; redact by only using status/kind.
                let kind = if e.is_timeout() {
                    "timeout"
                } else if e.is_connect() {
                    "connect"
                } else {
                    "request"
                };
                let msg = format!("transport {kind}");
                shared.fail(msg.clone());
                return Err(DownloadError::Transport(msg));
            }
        };
        let status = resp.status().as_u16();
        if status == 403 || status == 410 {
            shared.stats.http_403.fetch_add(1, Ordering::Relaxed);
            shared.fail("forbidden");
            let body = resp.text().await.unwrap_or_default();
            let hint: String = body
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(120)
                .collect();
            log::warn!(
                "stream http status host={host} offset={offset} status={status} body_bytes={} body_hint={:?}",
                body.len(),
                hint
            );
            return Err(DownloadError::Forbidden(status));
        }
        if status == 416 {
            shared.finish_ok();
            return Ok(offset);
        }
        if status == 200 && offset > 0 {
            shared.fail("range_unsupported");
            return Err(DownloadError::RangeUnsupported(status));
        }
        if status != 206 && status != 200 {
            shared.fail(format!("http_{status}"));
            log::warn!("stream http status host={host} offset={offset} status={status}");
            return Err(DownloadError::Http(status));
        }
        let bytes = match resp.bytes().await {
            Ok(b) => {
                if offset == 0 && !b.is_empty() {
                    let head: String = b.iter().take(12).map(|x| format!("{x:02x}")).collect();
                    log::info!("stream first_chunk bytes={} head_hex={head}", b.len());
                }
                b
            }
            Err(_) => {
                let msg = "body_read_failed".to_string();
                shared.fail(msg.clone());
                return Err(DownloadError::Transport(msg));
            }
        };
        if bytes.is_empty() {
            break;
        }
        log::debug!(
            "stream chunk host={host} offset={offset} status={status} bytes={}",
            bytes.len()
        );
        shared.append(&bytes);
        offset += bytes.len() as u64;
    }
    shared.finish_ok();
    Ok(offset)
}

/// Thin wrapper used only to keep VecDeque import meaningful for future jitter buffer tests.
#[allow(dead_code)]
pub fn _ring_len(q: &VecDeque<f32>) -> usize {
    q.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_state_machine_high_low_and_underrun_once() {
        let mut b = BufferState::new(3.0, 0.5);
        assert_eq!(b.phase, BufferPhase::Buffering);
        b.push(1.0);
        assert_eq!(b.phase, BufferPhase::Buffering);
        b.push(2.0);
        assert_eq!(b.phase, BufferPhase::Ready);
        assert_eq!(b.peak_secs, 3.0);
        assert!(!b.consume(1.0));
        assert_eq!(b.phase, BufferPhase::Playing);
        assert_eq!(b.buffered_secs, 2.0);
        // consume past buffered => underrun transition counted once
        assert!(b.consume(5.0));
        assert_eq!(b.phase, BufferPhase::Underrun);
        assert_eq!(b.underruns, 1);
        assert_eq!(b.buffered_secs, 0.0);
        assert!(!b.consume(1.0)); // still underrun, not double counted
        assert_eq!(b.underruns, 1);
        b.push(0.2);
        assert_eq!(b.phase, BufferPhase::Underrun);
        b.push(0.4);
        assert_eq!(b.phase, BufferPhase::Ready); // >= low water
        b.mark_ready_if_done();
    }

    #[test]
    fn seek_byte_estimate_uses_duration_ratio_or_bitrate() {
        let by_ratio = seek_target_bytes(60.0, Some(240.0), Some(4_000_000), 130_000);
        assert_eq!(by_ratio, 1_000_000);
        let clamped = seek_target_bytes(999.0, Some(240.0), Some(4_000_000), 130_000);
        assert_eq!(clamped, 4_000_000);
        let by_bitrate = seek_target_bytes(10.0, None, None, 128_000);
        assert_eq!(by_bitrate, 160_000);
        assert_eq!(seek_target_bytes(0.0, None, None, 128_000), 0);
    }

    #[test]
    fn shared_stream_reader_blocks_until_data_and_tracks_peak() {
        let shared = SharedStream::new(1024, Some(20));
        let mut r = StreamReader::new(shared.clone(), 10.0);
        let writer = {
            let s = shared.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(30));
                s.append(&[1u8; 10]);
                s.append(&[2u8; 10]);
                s.finish_ok();
            })
        };
        let mut buf = [0u8; 20];
        r.read_exact(&mut buf).unwrap();
        assert_eq!(&buf[..10], &[1u8; 10]);
        assert_eq!(&buf[10..], &[2u8; 10]);
        writer.join().unwrap();
        assert_eq!(shared.downloaded(), 20);
        assert_eq!(shared.stats.peak_buffer_bytes.load(Ordering::Relaxed), 20);
        assert_eq!(shared.stats.underruns.load(Ordering::Relaxed), 1);
        let mut eof = [0u8; 1];
        assert_eq!(r.read(&mut eof).unwrap(), 0);
    }
}
