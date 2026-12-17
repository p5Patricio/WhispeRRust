//! Integration tests for `SidecarManager` and Win32 Job Object lifecycle guarantees.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use whisperkey_desktop_lib::sidecar::{EventSink, SidecarConfig, SidecarManager};
use whisperkey_desktop_lib::state::{EngineStatus, RecordingEvent, TranscriptEvent};

#[derive(Default)]
struct RecordedEvents {
    statuses: Vec<EngineStatus>,
    transcripts: Vec<TranscriptEvent>,
    transcription_errors: Vec<(u64, String)>,
    stderr_lines: Vec<String>,
}

struct RecordingSink {
    events: Mutex<RecordedEvents>,
    cv: Condvar,
}

impl RecordingSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(RecordedEvents::default()),
            cv: Condvar::new(),
        })
    }

    fn wait_for_status(&self, target_state: &str, timeout: Duration) -> EngineStatus {
        let deadline = Instant::now() + timeout;
        let mut guard = self.events.lock().unwrap();
        loop {
            if let Some(found) = guard
                .statuses
                .iter()
                .rev()
                .find(|s| s.state == target_state)
                .cloned()
            {
                return found;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for status '{target_state}'; observed: {:?}",
                    guard.statuses
                );
            }
            let (next, _) = self.cv.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }

    fn wait_for_transcript(&self, timeout: Duration) -> TranscriptEvent {
        let deadline = Instant::now() + timeout;
        let mut guard = self.events.lock().unwrap();
        loop {
            if let Some(found) = guard.transcripts.last().cloned() {
                return found;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for transcript event; statuses={:?}, stderr={:?}",
                    guard.statuses, guard.stderr_lines
                );
            }
            let (next, _) = self.cv.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }

    fn wait_for_transcription_error(&self, timeout: Duration) -> (u64, String) {
        let deadline = Instant::now() + timeout;
        let mut guard = self.events.lock().unwrap();
        loop {
            if let Some(found) = guard.transcription_errors.last().cloned() {
                return found;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for transcription error; statuses={:?}, stderr={:?}",
                    guard.statuses, guard.stderr_lines
                );
            }
            let (next, _) = self.cv.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }

    fn statuses(&self) -> Vec<EngineStatus> {
        self.events.lock().unwrap().statuses.clone()
    }
}

impl EventSink for RecordingSink {
    fn emit_status(&self, status: EngineStatus) {
        let mut guard = self.events.lock().unwrap();
        guard.statuses.push(status);
        self.cv.notify_all();
    }

    fn emit_transcript(&self, event: TranscriptEvent) {
        let mut guard = self.events.lock().unwrap();
        guard.transcripts.push(event);
        self.cv.notify_all();
    }

    fn emit_recording(&self, _event: RecordingEvent) {}

    fn emit_transcription_error(&self, id: u64, message: String) {
        let mut guard = self.events.lock().unwrap();
        guard.transcription_errors.push((id, message));
        self.cv.notify_all();
    }

    fn log_stderr(&self, line: &str) {
        let mut guard = self.events.lock().unwrap();
        guard.stderr_lines.push(line.to_string());
        self.cv.notify_all();
    }
}

fn fake_sidecar_binary() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("support")
            .join("fake_sidecar.rs");
        let out_name = if cfg!(windows) {
            "fake_sidecar.exe"
        } else {
            "fake_sidecar"
        };
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(out_name);
        let status = std::process::Command::new("rustc")
            .arg("--edition=2021")
            .arg(&src)
            .arg("-o")
            .arg(&out)
            .status()
            .expect("failed to invoke rustc to build fake_sidecar");
        assert!(status.success(), "rustc failed compiling fake_sidecar");
        out
    })
    .clone()
}

fn test_config(mode: &str) -> SidecarConfig {
    SidecarConfig {
        binary_path: Some(fake_sidecar_binary()),
        extra_args: vec![format!("--mode={mode}")],
        model_path: Some(PathBuf::from("fake-model.bin")),
        ..SidecarConfig::default()
    }
}

#[cfg(windows)]
fn is_process_alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: `OpenProcess` with `PROCESS_QUERY_LIMITED_INFORMATION` only queries exit status.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code).is_ok();
        let _ = CloseHandle(handle);
        ok && exit_code == STILL_ACTIVE.0 as u32
    }
}

