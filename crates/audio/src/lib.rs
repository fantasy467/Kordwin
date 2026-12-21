//! `kordwin-audio` — P3-D audio pipeline: decode (symphonia) → PCM → sink.
//!
//! - `sink`: `AudioSink` trait + `NullSink` (dev) + `WavSink` (pipeline
//!   verification) + Windows Media Foundation sink (`#[cfg(windows)]`)
//! - `decode`: symphonia-based container/codec decoding to interleaved f32 PCM
//! - `fade`: 150 ms fade-in/out sample processing (P3 design pin)
//! - `prebuffer`: 2 s start threshold (P3 design pin)
//!
//! No GPL dependencies; symphonia is MIT/Apache-2.0. Decoding never runs on
//! the UI thread (P3 global constraint) — callers own the pipeline thread.

pub mod decode;
pub mod fade;
pub mod prebuffer;
pub mod sink;

#[cfg(windows)]
pub mod mf_sink;

pub use sink::{AudioSink, NullSink, SinkFormat, WavSink};
