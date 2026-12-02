//! Tauri desktop application entry point and IPC command handlers.

pub mod job;
pub mod resolver;
pub mod sidecar;
pub mod state;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::sidecar::{EventSink, SidecarManager};
use crate::state::{EngineStatus, TranscriptEvent};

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

/// Enables Game Mode by killing the sidecar process and releasing 100% of its VRAM.
#[tauri::command]
async fn game_mode_on(manager: State<'_, SidecarManager>) -> Result<(), String> {
    manager.game_mode_on_async().await
}

/// Disables Game Mode by spawning the sidecar and reloading the inference model.
#[tauri::command]
async fn game_mode_off(manager: State<'_, SidecarManager>) -> Result<(), String> {
    manager.game_mode_off_async().await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let sink = Arc::new(TauriEventSink::new(app.handle().clone()));
            app.manage(SidecarManager::new(sink));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            engine_status,
            engine_load,
            game_mode_on,
            game_mode_off,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
