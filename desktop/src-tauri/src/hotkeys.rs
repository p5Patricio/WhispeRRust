//! Pure hotkey state machine, Python-compatible shortcut parser, and desktop global-shortcut binding.

use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::unbounded;
#[cfg(desktop)]
use tauri::{AppHandle, Emitter};
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{
    Builder, Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
};
use wk_audio::Recorder;

use crate::config::{HotkeysConfig, ToggleKey};
use crate::injection::UtteranceGate;
use crate::recording;
use crate::sidecar::{EventSink, SidecarTranscriber};
use crate::state::HotkeyErrorEvent;

/// Logical hotkey identifiers supported by WhispeRRust.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyId {
    Ptt,
    Toggle,
    Cancel,
    LoadModel,
}

/// Physical key transition reported by the OS shortcut hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Pressed,
    Released,
}

/// Side effect requested by a [`HotkeyStateMachine`] transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    Start,
    Stop,
    Cancel,
    ToggleModel,
    Reject,
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ActiveMode {
    #[default]
    Idle,
    Ptt,
    Toggle,
}

/// Pure state machine governing push-to-talk, toggle, cancel, and load-model hotkey transitions.
#[derive(Debug, Default)]
pub struct HotkeyStateMachine {
    mode: ActiveMode,
    toggle_key_down: bool,
    load_model_key_down: bool,
}

impl HotkeyStateMachine {
    /// Creates an idle [`HotkeyStateMachine`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Processes a hotkey press/release event given current engine readiness.
    pub fn handle(&mut self, key: HotkeyId, state: KeyState, engine_ready: bool) -> HotkeyAction {
        match (key, state) {
            (HotkeyId::Ptt, KeyState::Pressed) => match self.mode {
                ActiveMode::Ptt | ActiveMode::Toggle => HotkeyAction::Ignore,
                ActiveMode::Idle if !engine_ready => HotkeyAction::Reject,
                ActiveMode::Idle => {
                    self.mode = ActiveMode::Ptt;
                    HotkeyAction::Start
                }
            },
            (HotkeyId::Ptt, KeyState::Released) => match self.mode {
                ActiveMode::Ptt => {
                    self.mode = ActiveMode::Idle;
                    HotkeyAction::Stop
                }
                ActiveMode::Idle | ActiveMode::Toggle => HotkeyAction::Ignore,
            },
            (HotkeyId::Toggle, KeyState::Pressed) => {
                if self.toggle_key_down {
                    return HotkeyAction::Ignore;
                }
                self.toggle_key_down = true;
                match self.mode {
                    ActiveMode::Ptt => HotkeyAction::Ignore,
                    ActiveMode::Toggle => {
                        self.mode = ActiveMode::Idle;
                        HotkeyAction::Stop
                    }
                    ActiveMode::Idle if !engine_ready => HotkeyAction::Reject,
                    ActiveMode::Idle => {
                        self.mode = ActiveMode::Toggle;
                        HotkeyAction::Start
                    }
                }
            }
            (HotkeyId::Toggle, KeyState::Released) => {
                self.toggle_key_down = false;
                HotkeyAction::Ignore
            }
            (HotkeyId::Cancel, KeyState::Pressed) => match self.mode {
                ActiveMode::Ptt | ActiveMode::Toggle => {
                    self.mode = ActiveMode::Idle;
                    HotkeyAction::Cancel
                }
                ActiveMode::Idle => HotkeyAction::Ignore,
            },
            (HotkeyId::Cancel, KeyState::Released) => HotkeyAction::Ignore,
            (HotkeyId::LoadModel, KeyState::Pressed) => {
                if self.load_model_key_down {
                    return HotkeyAction::Ignore;
                }
                self.load_model_key_down = true;
                match self.mode {
                    ActiveMode::Idle => HotkeyAction::ToggleModel,
                    ActiveMode::Ptt | ActiveMode::Toggle => HotkeyAction::Ignore,
                }
            }
            (HotkeyId::LoadModel, KeyState::Released) => {
                self.load_model_key_down = false;
                HotkeyAction::Ignore
            }
        }
    }

