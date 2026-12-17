//! Pure engine lifecycle state machine with zero I/O or OS dependencies.

use std::time::{Duration, Instant};

use serde::Serialize;

/// Default time window within which a second unexpected exit transitions to `Error`.
pub const DEFAULT_RESTART_WINDOW: Duration = Duration::from_secs(60);

/// Internal lifecycle state of the inference sidecar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineState {
    Stopped,
    Downloading { model: String, percent: u8 },
    Loading,
    Ready,
    Error(String),
}

/// Serializable payload emitted via the `engine-status` event and returned by `engine_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EngineStatus {
    pub state: String,
    pub model: Option<String>,
    pub gpu: Option<bool>,
    pub message: Option<String>,
    pub percent: Option<u8>,
}

/// Serializable payload emitted via the `model-download` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelDownloadEvent {
    pub model: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: u8,
}

/// Serializable payload emitted via the `transcript` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscriptEvent {
    pub id: u64,
    pub text: String,
    pub inference_ms: u64,
    pub is_final: bool,
}

/// Trigger mode for an active recording session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordingMode {
    #[default]
    Ptt,
    Toggle,
}

/// Serializable payload emitted via the `recording` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RecordingEvent {
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<RecordingMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epoch: Option<u64>,
}

impl RecordingEvent {
    /// Creates an active recording event with trigger mode and utterance epoch.
    pub fn started(mode: RecordingMode, epoch: u64) -> Self {
        Self {
            active: true,
            mode: Some(mode),
            epoch: Some(epoch),
        }
    }

    /// Creates an inactive recording event.
    pub fn stopped() -> Self {
        Self {
            active: false,
            mode: None,
            epoch: None,
        }
    }
}

/// Serializable payload emitted via the `hotkey-error` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HotkeyErrorEvent {
    pub message: String,
}

/// Serializable payload emitted via the `audio-level` event during active capture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct AudioLevelEvent {
    pub rms: f32,
}

/// Thread-safe store of non-fatal errors encountered during application setup.
#[derive(Debug, Default)]
pub struct StartupErrors {
    errors: std::sync::Mutex<Vec<String>>,
}

impl StartupErrors {
    /// Creates an empty [`StartupErrors`] store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends an error message recorded during startup.
    pub fn push(&self, message: String) {
        if let Ok(mut guard) = self.errors.lock() {
            guard.push(message);
        }
    }

    /// Returns a snapshot of all startup error messages without draining them.
    pub fn list(&self) -> Vec<String> {
        self.errors
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

/// Side effect requested by a state machine transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionAction {
    NoOp,
    SpawnAndLoad,
    StopSidecar,
    Restart,
    EmitStatus,
}

/// Pure state machine managing sidecar lifecycle transitions and crash-restart policy.
#[derive(Debug)]
pub struct EngineStateMachine {
    state: EngineState,
    model: Option<String>,
    gpu: Option<bool>,
    last_crash_at: Option<Instant>,
    restart_window: Duration,
}

impl Default for EngineStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineStateMachine {
    /// Creates a new state machine in the `Stopped` state.
    pub fn new() -> Self {
        Self {
            state: EngineState::Stopped,
            model: None,
            gpu: None,
            last_crash_at: None,
            restart_window: DEFAULT_RESTART_WINDOW,
        }
    }

    /// Returns a reference to the current engine state.
    pub fn state(&self) -> &EngineState {
        &self.state
    }

