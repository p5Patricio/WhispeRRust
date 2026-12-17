//! Generated notification beeps on a dedicated non-blocking `"wk-sounds"` worker thread.

use std::sync::Mutex;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{bounded, Sender};

use crate::injection::UtteranceGate;
use crate::state::{EngineStatus, RecordingEvent};

/// Maximum number of queued sound cues allowed before new requests are dropped.
pub const MAX_PENDING_SOUNDS: usize = 4;

/// A single synthesized tone specification (`freq_hz` for `duration_ms`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone {
    pub freq_hz: u32,
    pub duration_ms: u32,
}

/// Logical notification sound cues triggered by application events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    Start,
    Stop,
    Ready,
    Done,
    Error,
}

const START_TONES: &[Tone] = &[Tone {
    freq_hz: 1200,
    duration_ms: 100,
}];
const STOP_TONES: &[Tone] = &[Tone {
    freq_hz: 800,
    duration_ms: 100,
}];
const READY_TONES: &[Tone] = &[
    Tone {
        freq_hz: 1000,
        duration_ms: 80,
    },
    Tone {
        freq_hz: 1200,
        duration_ms: 80,
    },
];
const DONE_TONES: &[Tone] = &[Tone {
    freq_hz: 1400,
    duration_ms: 60,
}];
const ERROR_TONES: &[Tone] = &[Tone {
    freq_hz: 400,
    duration_ms: 300,
}];

/// Returns the tone sequence for a given [`SoundCue`].
pub fn tones_for(cue: SoundCue) -> &'static [Tone] {
    match cue {
        SoundCue::Start => START_TONES,
        SoundCue::Stop => STOP_TONES,
        SoundCue::Ready => READY_TONES,
        SoundCue::Done => DONE_TONES,
        SoundCue::Error => ERROR_TONES,
    }
}

/// Platform audio beep abstraction for unit testing without hardware output.
pub trait Beeper: Send + 'static {
    fn beep(&mut self, freq_hz: u32, duration_ms: u32);
}

/// Windows notification beeper using Win32 `Beep(freq, ms)`.
#[cfg(windows)]
#[derive(Default)]
pub struct WindowsBeeper;

#[cfg(windows)]
impl Beeper for WindowsBeeper {
    fn beep(&mut self, freq_hz: u32, duration_ms: u32) {
        // SAFETY: `Beep` is a stateless kernel32 audio call taking plain integer parameters.
        if let Err(err) =
            unsafe { windows::Win32::System::Diagnostics::Debug::Beep(freq_hz, duration_ms) }
        {
            eprintln!(
                "[whisperkey] failed to play notification beep ({freq_hz} Hz, {duration_ms} ms): {err}"
            );
        }
    }
}

/// No-op beeper for non-Windows targets.
#[cfg(not(windows))]
#[derive(Default)]
pub struct NoopBeeper;

#[cfg(not(windows))]
impl Beeper for NoopBeeper {
    fn beep(&mut self, _freq_hz: u32, _duration_ms: u32) {}
}

/// Non-blocking sound player backed by a dedicated `"wk-sounds"` worker thread.
///
/// Note: `audio.notification_sounds` is read from the managed configuration at startup;
/// changing it requires restarting the application (matching hotkey configuration).
pub struct SoundPlayer {
    enabled: bool,
    tx: Option<Sender<SoundCue>>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl SoundPlayer {
    /// Creates a [`SoundPlayer`] using the platform's native beeper.
    pub fn new(enabled: bool) -> Self {
        #[cfg(windows)]
        {
            Self::with_beeper(enabled, WindowsBeeper)
        }
        #[cfg(not(windows))]
        {
            Self::with_beeper(enabled, NoopBeeper)
        }
    }

    /// Creates a [`SoundPlayer`] backed by a custom [`Beeper`] implementation.
    pub fn with_beeper<B: Beeper>(enabled: bool, mut beeper: B) -> Self {
        if !enabled {
            return Self {
                enabled: false,
                tx: None,
                handle: Mutex::new(None),
            };
        }

        let (tx, rx) = bounded::<SoundCue>(MAX_PENDING_SOUNDS);
        let handle = thread::Builder::new()
            .name("wk-sounds".to_string())
            .spawn(move || {
                while let Ok(cue) = rx.recv() {
                    for tone in tones_for(cue) {
                        beeper.beep(tone.freq_hz, tone.duration_ms);
                    }
                }
            })
            .expect("failed to spawn sounds worker thread");

        Self {
            enabled: true,
            tx: Some(tx),
            handle: Mutex::new(Some(handle)),
        }
    }

    /// Returns whether notification sounds are enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Attempts to enqueue a [`SoundCue`] without blocking. Returns `false` if disabled or full.
    pub fn try_play(&self, cue: SoundCue) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        tx.try_send(cue).is_ok()
    }