    /// Resets any active recording mode back to idle without altering key-down tracking.
    pub fn reset_active(&mut self) {
        self.mode = ActiveMode::Idle;
    }
}

#[cfg(desktop)]
fn parse_key_code(token: &str) -> Option<Code> {
    match token {
        "f1" => Some(Code::F1),
        "f2" => Some(Code::F2),
        "f3" => Some(Code::F3),
        "f4" => Some(Code::F4),
        "f5" => Some(Code::F5),
        "f6" => Some(Code::F6),
        "f7" => Some(Code::F7),
        "f8" => Some(Code::F8),
        "f9" => Some(Code::F9),
        "f10" => Some(Code::F10),
        "f11" => Some(Code::F11),
        "f12" => Some(Code::F12),
        "f13" => Some(Code::F13),
        "f14" => Some(Code::F14),
        "f15" => Some(Code::F15),
        "f16" => Some(Code::F16),
        "f17" => Some(Code::F17),
        "f18" => Some(Code::F18),
        "f19" => Some(Code::F19),
        "f20" => Some(Code::F20),
        "f21" => Some(Code::F21),
        "f22" => Some(Code::F22),
        "f23" => Some(Code::F23),
        "f24" => Some(Code::F24),
        "a" => Some(Code::KeyA),
        "b" => Some(Code::KeyB),
        "c" => Some(Code::KeyC),
        "d" => Some(Code::KeyD),
        "e" => Some(Code::KeyE),
        "f" => Some(Code::KeyF),
        "g" => Some(Code::KeyG),
        "h" => Some(Code::KeyH),
        "i" => Some(Code::KeyI),
        "j" => Some(Code::KeyJ),
        "k" => Some(Code::KeyK),
        "l" => Some(Code::KeyL),
        "m" => Some(Code::KeyM),
        "n" => Some(Code::KeyN),
        "o" => Some(Code::KeyO),
        "p" => Some(Code::KeyP),
        "q" => Some(Code::KeyQ),
        "r" => Some(Code::KeyR),
        "s" => Some(Code::KeyS),
        "t" => Some(Code::KeyT),
        "u" => Some(Code::KeyU),
        "v" => Some(Code::KeyV),
        "w" => Some(Code::KeyW),
        "x" => Some(Code::KeyX),
        "y" => Some(Code::KeyY),
        "z" => Some(Code::KeyZ),
        "0" => Some(Code::Digit0),
        "1" => Some(Code::Digit1),
        "2" => Some(Code::Digit2),
        "3" => Some(Code::Digit3),
        "4" => Some(Code::Digit4),
        "5" => Some(Code::Digit5),
        "6" => Some(Code::Digit6),
        "7" => Some(Code::Digit7),
        "8" => Some(Code::Digit8),
        "9" => Some(Code::Digit9),
        "esc" | "escape" => Some(Code::Escape),
        "space" => Some(Code::Space),
        "enter" | "return" => Some(Code::Enter),
        "tab" => Some(Code::Tab),
        "insert" | "ins" => Some(Code::Insert),
        "delete" | "del" => Some(Code::Delete),
        "home" => Some(Code::Home),
        "end" => Some(Code::End),
        "page_up" | "pageup" => Some(Code::PageUp),
        "page_down" | "pagedown" => Some(Code::PageDown),
        "pause" => Some(Code::Pause),
        "scroll_lock" | "scrolllock" => Some(Code::ScrollLock),
        "caps_lock" | "capslock" => Some(Code::CapsLock),
        "backspace" => Some(Code::Backspace),
        _ => None,
    }
}

