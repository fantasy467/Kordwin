//! cpal output (Windows WASAPI / Linux ALSA) with decode-only fallback, and the
//! symphonia AAC/MP4 decode worker (decode → stereo f32 PCM → output).

use crate::buffer::{BufferState, StreamReader};
use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub trait AudioOut {
    fn kind(&self) -> &'static str;
    fn write(&mut self, samples: &[f32]) -> Result<()>;
    fn finish(&mut self);
}

struct CpalOut {
    _stream: cpal::Stream,
    queue: Arc<Mutex<VecDeque<f32>>>,
    channels: usize,
    sample_rate: u32,
    max_queue: usize,
}

impl AudioOut for CpalOut {
    fn kind(&self) -> &'static str {
        "cpal"
    }
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        // Keep ≤ ~200ms queued so decoder follows playback and pause/seek react quickly.
        loop {
            let len = self.queue.lock().unwrap_or_else(|e| e.into_inner()).len();
            if len <= self.max_queue {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.extend(samples.iter().copied());
        let _ = (self.channels, self.sample_rate);
        Ok(())
    }
    fn finish(&mut self) {
        // Stop feeding first; WASAPI callbacks only touch the queue with poison-safe locks.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = self._stream.pause();
        }));
    }
}

pub struct NullOut {
    sample_rate: u32,
    channels: usize,
    pub written_frames: u64,
}

impl AudioOut for NullOut {
    fn kind(&self) -> &'static str {
        "null_decode_only"
    }
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        let frames = samples.len() / self.channels.max(1);
        if frames > 0 {
            let secs = frames as f64 / self.sample_rate as f64;
            std::thread::sleep(Duration::from_secs_f64(secs));
        }
        self.written_frames += frames as u64;
        Ok(())
    }
    fn finish(&mut self) {}
}

pub fn open_output(
    sample_rate: u32,
    channels: u16,
    decode_only: bool,
) -> (Box<dyn AudioOut>, String) {
    if decode_only {
        return (
            Box::new(NullOut {
                sample_rate,
                channels: channels.max(1) as usize,
                written_frames: 0,
            }),
            "null_decode_only requested".into(),
        );
    }
    match try_cpal(sample_rate, channels) {
        Ok(out) => (out, "cpal ready".into()),
        Err(e) => {
            log::warn!("audio device unavailable ({e}); falling back to decode-only pacing");
            (
                Box::new(NullOut {
                    sample_rate,
                    channels: channels.max(1) as usize,
                    written_frames: 0,
                }),
                format!("fallback: {e}"),
            )
        }
    }
}

fn try_cpal(sample_rate: u32, channels: u16) -> Result<Box<dyn AudioOut>> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| anyhow!("no default output device"))?;
    let cfg = cpal::StreamConfig {
        channels,
        sample_rate,
        buffer_size: cpal::BufferSize::Default,
    };
    let queue: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let q_cb = queue.clone();
    let ch = channels as usize;
    let stream = device
        .build_output_stream::<f32, _, _>(
            cfg,
            move |data: &mut [f32], _| {
                let mut q = q_cb.lock().unwrap_or_else(|e| e.into_inner());
                for s in data.iter_mut() {
                    *s = q.pop_front().unwrap_or(0.0);
                }
                // If callback wants more frames than we have, silence fills the tail.
                let _ = ch;
            },
            |e| log::warn!("cpal stream error: {e}"),
            None,
        )
        .context("build f32 output stream")?;
    stream.play().context("play cpal stream")?;
    Ok(Box::new(CpalOut {
        _stream: stream,
        queue,
        channels: channels as usize,
        sample_rate,
        max_queue: (sample_rate as usize * channels as usize / 5).max(512),
    }))
}

pub struct PlaybackCtl {
    pub paused: AtomicBool,
    pub stop: AtomicBool,
    pub next: AtomicBool,
    volume_bits: AtomicU32,
    seek: Mutex<Option<f64>>,
    pub seeks: AtomicU64,
    pub seek_errors: AtomicU64,
    pub decoded_frames: AtomicU64,
    pub position_ms: AtomicU64,
    pub finished: AtomicBool,
    pub first_decode_frame: AtomicBool,
    pub first_audio_out: AtomicBool,
    pub error: Mutex<Option<String>>,
    pub started: Mutex<Option<Instant>>,
}

