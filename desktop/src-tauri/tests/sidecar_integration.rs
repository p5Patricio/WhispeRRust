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

    fn wait_for_status_count(&self, target_state: &str, min_count: usize, timeout: Duration) -> EngineStatus {
        let deadline = Instant::now() + timeout;
        let mut guard = self.events.lock().unwrap();
        loop {
            let matches: Vec<&EngineStatus> = guard
                .statuses
                .iter()
                .filter(|s| s.state == target_state)
                .collect();
            if matches.len() >= min_count {
                return (*matches.last().unwrap()).clone();
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for {min_count}x '{target_state}'; observed: {:?}, stderr={:?}",
                    guard.statuses, guard.stderr_lines
                );
            }
            let (next, _) = self.cv.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }

    /// Asserts an exact stderr line count. Stderr is drained on its own thread, so lines may
    /// arrive after the status event that a test waited for.
    #[track_caller]
    fn assert_stderr_count(&self, needle: &str, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.count_stderr_containing(needle) < expected && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            self.count_stderr_containing(needle),
            expected,
            "stderr lines containing {needle:?}"
        );
    }

    fn wait_for_stderr_contains(&self, needle: &str, timeout: Duration) -> String {
        let deadline = Instant::now() + timeout;
        let mut guard = self.events.lock().unwrap();
        loop {
            if let Some(found) = guard
                .stderr_lines
                .iter()
                .find(|line| line.contains(needle))
                .cloned()
            {
                return found;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for stderr containing '{needle}'; stderr={:?}",
                    guard.stderr_lines
                );
            }
            let (next, _) = self.cv.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }

    fn count_stderr_containing(&self, needle: &str) -> usize {
        self.events
            .lock()
            .unwrap()
            .stderr_lines
            .iter()
            .filter(|line| line.contains(needle))
            .count()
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

fn dual_engine_config(
    device: &str,
    has_driver: bool,
    cuda_mode: &str,
    cpu_mode: &str,
) -> SidecarConfig {
    let bin = fake_sidecar_binary();
    SidecarConfig {
        binary_path: Some(bin.clone()),
        extra_args: vec![
            format!("--mode={cuda_mode}"),
            "--gpu=true".to_string(),
            "--tag=cuda".to_string(),
        ],
        cpu_binary_path: Some(bin),
        cpu_extra_args: Some(vec![
            format!("--mode={cpu_mode}"),
            "--gpu=false".to_string(),
            "--tag=cpu".to_string(),
        ]),
        model_path: Some(PathBuf::from("fake-model.bin")),
        device: Some(device.to_string()),
        cuda_driver_checker: Some(Arc::new(move || has_driver)),
        ..SidecarConfig::default()
    }
}

#[test]
fn device_selection_picks_cpu_or_cuda_binary_for_all_modes() {
    let cases = [
        ("cpu", true, false, "tag=cpu", "tag=cuda"),
        ("cuda", false, true, "tag=cuda", "tag=cpu"),
        ("auto", true, true, "tag=cuda", "tag=cpu"),
        ("auto", false, false, "tag=cpu", "tag=cuda"),
    ];

    for (device, has_driver, expected_gpu, expected_tag, forbidden_tag) in cases {
        let sink = RecordingSink::new();
        let manager = SidecarManager::with_config(
            sink.clone(),
            dual_engine_config(device, has_driver, "normal", "normal"),
        );

        manager.engine_load().expect("engine_load should succeed");
        let ready = sink.wait_for_status("ready", Duration::from_secs(5));
        assert_eq!(
            ready.gpu,
            Some(expected_gpu),
            "unexpected gpu flag for device={device}, has_driver={has_driver}"
        );
        assert_eq!(sink.count_stderr_containing(expected_tag), 1);
        assert_eq!(sink.count_stderr_containing(forbidden_tag), 0);
    }
}

#[test]
fn auto_falls_back_to_cpu_after_spawn_failure_without_error_status() {
    let sink = RecordingSink::new();
    let mut cfg = dual_engine_config("auto", true, "normal", "normal");
    cfg.binary_path = Some(PathBuf::from("nonexistent-wk-inference-cuda.exe"));
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager
        .engine_load()
        .expect("auto fallback to CPU should succeed after CUDA spawn failure");
    let ready = sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(ready.gpu, Some(false));
    assert!(
        !sink.statuses().iter().any(|s| s.state == "error"),
        "fallback must not emit an intermediate error status: {:?}",
        sink.statuses()
    );
    sink.assert_stderr_count("tag=cpu", 1);
    assert!(sink.count_stderr_containing("falling back to CPU engine") >= 1);
}

#[test]
fn auto_falls_back_to_cpu_after_early_exit_without_error_status() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        dual_engine_config("auto", true, "crash", "normal"),
    );

    manager.engine_load().expect("engine_load should succeed");
    let ready = sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(ready.gpu, Some(false));
    assert!(
        !sink.statuses().iter().any(|s| s.state == "error"),
        "fallback must not emit an intermediate error status: {:?}",
        sink.statuses()
    );
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 1);
}

