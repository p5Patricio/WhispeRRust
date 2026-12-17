use std::collections::VecDeque;

use crate::{
    config::{AudioConfig, TARGET_SAMPLE_RATE},
    vad::{compute_rms, RmsVad, VadConfig, VadDecision},
};

/// Completed audio segment ready for transcription (always 16 kHz mono f32).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioChunk {
    pub epoch: u64,
    pub seq: u64,
    pub samples: Vec<f32>,
    pub is_final: bool,
}

/// Configuration for [`AudioChunker`].
#[derive(Debug, Clone)]
pub struct ChunkerConfig {
    pub sample_rate: u32,
    pub frame_ms: u32,
    pub rms_threshold: f32,
    pub hangover_ms: u32,
    pub max_chunk_ms: u32,
    pub pre_roll_ms: u32,
}

impl Default for ChunkerConfig {
    fn default() -> Self {
        Self::from(&AudioConfig::default())
    }
}

impl From<&AudioConfig> for ChunkerConfig {
    fn from(cfg: &AudioConfig) -> Self {
        Self {
            sample_rate: TARGET_SAMPLE_RATE,
            frame_ms: cfg.vad_frame_ms,
            rms_threshold: cfg.vad_rms_threshold,
            hangover_ms: cfg.silence_hangover_ms,
            max_chunk_ms: cfg.max_chunk_ms,
            pre_roll_ms: cfg.pre_roll_ms,
        }
    }
}

/// Pure VAD-driven audio chunker operating on 16 kHz mono `f32` samples.
pub struct AudioChunker {
    vad: RmsVad,
    frame_samples: usize,
    max_chunk_samples: usize,
    pre_roll_max_samples: usize,
    pending_frame: Vec<f32>,
    pre_roll: VecDeque<f32>,
    speech_buf: Vec<f32>,
    epoch: u64,
    next_seq: u64,
}

impl AudioChunker {
    /// Creates a new [`AudioChunker`] stamped at epoch 0.
    pub fn new(config: ChunkerConfig) -> Self {
        Self::with_epoch(config, 0)
    }

    /// Creates a new [`AudioChunker`] stamping emitted chunks with `epoch`.
    pub fn with_epoch(config: ChunkerConfig, epoch: u64) -> Self {
        let frame_samples =
            ((u64::from(config.sample_rate) * u64::from(config.frame_ms.max(1))) / 1000) as usize;
        let max_chunk_samples =
            ((u64::from(config.sample_rate) * u64::from(config.max_chunk_ms.max(1))) / 1000)
                as usize;
        let pre_roll_max_samples =
            ((u64::from(config.sample_rate) * u64::from(config.pre_roll_ms)) / 1000) as usize;

        let vad = RmsVad::new(VadConfig {
            sample_rate: config.sample_rate,
            frame_ms: config.frame_ms,
            rms_threshold: config.rms_threshold,
            hangover_ms: config.hangover_ms,
        });

        Self {
            vad,
            frame_samples: frame_samples.max(1),
            max_chunk_samples: max_chunk_samples.max(1),
            pre_roll_max_samples,
            pending_frame: Vec::with_capacity(frame_samples.max(1)),
            pre_roll: VecDeque::with_capacity(pre_roll_max_samples),
            speech_buf: Vec::new(),
            epoch,
            next_seq: 0,
        }
    }

    /// Feeds resampled 16 kHz mono samples, returning any completed chunks and the peak frame RMS observed.
    pub fn push_samples_with_rms(&mut self, samples: &[f32]) -> (Vec<AudioChunk>, Option<f32>) {
        let mut emitted = Vec::new();
        if samples.is_empty() {
            return (emitted, None);
        }

        let mut buf = std::mem::take(&mut self.pending_frame);
        buf.extend_from_slice(samples);
        let mut offset = 0usize;
        let mut max_rms: Option<f32> = None;
        while offset + self.frame_samples <= buf.len() {
            let frame = &buf[offset..offset + self.frame_samples];
            let (decision, rms) = self.vad.process_frame_with_rms(frame);
            max_rms = Some(max_rms.map_or(rms, |prev| prev.max(rms)));
            self.handle_frame(frame, decision, &mut emitted);
            offset += self.frame_samples;
        }

        if offset > 0 {
            buf.drain(..offset);
        }
        self.pending_frame = buf;

        (emitted, max_rms)
    }

