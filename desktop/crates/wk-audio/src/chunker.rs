use crate::{
    config::{AudioConfig, TARGET_SAMPLE_RATE},
    vad::compute_rms,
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
    pub segment_after_ms: u32,
    pub segment_search_ms: u32,
    pub hard_cut_ms: u32,
    pub segment_silence_rms: f32,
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
            frame_ms: cfg.frame_ms,
            segment_after_ms: cfg.segment_after_ms,
            segment_search_ms: cfg.segment_search_ms,
            hard_cut_ms: cfg.hard_cut_ms,
            segment_silence_rms: cfg.segment_silence_rms,
        }
    }
}

/// Utterance accumulator operating on 16 kHz mono `f32` samples.
///
/// Short and normal dictations accumulate all audio until stop (`flush_final`), avoiding
/// premature splits during brief thinking pauses. Dictations longer than `segment_after_ms`
/// (25 s default) split at the quietest pause inside the trailing `segment_search_ms` (6 s)
/// window, with a hard safety cut at `hard_cut_ms` (30 s).
pub struct AudioChunker {
    frame_samples: usize,
    segment_after_frames: usize,
    search_frames: usize,
    hard_cut_frames: usize,
    segment_silence_rms: f32,
    pending_frame: Vec<f32>,
    samples: Vec<f32>,
    frame_rms: Vec<f32>,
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
        let frame_samples = ((u64::from(config.sample_rate) * u64::from(config.frame_ms.max(1)))
            / 1000)
            .max(1) as usize;
        let segment_after_samples =
            ((u64::from(config.sample_rate) * u64::from(config.segment_after_ms)) / 1000) as usize;
        let segment_after_frames = segment_after_samples.div_ceil(frame_samples).max(1);
        let search_samples =
            ((u64::from(config.sample_rate) * u64::from(config.segment_search_ms)) / 1000) as usize;
        let search_frames = (search_samples / frame_samples).max(1);
        let hard_cut_samples =
            ((u64::from(config.sample_rate) * u64::from(config.hard_cut_ms)) / 1000) as usize;
        let hard_cut_frames = hard_cut_samples
            .div_ceil(frame_samples)
            .max(segment_after_frames);

        Self {
            frame_samples,
            segment_after_frames,
            search_frames,
            hard_cut_frames,
            segment_silence_rms: config.segment_silence_rms,
            pending_frame: Vec::with_capacity(frame_samples),
            samples: Vec::new(),
            frame_rms: Vec::new(),
            epoch,
            next_seq: 0,
        }
    }

    /// Feeds resampled 16 kHz mono samples, returning any long-dictation split chunks and the peak frame RMS observed.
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
            let rms = compute_rms(frame);
            max_rms = Some(max_rms.map_or(rms, |prev| prev.max(rms)));
            self.samples.extend_from_slice(frame);
            self.frame_rms.push(rms);
            self.maybe_split_long_utterance(&mut emitted);
            offset += self.frame_samples;
        }

        if offset > 0 {
            buf.drain(..offset);
        }
        self.pending_frame = buf;

        (emitted, max_rms)
    }

    /// Feeds resampled 16 kHz mono samples and returns any long-dictation split chunks.
    pub fn push_samples(&mut self, samples: &[f32]) -> Vec<AudioChunk> {
        self.push_samples_with_rms(samples).0
    }

    /// Flushes all remaining buffered audio when recording stops, always emitting an `is_final: true` chunk.
    pub fn flush_final(&mut self) -> AudioChunk {
        let pending = std::mem::take(&mut self.pending_frame);
        if !pending.is_empty() {
            self.samples.extend_from_slice(&pending);
        }
        self.frame_rms.clear();

        let seq = self.next_seq;
        self.next_seq += 1;
        AudioChunk {
            epoch: self.epoch,
            seq,
            samples: std::mem::take(&mut self.samples),
            is_final: true,
        }
    }

    /// Number of samples currently accumulated in the open utterance buffer.
    pub fn buffered_samples(&self) -> usize {
        self.samples.len() + self.pending_frame.len()
    }

    /// Resets chunker state and sequence counter.
    pub fn reset(&mut self) {
        self.pending_frame.clear();
        self.samples.clear();
        self.frame_rms.clear();
        self.next_seq = 0;
    }

    fn maybe_split_long_utterance(&mut self, emitted: &mut Vec<AudioChunk>) {
        let frame_count = self.frame_rms.len();
        if frame_count <= self.segment_after_frames {
            return;
        }

        let start = frame_count.saturating_sub(self.search_frames).max(1);
        if let Some(split_frame) = self.find_quietest_frame(start, Some(self.segment_silence_rms)) {
            self.emit_prefix_frames(split_frame, emitted);
            return;
        }

        if frame_count >= self.hard_cut_frames {
            let split_frame = self
                .find_quietest_frame(start, None)
                .unwrap_or(frame_count);
            self.emit_prefix_frames(split_frame, emitted);
        }
    }

    fn find_quietest_frame(&self, start: usize, threshold: Option<f32>) -> Option<usize> {
        if start >= self.frame_rms.len() {
            return None;
        }

        match threshold {
            Some(limit) => {
                let mut best_idx = None;
                let mut best_rms = limit;
                for (i, &rms) in self.frame_rms.iter().enumerate().skip(start) {
                    if rms < best_rms {
                        best_rms = rms;
                        best_idx = Some(i);
                    }
                }
                best_idx
            }
            None => {
                let mut best_idx = None;
                let mut best_rms = f32::INFINITY;
                for (i, &rms) in self.frame_rms.iter().enumerate().skip(start) {
                    // `<=` prefers the latest frame when all frames have identical RMS,
                    // keeping uniform-amplitude hard cuts near `hard_cut_ms`.
                    if rms <= best_rms {
                        best_rms = rms;
                        best_idx = Some(i);
                    }
                }
                best_idx
            }
        }
    }

    fn emit_prefix_frames(&mut self, split_frame: usize, emitted: &mut Vec<AudioChunk>) {
        let sample_split = split_frame * self.frame_samples;
        let head: Vec<f32> = self.samples.drain(..sample_split).collect();
        self.frame_rms.drain(..split_frame);

        let seq = self.next_seq;
        self.next_seq += 1;
        emitted.push(AudioChunk {
            epoch: self.epoch,
            seq,
            samples: head,
            is_final: false,
        });
    }
}