    /// Enqueues a [`SoundCue`] without blocking, dropping it if disabled or if the queue is full.
    pub fn play(&self, cue: SoundCue) {
        let _ = self.try_play(cue);
    }
}

impl Drop for SoundPlayer {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Ok(mut guard) = self.handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Maps engine, recording, injection, and error events to notification sounds with transition gating.
pub struct SoundController {
    player: SoundPlayer,
    last_status: Mutex<Option<String>>,
}

impl SoundController {
    /// Creates a [`SoundController`] using the platform's native beeper.
    pub fn new(enabled: bool) -> Self {
        Self {
            player: SoundPlayer::new(enabled),
            last_status: Mutex::new(None),
        }
    }

    /// Creates a [`SoundController`] backed by a custom [`Beeper`].
    pub fn with_beeper<B: Beeper>(enabled: bool, beeper: B) -> Self {
        Self {
            player: SoundPlayer::with_beeper(enabled, beeper),
            last_status: Mutex::new(None),
        }
    }

    /// Returns whether notification sounds are enabled.
    pub fn is_enabled(&self) -> bool {
        self.player.is_enabled()
    }

    /// Plays `Ready` or `Error` only when `status.state` transitions into `"ready"` or `"error"`.
    pub fn on_status(&self, status: &EngineStatus) {
        let changed = {
            let mut guard = self
                .last_status
                .lock()
                .expect("sound controller status mutex poisoned");
            if guard.as_deref() == Some(status.state.as_str()) {
                false
            } else {
                *guard = Some(status.state.clone());
                true
            }
        };
        if !changed {
            return;
        }
        match status.state.as_str() {
            "ready" => self.player.play(SoundCue::Ready),
            "error" => self.player.play(SoundCue::Error),
            _ => {}
        }
    }

    /// Plays `Start` when recording becomes active and `Stop` when recording stops.
    pub fn on_recording(&self, event: RecordingEvent) {
        if event.active {
            self.player.play(SoundCue::Start);
        } else {
            self.player.play(SoundCue::Stop);
        }
    }

    /// Explicit no-op on cancel: Python's `_cancel_recording` plays only `stop`, already emitted on `active = false`.
    pub fn on_recording_cancelled(&self) {}

    /// Plays `Done` when a non-cancelled utterance finishes injection.
    pub fn on_utterance_done(&self) {
        self.player.play(SoundCue::Done);
    }

    /// Plays `Error` when a hotkey rejection or error occurs.
    pub fn on_hotkey_error(&self) {
        self.player.play(SoundCue::Error);
    }

