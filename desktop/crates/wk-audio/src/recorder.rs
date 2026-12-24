use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use crate::{
    capture::{open_input_stream, CaptureStream},
    chunker::{AudioChunk, AudioChunker, ChunkerConfig},
    config::{AudioConfig, TARGET_SAMPLE_RATE},
    error::{AudioError, Result},
    resample::{downmix_to_mono, LinearResampler},
    ring::DropOldestRingBuffer,
};

const DROP_LOG_INTERVAL: Duration = Duration::from_secs(1);
const WORKER_IDLE_POLL: Duration = Duration::from_millis(5);
const DRAIN_BATCH_LIMIT: usize = 512;

/// Minimum interval between emitted RMS audio-level samples (~20 Hz).
pub const AUDIO_LEVEL_INTERVAL: Duration = Duration::from_millis(50);

/// Throttles RMS audio-level readings while retaining the peak level observed between emissions.
#[derive(Debug, Clone)]
pub struct AudioLevelThrottle {
    interval: Duration,
    last_emitted: Option<Instant>,
    pending_peak: Option<f32>,
}

impl AudioLevelThrottle {
    /// Creates a new [`AudioLevelThrottle`] emitting at most once per `interval`.
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_emitted: None,
            pending_peak: None,
        }
    }

    /// Records a sanitized RMS reading (`[0.0, 1.0]`) and returns a throttled peak when due.
    pub fn observe(&mut self, rms: f32, now: Instant) -> Option<f32> {
        let clamped = if rms.is_finite() {
            rms.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let peak = self.pending_peak.map_or(clamped, |prev| prev.max(clamped));

        match self.last_emitted {
            Some(prev) if now.duration_since(prev) < self.interval => {
                self.pending_peak = Some(peak);
                None
            }
            _ => {
                self.last_emitted = Some(now);
                self.pending_peak = None;
                Some(peak)
            }
        }
    }

    /// Clears the throttle window and any buffered peak.
    pub fn reset(&mut self) {
        self.last_emitted = None;
        self.pending_peak = None;
    }
}

enum WorkerCommand {
    Start {
        epoch: u64,
        reply: Sender<Result<()>>,
    },
    Stop(Sender<Result<()>>),
    Cancel(Sender<Result<()>>),
    SetDevice {
        device_name: Option<String>,
        reply: Sender<()>,
    },
    #[cfg(test)]
    GetDevice(Sender<Option<String>>),
    Shutdown,
}

struct ActiveSession {
    capture: CaptureStream,
    ring: Arc<DropOldestRingBuffer>,
    resampler: LinearResampler,
    chunker: AudioChunker,
    level_throttle: AudioLevelThrottle,
    interleaved_buf: Vec<f32>,
    mono_buf: Vec<f32>,
    resampled_buf: Vec<f32>,
    last_reported_drops: u64,
    last_drop_log: Option<Instant>,
    stream_errors: Arc<AtomicU64>,
    last_reported_stream_errors: u64,
}

/// Microphone recorder capturing via `cpal`, resampling to 16 kHz mono,
/// running RMS VAD + chunking on a dedicated worker thread, and emitting
/// [`AudioChunk`] values on a [`crossbeam_channel::Receiver`].
pub struct Recorder {
    cmd_tx: Sender<WorkerCommand>,
    worker_handle: Mutex<Option<JoinHandle<()>>>,
    dropped_samples: Arc<AtomicU64>,
    is_recording: Arc<AtomicBool>,
    chunk_rx: Receiver<AudioChunk>,
    level_rx: Receiver<f32>,
}