impl Default for PlaybackCtl {
    fn default() -> Self {
        Self {
            paused: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            next: AtomicBool::new(false),
            volume_bits: AtomicU32::new(0.8f32.to_bits()),
            seek: Mutex::new(None),
            seeks: AtomicU64::new(0),
            seek_errors: AtomicU64::new(0),
            decoded_frames: AtomicU64::new(0),
            position_ms: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            first_decode_frame: AtomicBool::new(false),
            first_audio_out: AtomicBool::new(false),
            error: Mutex::new(None),
            started: Mutex::new(None),
        }
    }
}

impl PlaybackCtl {
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }
    pub fn set_volume(&self, v: f32) {
        self.volume_bits
            .store(v.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }
    pub fn request_seek(&self, secs: f64) {
        *self.seek.lock().unwrap() = Some(secs.max(0.0));
    }
    pub fn take_seek(&self) -> Option<f64> {
        self.seek.lock().unwrap().take()
    }
    pub fn position_secs(&self) -> f64 {
        self.position_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }
    pub fn set_error(&self, msg: String) {
        *self.error.lock().unwrap() = Some(msg);
        self.finished.store(true, Ordering::SeqCst);
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
}

/// Spawn the decode thread. Returns immediately; `ctl.finished` flips on EOF/error.
pub fn spawn_decoder(
    reader: StreamReader,
    sample_rate_hint: u32,
    channels_hint: u16,
    decode_only: bool,
    ctl: Arc<PlaybackCtl>,
    bytes_per_sec: f64,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("kordwin-audio-decode".into())
        .spawn(move || {
            let ctl_panic = ctl.clone();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                decode_loop(
                    reader,
                    sample_rate_hint,
                    channels_hint,
                    decode_only,
                    &ctl,
                    bytes_per_sec,
                )
            }));
            match outcome {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    log::error!("decode worker error: {e:#}");
                    ctl_panic.set_error(format!("播放出现内部错误：{e:#}，请点击重试"));
                }
                Err(_) => {
                    log::error!("decode worker panic caught panic=true");
                    ctl_panic.set_error("播放出现内部错误：解码线程异常，请点击重试".into());
                }
            }
        })
        .expect("spawn decode thread")
}

