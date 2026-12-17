//! Floating non-activating recording status overlay state machine, positioning math, and window controller.
//!
//! Known limitation: the overlay does not appear over exclusive-fullscreen games
//! (DirectX/OpenGL exclusive fullscreen). This is a Windows compositor limitation;
//! windowed and borderless-fullscreen modes work normally.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;
#[cfg(all(desktop, not(windows)))]
use tauri::PhysicalPosition;
#[cfg(desktop)]
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::config::OverlayConfig;
use crate::injection::UtteranceGate;
use crate::state::{EngineStatus, RecordingEvent, RecordingMode, TranscriptEvent};

/// Label of the secondary Tauri overlay window.
pub const OVERLAY_WINDOW_LABEL: &str = "overlay";

/// Pill background surface color (`whisperkey/overlay.py:30`).
pub const SURFACE_COLOR: &str = "#0B1020";
/// Pill border color (`whisperkey/overlay.py:31`).
pub const BORDER_COLOR: &str = "#1E293B";
/// Primary pill text color (`whisperkey/overlay.py:32`).
pub const TEXT_COLOR: &str = "#E6EDFB";
/// Muted pill text color (`whisperkey/overlay.py:33`).
pub const TEXT_MUTED_COLOR: &str = "#94A3B8";

/// Duration before `Cancelled` automatically hides (`whisperkey/overlay.py:63`).
pub const CANCELLED_AUTO_HIDE: Duration = Duration::from_millis(1200);
/// Duration before `Error` automatically hides (`whisperkey/overlay.py:62`).
pub const ERROR_AUTO_HIDE: Duration = Duration::from_millis(5000);
/// Elapsed threshold before `Transcribing` appends elapsed seconds (`whisperkey/overlay.py:60`).
pub const TRANSCRIBING_ELAPSED_AFTER: Duration = Duration::from_secs(3);

/// Margin from the horizontal screen/work-area edge in logical pixels (`whisperkey/overlay.py:69`).
pub const MARGIN_EDGE_LOGICAL: f64 = 20.0;
/// Margin from the taskbar work-area edge in logical pixels (`whisperkey/overlay.py:70`).
pub const MARGIN_TASKBAR_LOGICAL: f64 = 10.0;

/// Monotonic clock abstraction for deterministic overlay timing tests.
pub trait OverlayClock: Send + Sync {
    fn now(&self) -> Duration;
}

/// Production monotonic clock backed by `std::time::Instant`.
#[derive(Debug)]
pub struct MonotonicClock {
    origin: Instant,
}

impl MonotonicClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl OverlayClock for MonotonicClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// Logical visual states of the floating status pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayState {
    Listening,
    Recording,
    Transcribing,
    Preparing,
    Cancelled,
    Error,
    Hidden,
}

/// Visual tokens matching Python `whisperkey/overlay.py` `STATES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayVisualSpec {
    pub state: &'static str,
    pub text: &'static str,
    pub dot: &'static str,
    pub fg: &'static str,
    pub pulse: bool,
}

impl OverlayState {
    /// Returns the wire state name emitted to the overlay frontend.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Listening => "listening",
            Self::Recording => "recording",
            Self::Transcribing => "transcribing",
            Self::Preparing => "preparing",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
            Self::Hidden => "hidden",
        }
    }

    /// Returns the visual tokens for visible states, or `None` when `Hidden`.
    pub fn visual_spec(self) -> Option<OverlayVisualSpec> {
        match self {
            Self::Listening => Some(OverlayVisualSpec {
                state: "listening",
                text: "Listening",
                dot: "#3B82F6",
                fg: TEXT_COLOR,
                pulse: true,
            }),
            Self::Recording => Some(OverlayVisualSpec {
                state: "recording",
                text: "Recording",
                dot: "#60A5FA",
                fg: TEXT_COLOR,
                pulse: true,
            }),
            Self::Transcribing => Some(OverlayVisualSpec {
                state: "transcribing",
                text: "Transcribing",
                dot: "#38BDF8",
                fg: TEXT_COLOR,
                pulse: false,
            }),
            Self::Preparing => Some(OverlayVisualSpec {
                state: "preparing",
                text: "Preparing",
                dot: "#64748B",
                fg: TEXT_MUTED_COLOR,
                pulse: true,
            }),
            Self::Cancelled => Some(OverlayVisualSpec {
                state: "cancelled",
                text: "Cancelled",
                dot: "#64748B",
                fg: TEXT_MUTED_COLOR,
                pulse: false,
            }),
            Self::Error => Some(OverlayVisualSpec {
                state: "error",
                text: "Error",
                dot: "#F87171",
                fg: TEXT_COLOR,
                pulse: false,
            }),
            Self::Hidden => None,
        }
    }
}

/// Serializable payload emitted via the `overlay-state` event and `get_overlay_state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OverlayStateEvent {
    pub state: &'static str,
    pub text: String,
    pub elapsed_s: Option<u64>,
}

/// Pure state machine governing overlay transitions, auto-hide timers, and elapsed seconds.
#[derive(Debug)]
pub struct OverlayStateMachine<C: OverlayClock = MonotonicClock> {
    clock: C,
    state: OverlayState,
    active_epoch: Option<u64>,
    completed_epoch: Option<u64>,
    transcribing_epoch: Option<u64>,
    transcribing_started_at: Option<Duration>,
    last_reported_elapsed_s: Option<u64>,
    auto_hide_at: Option<Duration>,
}

