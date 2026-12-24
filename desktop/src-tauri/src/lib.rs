//! Tauri desktop application entry point and IPC command handlers.

pub mod autostart;
pub mod config;
pub mod history;
pub mod hotkeys;
pub mod injection;
pub mod job;
pub mod models;
pub mod overlay;
pub mod recording;
pub mod resolver;
pub mod settings;
pub mod sidecar;
pub mod sounds;
pub mod state;
pub mod text_clean;
pub mod tray;

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, State};
use wk_audio::{AudioConfig, Recorder};

use crate::config::{Config, HotkeysConfig};
use crate::history::{HistoryEntry, HistoryWorker};
use crate::hotkeys::{CancelShortcutController, HotkeyStateMachine};
use crate::injection::{InjectionWorker, UtteranceGate};
use crate::overlay::{OverlayController, OverlayStateEvent, OVERLAY_WINDOW_LABEL};
use crate::recording::{MaxDurationTimer, TranscriptionLimits};
use crate::settings::{
    AudioDeviceOption, HotkeyFieldErrors, ModelsOverview, SaveConfigOutcome, SystemInfo,
};
use crate::sidecar::{EventSink, SidecarConfig, SidecarManager};
use crate::sounds::SoundController;
use crate::state::{
    AudioLevelEvent, EngineStatus, HotkeyErrorEvent, ModelDownloadEvent, RecordingEvent,
    StartupErrors, TranscriptEvent,
};

/// Event sink forwarding sidecar lifecycle events and stderr logs to the Tauri runtime.
pub struct TauriEventSink {
    app: AppHandle,
    injector: InjectionWorker,
    gate: Arc<UtteranceGate>,
    sounds: Arc<SoundController>,
    overlay: Arc<OverlayController>,
}

impl TauriEventSink {
    pub fn new(
        app: AppHandle,
        injector: InjectionWorker,
        gate: Arc<UtteranceGate>,
        sounds: Arc<SoundController>,
        overlay: Arc<OverlayController>,
    ) -> Self {
        Self {
            app,
            injector,
            gate,
            sounds,
            overlay,
        }
    }
}

impl EventSink for TauriEventSink {
    fn emit_status(&self, status: EngineStatus) {
        self.sounds.on_status(&status);
        self.overlay.on_engine_status(&status);
        #[cfg(desktop)]
        crate::tray::update_tray(&self.app, &status);
        if let Err(err) = self.app.emit("engine-status", status) {
            eprintln!("[whisperkey] failed to emit engine-status: {err}");
        }
    }

    fn emit_model_download(&self, event: ModelDownloadEvent) {
        if let Err(err) = self.app.emit("model-download", event) {
            eprintln!("[whisperkey] failed to emit model-download: {err}");
        }
    }

    fn emit_transcript(&self, event: TranscriptEvent) {
        if self.gate.is_cancelled(event.id) {
            return;
        }
        self.injector.enqueue(event);
    }

    fn emit_recording(&self, event: RecordingEvent) {
        self.sounds.on_recording(event);
        self.overlay.on_recording(event, &self.gate);
        if let Err(err) = self.app.emit("recording", event) {
            eprintln!("[whisperkey] failed to emit recording: {err}");
        }
    }

    fn emit_recording_cancelled(&self) {
        self.sounds.on_recording_cancelled();
        self.overlay.on_recording_cancelled();
        if let Err(err) = self.app.emit("recording-cancelled", ()) {
            eprintln!("[whisperkey] failed to emit recording-cancelled: {err}");
        }
    }

    fn emit_hotkey_error(&self, event: HotkeyErrorEvent) {
        self.sounds.on_hotkey_error();
        self.overlay.on_hotkey_error();
        if let Err(err) = self.app.emit("hotkey-error", event) {
            eprintln!("[whisperkey] failed to emit hotkey-error: {err}");
        }
    }

    fn emit_transcription_error(&self, id: u64, message: String) {
        if self.gate.is_cancelled(id) {
            return;
        }
        eprintln!("[whisperkey] transcription error for chunk {id}: {message}");
        self.sounds.on_transcription_error(id, &self.gate);
        self.overlay.on_transcription_error(id, &self.gate);
    }