    /// Builds the serializable `EngineStatus` payload representing the current state.
    pub fn status_payload(&self) -> EngineStatus {
        match &self.state {
            EngineState::Stopped => EngineStatus {
                state: "stopped".to_string(),
                model: None,
                gpu: None,
                message: None,
                percent: None,
            },
            EngineState::Downloading { model, percent } => EngineStatus {
                state: "downloading".to_string(),
                model: Some(model.clone()),
                gpu: None,
                message: None,
                percent: Some(*percent),
            },
            EngineState::Loading => EngineStatus {
                state: "loading".to_string(),
                model: None,
                gpu: None,
                message: None,
                percent: None,
            },
            EngineState::Ready => EngineStatus {
                state: "ready".to_string(),
                model: self.model.clone(),
                gpu: self.gpu,
                message: None,
                percent: None,
            },
            EngineState::Error(message) => EngineStatus {
                state: "error".to_string(),
                model: None,
                gpu: None,
                message: Some(message.clone()),
                percent: None,
            },
        }
    }

    /// Requests spawning and loading the inference engine (used by `engine_load` and `game_mode_off`).
    pub fn request_load(&mut self) -> TransitionAction {
        match self.state {
            EngineState::Stopped | EngineState::Error(_) => {
                self.state = EngineState::Loading;
                self.model = None;
                self.gpu = None;
                self.last_crash_at = None;
                TransitionAction::SpawnAndLoad
            }
            EngineState::Downloading { .. } | EngineState::Loading | EngineState::Ready => {
                TransitionAction::NoOp
            }
        }
    }

    /// Transitions into or updates `Downloading` progress while loading.
    pub fn on_download_progress(&mut self, model: String, percent: u8) -> TransitionAction {
        let clamped = percent.min(100);
        match &self.state {
            EngineState::Loading => {
                self.state = EngineState::Downloading {
                    model,
                    percent: clamped,
                };
                TransitionAction::EmitStatus
            }
            EngineState::Downloading {
                model: cur_model,
                percent: cur_percent,
            } => {
                if *cur_model == model && *cur_percent == clamped {
                    TransitionAction::NoOp
                } else {
                    self.state = EngineState::Downloading {
                        model,
                        percent: clamped,
                    };
                    TransitionAction::EmitStatus
                }
            }
            EngineState::Stopped | EngineState::Ready | EngineState::Error(_) => {
                TransitionAction::NoOp
            }
        }
    }

    /// Transitions from `Downloading` back to `Loading` once model download completes.
    pub fn on_download_complete(&mut self) -> TransitionAction {
        match self.state {
            EngineState::Downloading { .. } => {
                self.state = EngineState::Loading;
                TransitionAction::EmitStatus
            }
            EngineState::Stopped
            | EngineState::Loading
            | EngineState::Ready
            | EngineState::Error(_) => TransitionAction::NoOp,
        }
    }

    /// Handles a `Response::Ready` message from the sidecar.
    pub fn on_ready(&mut self, model: String, gpu: bool) -> TransitionAction {
        match self.state {
            EngineState::Loading => {
                self.state = EngineState::Ready;
                self.model = Some(model);
                self.gpu = Some(gpu);
                TransitionAction::EmitStatus
            }
            EngineState::Stopped
            | EngineState::Downloading { .. }
            | EngineState::Ready
            | EngineState::Error(_) => TransitionAction::NoOp,
        }
    }

    /// Handles a `Response::Error` message from the sidecar.
    pub fn on_protocol_error(&mut self, id: Option<u64>, message: String) -> TransitionAction {
        match self.state {
            EngineState::Stopped => TransitionAction::NoOp,
            EngineState::Ready if id.is_some() => TransitionAction::NoOp,
            EngineState::Downloading { .. }
            | EngineState::Loading
            | EngineState::Ready
            | EngineState::Error(_) => {
                self.state = EngineState::Error(message);
                self.model = None;
                self.gpu = None;
                TransitionAction::EmitStatus
            }
        }
    }

    /// Transitions the engine to `Stopped` and requests killing the sidecar.
    pub fn game_mode_on(&mut self) -> TransitionAction {
        self.state = EngineState::Stopped;
        self.model = None;
        self.gpu = None;
        self.last_crash_at = None;
        TransitionAction::StopSidecar
    }