impl<C: OverlayClock> OverlayStateMachine<C> {
    /// Creates an initially hidden [`OverlayStateMachine`] using `clock`.
    pub fn with_clock(clock: C) -> Self {
        Self {
            clock,
            state: OverlayState::Hidden,
            active_epoch: None,
            completed_epoch: None,
            transcribing_epoch: None,
            transcribing_started_at: None,
            last_reported_elapsed_s: None,
            auto_hide_at: None,
        }
    }

    /// Returns the current [`OverlayState`].
    pub fn state(&self) -> OverlayState {
        self.state
    }

    /// Returns the active recording utterance epoch, if currently recording.
    pub fn active_epoch(&self) -> Option<u64> {
        self.active_epoch
    }

    fn clear_transcribing(&mut self) {
        self.transcribing_epoch = None;
        self.transcribing_started_at = None;
        self.last_reported_elapsed_s = None;
    }

    fn enter_error(&mut self) {
        self.active_epoch = None;
        self.completed_epoch = None;
        self.clear_transcribing();
        self.state = OverlayState::Error;
        self.auto_hide_at = Some(self.clock.now() + ERROR_AUTO_HIDE);
    }

    /// Handles recording start, entering `Listening` (PTT) or `Recording` (toggle).
    pub fn on_recording_start(&mut self, mode: RecordingMode, epoch: Option<u64>) -> bool {
        let next = match mode {
            RecordingMode::Ptt => OverlayState::Listening,
            RecordingMode::Toggle => OverlayState::Recording,
        };
        let changed = self.state != next
            || self.active_epoch != epoch
            || self.transcribing_started_at.is_some()
            || self.auto_hide_at.is_some();
        self.clear_transcribing();
        self.completed_epoch = None;
        self.auto_hide_at = None;
        self.active_epoch = epoch;
        self.state = next;
        changed
    }

    /// Handles recording stop, transitioning to `Transcribing` unless already cancelled or completed.
    pub fn on_recording_stop(&mut self, was_cancelled: bool) -> bool {
        if !matches!(self.state, OverlayState::Listening | OverlayState::Recording) {
            return false;
        }
        let stopped_epoch = self.active_epoch.take();
        let already_completed =
            stopped_epoch.is_some() && stopped_epoch == self.completed_epoch.take();
        self.auto_hide_at = None;
        if was_cancelled || already_completed {
            self.clear_transcribing();
            self.state = OverlayState::Hidden;
            return true;
        }
        self.transcribing_epoch = stopped_epoch;
        self.transcribing_started_at = Some(self.clock.now());
        self.last_reported_elapsed_s = None;
        self.state = OverlayState::Transcribing;
        true
    }

    /// Handles explicit recording cancellation, showing `Cancelled` with 1.2 s auto-hide.
    pub fn on_recording_cancelled(&mut self) -> bool {
        self.active_epoch = None;
        self.completed_epoch = None;
        self.clear_transcribing();
        self.state = OverlayState::Cancelled;
        self.auto_hide_at = Some(self.clock.now() + CANCELLED_AUTO_HIDE);
        true
    }

    /// Handles an incoming transcript, hiding `Transcribing` once the matching utterance finishes.
    pub fn on_transcript(&mut self, chunk_id: u64, is_final: bool, is_cancelled: bool) -> bool {
        if is_cancelled || !is_final {
            return false;
        }
        let epoch = chunk_id >> 32;
        if matches!(self.state, OverlayState::Listening | OverlayState::Recording) {
            if self.active_epoch == Some(epoch) {
                self.completed_epoch = Some(epoch);
            }
            return false;
        }
        if self.state != OverlayState::Transcribing {
            return false;
        }
        if self
            .transcribing_epoch
            .is_some_and(|expected| expected != epoch)
        {
            return false;
        }
        self.clear_transcribing();
        self.auto_hide_at = None;
        self.state = OverlayState::Hidden;
        true
    }

    /// Handles a per-utterance transcription error, showing `Error` with 5 s auto-hide.
    pub fn on_transcription_error(&mut self, chunk_id: u64, is_cancelled: bool) -> bool {
        if is_cancelled {
            return false;
        }
        if matches!(self.state, OverlayState::Listening | OverlayState::Recording)
            && self
                .active_epoch
                .is_some_and(|active| active != (chunk_id >> 32))
        {
            return false;
        }
        self.enter_error();
        true
    }

    /// Handles a hotkey error or rejection, showing `Error` with 5 s auto-hide.
    pub fn on_hotkey_error(&mut self) -> bool {
        self.enter_error();
        true
    }