fn decode_loop(
    reader: StreamReader,
    sample_rate_hint: u32,
    channels_hint: u16,
    decode_only: bool,
    ctl: &Arc<PlaybackCtl>,
    bytes_per_sec: f64,
) -> Result<()> {
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    use symphonia::core::units::Time;

    let mss = MediaSourceStream::new(Box::new(reader), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .context("probe container")?;
    let mut format_reader = probed.format;
    let track = format_reader
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .cloned()
        .ok_or_else(|| anyhow!("no audio track in stream"))?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .unwrap_or(sample_rate_hint.max(8000));
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count() as u16)
        .unwrap_or(channels_hint.max(1));
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .context("make audio decoder")?;
    let (mut out, note) = open_output(sample_rate, 2, decode_only);
    log::info!(
        "decode started container_track={track_id} sample_rate={sample_rate} source_channels={channels} output={} note={note}",
        out.kind()
    );
    *ctl.started.lock().unwrap() = Some(Instant::now());
    let mut buffer_state = BufferState::new(3.0, 0.5);
    let mut last_buf_check = Instant::now();
    let mut seek_pending: Option<f64> = None;

    loop {
        if ctl.stop.load(Ordering::SeqCst) {
            break;
        }
        if let Some(t) = ctl.take_seek() {
            seek_pending = Some(t);
        }
        if let Some(t) = seek_pending.take() {
            ctl.seeks.fetch_add(1, Ordering::Relaxed);
            let res = format_reader.seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::from(t),
                    track_id: Some(track_id),
                },
            );
            match res {
                Ok(_) => {
                    decoder.reset();
                    ctl.position_ms
                        .store((t * 1000.0) as u64, Ordering::Relaxed);
                    log::info!("seek target_secs={t:.2} result=ok mode=accurate");
                }
                Err(e) => {
                    ctl.seek_errors.fetch_add(1, Ordering::Relaxed);
                    log::warn!("seek target_secs={t:.2} result=error error={e}");
                }
            }
        }
        if ctl.paused.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }
        let packet = match format_reader.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                log::info!(
                    "decode eof reason=io_eof frames={}",
                    ctl.decoded_frames.load(Ordering::Relaxed)
                );
                break;
            }
            Err(symphonia::core::errors::Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(anyhow!("demux: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        if packet.dur() == 0 {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(e) => return Err(anyhow!("decode: {e}")),
        };
        if decoded.frames() == 0 {
            continue;
        }
        if !ctl.first_decode_frame.load(Ordering::Relaxed) {
            ctl.first_decode_frame.store(true, Ordering::Relaxed);
        }
        let mut sb = symphonia::core::audio::SampleBuffer::<f32>::new(
            decoded.frames() as u64,
            *decoded.spec(),
        );
        sb.copy_interleaved_ref(decoded);
        let raw = sb.samples();
        let ch = channels.max(1) as usize;
        let mut stereo = Vec::with_capacity(raw.len() / ch * 2);
        for frame in raw.chunks(ch) {
            let l = frame.first().copied().unwrap_or(0.0);
            let r = frame.get(1).copied().unwrap_or(l);
            stereo.push(l.clamp(-1.0, 1.0));
            stereo.push(r.clamp(-1.0, 1.0));
        }
        let vol = ctl.volume();
        if (vol - 1.0).abs() > 0.001 {
            for s in stereo.iter_mut() {
                *s = (*s * vol).clamp(-1.0, 1.0);
            }
        }
        let frames = (stereo.len() / 2) as u64;
        let secs = frames as f64 / sample_rate as f64;
        buffer_state.push(secs);
        if last_buf_check.elapsed() >= Duration::from_millis(500) {
            last_buf_check = Instant::now();
            let buffered = ctl.position_ms.load(Ordering::Relaxed) as f64 / 1000.0;
            let _ = (buffered, bytes_per_sec);
        }
        out.write(&stereo)?;
        if !ctl.first_audio_out.swap(true, Ordering::Relaxed) {
            log::info!("first_audio_out frames={frames} output={}", out.kind());
        }
        ctl.decoded_frames.fetch_add(frames, Ordering::Relaxed);
        let pos_ms = ctl.position_ms.load(Ordering::Relaxed);
        let max_pos = 30u64 * 60 * 1000; // guard against bogus metadata
        ctl.position_ms.store(
            (pos_ms + (secs * 1000.0) as u64).min(max_pos),
            Ordering::Relaxed,
        );
    }
    out.finish();
    log::info!(
        "audio out finish kind={} frames={}",
        out.kind(),
        ctl.decoded_frames.load(Ordering::Relaxed)
    );
    ctl.finished.store(true, Ordering::SeqCst);
    Ok(())
}

/// Spawn a decoder for fragmented MP4 (moov/moof/mdat) reading sequentially from
/// a SharedStream that is filled in the background. Avoids Symphonia's full-file
/// MP4 probe scan; decodes AAC access units from each moof sample table directly.
pub fn spawn_fragmented_decoder(
    shared: Arc<crate::buffer::SharedStream>,
    init: crate::frag_mp4::FragInit,
    decode_only: bool,
    ctl: Arc<PlaybackCtl>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("kordwin-audio-frag".into())
        .spawn(move || {
            let ctl_panic = ctl.clone();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                decode_fragmented_loop(shared, init, decode_only, &ctl)
            }));
            match outcome {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    log::error!("decode worker error: {e:#}");
                    ctl_panic.set_error(format!("播放出现内部错误：{e:#}，请点击重试"));
                }
                Err(_) => {
                    log::error!("decode worker panic caught panic=true");
                    ctl_panic.set_error("播放出现内部错误：解码线程异常，请点击重试".into());
                }
            }
        })
        .expect("spawn fragmented decode thread")
}

