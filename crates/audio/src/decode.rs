//! Container/codec decoding via symphonia (AAC/Opus in MP4/OGG; WAV/FLAC for
//! tests). Produces interleaved f32 stereo PCM at the source sample rate.

use anyhow::{anyhow, Context, Result};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::default;

/// Decoded stream handle: pull interleaved f32 stereo frames.
pub struct Decoder {
    format_reader: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    pub sample_rate: u32,
    pub channels: u16,
    /// Total decoded frames so far.
    pub frames_decoded: u64,
}

impl Decoder {
    /// Open from raw bytes (e.g. a fully-buffered audio Range GET).
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
        Self::open(mss)
    }

    fn open(mss: MediaSourceStream) -> Result<Self> {
        let probe = default::get_probe();
        let hint = symphonia::core::probe::Hint::new();
        let fmt_opts = FormatOptions::default();
        let meta_opts = MetadataOptions::default();
        let dec_opts = DecoderOptions::default();
        let probed = probe
            .format(&hint, mss, &fmt_opts, &meta_opts)
            .context("probe audio container")?;
        let format_reader = probed.format;

        let track = format_reader
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| anyhow!("no audio track"))?;
        let track_id = track.id;
        let sample_rate = track
            .codec_params
            .sample_rate
            .ok_or_else(|| anyhow!("no sample rate"))?;
        let channels = track
            .codec_params
            .channels
            .map(|c| c.count() as u16)
            .unwrap_or(2);
        let decoder = default::get_codecs()
            .make(&track.codec_params, &dec_opts)
            .context("make decoder")?;
        Ok(Self {
            format_reader,
            decoder,
            track_id,
            sample_rate,
            channels,
            frames_decoded: 0,
        })
    }

    /// Decode the next packet into interleaved f32 stereo. Returns None at EOF.
    /// Frame counts are normalized: mono → duplicated, >2ch → first two kept.
    pub fn next_stereo(&mut self) -> Result<Option<Vec<f32>>> {
        loop {
            let packet = match self.format_reader.next_packet() {
                Ok(p) => p,
                Err(symphonia::core::errors::Error::IoError(ref e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(None); // clean EOF
                }
                Err(symphonia::core::errors::Error::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(e) => return Err(anyhow!("demux: {e}")),
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(symphonia::core::errors::Error::DecodeError(_)) => continue, // skip bad packet
                Err(e) => return Err(anyhow!("decode: {e}")),
            };
            let mut buf = SampleBuffer::<f32>::new(packet.dur() as u64, *decoded.spec());
            buf.copy_interleaved_ref(decoded);
            let raw = buf.samples();
            let ch = self.channels.max(1) as usize;
            let mut out = Vec::with_capacity(raw.len() / ch * 2);
            for frame in raw.chunks(ch) {
                let l = frame.first().copied().unwrap_or(0.0);
                let r = frame.get(1).copied().unwrap_or(l);
                out.push(l.clamp(-1.0, 1.0));
                out.push(r.clamp(-1.0, 1.0));
            }
            self.frames_decoded += (out.len() / 2) as u64;
            if out.is_empty() {
                continue;
            }
            return Ok(Some(out));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Build a minimal mono 8 kHz 16-bit PCM WAV in memory (symphonia decodes it).
    fn wav_bytes(freq: f32, n: u32) -> Vec<u8> {
        let mut b = Vec::new();
        let sr = 8000u32;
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
            let v = (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32) * 0.4;
            let sample = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
            b.extend_from_slice(&sample.to_le_bytes());
        }
        b
    }

    #[test]
    fn decodes_wav_to_stereo_pcm() {
        let bytes = wav_bytes(440.0, 8000);
        let mut dec = Decoder::from_bytes(bytes).expect("open wav");
        assert_eq!(dec.sample_rate, 8000);
        let mut all = Vec::new();
        while let Some(chunk) = dec.next_stereo().unwrap() {
            all.extend(chunk);
        }
        // 8000 mono frames → 16000 stereo samples; non-silent signal.
        assert_eq!(all.len(), 16000);
        let peak = all.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.1, "signal must be non-silent, peak={peak}");
        assert!(
            dec.frames_decoded >= 7900,
            "decoded frames={}",
            dec.frames_decoded
        );
    }

    #[test]
    fn garbage_bytes_fail_cleanly() {
        let mut junk = Vec::new();
        std::io::sink().write_all(&[0u8; 64]).unwrap();
        junk.extend_from_slice(&[0u8; 64]);
        assert!(Decoder::from_bytes(junk).is_err());
    }
}