    /// Handles inference engine status updates while protecting active recordings from `Preparing`.
    pub fn on_engine_status(&mut self, status: &EngineStatus) -> bool {
        match status.state.as_str() {
            "loading" | "downloading" => {
                if matches!(
                    self.state,
                    OverlayState::Listening | OverlayState::Recording | OverlayState::Preparing
                ) {
                    return false;
                }
                self.active_epoch = None;
                self.completed_epoch = None;
                self.clear_transcribing();
                self.auto_hide_at = None;
                self.state = OverlayState::Preparing;
                true
            }
            "ready" => {
                if matches!(
                    self.state,
                    OverlayState::Preparing | OverlayState::Cancelled | OverlayState::Error
                ) {
                    self.active_epoch = None;
                    self.completed_epoch = None;
                    self.clear_transcribing();
                    self.auto_hide_at = None;
                    self.state = OverlayState::Hidden;
                    true
                } else {
                    false
                }
            }
            "stopped" => {
                if matches!(
                    self.state,
                    OverlayState::Preparing
                        | OverlayState::Listening
                        | OverlayState::Recording
                        | OverlayState::Transcribing
                ) {
                    self.active_epoch = None;
                    self.completed_epoch = None;
                    self.clear_transcribing();
                    self.auto_hide_at = None;
                    self.state = OverlayState::Hidden;
                    true
                } else {
                    false
                }
            }
            "error" => {
                self.enter_error();
                true
            }
            _ => false,
        }
    }