impl Recorder {
    /// Validates `config` and initializes the audio worker thread.
    /// Does not open the microphone until [`Recorder::start`] is called.
    pub fn new(config: AudioConfig) -> Result<Recorder> {
        config.validate()?;

        let dropped_samples = Arc::new(AtomicU64::new(0));
        let is_recording = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let (chunk_tx, chunk_rx) = crossbeam_channel::bounded(config.chunk_channel_capacity);
        let (level_tx, level_rx) = crossbeam_channel::bounded(16);

        let dropped_worker = Arc::clone(&dropped_samples);
        let recording_worker = Arc::clone(&is_recording);

        let handle = thread::Builder::new()
            .name("wk-audio-worker".to_string())
            .spawn(move || {
                run_worker(
                    config,
                    cmd_rx,
                    chunk_tx,
                    level_tx,
                    dropped_worker,
                    recording_worker,
                );
            })
            .map_err(|_| AudioError::WorkerUnavailable)?;

        Ok(Self {
            cmd_tx,
            worker_handle: Mutex::new(Some(handle)),
            dropped_samples,
            is_recording,
            chunk_rx,
            level_rx,
        })
    }

    /// Starts microphone capture and chunk emission stamped with epoch 0.
    pub fn start(&self) -> Result<()> {
        self.start_with_epoch(0)
    }

