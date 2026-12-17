use crate::error::{AudioError, Result};

/// Target sample rate required by Whisper inference (16 kHz mono f32).
pub const TARGET_SAMPLE_RATE: u32 = 16_000;

/// Default analysis frame size (in milliseconds) for RMS computation and pause search.
pub const DEFAULT_FRAME_MS: u32 = 20;

/// Default utterance duration (in milliseconds) after which long-dictation pause splitting begins.
pub const DEFAULT_SEGMENT_AFTER_MS: u32 = 25_000;

/// Default trailing search window (in milliseconds) scanned for a pause during long dictations.
pub const DEFAULT_SEGMENT_SEARCH_MS: u32 = 6_000;

/// Default hard-cut ceiling (in milliseconds) if no quiet pause is found in a long dictation.
pub const DEFAULT_HARD_CUT_MS: u32 = 30_000;

/// Default RMS threshold below which a frame counts as a pause for long-dictation splitting.
pub const DEFAULT_SEGMENT_SILENCE_RMS: f32 = 0.015;

/// Configuration for [`crate::Recorder`] and its utterance accumulation pipeline.
#[derive(Debug, Clone)]
pub struct AudioConfig {
    /// Optional case-insensitive substring to match an input device name.
    /// Uses the system default input device when `None` or empty.
    pub device_name: Option<String>,
    /// Analysis frame size (in milliseconds) for RMS level reporting and pause search.
    pub frame_ms: u32,
    /// Utterance length (in milliseconds) after which long-dictation pause splitting begins.
    pub segment_after_ms: u32,
    /// Trailing window (in milliseconds) searched for the quietest pause frame.
    pub segment_search_ms: u32,
    /// Hard safety cut ceiling (in milliseconds) when no pause below `segment_silence_rms` occurs.
    pub hard_cut_ms: u32,
    /// RMS threshold below which an analysis frame counts as a pause for long-dictation splitting.
    pub segment_silence_rms: f32,
    /// Bounded lock-free ring buffer capacity in milliseconds of device audio.
    pub ring_buffer_ms: u32,
    /// Capacity of the outgoing [`crossbeam_channel`] for processed chunks.
    pub chunk_channel_capacity: usize,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            device_name: None,
            frame_ms: DEFAULT_FRAME_MS,
            segment_after_ms: DEFAULT_SEGMENT_AFTER_MS,
            segment_search_ms: DEFAULT_SEGMENT_SEARCH_MS,
            hard_cut_ms: DEFAULT_HARD_CUT_MS,
            segment_silence_rms: DEFAULT_SEGMENT_SILENCE_RMS,
            ring_buffer_ms: 2_000,
            chunk_channel_capacity: 64,
        }
    }
}

impl AudioConfig {
    /// Validates configuration invariants before starting capture.
    pub fn validate(&self) -> Result<()> {
        if !self.segment_silence_rms.is_finite() || self.segment_silence_rms <= 0.0 {
            return Err(AudioError::InvalidConfig(
                "segment_silence_rms must be a finite positive number".to_string(),
            ));
        }
        if self.frame_ms == 0 {
            return Err(AudioError::InvalidConfig(
                "frame_ms must be greater than 0".to_string(),
            ));
        }
        if self.segment_after_ms < self.frame_ms {
            return Err(AudioError::InvalidConfig(
                "segment_after_ms must be >= frame_ms".to_string(),
            ));
        }
        if self.segment_search_ms < self.frame_ms {
            return Err(AudioError::InvalidConfig(
                "segment_search_ms must be >= frame_ms".to_string(),
            ));
        }
        if self.hard_cut_ms < self.segment_after_ms {
            return Err(AudioError::InvalidConfig(
                "hard_cut_ms must be >= segment_after_ms".to_string(),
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
