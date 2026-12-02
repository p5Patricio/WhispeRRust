//! Channel downmixing and streaming sample-rate conversion to 16 kHz mono.
//!
//! For the dev/migration path we intentionally use a stateful streaming linear
//! resampler (`LinearResampler`) rather than an FFT/sinc resampler (`rubato`):
//! - Zero fixed-frame FFT padding latency, yielding exact output sample counts
//!   on common device rates (48 kHz -> 16 kHz, 44.1 kHz -> 16 kHz).
//! - Smooth phase continuity across arbitrarily sized streaming blocks.
//! - Zero native/build-time dependencies while remaining behind a clean
//!   module boundary if sinc resampling is needed later.

/// Downmixes interleaved multi-channel f32 samples into mono by averaging channels.
pub fn downmix_to_mono(interleaved: &[f32], channels: usize, out: &mut Vec<f32>) {
    if interleaved.is_empty() {
        return;
    }
    if channels <= 1 {
        out.extend_from_slice(interleaved);
        return;
    }
    let inv = 1.0 / (channels as f32);
    for frame in interleaved.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        out.push(sum * inv);
    }
}

/// Stateful streaming linear resampler for mono `f32` audio.
#[derive(Debug, Clone)]
pub struct LinearResampler {
    src_rate: u32,
    dst_rate: u32,
    step: f64,
    pos: f64,
    prev_sample: Option<f32>,
}

impl LinearResampler {
    /// Creates a new linear resampler from `src_rate` Hz to `dst_rate` Hz.
    pub fn new(src_rate: u32, dst_rate: u32) -> Self {
        let step = if dst_rate == 0 {
            1.0
        } else {
            f64::from(src_rate) / f64::from(dst_rate)
        };
        Self {
            src_rate,
            dst_rate,
            step,
            pos: 0.0,
            prev_sample: None,
        }
    }

    /// Resamples `input` and appends output samples to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        if self.src_rate == self.dst_rate {
            out.extend_from_slice(input);
            self.prev_sample = input.last().copied();
            return;
        }

        let len = input.len();
        let len_f64 = len as f64;
        while self.pos < len_f64 {
            if self.pos < 0.0 {
                let prev = self.prev_sample.unwrap_or(input[0]);
                let frac = (self.pos + 1.0) as f32;
                out.push(prev + (input[0] - prev) * frac);
                self.pos += self.step;
            } else {
                let idx = self.pos as usize;
                if idx >= len {
                    break;
                }
                let frac = (self.pos - (idx as f64)) as f32;
                if frac == 0.0 {
                    out.push(input[idx]);
                    self.pos += self.step;
                } else if idx + 1 < len {
                    let s0 = input[idx];
                    let s1 = input[idx + 1];
                    out.push(s0 + (s1 - s0) * frac);
                    self.pos += self.step;
                } else {
                    break;
                }
            }
        }

        self.prev_sample = input.last().copied();
        self.pos -= len_f64;
    }

    /// Resets internal phase and boundary sample state.
    pub fn reset(&mut self) {
        self.pos = 0.0;
        self.prev_sample = None;
    }
}