    /// Starts microphone capture and chunk emission, stamping emitted chunks with `epoch`.
    pub fn start_with_epoch(&self, epoch: u64) -> Result<()> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.cmd_tx
            .send(WorkerCommand::Start {
                epoch,
                reply: reply_tx,
            })
            .map_err(|_| AudioError::WorkerUnavailable)?;
        reply_rx.recv().map_err(|_| AudioError::WorkerUnavailable)?
    }

    /// Stops microphone capture and flushes any remaining active speech as a final chunk.
    pub fn stop(&self) -> Result<()> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.cmd_tx
            .send(WorkerCommand::Stop(reply_tx))
            .map_err(|_| AudioError::WorkerUnavailable)?;
        reply_rx.recv().map_err(|_| AudioError::WorkerUnavailable)?
    }

    /// Stops microphone capture immediately without draining buffered frames or flushing a final chunk.
    pub fn cancel(&self) -> Result<()> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.cmd_tx
            .send(WorkerCommand::Cancel(reply_tx))
            .map_err(|_| AudioError::WorkerUnavailable)?;
        reply_rx.recv().map_err(|_| AudioError::WorkerUnavailable)?
    }

    /// Updates the input device name on the worker thread for subsequent recordings.
    /// Does not interrupt an active recording session.
    pub fn set_device(&self, device_name: Option<String>) -> Result<()> {
        let normalized = device_name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty());
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.cmd_tx
            .send(WorkerCommand::SetDevice {
                device_name: normalized,
                reply: reply_tx,
            })
            .map_err(|_| AudioError::WorkerUnavailable)?;
        reply_rx.recv().map_err(|_| AudioError::WorkerUnavailable)?;
        Ok(())
    }

    #[cfg(test)]
    fn configured_device(&self) -> Result<Option<String>> {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        self.cmd_tx
            .send(WorkerCommand::GetDevice(reply_tx))
            .map_err(|_| AudioError::WorkerUnavailable)?;
        reply_rx.recv().map_err(|_| AudioError::WorkerUnavailable)
    }

    /// Returns a receiver handle for outgoing [`AudioChunk`] values.
    pub fn chunks(&self) -> crossbeam_channel::Receiver<AudioChunk> {
        self.chunk_rx.clone()
    }

    /// Returns a receiver handle for throttled RMS audio-level readings (`[0.0, 1.0]`).
    pub fn audio_levels(&self) -> crossbeam_channel::Receiver<f32> {
        self.level_rx.clone()
    }

    /// Returns the total number of individual samples dropped due to ring-buffer overflow.
    pub fn dropped_samples(&self) -> u64 {
        self.dropped_samples.load(Ordering::Relaxed)
    }

    /// Returns whether capture is currently active.
    pub fn is_recording(&self) -> bool {
        self.is_recording.load(Ordering::Acquire)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(WorkerCommand::Shutdown);
        if let Ok(mut guard) = self.worker_handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

fn run_worker(
    mut config: AudioConfig,
    cmd_rx: Receiver<WorkerCommand>,
    chunk_tx: Sender<AudioChunk>,
    level_tx: Sender<f32>,
    dropped_samples: Arc<AtomicU64>,
    is_recording: Arc<AtomicBool>,
) {
    let mut active: Option<ActiveSession> = None;

    loop {
        if let Some(session) = active.as_mut() {
            let drained = drain_ring_batch(session, &chunk_tx, &level_tx, DRAIN_BATCH_LIMIT);
            report_session_warnings(session, false);

            if drained > 0 {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    if !handle_command(
                        cmd,
                        &mut config,
                        &mut active,
                        &chunk_tx,
                        &level_tx,
                        &dropped_samples,
                        &is_recording,
                    ) {
                        return;
                    }
                }
            } else {
                match cmd_rx.recv_timeout(WORKER_IDLE_POLL) {
                    Ok(cmd) => {
                        if !handle_command(
                            cmd,
                            &mut config,
                            &mut active,
                            &chunk_tx,
                            &level_tx,
                            &dropped_samples,
                            &is_recording,
                        ) {
                            return;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        stop_session(&mut active, &chunk_tx, &level_tx, &is_recording);
                        return;
                    }
                }
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => {
                    if !handle_command(
                        cmd,
                        &mut config,
                        &mut active,
                        &chunk_tx,
                        &level_tx,
                        &dropped_samples,
                        &is_recording,
                    ) {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_command(
    cmd: WorkerCommand,
    config: &mut AudioConfig,
    active: &mut Option<ActiveSession>,
    chunk_tx: &Sender<AudioChunk>,
    level_tx: &Sender<f32>,
    dropped_samples: &Arc<AtomicU64>,
    is_recording: &Arc<AtomicBool>,
) -> bool {
    match cmd {
        WorkerCommand::Start { epoch, reply } => {
            if active.is_some() {
                let _ = reply.send(Ok(()));
                return true;
            }
            let stream_errors = Arc::new(AtomicU64::new(0));
            let res = open_input_stream(
                config.device_name.as_deref(),
                config.ring_buffer_ms,
                Arc::clone(dropped_samples),
                Arc::clone(&stream_errors),
            );
            match res {
                Ok((capture, ring)) => {
                    let resampler = LinearResampler::new(capture.sample_rate, TARGET_SAMPLE_RATE);
                    let chunker = AudioChunker::with_epoch(ChunkerConfig::from(&*config), epoch);
                    let baseline_drops = ring.dropped_samples();
                    *active = Some(ActiveSession {
                        capture,
                        ring,
                        resampler,
                        chunker,
                        level_throttle: AudioLevelThrottle::new(AUDIO_LEVEL_INTERVAL),
                        interleaved_buf: Vec::with_capacity(4096),
                        mono_buf: Vec::with_capacity(2048),
                        resampled_buf: Vec::with_capacity(2048),
                        last_reported_drops: baseline_drops,
                        last_drop_log: None,
                        stream_errors,
                        last_reported_stream_errors: 0,
                    });
                    is_recording.store(true, Ordering::Release);
                    let _ = reply.send(Ok(()));
                }
                Err(err) => {
                    let _ = reply.send(Err(err));
                }
            }
            true
        }
        WorkerCommand::Stop(reply) => {
            stop_session(active, chunk_tx, level_tx, is_recording);
            let _ = reply.send(Ok(()));
            true
        }
        WorkerCommand::Cancel(reply) => {
            cancel_session(active, level_tx, is_recording);
            let _ = reply.send(Ok(()));
            true
        }
        WorkerCommand::SetDevice { device_name, reply } => {
            config.device_name = device_name;
            let _ = reply.send(());
            true
        }
        #[cfg(test)]
        WorkerCommand::GetDevice(reply) => {
            let _ = reply.send(config.device_name.clone());
            true
        }
        WorkerCommand::Shutdown => {
            stop_session(active, chunk_tx, level_tx, is_recording);
            false
        }
    }
}

fn cancel_session(
    active: &mut Option<ActiveSession>,
    level_tx: &Sender<f32>,
    is_recording: &Arc<AtomicBool>,
) {
    // Drop the active stream and chunker immediately without draining or flushing a final chunk.
    drop(active.take());
    let _ = level_tx.try_send(0.0);
    is_recording.store(false, Ordering::Release);
}

fn stop_session(
    active: &mut Option<ActiveSession>,
    chunk_tx: &Sender<AudioChunk>,
    level_tx: &Sender<f32>,
    is_recording: &Arc<AtomicBool>,
) {
    if let Some(mut session) = active.take() {
        // Drop the cpal::Stream before draining remaining buffered frames.
        let sample_rate = session.capture.sample_rate;
        let channels = session.capture.channels;
        drop(session.capture._stream);

        while drain_ring_batch_with_params(
            &session.ring,
            channels,
            &mut session.resampler,
            &mut session.chunker,
            &mut session.level_throttle,
            &mut session.interleaved_buf,
            &mut session.mono_buf,
            &mut session.resampled_buf,
            chunk_tx,
            level_tx,
            DRAIN_BATCH_LIMIT,
        ) > 0
        {}

        let final_chunk = session.chunker.flush_final();
        send_chunk(chunk_tx, final_chunk);

        let remaining_drops = session.ring.dropped_samples();
        if remaining_drops > session.last_reported_drops {
            tracing::warn!(
                total_dropped_samples = remaining_drops,
                new_dropped_samples = remaining_drops - session.last_reported_drops,
                sample_rate,
                "audio ring buffer overflowed before stop"
            );
        }

        let remaining_errors = session.stream_errors.load(Ordering::Relaxed);
        if remaining_errors > session.last_reported_stream_errors {
            tracing::warn!(
                total_stream_errors = remaining_errors,
                "cpal input stream reported callback errors"
            );
        }
    }
    let _ = level_tx.try_send(0.0);
    is_recording.store(false, Ordering::Release);
}

fn drain_ring_batch(
    session: &mut ActiveSession,
    chunk_tx: &Sender<AudioChunk>,
    level_tx: &Sender<f32>,
    limit: usize,
) -> usize {
    let channels = session.capture.channels;
    drain_ring_batch_with_params(
        &session.ring,
        channels,
        &mut session.resampler,
        &mut session.chunker,
        &mut session.level_throttle,
        &mut session.interleaved_buf,
        &mut session.mono_buf,
        &mut session.resampled_buf,
        chunk_tx,
        level_tx,
        limit,
    )
}

#[allow(clippy::too_many_arguments)]
fn drain_ring_batch_with_params(
    ring: &DropOldestRingBuffer,
    stream_channels: usize,
    resampler: &mut LinearResampler,
    chunker: &mut AudioChunker,
    level_throttle: &mut AudioLevelThrottle,
    interleaved_buf: &mut Vec<f32>,
    mono_buf: &mut Vec<f32>,
    resampled_buf: &mut Vec<f32>,
    chunk_tx: &Sender<AudioChunk>,
    level_tx: &Sender<f32>,
    limit: usize,
) -> usize {
    interleaved_buf.clear();
    mono_buf.clear();
    resampled_buf.clear();

    let mut popped = 0usize;
    let mut active_channels = stream_channels.max(1);

    for _ in 0..limit {
        let Some(frame) = ring.pop_frame() else {
            break;
        };
        popped += 1;
        let frame_channels = usize::from(frame.channels).max(1);
        if frame_channels != active_channels {
            if !interleaved_buf.is_empty() {
                downmix_to_mono(interleaved_buf, active_channels, mono_buf);
                interleaved_buf.clear();
            }
            active_channels = frame_channels;
        }
        interleaved_buf.extend_from_slice(&frame.samples[..frame_channels]);
    }

    if popped == 0 {
        return 0;
    }

    if !interleaved_buf.is_empty() {
        downmix_to_mono(interleaved_buf, active_channels, mono_buf);
    }

    resampler.process(mono_buf, resampled_buf);
    let (chunks, peak_rms) = chunker.push_samples_with_rms(resampled_buf);
    if let Some(rms) = peak_rms {
        if let Some(level) = level_throttle.observe(rms, Instant::now()) {
            let _ = level_tx.try_send(level);
        }
    }
    for chunk in chunks {
        send_chunk(chunk_tx, chunk);
    }

    popped
}

fn send_chunk(chunk_tx: &Sender<AudioChunk>, chunk: AudioChunk) {
    if let Err(err) = chunk_tx.try_send(chunk) {
        tracing::warn!("failed to deliver audio chunk to receiver: {err}");
    }
}

fn report_session_warnings(session: &mut ActiveSession, force: bool) {
    let total_drops = session.ring.dropped_samples();
    if total_drops > session.last_reported_drops {
        let should_log = force
            || session
                .last_drop_log
                .is_none_or(|prev| prev.elapsed() >= DROP_LOG_INTERVAL);
        if should_log {
            tracing::warn!(
                total_dropped_samples = total_drops,
                new_dropped_samples = total_drops - session.last_reported_drops,
                "audio ring buffer overflowed; dropped oldest samples"
            );
            session.last_reported_drops = total_drops;
            session.last_drop_log = Some(Instant::now());
        }
    }

    let total_errors = session.stream_errors.load(Ordering::Relaxed);
    if total_errors > session.last_reported_stream_errors {
        tracing::warn!(
            total_stream_errors = total_errors,
            new_stream_errors = total_errors - session.last_reported_stream_errors,
            "cpal input stream reported errors"
        );
        session.last_reported_stream_errors = total_errors;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_device_updates_worker_config_and_normalizes_blank_values() {
        let recorder = Recorder::new(AudioConfig::default()).expect("recorder init should succeed");
        assert_eq!(recorder.configured_device().unwrap(), None);

        recorder
            .set_device(Some("  USB Mic  ".to_string()))
            .expect("set_device should succeed");
        assert_eq!(
            recorder.configured_device().unwrap(),
            Some("USB Mic".to_string())
        );

        recorder
            .set_device(Some("   ".to_string()))
            .expect("blank set_device should normalize to None");
        assert_eq!(recorder.configured_device().unwrap(), None);

        recorder
            .set_device(Some("Headset".to_string()))
            .expect("set_device should succeed");
        assert_eq!(
            recorder.configured_device().unwrap(),
            Some("Headset".to_string())
        );

        recorder
            .set_device(None)
            .expect("None set_device should clear device");
        assert_eq!(recorder.configured_device().unwrap(), None);
    }

    #[test]
    fn handle_command_set_device_does_not_affect_active_slot() {
        let mut config = AudioConfig::default();
        let mut active: Option<ActiveSession> = None;
        let (chunk_tx, _chunk_rx) = crossbeam_channel::bounded(4);
        let (level_tx, _level_rx) = crossbeam_channel::bounded(4);
        let dropped = Arc::new(AtomicU64::new(0));
        let recording = Arc::new(AtomicBool::new(true));

        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        let keep_running = handle_command(
            WorkerCommand::SetDevice {
                device_name: Some("Studio Mic".to_string()),
                reply: reply_tx,
            },
            &mut config,
            &mut active,
            &chunk_tx,
            &level_tx,
            &dropped,
            &recording,
        );

        assert!(keep_running);
        reply_rx.recv().expect("reply should be sent");
        assert_eq!(config.device_name.as_deref(), Some("Studio Mic"));
        assert!(
            recording.load(Ordering::Acquire),
            "set_device must not alter active recording flag"
        );
    }
}
