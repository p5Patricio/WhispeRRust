use crate::error::{AudioError, Result};

/// Target sample rate required by Whisper inference (16 kHz mono f32).
pub const TARGET_SAMPLE_RATE: u32 = 16_000;

/// Configuration for [`crate::Recorder`] and its VAD/chunking pipeline.
#[derive(Debug, Clone)]
pub struct AudioConfig {
    /// Optional case-insensitive substring to match an input device name.
    /// Uses the system default input device when `None` or empty.
    pub device_name: Option<String>,
    /// RMS energy threshold above which a frame is classified as speech.
    pub vad_rms_threshold: f32,
    /// Trailing silence duration (in milliseconds) required to close a speech chunk.
    pub silence_hangover_ms: u32,
    /// Maximum duration (in milliseconds) of a single speech chunk before a hard cut.
    pub max_chunk_ms: u32,
    /// Pre-roll audio duration (in milliseconds) retained before speech onset.
    pub pre_roll_ms: u32,
    /// Analysis frame size (in milliseconds) for RMS VAD evaluation.
    pub vad_frame_ms: u32,
    /// Bounded lock-free ring buffer capacity in milliseconds of device audio.
    pub ring_buffer_ms: u32,
    /// Capacity of the outgoing [`crossbeam_channel`] for processed chunks.
    pub chunk_channel_capacity: usize,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            device_name: None,
            vad_rms_threshold: 0.015,
            silence_hangover_ms: 300,
            max_chunk_ms: 8_000,
            pre_roll_ms: 200,
            vad_frame_ms: 20,
            ring_buffer_ms: 2_000,
            chunk_channel_capacity: 64,
        }
    }
}

impl AudioConfig {
    /// Validates configuration invariants before starting capture.
    pub fn validate(&self) -> Result<()> {
        if !self.vad_rms_threshold.is_finite() || self.vad_rms_threshold <= 0.0 {
            return Err(AudioError::InvalidConfig(
                "vad_rms_threshold must be a finite positive number".to_string(),
            ));
        }
        if self.vad_frame_ms == 0 {
            return Err(AudioError::InvalidConfig(
                "vad_frame_ms must be greater than 0".to_string(),
            ));
        }
        if self.silence_hangover_ms == 0 {
            return Err(AudioError::InvalidConfig(
                "silence_hangover_ms must be greater than 0".to_string(),
            ));
        }
        if self.max_chunk_ms < self.vad_frame_ms {
            return Err(AudioError::InvalidConfig(
                "max_chunk_ms must be >= vad_frame_ms".to_string(),
            ));
        }
        if self.ring_buffer_ms == 0 {
            return Err(AudioError::InvalidConfig(
                "ring_buffer_ms must be greater than 0".to_string(),
            ));
        }
        if self.chunk_channel_capacity == 0 {
            return Err(AudioError::InvalidConfig(
                "chunk_channel_capacity must be greater than 0".to_string(),
            ));
        }
        Ok(())
    }
}