    /// Handles an unexpected exit of an active sidecar process at `now`.
    pub fn on_unexpected_exit(&mut self, now: Instant, reason: String) -> TransitionAction {
        match self.state {
            EngineState::Stopped | EngineState::Downloading { .. } | EngineState::Error(_) => {
                TransitionAction::NoOp
            }
            EngineState::Loading | EngineState::Ready => {
                self.model = None;
                self.gpu = None;

                let crashed_recently = self
                    .last_crash_at
                    .is_some_and(|prev| now.duration_since(prev) < self.restart_window);

                if crashed_recently {
                    self.state = EngineState::Error(reason);
                    TransitionAction::EmitStatus
                } else {
                    self.last_crash_at = Some(now);
                    self.state = EngineState::Loading;
                    TransitionAction::Restart
                }
            }
        }
    }

    /// Handles an unrecoverable spawn or I/O failure.
    pub fn on_spawn_error(&mut self, message: String) -> TransitionAction {
        self.model = None;
        self.gpu = None;
        self.state = EngineState::Error(message);
        TransitionAction::EmitStatus
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_state_is_stopped() {
        let sm = EngineStateMachine::new();
        assert_eq!(sm.state(), &EngineState::Stopped);
        assert_eq!(
            sm.status_payload(),
            EngineStatus {
                state: "stopped".to_string(),
                model: None,
                gpu: None,
                message: None,
                percent: None,
            }
        );
    }

    #[test]
    fn stopped_request_load_transitions_to_loading_and_spawns() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(sm.request_load(), TransitionAction::SpawnAndLoad);
        assert_eq!(sm.state(), &EngineState::Loading);
        assert_eq!(sm.status_payload().state, "loading");
    }

    #[test]
    fn loading_request_load_is_noop() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(sm.request_load(), TransitionAction::SpawnAndLoad);
        assert_eq!(sm.request_load(), TransitionAction::NoOp);
        assert_eq!(sm.state(), &EngineState::Loading);
    }

    #[test]
    fn ready_request_load_or_game_mode_off_is_noop() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(sm.request_load(), TransitionAction::SpawnAndLoad);
        assert_eq!(
            sm.on_ready("ggml-small.bin".to_string(), true),
            TransitionAction::EmitStatus
        );