#[cfg(desktop)]
fn parse_tokens<'a, I>(tokens: I, original: &str) -> Result<Shortcut, String>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut mods = Modifiers::empty();
    let mut main_key: Option<Code> = None;

    for raw in tokens {
        let token = raw.trim();
        if token.is_empty() {
            return Err(format!("invalid hotkey '{original}': empty key token"));
        }
        let lower = token.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "alt" => mods |= Modifiers::ALT,
            "win" | "cmd" | "super" | "meta" => mods |= Modifiers::META,
            _ => match parse_key_code(&lower) {
                Some(code) => {
                    if main_key.is_some() {
                        return Err(format!(
                            "invalid hotkey '{original}': multiple non-modifier keys"
                        ));
                    }
                    main_key = Some(code);
                }
                None => {
                    return Err(format!("unknown hotkey key '{token}' in '{original}'"));
                }
            },
        }
    }

    let code = main_key.ok_or_else(|| {
        format!("invalid hotkey '{original}': missing non-modifier key")
    })?;
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Ok(Shortcut::new(mods_opt, code))
}

/// Parses a Python-style hotkey string (e.g. `"f9"`, `"esc"`, `"ctrl+shift+space"`) into a [`Shortcut`].
#[cfg(desktop)]
pub fn parse_shortcut(spec: &str) -> Result<Shortcut, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("hotkey string must not be empty".to_string());
    }
    parse_tokens(trimmed.split('+'), spec)
}

/// Parses a [`ToggleKey`] (either a single string or a list of key strings) into a [`Shortcut`].
#[cfg(desktop)]
pub fn parse_toggle_shortcut(toggle: &ToggleKey) -> Result<Shortcut, String> {
    match toggle {
        ToggleKey::Single(spec) => parse_shortcut(spec),
        ToggleKey::Combo(keys) => {
            if keys.is_empty() {
                return Err("hotkey list must not be empty".to_string());
            }
            let joined = keys.join("+");
            parse_tokens(keys.iter().map(String::as_str), &joined)
        }
    }
}

/// Dynamically registers and unregisters the `hotkeys.cancel` shortcut so it only captures keys while recording.
#[derive(Clone, Default)]
pub struct CancelShortcutController {
    #[cfg(desktop)]
    shortcut: Option<Shortcut>,
    #[cfg(desktop)]
    registered: Arc<Mutex<bool>>,
}

impl CancelShortcutController {
    /// Creates a no-op controller with no cancel shortcut.
    pub fn disabled() -> Self {
        Self::default()
    }

    #[cfg(desktop)]
    fn new(shortcut: Option<Shortcut>) -> Self {
        Self {
            shortcut,
            registered: Arc::new(Mutex::new(false)),
        }
    }

    /// Registers the cancel global shortcut while a recording is active.
    #[cfg(desktop)]
    pub fn enable(&self, app: &AppHandle) {
        let Some(shortcut) = self.shortcut else {
            return;
        };
        let Ok(mut guard) = self.registered.lock() else {
            return;
        };
        if *guard {
            return;
        }
        if let Err(err) = app.global_shortcut().register(shortcut) {
            emit_hotkey_error(
                app,
                format!("Failed to register cancel hotkey: {err}"),
            );
            return;
        }
        *guard = true;
    }

    /// Unregisters the cancel global shortcut once recording stops or is cancelled.
    #[cfg(desktop)]
    pub fn disable(&self, app: &AppHandle) {
        let Some(shortcut) = self.shortcut else {
            return;
        };
        let Ok(mut guard) = self.registered.lock() else {
            return;
        };
        if !*guard {
            return;
        }
        if let Err(err) = app.global_shortcut().unregister(shortcut) {
            eprintln!("[whisperkey] failed to unregister cancel hotkey: {err}");
        }
        *guard = false;
    }

    #[cfg(not(desktop))]
    pub fn enable(&self, _app: &tauri::AppHandle) {}

    #[cfg(not(desktop))]
    pub fn disable(&self, _app: &tauri::AppHandle) {}
}