fn decode_fragmented_loop(
    shared: Arc<crate::buffer::SharedStream>,
    init: crate::frag_mp4::FragInit,
    decode_only: bool,
    ctl: &Arc<PlaybackCtl>,
) -> Result<()> {
    use crate::frag_mp4::{parse_box, parse_moof};
    use symphonia::core::codecs::{CodecParameters, DecoderOptions, CODEC_TYPE_AAC};
    use symphonia::core::formats::Packet;

    let mut params = CodecParameters::new();
    params
        .for_codec(CODEC_TYPE_AAC)
        .with_extra_data(init.asc.clone().into_boxed_slice())
        .with_sample_rate(init.sample_rate);
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .context("make fragmented AAC decoder")?;
    let (mut out, note) = open_output(init.sample_rate, 2, decode_only);
    log::info!(
        "decode started fragmented=true track={} sample_rate={} channels={} asc_bytes={} output={} note={note}",
        init.track_id,
        init.sample_rate,
        init.channels,
        init.asc.len(),
        out.kind()
    );
    *ctl.started.lock().unwrap() = Some(Instant::now());
    let mut offset = init.moov_end;
    let mut fragments: Vec<(u64, u64)> = Vec::new(); // (moof_offset, start_ts_ms)
    let mut first_frame = false;
    let mut total_samples = 0u64;
    let timeout = Duration::from_secs(30);
    loop {
        if ctl.stop.load(Ordering::SeqCst) {
            break;
        }
        if let Some(target_secs) = ctl.take_seek() {
            let target_ms = (target_secs.max(0.0) * 1000.0) as u64;
            let mut chosen = fragments.first().map(|f| f.0).unwrap_or(init.moov_end);
            for (moof_off, start_ms) in &fragments {
                if *start_ms <= target_ms {
                    chosen = *moof_off;
                }
            }
            offset = chosen;
            decoder.reset();
            ctl.position_ms.store(target_ms, Ordering::Relaxed);
            ctl.seeks.fetch_add(1, Ordering::Relaxed);
            log::info!("seek target_secs={target_secs:.2} result=ok mode=fragment");
        }
        if ctl.paused.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }
        let Some(head) = shared.copy_range(offset, 8, timeout) else {
            if shared.is_done() {
                break;
            }
            return Err(anyhow!("fragmented header timeout offset={offset}"));
        };
        let Some(h8) = parse_box(&head, 0, offset) else {
            return Err(anyhow!("fragmented invalid box header offset={offset}"));
        };
        let (size, kind, header_len) = if h8.size == 1 {
            let Some(h16) = shared.copy_range(offset, 16, timeout) else {
                return Err(anyhow!("fragmented extended header timeout"));
            };
            let Some(hx) = parse_box(&h16, 0, offset) else {
                return Err(anyhow!("fragmented invalid extended box"));
            };
            (hx.size, hx.kind, hx.header_len)
        } else {
            (h8.size, h8.kind, h8.header_len)
        };
        if size < header_len || size > 64 * 1024 * 1024 {
            return Err(anyhow!("fragmented invalid box size={size}"));
        }
        if &kind == b"moof" {
            let Some(moof_bytes) = shared.copy_range(offset, size as usize, timeout) else {
                if shared.is_done() {
                    break;
                }
                return Err(anyhow!("fragmented moof timeout offset={offset}"));
            };
            let samples = parse_moof(&moof_bytes, offset, init.timescale);
            if let Some(first) = samples.first() {
                let start_ms = first.timestamp.saturating_mul(1000) / init.timescale.max(1) as u64;
                fragments.push((offset, start_ms));
            }
            for s in &samples {
                if ctl.stop.load(Ordering::SeqCst) {
                    break;
                }
                if ctl.paused.load(Ordering::SeqCst) {
                    while ctl.paused.load(Ordering::SeqCst) && !ctl.stop.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
                let Some(pkt_bytes) = shared.copy_range(s.offset, s.size as usize, timeout) else {
                    if shared.is_done() {
                        log::info!(
                            "decode eof reason=fragmented_truncated frames={}",
                            ctl.decoded_frames.load(Ordering::Relaxed)
                        );
                        out.finish();
                        ctl.finished.store(true, Ordering::SeqCst);
                        return Ok(());
                    }
                    return Err(anyhow!("fragmented sample timeout offset={}", s.offset));
                };
                let packet = Packet::new_from_slice(
                    init.track_id,
                    s.timestamp,
                    s.duration.max(1) as u64,
                    &pkt_bytes,
                );
                let decoded = match decoder.decode(&packet) {
                    Ok(d) => d,
                    Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
                    Err(e) => return Err(anyhow!("decode fragmented: {e}")),
                };
                if decoded.frames() == 0 {
                    continue;
                }
                if !first_frame {
                    first_frame = true;
                    ctl.first_decode_frame.store(true, Ordering::Relaxed);
                }
                let mut sb = symphonia::core::audio::SampleBuffer::<f32>::new(
                    decoded.frames() as u64,
                    *decoded.spec(),
                );
                sb.copy_interleaved_ref(decoded);
                let raw = sb.samples();
                let ch = init.channels.max(1) as usize;
                let mut stereo = Vec::with_capacity(raw.len() / ch * 2);
                for frame in raw.chunks(ch) {
                    let l = frame.first().copied().unwrap_or(0.0);
                    let r = frame.get(1).copied().unwrap_or(l);
                    stereo.push(l.clamp(-1.0, 1.0));
                    stereo.push(r.clamp(-1.0, 1.0));
                }
                let vol = ctl.volume();
                if (vol - 1.0).abs() > 0.001 {
                    for x in stereo.iter_mut() {
                        *x = (*x * vol).clamp(-1.0, 1.0);
                    }
                }
                let frames = (stereo.len() / 2) as u64;
                out.write(&stereo)?;
                if !ctl.first_audio_out.swap(true, Ordering::Relaxed) {
                    log::info!("first_audio_out frames={frames} output={}", out.kind());
                }
                ctl.decoded_frames.fetch_add(frames, Ordering::Relaxed);
                total_samples += 1;
                if total_samples % 8 == 1 {
                    ctl.position_ms.store(
                        s.timestamp.saturating_mul(1000) / init.timescale.max(1) as u64,
                        Ordering::Relaxed,
                    );
                }
            }
            offset = offset.saturating_add(size);
        } else {
            // Skip ftyp/moov/sidx/mdat/free/mfra/styp boxes without waiting for payload.
            offset = offset.saturating_add(size);
        }
    }
    out.finish();
    log::info!(
        "decode eof reason=fragmented_eof frames={} samples={}",
        ctl.decoded_frames.load(Ordering::Relaxed),
        total_samples
    );
    log::info!(
        "audio out finish kind={} frames={}",
        out.kind(),
        ctl.decoded_frames.load(Ordering::Relaxed)
    );
    ctl.finished.store(true, Ordering::SeqCst);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn wav_bytes(secs: u32) -> Vec<u8> {
        let sr = 8000u32;
        let n = sr * secs; // mono 16-bit
        let data_len = n * 2;
        let mut b = Vec::new();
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
            b.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
        }
        b
    }

    #[test]
    fn decodes_wav_through_stream_reader_to_null_output() {
        let bytes = wav_bytes(1);
        let shared = crate::buffer::SharedStream::new(1 << 20, Some(bytes.len() as u64));
        shared.append(&bytes);
        shared.finish_ok();
        let reader = StreamReader::new(shared.clone(), 16000.0);
        let ctl = Arc::new(PlaybackCtl::default());
        let _handle = spawn_decoder(reader, 8000, 1, true, ctl.clone(), 16000.0);
        let start = Instant::now();
        while !ctl.finished.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ctl.error().is_none(), "decode error: {:?}", ctl.error());
        assert!(ctl.finished.load(Ordering::SeqCst));
        assert_eq!(ctl.decoded_frames.load(Ordering::Relaxed), 8000);
        assert!((ctl.position_secs() - 1.0).abs() < 0.02);
    }
    #[test]
    fn pause_and_seek_controls_apply_to_wav_decoder() {
        let bytes = wav_bytes(2);
        let shared = crate::buffer::SharedStream::new(1 << 20, Some(bytes.len() as u64));
        shared.append(&bytes);
        shared.finish_ok();
        let reader = StreamReader::new(shared.clone(), 16000.0);
        let ctl = Arc::new(PlaybackCtl::default());
        let _handle = spawn_decoder(reader, 8000, 1, true, ctl.clone(), 16000.0);
        std::thread::sleep(Duration::from_millis(150));
        ctl.paused.store(true, Ordering::SeqCst);
        // Let any in-flight PCM chunk finish its pacing sleep; afterwards no more frames decode.
        std::thread::sleep(Duration::from_millis(220));
        let pos_paused = ctl.decoded_frames.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(ctl.decoded_frames.load(Ordering::Relaxed), pos_paused);
        assert!(pos_paused > 0);
        ctl.request_seek(1.0);
        std::thread::sleep(Duration::from_millis(60));
        ctl.paused.store(false, Ordering::SeqCst);
        let start = Instant::now();
        while !ctl.finished.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ctl.error().is_none(), "decode error: {:?}", ctl.error());
        assert_eq!(ctl.seeks.load(Ordering::Relaxed), 1);
        assert_eq!(ctl.seek_errors.load(Ordering::Relaxed), 0);
        assert!(ctl.decoded_frames.load(Ordering::Relaxed) > 0);
        assert!(ctl.position_secs() >= 1.0);
    }
    #[test]
    fn malformed_stream_reports_readable_error_without_panicking() {
        let shared = crate::buffer::SharedStream::new(4096, Some(32));
        shared.append(b"not-an-mp4-fixture");
        shared.finish_ok();
        let reader = StreamReader::new(shared, 1000.0);
        let ctl = Arc::new(PlaybackCtl::default());
        let h = spawn_decoder(reader, 44100, 2, true, ctl.clone(), 1000.0);
        let start = Instant::now();
        while !ctl.finished.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        h.join().unwrap();
        assert!(ctl.finished.load(Ordering::SeqCst));
        let err = ctl.error().expect("readable decode error");
        assert!(err.contains("播放出现内部错误"));
        assert!(!err.contains("http://") && !err.contains("https://"));
    }

    #[test]
    fn short_aac_mp4_fixture_decodes_to_eof() {
        let bytes = crate::test_mock::audio_bytes();
        let shared =
            crate::buffer::SharedStream::new(bytes.len() as u64 + 4096, Some(bytes.len() as u64));
        shared.append(&bytes);
        shared.finish_ok();
        let reader = StreamReader::new(shared, 96000.0 / 8.0);
        let ctl = Arc::new(PlaybackCtl::default());
        let h = spawn_decoder(reader, 44100, 2, true, ctl.clone(), 12000.0);
        let start = Instant::now();
        while !ctl.finished.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(20));
        }
        h.join().unwrap();
        assert!(ctl.error().is_none(), "decode error: {:?}", ctl.error());
        assert!(ctl.finished.load(Ordering::SeqCst));
        assert!(ctl.first_decode_frame.load(Ordering::Relaxed));
        assert!(ctl.first_audio_out.load(Ordering::Relaxed));
        assert!(ctl.decoded_frames.load(Ordering::Relaxed) > 4000);
    }
    #[test]
    fn fragmented_aac_mp4_fixture_decodes_to_eof() {
        let bytes = crate::test_mock::FRAG_AUDIO_FIXTURE.to_vec();
        let init = crate::frag_mp4::parse_init(&bytes).expect("fragmented init");
        let shared =
            crate::buffer::SharedStream::new(bytes.len() as u64 + 4096, Some(bytes.len() as u64));
        shared.append(&bytes);
        shared.finish_ok();
        let ctl = Arc::new(PlaybackCtl::default());
        let h = spawn_fragmented_decoder(shared, init, true, ctl.clone());
        let start = Instant::now();
        while !ctl.finished.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(20));
        }
        h.join().unwrap();
        assert!(ctl.error().is_none(), "decode error: {:?}", ctl.error());
        assert!(ctl.finished.load(Ordering::SeqCst));
        assert!(ctl.first_decode_frame.load(Ordering::Relaxed));
        assert!(ctl.first_audio_out.load(Ordering::Relaxed));
        assert!(ctl.decoded_frames.load(Ordering::Relaxed) > 4000);
    }
}