#[test]
fn auto_falls_back_to_cpu_after_load_error_without_error_status() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        dual_engine_config("auto", true, "load-error", "normal"),
    );

    manager.engine_load().expect("engine_load should succeed");
    let ready = sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(ready.gpu, Some(false));
    assert!(
        !sink.statuses().iter().any(|s| s.state == "error"),
        "fallback must not emit an intermediate error status: {:?}",
        sink.statuses()
    );
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 1);
}

#[test]
fn auto_fallback_tries_cpu_once_and_errors_when_cpu_also_fails() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        dual_engine_config("auto", true, "load-error", "load-error"),
    );

    manager.engine_load().expect("engine_load spawn should succeed");
    let err = sink.wait_for_status("error", Duration::from_secs(5));
    assert_eq!(err.state, "error");
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 1);
}

#[test]
fn explicit_cuda_does_not_fall_back_on_spawn_failure_or_load_error() {
    // Spawn failure.
    let sink_spawn = RecordingSink::new();
    let mut cfg_spawn = dual_engine_config("cuda", true, "normal", "normal");
    cfg_spawn.binary_path = Some(PathBuf::from("nonexistent-wk-inference-cuda.exe"));
    let mgr_spawn = SidecarManager::with_config(sink_spawn.clone(), cfg_spawn);
    assert!(mgr_spawn.engine_load().is_err());
    assert_eq!(
        sink_spawn.wait_for_status("error", Duration::from_secs(5)).state,
        "error"
    );
    sink_spawn.assert_stderr_count("tag=cpu", 0);

    // Load error.
    let sink_load = RecordingSink::new();
    let mgr_load = SidecarManager::with_config(
        sink_load.clone(),
        dual_engine_config("cuda", true, "load-error", "normal"),
    );
    mgr_load.engine_load().expect("spawn should succeed");
    assert_eq!(
        sink_load.wait_for_status("error", Duration::from_secs(5)).state,
        "error"
    );
    sink_load.assert_stderr_count("tag=cuda", 1);
    sink_load.assert_stderr_count("tag=cpu", 0);
}

#[test]
fn crash_after_ready_restarts_same_cuda_engine_without_cpu_fallback() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        dual_engine_config("auto", true, "crash-on-transcribe", "normal"),
    );

    manager.engine_load().expect("engine_load should succeed");
    let first_ready = sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(first_ready.gpu, Some(true));

    manager
        .transcribe_chunk(1, &[0.1, -0.1], 16_000, true)
        .expect("transcribe_chunk should succeed");

    let second_ready = sink.wait_for_status_count("ready", 2, Duration::from_secs(5));
    assert_eq!(second_ready.gpu, Some(true));
    sink.assert_stderr_count("tag=cuda", 2);
    sink.assert_stderr_count("tag=cpu", 0);
}

