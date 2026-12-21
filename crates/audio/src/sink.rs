//! `AudioSink` trait + built-in sinks.

use anyhow::Result;

/// PCM format description for a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

/// Output sink for interleaved stereo/mono f32 PCM.
///
/// Contract (unit-testable without hardware):
/// - `open` transitions Idle → Open; calling `write_pcm` before `open` fails.
/// - `pause`/`resume` are idempotent.
/// - `finish` flushes and closes (e.g. WAV trailer); the sink must not be
///   written to afterwards.
pub trait AudioSink: Send {
    fn open(&mut self, format: SinkFormat) -> Result<()>;
    /// Write interleaved f32 samples (`channels * n_frames`).
    fn write_pcm(&mut self, samples: &[f32]) -> Result<usize>;
    fn pause(&mut self) -> Result<()>;
    fn resume(&mut self) -> Result<()>;
    fn finish(&mut self) -> Result<()>;
}

/// Dev sink: consumes PCM and counts frames (no hardware, no disk).
#[derive(Default)]
pub struct NullSink {
    format: Option<SinkFormat>,
    frames_written: u64,
    open: bool,
    paused: bool,
    finished: bool,
}

impl NullSink {
    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }
}

impl AudioSink for NullSink {
    fn open(&mut self, format: SinkFormat) -> Result<()> {
        self.format = Some(format);
        self.open = true;
        self.finished = false;
        Ok(())
    }

    fn write_pcm(&mut self, samples: &[f32]) -> Result<usize> {
        if !self.open || self.finished {
            anyhow::bail!("NullSink not open");
        }
        let ch = self.format.map(|f| f.channels as u64).unwrap_or(2);
        let frames = (samples.len() as u64 / ch.max(1)) as usize;
        self.frames_written += frames as u64;
        Ok(frames)
    }

    fn pause(&mut self) -> Result<()> {
        self.paused = true;
        Ok(())
    }

    fn resume(&mut self) -> Result<()> {
        self.paused = false;
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        self.finished = true;
        self.open = false;
        Ok(())
    }
}

/// WAV-file sink (44-byte header + interleaved i16 PCM): proves the
/// decode → PCM pipeline on Linux without real audio hardware.
pub struct WavSink {
    file: Option<std::fs::File>,
    path: std::path::PathBuf,
    format: Option<SinkFormat>,
    bytes_written: u64,
    open: bool,
}

impl WavSink {
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            file: None,
            path: path.into(),
            format: None,
            bytes_written: 0,
            open: false,
        }
    }

    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }
}

impl AudioSink for WavSink {
    fn open(&mut self, format: SinkFormat) -> Result<()> {
        let mut f = std::fs::File::create(&self.path)?;
        use std::io::Write;
        // Placeholder header (data_len patched on finish via seek).
        let sr = format.sample_rate;
        let ch = format.channels;
        f.write_all(b"RIFF")?;
        f.write_all(&0u32.to_le_bytes())?;
        f.write_all(b"WAVE")?;
        f.write_all(b"fmt ")?;
        f.write_all(&16u32.to_le_bytes())?;
        f.write_all(&1u16.to_le_bytes())?;
        f.write_all(&ch.to_le_bytes())?;
        f.write_all(&sr.to_le_bytes())?;
        f.write_all(&(sr * ch as u32 * 2).to_le_bytes())?;
        f.write_all(&(ch * 2).to_le_bytes())?;
        f.write_all(&16u16.to_le_bytes())?;
        f.write_all(b"data")?;
        f.write_all(&0u32.to_le_bytes())?;
        f.flush()?;
        self.file = Some(f);
        self.format = Some(format);
        self.open = true;
        Ok(())
    }

    fn write_pcm(&mut self, samples: &[f32]) -> Result<usize> {
        if !self.open {
            anyhow::bail!("WavSink not open");
        }
        let f = self.file.as_mut().expect("wav file open");
        use std::io::Write;
        let mut bytes = 0u64;
        for s in samples {
            let clamped = s.clamp(-1.0, 1.0);
            let v = (clamped * 32767.0) as i16;
            f.write_all(&v.to_le_bytes())?;
            bytes += 2;
        }
        self.bytes_written += bytes;
        Ok(samples.len())
    }

    fn pause(&mut self) -> Result<()> {
        Ok(())
    }

    fn resume(&mut self) -> Result<()> {
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        if self.open {
            // Patch the two size fields via seek — never overwrite PCM data.
            let data_len = self.bytes_written as u32;
            let f = self.file.as_mut().expect("wav file open");
            use std::io::{Seek, SeekFrom, Write};
            f.seek(SeekFrom::Start(4))?;
            f.write_all(&(36 + data_len).to_le_bytes())?;
            f.seek(SeekFrom::Start(40))?;
            f.write_all(&data_len.to_le_bytes())?;
            f.flush()?;
        }
        self.open = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_sink_contract() {
        let mut s = NullSink::default();
        assert!(s.write_pcm(&[0.0; 4]).is_err(), "write before open fails");
        s.open(SinkFormat {
            sample_rate: 44100,
            channels: 2,
        })
        .unwrap();
        let frames = s.write_pcm(&[0.0; 100]).unwrap();
        assert_eq!(frames, 50);
        s.pause().unwrap();
        s.resume().unwrap();
        s.finish().unwrap();
        assert!(s.write_pcm(&[0.0; 4]).is_err(), "write after finish fails");
        assert_eq!(s.frames_written(), 50);
    }

    #[test]
    fn wav_sink_roundtrip_header_and_pcm() {
        let dir = std::env::temp_dir().join(format!(
            "kordwin-audio-wav-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.wav");
        let fmt = SinkFormat {
            sample_rate: 44100,
            channels: 2,
        };
        let mut s = WavSink::new(&path);
        s.open(fmt).unwrap();
        // 1 second of 440 Hz stereo.
        let mut samples = Vec::with_capacity(44100 * 2);
        for i in 0..44100u32 {
            let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44100.0).sin() * 0.5;
            samples.push(v);
            samples.push(v);
        }
        s.write_pcm(&samples).unwrap();
        s.finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 44 + 44100 * 2 * 2);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[36..40], b"data");
        let data_len = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
        assert_eq!(data_len, 44100 * 2 * 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
