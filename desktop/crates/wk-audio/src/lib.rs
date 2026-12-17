//! Audio capture, resampling, VAD, and streaming chunker for WhisperKey.

mod capture;
pub mod chunker;
pub mod config;
pub mod error;
mod recorder;
pub mod resample;
pub mod ring;
pub mod vad;

pub use capture::{deduplicate_device_names, list_input_devices};
pub use chunker::{AudioChunk, AudioChunker, ChunkerConfig};
pub use config::{AudioConfig, TARGET_SAMPLE_RATE};
pub use error::{AudioError, Result};
pub use recorder::{AudioLevelThrottle, Recorder, AUDIO_LEVEL_INTERVAL};
pub use resample::{downmix_to_mono, LinearResampler};
pub use vad::{compute_rms, RmsVad, VadConfig, VadDecision};