    /// Plays `Error` for a transcription failure belonging to a non-cancelled utterance.
    pub fn on_transcription_error(&self, chunk_id: u64, gate: &UtteranceGate) {
        if !gate.is_cancelled(chunk_id) {
            self.player.play(SoundCue::Error);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use crossbeam_channel::{bounded, unbounded};

    use super::*;
    use crate::injection::{
        run_injection_loop_with_callbacks, Clipboard, Clock, InjectionError, PasteKeys,
    };
    use crate::state::TranscriptEvent;

    type ToneLog = Arc<(Mutex<Vec<(u32, u32)>>, Condvar)>;

    #[derive(Clone, Default)]
    struct RecordingBeeper {
        inner: ToneLog,
    }

    impl RecordingBeeper {
        fn snapshot(&self) -> Vec<(u32, u32)> {
            self.inner.0.lock().unwrap().clone()
        }

        fn wait_for_len(&self, expected: usize) {
            let mut guard = self.inner.0.lock().unwrap();
            while guard.len() < expected {
                let (next, res) = self
                    .inner
                    .1
                    .wait_timeout(guard, Duration::from_secs(2))
                    .unwrap();
                guard = next;
                assert!(!res.timed_out(), "timed out waiting for {expected} tones");
            }
        }
    }

    impl Beeper for RecordingBeeper {
        fn beep(&mut self, freq_hz: u32, duration_ms: u32) {
            let mut guard = self.inner.0.lock().unwrap();
            guard.push((freq_hz, duration_ms));
            self.inner.1.notify_all();
        }
    }

    fn status(state: &str) -> EngineStatus {
        EngineStatus {
            state: state.to_string(),
            model: None,
            gpu: None,
            message: None,
            percent: None,
        }
    }

    #[test]
    fn each_trigger_maps_to_exact_tone_sequence() {
        let beeper = RecordingBeeper::default();
        let controller = SoundController::with_beeper(true, beeper.clone());
        let gate = UtteranceGate::new();
        let active_epoch = gate.begin_utterance();
        let active_id = UtteranceGate::encode_chunk_id(active_epoch, 0);

        controller.on_recording(RecordingEvent::started(
            crate::state::RecordingMode::Ptt,
            1,
        ));
        beeper.wait_for_len(1);
        controller.on_recording(RecordingEvent::stopped());
        beeper.wait_for_len(2);
        controller.on_status(&status("ready"));
        beeper.wait_for_len(4);
        controller.on_utterance_done();
        beeper.wait_for_len(5);
        controller.on_status(&status("error"));
        beeper.wait_for_len(6);
        controller.on_hotkey_error();
        beeper.wait_for_len(7);
        controller.on_transcription_error(active_id, &gate);
        beeper.wait_for_len(8);

        drop(controller);

        assert_eq!(
            beeper.snapshot(),
            vec![
                (1200, 100), // start
                (800, 100),  // stop
                (1000, 80),  // ready part 1
                (1200, 80),  // ready part 2
                (1400, 60),  // done
                (400, 300),  // engine status error
                (400, 300),  // hotkey reject/error
                (400, 300),  // transcription error
            ]
        );
    }

    #[test]
    fn cancel_plays_only_stop_without_extra_cancel_tone() {
        let beeper = RecordingBeeper::default();
        let controller = SoundController::with_beeper(true, beeper.clone());

        controller.on_recording(RecordingEvent::stopped());
        controller.on_recording_cancelled();
        drop(controller);

        assert_eq!(beeper.snapshot(), vec![(800, 100)]);
    }

    #[test]
    fn disabled_config_plays_nothing() {
        let beeper = RecordingBeeper::default();
        let controller = SoundController::with_beeper(false, beeper.clone());
        let gate = UtteranceGate::new();
        let active_id = UtteranceGate::encode_chunk_id(gate.begin_utterance(), 0);

        assert!(!controller.is_enabled());
        controller.on_recording(RecordingEvent::started(
            crate::state::RecordingMode::Ptt,
            1,
        ));
        controller.on_recording(RecordingEvent::stopped());
        controller.on_recording_cancelled();
        controller.on_status(&status("ready"));
        controller.on_utterance_done();
        controller.on_status(&status("error"));
        controller.on_hotkey_error();
        controller.on_transcription_error(active_id, &gate);
        drop(controller);

        assert!(beeper.snapshot().is_empty());
    }

    #[test]
    fn ready_and_error_fire_only_on_transitions() {
        let beeper = RecordingBeeper::default();
        let controller = SoundController::with_beeper(true, beeper.clone());

        controller.on_status(&status("stopped"));
        controller.on_status(&status("loading"));
        controller.on_status(&status("ready"));
        controller.on_status(&status("ready"));
        controller.on_status(&status("ready"));
        controller.on_status(&status("stopped"));
        controller.on_status(&status("loading"));
        controller.on_status(&status("ready"));

        controller.on_status(&status("error"));
        controller.on_status(&status("error"));
        controller.on_status(&status("loading"));
        controller.on_status(&status("error"));
        drop(controller);

        assert_eq!(
            beeper.snapshot(),
            vec![
                (1000, 80),
                (1200, 80),
                (1000, 80),
                (1200, 80),
                (400, 300),
                (400, 300),
            ]
        );
    }

    #[test]
    fn cancelled_utterance_transcription_error_plays_nothing() {
        let beeper = RecordingBeeper::default();
        let controller = SoundController::with_beeper(true, beeper.clone());
        let gate = UtteranceGate::new();

        let epoch = gate.begin_utterance();
        let chunk_id = UtteranceGate::encode_chunk_id(epoch, 0);
        gate.cancel_current();

        controller.on_transcription_error(chunk_id, &gate);
        drop(controller);

        assert!(beeper.snapshot().is_empty());
    }

    #[test]
    fn queue_bound_drops_requests_when_more_than_four_pending() {
        struct BlockingFirstBeeper {
            enter_tx: crossbeam_channel::Sender<()>,
            release_rx: crossbeam_channel::Receiver<()>,
            tones: Arc<Mutex<Vec<(u32, u32)>>>,
            first: bool,
        }

        impl Beeper for BlockingFirstBeeper {
            fn beep(&mut self, freq_hz: u32, duration_ms: u32) {
                self.tones.lock().unwrap().push((freq_hz, duration_ms));
                if self.first {
                    self.first = false;
                    let _ = self.enter_tx.send(());
                    let _ = self.release_rx.recv();
                }
            }
        }

        let (enter_tx, enter_rx) = bounded(1);
        let (release_tx, release_rx) = bounded(1);
        let tones = Arc::new(Mutex::new(Vec::new()));
        let beeper = BlockingFirstBeeper {
            enter_tx,
            release_rx,
            tones: Arc::clone(&tones),
            first: true,
        };

        let player = SoundPlayer::with_beeper(true, beeper);

        // Cue #1 enters the worker and blocks inside `beep`.
        assert!(player.try_play(SoundCue::Start));
        enter_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("worker should enter first beep");

        // Up to MAX_PENDING_SOUNDS (4) pending cues fit in the bounded channel.
        assert!(player.try_play(SoundCue::Stop));
        assert!(player.try_play(SoundCue::Done));
        assert!(player.try_play(SoundCue::Error));
        assert!(player.try_play(SoundCue::Start));

        // Additional cues beyond 4 pending are dropped immediately without blocking.
        assert!(!player.try_play(SoundCue::Ready));
        assert!(!player.try_play(SoundCue::Error));

        release_tx.send(()).unwrap();
        drop(player);

        assert_eq!(
            *tones.lock().unwrap(),
            vec![
                (1200, 100),
                (800, 100),
                (1400, 60),
                (400, 300),
                (1200, 100),
            ]
        );
    }

    #[test]
    fn cancelled_utterance_produces_no_done_sound_during_injection() {
        struct MemClipboard(Option<String>);
        impl Clipboard for MemClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.0.clone()
            }
            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                self.0 = Some(text.to_string());
                Ok(())
            }
        }
        struct NoopPaste;
        impl PasteKeys for NoopPaste {
            fn send_paste(&mut self) -> Result<(), InjectionError> {
                Ok(())
            }
        }
        struct InstantClock(Duration);
        impl Clock for InstantClock {
            fn now_monotonic(&self) -> Duration {
                self.0
            }
            fn sleep(&mut self, d: Duration) {
                self.0 += d;
            }
        }

        let beeper = RecordingBeeper::default();
        let controller = Arc::new(SoundController::with_beeper(true, beeper.clone()));
        let gate = UtteranceGate::new();

        let e1 = gate.begin_utterance();
        let id_e1 = UtteranceGate::encode_chunk_id(e1, 0);
        gate.cancel_current();

        let e2 = gate.begin_utterance();
        let id_e2 = UtteranceGate::encode_chunk_id(e2, 0);

        let (tx, rx) = unbounded();
        tx.send(TranscriptEvent {
            id: id_e1,
            text: "cancelled text".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: id_e2,
            text: "kept text".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let mut clipboard = MemClipboard(Some("keep".to_string()));
        let mut paste = NoopPaste;
        let mut clock = InstantClock(Duration::ZERO);
        let controller_cb = Arc::clone(&controller);

        run_injection_loop_with_callbacks(
            rx,
            &mut clipboard,
            &mut paste,
            &mut clock,
            &gate,
            move |_full_text| {
                controller_cb.on_utterance_done();
            },
        );

        drop(controller);
        assert_eq!(beeper.snapshot(), vec![(1400, 60)]);
    }
}
