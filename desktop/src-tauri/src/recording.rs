//! Audio capture to inference sidecar wiring and recording lifecycle commands.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use wk_audio::{AudioChunk, Recorder, TARGET_SAMPLE_RATE};

use crate::injection::UtteranceGate;
use crate::sidecar::{EventSink, SidecarError, SidecarManager, SidecarTranscriber};
use crate::state::{AudioLevelEvent, HotkeyErrorEvent, RecordingEvent, RecordingMode, TranscriptEvent};

/// Utterances with RMS below this threshold are treated as silence and discarded without calling Whisper.
pub const SILENCE_RMS_THRESHOLD: f32 = 0.004;

/// Shared, dynamically updatable duration limits (`min_duration` and `max_duration` in seconds).
#[derive(Debug)]
pub struct TranscriptionLimits {
    min_duration_bits: AtomicU64,
    max_duration_bits: AtomicU64,
}

impl TranscriptionLimits {
    /// Creates a new [`TranscriptionLimits`] store with `min_duration` and `max_duration` in seconds.
    pub fn new(min_duration: f64, max_duration: f64) -> Self {
        Self {
            min_duration_bits: AtomicU64::new(min_duration.to_bits()),
            max_duration_bits: AtomicU64::new(max_duration.to_bits()),
        }
    }

    /// Updates both duration limits atomically for subsequent recordings and chunks.
    pub fn update(&self, min_duration: f64, max_duration: f64) {
        self.min_duration_bits
            .store(min_duration.to_bits(), Ordering::Release);
        self.max_duration_bits
            .store(max_duration.to_bits(), Ordering::Release);
    }

    /// Returns the minimum utterance duration in seconds.
    pub fn min_duration_s(&self) -> f64 {
        f64::from_bits(self.min_duration_bits.load(Ordering::Acquire))
    }

    /// Returns the maximum recording duration in seconds (`0.0` disables the limit).
    pub fn max_duration_s(&self) -> f64 {
        f64::from_bits(self.max_duration_bits.load(Ordering::Acquire))
    }
}

impl Default for TranscriptionLimits {
    fn default() -> Self {
        Self::new(0.3, 600.0)
    }
}

#[derive(Default)]
struct TimerState {
    deadline: Option<(u64, Instant)>,
    shutdown: bool,
}

/// Background timer that triggers automatic recording stop when `transcription.max_duration` elapses.
pub struct MaxDurationTimer {
    shared: Arc<(Mutex<TimerState>, Condvar)>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl MaxDurationTimer {
    /// Spawns the `"wk-max-duration"` timer thread invoking `on_timeout(epoch)` when a deadline expires.
    pub fn spawn<F>(on_timeout: F) -> Self
    where
        F: Fn(u64) + Send + 'static,
    {
        let shared = Arc::new((Mutex::new(TimerState::default()), Condvar::new()));
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("wk-max-duration".to_string())
            .spawn(move || {
                let mut guard = worker_shared.0.lock().expect("max duration mutex poisoned");
                loop {
                    if guard.shutdown {
                        return;
                    }
                    match guard.deadline {
                        None => {
                            guard = worker_shared
                                .1
                                .wait(guard)
                                .expect("max duration condvar poisoned");
                        }
                        Some((epoch, deadline)) => {
                            let now = Instant::now();
                            if now >= deadline {
                                guard.deadline = None;
                                drop(guard);
                                on_timeout(epoch);
                                guard = worker_shared
                                    .0
                                    .lock()
                                    .expect("max duration mutex poisoned");
                            } else {
                                let (next, _) = worker_shared
                                    .1
                                    .wait_timeout(guard, deadline - now)
                                    .expect("max duration condvar poisoned");
                                guard = next;
                            }
                        }
                    }
                }
            })
            .expect("failed to spawn max duration timer thread");

        Self {
            shared,
            handle: Mutex::new(Some(handle)),
        }
    }

    /// Arms the timer for `epoch` to fire after `max_duration_s` seconds (or disarms if non-positive).
    pub fn arm(&self, epoch: u64, max_duration_s: f64) {
        let mut guard = self.shared.0.lock().expect("max duration mutex poisoned");
        if !max_duration_s.is_finite() || max_duration_s <= 0.0 {
            guard.deadline = None;
        } else {
            guard.deadline = Some((epoch, Instant::now() + Duration::from_secs_f64(max_duration_s)));
        }
        self.shared.1.notify_one();
    }

    /// Disarms any pending max-duration deadline.
    pub fn disarm(&self) {
        let mut guard = self.shared.0.lock().expect("max duration mutex poisoned");
        guard.deadline = None;
        self.shared.1.notify_one();
    }
}

impl Drop for MaxDurationTimer {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.shared.0.lock() {
            guard.shutdown = true;
            guard.deadline = None;
            self.shared.1.notify_all();
        }
        if let Ok(mut guard) = self.handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Abstraction over microphone capture so command handlers can be unit tested without hardware.
pub trait AudioCapture: Send + Sync {
    fn start(&self) -> Result<(), String>;
    fn start_with_epoch(&self, _epoch: u64) -> Result<(), String> {
        self.start()
    }
    fn stop(&self) -> Result<(), String>;
    fn cancel(&self) -> Result<(), String> {
        self.stop()
    }
}

impl AudioCapture for Recorder {
    fn start(&self) -> Result<(), String> {
        Recorder::start(self).map_err(|e| e.to_string())
    }