#[test]
fn cuda_failure_is_remembered_for_session_and_cleared_when_device_changes() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        dual_engine_config("auto", true, "load-error", "normal"),
    );

    // First load falls back CUDA -> CPU.
    manager.engine_load().expect("first load should succeed");
    assert_eq!(
        sink.wait_for_status_count("ready", 1, Duration::from_secs(5))
            .gpu,
        Some(false)
    );
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 1);

    // Subsequent load remembers failure and goes straight to CPU.
    manager.game_mode_on().expect("game_mode_on should succeed");
    manager.engine_load().expect("second load should succeed");
    assert_eq!(
        sink.wait_for_status_count("ready", 2, Duration::from_secs(5))
            .gpu,
        Some(false)
    );
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 2);

    // Changing model.device clears session failure memory so CUDA is tried again.
    manager.update_runtime_config("auto".to_string(), "cuda".to_string(), None, None);
    manager.update_runtime_config("auto".to_string(), "auto".to_string(), None, None);
    manager.game_mode_on().expect("game_mode_on should succeed");
    manager.engine_load().expect("third load should succeed");
    assert_eq!(
        sink.wait_for_status_count("ready", 3, Duration::from_secs(5))
            .gpu,
        Some(false)
    );
    sink.assert_stderr_count("tag=cuda", 2);
    sink.assert_stderr_count("tag=cpu", 3);
}

#[test]
fn game_mode_off_clears_cuda_failure_only_when_leaving_game_mode() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        dual_engine_config("auto", true, "load-error", "normal"),
    );

    // First load falls back CUDA -> CPU and remembers the failure.
    manager.engine_load().expect("first load should succeed");
    assert_eq!(
        sink.wait_for_status_count("ready", 1, Duration::from_secs(5))
            .gpu,
        Some(false)
    );
    assert!(manager.will_use_cpu());
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 1);

    // Calling game_mode_off while already ready does not clear cuda_failed.
    manager
        .game_mode_off()
        .expect("game_mode_off while ready should be a no-op");
    assert!(manager.will_use_cpu());
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 1);

    // Turning Game Mode on keeps cuda_failed until Game Mode is turned off.
    manager.game_mode_on().expect("game_mode_on should succeed");
    assert!(manager.will_use_cpu());

    // Turning Game Mode off clears cuda_failed and retries CUDA once before falling back to CPU.
    manager
        .game_mode_off()
        .expect("game_mode_off from stopped should succeed");
    assert_eq!(
        sink.wait_for_status_count("ready", 2, Duration::from_secs(5))
            .gpu,
        Some(false)
    );
    assert!(
        !sink.statuses().iter().any(|s| s.state == "error"),
        "fallback must not emit an intermediate error status: {:?}",
        sink.statuses()
    );
    sink.assert_stderr_count("tag=cuda", 2);
    sink.assert_stderr_count("tag=cpu", 2);
}

