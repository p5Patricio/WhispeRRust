//! Pure hotkey state machine and desktop global-shortcut binding for F9 (PTT) and F10 (toggle).

use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::unbounded;
#[cfg(desktop)]
use tauri::{AppHandle, Emitter};
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{Builder, Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use wk_audio::Recorder;

use crate::recording;
use crate::sidecar::{EventSink, SidecarTranscriber};
use crate::state::HotkeyErrorEvent;

/// Logical hotkey identifiers supported by WhispeRRust.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyId {
    Ptt,
    Toggle,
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

/// Pure state machine governing push-to-talk and toggle hotkey transitions.
#[derive(Debug, Default)]
pub struct HotkeyStateMachine {
    mode: ActiveMode,
    toggle_key_down: bool,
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
        }
    }

    /// Resets any active recording mode back to idle without altering key-down tracking.
    pub fn reset_active(&mut self) {
        self.mode = ActiveMode::Idle;
    }
}

#[derive(Debug, Clone, Copy)]
enum HotkeyWork {
    Start,
    Stop,
}

#[cfg(desktop)]
fn emit_hotkey_error(app: &AppHandle, message: String) {
    if let Err(err) = app.emit("hotkey-error", HotkeyErrorEvent { message }) {
        eprintln!("[whisperkey] failed to emit hotkey-error: {err}");
    }
}

/// Registers F9 (push-to-talk) and F10 (toggle) global shortcuts and dispatches recording work off the event thread.
#[cfg(desktop)]
pub fn register_hotkeys(
    app: &AppHandle,
    sm: Arc<Mutex<HotkeyStateMachine>>,
    recorder: Arc<Recorder>,
    transcriber: SidecarTranscriber,
    sink: Arc<dyn EventSink>,
) {
    let (tx, rx) = unbounded::<HotkeyWork>();
    let worker_sm = Arc::clone(&sm);
    let worker_app = app.clone();
    let worker_transcriber = transcriber.clone();

    thread::Builder::new()
        .name("wk-hotkey-worker".to_string())
        .spawn(move || {
            while let Ok(work) = rx.recv() {
                match work {
                    HotkeyWork::Start => {
                        if let Err(err) = recording::start_recording(
                            recorder.as_ref(),
                            &worker_transcriber,
                            sink.as_ref(),
                        ) {
                            if let Ok(mut guard) = worker_sm.lock() {
                                guard.reset_active();
                            }
                            emit_hotkey_error(&worker_app, err);
                        }
                    }
                    HotkeyWork::Stop => {
                        if let Err(err) =
                            recording::stop_recording(recorder.as_ref(), sink.as_ref())
                        {
                            emit_hotkey_error(&worker_app, err);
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
            let hotkey_id = if shortcut.matches(Modifiers::empty(), Code::F9) {
                HotkeyId::Ptt
            } else if shortcut.matches(Modifiers::empty(), Code::F10) {
                HotkeyId::Toggle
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
        return;
    }

    let gs = app.global_shortcut();
    for (label, shortcut) in [
        ("F9", Shortcut::new(None, Code::F9)),
        ("F10", Shortcut::new(None, Code::F10)),
    ] {
        if let Err(err) = gs.register(shortcut) {
            let msg = format!("Failed to register global hotkey {label}: {err}");
            eprintln!("[whisperkey] {msg}");
            emit_hotkey_error(app, msg);
        }
    }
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
}
