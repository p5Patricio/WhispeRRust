//! Tauri desktop application entry point and IPC command handlers.

pub mod job;
pub mod recording;
pub mod resolver;
pub mod sidecar;
pub mod state;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};
use wk_audio::{AudioConfig, Recorder};

use crate::sidecar::{EventSink, SidecarManager};
use crate::state::{EngineStatus, RecordingEvent, TranscriptEvent};

/// Event sink forwarding sidecar lifecycle events and stderr logs to the Tauri runtime.
pub struct TauriEventSink {
    app: AppHandle,
}

impl TauriEventSink {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl EventSink for TauriEventSink {
    fn emit_status(&self, status: EngineStatus) {
        if let Err(err) = self.app.emit("engine-status", status) {
            eprintln!("[whisperkey] failed to emit engine-status: {err}");
        }
    }

    fn emit_transcript(&self, event: TranscriptEvent) {
        if let Err(err) = self.app.emit("transcript", event) {
            eprintln!("[whisperkey] failed to emit transcript: {err}");
        }
    }

    fn emit_recording(&self, event: RecordingEvent) {
        if let Err(err) = self.app.emit("recording", event) {
            eprintln!("[whisperkey] failed to emit recording: {err}");
        }
    }

    fn log_stderr(&self, line: &str) {
        eprintln!("[wk-inference] {line}");
    }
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
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
) -> Result<(), String> {
    if recorder.is_recording() {
        let rec = Arc::clone(&recorder);
        let sink = manager.sink();
        tauri::async_runtime::spawn_blocking(move || {
            recording::stop_recording(rec.as_ref(), sink.as_ref())
        })
        .await
        .map_err(|e| e.to_string())??;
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
) -> Result<(), String> {
    let rec = Arc::clone(&recorder);
    let transcriber = manager.transcriber();
    let sink = manager.sink();
    tauri::async_runtime::spawn_blocking(move || {
        recording::start_recording(rec.as_ref(), &transcriber, sink.as_ref())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stops microphone capture and flushes any remaining speech chunk.
#[tauri::command]
async fn recording_stop(
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
) -> Result<(), String> {
    let rec = Arc::clone(&recorder);
    let sink = manager.sink();
    tauri::async_runtime::spawn_blocking(move || {
        recording::stop_recording(rec.as_ref(), sink.as_ref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let sink = Arc::new(TauriEventSink::new(app.handle().clone()));
            let manager = SidecarManager::new(sink);
            let recorder = Recorder::new(AudioConfig::default())
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            let _forwarder =
                recording::spawn_chunk_forwarder(recorder.chunks(), manager.transcriber());
            app.manage(manager);
            app.manage(Arc::new(recorder));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            engine_status,
            engine_load,
            game_mode_on,
            game_mode_off,
            recording_start,
            recording_stop,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