    /// Feeds resampled 16 kHz mono samples and returns any completed chunks.
    pub fn push_samples(&mut self, samples: &[f32]) -> Vec<AudioChunk> {
        self.push_samples_with_rms(samples).0
    }

    /// Flushes any active speech buffer when recording stops, returning a final chunk.
    pub fn flush_final(&mut self) -> Option<AudioChunk> {
        let pending = std::mem::take(&mut self.pending_frame);

        if !self.speech_buf.is_empty() {
            self.speech_buf.extend_from_slice(&pending);
        } else if !pending.is_empty() && compute_rms(&pending) >= self.vad.threshold() {
            self.drain_pre_roll_into_speech();
            self.speech_buf.extend_from_slice(&pending);
        }

        self.vad.reset();
        self.pre_roll.clear();

        if self.speech_buf.is_empty() {
            return None;
        }

        let seq = self.next_seq;
        self.next_seq += 1;
        Some(AudioChunk {
            epoch: self.epoch,
            seq,
            samples: std::mem::take(&mut self.speech_buf),
            is_final: true,
        })
    }

    /// Number of active speech samples currently accumulated in the open chunk.
    pub fn buffered_samples(&self) -> usize {
        self.speech_buf.len()
    }

    /// Resets chunker state and sequence counter.
    pub fn reset(&mut self) {
        self.vad.reset();
        self.pending_frame.clear();
        self.pre_roll.clear();
        self.speech_buf.clear();
        self.next_seq = 0;
    }

    fn handle_frame(
        &mut self,
        frame: &[f32],
        decision: VadDecision,
        emitted: &mut Vec<AudioChunk>,
    ) {
        match decision {
            VadDecision::Silence => {
                self.push_pre_roll(frame);
            }
            VadDecision::SpeechStart => {
                self.drain_pre_roll_into_speech();
                self.speech_buf.extend_from_slice(frame);
                self.maybe_hard_cut(emitted);
            }
            VadDecision::SpeechContinue => {
                self.speech_buf.extend_from_slice(frame);
                self.maybe_hard_cut(emitted);
            }
            VadDecision::SpeechEnd => {
                self.speech_buf.extend_from_slice(frame);
                let seq = self.next_seq;
                self.next_seq += 1;
                emitted.push(AudioChunk {
                    epoch: self.epoch,
                    seq,
                    samples: std::mem::take(&mut self.speech_buf),
                    is_final: false,
                });
                self.pre_roll.clear();
            }
        }
    }

    fn push_pre_roll(&mut self, frame: &[f32]) {
        if self.pre_roll_max_samples == 0 {
            return;
        }
        self.pre_roll.extend(frame.iter().copied());
        while self.pre_roll.len() > self.pre_roll_max_samples {
            self.pre_roll.pop_front();
        }
    }

    fn drain_pre_roll_into_speech(&mut self) {
        if !self.pre_roll.is_empty() {
            self.speech_buf.extend(self.pre_roll.drain(..));
        }
    }

    fn maybe_hard_cut(&mut self, emitted: &mut Vec<AudioChunk>) {
        if self.speech_buf.len() < self.max_chunk_samples {
            return;
        }

        let remainder = self.speech_buf.split_off(self.max_chunk_samples);
        let seq = self.next_seq;
        self.next_seq += 1;
        emitted.push(AudioChunk {
            epoch: self.epoch,
            seq,
            samples: std::mem::take(&mut self.speech_buf),
            is_final: false,
        });

        if !remainder.is_empty() {
            self.speech_buf = remainder;
        } else {
            self.vad.reset();
            self.pre_roll.clear();
        }
    }
}
