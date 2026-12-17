//! Streaming text injection via clipboard save/poll/paste/restore on a dedicated worker thread.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use thiserror::Error;

use crate::state::TranscriptEvent;

/// Maximum clipboard text size (in bytes) eligible for save and restore (5 MB).
pub const CLIPBOARD_SIZE_LIMIT: usize = 5 * 1024 * 1024;
/// Interval between clipboard readback polls waiting for OS confirmation.
pub const CLIPBOARD_POLL_INTERVAL: Duration = Duration::from_millis(4);
/// Maximum wait before logging a warning and pasting anyway.
pub const CLIPBOARD_POLL_TIMEOUT: Duration = Duration::from_millis(500);
/// Delay after sending Ctrl+V before restoring the previous clipboard contents.
pub const RESTORE_DELAY: Duration = Duration::from_millis(120);

/// Errors returned by text injection operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum InjectionError {
    #[error("clipboard error: {0}")]
    Clipboard(String),
    #[error("paste keystroke injection failed: {0}")]
    PasteFailed(String),
    #[error("paste keystroke injection is not supported on this platform")]
    UnsupportedPlatform,
}

/// Abstraction over system clipboard access for unit testing without OS state.
pub trait Clipboard: Send {
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str) -> Result<(), InjectionError>;
}

/// Abstraction over OS paste shortcut synthesis (Ctrl+V on Windows).
pub trait PasteKeys: Send {
    fn send_paste(&mut self) -> Result<(), InjectionError>;
}

/// Monotonic clock and sleep abstraction for deterministic timing tests.
pub trait Clock: Send {
    fn now_monotonic(&self) -> Duration;
    fn sleep(&mut self, duration: Duration);
}

/// Injects a single non-empty text segment into the active window via clipboard + Ctrl+V.
pub fn inject_segment(
    text: &str,
    clipboard: &mut impl Clipboard,
    paste_keys: &mut impl PasteKeys,
    clock: &mut impl Clock,
) -> Result<(), InjectionError> {
    if text.is_empty() {
        return Ok(());
    }

    let previous = clipboard
        .get_text()
        .filter(|prev| prev.len() <= CLIPBOARD_SIZE_LIMIT);

    if let Err(err) = clipboard.set_text(text) {
        if let Some(prev) = previous {
            let _ = clipboard.set_text(&prev);
        }
        return Err(err);
    }

    let deadline = clock.now_monotonic() + CLIPBOARD_POLL_TIMEOUT;
    let mut confirmed = false;
    while clock.now_monotonic() < deadline {
        if clipboard.get_text().as_deref() == Some(text) {
            confirmed = true;
            break;
        }
        clock.sleep(CLIPBOARD_POLL_INTERVAL);
    }

    if !confirmed {
        eprintln!(
            "[whisperkey] clipboard did not confirm text within {} ms; pasting anyway",
            CLIPBOARD_POLL_TIMEOUT.as_millis()
        );
    }

    let paste_result = paste_keys.send_paste();
    if let Some(prev) = previous {
        if paste_result.is_ok() {
            clock.sleep(RESTORE_DELAY);
        }
        if let Err(restore_err) = clipboard.set_text(&prev) {
            eprintln!("[whisperkey] failed to restore clipboard: {restore_err}");
        }
    }

    paste_result
}

#[derive(Debug, Default)]
struct GateState {
    current_epoch: u64,
    cancelled_epochs: HashSet<u64>,
}

/// Coordinates utterance cancellation between audio forwarding, sidecar transcripts, and injection.
///
/// Chunks stream during recording, so text already pasted before a cancel stays in the target
/// window; any transcript of the cancelled utterance arriving after cancel is dropped here, while
/// transcripts from earlier already-stopped utterances remain unaffected.
#[derive(Debug, Default)]
pub struct UtteranceGate {
    state: Mutex<GateState>,
}

impl UtteranceGate {
    /// Creates an [`UtteranceGate`] starting at epoch 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a fresh utterance epoch and returns its identifier for production-time chunk stamping.
    pub fn begin_utterance(&self) -> u64 {
        let mut guard = self.state.lock().expect("utterance gate mutex poisoned");
        guard.current_epoch = guard.current_epoch.wrapping_add(1);
        guard.current_epoch
    }

    /// Encodes `(epoch, seq)` into a single 64-bit chunk/transcript identifier.
    pub fn encode_chunk_id(epoch: u64, seq: u64) -> u64 {
        (epoch << 32) | (seq & 0xFFFF_FFFF)
    }

