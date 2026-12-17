//! System tray presentation, menu model, and desktop tray lifecycle wiring.

#[cfg(desktop)]
use tauri::{
    image::Image,
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter,
};

use crate::state::EngineStatus;
#[cfg(desktop)]
use crate::state::HotkeyErrorEvent;

const TRAY_ICON_IDLE: &[u8] = include_bytes!("../icons/tray/tray_idle.png");
const TRAY_ICON_LOADING: &[u8] = include_bytes!("../icons/tray/tray_loading.png");
const TRAY_ICON_READY: &[u8] = include_bytes!("../icons/tray/tray_ready.png");
const TRAY_ICON_ERROR: &[u8] = include_bytes!("../icons/tray/tray_error.png");

const MAX_ERROR_REASON_CHARS: usize = 80;

/// Stable Tauri identifier for the WhispeRRust system tray icon.
#[cfg(desktop)]
pub const TRAY_ID: &str = "whisperrust-tray";

/// Visual state represented by the system tray icon and menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    Idle,
    Loading,
    Ready,
    Error,
}

/// Tray icon state and tooltip derived from an [`EngineStatus`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayPresentation {
    pub state: TrayState,
    pub tooltip: String,
}

/// Actions exposed in the system tray context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMenuAction {
    LoadModel,
    GameMode,
    Show,
    /// Shows the main window for now, because the dedicated settings view is implemented in a later task (S8).
    Settings,
    Quit,
}

impl TrayMenuAction {
    /// Returns the stable Tauri menu item identifier for this action.
    pub fn id(self) -> &'static str {
        match self {
            Self::LoadModel => "tray-load-model",
            Self::GameMode => "tray-game-mode",
            Self::Show => "tray-show",
            Self::Settings => "tray-settings",
            Self::Quit => "tray-quit",
        }
    }

    /// Parses a Tauri menu item identifier back into a [`TrayMenuAction`].
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "tray-load-model" => Some(Self::LoadModel),
            "tray-game-mode" => Some(Self::GameMode),
            "tray-show" => Some(Self::Show),
            "tray-settings" => Some(Self::Settings),
            "tray-quit" => Some(Self::Quit),
            _ => None,
        }
    }
}

/// Logical entry in the system tray context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMenuEntry {
    Item {
        action: TrayMenuAction,
        label: &'static str,
    },
    Separator,
}

fn short_error_reason(message: Option<&str>) -> String {
    let first_line = message
        .and_then(|raw| raw.lines().map(str::trim).find(|line| !line.is_empty()));
    let Some(line) = first_line else {
        return "unknown error".to_string();
    };
    if line.chars().count() <= MAX_ERROR_REASON_CHARS {
        return line.to_string();
    }
    let truncated: String = line.chars().take(MAX_ERROR_REASON_CHARS - 1).collect();
    format!("{}\u{2026}", truncated.trim_end())
}

/// Maps an [`EngineStatus`] payload to the corresponding [`TrayState`] and tooltip text.
pub fn map_engine_status(status: &EngineStatus) -> TrayPresentation {
    match status.state.as_str() {
        "stopped" => TrayPresentation {
            state: TrayState::Idle,
            tooltip: "WhispeRRust \u{2014} Idle (Game Mode)".to_string(),
        },
        "downloading" => {
            let model_label = status
                .model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .unwrap_or("model");
            let pct = status.percent.unwrap_or(0).min(100);
            TrayPresentation {
                state: TrayState::Loading,
                tooltip: format!("WhispeRRust \u{2014} Downloading {model_label}\u{2026} {pct}%"),
            }
        }
        "loading" => TrayPresentation {
            state: TrayState::Loading,
            tooltip: "WhispeRRust \u{2014} Loading model\u{2026}".to_string(),
        },
        "ready" => TrayPresentation {
            state: TrayState::Ready,
            tooltip: "WhispeRRust \u{2014} Ready".to_string(),
        },
        "error" => TrayPresentation {
            state: TrayState::Error,
            tooltip: format!(
                "WhispeRRust \u{2014} Error: {}",
                short_error_reason(status.message.as_deref())
            ),
        },
        other => {
            let has_message = status
                .message
                .as_deref()
                .is_some_and(|msg| msg.lines().any(|line| !line.trim().is_empty()));
            let fallback = format!("unknown state '{other}'");
            let reason = if has_message {
                short_error_reason(status.message.as_deref())
            } else {
                short_error_reason(Some(&fallback))
            };
            TrayPresentation {
                state: TrayState::Error,
                tooltip: format!("WhispeRRust \u{2014} Error: {reason}"),
            }
        }
    }
}

