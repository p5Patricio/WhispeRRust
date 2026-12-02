use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use cpal::Sample;
use crossbeam_queue::ArrayQueue;

/// Maximum channel count supported inline on the stack per audio frame.
pub const MAX_CHANNELS: usize = 8;

/// Fixed-size stack-allocated audio frame for lock-free transport from the
/// real-time audio callback to the worker thread.
#[derive(Debug, Clone, Copy)]
pub struct SampleFrame {
    pub samples: [f32; MAX_CHANNELS],
    pub channels: u8,
}

impl SampleFrame {
    /// Converts a single interleaved multi-channel sample slice into a stack frame.
    pub fn from_cpal_slice<T: cpal::Sample>(slice: &[T]) -> Self
    where
        f32: cpal::FromSample<T>,
    {
        let mut samples = [0.0_f32; MAX_CHANNELS];
        if slice.is_empty() {
            return Self {
                samples,
                channels: 0,
            };
        }
        if slice.len() <= MAX_CHANNELS {
            for (dst, src) in samples.iter_mut().zip(slice.iter()) {
                *dst = f32::from_sample(*src);
            }
            Self {
                samples,
                channels: slice.len() as u8,
            }
        } else {
            // Fallback for >8-channel devices: downmix on the stack without allocating.
            let mut sum = 0.0_f32;
            for src in slice {
                sum += f32::from_sample(*src);
            }
            samples[0] = sum / (slice.len() as f32);
            Self {
                samples,
                channels: 1,
            }
        }
    }
}

/// Bounded lock-free SPSC-friendly ring buffer that drops the oldest frame on
/// overflow and increments an atomic drop counter.
pub struct DropOldestRingBuffer {
    queue: ArrayQueue<SampleFrame>,
    dropped_samples: Arc<AtomicU64>,
}

impl DropOldestRingBuffer {
    /// Creates a ring buffer with `capacity_frames` slots sharing `dropped_samples`.
    pub fn new(capacity_frames: usize, dropped_samples: Arc<AtomicU64>) -> Self {
        Self {
            queue: ArrayQueue::new(capacity_frames.max(1)),
            dropped_samples,
        }
    }

    /// Pushes a frame into the ring buffer in O(1) without allocating or locking.
    /// Returns `true` if an older frame had to be evicted.
    pub fn push_frame(&self, frame: SampleFrame) -> bool {
        if let Some(evicted) = self.queue.force_push(frame) {
            let count = u64::from(evicted.channels.max(1));
            self.dropped_samples.fetch_add(count, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    /// Pops the next frame from the ring buffer.
    pub fn pop_frame(&self) -> Option<SampleFrame> {
        self.queue.pop()
    }

    /// Total number of individual channel samples dropped due to overflow.
    pub fn dropped_samples(&self) -> u64 {
        self.dropped_samples.load(Ordering::Relaxed)
    }
}