    /// Stamps a chunk sequence number with the active utterance epoch in the upper 32 bits.
    pub fn stamp_chunk_id(&self, seq: u64) -> u64 {
        let guard = self.state.lock().expect("utterance gate mutex poisoned");
        Self::encode_chunk_id(guard.current_epoch, seq)
    }

    /// Returns `true` when `chunk_id` belongs to a cancelled utterance epoch.
    pub fn is_cancelled(&self, chunk_id: u64) -> bool {
        let epoch = chunk_id >> 32;
        let guard = self.state.lock().expect("utterance gate mutex poisoned");
        guard.cancelled_epochs.contains(&epoch)
    }

    /// Invalidates only the active utterance epoch and advances to a new epoch.
    pub fn cancel_current(&self) -> u64 {
        let mut guard = self.state.lock().expect("utterance gate mutex poisoned");
        let cancelled = guard.current_epoch;
        guard.cancelled_epochs.insert(cancelled);
        guard.current_epoch = guard.current_epoch.wrapping_add(1);
        cancelled
    }
}

/// Buffers transcript parts within one utterance, cleans them, and joins them once on `is_final`.
#[derive(Debug, Default)]
pub struct UtteranceJoiner {
    parts: Vec<String>,
}

impl UtteranceJoiner {
    /// Creates a fresh [`UtteranceJoiner`] at the start of an utterance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Discards any buffered non-final parts for a new or cancelled utterance.
    pub fn reset(&mut self) {
        self.parts.clear();
    }

    /// Buffers a cleaned transcript part and returns the joined utterance text only when `is_final` is true.
    pub fn next_segment(&mut self, text: &str, is_final: bool) -> Option<String> {
        let cleaned = crate::text_clean::clean_transcription(text);
        if !cleaned.is_empty() {
            self.parts.push(cleaned);
        }
        if !is_final {
            return None;
        }
        let parts = std::mem::take(&mut self.parts);
        let joined = crate::text_clean::join_cleaned_parts(&parts);
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    }
}

/// Outcome emitted once all parts of an utterance have been resolved at `is_final`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UtteranceOutcome {
    pub id: u64,
    pub text: String,
    pub inference_ms: u64,
    pub injected: bool,
}

/// Runs the sequential text injection loop, buffering non-final parts in order, dropping cancelled
/// utterances via `gate`, injecting once on `is_final`, and invoking `on_utterance_final` for every
/// non-cancelled final utterance (including empty ones).
pub fn run_injection_loop_with_outcomes<F>(
    rx: Receiver<TranscriptEvent>,
    clipboard: &mut impl Clipboard,
    paste_keys: &mut impl PasteKeys,
    clock: &mut impl Clock,
    gate: &UtteranceGate,
    mut on_utterance_final: F,
) where
    F: FnMut(UtteranceOutcome),
{
    let mut joiner = UtteranceJoiner::new();
    let mut last_epoch = 0u64;
    let mut total_inference_ms = 0u64;

    while let Ok(event) = rx.recv() {
        let epoch = event.id >> 32;
        if gate.is_cancelled(event.id) {
            if epoch == last_epoch {
                joiner.reset();
                total_inference_ms = 0;
            }
            continue;
        }
        if epoch != last_epoch {
            joiner.reset();
            total_inference_ms = 0;
            last_epoch = epoch;
        }

        total_inference_ms = total_inference_ms.saturating_add(event.inference_ms);
        let assembled = joiner.next_segment(&event.text, event.is_final);
        if !event.is_final {
            continue;
        }

        let inference_ms = std::mem::take(&mut total_inference_ms);
        let mut injected = false;
        let final_text = match assembled {
            Some(text) if !gate.is_cancelled(event.id) => {
                match inject_segment(&text, clipboard, paste_keys, clock) {
                    Ok(()) => {
                        injected = true;
                        text
                    }
                    Err(err) => {
                        eprintln!("[whisperkey] failed to inject transcript {}: {err}", event.id);
                        text
                    }
                }
            }
            _ => String::new(),
        };

        if !gate.is_cancelled(event.id) {
            on_utterance_final(UtteranceOutcome {
                id: event.id,
                text: final_text,
                inference_ms,
                injected,
            });
        }
    }
}