/// Returns the tray context menu entries for the given [`TrayState`].
pub fn build_menu_model(state: TrayState) -> Vec<TrayMenuEntry> {
    let engine_action = match state {
        TrayState::Idle | TrayState::Error => TrayMenuEntry::Item {
            action: TrayMenuAction::LoadModel,
            label: "Load model",
        },
        TrayState::Loading | TrayState::Ready => TrayMenuEntry::Item {
            action: TrayMenuAction::GameMode,
            label: "Game Mode (unload model)",
        },
    };

    vec![
        engine_action,
        TrayMenuEntry::Item {
            action: TrayMenuAction::Show,
            label: "Show WhispeRRust",
        },
        TrayMenuEntry::Item {
            action: TrayMenuAction::Settings,
            label: "Settings",
        },
        TrayMenuEntry::Separator,
        TrayMenuEntry::Item {
            action: TrayMenuAction::Quit,
            label: "Quit",
        },
    ]
}

/// Returns the embedded PNG bytes for the given [`TrayState`].
pub fn icon_png_bytes(state: TrayState) -> &'static [u8] {
    match state {
        TrayState::Idle => TRAY_ICON_IDLE,
        TrayState::Loading => TRAY_ICON_LOADING,
        TrayState::Ready => TRAY_ICON_READY,
        TrayState::Error => TRAY_ICON_ERROR,
    }
}

#[cfg(desktop)]
fn icon_for_state(state: TrayState) -> tauri::Result<Image<'static>> {
    Image::from_bytes(icon_png_bytes(state))
}

#[cfg(desktop)]
fn build_tauri_menu(
    app: &AppHandle,
    state: TrayState,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let mut builder = MenuBuilder::new(app);
    for entry in build_menu_model(state) {
        builder = match entry {
            TrayMenuEntry::Item { action, label } => builder.text(action.id(), label),
            TrayMenuEntry::Separator => builder.separator(),
        };
    }
    builder.build()
}

#[cfg(desktop)]
fn emit_tray_error(app: &AppHandle, message: String) {
    eprintln!("[whisperkey] tray action error: {message}");
    if let Err(err) = app.emit("hotkey-error", HotkeyErrorEvent { message }) {
        eprintln!("[whisperkey] failed to emit hotkey-error: {err}");
    }
}

#[cfg(desktop)]
fn handle_menu_event(app: &AppHandle, menu_id: &str) {
    let Some(action) = TrayMenuAction::from_id(menu_id) else {
        return;
    };

    match action {
        TrayMenuAction::LoadModel => {
            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = crate::load_engine(&app_handle).await {
                    emit_tray_error(&app_handle, err);
                }
            });
        }
        TrayMenuAction::GameMode => {
            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = crate::enable_game_mode(&app_handle).await {
                    emit_tray_error(&app_handle, err);
                }
            });
        }
        TrayMenuAction::Show => {
            if let Err(err) = crate::show_main_window(app) {
                emit_tray_error(app, err);
            }
        }
        TrayMenuAction::Settings => {
            // Settings view will be implemented in S8; show the main window for now.
            if let Err(err) = crate::show_main_window(app) {
                emit_tray_error(app, err);
            }
        }
        TrayMenuAction::Quit => {
            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = crate::stop_active_recording_if_needed(&app_handle).await {
                    emit_tray_error(&app_handle, err);
                }
                app_handle.exit(0);
            });
        }
    }
}

/// Initializes the system tray icon, tooltip, menu, and click handlers during Tauri setup.
#[cfg(desktop)]
pub fn setup_tray(app: &AppHandle, initial_status: &EngineStatus) -> tauri::Result<()> {
    let presentation = map_engine_status(initial_status);
    let icon = icon_for_state(presentation.state)?;
    let menu = build_tauri_menu(app, presentation.state)?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(&presentation.tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Err(err) = crate::show_main_window(app) {
                    emit_tray_error(app, err);
                }
            }
        })
        .build(app)?;

    Ok(())
}

