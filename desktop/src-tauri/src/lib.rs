use serde::Serialize;

/// Current engine lifecycle status returned by `engine_status`.
#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub state: String,
}

/// Returns the current inference engine status (stub).
#[tauri::command]
fn engine_status() -> EngineStatus {
    EngineStatus {
        state: "stopped".to_string(),
    }
}

/// Loads the inference engine into memory (stub).
#[tauri::command]
fn engine_load() -> Result<(), String> {
    Ok(())
}

/// Enables Game Mode and releases GPU VRAM (stub).
#[tauri::command]
fn game_mode_on() -> Result<(), String> {
    Ok(())
}

/// Disables Game Mode and reloads the inference engine (stub).
#[tauri::command]
fn game_mode_off() -> Result<(), String> {
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            engine_status,
            engine_load,
            game_mode_on,
            game_mode_off,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