/// Runs the sequential text injection loop, dropping cancelled utterances via `gate`,
/// and invoking `on_utterance_complete` with the joined trimmed text of each injected utterance.
pub fn run_injection_loop_with_callbacks<F>(
    rx: Receiver<TranscriptEvent>,
    clipboard: &mut impl Clipboard,
    paste_keys: &mut impl PasteKeys,
    clock: &mut impl Clock,
    gate: &UtteranceGate,
    mut on_utterance_complete: F,
) where
    F: FnMut(String),
{
    run_injection_loop_with_outcomes(rx, clipboard, paste_keys, clock, gate, |outcome| {
        if outcome.injected && !outcome.text.is_empty() {
            on_utterance_complete(outcome.text);
        }
    });
}

/// Runs the sequential text injection loop, dropping cancelled utterances via `gate`.
pub fn run_injection_loop_with_gate(
    rx: Receiver<TranscriptEvent>,
    clipboard: &mut impl Clipboard,
    paste_keys: &mut impl PasteKeys,
    clock: &mut impl Clock,
    gate: &UtteranceGate,
) {
    run_injection_loop_with_callbacks(rx, clipboard, paste_keys, clock, gate, |_| {});
}

/// Runs the sequential text injection loop over a channel of [`TranscriptEvent`]s.
pub fn run_injection_loop(
    rx: Receiver<TranscriptEvent>,
    clipboard: &mut impl Clipboard,
    paste_keys: &mut impl PasteKeys,
    clock: &mut impl Clock,
) {
    let gate = UtteranceGate::new();
    run_injection_loop_with_gate(rx, clipboard, paste_keys, clock, &gate);
}

/// Production monotonic clock backed by `std::time::Instant` and `std::thread::sleep`.
pub struct SystemClock {
    epoch: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_monotonic(&self) -> Duration {
        self.epoch.elapsed()
    }

    fn sleep(&mut self, duration: Duration) {
        thread::sleep(duration);
    }
}

/// Production clipboard implementation backed by `arboard`.
#[derive(Default)]
pub struct ArboardClipboard {
    inner: Option<arboard::Clipboard>,
}

impl ArboardClipboard {
    pub fn new() -> Self {
        Self {
            inner: arboard::Clipboard::new().ok(),
        }
    }

    fn ensure_clipboard(&mut self) -> Result<&mut arboard::Clipboard, InjectionError> {
        if self.inner.is_none() {
            self.inner = Some(
                arboard::Clipboard::new()
                    .map_err(|e| InjectionError::Clipboard(e.to_string()))?,
            );
        }
        Ok(self.inner.as_mut().expect("clipboard initialized above"))
    }
}

impl Clipboard for ArboardClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.ensure_clipboard().ok()?.get_text().ok()
    }

    fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
        self.ensure_clipboard()?
            .set_text(text)
            .map_err(|e| InjectionError::Clipboard(e.to_string()))
    }
}

/// Windows paste synthesizer using Win32 `SendInput` for `Ctrl+V`.
#[cfg(windows)]
#[derive(Default)]
pub struct WindowsPasteKeys;

#[cfg(windows)]
impl PasteKeys for WindowsPasteKeys {
    fn send_paste(&mut self) -> Result<(), InjectionError> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
            KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_V,
        };

        fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            }
        }

        let inputs = [
            key_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
            key_input(VK_V, KEYBD_EVENT_FLAGS(0)),
            key_input(VK_V, KEYEVENTF_KEYUP),
            key_input(VK_CONTROL, KEYEVENTF_KEYUP),
        ];

        let cb_size = i32::try_from(std::mem::size_of::<INPUT>())
            .map_err(|e| InjectionError::PasteFailed(e.to_string()))?;
        // SAFETY: `inputs` is a contiguous array of initialized `INPUT` records with exact size `cb_size`.
        let sent = unsafe { SendInput(&inputs, cb_size) };
        if sent as usize != inputs.len() {
            return Err(InjectionError::PasteFailed(format!(
                "SendInput dispatched {sent} of {} events",
                inputs.len()
            )));
        }
        Ok(())
    }
}

/// Fallback paste implementation for non-Windows targets.
#[cfg(not(windows))]
#[derive(Default)]
pub struct UnsupportedPasteKeys;

#[cfg(not(windows))]
impl PasteKeys for UnsupportedPasteKeys {
    fn send_paste(&mut self) -> Result<(), InjectionError> {
        Err(InjectionError::UnsupportedPlatform)
    }
}

/// Dedicated background worker sequentially injecting transcripts without blocking the sidecar reader.
pub struct InjectionWorker {
    tx: Option<Sender<TranscriptEvent>>,
    handle: Option<JoinHandle<()>>,
}

impl InjectionWorker {
    /// Spawns the `"wk-text-injector"` worker thread and returns a handle for non-blocking enqueues.
    pub fn spawn() -> Self {
        Self::spawn_with_gate(Arc::new(UtteranceGate::new()))
    }