#[test]
fn crash_after_ready_falls_back_to_cpu_when_restarted_cuda_fails_for_auto_only() {
    // Sub-case A: auto falls back to CPU once when the restarted CUDA load fails before ready.
    let tmp_auto = tempfile::tempdir().unwrap();
    let marker_auto = tmp_auto.path().join("cuda-seen");
    let sink_auto = RecordingSink::new();
    let mut cfg_auto = dual_engine_config(
        "auto",
        true,
        "crash-on-transcribe-then-crash-load",
        "normal",
    );
    cfg_auto
        .extra_args
        .push(format!("--marker={}", marker_auto.display()));
    let mgr_auto = SidecarManager::with_config(sink_auto.clone(), cfg_auto);

    mgr_auto.engine_load().expect("engine_load should succeed");
    let first_ready = sink_auto.wait_for_status_count("ready", 1, Duration::from_secs(5));
    assert_eq!(first_ready.gpu, Some(true));

    mgr_auto
        .transcribe_chunk(1, &[0.1, -0.1], 16_000, true)
        .expect("transcribe_chunk should succeed");

    let second_ready = sink_auto.wait_for_status_count("ready", 2, Duration::from_secs(5));
    assert_eq!(second_ready.gpu, Some(false));
    assert!(
        !sink_auto.statuses().iter().any(|s| s.state == "error"),
        "fallback must not emit an intermediate error status: {:?}",
        sink_auto.statuses()
    );
    sink_auto.assert_stderr_count("tag=cuda", 2);
    sink_auto.assert_stderr_count("tag=cpu", 1);
    assert!(mgr_auto.will_use_cpu());

    // Sub-case B: explicit cuda never falls back to CPU when the restarted CUDA load fails.
    let tmp_cuda = tempfile::tempdir().unwrap();
    let marker_cuda = tmp_cuda.path().join("cuda-seen");
    let sink_cuda = RecordingSink::new();
    let mut cfg_cuda = dual_engine_config(
        "cuda",
        true,
        "crash-on-transcribe-then-crash-load",
        "normal",
    );
    cfg_cuda
        .extra_args
        .push(format!("--marker={}", marker_cuda.display()));
    let mgr_cuda = SidecarManager::with_config(sink_cuda.clone(), cfg_cuda);

    mgr_cuda.engine_load().expect("engine_load should succeed");
    let cuda_ready = sink_cuda.wait_for_status_count("ready", 1, Duration::from_secs(5));
    assert_eq!(cuda_ready.gpu, Some(true));

    mgr_cuda
        .transcribe_chunk(1, &[0.1, -0.1], 16_000, true)
        .expect("transcribe_chunk should succeed");

    let err = sink_cuda.wait_for_status("error", Duration::from_secs(5));
    assert_eq!(err.state, "error");
    sink_cuda.assert_stderr_count("tag=cuda", 2);
    sink_cuda.assert_stderr_count("tag=cpu", 0);
}

#[test]
fn game_mode_during_fallback_stops_cpu_child_without_ready_or_error() {
    let sink = RecordingSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        dual_engine_config("auto", true, "crash", "slow-load"),
    );

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_stderr_contains("fake_sidecar slow-load started", Duration::from_secs(5));

    manager
        .game_mode_on()
        .expect("game_mode_on during fallback should succeed");

    assert!(manager.child_pid().is_none());
    assert_eq!(manager.status().state, "stopped");
    let statuses = sink.statuses();
    assert!(
        !statuses
            .iter()
            .any(|s| s.state == "ready" || s.state == "error"),
        "expected neither ready nor error after Game Mode during fallback: {statuses:?}"
    );
    assert_eq!(statuses.last().unwrap().state, "stopped");
}

#[test]
fn bundled_small_model_is_used_in_place_without_network_on_auto_load() {
    let home = tempfile::tempdir().unwrap();
    let exe = tempfile::tempdir().unwrap();
    let bundled_dir = exe.path().join("models");
    std::fs::create_dir_all(&bundled_dir).unwrap();
    std::fs::write(bundled_dir.join("ggml-small.bin"), b"bundled-small-weights").unwrap();

    let http = FakeHttpClient::new(|_, _| panic!("network must not be called"));
    let sink = RecordingSink::new();
    let cfg = SidecarConfig {
        binary_path: Some(fake_sidecar_binary()),
        extra_args: vec!["--mode=normal".to_string()],
        model_path: None,
        model_name: Some("auto".to_string()),
        device: Some("auto".to_string()),
        models_home_dir: Some(home.path().to_path_buf()),
        models_exe_dir: Some(exe.path().to_path_buf()),
        cuda_driver_checker: Some(Arc::new(|| true)),
        vram_detector: Some(Arc::new(FixedVram(Some(12.0)))),
        http_client: Some(http.clone()),
        ..SidecarConfig::default()
    };
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));
    assert_eq!(http.calls(), 0);
    assert!(sink.downloads().is_empty());
    assert!(!home
        .path()
        .join(".whisperkey")
        .join("models")
        .join("ggml-small.bin")
        .exists());
}

