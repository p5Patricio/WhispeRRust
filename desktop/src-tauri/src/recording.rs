//! Audio capture to inference sidecar wiring and recording lifecycle commands.

use std::thread::{self, JoinHandle};

use crossbeam_channel::Receiver;
use wk_audio::{AudioChunk, Recorder, TARGET_SAMPLE_RATE};

use crate::injection::UtteranceGate;
use crate::sidecar::{EventSink, SidecarError, SidecarManager, SidecarTranscriber};
use crate::state::RecordingEvent;

/// Abstraction over microphone capture so command handlers can be unit tested without hardware.
pub trait AudioCapture: Send + Sync {
    fn start(&self) -> Result<(), String>;
    fn stop(&self) -> Result<(), String>;
    fn cancel(&self) -> Result<(), String> {
        self.stop()
    }
}

impl AudioCapture for Recorder {
    fn start(&self) -> Result<(), String> {
        Recorder::start(self).map_err(|e| e.to_string())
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

/// Starts microphone capture only when the inference engine is `Ready`, emitting `{ active: true }`.
pub fn start_recording(
    recorder: &impl AudioCapture,
    engine: &impl ChunkTranscriber,
    sink: &dyn EventSink,
) -> Result<(), String> {
    if !engine.is_ready() {
        return Err("Cannot start recording: inference engine is not ready.".to_string());
    }
    recorder.start()?;
    sink.emit_recording(RecordingEvent { active: true });
    Ok(())
}

/// Stops microphone capture (flushing any final audio chunk) and emits `{ active: false }`.
pub fn stop_recording(recorder: &impl AudioCapture, sink: &dyn EventSink) -> Result<(), String> {
    recorder.stop()?;
    sink.emit_recording(RecordingEvent { active: false });
    Ok(())
}

/// Stops capture without flushing the final chunk, cancels pending utterance transcripts, and emits cancel events.
pub fn cancel_recording(
    recorder: &impl AudioCapture,
    sink: &dyn EventSink,
    gate: &UtteranceGate,
) -> Result<(), String> {
    gate.cancel_current();
    recorder.cancel()?;
    // Advance again after capture stops so any chunk concurrently popped by the forwarder is dropped.
    gate.cancel_current();
    sink.emit_recording(RecordingEvent { active: false });
    sink.emit_recording_cancelled();
    Ok(())
}

/// Reads chunks from `rx` and forwards each chunk at 16 kHz, skipping chunks from cancelled epochs.
pub fn forward_chunks_with_gate<T: ChunkTranscriber + ?Sized>(
    rx: Receiver<AudioChunk>,
    transcriber: &T,
    gate: &UtteranceGate,
) {
    while let Ok(chunk) = rx.recv() {
        let id = gate.stamp_chunk_id(chunk.seq);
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;

    use super::*;
    use crate::state::{EngineStatus, TranscriptEvent};

    struct FakeCapture {
        start_calls: AtomicUsize,
        stop_calls: AtomicUsize,
        cancel_calls: AtomicUsize,
        fail_start: Option<String>,
        fail_stop: Option<String>,
    }

    impl FakeCapture {
        fn new() -> Self {
            Self {
                start_calls: AtomicUsize::new(0),
                stop_calls: AtomicUsize::new(0),
                cancel_calls: AtomicUsize::new(0),
                fail_start: None,
                fail_stop: None,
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
        fn log_stderr(&self, _line: &str) {}
    }

    #[test]
    fn recording_start_rejected_when_engine_not_ready() {
        let capture = FakeCapture::new();
        let engine = FakeTranscriber::new(false);
        let sink = FakeSink::default();

        let err = start_recording(&capture, &engine, &sink)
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

        start_recording(&capture, &engine, &sink).expect("start_recording should succeed");
        stop_recording(&capture, &sink).expect("stop_recording should succeed");

        assert_eq!(capture.start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(capture.stop_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *sink.recording_events.lock().unwrap(),
            vec![
                RecordingEvent { active: true },
                RecordingEvent { active: false },
            ]
        );
    }

    #[test]
    fn recording_start_does_not_emit_event_if_recorder_start_fails() {
        let mut capture = FakeCapture::new();
        capture.fail_start = Some("no input device".to_string());
        let engine = FakeTranscriber::new(true);
        let sink = FakeSink::default();

        let err = start_recording(&capture, &engine, &sink)
            .expect_err("start_recording should propagate capture failure");
        assert!(err.contains("no input device"));
        assert!(sink.recording_events.lock().unwrap().is_empty());
    }

    #[test]
    fn forwarder_sends_each_chunk_with_seq_16khz_and_is_final() {
        let (tx, rx) = crossbeam_channel::bounded(8);
        tx.send(AudioChunk {
            seq: 0,
            samples: vec![0.1, 0.2],
            is_final: false,
        })
        .unwrap();
        tx.send(AudioChunk {
            seq: 1,
            samples: vec![-0.3, 0.4, 0.5],
            is_final: false,
        })
        .unwrap();
        tx.send(AudioChunk {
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

        start_recording(&capture, &engine, &sink).unwrap();
        let prior_id = gate.stamp_chunk_id(3);

        cancel_recording(&capture, &sink, &gate).expect("cancel_recording should succeed");

        assert_eq!(capture.cancel_calls.load(Ordering::SeqCst), 1);
        assert_eq!(capture.stop_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            *sink.recording_events.lock().unwrap(),
            vec![
                RecordingEvent { active: true },
                RecordingEvent { active: false },
            ]
        );
        assert_eq!(sink.cancelled_count.load(Ordering::SeqCst), 1);
        assert!(gate.is_cancelled(prior_id));
        let next_id = gate.stamp_chunk_id(0);
        assert!(!gate.is_cancelled(next_id));
    }
}