    /// Advances time-driven auto-hide and elapsed-second counters; returns `true` if snapshot changed.
    pub fn tick(&mut self) -> bool {
        let now = self.clock.now();
        match self.state {
            OverlayState::Cancelled | OverlayState::Error => {
                if self.auto_hide_at.is_some_and(|deadline| now >= deadline) {
                    self.auto_hide_at = None;
                    self.state = OverlayState::Hidden;
                    true
                } else {
                    false
                }
            }
            OverlayState::Transcribing => {
                let Some(started) = self.transcribing_started_at else {
                    return false;
                };
                let elapsed = now.saturating_sub(started);
                if elapsed < TRANSCRIBING_ELAPSED_AFTER {
                    return false;
                }
                let secs = elapsed.as_secs();
                if self.last_reported_elapsed_s != Some(secs) {
                    self.last_reported_elapsed_s = Some(secs);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Returns the delay until the next scheduled timer update, if any.
    pub fn next_wake_delay(&self) -> Option<Duration> {
        let now = self.clock.now();
        match self.state {
            OverlayState::Cancelled | OverlayState::Error => {
                self.auto_hide_at.map(|deadline| deadline.saturating_sub(now))
            }
            OverlayState::Transcribing => self.transcribing_started_at.map(|started| {
                let elapsed = now.saturating_sub(started);
                if elapsed < TRANSCRIBING_ELAPSED_AFTER {
                    TRANSCRIBING_ELAPSED_AFTER - elapsed
                } else {
                    Duration::from_secs(elapsed.as_secs() + 1).saturating_sub(elapsed)
                }
            }),
            _ => None,
        }
    }

    /// Builds the serializable [`OverlayStateEvent`] representing the current overlay presentation.
    pub fn snapshot(&self) -> OverlayStateEvent {
        match self.state {
            OverlayState::Hidden => OverlayStateEvent {
                state: "hidden",
                text: String::new(),
                elapsed_s: None,
            },
            OverlayState::Transcribing => {
                let elapsed_s = self.last_reported_elapsed_s;
                let text = match elapsed_s {
                    Some(secs) => format!("Transcribing {secs}s"),
                    None => "Transcribing".to_string(),
                };
                OverlayStateEvent {
                    state: "transcribing",
                    text,
                    elapsed_s,
                }
            }
            other => {
                let spec = other
                    .visual_spec()
                    .expect("non-hidden state always has a visual spec");
                OverlayStateEvent {
                    state: spec.state,
                    text: spec.text.to_string(),
                    elapsed_s: None,
                }
            }
        }
    }
}

/// Configured screen corner for the floating overlay pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayPosition {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl OverlayPosition {
    /// Parses `overlay.position` config string, defaulting unknown values to `BottomRight`.
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim() {
            "bottom-right" => Self::BottomRight,
            "bottom-left" => Self::BottomLeft,
            "top-right" => Self::TopRight,
            "top-left" => Self::TopLeft,
            _ => Self::BottomRight,
        }
    }
}

/// Monitor work area rectangle in physical pixels (screen excluding taskbar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

/// Computes the fixed logical window size large enough for the longest pill text at `font_size`.
pub fn overlay_window_logical_size(font_size: i64) -> (f64, f64) {
    let pt = font_size.clamp(8, 72) as f64;
    let px = pt * (96.0 / 72.0);
    let width = (px * 13.0 + 64.0).ceil().max(260.0);
    let height = (px * 1.6 + 22.0).ceil().max(48.0);
    (width, height)
}

/// Computes the physical `(x, y)` top-left window position inside `work_area` for `position`.
pub fn compute_corner_position(
    position: OverlayPosition,
    work_area: WorkArea,
    window_size: (u32, u32),
    scale_factor: f64,
) -> (i32, i32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let margin_edge = (MARGIN_EDGE_LOGICAL * scale).round() as i32;
    let margin_taskbar = (MARGIN_TASKBAR_LOGICAL * scale).round() as i32;

    let left = work_area.left;
    let top = work_area.top;
    let right = left.saturating_add(i32::try_from(work_area.width).unwrap_or(i32::MAX));
    let bottom = top.saturating_add(i32::try_from(work_area.height).unwrap_or(i32::MAX));
    let w = i32::try_from(window_size.0).unwrap_or(0);
    let h = i32::try_from(window_size.1).unwrap_or(0);

    match position {
        OverlayPosition::BottomRight => (right - w - margin_edge, bottom - h - margin_taskbar),
        OverlayPosition::BottomLeft => (left + margin_edge, bottom - h - margin_taskbar),
        OverlayPosition::TopRight => (right - w - margin_edge, top + margin_taskbar),
        OverlayPosition::TopLeft => (left + margin_edge, top + margin_taskbar),
    }
}

struct OverlayShared {
    sm: Mutex<OverlayStateMachine<MonotonicClock>>,
    wake: Condvar,
    shutdown: AtomicBool,
    position: OverlayPosition,
    logical_size: (f64, f64),
}

/// Runtime controller owning the secondary overlay window and timer thread.
pub struct OverlayController {
    #[cfg(desktop)]
    app: AppHandle,
    enabled: bool,
    shared: Option<Arc<OverlayShared>>,
    timer_handle: Mutex<Option<JoinHandle<()>>>,
}

impl OverlayController {
    /// Creates the overlay controller and, when `config.enabled` is true, creates the hidden overlay window.
    #[cfg(desktop)]
    pub fn new(app: AppHandle, config: OverlayConfig) -> Self {
        if !config.enabled {
            return Self {
                app,
                enabled: false,
                shared: None,
                timer_handle: Mutex::new(None),
            };
        }

        let position = OverlayPosition::from_config_str(&config.position);
        let logical_size = overlay_window_logical_size(config.font_size);

        if let Err(err) = create_overlay_window(&app, logical_size) {
            eprintln!("[whisperkey] failed to create overlay window: {err}");
            return Self {
                app,
                enabled: false,
                shared: None,
                timer_handle: Mutex::new(None),
            };
        }

        let shared = Arc::new(OverlayShared {
            sm: Mutex::new(OverlayStateMachine::with_clock(MonotonicClock::new())),
            wake: Condvar::new(),
            shutdown: AtomicBool::new(false),
            position,
            logical_size,
        });

        let timer_app = app.clone();
        let timer_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("wk-overlay-timer".to_string())
            .spawn(move || run_timer_loop(timer_app, timer_shared))
            .expect("failed to spawn overlay timer thread");

        Self {
            app,
            enabled: true,
            shared: Some(shared),
            timer_handle: Mutex::new(Some(handle)),
        }
    }

    #[cfg(not(desktop))]
    pub fn new(_app: tauri::AppHandle, _config: OverlayConfig) -> Self {
        Self {
            enabled: false,
            shared: None,
            timer_handle: Mutex::new(None),
        }
    }

    /// Returns whether the overlay is enabled and initialized.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Returns the latest overlay state snapshot (or `hidden` when disabled).
    pub fn current_snapshot(&self) -> OverlayStateEvent {
        let Some(shared) = &self.shared else {
            return OverlayStateEvent {
                state: "hidden",
                text: String::new(),
                elapsed_s: None,
            };
        };
        shared
            .sm
            .lock()
            .expect("overlay state mutex poisoned")
            .snapshot()
    }

    fn apply<F>(&self, update: F)
    where
        F: FnOnce(&mut OverlayStateMachine<MonotonicClock>) -> bool,
    {
        if !self.enabled {
            return;
        }
        let Some(shared) = &self.shared else {
            return;
        };
        let changed = {
            let mut guard = shared.sm.lock().expect("overlay state mutex poisoned");
            let changed = update(&mut guard);
            if changed {
                shared.wake.notify_one();
            }
            changed
        };
        if changed {
            #[cfg(desktop)]
            sync_window(&self.app, shared);
        }
    }

    /// Forwards an [`EngineStatus`] transition to the overlay state machine.
    pub fn on_engine_status(&self, status: &EngineStatus) {
        self.apply(|sm| sm.on_engine_status(status));
    }

    /// Forwards a [`RecordingEvent`] to the overlay, suppressing `Transcribing` if cancelled.
    pub fn on_recording(&self, event: RecordingEvent, gate: &UtteranceGate) {
        self.apply(|sm| {
            if event.active {
                sm.on_recording_start(event.mode.unwrap_or(RecordingMode::Ptt), event.epoch)
            } else {
                let was_cancelled = sm.active_epoch().is_some_and(|epoch| {
                    gate.is_cancelled(UtteranceGate::encode_chunk_id(epoch, 0))
                });
                sm.on_recording_stop(was_cancelled)
            }
        });
    }

    /// Forwards recording cancellation to the overlay state machine.
    pub fn on_recording_cancelled(&self) {
        self.apply(|sm| sm.on_recording_cancelled());
    }

    /// Forwards a transcript event (gated by `UtteranceGate`) to the overlay state machine.
    pub fn on_transcript(&self, event: &TranscriptEvent, gate: &UtteranceGate) {
        let cancelled = gate.is_cancelled(event.id);
        self.apply(|sm| sm.on_transcript(event.id, event.is_final, cancelled));
    }

    /// Forwards a chunk transcription error (gated by `UtteranceGate`) to the overlay state machine.
    pub fn on_transcription_error(&self, chunk_id: u64, gate: &UtteranceGate) {
        let cancelled = gate.is_cancelled(chunk_id);
        self.apply(|sm| sm.on_transcription_error(chunk_id, cancelled));
    }

    /// Forwards a hotkey error/rejection to the overlay state machine.
    pub fn on_hotkey_error(&self) {
        self.apply(|sm| sm.on_hotkey_error());
    }
}

impl Drop for OverlayController {
    fn drop(&mut self) {
        if let Some(shared) = &self.shared {
            shared.shutdown.store(true, Ordering::SeqCst);
            shared.wake.notify_all();
        }
        if let Ok(mut guard) = self.timer_handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(desktop)]
fn run_timer_loop(app: AppHandle, shared: Arc<OverlayShared>) {
    let mut guard = shared.sm.lock().expect("overlay state mutex poisoned");
    loop {
        if shared.shutdown.load(Ordering::SeqCst) {
            return;
        }
        if guard.tick() {
            drop(guard);
            sync_window(&app, &shared);
            guard = shared.sm.lock().expect("overlay state mutex poisoned");
            continue;
        }
        match guard.next_wake_delay() {
            Some(delay) if !delay.is_zero() => {
                let (next_guard, _) = shared
                    .wake
                    .wait_timeout(guard, delay)
                    .expect("overlay condvar poisoned");
                guard = next_guard;
            }
            Some(_) => {
                // Deadline already reached; loop immediately to tick.
                continue;
            }
            None => {
                guard = shared
                    .wake
                    .wait(guard)
                    .expect("overlay condvar poisoned");
            }
        }
    }
}

#[cfg(not(desktop))]
fn run_timer_loop(_app: tauri::AppHandle, _shared: Arc<OverlayShared>) {}

#[cfg(desktop)]
fn create_overlay_window(app: &AppHandle, logical_size: (f64, f64)) -> tauri::Result<()> {
    // Focus-stealing prevention (layer 1 - creation):
    // - `.visible(false)` prevents showing on startup.
    // - `.focused(false)` disables both tao initial focus and WebView2's `MoveFocus`.
    // - `.focusable(false)` causes tao on Windows to include `WS_EX_NOACTIVATE`.
    // - `set_ignore_cursor_events(true)` sets `WS_EX_TRANSPARENT | WS_EX_LAYERED` for click-through.
    // - `set_focus()` is NEVER called anywhere on this window.
    let window = WebviewWindowBuilder::new(
        app,
        OVERLAY_WINDOW_LABEL,
        WebviewUrl::App("overlay.html".into()),
    )
    .title("WhispeRRust Overlay")
    .visible(false)
    .focused(false)
    .focusable(false)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .inner_size(logical_size.0, logical_size.1)
    .build()?;

    if let Err(err) = window.set_ignore_cursor_events(true) {
        eprintln!("[whisperkey] failed to make overlay click-through: {err}");
    }

    #[cfg(windows)]
    apply_windows_no_activate_styles(&window);

    Ok(())
}

#[cfg(all(desktop, windows))]
fn apply_windows_no_activate_styles(window: &tauri::WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(raw_hwnd.0);
    // SAFETY: `hwnd` is a live top-level Win32 window handle owned by this Tauri window on the UI thread.
    unsafe {
        let current = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let desired = (current
            | WS_EX_NOACTIVATE.0
            | WS_EX_TOOLWINDOW.0
            | WS_EX_TOPMOST.0
            | WS_EX_TRANSPARENT.0)
            & !WS_EX_APPWINDOW.0;
        if desired != current {
            SetWindowLongW(hwnd, GWL_EXSTYLE, desired as i32);
        }
    }
}

#[cfg(desktop)]
fn sync_window(app: &AppHandle, shared: &Arc<OverlayShared>) {
    let app_handle = app.clone();
    let shared_ref = Arc::clone(shared);
    if let Err(err) = app.run_on_main_thread(move || {
        let snapshot = shared_ref
            .sm
            .lock()
            .expect("overlay state mutex poisoned")
            .snapshot();

        let Some(window) = app_handle.get_webview_window(OVERLAY_WINDOW_LABEL) else {
            return;
        };

        if let Err(err) = app_handle.emit_to(OVERLAY_WINDOW_LABEL, "overlay-state", &snapshot) {
            eprintln!("[whisperkey] failed to emit overlay-state: {err}");
        }

        if snapshot.state == "hidden" {
            hide_overlay_window(&window);
        } else {
            show_overlay_window_no_activate(
                &window,
                shared_ref.position,
                shared_ref.logical_size,
            );
        }
    }) {
        eprintln!("[whisperkey] failed to schedule overlay update on main thread: {err}");
    }
}

#[cfg(desktop)]
fn hide_overlay_window(window: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

        if let Ok(raw_hwnd) = window.hwnd() {
            // SAFETY: `raw_hwnd` is a valid Win32 window handle queried on the main UI thread.
            unsafe {
                let _ = ShowWindow(HWND(raw_hwnd.0), SW_HIDE);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window.hide();
    }
}

#[cfg(desktop)]
fn show_overlay_window_no_activate(
    window: &tauri::WebviewWindow,
    position: OverlayPosition,
    logical_size: (f64, f64),
) {
    let mut target_pos: Option<(i32, i32)> = None;
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let phys_size = window
            .outer_size()
            .map(|s| (s.width, s.height))
            .unwrap_or_else(|_| {
                (
                    (logical_size.0 * scale).round() as u32,
                    (logical_size.1 * scale).round() as u32,
                )
            });
        let work_area = WorkArea {
            left: area.position.x,
            top: area.position.y,
            width: area.size.width,
            height: area.size.height,
        };
        target_pos = Some(compute_corner_position(position, work_area, phys_size, scale));
    }

    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SW_SHOWNOACTIVATE,
        };

        // Focus-stealing prevention (layer 2 - show):
        // We MUST NOT call `tauri::WebviewWindow::show()` on Windows because tao 0.38 clears
        // `WindowFlags::MARKER_DONT_FOCUS` immediately after window creation, causing `window.show()`
        // to call `ShowWindow(hwnd, SW_SHOW)` and rewrite `GWL_EXSTYLE` (stripping `WS_EX_TOOLWINDOW`).
        // Instead, we enforce `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` and position + reveal directly via
        // `SetWindowPos(..., SWP_NOACTIVATE | SWP_SHOWWINDOW)` and `ShowWindow(hwnd, SW_SHOWNOACTIVATE)`.
        apply_windows_no_activate_styles(window);
        if let Ok(raw_hwnd) = window.hwnd() {
            let hwnd = HWND(raw_hwnd.0);
            unsafe {
                if let Some((x, y)) = target_pos {
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        x,
                        y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                } else {
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Some((x, y)) = target_pos {
            let _ = window.set_position(tauri::Position::Physical(PhysicalPosition::new(x, y)));
        }
        let _ = window.show();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::injection::UtteranceGate;

    #[derive(Clone, Default)]
    struct FakeClock {
        now: Arc<Mutex<Duration>>,
    }

    impl FakeClock {
        fn new() -> Self {
            Self::default()
        }

        fn advance(&self, delta: Duration) {
            *self.now.lock().unwrap() += delta;
        }
    }

    impl OverlayClock for FakeClock {
        fn now(&self) -> Duration {
            *self.now.lock().unwrap()
        }
    }

    fn engine_status(state: &str) -> EngineStatus {
        EngineStatus {
            state: state.to_string(),
            model: None,
            gpu: None,
            message: None,
            percent: None,
        }
    }

    #[test]
    fn visual_specs_match_python_palette_texts_and_pulse_flags() {
        assert_eq!(SURFACE_COLOR, "#0B1020");
        assert_eq!(BORDER_COLOR, "#1E293B");
        assert_eq!(TEXT_COLOR, "#E6EDFB");
        assert_eq!(TEXT_MUTED_COLOR, "#94A3B8");

        assert_eq!(
            OverlayState::Listening.visual_spec(),
            Some(OverlayVisualSpec {
                state: "listening",
                text: "Listening",
                dot: "#3B82F6",
                fg: "#E6EDFB",
                pulse: true,
            })
        );
        assert_eq!(
            OverlayState::Recording.visual_spec(),
            Some(OverlayVisualSpec {
                state: "recording",
                text: "Recording",
                dot: "#60A5FA",
                fg: "#E6EDFB",
                pulse: true,
            })
        );
        assert_eq!(
            OverlayState::Transcribing.visual_spec(),
            Some(OverlayVisualSpec {
                state: "transcribing",
                text: "Transcribing",
                dot: "#38BDF8",
                fg: "#E6EDFB",
                pulse: false,
            })
        );
        assert_eq!(
            OverlayState::Preparing.visual_spec(),
            Some(OverlayVisualSpec {
                state: "preparing",
                text: "Preparing",
                dot: "#64748B",
                fg: "#94A3B8",
                pulse: true,
            })
        );
        assert_eq!(
            OverlayState::Cancelled.visual_spec(),
            Some(OverlayVisualSpec {
                state: "cancelled",
                text: "Cancelled",
                dot: "#64748B",
                fg: "#94A3B8",
                pulse: false,
            })
        );
        assert_eq!(
            OverlayState::Error.visual_spec(),
            Some(OverlayVisualSpec {
                state: "error",
                text: "Error",
                dot: "#F87171",
                fg: "#E6EDFB",
                pulse: false,
            })
        );
        assert_eq!(OverlayState::Hidden.visual_spec(), None);
    }

    #[test]
    fn recording_ptt_and_toggle_transition_through_transcribing_to_hidden_on_final() {
        let clock = FakeClock::new();
        let mut sm = OverlayStateMachine::with_clock(clock);

        assert_eq!(sm.state(), OverlayState::Hidden);

        assert!(sm.on_recording_start(RecordingMode::Ptt, Some(1)));
        assert_eq!(sm.state(), OverlayState::Listening);
        assert_eq!(sm.snapshot().text, "Listening");

        assert!(sm.on_recording_stop(false));
        assert_eq!(sm.state(), OverlayState::Transcribing);
        assert_eq!(sm.snapshot().text, "Transcribing");

        // Non-final transcript must keep Transcribing.
        let chunk0 = UtteranceGate::encode_chunk_id(1, 0);
        assert!(!sm.on_transcript(chunk0, false, false));
        assert_eq!(sm.state(), OverlayState::Transcribing);

        // Final transcript from an older/unrelated epoch must be ignored.
        let stale = UtteranceGate::encode_chunk_id(99, 0);
        assert!(!sm.on_transcript(stale, true, false));
        assert_eq!(sm.state(), OverlayState::Transcribing);

        // Final transcript for the stopped utterance hides the overlay.
        let final_chunk = UtteranceGate::encode_chunk_id(1, 1);
        assert!(sm.on_transcript(final_chunk, true, false));
        assert_eq!(sm.state(), OverlayState::Hidden);

        // Toggle mode uses Recording state.
        assert!(sm.on_recording_start(RecordingMode::Toggle, Some(2)));
        assert_eq!(sm.state(), OverlayState::Recording);
        assert_eq!(sm.snapshot().text, "Recording");
        assert!(sm.on_recording_stop(false));
        assert_eq!(sm.state(), OverlayState::Transcribing);
        assert!(sm.on_transcript(UtteranceGate::encode_chunk_id(2, 0), true, false));
        assert_eq!(sm.state(), OverlayState::Hidden);
    }

    #[test]
    fn transcribing_shows_elapsed_seconds_after_three_seconds() {
        let clock = FakeClock::new();
        let mut sm = OverlayStateMachine::with_clock(clock.clone());

        sm.on_recording_start(RecordingMode::Ptt, Some(1));
        sm.on_recording_stop(false);
        assert_eq!(sm.snapshot().text, "Transcribing");
        assert_eq!(sm.snapshot().elapsed_s, None);
        assert_eq!(sm.next_wake_delay(), Some(Duration::from_secs(3)));

        clock.advance(Duration::from_millis(2999));
        assert!(!sm.tick());
        assert_eq!(sm.snapshot().text, "Transcribing");
        assert_eq!(sm.snapshot().elapsed_s, None);
        assert_eq!(sm.next_wake_delay(), Some(Duration::from_millis(1)));

        clock.advance(Duration::from_millis(1));
        assert!(sm.tick());
        assert_eq!(sm.snapshot().text, "Transcribing 3s");
        assert_eq!(sm.snapshot().elapsed_s, Some(3));
        assert_eq!(sm.next_wake_delay(), Some(Duration::from_secs(1)));

        clock.advance(Duration::from_secs(1));
        assert!(sm.tick());
        assert_eq!(sm.snapshot().text, "Transcribing 4s");
        assert_eq!(sm.snapshot().elapsed_s, Some(4));
    }

    #[test]
    fn cancel_auto_hides_after_1200_ms_and_never_leaves_transcribing() {
        let clock = FakeClock::new();
        let mut sm = OverlayStateMachine::with_clock(clock.clone());
        let gate = UtteranceGate::new();

        let epoch = gate.begin_utterance();
        sm.on_recording_start(RecordingMode::Ptt, Some(epoch));
        let cancelled_chunk = UtteranceGate::encode_chunk_id(epoch, 0);
        gate.cancel_current();

        // Recording stop after cancel_current must not enter Transcribing.
        assert!(sm.on_recording_stop(gate.is_cancelled(cancelled_chunk)));
        assert_ne!(sm.state(), OverlayState::Transcribing);

        assert!(sm.on_recording_cancelled());
        assert_eq!(sm.state(), OverlayState::Cancelled);
        assert_eq!(sm.snapshot().text, "Cancelled");
        assert_eq!(sm.next_wake_delay(), Some(Duration::from_millis(1200)));

        // Late transcripts or errors for the cancelled epoch are ignored.
        assert!(!sm.on_transcript(cancelled_chunk, true, gate.is_cancelled(cancelled_chunk)));
        assert!(!sm.on_transcription_error(cancelled_chunk, gate.is_cancelled(cancelled_chunk)));
        assert_eq!(sm.state(), OverlayState::Cancelled);

        clock.advance(Duration::from_millis(1199));
        assert!(!sm.tick());
        assert_eq!(sm.state(), OverlayState::Cancelled);

        clock.advance(Duration::from_millis(1));
        assert!(sm.tick());
        assert_eq!(sm.state(), OverlayState::Hidden);
        assert_eq!(sm.next_wake_delay(), None);
    }

    #[test]
    fn errors_auto_hide_after_5000_ms() {
        let clock = FakeClock::new();
        let mut sm = OverlayStateMachine::with_clock(clock.clone());

        sm.on_recording_start(RecordingMode::Ptt, Some(1));
        sm.on_recording_stop(false);
        assert!(sm.on_transcription_error(UtteranceGate::encode_chunk_id(1, 0), false));
        assert_eq!(sm.state(), OverlayState::Error);
        assert_eq!(sm.snapshot().text, "Error");
        assert_eq!(sm.next_wake_delay(), Some(Duration::from_millis(5000)));

        clock.advance(Duration::from_millis(4999));
        assert!(!sm.tick());
        assert_eq!(sm.state(), OverlayState::Error);

        clock.advance(Duration::from_millis(1));
        assert!(sm.tick());
        assert_eq!(sm.state(), OverlayState::Hidden);

        assert!(sm.on_hotkey_error());
        assert_eq!(sm.state(), OverlayState::Error);
        clock.advance(Duration::from_millis(5000));
        assert!(sm.tick());
        assert_eq!(sm.state(), OverlayState::Hidden);
    }

    #[test]
    fn engine_status_transitions_and_preparing_rule_while_recording() {
        let clock = FakeClock::new();
        let mut sm = OverlayStateMachine::with_clock(clock.clone());

        // Loading and downloading map to Preparing and Ready hides.
        assert!(sm.on_engine_status(&engine_status("loading")));
        assert_eq!(sm.state(), OverlayState::Preparing);
        assert!(!sm.on_engine_status(&engine_status("downloading")));
        assert_eq!(sm.state(), OverlayState::Preparing);
        assert!(sm.on_engine_status(&engine_status("ready")));
        assert_eq!(sm.state(), OverlayState::Hidden);

        // Downloading from Hidden enters Preparing.
        assert!(sm.on_engine_status(&engine_status("downloading")));
        assert_eq!(sm.state(), OverlayState::Preparing);
        assert!(sm.on_engine_status(&engine_status("stopped")));
        assert_eq!(sm.state(), OverlayState::Hidden);

        // Preparing MUST NOT override an active Listening or Recording state.
        sm.on_recording_start(RecordingMode::Ptt, Some(1));
        assert!(!sm.on_engine_status(&engine_status("loading")));
        assert!(!sm.on_engine_status(&engine_status("downloading")));
        assert!(!sm.on_engine_status(&engine_status("ready")));
        assert_eq!(sm.state(), OverlayState::Listening);

        sm.on_recording_start(RecordingMode::Toggle, Some(2));
        assert!(!sm.on_engine_status(&engine_status("loading")));
        assert!(!sm.on_engine_status(&engine_status("downloading")));
        assert_eq!(sm.state(), OverlayState::Recording);

        // Engine error transitions to Error and auto-hides after 5s.
        assert!(sm.on_engine_status(&engine_status("error")));
        assert_eq!(sm.state(), OverlayState::Error);
        clock.advance(Duration::from_millis(5000));
        assert!(sm.tick());
        assert_eq!(sm.state(), OverlayState::Hidden);
    }

    #[test]
    fn corner_position_math_respects_all_four_corners_work_area_and_dpi_scale() {
        let work_area = WorkArea {
            left: 0,
            top: 0,
            width: 1920,
            height: 1040,
        };
        let win = (300, 56);

        assert_eq!(
            compute_corner_position(OverlayPosition::BottomRight, work_area, win, 1.0),
            (1920 - 300 - 20, 1040 - 56 - 10)
        );
        assert_eq!(
            compute_corner_position(OverlayPosition::BottomLeft, work_area, win, 1.0),
            (20, 1040 - 56 - 10)
        );
        assert_eq!(
            compute_corner_position(OverlayPosition::TopRight, work_area, win, 1.0),
            (1920 - 300 - 20, 10)
        );
        assert_eq!(
            compute_corner_position(OverlayPosition::TopLeft, work_area, win, 1.0),
            (20, 10)
        );

        // Non-zero work-area origin (taskbar on top/left) and 125% DPI scaling.
        // 20 * 1.25 = 25, 10 * 1.25 = 12.5 -> round() = 13.
        let shifted = WorkArea {
            left: 60,
            top: 40,
            width: 1860,
            height: 1000,
        };
        assert_eq!(
            compute_corner_position(OverlayPosition::BottomRight, shifted, win, 1.25),
            (60 + 1860 - 300 - 25, 40 + 1000 - 56 - 13)
        );
        assert_eq!(
            compute_corner_position(OverlayPosition::TopLeft, shifted, win, 1.25),
            (60 + 25, 40 + 13)
        );

        assert_eq!(
            OverlayPosition::from_config_str("bottom-right"),
            OverlayPosition::BottomRight
        );
        assert_eq!(
            OverlayPosition::from_config_str("bottom-left"),
            OverlayPosition::BottomLeft
        );
        assert_eq!(
            OverlayPosition::from_config_str("top-right"),
            OverlayPosition::TopRight
        );
        assert_eq!(
            OverlayPosition::from_config_str("top-left"),
            OverlayPosition::TopLeft
        );
        assert_eq!(
            OverlayPosition::from_config_str("unknown"),
            OverlayPosition::BottomRight
        );
    }

    #[test]
    fn empty_final_and_early_final_transcript_hide_overlay_without_stuck_transcribing() {
        let clock = FakeClock::new();
        let mut sm = OverlayStateMachine::with_clock(clock);

        // Normal empty-final after stop transitions Transcribing -> Hidden.
        assert!(sm.on_recording_start(RecordingMode::Ptt, Some(1)));
        assert!(sm.on_recording_stop(false));
        assert_eq!(sm.state(), OverlayState::Transcribing);
        assert!(sm.on_transcript(UtteranceGate::encode_chunk_id(1, 0), true, false));
        assert_eq!(sm.state(), OverlayState::Hidden);

        // Early empty-final racing ahead of on_recording_stop must prevent entering Transcribing.
        assert!(sm.on_recording_start(RecordingMode::Toggle, Some(2)));
        assert_eq!(sm.state(), OverlayState::Recording);
        assert!(!sm.on_transcript(UtteranceGate::encode_chunk_id(2, 0), true, false));
        assert!(sm.on_recording_stop(false));
        assert_eq!(sm.state(), OverlayState::Hidden);
    }
}
