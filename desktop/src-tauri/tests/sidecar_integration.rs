//! Integration tests for `SidecarManager` and Win32 Job Object lifecycle guarantees.

use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use whisperkey_desktop_lib::models::{HttpDownloader, HttpResponseStream, VramDetector};
use whisperkey_desktop_lib::sidecar::{EventSink, SidecarConfig, SidecarManager};
use whisperkey_desktop_lib::state::{
    EngineStatus, ModelDownloadEvent, RecordingEvent, TranscriptEvent,
};

#[derive(Default)]
struct RecordedEvents {
    statuses: Vec<EngineStatus>,
    downloads: Vec<ModelDownloadEvent>,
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

    fn downloads(&self) -> Vec<ModelDownloadEvent> {
        self.events.lock().unwrap().downloads.clone()
    }
}

impl EventSink for RecordingSink {
    fn emit_status(&self, status: EngineStatus) {
        let mut guard = self.events.lock().unwrap();
        guard.statuses.push(status);
        self.cv.notify_all();
    }

    fn emit_model_download(&self, event: ModelDownloadEvent) {
        let mut guard = self.events.lock().unwrap();
        guard.downloads.push(event);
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

struct FixedVram(Option<f64>);
impl VramDetector for FixedVram {
    fn total_vram_gb(&self) -> Option<f64> {
        self.0
    }
}

type IntegrationResponder = Box<dyn Fn(&str, usize) -> Result<HttpResponseStream, String> + Send + Sync>;

struct FakeHttpClient {
    calls: AtomicUsize,
    responder: IntegrationResponder,
}

impl FakeHttpClient {
    fn new<F>(responder: F) -> Arc<Self>
    where
        F: Fn(&str, usize) -> Result<HttpResponseStream, String> + Send + Sync + 'static,
    {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            responder: Box::new(responder),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl HttpDownloader for FakeHttpClient {
    fn get(&self, url: &str) -> Result<HttpResponseStream, String> {
        let attempt = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        (self.responder)(url, attempt)
    }
}

#[test]
fn missing_model_downloads_emits_progress_and_loads_sidecar() {
    let tmp = tempfile::tempdir().unwrap();
    let payload = b"fake-ggml-small-weights".to_vec();
    let payload_len = payload.len() as u64;
    let http = FakeHttpClient::new(move |_url, _attempt| {
        Ok(HttpResponseStream {
            content_length: Some(payload_len),
            reader: Box::new(Cursor::new(payload.clone())),
        })
    });

    let sink = RecordingSink::new();
    let cfg = SidecarConfig {
        binary_path: Some(fake_sidecar_binary()),
        extra_args: vec!["--mode=normal".to_string()],
        model_path: None,
        model_name: Some("auto".to_string()),
        models_home_dir: Some(tmp.path().to_path_buf()),
        vram_detector: Some(Arc::new(FixedVram(Some(8.0)))),
        http_client: Some(http.clone()),
        ..SidecarConfig::default()
    };
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("engine_load should succeed");
    let ready = sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(ready.state, "ready");
    assert_eq!(http.calls(), 1);

    let expected_model = tmp
        .path()
        .join(".whisperkey")
        .join("models")
        .join("ggml-small.bin");
    assert_eq!(
        std::fs::read(&expected_model).unwrap(),
        b"fake-ggml-small-weights"
    );

    let downloads = sink.downloads();
    assert!(!downloads.is_empty(), "expected model-download events");
    assert_eq!(downloads.last().unwrap().model, "small");
    assert_eq!(downloads.last().unwrap().percent, 100);
    assert!(
        sink.statuses().iter().any(|s| s.state == "downloading"),
        "expected downloading status in {:?}",
        sink.statuses()
    );
}

#[test]
fn existing_model_loads_without_network_access() {
    let tmp = tempfile::tempdir().unwrap();
    let models_dir = tmp.path().join(".whisperkey").join("models");
    std::fs::create_dir_all(&models_dir).unwrap();
    std::fs::write(models_dir.join("ggml-tiny.bin"), b"cached-model").unwrap();

    let http = FakeHttpClient::new(|_, _| panic!("network must not be called"));
    let sink = RecordingSink::new();
    let cfg = SidecarConfig {
        binary_path: Some(fake_sidecar_binary()),
        extra_args: vec!["--mode=normal".to_string()],
        model_path: None,
        model_name: Some("tiny".to_string()),
        models_home_dir: Some(tmp.path().to_path_buf()),
        vram_detector: Some(Arc::new(FixedVram(Some(24.0)))),
        http_client: Some(http.clone()),
        ..SidecarConfig::default()
    };
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(http.calls(), 0);
    assert!(sink.downloads().is_empty());
}

#[test]
fn three_download_failures_end_in_error_status_and_leave_no_bin() {
    let tmp = tempfile::tempdir().unwrap();
    let http = FakeHttpClient::new(|_url, _attempt| Err("DNS lookup failed".to_string()));
    let sink = RecordingSink::new();
    let cfg = SidecarConfig {
        binary_path: Some(fake_sidecar_binary()),
        extra_args: vec!["--mode=normal".to_string()],
        model_path: None,
        model_name: Some("base".to_string()),
        models_home_dir: Some(tmp.path().to_path_buf()),
        vram_detector: Some(Arc::new(FixedVram(Some(8.0)))),
        http_client: Some(http.clone()),
        ..SidecarConfig::default()
    };
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    let err = manager
        .engine_load()
        .expect_err("engine_load should fail after 3 download errors");
    let err_str = err.to_string();
    assert!(err_str.contains("base"), "err: {err_str}");
    assert!(err_str.contains("DNS lookup failed"), "err: {err_str}");
    assert_eq!(http.calls(), 3);

    let err_status = sink.wait_for_status("error", Duration::from_secs(5));
    let msg = err_status.message.unwrap_or_default();
    assert!(msg.contains("base"), "status message: {msg}");
    assert!(msg.contains("DNS lookup failed"), "status message: {msg}");

    let models_dir = tmp.path().join(".whisperkey").join("models");
    assert!(!models_dir.join("ggml-base.bin").exists());
    assert!(!models_dir.join("ggml-base.bin.part").exists());
}

#[test]
fn concurrent_engine_load_requests_start_only_one_download() {
    struct GateReader {
        started_tx: Option<crossbeam_channel::Sender<()>>,
        release_rx: crossbeam_channel::Receiver<()>,
        inner: Cursor<Vec<u8>>,
    }

    impl Read for GateReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if let Some(tx) = self.started_tx.take() {
                let _ = tx.send(());
                let _ = self.release_rx.recv();
            }
            self.inner.read(buf)
        }
    }

    let tmp = tempfile::tempdir().unwrap();
    let (started_tx, started_rx) = crossbeam_channel::bounded::<()>(1);
    let (release_tx, release_rx) = crossbeam_channel::bounded::<()>(1);
    let started_tx = Mutex::new(Some(started_tx));
    let payload = b"concurrent-model-bytes".to_vec();
    let payload_len = payload.len() as u64;

    let http = FakeHttpClient::new(move |_url, _attempt| {
        let tx = started_tx.lock().unwrap().take();
        Ok(HttpResponseStream {
            content_length: Some(payload_len),
            reader: Box::new(GateReader {
                started_tx: tx,
                release_rx: release_rx.clone(),
                inner: Cursor::new(payload.clone()),
            }),
        })
    });

    let sink = RecordingSink::new();
    let cfg = SidecarConfig {
        binary_path: Some(fake_sidecar_binary()),
        extra_args: vec!["--mode=normal".to_string()],
        model_path: None,
        model_name: Some("small".to_string()),
        models_home_dir: Some(tmp.path().to_path_buf()),
        vram_detector: Some(Arc::new(FixedVram(Some(8.0)))),
        http_client: Some(http.clone()),
        ..SidecarConfig::default()
    };
    let manager = Arc::new(SidecarManager::with_config(sink.clone(), cfg));

    let m1 = Arc::clone(&manager);
    let t1 = std::thread::spawn(move || m1.engine_load());

    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("first download should reach HTTP stream");

    // Second concurrent load request must return Ok(()) immediately without starting another download.
    manager
        .engine_load()
        .expect("concurrent engine_load should be a no-op");
    assert_eq!(http.calls(), 1);

    release_tx.send(()).unwrap();
    t1.join().unwrap().expect("first engine_load should succeed");

    sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(http.calls(), 1);
}