    /// Spawns the `"wk-text-injector"` worker thread wired to a shared [`UtteranceGate`].
    pub fn spawn_with_gate(gate: Arc<UtteranceGate>) -> Self {
        Self::spawn_with_callbacks(gate, |_| {})
    }

    /// Spawns the `"wk-text-injector"` worker thread wired to a shared [`UtteranceGate`]
    /// and a completion callback invoked after each non-cancelled utterance finishes injection.
    pub fn spawn_with_callbacks<F>(gate: Arc<UtteranceGate>, mut on_utterance_complete: F) -> Self
    where
        F: FnMut(String) + Send + 'static,
    {
        Self::spawn_with_outcomes(gate, move |outcome| {
            if outcome.injected && !outcome.text.is_empty() {
                on_utterance_complete(outcome.text);
            }
        })
    }

    /// Spawns the `"wk-text-injector"` worker thread wired to a shared [`UtteranceGate`]
    /// and a callback invoked with the [`UtteranceOutcome`] when each non-cancelled utterance completes.
    pub fn spawn_with_outcomes<F>(gate: Arc<UtteranceGate>, on_utterance_final: F) -> Self
    where
        F: FnMut(UtteranceOutcome) + Send + 'static,
    {
        let (tx, rx) = unbounded::<TranscriptEvent>();
        let handle = thread::Builder::new()
            .name("wk-text-injector".to_string())
            .spawn(move || {
                let mut clipboard = ArboardClipboard::new();
                #[cfg(windows)]
                let mut paste_keys = WindowsPasteKeys;
                #[cfg(not(windows))]
                let mut paste_keys = UnsupportedPasteKeys;
                let mut clock = SystemClock::new();
                run_injection_loop_with_outcomes(
                    rx,
                    &mut clipboard,
                    &mut paste_keys,
                    &mut clock,
                    &gate,
                    on_utterance_final,
                );
            })
            .expect("failed to spawn text injection worker thread");

        Self {
            tx: Some(tx),
            handle: Some(handle),
        }
    }

    /// Enqueues a transcript event for injection without blocking the caller.
    pub fn enqueue(&self, event: TranscriptEvent) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(event);
        }
    }
}

impl Drop for InjectionWorker {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Op {
        GetText,
        SetText(String),
        SendPaste,
        Sleep(Duration),
    }

    struct FakeClipboard {
        current: Option<String>,
        stale_reads_on_set: usize,
        stale_reads_remaining: usize,
        ops: Arc<Mutex<Vec<Op>>>,
    }

    impl FakeClipboard {
        fn new(initial: Option<&str>, ops: Arc<Mutex<Vec<Op>>>) -> Self {
            Self {
                current: initial.map(str::to_string),
                stale_reads_on_set: 0,
                stale_reads_remaining: 0,
                ops,
            }
        }
    }

    impl Clipboard for FakeClipboard {
        fn get_text(&mut self) -> Option<String> {
            self.ops.lock().unwrap().push(Op::GetText);
            if self.stale_reads_remaining > 0 {
                self.stale_reads_remaining -= 1;
                return Some("stale".to_string());
            }
            self.current.clone()
        }

        fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
            self.ops.lock().unwrap().push(Op::SetText(text.to_string()));
            self.current = Some(text.to_string());
            self.stale_reads_remaining = self.stale_reads_on_set;
            Ok(())
        }
    }

    struct FakePasteKeys {
        fail_with: Option<String>,
        pasted: Vec<String>,
        clipboard_snapshot: Arc<Mutex<Option<String>>>,
        ops: Arc<Mutex<Vec<Op>>>,
    }

    impl FakePasteKeys {
        fn new(ops: Arc<Mutex<Vec<Op>>>) -> Self {
            Self {
                fail_with: None,
                pasted: Vec::new(),
                clipboard_snapshot: Arc::new(Mutex::new(None)),
                ops,
            }
        }
    }

    impl PasteKeys for FakePasteKeys {
        fn send_paste(&mut self) -> Result<(), InjectionError> {
            self.ops.lock().unwrap().push(Op::SendPaste);
            if let Some(err) = &self.fail_with {
                return Err(InjectionError::PasteFailed(err.clone()));
            }
            if let Some(text) = self.clipboard_snapshot.lock().unwrap().clone() {
                self.pasted.push(text);
            }
            Ok(())
        }
    }

    struct FakeClock {
        now: Duration,
        ops: Arc<Mutex<Vec<Op>>>,
    }

    impl FakeClock {
        fn new(ops: Arc<Mutex<Vec<Op>>>) -> Self {
            Self {
                now: Duration::ZERO,
                ops,
            }
        }
    }

    impl Clock for FakeClock {
        fn now_monotonic(&self) -> Duration {
            self.now
        }

        fn sleep(&mut self, duration: Duration) {
            self.ops.lock().unwrap().push(Op::Sleep(duration));
            self.now += duration;
        }
    }

    #[test]
    fn inject_segment_call_order_save_set_poll_paste_wait_restore() {
        let ops = Arc::new(Mutex::new(Vec::new()));
        let mut clipboard = FakeClipboard::new(Some("old"), Arc::clone(&ops));
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        let mut clock = FakeClock::new(Arc::clone(&ops));

        inject_segment("hello", &mut clipboard, &mut paste, &mut clock).unwrap();

        assert_eq!(
            *ops.lock().unwrap(),
            vec![
                Op::GetText,
                Op::SetText("hello".to_string()),
                Op::GetText,
                Op::SendPaste,
                Op::Sleep(RESTORE_DELAY),
                Op::SetText("old".to_string()),
            ]
        );
        assert_eq!(clipboard.current.as_deref(), Some("old"));

        ops.lock().unwrap().clear();
        clipboard.stale_reads_on_set = 2;
        inject_segment("world", &mut clipboard, &mut paste, &mut clock).unwrap();
        assert_eq!(
            *ops.lock().unwrap(),
            vec![
                Op::GetText,
                Op::SetText("world".to_string()),
                Op::GetText,
                Op::Sleep(CLIPBOARD_POLL_INTERVAL),
                Op::GetText,
                Op::Sleep(CLIPBOARD_POLL_INTERVAL),
                Op::GetText,
                Op::SendPaste,
                Op::Sleep(RESTORE_DELAY),
                Op::SetText("old".to_string()),
            ]
        );
    }

    #[test]
    fn inject_segment_does_not_restore_clipboard_over_5mb() {
        let ops = Arc::new(Mutex::new(Vec::new()));
        let oversized = "a".repeat(CLIPBOARD_SIZE_LIMIT + 1);
        let mut clipboard = FakeClipboard::new(Some(&oversized), Arc::clone(&ops));
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        let mut clock = FakeClock::new(Arc::clone(&ops));

        inject_segment("hello", &mut clipboard, &mut paste, &mut clock).unwrap();

        assert_eq!(
            *ops.lock().unwrap(),
            vec![
                Op::GetText,
                Op::SetText("hello".to_string()),
                Op::GetText,
                Op::SendPaste,
            ]
        );
        assert_eq!(clipboard.current.as_deref(), Some("hello"));

        ops.lock().unwrap().clear();
        let exact_limit = "b".repeat(CLIPBOARD_SIZE_LIMIT);
        let mut exact_clipboard = FakeClipboard::new(Some(&exact_limit), Arc::clone(&ops));
        inject_segment("hello", &mut exact_clipboard, &mut paste, &mut clock).unwrap();
        assert_eq!(
            *ops.lock().unwrap(),
            vec![
                Op::GetText,
                Op::SetText("hello".to_string()),
                Op::GetText,
                Op::SendPaste,
                Op::Sleep(RESTORE_DELAY),
                Op::SetText(exact_limit),
            ]
        );
    }

    #[test]
    fn inject_segment_does_not_restore_non_text_clipboard() {
        let ops = Arc::new(Mutex::new(Vec::new()));
        let mut clipboard = FakeClipboard::new(None, Arc::clone(&ops));
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        let mut clock = FakeClock::new(Arc::clone(&ops));

        inject_segment("hello", &mut clipboard, &mut paste, &mut clock).unwrap();

        assert_eq!(
            *ops.lock().unwrap(),
            vec![
                Op::GetText,
                Op::SetText("hello".to_string()),
                Op::GetText,
                Op::SendPaste,
            ]
        );
        assert_eq!(clipboard.current.as_deref(), Some("hello"));
    }

    #[test]
    fn inject_segment_empty_text_is_noop_with_zero_clipboard_calls() {
        let ops = Arc::new(Mutex::new(Vec::new()));
        let mut clipboard = FakeClipboard::new(Some("old"), Arc::clone(&ops));
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        let mut clock = FakeClock::new(Arc::clone(&ops));

        inject_segment("", &mut clipboard, &mut paste, &mut clock).unwrap();

        assert!(ops.lock().unwrap().is_empty());
        assert_eq!(clipboard.current.as_deref(), Some("old"));
    }

    #[test]
    fn inject_segment_poll_timeout_still_pastes_and_restores() {
        let ops = Arc::new(Mutex::new(Vec::new()));
        let mut clipboard = FakeClipboard::new(Some("old"), Arc::clone(&ops));
        clipboard.stale_reads_on_set = usize::MAX;
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        let mut clock = FakeClock::new(Arc::clone(&ops));

        inject_segment("hello", &mut clipboard, &mut paste, &mut clock).unwrap();

        let recorded = ops.lock().unwrap();
        let poll_sleeps = recorded
            .iter()
            .filter(|op| **op == Op::Sleep(CLIPBOARD_POLL_INTERVAL))
            .count();
        assert_eq!(poll_sleeps, 125);
        assert!(recorded.contains(&Op::SendPaste));
        assert_eq!(
            recorded[recorded.len() - 3..],
            [
                Op::SendPaste,
                Op::Sleep(RESTORE_DELAY),
                Op::SetText("old".to_string()),
            ]
        );
        assert_eq!(clipboard.current.as_deref(), Some("old"));
    }

    #[test]
    fn inject_segment_paste_failure_still_restores_clipboard() {
        let ops = Arc::new(Mutex::new(Vec::new()));
        let mut clipboard = FakeClipboard::new(Some("old"), Arc::clone(&ops));
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        paste.fail_with = Some("SendInput blocked".to_string());
        let mut clock = FakeClock::new(Arc::clone(&ops));

        let err = inject_segment("hello", &mut clipboard, &mut paste, &mut clock)
            .expect_err("paste failure must propagate");
        assert!(matches!(err, InjectionError::PasteFailed(_)));
        assert_eq!(
            *ops.lock().unwrap(),
            vec![
                Op::GetText,
                Op::SetText("hello".to_string()),
                Op::GetText,
                Op::SendPaste,
                Op::SetText("old".to_string()),
            ]
        );
        assert_eq!(clipboard.current.as_deref(), Some("old"));
    }

    #[test]
    fn utterance_joiner_buffers_non_final_and_joins_on_final() {
        let mut joiner = UtteranceJoiner::new();
        assert_eq!(joiner.next_segment("Hello", false), None);
        assert_eq!(joiner.next_segment("world", false), None);
        assert_eq!(
            joiner.next_segment("!", true).as_deref(),
            Some("Hello world !")
        );
    }

    #[test]
    fn utterance_joiner_skips_empty_and_whitespace_segments() {
        let mut joiner = UtteranceJoiner::new();
        assert_eq!(joiner.next_segment("", false), None);
        assert_eq!(joiner.next_segment("Hello", false), None);
        assert_eq!(joiner.next_segment("   ", false), None);
        assert_eq!(
            joiner.next_segment("world", true).as_deref(),
            Some("Hello world")
        );
    }

    #[test]
    fn utterance_joiner_resets_after_is_final() {
        let mut joiner = UtteranceJoiner::new();
        assert_eq!(joiner.next_segment("Hello", true).as_deref(), Some("Hello"));
        assert_eq!(joiner.next_segment("Next", false), None);

        assert_eq!(joiner.next_segment("", true).as_deref(), Some("Next"));
        assert_eq!(joiner.next_segment("Fresh", true).as_deref(), Some("Fresh"));
        assert_eq!(joiner.next_segment("", true), None);
    }

    #[test]
    fn injection_worker_loop_processes_events_in_order() {
        struct RecordingClipboard {
            snapshot: Arc<Mutex<Option<String>>>,
        }

        impl Clipboard for RecordingClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.snapshot.lock().unwrap().clone()
            }

            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                *self.snapshot.lock().unwrap() = Some(text.to_string());
                Ok(())
            }
        }

        let ops = Arc::new(Mutex::new(Vec::new()));
        let snapshot = Arc::new(Mutex::new(Some("keep".to_string())));
        let mut clipboard = RecordingClipboard {
            snapshot: Arc::clone(&snapshot),
        };
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        paste.clipboard_snapshot = Arc::clone(&snapshot);
        let mut clock = FakeClock::new(ops);

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(TranscriptEvent {
            id: 1,
            text: "Hello".to_string(),
            inference_ms: 10,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: 2,
            text: "world".to_string(),
            inference_ms: 12,
            is_final: true,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: 3,
            text: "Again".to_string(),
            inference_ms: 11,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        run_injection_loop(rx, &mut clipboard, &mut paste, &mut clock);

        assert_eq!(paste.pasted, vec!["Hello world", "Again"]);
        assert_eq!(snapshot.lock().unwrap().as_deref(), Some("keep"));
    }

    #[test]
    fn multipart_utterance_strips_ellipses_and_nonspeech_and_pastes_once() {
        struct RecordingClipboard {
            snapshot: Arc<Mutex<Option<String>>>,
        }

        impl Clipboard for RecordingClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.snapshot.lock().unwrap().clone()
            }

            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                *self.snapshot.lock().unwrap() = Some(text.to_string());
                Ok(())
            }
        }

        let ops = Arc::new(Mutex::new(Vec::new()));
        let snapshot = Arc::new(Mutex::new(Some("keep".to_string())));
        let mut clipboard = RecordingClipboard {
            snapshot: Arc::clone(&snapshot),
        };
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        paste.clipboard_snapshot = Arc::clone(&snapshot);
        let mut clock = FakeClock::new(ops);
        let gate = UtteranceGate::new();
        let e1 = gate.begin_utterance();

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e1, 0),
            text: "Primera parte... [BLANK_AUDIO]".to_string(),
            inference_ms: 10,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e1, 1),
            text: "segunda parte…".to_string(),
            inference_ms: 15,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e1, 2),
            text: "(música) final.".to_string(),
            inference_ms: 12,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let mut completed = Vec::new();
        run_injection_loop_with_callbacks(
            rx,
            &mut clipboard,
            &mut paste,
            &mut clock,
            &gate,
            |text| completed.push(text),
        );

        assert_eq!(paste.pasted, vec!["Primera parte segunda parte final."]);
        assert_eq!(completed, vec!["Primera parte segunda parte final."]);
    }

    #[test]
    fn empty_or_nonspeech_final_utterance_emits_empty_outcome_with_zero_pastes() {
        let ops = Arc::new(Mutex::new(Vec::new()));
        let mut clipboard = FakeClipboard::new(Some("old"), Arc::clone(&ops));
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        let mut clock = FakeClock::new(Arc::clone(&ops));
        let gate = UtteranceGate::new();
        let e1 = gate.begin_utterance();
        let e2 = gate.begin_utterance();

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e1, 0),
            text: "".to_string(),
            inference_ms: 0,
            is_final: true,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e2, 0),
            text: "  [BLANK_AUDIO] (applause) ".to_string(),
            inference_ms: 9,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let mut outcomes = Vec::new();
        run_injection_loop_with_outcomes(
            rx,
            &mut clipboard,
            &mut paste,
            &mut clock,
            &gate,
            |outcome| outcomes.push(outcome),
        );

        assert!(ops.lock().unwrap().is_empty());
        assert_eq!(outcomes.len(), 2);
        assert!(!outcomes[0].injected);
        assert!(outcomes[0].text.is_empty());
        assert!(!outcomes[1].injected);
        assert!(outcomes[1].text.is_empty());
    }

    #[test]
    fn cancel_mid_utterance_discards_buffered_parts_and_keeps_next_clean() {
        struct RecordingClipboard {
            snapshot: Arc<Mutex<Option<String>>>,
        }

        impl Clipboard for RecordingClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.snapshot.lock().unwrap().clone()
            }

            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                *self.snapshot.lock().unwrap() = Some(text.to_string());
                Ok(())
            }
        }

        let ops = Arc::new(Mutex::new(Vec::new()));
        let snapshot = Arc::new(Mutex::new(Some("keep".to_string())));
        let mut clipboard = RecordingClipboard {
            snapshot: Arc::clone(&snapshot),
        };
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        paste.clipboard_snapshot = Arc::clone(&snapshot);
        let mut clock = FakeClock::new(ops);
        let gate = UtteranceGate::new();

        let e1 = gate.begin_utterance();
        let e1_part0 = UtteranceGate::encode_chunk_id(e1, 0);
        let e1_part1 = UtteranceGate::encode_chunk_id(e1, 1);

        let (tx, rx) = crossbeam_channel::unbounded();
        // Part 0 arrived before cancel, then user cancels, then part 1 arrives, then e2 runs.
        tx.send(TranscriptEvent {
            id: e1_part0,
            text: "Buffered before cancel".to_string(),
            inference_ms: 10,
            is_final: false,
        })
        .unwrap();
        gate.cancel_current();
        tx.send(TranscriptEvent {
            id: e1_part1,
            text: "after cancel".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();

        let e2 = gate.begin_utterance();
        tx.send(TranscriptEvent {
            id: UtteranceGate::encode_chunk_id(e2, 0),
            text: "Clean next".to_string(),
            inference_ms: 8,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let mut completed = Vec::new();
        run_injection_loop_with_callbacks(
            rx,
            &mut clipboard,
            &mut paste,
            &mut clock,
            &gate,
            |text| completed.push(text),
        );

        assert_eq!(paste.pasted, vec!["Clean next"]);
        assert_eq!(completed, vec!["Clean next"]);
    }

    #[test]
    fn injection_loop_drops_cancelled_utterance_and_resets_joiner_for_next_utterance() {
        struct RecordingClipboard {
            snapshot: Arc<Mutex<Option<String>>>,
        }

        impl Clipboard for RecordingClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.snapshot.lock().unwrap().clone()
            }

            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                *self.snapshot.lock().unwrap() = Some(text.to_string());
                Ok(())
            }
        }

        let ops = Arc::new(Mutex::new(Vec::new()));
        let snapshot = Arc::new(Mutex::new(Some("keep".to_string())));
        let mut clipboard = RecordingClipboard {
            snapshot: Arc::clone(&snapshot),
        };
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        paste.clipboard_snapshot = Arc::clone(&snapshot);
        let mut clock = FakeClock::new(ops);

        let gate = UtteranceGate::new();
        let id_before_cancel = gate.stamp_chunk_id(0);
        let id_dropped_after_cancel = gate.stamp_chunk_id(1);
        assert!(!gate.is_cancelled(id_before_cancel));

        gate.cancel_current();
        assert!(gate.is_cancelled(id_before_cancel));
        assert!(gate.is_cancelled(id_dropped_after_cancel));

        let id_next_utterance = gate.stamp_chunk_id(0);
        assert!(!gate.is_cancelled(id_next_utterance));

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(TranscriptEvent {
            id: id_before_cancel,
            text: "First".to_string(),
            inference_ms: 10,
            is_final: false,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: id_dropped_after_cancel,
            text: "should drop".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: id_next_utterance,
            text: "Fresh".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        run_injection_loop_with_gate(rx, &mut clipboard, &mut paste, &mut clock, &gate);
        assert_eq!(paste.pasted, vec!["Fresh"]);
        assert_eq!(snapshot.lock().unwrap().as_deref(), Some("keep"));
    }

    #[test]
    fn cancel_discards_only_current_utterance_and_keeps_earlier_stopped_utterance() {
        struct RecordingClipboard {
            snapshot: Arc<Mutex<Option<String>>>,
        }

        impl Clipboard for RecordingClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.snapshot.lock().unwrap().clone()
            }

            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                *self.snapshot.lock().unwrap() = Some(text.to_string());
                Ok(())
            }
        }

        let ops = Arc::new(Mutex::new(Vec::new()));
        let snapshot = Arc::new(Mutex::new(Some("keep".to_string())));
        let mut clipboard = RecordingClipboard {
            snapshot: Arc::clone(&snapshot),
        };
        let mut paste = FakePasteKeys::new(Arc::clone(&ops));
        paste.clipboard_snapshot = Arc::clone(&snapshot);
        let mut clock = FakeClock::new(ops);

        let gate = UtteranceGate::new();

        // Utterance 1 stops normally and is still being transcribed.
        let e1 = gate.begin_utterance();
        let id_e1 = UtteranceGate::encode_chunk_id(e1, 0);

        // Utterance 2 starts, then user cancels it.
        let e2 = gate.begin_utterance();
        let id_e2 = UtteranceGate::encode_chunk_id(e2, 0);
        gate.cancel_current();

        // Utterance 3 starts afterwards.
        let e3 = gate.begin_utterance();
        let id_e3 = UtteranceGate::encode_chunk_id(e3, 0);

        assert!(!gate.is_cancelled(id_e1), "earlier stopped utterance must not be cancelled");
        assert!(gate.is_cancelled(id_e2), "cancelled utterance must be dropped");
        assert!(!gate.is_cancelled(id_e3), "new utterance must not be cancelled");

        let (tx, rx) = crossbeam_channel::unbounded();
        tx.send(TranscriptEvent {
            id: id_e1,
            text: "Earlier".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: id_e2,
            text: "Cancelled".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: id_e3,
            text: "Next".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        run_injection_loop_with_gate(rx, &mut clipboard, &mut paste, &mut clock, &gate);
        assert_eq!(paste.pasted, vec!["Earlier", "Next"]);
        assert_eq!(snapshot.lock().unwrap().as_deref(), Some("keep"));
    }
}
