//! Tauri desktop application entry point and IPC command handlers.

pub mod config;
pub mod hotkeys;
pub mod injection;
pub mod job;
pub mod recording;
pub mod resolver;
pub mod sidecar;
pub mod state;

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, State};
use wk_audio::{AudioConfig, Recorder};

use crate::config::Config;
use crate::hotkeys::{CancelShortcutController, HotkeyStateMachine};
use crate::injection::{InjectionWorker, UtteranceGate};
use crate::sidecar::{EventSink, SidecarConfig, SidecarManager};
use crate::state::{EngineStatus, HotkeyErrorEvent, RecordingEvent, StartupErrors, TranscriptEvent};

/// Event sink forwarding sidecar lifecycle events and stderr logs to the Tauri runtime.
pub struct TauriEventSink {
    app: AppHandle,
    injector: InjectionWorker,
    gate: Arc<UtteranceGate>,
}

impl TauriEventSink {
    pub fn new(app: AppHandle, injector: InjectionWorker, gate: Arc<UtteranceGate>) -> Self {
        Self {
            app,
            injector,
            gate,
        }
    }
}

impl EventSink for TauriEventSink {
    fn emit_status(&self, status: EngineStatus) {
        if let Err(err) = self.app.emit("engine-status", status) {
            eprintln!("[whisperkey] failed to emit engine-status: {err}");
        }
    }

    fn emit_transcript(&self, event: TranscriptEvent) {
        if self.gate.is_cancelled(event.id) {
            return;
        }
        self.injector.enqueue(event.clone());
        if let Err(err) = self.app.emit("transcript", event) {
            eprintln!("[whisperkey] failed to emit transcript: {err}");
        }
    }

    fn emit_recording(&self, event: RecordingEvent) {
        if let Err(err) = self.app.emit("recording", event) {
            eprintln!("[whisperkey] failed to emit recording: {err}");
        }
    }

    fn emit_recording_cancelled(&self) {
        if let Err(err) = self.app.emit("recording-cancelled", ()) {
            eprintln!("[whisperkey] failed to emit recording-cancelled: {err}");
        }
    }

    fn emit_hotkey_error(&self, event: HotkeyErrorEvent) {
        if let Err(err) = self.app.emit("hotkey-error", event) {
            eprintln!("[whisperkey] failed to emit hotkey-error: {err}");
        }
    }

    fn log_stderr(&self, line: &str) {
        eprintln!("[wk-inference] {line}");
    }
}

/// Returns the current in-memory application configuration.
#[tauri::command]
fn get_config(config: State<'_, Mutex<Config>>) -> Result<Config, String> {
    config
        .lock()
        .map(|guard| guard.clone())
        .map_err(|_| "configuration state lock poisoned".to_string())
}

/// Validates and writes a new application configuration to disk.
///
/// Hotkey changes saved this way apply on the next application start.
#[tauri::command]
fn save_config(new_config: Config, config: State<'_, Mutex<Config>>) -> Result<(), String> {
    config::validate_config(&new_config)?;
    config::write_config(&new_config)?;
    let mut guard = config
        .lock()
        .map_err(|_| "configuration state lock poisoned".to_string())?;
    *guard = new_config;
    Ok(())
}

/// Returns non-fatal errors collected during application setup (such as hotkey registration failures).
#[tauri::command]
fn get_startup_errors(startup_errors: State<'_, StartupErrors>) -> Vec<String> {
    startup_errors.list()
}

/// Returns the current inference engine status.
#[tauri::command]
fn engine_status(manager: State<'_, SidecarManager>) -> EngineStatus {
    manager.status()
}

/// Loads the inference engine into memory.
#[tauri::command]
async fn engine_load(manager: State<'_, SidecarManager>) -> Result<(), String> {
    manager.engine_load_async().await
}