#[test]
fn auto_falls_back_to_cpu_when_cuda_load_times_out() {
    let sink = RecordingSink::new();
    let mut cfg = dual_engine_config("auto", true, "slow-load", "normal");
    cfg.cuda_load_timeout = Some(Duration::from_millis(500));
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("engine_load should succeed");
    let ready = sink.wait_for_status("ready", Duration::from_secs(10));
    assert_eq!(ready.gpu, Some(false));
    assert!(
        !sink.statuses().iter().any(|s| s.state == "error"),
        "fallback must not emit an intermediate error status: {:?}",
        sink.statuses()
    );
    sink.assert_stderr_count("tag=cuda", 1);
    sink.assert_stderr_count("tag=cpu", 1);
    sink.assert_stderr_count("falling back to CPU engine", 1);
    assert!(manager.is_ready());
}

#[test]
fn explicit_cuda_load_timeout_stops_the_engine_and_reports_an_error() {
    let sink = RecordingSink::new();
    let mut cfg = dual_engine_config("cuda", true, "slow-load", "normal");
    cfg.cuda_load_timeout = Some(Duration::from_millis(500));
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("spawn should succeed");
    let pid = manager.child_pid().expect("child should be running");
    let err = sink.wait_for_status("error", Duration::from_secs(10));
    let message = err.message.expect("timeout error should carry a message");
    assert!(
        message.contains("did not finish loading"),
        "unexpected timeout message: {message}"
    );
    #[cfg(windows)]
    {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while is_process_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!is_process_alive(pid), "timed out child should be stopped");
    }
    #[cfg(not(windows))]
    let _ = pid;
    sink.assert_stderr_count("tag=cpu", 0);
    assert_eq!(sink.wait_for_status_count("error", 1, Duration::from_secs(1)).state, "error");
    assert_eq!(sink.statuses().iter().filter(|s| s.state == "loading").count(), 1);
}

#[test]
fn load_timeout_does_not_disturb_an_engine_that_became_ready() {
    let sink = RecordingSink::new();
    let mut cfg = dual_engine_config("auto", true, "normal", "normal");
    cfg.cuda_load_timeout = Some(Duration::from_millis(500));
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_status("ready", Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(1000));

    assert!(manager.is_ready());
    sink.assert_stderr_count("tag=cuda", 1);
    assert_eq!(sink.count_stderr_containing("tag=cpu"), 0);
}

#[test]
fn load_timeout_does_not_apply_to_the_cpu_engine() {
    let sink = RecordingSink::new();
    let mut cfg = dual_engine_config("cpu", true, "normal", "slow-load");
    cfg.cuda_load_timeout = Some(Duration::from_millis(300));
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_stderr_contains("slow-load started", Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(1000));

    assert_eq!(manager.status().state, "loading");
    sink.assert_stderr_count("tag=cpu", 1);
}

#[test]
fn game_mode_before_load_timeout_stays_stopped() {
    let sink = RecordingSink::new();
    let mut cfg = dual_engine_config("auto", true, "slow-load", "normal");
    cfg.cuda_load_timeout = Some(Duration::from_millis(700));
    let manager = SidecarManager::with_config(sink.clone(), cfg);

    manager.engine_load().expect("engine_load should succeed");
    sink.wait_for_stderr_contains("slow-load started", Duration::from_secs(5));
    manager.game_mode_on().expect("game_mode_on should succeed");
    std::thread::sleep(Duration::from_millis(1200));

    assert_eq!(manager.status().state, "stopped");
    assert_eq!(sink.count_stderr_containing("tag=cpu"), 0);
}
