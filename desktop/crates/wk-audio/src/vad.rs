/// Computes the Root Mean Square (RMS) energy of a slice of `f32` samples.
pub fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = f64::from(s);
            v * v
        })
        .sum();
    (sum_sq / (samples.len() as f64)).sqrt() as f32
}

/// Configuration for [`RmsVad`].
#[derive(Debug, Clone)]
pub struct VadConfig {
    pub sample_rate: u32,
    pub frame_ms: u32,
    pub rms_threshold: f32,
    pub hangover_ms: u32,
}

/// Per-frame classification emitted by [`RmsVad`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadDecision {
    Silence,
    SpeechStart,
    SpeechContinue,
    SpeechEnd,
}

/// RMS energy Voice Activity Detector with configurable silence hangover.
#[derive(Debug, Clone)]
pub struct RmsVad {
    config: VadConfig,
    hangover_frames: usize,
    active: bool,
    silent_frames: usize,
}

impl RmsVad {
    /// Creates a new [`RmsVad`] instance.
    pub fn new(config: VadConfig) -> Self {
        let hangover_frames = config.hangover_ms.div_ceil(config.frame_ms.max(1)) as usize;
        Self {
            config,
            hangover_frames: hangover_frames.max(1),
            active: false,
            silent_frames: 0,
        }
    }

    /// Evaluates one audio frame and returns both the updated VAD decision and the computed RMS.
    pub fn process_frame_with_rms(&mut self, frame: &[f32]) -> (VadDecision, f32) {
        let rms = compute_rms(frame);
        let is_speech = rms >= self.config.rms_threshold;

        let decision = if !self.active {
            if is_speech {
                self.active = true;
                self.silent_frames = 0;
                VadDecision::SpeechStart
            } else {
                VadDecision::Silence
            }
        } else if is_speech {
            self.silent_frames = 0;
            VadDecision::SpeechContinue
        } else {
            self.silent_frames += 1;
            if self.silent_frames >= self.hangover_frames {
                self.active = false;
                self.silent_frames = 0;
                VadDecision::SpeechEnd
            } else {
                VadDecision::SpeechContinue
            }
        };

        (decision, rms)
    }

    /// Evaluates one audio frame and returns the updated VAD state transition.
    pub fn process_frame(&mut self, frame: &[f32]) -> VadDecision {
        self.process_frame_with_rms(frame).0
    }

    /// Resets the detector back to silence state.
    pub fn reset(&mut self) {
        self.active = false;
        self.silent_frames = 0;
    }

    /// Returns whether speech is currently active.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Configured RMS threshold.
    pub fn threshold(&self) -> f32 {
        self.config.rms_threshold
    }
}