/// Updates the tray icon, tooltip, and context menu on the main thread when the engine status changes.
#[cfg(desktop)]
pub fn update_tray(app: &AppHandle, status: &EngineStatus) {
    let presentation = map_engine_status(status);
    let app_handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || {
        let Some(tray) = app_handle.tray_by_id(TRAY_ID) else {
            return;
        };
        match icon_for_state(presentation.state) {
            Ok(icon) => {
                if let Err(err) = tray.set_icon(Some(icon)) {
                    eprintln!("[whisperkey] failed to update tray icon: {err}");
                }
            }
            Err(err) => {
                eprintln!("[whisperkey] failed to decode tray icon: {err}");
            }
        }
        if let Err(err) = tray.set_tooltip(Some(presentation.tooltip.as_str())) {
            eprintln!("[whisperkey] failed to update tray tooltip: {err}");
        }
        match build_tauri_menu(&app_handle, presentation.state) {
            Ok(menu) => {
                if let Err(err) = tray.set_menu(Some(menu)) {
                    eprintln!("[whisperkey] failed to update tray menu: {err}");
                }
            }
            Err(err) => {
                eprintln!("[whisperkey] failed to rebuild tray menu: {err}");
            }
        }
    }) {
        eprintln!("[whisperkey] failed to schedule tray update on main thread: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::EngineStateMachine;

    fn status_with(state: &str, message: Option<&str>) -> EngineStatus {
        EngineStatus {
            state: state.to_string(),
            model: None,
            gpu: None,
            message: message.map(str::to_string),
            percent: None,
        }
    }

    #[test]
    fn map_stopped_status_to_idle_and_tooltip() {
        let presentation = map_engine_status(&status_with("stopped", None));
        assert_eq!(presentation.state, TrayState::Idle);
        assert_eq!(presentation.tooltip, "WhispeRRust \u{2014} Idle (Game Mode)");
    }

    #[test]
    fn map_loading_status_to_loading_and_tooltip() {
        let presentation = map_engine_status(&status_with("loading", None));
        assert_eq!(presentation.state, TrayState::Loading);
        assert_eq!(presentation.tooltip, "WhispeRRust \u{2014} Loading model\u{2026}");
    }

    #[test]
    fn map_downloading_status_to_loading_icon_and_progress_tooltip() {
        let downloading = EngineStatus {
            state: "downloading".to_string(),
            model: Some("small".to_string()),
            gpu: None,
            message: None,
            percent: Some(42),
        };
        let presentation = map_engine_status(&downloading);
        assert_eq!(presentation.state, TrayState::Loading);
        assert_eq!(
            presentation.tooltip,
            "WhispeRRust \u{2014} Downloading small\u{2026} 42%"
        );

        let clamped_and_default = EngineStatus {
            state: "downloading".to_string(),
            model: None,
            gpu: None,
            message: None,
            percent: Some(120),
        };
        let fallback = map_engine_status(&clamped_and_default);
        assert_eq!(fallback.state, TrayState::Loading);
        assert_eq!(
            fallback.tooltip,
            "WhispeRRust \u{2014} Downloading model\u{2026} 100%"
        );
    }

    #[test]
    fn map_ready_status_to_ready_and_tooltip() {
        let status = EngineStatus {
            state: "ready".to_string(),
            model: Some("ggml-small.bin".to_string()),
            gpu: Some(true),
            message: None,
            percent: None,
        };
        let presentation = map_engine_status(&status);
        assert_eq!(presentation.state, TrayState::Ready);
        assert_eq!(presentation.tooltip, "WhispeRRust \u{2014} Ready");
    }

    #[test]
    fn map_error_status_with_reason_to_error_and_tooltip() {
        let presentation = map_engine_status(&status_with("error", Some("model file missing")));
        assert_eq!(presentation.state, TrayState::Error);
        assert_eq!(
            presentation.tooltip,
            "WhispeRRust \u{2014} Error: model file missing"
        );
    }

    #[test]
    fn map_error_status_handles_missing_blank_multiline_and_long_messages() {
        let missing = map_engine_status(&status_with("error", None));
        assert_eq!(missing.state, TrayState::Error);
        assert_eq!(missing.tooltip, "WhispeRRust \u{2014} Error: unknown error");

        let blank = map_engine_status(&status_with("error", Some("   \n\t  ")));
        assert_eq!(blank.state, TrayState::Error);
        assert_eq!(blank.tooltip, "WhispeRRust \u{2014} Error: unknown error");

        let multiline = map_engine_status(&status_with("error", Some("first line\nsecond line")));
        assert_eq!(multiline.state, TrayState::Error);
        assert_eq!(
            multiline.tooltip,
            "WhispeRRust \u{2014} Error: first line"
        );

        let long_msg = "x".repeat(150);
        let long = map_engine_status(&status_with("error", Some(&long_msg)));
        assert_eq!(long.state, TrayState::Error);
        let prefix = "WhispeRRust \u{2014} Error: ";
        assert!(long.tooltip.starts_with(prefix));
        let reason = &long.tooltip[prefix.len()..];
        assert!(reason.chars().count() <= 80);
        assert!(reason.ends_with('\u{2026}'));
        assert!(long.tooltip.chars().count() <= 127);
    }

    #[test]
    fn map_unknown_status_falls_back_to_error() {
        let presentation = map_engine_status(&status_with("unexpected", None));
        assert_eq!(presentation.state, TrayState::Error);
        assert!(presentation.tooltip.starts_with("WhispeRRust \u{2014} Error: "));
    }

    #[test]
    fn map_engine_status_matches_every_state_machine_variant() {
        let mut sm = EngineStateMachine::new();
        assert_eq!(map_engine_status(&sm.status_payload()).state, TrayState::Idle);

        sm.request_load();
        assert_eq!(
            map_engine_status(&sm.status_payload()).state,
            TrayState::Loading
        );

        sm.on_download_progress("small".to_string(), 33);
        let downloading = map_engine_status(&sm.status_payload());
        assert_eq!(downloading.state, TrayState::Loading);
        assert_eq!(
            downloading.tooltip,
            "WhispeRRust \u{2014} Downloading small\u{2026} 33%"
        );

        sm.on_download_complete();
        assert_eq!(
            map_engine_status(&sm.status_payload()).state,
            TrayState::Loading
        );

        sm.on_ready("ggml-small.bin".to_string(), true);
        assert_eq!(
            map_engine_status(&sm.status_payload()).state,
            TrayState::Ready
        );

        sm.on_spawn_error("spawn failed".to_string());
        let err = map_engine_status(&sm.status_payload());
        assert_eq!(err.state, TrayState::Error);
        assert_eq!(err.tooltip, "WhispeRRust \u{2014} Error: spawn failed");
    }

    #[test]
    fn menu_model_for_idle_and_error_shows_load_model_first() {
        let expected = vec![
            TrayMenuEntry::Item {
                action: TrayMenuAction::LoadModel,
                label: "Load model",
            },
            TrayMenuEntry::Item {
                action: TrayMenuAction::Show,
                label: "Show WhispeRRust",
            },
            TrayMenuEntry::Item {
                action: TrayMenuAction::Settings,
                label: "Settings",
            },
            TrayMenuEntry::Separator,
            TrayMenuEntry::Item {
                action: TrayMenuAction::Quit,
                label: "Quit",
            },
        ];

        assert_eq!(build_menu_model(TrayState::Idle), expected);
        assert_eq!(build_menu_model(TrayState::Error), expected);
    }

    #[test]
    fn menu_model_for_loading_and_ready_shows_game_mode_first() {
        let expected = vec![
            TrayMenuEntry::Item {
                action: TrayMenuAction::GameMode,
                label: "Game Mode (unload model)",
            },
            TrayMenuEntry::Item {
                action: TrayMenuAction::Show,
                label: "Show WhispeRRust",
            },
            TrayMenuEntry::Item {
                action: TrayMenuAction::Settings,
                label: "Settings",
            },
            TrayMenuEntry::Separator,
            TrayMenuEntry::Item {
                action: TrayMenuAction::Quit,
                label: "Quit",
            },
        ];

        assert_eq!(build_menu_model(TrayState::Loading), expected);
        assert_eq!(build_menu_model(TrayState::Ready), expected);
    }

    #[test]
    fn menu_action_ids_round_trip() {
        for action in [
            TrayMenuAction::LoadModel,
            TrayMenuAction::GameMode,
            TrayMenuAction::Show,
            TrayMenuAction::Settings,
            TrayMenuAction::Quit,
        ] {
            assert_eq!(TrayMenuAction::from_id(action.id()), Some(action));
        }
        assert_eq!(TrayMenuAction::from_id("unknown"), None);
    }

    #[test]
    fn embedded_tray_icons_decode_as_valid_png_images() {
        for state in [
            TrayState::Idle,
            TrayState::Loading,
            TrayState::Ready,
            TrayState::Error,
        ] {
            let img = tauri::image::Image::from_bytes(icon_png_bytes(state))
                .expect("embedded tray PNG should decode cleanly");
            assert!(img.width() > 0 && img.height() > 0);
        }
    }
}