#[derive(Debug, Clone, Copy)]
enum HotkeyWork {
    Start,
    Stop,
    Cancel,
    ToggleModel,
}

#[cfg(desktop)]
fn emit_hotkey_error(app: &AppHandle, message: String) {
    if let Err(err) = app.emit("hotkey-error", HotkeyErrorEvent { message }) {
        eprintln!("[whisperkey] failed to emit hotkey-error: {err}");
    }
}

#[cfg(desktop)]
fn format_toggle_label(toggle: &ToggleKey) -> String {
    match toggle {
        ToggleKey::Single(s) => s.clone(),
        ToggleKey::Combo(keys) => keys.join("+"),
    }
}

#[cfg(desktop)]
fn resolve_unique_shortcut(
    app: &AppHandle,
    name: &str,
    label: &str,
    parsed: Result<Shortcut, String>,
    seen: &mut Vec<(&'static str, Shortcut)>,
    static_label: &'static str,
) -> Option<Shortcut> {
    match parsed {
        Ok(shortcut) => {
            if let Some((prev_name, _)) = seen.iter().find(|(_, existing)| *existing == shortcut) {
                let msg = format!(
                    "Duplicate hotkey '{label}' configured for {name} (conflicts with {prev_name}); skipping."
                );
                eprintln!("[whisperkey] {msg}");
                emit_hotkey_error(app, msg);
                None
            } else {
                seen.push((static_label, shortcut));
                Some(shortcut)
            }
        }
        Err(err) => {
            let msg = format!("Invalid hotkey '{label}' for {name}: {err}");
            eprintln!("[whisperkey] {msg}");
            emit_hotkey_error(app, msg);
            None
        }
    }
}

#[cfg(desktop)]
fn matches_shortcut(target: Option<Shortcut>, incoming: &Shortcut) -> bool {
    target.is_some_and(|expected| incoming.matches(expected.mods, expected.key))
}

/// Registers configured global shortcuts (`ptt`, `toggle`, `load_model_key`) and returns a [`CancelShortcutController`].
#[cfg(desktop)]
pub fn register_hotkeys(
    app: &AppHandle,
    hotkeys_cfg: &HotkeysConfig,
    sm: Arc<Mutex<HotkeyStateMachine>>,
    recorder: Arc<Recorder>,
    transcriber: SidecarTranscriber,
    sink: Arc<dyn EventSink>,
    gate: Arc<UtteranceGate>,
) -> CancelShortcutController {
    let mut seen: Vec<(&'static str, Shortcut)> = Vec::new();

    let ptt_shortcut = resolve_unique_shortcut(
        app,
        "hotkeys.ptt",
        &hotkeys_cfg.ptt,
        parse_shortcut(&hotkeys_cfg.ptt),
        &mut seen,
        "hotkeys.ptt",
    );

    let toggle_label = format_toggle_label(&hotkeys_cfg.toggle);
    let toggle_shortcut = resolve_unique_shortcut(
        app,
        "hotkeys.toggle",
        &toggle_label,
        parse_toggle_shortcut(&hotkeys_cfg.toggle),
        &mut seen,
        "hotkeys.toggle",
    );

    let load_model_shortcut = if hotkeys_cfg.load_model_key.trim().is_empty() {
        None
    } else {
        resolve_unique_shortcut(
            app,
            "hotkeys.load_model_key",
            &hotkeys_cfg.load_model_key,
            parse_shortcut(&hotkeys_cfg.load_model_key),
            &mut seen,
            "hotkeys.load_model_key",
        )
    };

    let cancel_shortcut = if hotkeys_cfg.cancel.trim().is_empty() {
        None
    } else {
        resolve_unique_shortcut(
            app,
            "hotkeys.cancel",
            &hotkeys_cfg.cancel,
            parse_shortcut(&hotkeys_cfg.cancel),
            &mut seen,
            "hotkeys.cancel",
        )
    };

    let cancel_ctrl = CancelShortcutController::new(cancel_shortcut);

    let (tx, rx) = unbounded::<HotkeyWork>();
    let worker_sm = Arc::clone(&sm);
    let worker_app = app.clone();
    let worker_transcriber = transcriber.clone();
    let worker_cancel_ctrl = cancel_ctrl.clone();
    let worker_gate = Arc::clone(&gate);

    thread::Builder::new()
        .name("wk-hotkey-worker".to_string())
        .spawn(move || {
            while let Ok(work) = rx.recv() {
                match work {
                    HotkeyWork::Start => {
                        match recording::start_recording(
                            recorder.as_ref(),
                            &worker_transcriber,
                            sink.as_ref(),
                        ) {
                            Ok(()) => worker_cancel_ctrl.enable(&worker_app),
                            Err(err) => {
                                if let Ok(mut guard) = worker_sm.lock() {
                                    guard.reset_active();
                                }
                                emit_hotkey_error(&worker_app, err);
                            }
                        }
                    }
                    HotkeyWork::Stop => {
                        worker_cancel_ctrl.disable(&worker_app);
                        if let Err(err) =
                            recording::stop_recording(recorder.as_ref(), sink.as_ref())
                        {
                            emit_hotkey_error(&worker_app, err);
                        }
                    }
                    HotkeyWork::Cancel => {
                        worker_cancel_ctrl.disable(&worker_app);
                        if let Err(err) = recording::cancel_recording(
                            recorder.as_ref(),
                            sink.as_ref(),
                            &worker_gate,
                        ) {
                            emit_hotkey_error(&worker_app, err);
                        }
                    }
                    HotkeyWork::ToggleModel => {
                        let res = if worker_transcriber.is_loaded_or_loading() {
                            worker_transcriber.game_mode_on()
                        } else {
                            worker_transcriber.game_mode_off()
                        };
                        if let Err(err) = res {
                            emit_hotkey_error(&worker_app, err.to_string());
                        }
                    }
                }
            }
        })
        .expect("failed to spawn hotkey worker thread");

    let handler_sm = Arc::clone(&sm);
    let handler_transcriber = transcriber;
    let plugin = Builder::new()
        .with_handler(move |app_handle, shortcut, event| {
            let hotkey_id = if matches_shortcut(ptt_shortcut, shortcut) {
                HotkeyId::Ptt
            } else if matches_shortcut(toggle_shortcut, shortcut) {
                HotkeyId::Toggle
            } else if matches_shortcut(cancel_shortcut, shortcut) {
                HotkeyId::Cancel
            } else if matches_shortcut(load_model_shortcut, shortcut) {
                HotkeyId::LoadModel
            } else {
                return;
            };

            let key_state = match event.state {
                ShortcutState::Pressed => KeyState::Pressed,
                ShortcutState::Released => KeyState::Released,
            };

            let engine_ready = handler_transcriber.is_ready();
            let action = {
                let mut guard = handler_sm.lock().expect("hotkey state mutex poisoned");
                guard.handle(hotkey_id, key_state, engine_ready)
            };

            match action {
                HotkeyAction::Start => {
                    let _ = tx.send(HotkeyWork::Start);
                }
                HotkeyAction::Stop => {
                    let _ = tx.send(HotkeyWork::Stop);
                }
                HotkeyAction::Cancel => {
                    let _ = tx.send(HotkeyWork::Cancel);
                }
                HotkeyAction::ToggleModel => {
                    let _ = tx.send(HotkeyWork::ToggleModel);
                }
                HotkeyAction::Reject => {
                    emit_hotkey_error(
                        app_handle,
                        "Cannot start recording: inference engine is not ready.".to_string(),
                    );
                }
                HotkeyAction::Ignore => {}
            }
        })
        .build();

    if let Err(err) = app.plugin(plugin) {
        let msg = format!("Failed to initialize global shortcut plugin: {err}");
        eprintln!("[whisperkey] {msg}");
        emit_hotkey_error(app, msg);
        return cancel_ctrl;
    }

    let gs = app.global_shortcut();
    // Register only idle-safe shortcuts here; cancel is registered dynamically while recording.
    for (label, maybe_shortcut) in [
        (hotkeys_cfg.ptt.as_str(), ptt_shortcut),
        (toggle_label.as_str(), toggle_shortcut),
        (hotkeys_cfg.load_model_key.as_str(), load_model_shortcut),
    ] {
        let Some(shortcut) = maybe_shortcut else {
            continue;
        };
        if let Err(err) = gs.register(shortcut) {
            let msg = format!("Failed to register global hotkey {label}: {err}");
            eprintln!("[whisperkey] {msg}");
            emit_hotkey_error(app, msg);
        }
    }

    cancel_ctrl
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ptt_press_starts_and_release_stops() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, true),
            HotkeyAction::Stop
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, true),
            HotkeyAction::Ignore
        );
    }

    #[test]
    fn ptt_auto_repeat_while_held_is_ignored() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, true),
            HotkeyAction::Stop
        );
    }

    #[test]
    fn toggle_press_starts_and_second_press_stops() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Stop
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, true),
            HotkeyAction::Ignore
        );
    }

    #[test]
    fn ptt_during_toggle_is_ignored() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Stop
        );
    }

    #[test]
    fn toggle_during_ptt_is_ignored() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, true),
            HotkeyAction::Stop
        );
    }

    #[test]
    fn not_ready_rejects_ptt_and_toggle() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, false),
            HotkeyAction::Reject
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, false),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, false),
            HotkeyAction::Reject
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, false),
            HotkeyAction::Ignore
        );
    }

    #[test]
    fn stop_works_even_if_engine_becomes_not_ready_mid_recording() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, false),
            HotkeyAction::Stop
        );

        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, false),
            HotkeyAction::Stop
        );
    }

    #[test]
    fn reset_active_returns_to_idle() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        sm.reset_active();
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
    }

    #[test]
    fn cancel_while_ptt_held_returns_cancel_and_returns_to_idle() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Cancel, KeyState::Pressed, true),
            HotkeyAction::Cancel
        );
        assert_eq!(
            sm.handle(HotkeyId::Cancel, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, true),
            HotkeyAction::Ignore
        );
    }

    #[test]
    fn cancel_while_toggle_on_returns_cancel_and_returns_to_idle() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Released, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Cancel, KeyState::Pressed, true),
            HotkeyAction::Cancel
        );
        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
    }

    #[test]
    fn cancel_while_idle_is_ignored() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::Cancel, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Cancel, KeyState::Released, true),
            HotkeyAction::Ignore
        );
    }

    #[test]
    fn load_model_key_while_idle_toggles_model_and_ignored_while_recording() {
        let mut sm = HotkeyStateMachine::new();
        assert_eq!(
            sm.handle(HotkeyId::LoadModel, KeyState::Pressed, false),
            HotkeyAction::ToggleModel
        );
        assert_eq!(
            sm.handle(HotkeyId::LoadModel, KeyState::Pressed, false),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::LoadModel, KeyState::Released, false),
            HotkeyAction::Ignore
        );

        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::LoadModel, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
        assert_eq!(
            sm.handle(HotkeyId::Ptt, KeyState::Released, true),
            HotkeyAction::Stop
        );

        assert_eq!(
            sm.handle(HotkeyId::Toggle, KeyState::Pressed, true),
            HotkeyAction::Start
        );
        assert_eq!(
            sm.handle(HotkeyId::LoadModel, KeyState::Pressed, true),
            HotkeyAction::Ignore
        );
    }

    #[cfg(desktop)]
    #[test]
    fn parser_parses_simple_keys_combos_lists_and_rejects_unknown_keys() {
        assert_eq!(parse_shortcut("f9").unwrap(), Shortcut::new(None, Code::F9));
        assert_eq!(parse_shortcut("f1").unwrap(), Shortcut::new(None, Code::F1));
        assert_eq!(
            parse_shortcut("f24").unwrap(),
            Shortcut::new(None, Code::F24)
        );
        assert_eq!(parse_shortcut("a").unwrap(), Shortcut::new(None, Code::KeyA));
        assert_eq!(parse_shortcut("z").unwrap(), Shortcut::new(None, Code::KeyZ));
        assert_eq!(
            parse_shortcut("0").unwrap(),
            Shortcut::new(None, Code::Digit0)
        );
        assert_eq!(
            parse_shortcut("9").unwrap(),
            Shortcut::new(None, Code::Digit9)
        );
        assert_eq!(
            parse_shortcut("esc").unwrap(),
            Shortcut::new(None, Code::Escape)
        );
        assert_eq!(
            parse_shortcut("escape").unwrap(),
            Shortcut::new(None, Code::Escape)
        );
        assert_eq!(
            parse_shortcut("space").unwrap(),
            Shortcut::new(None, Code::Space)
        );
        assert_eq!(
            parse_shortcut("enter").unwrap(),
            Shortcut::new(None, Code::Enter)
        );
        assert_eq!(
            parse_shortcut("tab").unwrap(),
            Shortcut::new(None, Code::Tab)
        );
        assert_eq!(
            parse_shortcut("insert").unwrap(),
            Shortcut::new(None, Code::Insert)
        );
        assert_eq!(
            parse_shortcut("delete").unwrap(),
            Shortcut::new(None, Code::Delete)
        );
        assert_eq!(
            parse_shortcut("home").unwrap(),
            Shortcut::new(None, Code::Home)
        );
        assert_eq!(
            parse_shortcut("end").unwrap(),
            Shortcut::new(None, Code::End)
        );
        assert_eq!(
            parse_shortcut("page_up").unwrap(),
            Shortcut::new(None, Code::PageUp)
        );
        assert_eq!(
            parse_shortcut("page_down").unwrap(),
            Shortcut::new(None, Code::PageDown)
        );
        assert_eq!(
            parse_shortcut("pause").unwrap(),
            Shortcut::new(None, Code::Pause)
        );
        assert_eq!(
            parse_shortcut("scroll_lock").unwrap(),
            Shortcut::new(None, Code::ScrollLock)
        );

        let combo = parse_shortcut("CTRL + Shift + Space").unwrap();
        assert_eq!(
            combo,
            Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space)
        );
        assert_eq!(
            parse_shortcut("alt+f10").unwrap(),
            Shortcut::new(Some(Modifiers::ALT), Code::F10)
        );
        assert_eq!(
            parse_shortcut("win+l").unwrap(),
            Shortcut::new(Some(Modifiers::META), Code::KeyL)
        );
        assert_eq!(
            parse_shortcut("cmd+shift+k").unwrap(),
            Shortcut::new(Some(Modifiers::META | Modifiers::SHIFT), Code::KeyK)
        );

        let from_list = parse_toggle_shortcut(&ToggleKey::Combo(vec![
            "ctrl".to_string(),
            "shift".to_string(),
            "space".to_string(),
        ]))
        .unwrap();
        assert_eq!(from_list, combo);

        let err = parse_shortcut("banana").unwrap_err();
        assert!(err.contains("banana"), "err: {err}");
        let err = parse_shortcut("ctrl+unknown_key").unwrap_err();
        assert!(err.contains("unknown_key"), "err: {err}");
        assert!(parse_shortcut("").is_err());
        assert!(parse_shortcut("ctrl+shift").is_err());
        assert!(parse_toggle_shortcut(&ToggleKey::Combo(vec![])).is_err());
    }
}