    fn start_with_epoch(&self, epoch: u64) -> Result<(), String> {
        Recorder::start_with_epoch(self, epoch).map_err(|e| e.to_string())
    }

    fn stop(&self) -> Result<(), String> {
        Recorder::stop(self).map_err(|e| e.to_string())
    }

    fn cancel(&self) -> Result<(), String> {
        Recorder::cancel(self).map_err(|e| e.to_string())
    }
}

/// Abstraction over the inference sidecar for chunk forwarding and readiness checks.
pub trait ChunkTranscriber: Send + Sync {
    fn is_ready(&self) -> bool;
    fn transcribe_chunk(
        &self,
        id: u64,
        samples: &[f32],
        sample_rate: u32,
        is_final: bool,
    ) -> Result<(), SidecarError>;
}

impl ChunkTranscriber for SidecarManager {
    fn is_ready(&self) -> bool {
        SidecarManager::is_ready(self)
    }

    fn transcribe_chunk(
        &self,
        id: u64,
        samples: &[f32],
        sample_rate: u32,
        is_final: bool,
    ) -> Result<(), SidecarError> {
        SidecarManager::transcribe_chunk(self, id, samples, sample_rate, is_final)
    }
}

impl ChunkTranscriber for SidecarTranscriber {
    fn is_ready(&self) -> bool {
        SidecarTranscriber::is_ready(self)
    }