        assert_eq!(sm.request_load(), TransitionAction::NoOp);
        assert_eq!(sm.state(), &EngineState::Ready);
        assert_eq!(
            sm.status_payload(),
            EngineStatus {
                state: "ready".to_string(),
                model: Some("ggml-small.bin".to_string()),
                gpu: Some(true),
                message: None,
                percent: None,
            }
        );
    }

    #[test]
    fn loading_on_ready_transitions_to_ready_and_emits_status() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        let action = sm.on_ready("ggml-large-v3-turbo.bin".to_string(), true);
        assert_eq!(action, TransitionAction::EmitStatus);
        assert_eq!(sm.state(), &EngineState::Ready);
        assert_eq!(
            sm.status_payload(),
            EngineStatus {
                state: "ready".to_string(),
                model: Some("ggml-large-v3-turbo.bin".to_string()),
                gpu: Some(true),
                message: None,
                percent: None,
            }
        );
    }

    #[test]
    fn game_mode_on_while_loading_transitions_to_stopped_and_stops_sidecar() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        assert_eq!(sm.state(), &EngineState::Loading);

        let action = sm.game_mode_on();
        assert_eq!(action, TransitionAction::StopSidecar);
        assert_eq!(sm.state(), &EngineState::Stopped);
        assert_eq!(
            sm.status_payload(),
            EngineStatus {
                state: "stopped".to_string(),
                model: None,
                gpu: None,
                message: None,
                percent: None,
            }
        );
    }

    #[test]
    fn game_mode_on_while_ready_clears_model_and_gpu_and_stops_sidecar() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        sm.on_ready("ggml-small.bin".to_string(), false);

        let action = sm.game_mode_on();
        assert_eq!(action, TransitionAction::StopSidecar);
        assert_eq!(sm.state(), &EngineState::Stopped);
        assert_eq!(
            sm.status_payload(),
            EngineStatus {
                state: "stopped".to_string(),
                model: None,
                gpu: None,
                message: None,
                percent: None,
            }
        );
    }

    #[test]
    fn game_mode_on_while_stopped_returns_stop_sidecar() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(sm.game_mode_on(), TransitionAction::StopSidecar);
        assert_eq!(sm.state(), &EngineState::Stopped);
    }

    #[test]
    fn game_mode_on_while_error_clears_error_and_stops_sidecar() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        sm.on_spawn_error("boom".to_string());
        assert_eq!(sm.state(), &EngineState::Error("boom".to_string()));

        assert_eq!(sm.game_mode_on(), TransitionAction::StopSidecar);
        assert_eq!(sm.state(), &EngineState::Stopped);
        assert_eq!(sm.status_payload().message, None);
    }

    #[test]
    fn error_request_load_clears_crash_history_and_spawns() {
        let mut sm = EngineStateMachine::new();
        let t0 = Instant::now();
        sm.request_load();
        assert_eq!(
            sm.on_unexpected_exit(t0, "first crash".to_string()),
            TransitionAction::Restart
        );
        assert_eq!(
            sm.on_unexpected_exit(t0 + Duration::from_secs(5), "second crash".to_string()),
            TransitionAction::EmitStatus
        );
        assert!(matches!(sm.state(), EngineState::Error(_)));

        // Explicit reload resets crash history so a subsequent crash can restart once again.
        assert_eq!(sm.request_load(), TransitionAction::SpawnAndLoad);
        assert_eq!(sm.state(), &EngineState::Loading);
        assert_eq!(
            sm.on_unexpected_exit(t0 + Duration::from_secs(6), "after reload".to_string()),
            TransitionAction::Restart
        );
    }

    #[test]
    fn protocol_error_without_id_while_loading_sets_error_state() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();

        let action = sm.on_protocol_error(None, "model file missing".to_string());
        assert_eq!(action, TransitionAction::EmitStatus);
        assert_eq!(
            sm.state(),
            &EngineState::Error("model file missing".to_string())
        );
        assert_eq!(sm.status_payload().state, "error");
        assert_eq!(
            sm.status_payload().message.as_deref(),
            Some("model file missing")
        );
    }

    #[test]
    fn protocol_error_with_id_while_ready_keeps_ready_state() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        sm.on_ready("ggml-small.bin".to_string(), true);

        let action = sm.on_protocol_error(Some(42), "bad chunk".to_string());
        assert_eq!(action, TransitionAction::NoOp);
        assert_eq!(sm.state(), &EngineState::Ready);
    }

    #[test]
    fn protocol_error_without_id_while_ready_sets_error_state() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        sm.on_ready("ggml-small.bin".to_string(), true);

        let action = sm.on_protocol_error(None, "fatal gpu failure".to_string());
        assert_eq!(action, TransitionAction::EmitStatus);
        assert_eq!(
            sm.state(),
            &EngineState::Error("fatal gpu failure".to_string())
        );
    }

    #[test]
    fn stopped_ignores_ready_and_unexpected_exit() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(
            sm.on_ready("m.bin".to_string(), true),
            TransitionAction::NoOp
        );
        assert_eq!(sm.state(), &EngineState::Stopped);

        assert_eq!(
            sm.on_unexpected_exit(Instant::now(), "ignored".to_string()),
            TransitionAction::NoOp
        );
        assert_eq!(sm.state(), &EngineState::Stopped);
    }

    #[test]
    fn crash_restarts_once_then_second_crash_within_60s_sets_error() {
        let mut sm = EngineStateMachine::new();
        let t0 = Instant::now();

        sm.request_load();
        sm.on_ready("ggml-small.bin".to_string(), true);

        let first = sm.on_unexpected_exit(t0, "exit code 1".to_string());
        assert_eq!(first, TransitionAction::Restart);
        assert_eq!(sm.state(), &EngineState::Loading);

        let second = sm.on_unexpected_exit(t0 + Duration::from_secs(10), "exit code 2".to_string());
        assert_eq!(second, TransitionAction::EmitStatus);
        assert_eq!(
            sm.state(),
            &EngineState::Error("exit code 2".to_string())
        );
    }

    #[test]
    fn crash_after_60s_window_allows_restart_again() {
        let mut sm = EngineStateMachine::new();
        let t0 = Instant::now();

        sm.request_load();
        assert_eq!(
            sm.on_unexpected_exit(t0, "crash 1".to_string()),
            TransitionAction::Restart
        );
        assert_eq!(sm.state(), &EngineState::Loading);

        assert_eq!(
            sm.on_ready("ggml-small.bin".to_string(), true),
            TransitionAction::EmitStatus
        );

        let second = sm.on_unexpected_exit(t0 + Duration::from_secs(60), "crash 2".to_string());
        assert_eq!(second, TransitionAction::Restart);
        assert_eq!(sm.state(), &EngineState::Loading);
    }

    #[test]
    fn startup_errors_preserve_order_and_remain_non_destructive_across_reads() {
        let store = StartupErrors::new();
        assert!(store.list().is_empty());

        store.push("first startup error".to_string());
        store.push("second startup error".to_string());

        let first_read = store.list();
        let second_read = store.list();
        assert_eq!(
            first_read,
            vec![
                "first startup error".to_string(),
                "second startup error".to_string(),
            ]
        );
        assert_eq!(second_read, first_read);
    }

    #[test]
    fn downloading_progress_transitions_and_suppresses_duplicate_percent() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(sm.request_load(), TransitionAction::SpawnAndLoad);

        assert_eq!(
            sm.on_download_progress("small".to_string(), 0),
            TransitionAction::EmitStatus
        );
        assert_eq!(
            sm.state(),
            &EngineState::Downloading {
                model: "small".to_string(),
                percent: 0,
            }
        );
        assert_eq!(
            sm.status_payload(),
            EngineStatus {
                state: "downloading".to_string(),
                model: Some("small".to_string()),
                gpu: None,
                message: None,
                percent: Some(0),
            }
        );

        assert_eq!(
            sm.on_download_progress("small".to_string(), 0),
            TransitionAction::NoOp
        );
        assert_eq!(
            sm.on_download_progress("small".to_string(), 42),
            TransitionAction::EmitStatus
        );
        assert_eq!(sm.status_payload().percent, Some(42));
    }

    #[test]
    fn request_load_while_downloading_is_noop() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(sm.request_load(), TransitionAction::SpawnAndLoad);
        assert_eq!(
            sm.on_download_progress("small".to_string(), 15),
            TransitionAction::EmitStatus
        );
        assert_eq!(sm.request_load(), TransitionAction::NoOp);
        assert_eq!(
            sm.state(),
            &EngineState::Downloading {
                model: "small".to_string(),
                percent: 15,
            }
        );
    }

    #[test]
    fn download_complete_transitions_back_to_loading() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        sm.on_download_progress("small".to_string(), 100);
        assert_eq!(sm.on_download_complete(), TransitionAction::EmitStatus);
        assert_eq!(sm.state(), &EngineState::Loading);
        assert_eq!(sm.status_payload().percent, None);
    }

    #[test]
    fn game_mode_on_while_downloading_transitions_to_stopped() {
        let mut sm = EngineStateMachine::new();
        sm.request_load();
        sm.on_download_progress("small".to_string(), 55);
        assert_eq!(sm.game_mode_on(), TransitionAction::StopSidecar);
        assert_eq!(sm.state(), &EngineState::Stopped);
        assert_eq!(sm.status_payload().percent, None);
    }
}