#[test]
fn game_mode_on_returns_only_after_child_exited() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(sink.clone(), test_config("hang"));

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));

    let pid = manager.child_pid().expect("child pid should be present");
    #[cfg(windows)]
    assert!(is_process_alive(pid), "child {pid} should be running");

    manager
        .game_mode_on()
        .expect("game_mode_on should succeed");

    #[cfg(windows)]
    assert!(
        !is_process_alive(pid),
        "child {pid} must already be dead when game_mode_on returns"
    );
    assert!(manager.child_pid().is_none());
    assert_eq!(manager.status().state, "stopped");
    let last_status = sink.statuses().pop().expect("status should be emitted");
    assert_eq!(last_status.state, "stopped");
}

#[test]
fn game_mode_on_while_loading_kills_child_and_emits_stopped() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(sink.clone(), test_config("slow-load"));

    manager.engine_load().expect("engine_load should start");
    assert_eq!(manager.status().state, "loading");
    let pid = manager.child_pid().expect("child pid should exist while loading");

    #[cfg(windows)]
    assert!(is_process_alive(pid));

    manager
        .game_mode_on()
        .expect("game_mode_on while loading should succeed");

    #[cfg(windows)]
    assert!(!is_process_alive(pid));
    assert_eq!(manager.status().state, "stopped");
    assert_eq!(sink.statuses().last().unwrap().state, "stopped");
}

#[test]
fn game_mode_off_while_ready_is_noop() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(sink.clone(), test_config("normal"));

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));
    let pid_before = manager.child_pid().expect("child pid should exist");

    manager
        .game_mode_off()
        .expect("game_mode_off while ready should be a no-op");

    assert_eq!(manager.child_pid(), Some(pid_before));
    assert_eq!(manager.status().state, "ready");
}

#[test]
fn transcribe_chunk_emits_transcript_event() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(sink.clone(), test_config("normal"));

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));

    manager
        .transcribe_chunk(7, &[0.25, -0.25], 16_000, true)
        .expect("transcribe_chunk should succeed");

    let event = sink.wait_for_transcript(Duration::from_secs(5));
    assert_eq!(
        event,
        TranscriptEvent {
            id: 7,
            text: "hello from fake".to_string(),
            inference_ms: 2,
            is_final: true,
        }
    );
}

#[test]
fn unexpected_exit_restarts_once_then_errors_on_second_crash() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(sink.clone(), test_config("crash"));

    manager.engine_load().expect("initial spawn should succeed");
    let err_status = sink.wait_for_status("error", Duration::from_secs(5));
    assert_eq!(err_status.state, "error");
    assert!(err_status.message.is_some());

    let statuses: Vec<String> = sink.statuses().into_iter().map(|s| s.state).collect();
    let loading_count = statuses.iter().filter(|s| s.as_str() == "loading").count();
    assert_eq!(
        loading_count, 2,
        "expected initial load + 1 restart before error; statuses={statuses:?}"
    );
}

#[cfg(windows)]
#[test]
fn job_object_kill_on_close_works_when_manager_dropped() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(sink.clone(), test_config("hang"));

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));

    let pid = manager.child_pid().expect("child pid should exist");
    assert!(is_process_alive(pid));

    let started = Instant::now();
    drop(manager);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "dropping SidecarManager took too long ({:?}); Job Object did not kill child",
        started.elapsed()
    );
    assert!(
        !is_process_alive(pid),
        "child {pid} should be dead after SidecarManager drop closes Job Object"
    );
}

#[cfg(windows)]
#[test]
fn job_object_direct_drop_terminates_assigned_process() {
    use std::process::{Command, Stdio};
    use whisperkey_desktop_lib::job::JobObject;

    let job = JobObject::new_kill_on_close().expect("JobObject creation failed");
    let mut child = Command::new(fake_sidecar_binary())
        .arg("--mode=slow-load")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn fake_sidecar");

    job.assign_child(&child)
        .expect("assign_child should succeed");
    let pid = child.id();
    assert!(is_process_alive(pid));
    assert!(
        child.try_wait().expect("try_wait failed").is_none(),
        "child should still be running before JobObject is dropped"
    );

    let started = Instant::now();
    drop(job);
    let _status = child.wait().expect("child.wait failed");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "child did not exit promptly when JobObject dropped"
    );
    assert!(!is_process_alive(pid));
}

#[test]
fn chunk_transcription_error_notifies_sink_and_keeps_engine_ready() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(sink.clone(), test_config("transcribe-error"));

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));

    manager
        .transcribe_chunk(99, &[0.1, -0.1, 0.2], 16_000, true)
        .expect("transcribe_chunk should succeed");

    let (err_id, err_msg) = sink.wait_for_transcription_error(Duration::from_secs(5));
    assert_eq!(err_id, 99);
    assert_eq!(err_msg, "simulated transcribe failure");
    assert_eq!(manager.status().state, "ready");
    assert!(manager.is_ready());
}