    fn emit_audio_level(&self, event: AudioLevelEvent) {
        if let Err(err) = self.app.emit("audio-level", event) {
            eprintln!("[whisperkey] failed to emit audio-level: {err}");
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

fn sidecar_runtime_params(cfg: &Config) -> (String, String, Option<String>, Option<String>) {
    let language = (!cfg.transcription.language.trim().is_empty())
        .then(|| cfg.transcription.language.clone());
    let initial_prompt = (!cfg.transcription.prompt.is_empty())
        .then(|| cfg.transcription.prompt.clone());
    (
        cfg.model.name.clone(),
        cfg.model.device.clone(),
        language,
        initial_prompt,
    )
}

/// Validates and writes a new application configuration to disk, returning which changes require a restart or next model load.
#[tauri::command]
fn save_config(
    app: AppHandle,
    new_config: Config,
    config: State<'_, Mutex<Config>>,
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
    limits: State<'_, Arc<TranscriptionLimits>>,
) -> Result<SaveConfigOutcome, String> {
    config::validate_config(&new_config)?;
    hotkeys::validate_no_duplicate_hotkeys(&new_config.hotkeys)?;
    let old_config = {
        let guard = config
            .lock()
            .map_err(|_| "configuration state lock poisoned".to_string())?;
        guard.clone()
    };
    config::write_config(&new_config)?;
    let outcome = settings::diff_config_changes(&old_config, &new_config);
    let audio_device_changed = old_config.audio.device != new_config.audio.device;
    let new_audio_device = (!new_config.audio.device.trim().is_empty())
        .then(|| new_config.audio.device.trim().to_string());
    let (model_name, model_device, language, initial_prompt) = sidecar_runtime_params(&new_config);
    let min_duration = new_config.transcription.min_duration;
    let max_duration = new_config.transcription.max_duration;
    {
        let mut guard = config
            .lock()
            .map_err(|_| "configuration state lock poisoned".to_string())?;
        *guard = new_config;
    }
    limits.update(min_duration, max_duration);
    manager.update_runtime_config(model_name, model_device, language, initial_prompt);
    if audio_device_changed {
        recorder
            .set_device(new_audio_device)
            .map_err(|e| e.to_string())?;
    }
    if let Err(err) = app.emit("config-updated", ()) {
        eprintln!("[whisperkey] failed to emit config-updated: {err}");
    }
    Ok(outcome)
}

/// Marks the first-run welcome tour as completed, persists it, and notifies listeners.
#[tauri::command]
fn complete_welcome(app: AppHandle, config: State<'_, Mutex<Config>>) -> Result<(), String> {
    let updated = {
        let guard = config
            .lock()
            .map_err(|_| "configuration state lock poisoned".to_string())?;
        let mut next = guard.clone();
        next.app.first_run = false;
        next
    };
    config::write_config(&updated)?;
    {
        let mut guard = config
            .lock()
            .map_err(|_| "configuration state lock poisoned".to_string())?;
        guard.app.first_run = false;
    }
    if let Err(err) = app.emit("config-updated", ()) {
        eprintln!("[whisperkey] failed to emit config-updated: {err}");
    }
    Ok(())
}

/// Persists `audio.device` (`""` = system default), applies it live for subsequent recordings, and emits `config-updated`.
#[tauri::command]
fn set_audio_device(
    app: AppHandle,
    device: String,
    config: State<'_, Mutex<Config>>,
    recorder: State<'_, Arc<Recorder>>,
) -> Result<(), String> {
    let trimmed = device.trim().to_string();
    let updated = {
        let guard = config
            .lock()
            .map_err(|_| "configuration state lock poisoned".to_string())?;
        let mut next = guard.clone();
        next.audio.device = trimmed.clone();
        next
    };
    config::write_config(&updated)?;
    {
        let mut guard = config
            .lock()
            .map_err(|_| "configuration state lock poisoned".to_string())?;
        guard.audio.device = trimmed.clone();
    }
    recorder
        .set_device((!trimmed.is_empty()).then_some(trimmed))
        .map_err(|e| e.to_string())?;
    if let Err(err) = app.emit("config-updated", ()) {
        eprintln!("[whisperkey] failed to emit config-updated: {err}");
    }
    Ok(())
}

/// Opens Windows microphone privacy settings (`ms-settings:privacy-microphone`).
#[tauri::command]
fn open_microphone_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg("ms-settings:privacy-microphone")
            .spawn()
            .map_err(|e| format!("failed to open microphone privacy settings: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Opening microphone privacy settings is only supported on Windows.".to_string())
    }
}

/// Validates a single hotkey specification string using the global shortcut parser.
#[tauri::command]
fn validate_hotkey(key: String) -> Result<(), String> {
    hotkeys::validate_shortcut(&key)
}

/// Validates all configurable hotkey fields and returns per-field syntax or conflict errors.
#[tauri::command]
fn validate_hotkeys(hotkeys: HotkeysConfig) -> HotkeyFieldErrors {
    settings::validate_hotkey_fields(&hotkeys)
}

/// Resolves `"auto"` via GPU VRAM and active engine choice, and returns download availability for each Whisper model option.
#[tauri::command]
async fn get_models_overview(manager: State<'_, SidecarManager>) -> Result<ModelsOverview, String> {
    let (device, cuda_failed, driver) = manager.engine_selection_inputs();
    tauri::async_runtime::spawn_blocking(move || {
        let use_cpu = resolver::select_engine_kind(&device, cuda_failed, driver.as_ref())
            == resolver::EngineKind::Cpu;
        let home = resolver::default_home_dir();
        let exe_dir = resolver::default_exe_dir();
        let vram = models::NvidiaSmiVramDetector;
        settings::get_models_overview_in_with(&home, exe_dir.as_deref(), &vram, use_cpu)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Returns used and total GPU VRAM in GB via `nvidia-smi`, or `None` when unavailable.
#[tauri::command]
async fn get_gpu_memory() -> Option<models::GpuMemory> {
    tauri::async_runtime::spawn_blocking(|| models::NvidiaSmiVramDetector.query_gpu_memory())
        .await
        .ok()
        .flatten()
}

/// Lists available audio input devices with `"System default"` prepended.
#[tauri::command]
async fn list_audio_input_devices() -> Result<Vec<AudioDeviceOption>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        wk_audio::list_input_devices()
            .map(settings::map_input_devices)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Returns whether WhispeRRust is configured to launch automatically on Windows sign-in.
#[tauri::command]
fn get_autostart() -> Result<bool, String> {
    autostart::get_autostart()
}

/// Enables or disables automatic WhispeRRust launch on Windows sign-in.
#[tauri::command]
fn set_autostart(enabled: bool) -> Result<(), String> {
    autostart::set_autostart(enabled)
}

/// Returns read-only application version and config file path metadata.
#[tauri::command]
fn get_system_info(app: AppHandle) -> SystemInfo {
    let config_path = config::default_config_path()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    SystemInfo {
        version: app.package_info().version.to_string(),
        config_path,
    }
}

/// Opens the directory containing `config.toml` in the OS file explorer.
#[tauri::command]
fn open_config_folder() -> Result<(), String> {
    let path = config::default_config_path()
        .ok_or_else(|| "APPDATA environment variable is not set".to_string())?;
    let folder = path
        .parent()
        .ok_or_else(|| "config path has no parent directory".to_string())?;
    std::fs::create_dir_all(folder)
        .map_err(|e| format!("failed to create config directory '{}': {e}", folder.display()))?;

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(folder);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(folder);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(folder);
        c
    };

    cmd.spawn()
        .map_err(|e| format!("failed to open config folder '{}': {e}", folder.display()))?;
    Ok(())
}

/// Stops any active recording and relaunches WhispeRRust so startup-only settings take effect.
#[tauri::command]
async fn restart_app(app: AppHandle) {
    let _ = stop_active_recording_if_needed(&app).await;
    app.restart();
}

/// Returns non-fatal errors collected during application setup (such as hotkey registration failures).
#[tauri::command]
fn get_startup_errors(startup_errors: State<'_, StartupErrors>) -> Vec<String> {
    startup_errors.list()
}

/// Returns up to `limit` (default 100) persisted transcription history entries, newest first.
#[tauri::command]
async fn get_history(
    limit: Option<usize>,
    history: State<'_, Arc<HistoryWorker>>,
) -> Result<Vec<HistoryEntry>, String> {
    let worker = Arc::clone(&history);
    tauri::async_runtime::spawn_blocking(move || worker.get_entries(limit))
        .await
        .map_err(|e| e.to_string())
}

/// Deletes the persisted transcription history file.
#[tauri::command]
async fn clear_history(history: State<'_, Arc<HistoryWorker>>) -> Result<(), String> {
    let worker = Arc::clone(&history);
    tauri::async_runtime::spawn_blocking(move || worker.clear())
        .await
        .map_err(|e| e.to_string())?
}

/// Returns the current inference engine status.
#[tauri::command]
fn engine_status(manager: State<'_, SidecarManager>) -> EngineStatus {
    manager.status()
}

/// Returns the current overlay pill state snapshot for initial overlay hydration.
#[tauri::command]
fn get_overlay_state(overlay: State<'_, Arc<OverlayController>>) -> OverlayStateEvent {
    overlay.current_snapshot()
}

/// Shows, unminimizes, and focuses the main application window.
pub(crate) fn show_main_window(app: &AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    let mut errors = Vec::new();
    if let Err(err) = window.show() {
        errors.push(format!("show: {err}"));
    }
    if let Err(err) = window.unminimize() {
        errors.push(format!("unminimize: {err}"));
    }
    if let Err(err) = window.set_focus() {
        errors.push(format!("focus: {err}"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "failed to show main window ({})",
            errors.join(", ")
        ))
    }
}

/// Shows the main window and asks the frontend to switch to the Settings view.
pub(crate) fn open_settings_view(app: &AppHandle) -> Result<(), String> {
    show_main_window(app)?;
    app.emit("open-settings", ())
        .map_err(|e| format!("failed to emit open-settings: {e}"))
}

/// Stops any active recording, disables the cancel shortcut, and resets hotkey state.
pub(crate) async fn stop_active_recording_if_needed(app: &AppHandle) -> Result<(), String> {
    if let Some(timer) = app.try_state::<Arc<MaxDurationTimer>>() {
        timer.disarm();
    }
    let recorder = app
        .try_state::<Arc<Recorder>>()
        .ok_or_else(|| "recorder state unavailable".to_string())?;
    if !recorder.is_recording() {
        return Ok(());
    }
    let manager = app
        .try_state::<SidecarManager>()
        .ok_or_else(|| "sidecar manager state unavailable".to_string())?;
    let hotkey_sm = app
        .try_state::<Arc<Mutex<HotkeyStateMachine>>>()
        .ok_or_else(|| "hotkey state unavailable".to_string())?;
    let cancel_ctrl = app
        .try_state::<CancelShortcutController>()
        .ok_or_else(|| "cancel shortcut controller state unavailable".to_string())?;

    cancel_ctrl.disable(app);
    let rec = Arc::clone(recorder.inner());
    let sink = manager.sink();
    tauri::async_runtime::spawn_blocking(move || {
        recording::stop_recording(rec.as_ref(), sink.as_ref())
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Ok(mut guard) = hotkey_sm.lock() {
        guard.reset_active();
    }
    Ok(())
}

/// Loads the inference engine via the managed [`SidecarManager`]. Loading from the stopped state (including leaving Game Mode) retries CUDA after an earlier failure.
pub(crate) async fn load_engine(app: &AppHandle) -> Result<(), String> {
    let manager = app
        .try_state::<SidecarManager>()
        .ok_or_else(|| "sidecar manager state unavailable".to_string())?;
    if let Some(cfg) = app.try_state::<Mutex<Config>>() {
        if let Ok(guard) = cfg.lock() {
            let (model_name, model_device, language, initial_prompt) =
                sidecar_runtime_params(&guard);
            manager.update_runtime_config(model_name, model_device, language, initial_prompt);
        }
    }
    manager.game_mode_off_async().await
}

/// Enables Game Mode by stopping any active recording and unloading the sidecar.
pub(crate) async fn enable_game_mode(app: &AppHandle) -> Result<(), String> {
    stop_active_recording_if_needed(app).await?;
    let manager = app
        .try_state::<SidecarManager>()
        .ok_or_else(|| "sidecar manager state unavailable".to_string())?;
    manager.game_mode_on_async().await
}

/// Loads the inference engine into memory.
#[tauri::command]
async fn engine_load(app: AppHandle) -> Result<(), String> {
    load_engine(&app).await
}

/// Enables Game Mode by stopping any active recording, killing the sidecar process, and releasing 100% of its VRAM.
#[tauri::command]
async fn game_mode_on(app: AppHandle) -> Result<(), String> {
    enable_game_mode(&app).await
}

/// Disables Game Mode by spawning the sidecar and reloading the inference model.
#[tauri::command]
async fn game_mode_off(app: AppHandle) -> Result<(), String> {
    load_engine(&app).await
}

/// Starts microphone capture and chunk forwarding if the inference engine is `Ready`.
#[tauri::command]
async fn recording_start(
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
    gate: State<'_, Arc<UtteranceGate>>,
    limits: State<'_, Arc<TranscriptionLimits>>,
    timer: State<'_, Arc<MaxDurationTimer>>,
) -> Result<(), String> {
    let rec = Arc::clone(&recorder);
    let transcriber = manager.transcriber();
    let sink = manager.sink();
    let gate = Arc::clone(&gate);
    let epoch = tauri::async_runtime::spawn_blocking(move || {
        recording::start_recording_with_mode_returning_epoch(
            rec.as_ref(),
            &transcriber,
            sink.as_ref(),
            &gate,
            crate::state::RecordingMode::Ptt,
        )
    })
    .await
    .map_err(|e| e.to_string())??;
    timer.arm(epoch, limits.max_duration_s());
    Ok(())
}

/// Stops microphone capture and flushes any remaining speech chunk.
#[tauri::command]
async fn recording_stop(
    app: AppHandle,
    manager: State<'_, SidecarManager>,
    recorder: State<'_, Arc<Recorder>>,
    hotkey_sm: State<'_, Arc<Mutex<HotkeyStateMachine>>>,
    cancel_ctrl: State<'_, CancelShortcutController>,
    timer: State<'_, Arc<MaxDurationTimer>>,
) -> Result<(), String> {
    timer.disarm();
    cancel_ctrl.disable(&app);
    if !recorder.is_recording() {
        return Ok(());
    }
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
            if let Err(err) = show_main_window(app) {
                eprintln!("[whisperkey] failed to focus main window on second instance: {err}");
            }
        }));
    }

    builder
        .setup(|app| {
            let app_config = config::load_config();
            let utterance_gate = Arc::new(UtteranceGate::new());
            let sounds = Arc::new(SoundController::new(app_config.audio.notification_sounds));
            let app_for_history = app.handle().clone();
            let history = Arc::new(HistoryWorker::spawn_default_with_on_change(move || {
                if let Err(err) = app_for_history.emit("history-updated", ()) {
                    eprintln!("[whisperkey] failed to emit history-updated: {err}");
                }
            }));
            let overlay = Arc::new(OverlayController::new(
                app.handle().clone(),
                app_config.overlay.clone(),
            ));
            let injector_app = app.handle().clone();
            let injector_overlay = Arc::clone(&overlay);
            let injector_gate = Arc::clone(&utterance_gate);
            let injector_sounds = Arc::clone(&sounds);
            let injector_history = Arc::clone(&history);
            let injector = InjectionWorker::spawn_with_outcomes(
                Arc::clone(&utterance_gate),
                move |outcome| {
                    let final_event = TranscriptEvent {
                        id: outcome.id,
                        text: outcome.text.clone(),
                        inference_ms: outcome.inference_ms,
                        is_final: true,
                    };
                    injector_overlay.on_transcript(&final_event, &injector_gate);
                    if let Err(err) = injector_app.emit("transcript", &final_event) {
                        eprintln!("[whisperkey] failed to emit transcript: {err}");
                    }
                    if outcome.injected && !outcome.text.is_empty() {
                        injector_sounds.on_utterance_done();
                        injector_history.enqueue_entry(outcome.text);
                    }
                },
            );
            let sink = Arc::new(TauriEventSink::new(
                app.handle().clone(),
                injector,
                Arc::clone(&utterance_gate),
                Arc::clone(&sounds),
                Arc::clone(&overlay),
            ));

            let transcription_limits = Arc::new(TranscriptionLimits::new(
                app_config.transcription.min_duration,
                app_config.transcription.max_duration,
            ));
            let timer_app = app.handle().clone();
            let max_duration_timer = Arc::new(MaxDurationTimer::spawn(move |_epoch| {
                let app = timer_app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = stop_active_recording_if_needed(&app).await {
                        eprintln!("[whisperkey] max_duration auto-stop failed: {err}");
                    }
                });
            }));

            let (model_name, model_device, language, initial_prompt) =
                sidecar_runtime_params(&app_config);
            let sidecar_config = SidecarConfig {
                model_name: Some(model_name),
                device: Some(model_device),
                language,
                initial_prompt,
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
            let _forwarder = recording::spawn_chunk_forwarder_with_policy(
                recorder.chunks(),
                manager.transcriber(),
                Arc::clone(&utterance_gate),
                manager.sink(),
                Arc::clone(&transcription_limits),
            );
            let _level_forwarder = recording::spawn_audio_level_forwarder(
                recorder.audio_levels(),
                manager.sink(),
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
                Arc::clone(&transcription_limits),
                Arc::clone(&max_duration_timer),
                &startup_errors,
            );
            #[cfg(not(desktop))]
            let cancel_ctrl = CancelShortcutController::disabled();

            let initial_status = manager.status();
            let load_on_start = app_config.app.load_on_start;

            app.manage(Mutex::new(app_config));
            app.manage(transcription_limits);
            app.manage(max_duration_timer);
            app.manage(sounds);
            app.manage(overlay);
            app.manage(history);
            app.manage(startup_errors);
            app.manage(utterance_gate);
            app.manage(cancel_ctrl);
            app.manage(manager);
            app.manage(recorder);
            app.manage(hotkey_sm);

            #[cfg(desktop)]
            if let Err(err) = tray::setup_tray(app.handle(), &initial_status) {
                let msg = format!("Failed to initialize system tray: {err}");
                eprintln!("[whisperkey] {msg}");
                app.state::<StartupErrors>().push(msg.clone());
                if let Err(emit_err) = app
                    .handle()
                    .emit("hotkey-error", HotkeyErrorEvent { message: msg })
                {
                    eprintln!("[whisperkey] failed to emit hotkey-error: {emit_err}");
                }
            }

            if load_on_start {
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = load_engine(&app_handle).await {
                        eprintln!("[whisperkey] load_on_start failed: {err}");
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let label = window.label();
            if label == "main" || label == OVERLAY_WINDOW_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    if label == "main" {
                        if let Err(err) = window.hide() {
                            eprintln!("[whisperkey] failed to hide main window: {err}");
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            engine_status,
            get_overlay_state,
            engine_load,
            game_mode_on,
            game_mode_off,
            recording_start,
            recording_stop,
            get_config,
            save_config,
            complete_welcome,
            set_audio_device,
            open_microphone_settings,
            validate_hotkey,
            validate_hotkeys,
            get_models_overview,
            get_gpu_memory,
            list_audio_input_devices,
            get_autostart,
            set_autostart,
            get_system_info,
            open_config_folder,
            restart_app,
            get_startup_errors,
            get_history,
            clear_history,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