    fn transcribe_chunk(
        &self,
        id: u64,
        samples: &[f32],
        sample_rate: u32,
        is_final: bool,
    ) -> Result<(), SidecarError> {
        SidecarTranscriber::transcribe_chunk(self, id, samples, sample_rate, is_final)
    }
}

/// Starts microphone capture only when the inference engine is `Ready`, returning the utterance epoch.
pub fn start_recording_with_mode_returning_epoch(
    recorder: &impl AudioCapture,
    engine: &impl ChunkTranscriber,
    sink: &dyn EventSink,
    gate: &UtteranceGate,
    mode: RecordingMode,
) -> Result<u64, String> {
    if !engine.is_ready() {
        return Err("Cannot start recording: inference engine is not ready.".to_string());
    }
    let epoch = gate.begin_utterance();
    recorder.start_with_epoch(epoch)?;
    sink.emit_recording(RecordingEvent::started(mode, epoch));
    Ok(epoch)
}

/// Starts microphone capture only when the inference engine is `Ready`, emitting `{ active: true }` with mode.
pub fn start_recording_with_mode(
    recorder: &impl AudioCapture,
    engine: &impl ChunkTranscriber,
    sink: &dyn EventSink,
    gate: &UtteranceGate,
    mode: RecordingMode,
) -> Result<(), String> {
    start_recording_with_mode_returning_epoch(recorder, engine, sink, gate, mode).map(|_| ())
}

/// Starts microphone capture only when the inference engine is `Ready`, defaulting to PTT mode.
pub fn start_recording(
    recorder: &impl AudioCapture,
    engine: &impl ChunkTranscriber,
    sink: &dyn EventSink,
    gate: &UtteranceGate,
) -> Result<(), String> {
    start_recording_with_mode(recorder, engine, sink, gate, RecordingMode::Ptt)
}

/// Stops microphone capture (flushing any final audio chunk) and emits `{ active: false }`.
pub fn stop_recording(recorder: &impl AudioCapture, sink: &dyn EventSink) -> Result<(), String> {
    recorder.stop()?;
    sink.emit_recording(RecordingEvent::stopped());
    Ok(())
}

/// Stops capture without flushing the final chunk, cancels only the active utterance epoch, and emits cancel events.
pub fn cancel_recording(
    recorder: &impl AudioCapture,
    sink: &dyn EventSink,
    gate: &UtteranceGate,
) -> Result<(), String> {
    // Mark the active utterance epoch cancelled before stopping capture; chunks are stamped at
    // production time in the audio chunker, so any in-flight chunk received before cancel is
    // guaranteed to carry the cancelled epoch rather than the next epoch.
    gate.cancel_current();
    match recorder.cancel() {
        Ok(()) => {
            sink.emit_recording(RecordingEvent::stopped());
            sink.emit_recording_cancelled();
            Ok(())
        }
        Err(cancel_err) => {
            let message = match recorder.stop() {
                Ok(()) => format!(
                    "Failed to cancel recording ({cancel_err}); stopped capture as fallback."
                ),
                Err(stop_err) => format!(
                    "Failed to cancel recording ({cancel_err}); fallback stop also failed ({stop_err})."
                ),
            };
            sink.emit_recording(RecordingEvent::stopped());
            sink.emit_hotkey_error(HotkeyErrorEvent {
                message: message.clone(),
            });
            Err(message)
        }
    }
}

/// Reads chunks from `rx`, applies the `min_duration` / `SILENCE_RMS_THRESHOLD` discard rule,
/// and forwards valid segments to `transcriber`, completing empty/silent utterances directly via `sink`.
pub fn forward_chunks_with_policy<T: ChunkTranscriber + ?Sized>(
    rx: Receiver<AudioChunk>,
    transcriber: &T,
    gate: &UtteranceGate,
    sink: &dyn EventSink,
    limits: &TranscriptionLimits,
) {
    let mut active_epoch: Option<u64> = None;
    let mut sent_any_for_epoch = false;

    while let Ok(chunk) = rx.recv() {
        let id = UtteranceGate::encode_chunk_id(chunk.epoch, chunk.seq);
        if gate.is_cancelled(id) {
            continue;
        }
        if active_epoch != Some(chunk.epoch) {
            active_epoch = Some(chunk.epoch);
            sent_any_for_epoch = false;
        }

        let min_samples =
            (limits.min_duration_s().max(0.0) * f64::from(TARGET_SAMPLE_RATE)) as usize;
        let should_discard = chunk.samples.is_empty()
            || chunk.samples.len() < min_samples
            || wk_audio::compute_rms(&chunk.samples) < SILENCE_RMS_THRESHOLD;

        if !chunk.is_final {
            if should_discard {
                continue;
            }
            match transcriber.transcribe_chunk(
                id,
                &chunk.samples,
                TARGET_SAMPLE_RATE,
                false,
            ) {
                Ok(()) => sent_any_for_epoch = true,
                Err(err) => {
                    eprintln!(
                        "[whisperkey] failed to forward audio chunk {}: {err}",
                        chunk.seq
                    );
                    sink.emit_transcription_error(id, err.to_string());
                }
            }
            continue;
        }

        if should_discard && !sent_any_for_epoch {
            sink.emit_transcript(TranscriptEvent {
                id,
                text: String::new(),
                inference_ms: 0,
                is_final: true,
            });
            continue;
        }

        // Preserve strict FIFO ordering with earlier parts already queued on the sidecar:
        // an empty sample slice triggers an immediate empty final transcript after prior parts.
        let samples_to_send: &[f32] = if should_discard { &[] } else { &chunk.samples };
        if let Err(err) = transcriber.transcribe_chunk(
            id,
            samples_to_send,
            TARGET_SAMPLE_RATE,
            true,
        ) {
            eprintln!(
                "[whisperkey] failed to forward audio chunk {}: {err}",
                chunk.seq
            );
            sink.emit_transcription_error(id, err.to_string());
        }
    }
}

/// Spawns the background thread forwarding `wk_audio::Recorder` chunks with discard policy and cancellation gating.
pub fn spawn_chunk_forwarder_with_policy<T: ChunkTranscriber + 'static>(
    rx: Receiver<AudioChunk>,
    transcriber: T,
    gate: Arc<UtteranceGate>,
    sink: Arc<dyn EventSink>,
    limits: Arc<TranscriptionLimits>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("wk-audio-forwarder".to_string())
        .spawn(move || forward_chunks_with_policy(rx, &transcriber, &gate, sink.as_ref(), &limits))
        .expect("failed to spawn audio chunk forwarder thread")
}

/// Reads chunks from `rx` and forwards each chunk at 16 kHz, skipping chunks from cancelled epochs.
pub fn forward_chunks_with_gate<T: ChunkTranscriber + ?Sized>(
    rx: Receiver<AudioChunk>,
    transcriber: &T,
    gate: &UtteranceGate,
) {
    while let Ok(chunk) = rx.recv() {
        let id = UtteranceGate::encode_chunk_id(chunk.epoch, chunk.seq);
        if gate.is_cancelled(id) {
            continue;
        }
        if let Err(err) = transcriber.transcribe_chunk(
            id,
            &chunk.samples,
            TARGET_SAMPLE_RATE,
            chunk.is_final,
        ) {
            eprintln!(
                "[whisperkey] failed to forward audio chunk {}: {err}",
                chunk.seq
            );
        }
    }
}

/// Spawns the background thread forwarding `wk_audio::Recorder` chunks to the inference sidecar with cancellation gating.
pub fn spawn_chunk_forwarder_with_gate<T: ChunkTranscriber + 'static>(
    rx: Receiver<AudioChunk>,
    transcriber: T,
    gate: std::sync::Arc<UtteranceGate>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("wk-audio-forwarder".to_string())
        .spawn(move || forward_chunks_with_gate(rx, &transcriber, &gate))
        .expect("failed to spawn audio chunk forwarder thread")
}

/// Reads chunks from `rx` and forwards each chunk at 16 kHz with its `seq` and `is_final` flag.
pub fn forward_chunks<T: ChunkTranscriber + ?Sized>(rx: Receiver<AudioChunk>, transcriber: &T) {
    while let Ok(chunk) = rx.recv() {
        if let Err(err) = transcriber.transcribe_chunk(
            chunk.seq,
            &chunk.samples,
            TARGET_SAMPLE_RATE,
            chunk.is_final,
        ) {
            eprintln!(
                "[whisperkey] failed to forward audio chunk {}: {err}",
                chunk.seq
            );
        }
    }
}

/// Spawns the background thread forwarding `wk_audio::Recorder` chunks to the inference sidecar.
pub fn spawn_chunk_forwarder<T: ChunkTranscriber + 'static>(
    rx: Receiver<AudioChunk>,
    transcriber: T,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("wk-audio-forwarder".to_string())
        .spawn(move || forward_chunks(rx, &transcriber))
        .expect("failed to spawn audio chunk forwarder thread")
}

