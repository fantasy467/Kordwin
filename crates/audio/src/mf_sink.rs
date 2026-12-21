//! Windows Media Foundation sink (P3-D): PCM → MF SinkWriter → file.
//!
//! Contract matches `AudioSink`: open(format) → write_pcm → finish.
//! Cross-compiled for x86_64-pc-windows-gnu; real playback verification is a
//! G2 task (sandbox has no Windows audio stack). COM apartment note: the
//! sink is used from the dedicated player thread only.

use crate::sink::{AudioSink, SinkFormat};
use anyhow::{anyhow, Result};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFCreateSinkWriterFromURL, MFMediaType_Audio, MFShutdown, MFStartup,
    MFSTARTUP_NOSOCKET, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_VERSION,
};

// MFAudioFormat_Float GUID (MEDIASUBTYPE_IEEE_FLOAT) — input samples are f32.
const MF_MEDIA_TYPE_FLOAT_GUID: windows::core::GUID =
    windows::core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

/// Media Foundation PCM sink writer wrapper.
pub struct MfSink {
    path: String,
    writer: Option<windows::Win32::Media::MediaFoundation::IMFSinkWriter>,
    stream_index: u32,
    format: Option<SinkFormat>,
    open: bool,
    started: bool,
    sample_index: i64,
}

// SAFETY: the COM pointer is used exclusively from Kordwin's dedicated player
// thread (AudioSink contract); moving the sink by value between threads is
// acceptable because usage never overlaps.
unsafe impl Send for MfSink {}

impl MfSink {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            writer: None,
            stream_index: 0,
            format: None,
            open: false,
            started: false,
            sample_index: 0,
        }
    }
}

impl AudioSink for MfSink {
    fn open(&mut self, format: SinkFormat) -> Result<()> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(|e| anyhow!("MFStartup: {e}"))?;

            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 0).map_err(|e| anyhow!("MFCreateAttributes: {e}"))?;
            let attrs = attrs.ok_or_else(|| anyhow!("MFCreateAttributes returned none"))?;

            let url = windows::core::HSTRING::from(&self.path);
            let writer = MFCreateSinkWriterFromURL(&url, None, Some(&attrs))
                .map_err(|e| anyhow!("MFCreateSinkWriterFromURL: {e}"))?;

            // Output type: PCM s16 at the source rate/channels.
            let out_type = MFCreateMediaType().map_err(|e| anyhow!("MFCreateMediaType: {e}"))?;
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .map_err(|e| anyhow!("SetGUID major: {e}"))?;
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                .map_err(|e| anyhow!("SetGUID subtype: {e}"))?;
            out_type
                .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, format.sample_rate)
                .map_err(|e| anyhow!("SetUINT32 sr: {e}"))?;
            out_type
                .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, format.channels as u32)
                .map_err(|e| anyhow!("SetUINT32 ch: {e}"))?;
            out_type
                .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                .map_err(|e| anyhow!("SetUINT32 bits: {e}"))?;

            // Input type: interleaved f32 (our pipeline output).
            let in_type = MFCreateMediaType().map_err(|e| anyhow!("MFCreateMediaType: {e}"))?;
            in_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .map_err(|e| anyhow!("SetGUID major in: {e}"))?;
            in_type
                .SetGUID(&MF_MT_SUBTYPE, &MF_MEDIA_TYPE_FLOAT_GUID)
                .map_err(|e| anyhow!("SetGUID subtype in: {e}"))?;
            in_type
                .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, format.sample_rate)
                .map_err(|e| anyhow!("SetUINT32 sr in: {e}"))?;
            in_type
                .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, format.channels as u32)
                .map_err(|e| anyhow!("SetUINT32 ch in: {e}"))?;
            in_type
                .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)
                .map_err(|e| anyhow!("SetUINT32 bits in: {e}"))?;

            let stream = writer
                .AddStream(Some(&out_type))
                .map_err(|e| anyhow!("AddStream: {e}"))?;
            writer
                .SetInputMediaType(stream, Some(&in_type), None)
                .map_err(|e| anyhow!("SetInputMediaType: {e}"))?;
            writer
                .BeginWriting()
                .map_err(|e| anyhow!("BeginWriting: {e}"))?;

            self.writer = Some(writer);
            self.stream_index = stream;
            self.format = Some(format);
            self.open = true;
            self.started = true;
            self.sample_index = 0;
            Ok(())
        }
    }

    fn write_pcm(&mut self, samples: &[f32]) -> Result<usize> {
        unsafe {
            let format = self.format.ok_or_else(|| anyhow!("no format"))?;
            let writer = self.writer.as_ref().ok_or_else(|| anyhow!("not open"))?;
            let sample = MFCreateSample().map_err(|e| anyhow!("MFCreateSample: {e}"))?;
            let buf_len = (samples.len() * 4) as u32;
            let buffer =
                MFCreateMemoryBuffer(buf_len).map_err(|e| anyhow!("MFCreateMemoryBuffer: {e}"))?;
            buffer
                .SetCurrentLength(buf_len)
                .map_err(|e| anyhow!("SetCurrentLength: {e}"))?;
            let mut dst: *mut u8 = std::ptr::null_mut();
            buffer
                .Lock(&mut dst, None, None)
                .map_err(|e| anyhow!("buffer Lock: {e}"))?;
            std::ptr::copy_nonoverlapping(samples.as_ptr() as *const u8, dst, buf_len as usize);
            buffer.Unlock().map_err(|e| anyhow!("buffer Unlock: {e}"))?;
            sample
                .AddBuffer(&buffer)
                .map_err(|e| anyhow!("AddBuffer: {e}"))?;
            let frames = (samples.len() / format.channels as usize) as i64;
            let dur = (frames as f64 / format.sample_rate as f64 * 1e7) as i64;
            sample
                .SetSampleDuration(dur)
                .map_err(|e| anyhow!("SetSampleDuration: {e}"))?;
            sample
                .SetSampleTime((self.sample_index as f64 / format.sample_rate as f64 * 1e7) as i64)
                .map_err(|e| anyhow!("SetSampleTime: {e}"))?;
            writer
                .WriteSample(self.stream_index, Some(&sample))
                .map_err(|e| anyhow!("WriteSample: {e}"))?;
            self.sample_index += frames;
            Ok(frames as usize)
        }
    }

    fn pause(&mut self) -> Result<()> {
        Ok(())
    }

    fn resume(&mut self) -> Result<()> {
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        unsafe {
            if self.started {
                if let Some(w) = self.writer.as_ref() {
                    w.Finalize().map_err(|e| anyhow!("Finalize: {e}"))?;
                }
                let _ = MFShutdown();
                self.started = false;
            }
        }
        self.open = false;
        Ok(())
    }
}