/// Enables Game Mode by stopping any active recording, killing the sidecar process, and releasing 100% of its VRAM.
#[tauri::command]
async fn game_mode_on(
    app: AppHandle,
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
    hotkey_sm: State<'_, Arc<Mutex<HotkeyStateMachine>>>,
    cancel_ctrl: State<'_, CancelShortcutController>,
) -> Result<(), String> {
    if recorder.is_recording() {
        cancel_ctrl.disable(&app);
        let rec = Arc::clone(&recorder);
        let sink = manager.sink();
        tauri::async_runtime::spawn_blocking(move || {
            recording::stop_recording(rec.as_ref(), sink.as_ref())
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Ok(mut guard) = hotkey_sm.lock() {
            guard.reset_active();
        }
    }
    manager.game_mode_on_async().await
}

/// Disables Game Mode by spawning the sidecar and reloading the inference model.
#[tauri::command]
async fn game_mode_off(manager: State<'_, SidecarManager>) -> Result<(), String> {
    manager.game_mode_off_async().await
}

/// Starts microphone capture and chunk forwarding if the inference engine is `Ready`.
#[tauri::command]
async fn recording_start(
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
    gate: State<'_, Arc<UtteranceGate>>,
) -> Result<(), String> {
    let rec = Arc::clone(&recorder);
    let transcriber = manager.transcriber();
    let sink = manager.sink();
    let gate = Arc::clone(&gate);
    tauri::async_runtime::spawn_blocking(move || {
        recording::start_recording(rec.as_ref(), &transcriber, sink.as_ref(), &gate)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stops microphone capture and flushes any remaining speech chunk.
#[tauri::command]
async fn recording_stop(
    app: AppHandle,
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
    hotkey_sm: State<'_, Arc<Mutex<HotkeyStateMachine>>>,
    cancel_ctrl: State<'_, CancelShortcutController>,
) -> Result<(), String> {
    cancel_ctrl.disable(&app);
    let rec = Arc::clone(&recorder);
    let sink = manager.sink();
    let res = tauri::async_runtime::spawn_blocking(move || {
        recording::stop_recording(rec.as_ref(), sink.as_ref())
    })
    .await
    .map_err(|e| e.to_string())?;
    if res.is_ok() {
        if let Ok(mut guard) = hotkey_sm.lock() {
            guard.reset_active();
        }
    }
    res
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }));
    }

    builder
        .setup(|app| {
            let app_config = config::load_config();
            let utterance_gate = Arc::new(UtteranceGate::new());
            let injector = InjectionWorker::spawn_with_gate(Arc::clone(&utterance_gate));
            let sink = Arc::new(TauriEventSink::new(
                app.handle().clone(),
                injector,
                Arc::clone(&utterance_gate),
            ));

            let sidecar_config = SidecarConfig {
                language: (!app_config.transcription.language.trim().is_empty())
                    .then(|| app_config.transcription.language.clone()),
                initial_prompt: (!app_config.transcription.prompt.is_empty())
                    .then(|| app_config.transcription.prompt.clone()),
                ..SidecarConfig::default()
            };
            let manager = SidecarManager::with_config(sink, sidecar_config);

            let audio_config = AudioConfig {
                device_name: (!app_config.audio.device.trim().is_empty())
                    .then(|| app_config.audio.device.clone()),
                ..AudioConfig::default()
            };
            let recorder = Arc::new(
                Recorder::new(audio_config).map_err(|e| std::io::Error::other(e.to_string()))?,
            );
            let _forwarder = recording::spawn_chunk_forwarder_with_gate(
                recorder.chunks(),
                manager.transcriber(),
                Arc::clone(&utterance_gate),
            );
            let hotkey_sm = Arc::new(Mutex::new(HotkeyStateMachine::new()));
            let startup_errors = StartupErrors::new();

            #[cfg(desktop)]
            let cancel_ctrl = hotkeys::register_hotkeys(
                app.handle(),
                &app_config.hotkeys,
                Arc::clone(&hotkey_sm),
                Arc::clone(&recorder),
                manager.transcriber(),
                manager.sink(),
                Arc::clone(&utterance_gate),
                &startup_errors,
            );
            #[cfg(not(desktop))]
            let cancel_ctrl = CancelShortcutController::disabled();

            app.manage(Mutex::new(app_config));
            app.manage(startup_errors);
            app.manage(utterance_gate);
            app.manage(cancel_ctrl);
            app.manage(manager);
            app.manage(recorder);
            app.manage(hotkey_sm);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            engine_status,
            engine_load,
            game_mode_on,
            game_mode_off,
            recording_start,
            recording_stop,
            get_config,
            save_config,
            get_startup_errors,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