/// Reads throttled RMS readings from `rx` and forwards sanitized [`AudioLevelEvent`] values to `sink`.
pub fn forward_audio_levels(rx: Receiver<f32>, sink: &dyn EventSink) {
    while let Ok(raw) = rx.recv() {
        let rms = if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        };
        sink.emit_audio_level(AudioLevelEvent { rms });
    }
}

/// Spawns a background thread forwarding throttled `wk_audio::Recorder` RMS levels to `sink`.
pub fn spawn_audio_level_forwarder(rx: Receiver<f32>, sink: Arc<dyn EventSink>) -> JoinHandle<()> {
    thread::Builder::new()
        .name("wk-audio-level-forwarder".to_string())
        .spawn(move || forward_audio_levels(rx, sink.as_ref()))
        .expect("failed to spawn audio level forwarder thread")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;

    use super::*;
    use crate::state::{AudioLevelEvent, EngineStatus, TranscriptEvent};

    struct FakeCapture {
        start_calls: AtomicUsize,
        stop_calls: AtomicUsize,
        cancel_calls: AtomicUsize,
        fail_start: Option<String>,
        fail_stop: Option<String>,
        fail_cancel: Option<String>,
    }

    impl FakeCapture {
        fn new() -> Self {
            Self {
                start_calls: AtomicUsize::new(0),
                stop_calls: AtomicUsize::new(0),
                cancel_calls: AtomicUsize::new(0),
                fail_start: None,
                fail_stop: None,
                fail_cancel: None,
            }
        }
    }

    impl AudioCapture for FakeCapture {
        fn start(&self) -> Result<(), String> {
            self.start_calls.fetch_add(1, Ordering::SeqCst);
            if let Some(err) = &self.fail_start {
                return Err(err.clone());
            }
            Ok(())
        }

        fn stop(&self) -> Result<(), String> {
            self.stop_calls.fetch_add(1, Ordering::SeqCst);
            if let Some(err) = &self.fail_stop {
                return Err(err.clone());
            }
            Ok(())
        }

        fn cancel(&self) -> Result<(), String> {
            self.cancel_calls.fetch_add(1, Ordering::SeqCst);
            if let Some(err) = &self.fail_cancel {
                return Err(err.clone());
            }
            Ok(())
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    struct RecordedChunkCall {
        id: u64,
        samples: Vec<f32>,
        sample_rate: u32,
        is_final: bool,
    }

    struct FakeTranscriber {
        ready: AtomicBool,
        calls: Mutex<Vec<RecordedChunkCall>>,
    }

    impl FakeTranscriber {
        fn new(ready: bool) -> Self {
            Self {
                ready: AtomicBool::new(ready),
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl ChunkTranscriber for FakeTranscriber {
        fn is_ready(&self) -> bool {
            self.ready.load(Ordering::SeqCst)
        }

        fn transcribe_chunk(
            &self,
            id: u64,
            samples: &[f32],
            sample_rate: u32,
            is_final: bool,
        ) -> Result<(), SidecarError> {
            if !self.is_ready() {
                return Err(SidecarError::NotReady);
            }
            self.calls.lock().unwrap().push(RecordedChunkCall {
                id,
                samples: samples.to_vec(),
                sample_rate,
                is_final,
            });
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeSink {
        recording_events: Mutex<Vec<RecordingEvent>>,
        cancelled_count: AtomicUsize,
        hotkey_errors: Mutex<Vec<HotkeyErrorEvent>>,
        audio_levels: Mutex<Vec<AudioLevelEvent>>,
    }

    impl EventSink for FakeSink {
        fn emit_status(&self, _status: EngineStatus) {}
        fn emit_transcript(&self, _event: TranscriptEvent) {}
        fn emit_recording(&self, event: RecordingEvent) {
            self.recording_events.lock().unwrap().push(event);
        }
        fn emit_recording_cancelled(&self) {
            self.cancelled_count.fetch_add(1, Ordering::SeqCst);
        }
        fn emit_hotkey_error(&self, event: HotkeyErrorEvent) {
            self.hotkey_errors.lock().unwrap().push(event);
        }
        fn emit_audio_level(&self, event: AudioLevelEvent) {
            self.audio_levels.lock().unwrap().push(event);
        }
        fn log_stderr(&self, _line: &str) {}
    }

    #[test]
    fn recording_start_rejected_when_engine_not_ready() {
        let capture = FakeCapture::new();
        let engine = FakeTranscriber::new(false);
        let sink = FakeSink::default();
        let gate = UtteranceGate::new();

        let err = start_recording(&capture, &engine, &sink, &gate)
            .expect_err("recording_start must fail when engine is not ready");
        assert!(
            err.to_lowercase().contains("not ready"),
            "unexpected error message: {err}"
        );
        assert_eq!(capture.start_calls.load(Ordering::SeqCst), 0);
        assert!(sink.recording_events.lock().unwrap().is_empty());
    }

    #[test]
    fn recording_start_and_stop_when_ready_emits_active_events() {
        let capture = FakeCapture::new();
        let engine = FakeTranscriber::new(true);
        let sink = FakeSink::default();
        let gate = UtteranceGate::new();

        start_recording(&capture, &engine, &sink, &gate).expect("start_recording should succeed");
        stop_recording(&capture, &sink).expect("stop_recording should succeed");

        assert_eq!(capture.start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(capture.stop_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *sink.recording_events.lock().unwrap(),
            vec![
                RecordingEvent::started(RecordingMode::Ptt, 1),
                RecordingEvent::stopped(),
            ]
        );
    }

    #[test]
    fn recording_start_does_not_emit_event_if_recorder_start_fails() {
        let mut capture = FakeCapture::new();
        capture.fail_start = Some("no input device".to_string());
        let engine = FakeTranscriber::new(true);
        let sink = FakeSink::default();
        let gate = UtteranceGate::new();

        let err = start_recording(&capture, &engine, &sink, &gate)
            .expect_err("start_recording should propagate capture failure");
        assert!(err.contains("no input device"));
        assert!(sink.recording_events.lock().unwrap().is_empty());
    }

    #[test]
    fn forwarder_sends_each_chunk_with_seq_16khz_and_is_final() {
        let (tx, rx) = crossbeam_channel::bounded(8);
        tx.send(AudioChunk {
            epoch: 0,
            seq: 0,
            samples: vec![0.1, 0.2],
            is_final: false,
        })
        .unwrap();
        tx.send(AudioChunk {
            epoch: 0,
            seq: 1,
            samples: vec![-0.3, 0.4, 0.5],
            is_final: false,
        })
        .unwrap();
        tx.send(AudioChunk {
            epoch: 0,
            seq: 2,
            samples: vec![0.6],
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let transcriber = FakeTranscriber::new(true);
        forward_chunks(rx, &transcriber);

        let calls = transcriber.calls.lock().unwrap();
        assert_eq!(
            *calls,
            vec![
                RecordedChunkCall {
                    id: 0,
                    samples: vec![0.1, 0.2],
                    sample_rate: TARGET_SAMPLE_RATE,
                    is_final: false,
                },
                RecordedChunkCall {
                    id: 1,
                    samples: vec![-0.3, 0.4, 0.5],
                    sample_rate: TARGET_SAMPLE_RATE,
                    is_final: false,
                },
                RecordedChunkCall {
                    id: 2,
                    samples: vec![0.6],
                    sample_rate: TARGET_SAMPLE_RATE,
                    is_final: true,
                },
            ]
        );
    }

    #[test]
    fn cancel_recording_calls_capture_cancel_emits_inactive_and_cancelled_and_invalidates_epoch() {
        let capture = FakeCapture::new();
        let engine = FakeTranscriber::new(true);
        let sink = FakeSink::default();
        let gate = UtteranceGate::new();

        start_recording(&capture, &engine, &sink, &gate).unwrap();
        let prior_id = gate.stamp_chunk_id(3);

        cancel_recording(&capture, &sink, &gate).expect("cancel_recording should succeed");

        assert_eq!(capture.cancel_calls.load(Ordering::SeqCst), 1);
        assert_eq!(capture.stop_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            *sink.recording_events.lock().unwrap(),
            vec![
                RecordingEvent::started(RecordingMode::Ptt, 1),
                RecordingEvent::stopped(),
            ]
        );
        assert_eq!(sink.cancelled_count.load(Ordering::SeqCst), 1);
        assert!(gate.is_cancelled(prior_id));
        let next_id = gate.stamp_chunk_id(0);
        assert!(!gate.is_cancelled(next_id));
    }

    #[test]
    fn forwarder_uses_chunk_production_epoch_and_drops_chunk_received_before_cancel() {
        let gate = UtteranceGate::new();
        let e1 = gate.begin_utterance();
        let e2 = gate.begin_utterance();

        let (tx, rx) = crossbeam_channel::bounded(8);
        // Simulate an earlier already-stopped utterance chunk and an in-flight chunk from e2.
        tx.send(AudioChunk {
            epoch: e1,
            seq: 0,
            samples: vec![0.1, 0.2],
            is_final: true,
        })
        .unwrap();
        tx.send(AudioChunk {
            epoch: e2,
            seq: 0,
            samples: vec![0.3, 0.4],
            is_final: false,
        })
        .unwrap();
        drop(tx);

        // Cancel e2 before the forwarder stamps/processes the queued chunks.
        gate.cancel_current();

        let transcriber = FakeTranscriber::new(true);
        forward_chunks_with_gate(rx, &transcriber, &gate);

        let calls = transcriber.calls.lock().unwrap();
        assert_eq!(
            *calls,
            vec![RecordedChunkCall {
                id: UtteranceGate::encode_chunk_id(e1, 0),
                samples: vec![0.1, 0.2],
                sample_rate: TARGET_SAMPLE_RATE,
                is_final: true,
            }]
        );
    }

    #[test]
    fn cancel_recording_failure_emits_inactive_and_hotkey_error_and_falls_back_to_stop() {
        let mut capture = FakeCapture::new();
        capture.fail_cancel = Some("audio worker timeout".to_string());
        let engine = FakeTranscriber::new(true);
        let sink = FakeSink::default();
        let gate = UtteranceGate::new();

        start_recording(&capture, &engine, &sink, &gate).unwrap();
        let active_id = gate.stamp_chunk_id(0);

        let err = cancel_recording(&capture, &sink, &gate)
            .expect_err("cancel_recording should return error when recorder.cancel() fails");
        assert!(err.contains("audio worker timeout"), "err: {err}");
        assert_eq!(capture.cancel_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            capture.stop_calls.load(Ordering::SeqCst),
            1,
            "fallback stop() must be called when cancel() fails"
        );
        assert_eq!(
            *sink.recording_events.lock().unwrap(),
            vec![
                RecordingEvent::started(RecordingMode::Ptt, 1),
                RecordingEvent::stopped(),
            ]
        );
        assert_eq!(sink.cancelled_count.load(Ordering::SeqCst), 0);

        let errors = sink.hotkey_errors.lock().unwrap();
        assert_eq!(errors.len(), 1);
        assert!(
            errors[0].message.contains("audio worker timeout"),
            "hotkey error: {:?}",
            errors[0]
        );
        assert!(
            gate.is_cancelled(active_id),
            "active epoch must stay cancelled so any chunk flushed by fallback stop() is dropped"
        );
    }

    #[test]
    fn cancel_recording_when_both_cancel_and_fallback_stop_fail_includes_both_reasons() {
        let mut capture = FakeCapture::new();
        capture.fail_cancel = Some("cancel channel closed".to_string());
        capture.fail_stop = Some("stop channel closed".to_string());
        let engine = FakeTranscriber::new(true);
        let sink = FakeSink::default();
        let gate = UtteranceGate::new();

        start_recording(&capture, &engine, &sink, &gate).unwrap();

        let err = cancel_recording(&capture, &sink, &gate)
            .expect_err("cancel_recording should return error when both cancel and stop fail");
        assert!(err.contains("cancel channel closed"), "err: {err}");
        assert!(err.contains("stop channel closed"), "err: {err}");
        assert_eq!(capture.cancel_calls.load(Ordering::SeqCst), 1);
        assert_eq!(capture.stop_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *sink.recording_events.lock().unwrap(),
            vec![
                RecordingEvent::started(RecordingMode::Ptt, 1),
                RecordingEvent::stopped(),
            ]
        );

        let errors = sink.hotkey_errors.lock().unwrap();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("cancel channel closed"));
        assert!(errors[0].message.contains("stop channel closed"));
    }

    #[test]
    fn audio_level_forwarder_emits_sanitized_rms_events() {
        let (tx, rx) = crossbeam_channel::bounded(8);
        for &v in &[0.0_f32, 0.25, 1.5, -0.2, f32::NAN, f32::INFINITY] {
            tx.send(v).unwrap();
        }
        drop(tx);

        let sink = FakeSink::default();
        forward_audio_levels(rx, &sink);

        let levels: Vec<f32> = sink
            .audio_levels
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.rms)
            .collect();
        assert_eq!(levels, vec![0.0, 0.25, 1.0, 0.0, 0.0, 0.0]);
    }

    fn test_sine_wave(duration_ms: u32, amplitude: f32) -> Vec<f32> {
        let count = ((u64::from(TARGET_SAMPLE_RATE) * u64::from(duration_ms)) / 1000) as usize;
        (0..count)
            .map(|i| {
                let t = i as f32 / TARGET_SAMPLE_RATE as f32;
                amplitude * (std::f32::consts::TAU * 440.0 * t).sin()
            })
            .collect()
    }

    #[test]
    fn empty_short_and_silent_utterances_bypass_sidecar_and_close_pipeline_cleanly() {
        use std::time::Duration;
        use tempfile::TempDir;
        use wk_audio::{AudioChunker, ChunkerConfig};
        use crate::history::HistoryStore;
        use crate::injection::{
            run_injection_loop_with_outcomes, Clipboard, Clock, InjectionError, PasteKeys,
        };
        use crate::overlay::{OverlayClock, OverlayState, OverlayStateMachine};
        use crate::sounds::{CueOutput, SoundController, SoundCue};

        struct RecordingPaste(Vec<String>, Arc<Mutex<Option<String>>>);
        impl PasteKeys for RecordingPaste {
            fn send_paste(&mut self) -> Result<(), InjectionError> {
                if let Some(t) = self.1.lock().unwrap().clone() {
                    self.0.push(t);
                }
                Ok(())
            }
        }
        struct FakeClock(Duration);
        impl Clock for FakeClock {
            fn now_monotonic(&self) -> Duration {
                self.0
            }
            fn sleep(&mut self, d: Duration) {
                self.0 += d;
            }
        }
        struct FixedOverlayClock;
        impl OverlayClock for FixedOverlayClock {
            fn now(&self) -> Duration {
                Duration::ZERO
            }
        }
        #[derive(Clone, Default)]
        struct VecCueOutput(Arc<Mutex<Vec<SoundCue>>>);
        impl CueOutput for VecCueOutput {
            fn play(&mut self, cue: SoundCue) {
                self.0.lock().unwrap().push(cue);
            }
        }

        let cases: Vec<(&str, Vec<f32>)> = vec![
            ("empty", Vec::new()),
            ("short_100ms", test_sine_wave(100, 0.25)),
            ("silent_1s", vec![0.001_f32; TARGET_SAMPLE_RATE as usize]),
        ];

        for (label, samples) in cases {
            let gate = UtteranceGate::new();
            let epoch = gate.begin_utterance();
            let mut chunker = AudioChunker::with_epoch(ChunkerConfig::default(), epoch);
            let mut chunks = chunker.push_samples(&samples);
            chunks.push(chunker.flush_final());

            let (chunk_tx, chunk_rx) = crossbeam_channel::unbounded();
            for chunk in chunks {
                chunk_tx.send(chunk).unwrap();
            }
            drop(chunk_tx);

            let (transcript_tx, transcript_rx) = crossbeam_channel::unbounded();
            struct TranscriptForwardSink {
                tx: crossbeam_channel::Sender<TranscriptEvent>,
            }
            impl EventSink for TranscriptForwardSink {
                fn emit_status(&self, _: EngineStatus) {}
                fn emit_transcript(&self, ev: TranscriptEvent) {
                    let _ = self.tx.send(ev);
                }
                fn emit_recording(&self, _: RecordingEvent) {}
                fn log_stderr(&self, _: &str) {}
            }

            let transcriber = FakeTranscriber::new(true);
            let sink = TranscriptForwardSink { tx: transcript_tx };
            let limits = TranscriptionLimits::new(0.3, 600.0);

            forward_chunks_with_policy(chunk_rx, &transcriber, &gate, &sink, &limits);
            drop(sink);

            assert!(
                transcriber.calls.lock().unwrap().is_empty(),
                "{label}: sidecar must not be called"
            );

            let emitted: Vec<TranscriptEvent> = transcript_rx.try_iter().collect();
            assert_eq!(emitted.len(), 1, "{label}: must emit one final transcript");
            assert!(emitted[0].is_final, "{label}");
            assert!(emitted[0].text.is_empty(), "{label}");

            let mut overlay_sm = OverlayStateMachine::with_clock(FixedOverlayClock);
            overlay_sm.on_recording_start(RecordingMode::Ptt, Some(epoch));
            overlay_sm.on_recording_stop(false);

            let history_dir = TempDir::new().unwrap();
            let history = HistoryStore::new(history_dir.path());
            let output = VecCueOutput::default();
            let sounds = SoundController::with_outputs(true, vec![output.clone()]);

            let (inj_tx, inj_rx) = crossbeam_channel::unbounded();
            inj_tx.send(emitted[0].clone()).unwrap();
            drop(inj_tx);

            let snap = Arc::new(Mutex::new(Some("keep".to_string())));
            struct SnapClipboard(Arc<Mutex<Option<String>>>);
            impl Clipboard for SnapClipboard {
                fn get_text(&mut self) -> Option<String> {
                    self.0.lock().unwrap().clone()
                }
                fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                    *self.0.lock().unwrap() = Some(text.to_string());
                    Ok(())
                }
            }
            let mut clipboard = SnapClipboard(Arc::clone(&snap));
            let mut paste = RecordingPaste(Vec::new(), Arc::clone(&snap));
            let mut clock = FakeClock(Duration::ZERO);

            run_injection_loop_with_outcomes(
                inj_rx,
                &mut clipboard,
                &mut paste,
                &mut clock,
                &gate,
                |outcome| {
                    overlay_sm.on_transcript(outcome.id, true, false);
                    if outcome.injected && !outcome.text.is_empty() {
                        sounds.on_utterance_done();
                        let _ = history.add_entry(&outcome.text);
                    }
                },
            );
            drop(sounds);

            assert_eq!(overlay_sm.state(), OverlayState::Hidden, "{label}");
            assert!(paste.0.is_empty(), "{label}: must not paste");
            assert!(history.get_entries(None).is_empty(), "{label}: must not write history");
            assert!(output.0.lock().unwrap().is_empty(), "{label}: must not play done sound");
        }
    }

    #[test]
    fn multipart_with_silent_tail_sends_empty_fifo_barrier_to_sidecar() {
        let gate = UtteranceGate::new();
        let epoch = gate.begin_utterance();
        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(AudioChunk {
            epoch,
            seq: 0,
            samples: test_sine_wave(26_000, 0.25),
            is_final: false,
        })
        .unwrap();
        tx.send(AudioChunk {
            epoch,
            seq: 1,
            samples: vec![0.001_f32; 1_600],
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let transcriber = FakeTranscriber::new(true);
        let sink = FakeSink::default();
        let limits = TranscriptionLimits::new(0.3, 600.0);
        forward_chunks_with_policy(rx, &transcriber, &gate, &sink, &limits);

        let calls = transcriber.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert!(!calls[0].is_final);
        assert!(!calls[0].samples.is_empty());
        assert!(calls[1].is_final);
        assert!(calls[1].samples.is_empty(), "trailing silent part must use empty FIFO barrier");
    }

    #[test]
    fn l15_regression_1500ms_pause_in_6s_dictation_produces_one_request_and_one_paste() {
        use std::time::Duration;
        use tempfile::TempDir;
        use wk_audio::{AudioChunker, ChunkerConfig};
        use crate::history::HistoryStore;
        use crate::injection::{
            run_injection_loop_with_outcomes, Clipboard, Clock, InjectionError, PasteKeys,
        };
        use crate::sounds::{CueOutput, SoundController, SoundCue};

        let gate = UtteranceGate::new();
        let epoch = gate.begin_utterance();
        let mut chunker = AudioChunker::with_epoch(ChunkerConfig::default(), epoch);

        let mut chunks = Vec::new();
        chunks.extend(chunker.push_samples(&test_sine_wave(2_000, 0.25)));
        chunks.extend(chunker.push_samples(&vec![0.0_f32; (1_500 * TARGET_SAMPLE_RATE as usize) / 1000]));
        chunks.extend(chunker.push_samples(&test_sine_wave(2_500, 0.25)));
        chunks.push(chunker.flush_final());

        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].is_final);

        let (chunk_tx, chunk_rx) = crossbeam_channel::unbounded();
        chunk_tx.send(chunks.pop().unwrap()).unwrap();
        drop(chunk_tx);

        let transcriber = FakeTranscriber::new(true);
        let sink = FakeSink::default();
        let limits = TranscriptionLimits::new(0.3, 600.0);
        forward_chunks_with_policy(chunk_rx, &transcriber, &gate, &sink, &limits);

        let calls = transcriber.calls.lock().unwrap();
        assert_eq!(calls.len(), 1, "expected exactly ONE transcription request");
        assert!(calls[0].is_final);

        let (inj_tx, inj_rx) = crossbeam_channel::unbounded();
        inj_tx
            .send(TranscriptEvent {
                id: calls[0].id,
                text: "Hola mundo".to_string(),
                inference_ms: 20,
                is_final: true,
            })
            .unwrap();
        drop(inj_tx);

        let snap = Arc::new(Mutex::new(Some("prev".to_string())));
        struct SnapClipboard(Arc<Mutex<Option<String>>>);
        impl Clipboard for SnapClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.0.lock().unwrap().clone()
            }
            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                *self.0.lock().unwrap() = Some(text.to_string());
                Ok(())
            }
        }
        struct RecordingPaste(Vec<String>, Arc<Mutex<Option<String>>>);
        impl PasteKeys for RecordingPaste {
            fn send_paste(&mut self) -> Result<(), InjectionError> {
                if let Some(t) = self.1.lock().unwrap().clone() {
                    self.0.push(t);
                }
                Ok(())
            }
        }
        struct FakeClock(Duration);
        impl Clock for FakeClock {
            fn now_monotonic(&self) -> Duration {
                self.0
            }
            fn sleep(&mut self, d: Duration) {
                self.0 += d;
            }
        }
        #[derive(Clone, Default)]
        struct VecCueOutput(Arc<Mutex<Vec<SoundCue>>>);
        impl CueOutput for VecCueOutput {
            fn play(&mut self, cue: SoundCue) {
                self.0.lock().unwrap().push(cue);
            }
        }

        let history_dir = TempDir::new().unwrap();
        let history = HistoryStore::new(history_dir.path());
        let output = VecCueOutput::default();
        let sounds = SoundController::with_outputs(true, vec![output.clone()]);
        let mut clipboard = SnapClipboard(Arc::clone(&snap));
        let mut paste = RecordingPaste(Vec::new(), Arc::clone(&snap));
        let mut clock = FakeClock(Duration::ZERO);

        run_injection_loop_with_outcomes(
            inj_rx,
            &mut clipboard,
            &mut paste,
            &mut clock,
            &gate,
            |outcome| {
                if outcome.injected && !outcome.text.is_empty() {
                    sounds.on_utterance_done();
                    let _ = history.add_entry(&outcome.text);
                }
            },
        );
        drop(sounds);

        assert_eq!(paste.0, vec!["Hola mundo"]);
        assert_eq!(history.get_entries(None).len(), 1);
        assert_eq!(*output.0.lock().unwrap(), vec![SoundCue::Done]);
    }

    #[test]
    fn max_duration_timer_fires_disarms_rearms_and_ignores_non_positive() {
        use std::sync::Condvar;
        use std::time::Duration;

        let pair = Arc::new((Mutex::new(Vec::<u64>::new()), Condvar::new()));
        let pair_cb = Arc::clone(&pair);
        let timer = MaxDurationTimer::spawn(move |epoch| {
            let mut guard = pair_cb.0.lock().unwrap();
            guard.push(epoch);
            pair_cb.1.notify_all();
        });

        // Disarming before deadline prevents firing.
        timer.arm(1, 0.08);
        timer.disarm();
        std::thread::sleep(Duration::from_millis(120));
        assert!(pair.0.lock().unwrap().is_empty());

        // Re-arming replaces previous epoch.
        timer.arm(2, 0.08);
        timer.arm(3, 0.08);
        {
            let mut guard = pair.0.lock().unwrap();
            while guard.is_empty() {
                let (next, res) = pair.1.wait_timeout(guard, Duration::from_secs(2)).unwrap();
                guard = next;
                assert!(!res.timed_out(), "timed out waiting for max duration callback");
            }
            std::thread::sleep(Duration::from_millis(120));
            assert_eq!(*guard, vec![3]);
        }

        // Non-positive max_duration does not arm.
        timer.arm(4, 0.0);
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(*pair.0.lock().unwrap(), vec![3]);
    }
}
