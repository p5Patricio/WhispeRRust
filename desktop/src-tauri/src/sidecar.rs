//! Sidecar process lifecycle manager, S6 NDJSON reader thread, and crash recovery.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use thiserror::Error;
use wk_protocol::{encode_samples, read_message, write_message, ProtocolError, Request, Response};

use crate::job::JobObject;
use crate::models::{
    ensure_model_with_bundled, DownloadEventKind, HttpDownloader, ModelError,
    NvidiaSmiVramDetector, UreqDownloader, VramDetector,
};
use crate::resolver::{
    default_exe_dir, default_home_dir, resolve_sidecar_path_for, select_engine_kind,
    CudaDriverChecker, EngineKind, SystemCudaDriverChecker,
};
use crate::state::{
    AudioLevelEvent, EngineState, EngineStateMachine, EngineStatus, HotkeyErrorEvent,
    ModelDownloadEvent, RecordingEvent, TranscriptEvent, TransitionAction,
};

/// Errors returned by `SidecarManager` operations.
#[derive(Debug, Error)]
pub enum SidecarError {
    #[error("inference binary not found in any expected location: {searched:?}")]
    BinaryNotFound { searched: Vec<PathBuf> },
    #[error("{0}")]
    Model(#[from] ModelError),
    #[error("failed to spawn inference sidecar: {0}")]
    SpawnFailed(std::io::Error),
    #[error("failed to bind sidecar to Win32 Job Object: {0}")]
    JobObjectFailed(std::io::Error),
    #[error("sidecar protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("sidecar I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("sidecar is not ready to accept transcription requests")]
    NotReady,
}

/// Sink for forwarding sidecar status updates, transcripts, recording state, and stderr logs to the host app.
pub trait EventSink: Send + Sync + 'static {
    fn emit_status(&self, status: EngineStatus);
    fn emit_model_download(&self, _event: ModelDownloadEvent) {}
    fn emit_transcript(&self, event: TranscriptEvent);
    fn emit_recording(&self, event: RecordingEvent);
    fn emit_recording_cancelled(&self) {}
    fn emit_hotkey_error(&self, _event: HotkeyErrorEvent) {}
    fn emit_transcription_error(&self, _id: u64, _message: String) {}
    fn emit_audio_level(&self, _event: AudioLevelEvent) {}
    fn log_stderr(&self, line: &str);
}

/// Default timeout for a CUDA engine load, long enough for the one-time kernel compilation on older GPUs.
const DEFAULT_CUDA_LOAD_TIMEOUT: Duration = Duration::from_secs(120);

const CUDA_LOAD_TIMEOUT_ERROR: &str = "The graphics card did not finish loading the engine in time. Close other programs that use the graphics card, or set the engine to Automatic or CPU.";

/// Configuration overrides and load parameters for `SidecarManager`.
#[derive(Clone, Default)]
pub struct SidecarConfig {
    pub binary_path: Option<PathBuf>,
    pub extra_args: Vec<String>,
    pub cpu_binary_path: Option<PathBuf>,
    pub cpu_extra_args: Option<Vec<String>>,
    pub model_path: Option<PathBuf>,
    pub model_name: Option<String>,
    pub device: Option<String>,
    pub models_home_dir: Option<PathBuf>,
    pub models_exe_dir: Option<PathBuf>,
    pub cuda_driver_checker: Option<Arc<dyn CudaDriverChecker>>,
    pub vram_detector: Option<Arc<dyn VramDetector>>,
    pub http_client: Option<Arc<dyn HttpDownloader>>,
    pub language: Option<String>,
    pub initial_prompt: Option<String>,
    /// Timeout for a CUDA engine load (`None` uses `DEFAULT_CUDA_LOAD_TIMEOUT`, long enough for the one-time kernel compilation on older GPUs).
    pub cuda_load_timeout: Option<Duration>,
}

impl std::fmt::Debug for SidecarConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidecarConfig")
            .field("binary_path", &self.binary_path)
            .field("extra_args", &self.extra_args)
            .field("cpu_binary_path", &self.cpu_binary_path)
            .field("cpu_extra_args", &self.cpu_extra_args)
            .field("model_path", &self.model_path)
            .field("model_name", &self.model_name)
            .field("device", &self.device)
            .field("models_home_dir", &self.models_home_dir)
            .field("models_exe_dir", &self.models_exe_dir)
            .field(
                "cuda_driver_checker",
                &self.cuda_driver_checker.as_ref().map(|_| ".."),
            )
            .field("vram_detector", &self.vram_detector.as_ref().map(|_| ".."))
            .field("http_client", &self.http_client.as_ref().map(|_| ".."))
            .field("language", &self.language)
            .field("initial_prompt", &self.initial_prompt)
            .field("cuda_load_timeout", &self.cuda_load_timeout)
            .finish()
    }
}

struct ActiveProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    #[cfg_attr(not(windows), allow(dead_code))]
    job: JobObject,
    reader_handle: Option<JoinHandle<()>>,
    stderr_handle: Option<JoinHandle<()>>,
}

struct ManagerState {
    sm: EngineStateMachine,
    active: Option<ActiveProcess>,
    generation: u64,
    download_cancel: Option<Arc<AtomicBool>>,
    model_name: Option<String>,
    device: String,
    cuda_failed: bool,
    active_engine: EngineKind,
    allow_fallback: bool,
    language: Option<String>,
    initial_prompt: Option<String>,
}

pub(crate) struct SidecarInner {
    sink: Arc<dyn EventSink>,
    config: SidecarConfig,
    state: Mutex<ManagerState>,
}

/// Owns and supervises the `wk-inference` sidecar process and its IPC threads.
pub struct SidecarManager {
    inner: Arc<SidecarInner>,
}

impl SidecarManager {
    /// Creates a `SidecarManager` with default production path resolution.
    pub fn new(sink: Arc<dyn EventSink>) -> Self {
        Self::with_config(sink, SidecarConfig::default())
    }

    /// Creates a `SidecarManager` with explicit configuration overrides.
    pub fn with_config(sink: Arc<dyn EventSink>, config: SidecarConfig) -> Self {
        let model_name = config.model_name.clone();
        let device = config.device.clone().unwrap_or_else(|| "auto".to_string());
        let language = config.language.clone();
        let initial_prompt = config.initial_prompt.clone();
        Self {
            inner: Arc::new(SidecarInner {
                sink,
                config,
                state: Mutex::new(ManagerState {
                    sm: EngineStateMachine::new(),
                    active: None,
                    generation: 0,
                    download_cancel: None,
                    model_name,
                    device,
                    cuda_failed: false,
                    active_engine: EngineKind::Cpu,
                    allow_fallback: false,
                    language,
                    initial_prompt,
                }),
            }),
        }
    }

    /// Updates mutable model, device, and transcription settings for subsequent engine loads.
    /// Changing `device` clears any remembered CUDA load failure for the session.
    pub fn update_runtime_config(
        &self,
        model_name: String,
        device: String,
        language: Option<String>,
        initial_prompt: Option<String>,
    ) {
        let mut guard = self
            .inner
            .state
            .lock()
            .expect("sidecar state mutex poisoned");
        guard.model_name = Some(model_name);
        if !guard.device.trim().eq_ignore_ascii_case(device.trim()) {
            guard.device = device;
            guard.cuda_failed = false;
        }
        guard.language = language;
        guard.initial_prompt = initial_prompt;
    }

    /// Returns a snapshot of `(device, cuda_failed, driver_checker)` without holding the state lock during I/O.
    pub fn engine_selection_inputs(&self) -> (String, bool, Arc<dyn CudaDriverChecker>) {
        let guard = self
            .inner
            .state
            .lock()
            .expect("sidecar state mutex poisoned");
        let driver = self
            .inner
            .config
            .cuda_driver_checker
            .clone()
            .unwrap_or_else(|| Arc::new(SystemCudaDriverChecker));
        (guard.device.clone(), guard.cuda_failed, driver)
    }

    /// Returns `true` when the next engine load would select the CPU binary.
    pub fn will_use_cpu(&self) -> bool {
        let (device, cuda_failed, driver) = self.engine_selection_inputs();
        select_engine_kind(&device, cuda_failed, driver.as_ref()) == EngineKind::Cpu
    }

    /// Returns a snapshot of the current engine status.
    pub fn status(&self) -> EngineStatus {
        let guard = self
            .inner
            .state
            .lock()
            .expect("sidecar state mutex poisoned");
        guard.sm.status_payload()
    }

    /// Returns `true` when the sidecar engine is loaded and ready for inference.
    pub fn is_ready(&self) -> bool {
        Self::is_ready_inner(&self.inner)
    }

    /// Returns a weak handle allowing background workers to send chunks without blocking drop.
    pub fn transcriber(&self) -> SidecarTranscriber {
        SidecarTranscriber {
            inner: Arc::downgrade(&self.inner),
        }
    }

    /// Returns the shared event sink associated with this manager.
    pub fn sink(&self) -> Arc<dyn EventSink> {
        Arc::clone(&self.inner.sink)
    }

    /// Spawns the sidecar if needed and sends the S6 `load` command.
    pub fn engine_load(&self) -> Result<(), SidecarError> {
        Self::engine_load_inner(&self.inner)
    }

    /// Kills the sidecar process, waits for full exit, and emits `stopped` so 100% of VRAM is freed.
    pub fn game_mode_on(&self) -> Result<(), SidecarError> {
        Self::game_mode_on_inner(&self.inner)
    }

    /// Disables Game Mode by spawning the sidecar and loading the model if not already ready.
    pub fn game_mode_off(&self) -> Result<(), SidecarError> {
        Self::game_mode_off_inner(&self.inner)
    }

    /// Sends a `Request::Transcribe` frame to the active sidecar process.
    pub fn transcribe_chunk(
        &self,
        id: u64,
        samples: &[f32],
        sample_rate: u32,
        is_final: bool,
    ) -> Result<(), SidecarError> {
        Self::transcribe_chunk_inner(&self.inner, id, samples, sample_rate, is_final)
    }

    fn is_ready_inner(inner: &SidecarInner) -> bool {
        let guard = inner.state.lock().expect("sidecar state mutex poisoned");
        matches!(guard.sm.state(), EngineState::Ready)
    }

    fn transcribe_chunk_inner(
        inner: &SidecarInner,
        id: u64,
        samples: &[f32],
        sample_rate: u32,
        is_final: bool,
    ) -> Result<(), SidecarError> {
        let req = Request::Transcribe {
            id,
            sample_rate,
            samples_f32le_b64: encode_samples(samples),
            is_final,
        };

        let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
        if !matches!(guard.sm.state(), EngineState::Ready) {
            return Err(SidecarError::NotReady);
        }
        let Some(proc) = guard.active.as_mut() else {
            return Err(SidecarError::NotReady);
        };
        let Some(stdin) = proc.stdin.as_mut() else {
            return Err(SidecarError::NotReady);
        };
        write_message(stdin, &req)?;
        Ok(())
    }

    /// Returns the OS PID of the currently tracked child process, if any.
    pub fn child_pid(&self) -> Option<u32> {
        let guard = self
            .inner
            .state
            .lock()
            .expect("sidecar state mutex poisoned");
        guard.active.as_ref().map(|proc| proc.child.id())
    }

    /// Runs `engine_load` on Tauri's blocking thread pool so the WebView thread stays responsive.
    pub async fn engine_load_async(&self) -> Result<(), String> {
        let inner = Arc::clone(&self.inner);
        tauri::async_runtime::spawn_blocking(move || Self::engine_load_inner(&inner))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    /// Runs `game_mode_on` on Tauri's blocking thread pool so the WebView thread stays responsive.
    pub async fn game_mode_on_async(&self) -> Result<(), String> {
        let inner = Arc::clone(&self.inner);
        tauri::async_runtime::spawn_blocking(move || Self::game_mode_on_inner(&inner))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    /// Runs `game_mode_off` on Tauri's blocking thread pool so the WebView thread stays responsive.
    pub async fn game_mode_off_async(&self) -> Result<(), String> {
        let inner = Arc::clone(&self.inner);
        tauri::async_runtime::spawn_blocking(move || Self::game_mode_off_inner(&inner))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    fn engine_load_inner(inner: &Arc<SidecarInner>) -> Result<(), SidecarError> {
        Self::load_engine_inner(inner, false)
    }

    fn load_engine_inner(
        inner: &Arc<SidecarInner>,
        clear_cuda_failed: bool,
    ) -> Result<(), SidecarError> {
        let driver: Arc<dyn CudaDriverChecker> = inner
            .config
            .cuda_driver_checker
            .clone()
            .unwrap_or_else(|| Arc::new(SystemCudaDriverChecker));
        let (device_snapshot, cuda_failed_snapshot) = {
            let guard = inner.state.lock().expect("sidecar state mutex poisoned");
            (guard.device.clone(), guard.cuda_failed && !clear_cuda_failed)
        };
        let predicted_engine =
            select_engine_kind(&device_snapshot, cuda_failed_snapshot, driver.as_ref());

        let (action, generation, engine, status) = {
            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
            let was_stopped = matches!(guard.sm.state(), EngineState::Stopped);
            let action = guard.sm.request_load();
            let mut engine = predicted_engine;
            if action == TransitionAction::SpawnAndLoad {
                if clear_cuda_failed && was_stopped {
                    guard.cuda_failed = false;
                }
                if !guard
                    .device
                    .trim()
                    .eq_ignore_ascii_case(device_snapshot.trim())
                    || guard.cuda_failed != cuda_failed_snapshot
                {
                    engine = match guard.device.trim().to_ascii_lowercase().as_str() {
                        "cpu" => EngineKind::Cpu,
                        "cuda" => EngineKind::Cuda,
                        _ if guard.cuda_failed => EngineKind::Cpu,
                        _ => predicted_engine,
                    };
                }
                guard.generation = guard.generation.wrapping_add(1);
                guard.active_engine = engine;
                guard.allow_fallback =
                    guard.device.trim().eq_ignore_ascii_case("auto") && engine == EngineKind::Cuda;
            }
            (action, guard.generation, engine, guard.sm.status_payload())
        };

        if action != TransitionAction::SpawnAndLoad {
            return Ok(());
        }

        inner.sink.emit_status(status);
        Self::spawn_and_load(inner, generation, engine)
    }

    fn game_mode_on_inner(inner: &Arc<SidecarInner>) -> Result<(), SidecarError> {
        let (proc, cancel, status) = {
            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
            guard.sm.game_mode_on();
            guard.generation = guard.generation.wrapping_add(1);
            (
                guard.active.take(),
                guard.download_cancel.take(),
                guard.sm.status_payload(),
            )
        };

        if let Some(cancel) = cancel {
            cancel.store(true, Ordering::SeqCst);
        }

        if let Some(proc) = proc {
            Self::stop_active_process(proc);
        }

        inner.sink.emit_status(status);
        Ok(())
    }

    fn game_mode_off_inner(inner: &Arc<SidecarInner>) -> Result<(), SidecarError> {
        Self::load_engine_inner(inner, true)
    }

    fn resolve_binary_and_args(
        inner: &SidecarInner,
        engine: EngineKind,
    ) -> Result<(PathBuf, Vec<String>), SidecarError> {
        match engine {
            EngineKind::Cuda => {
                let bin_path = match &inner.config.binary_path {
                    Some(path) => path.clone(),
                    None => resolve_sidecar_path_for(EngineKind::Cuda)
                        .map_err(|searched| SidecarError::BinaryNotFound { searched })?,
                };
                Ok((bin_path, inner.config.extra_args.clone()))
            }
            EngineKind::Cpu => {
                let bin_path = match &inner.config.cpu_binary_path {
                    Some(path) => path.clone(),
                    None => match &inner.config.binary_path {
                        Some(path) => path.clone(),
                        None => resolve_sidecar_path_for(EngineKind::Cpu)
                            .map_err(|searched| SidecarError::BinaryNotFound { searched })?,
                    },
                };
                let args = inner
                    .config
                    .cpu_extra_args
                    .clone()
                    .unwrap_or_else(|| inner.config.extra_args.clone());
                Ok((bin_path, args))
            }
        }
    }

    fn stop_active_process(mut proc: ActiveProcess) {
        drop(proc.stdin.take());
        let _ = proc.child.kill();
        let _ = proc.child.wait();
        drop(proc.job);
        let current_tid = std::thread::current().id();
        if let Some(handle) = proc
            .reader_handle
            .take()
            .filter(|h| h.thread().id() != current_tid)
        {
            let _ = handle.join();
        }
        if let Some(handle) = proc
            .stderr_handle
            .take()
            .filter(|h| h.thread().id() != current_tid)
        {
            let _ = handle.join();
        }
    }

    /// Kills a process that stopped responding and waits for its exit on another thread:
    /// a hung graphics driver can keep a killed process from exiting.
    fn stop_hung_process(mut proc: ActiveProcess) {
        let _ = proc.child.kill();
        let _ = std::thread::Builder::new()
            .name("wk-sidecar-reaper".to_string())
            .spawn(move || Self::stop_active_process(proc));
    }

    fn try_begin_cpu_fallback_locked(
        guard: &mut ManagerState,
        my_gen: u64,
        failed_engine: EngineKind,
    ) -> Option<(u64, Option<ActiveProcess>)> {
        if guard.generation != my_gen
            || failed_engine != EngineKind::Cuda
            || !guard.allow_fallback
            || !guard.device.trim().eq_ignore_ascii_case("auto")
        {
            return None;
        }
        guard.cuda_failed = true;
        guard.allow_fallback = false;
        guard.active_engine = EngineKind::Cpu;
        guard.generation = guard.generation.wrapping_add(1);
        Some((guard.generation, guard.active.take()))
    }

    fn finish_cpu_fallback(
        inner: &Arc<SidecarInner>,
        stale_proc: Option<ActiveProcess>,
        reason: &str,
    ) {
        let log_line = format!("{reason}; falling back to CPU engine");
        eprintln!("[whisperkey] {log_line}");
        inner.sink.log_stderr(&log_line);

        if let Some(proc) = stale_proc {
            Self::stop_active_process(proc);
        }
    }

    fn try_begin_cpu_fallback(
        inner: &Arc<SidecarInner>,
        my_gen: u64,
        failed_engine: EngineKind,
        reason: &str,
    ) -> Option<u64> {
        let (fallback_gen, stale_proc) = {
            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
            Self::try_begin_cpu_fallback_locked(&mut guard, my_gen, failed_engine)?
        };
        Self::finish_cpu_fallback(inner, stale_proc, reason);
        Some(fallback_gen)
    }

    fn spawn_and_load(
        inner: &Arc<SidecarInner>,
        my_gen: u64,
        engine: EngineKind,
    ) -> Result<(), SidecarError> {
        let outcome = Self::try_spawn_and_send_load(inner, my_gen, engine);
        if let Err(ref err) = outcome {
            if !matches!(err, SidecarError::Model(_)) {
                if let Some(fallback_gen) = Self::try_begin_cpu_fallback(
                    inner,
                    my_gen,
                    engine,
                    &format!("CUDA sidecar failed to start: {err}"),
                ) {
                    return Self::spawn_and_load(inner, fallback_gen, EngineKind::Cpu);
                }
            }
            Self::record_spawn_error(inner, my_gen, err.to_string());
        }
        outcome
    }

    fn try_spawn_and_send_load(
        inner: &Arc<SidecarInner>,
        my_gen: u64,
        engine: EngineKind,
    ) -> Result<(), SidecarError> {
        let (bin_path, args) = Self::resolve_binary_and_args(inner, engine)?;

        let model_path = if let Some(path) = &inner.config.model_path {
            path.clone()
        } else {
            let (configured_model, cancel) = {
                let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
                if guard.generation != my_gen {
                    return Ok(());
                }
                let configured_model = guard
                    .model_name
                    .clone()
                    .unwrap_or_else(|| "auto".to_string());
                let cancel = Arc::new(AtomicBool::new(false));
                guard.download_cancel = Some(Arc::clone(&cancel));
                (configured_model, cancel)
            };

            let home_dir = inner
                .config
                .models_home_dir
                .clone()
                .unwrap_or_else(default_home_dir);
            let exe_dir = inner.config.models_exe_dir.clone().or_else(default_exe_dir);
            let vram: Arc<dyn VramDetector> = inner
                .config
                .vram_detector
                .clone()
                .unwrap_or_else(|| Arc::new(NvidiaSmiVramDetector));
            let http: Arc<dyn HttpDownloader> = inner
                .config
                .http_client
                .clone()
                .unwrap_or_else(|| Arc::new(UreqDownloader));

            let ensure_res = ensure_model_with_bundled(
                &home_dir,
                exe_dir.as_deref(),
                &configured_model,
                engine == EngineKind::Cpu,
                vram.as_ref(),
                http.as_ref(),
                cancel.as_ref(),
                |event, kind| {
                    let (is_current, emit_status) = {
                        let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
                        if guard.generation != my_gen {
                            (false, None)
                        } else if matches!(
                            kind,
                            DownloadEventKind::Started | DownloadEventKind::Progress
                        ) {
                            let status = if guard
                                .sm
                                .on_download_progress(event.model.clone(), event.percent)
                                == TransitionAction::EmitStatus
                            {
                                Some(guard.sm.status_payload())
                            } else {
                                None
                            };
                            (true, status)
                        } else {
                            (true, None)
                        }
                    };
                    if is_current {
                        inner.sink.emit_model_download(event);
                    }
                    if let Some(status) = emit_status {
                        inner.sink.emit_status(status);
                    }
                },
            );

            {
                let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
                if guard.generation == my_gen {
                    guard.download_cancel = None;
                }
            }

            match ensure_res {
                Ok(res) => {
                    if res.downloaded {
                        let emit_loading = {
                            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
                            if guard.generation != my_gen {
                                return Ok(());
                            }
                            if guard.sm.on_download_complete() == TransitionAction::EmitStatus {
                                Some(guard.sm.status_payload())
                            } else {
                                None
                            }
                        };
                        if let Some(status) = emit_loading {
                            inner.sink.emit_status(status);
                        }
                    }
                    res.path
                }
                Err(ModelError::Cancelled { .. }) => return Ok(()),
                Err(err) => return Err(SidecarError::Model(err)),
            }
        };

        {
            let guard = inner.state.lock().expect("sidecar state mutex poisoned");
            if guard.generation != my_gen {
                return Ok(());
            }
        }

        let job = JobObject::new_kill_on_close().map_err(SidecarError::JobObjectFailed)?;

        let mut cmd = Command::new(&bin_path);
        cmd.args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows::Win32::System::Threading::CREATE_NO_WINDOW;
            cmd.creation_flags(CREATE_NO_WINDOW.0);
        }

        let mut child = cmd.spawn().map_err(SidecarError::SpawnFailed)?;

        if let Err(err) = job.assign_child(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SidecarError::JobObjectFailed(err));
        }

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| SidecarError::Io(std::io::Error::other("missing child stdin")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| SidecarError::Io(std::io::Error::other("missing child stdout")))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| SidecarError::Io(std::io::Error::other("missing child stderr")))?;

        let (language, initial_prompt) = {
            let guard = inner.state.lock().expect("sidecar state mutex poisoned");
            if guard.generation != my_gen {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            let language = guard
                .language
                .as_deref()
                .map(str::trim)
                .filter(|lang| !lang.is_empty())
                .map(str::to_string);
            let initial_prompt = guard
                .initial_prompt
                .as_deref()
                .filter(|prompt| !prompt.is_empty())
                .map(str::to_string);
            (language, initial_prompt)
        };

        let load_req = Request::Load {
            model_path: model_path.to_string_lossy().into_owned(),
            language,
            initial_prompt,
        };

        if let Err(err) = write_message(&mut stdin, &load_req) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SidecarError::Protocol(err));
        }

        let stderr_handle = Self::spawn_stderr_thread(Arc::clone(inner), stderr);

        let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
        if guard.generation != my_gen {
            drop(guard);
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            drop(job);
            let _ = stderr_handle.join();
            return Ok(());
        }

        let reader_handle = Self::spawn_reader_thread(Arc::clone(inner), my_gen, engine, stdout);
        guard.active = Some(ActiveProcess {
            child,
            stdin: Some(stdin),
            job,
            reader_handle: Some(reader_handle),
            stderr_handle: Some(stderr_handle),
        });
        drop(guard);

        if engine == EngineKind::Cuda {
            let timeout = inner
                .config
                .cuda_load_timeout
                .unwrap_or(DEFAULT_CUDA_LOAD_TIMEOUT);
            Self::spawn_load_timeout_thread(Arc::downgrade(inner), my_gen, timeout);
        }

        Ok(())
    }

    fn spawn_load_timeout_thread(
        weak: Weak<SidecarInner>,
        my_gen: u64,
        timeout: Duration,
    ) {
        let _ = std::thread::Builder::new()
            .name("wk-sidecar-load-timeout".to_string())
            .spawn(move || {
                std::thread::sleep(timeout);
                Self::on_cuda_load_timeout(weak, my_gen, timeout);
            })
            .expect("failed to spawn sidecar load timeout thread");
    }

    fn on_cuda_load_timeout(weak: Weak<SidecarInner>, my_gen: u64, timeout: Duration) {
        let Some(inner) = weak.upgrade() else {
            return;
        };

        enum TimeoutAction {
            Ignore,
            Fallback {
                fallback_gen: u64,
                stale_proc: Option<ActiveProcess>,
            },
            Error {
                stale_proc: Option<ActiveProcess>,
                status: EngineStatus,
            },
        }

        let action = {
            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
            if guard.generation != my_gen || !matches!(guard.sm.state(), EngineState::Loading) {
                TimeoutAction::Ignore
            } else if let Some((fallback_gen, stale_proc)) =
                Self::try_begin_cpu_fallback_locked(&mut guard, my_gen, EngineKind::Cuda)
            {
                TimeoutAction::Fallback {
                    fallback_gen,
                    stale_proc,
                }
            } else {
                guard.generation = guard.generation.wrapping_add(1);
                let stale_proc = guard.active.take();
                guard.sm.on_spawn_error(CUDA_LOAD_TIMEOUT_ERROR.to_string());
                let status = guard.sm.status_payload();
                TimeoutAction::Error { stale_proc, status }
            }
        };

        match action {
            TimeoutAction::Ignore => {}
            TimeoutAction::Fallback {
                fallback_gen,
                stale_proc,
            } => {
                let reason = format!(
                    "CUDA sidecar did not finish loading in {} s",
                    timeout.as_secs()
                );
                if let Some(proc) = stale_proc {
                    Self::stop_hung_process(proc);
                }
                Self::finish_cpu_fallback(&inner, None, &reason);
                let _ = Self::spawn_and_load(&inner, fallback_gen, EngineKind::Cpu);
            }
            TimeoutAction::Error { stale_proc, status } => {
                inner.sink.emit_status(status);
                if let Some(proc) = stale_proc {
                    Self::stop_hung_process(proc);
                }
            }
        }
    }

    fn record_spawn_error(inner: &Arc<SidecarInner>, my_gen: u64, message: String) {
        let emit = {
            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
            if guard.generation != my_gen {
                return;
            }
            guard.sm.on_spawn_error(message);
            guard.sm.status_payload()
        };
        inner.sink.emit_status(emit);
    }

    fn spawn_stderr_thread(inner: Arc<SidecarInner>, stderr: ChildStderr) -> JoinHandle<()> {
        std::thread::Builder::new()
            .name("wk-sidecar-stderr".to_string())
            .spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines() {
                    match line {
                        Ok(text) => inner.sink.log_stderr(&text),
                        Err(_) => break,
                    }
                }
            })
            .expect("failed to spawn sidecar stderr thread")
    }

    fn spawn_reader_thread(
        inner: Arc<SidecarInner>,
        my_gen: u64,
        engine: EngineKind,
        stdout: ChildStdout,
    ) -> JoinHandle<()> {
        std::thread::Builder::new()
            .name("wk-sidecar-reader".to_string())
            .spawn(move || Self::reader_loop(inner, my_gen, engine, stdout))
            .expect("failed to spawn sidecar reader thread")
    }

    fn reader_loop(
        inner: Arc<SidecarInner>,
        my_gen: u64,
        my_engine: EngineKind,
        stdout: ChildStdout,
    ) {
        let mut reader = BufReader::new(stdout);
        let mut exit_reason: Option<String> = None;

        loop {
            match read_message::<_, Response>(&mut reader) {
                Ok(Some(Response::Ready { gpu, model, .. })) => {
                    let emit = {
                        let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
                        if guard.generation != my_gen {
                            return;
                        }
                        guard.allow_fallback = false;
                        if guard.sm.on_ready(model, gpu) == TransitionAction::EmitStatus {
                            Some(guard.sm.status_payload())
                        } else {
                            None
                        }
                    };
                    if let Some(status) = emit {
                        inner.sink.emit_status(status);
                    }
                }
                Ok(Some(Response::Transcript {
                    id,
                    text,
                    inference_ms,
                    is_final,
                })) => {
                    {
                        let guard = inner.state.lock().expect("sidecar state mutex poisoned");
                        if guard.generation != my_gen {
                            return;
                        }
                    }
                    inner.sink.emit_transcript(TranscriptEvent {
                        id,
                        text,
                        inference_ms,
                        is_final,
                    });
                }
                Ok(Some(Response::Error { id, message })) => {
                    if let Some(fallback_gen) = Self::try_begin_cpu_fallback(
                        &inner,
                        my_gen,
                        my_engine,
                        &format!("CUDA sidecar load error: {message}"),
                    ) {
                        let _ = Self::spawn_and_load(&inner, fallback_gen, EngineKind::Cpu);
                        return;
                    }
                    let (emit, chunk_err) = {
                        let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
                        if guard.generation != my_gen {
                            return;
                        }
                        let is_ready_chunk_error =
                            matches!(guard.sm.state(), EngineState::Ready) && id.is_some();
                        if guard.sm.on_protocol_error(id, message.clone())
                            == TransitionAction::EmitStatus
                        {
                            (Some(guard.sm.status_payload()), None)
                        } else if is_ready_chunk_error {
                            (None, id.map(|chunk_id| (chunk_id, message)))
                        } else {
                            (None, None)
                        }
                    };
                    if let Some(status) = emit {
                        inner.sink.emit_status(status);
                    }
                    if let Some((chunk_id, err_message)) = chunk_err {
                        inner.sink.emit_transcription_error(chunk_id, err_message);
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    exit_reason = Some(format!("sidecar protocol read error: {err}"));
                    break;
                }
            }
        }

        let proc = {
            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
            if guard.generation != my_gen {
                return;
            }
            guard.active.take()
        };

        let waited_status = if let Some(mut proc) = proc {
            drop(proc.stdin.take());
            let wait_res = proc.child.wait();
            drop(proc.job);
            // Drop our own JoinHandle rather than joining self from inside this thread.
            drop(proc.reader_handle.take());
            if let Some(handle) = proc.stderr_handle.take() {
                let _ = handle.join();
            }
            Some(wait_res)
        } else {
            None
        };

        let reason = match exit_reason {
            Some(err) => err,
            None => match waited_status {
                Some(Ok(status)) => format!("sidecar exited unexpectedly ({status})"),
                Some(Err(err)) => format!("sidecar exited unexpectedly ({err})"),
                None => "sidecar exited unexpectedly".to_string(),
            },
        };

        if let Some(fallback_gen) = Self::try_begin_cpu_fallback(
            &inner,
            my_gen,
            my_engine,
            &format!("CUDA sidecar exited before ready: {reason}"),
        ) {
            let _ = Self::spawn_and_load(&inner, fallback_gen, EngineKind::Cpu);
            return;
        }

        let (action, next_gen, status) = {
            let mut guard = inner.state.lock().expect("sidecar state mutex poisoned");
            if guard.generation != my_gen {
                return;
            }
            let action = guard.sm.on_unexpected_exit(Instant::now(), reason);
            if action == TransitionAction::Restart {
                guard.generation = guard.generation.wrapping_add(1);
                guard.allow_fallback = guard.device.trim().eq_ignore_ascii_case("auto")
                    && my_engine == EngineKind::Cuda;
            }
            (action, guard.generation, guard.sm.status_payload())
        };

        match action {
            TransitionAction::Restart => {
                inner.sink.emit_status(status);
                let _ = Self::spawn_and_load(&inner, next_gen, my_engine);
            }
            TransitionAction::EmitStatus => {
                inner.sink.emit_status(status);
            }
            _ => {}
        }
    }
}

impl Drop for SidecarManager {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.state.lock() {
            guard.generation = guard.generation.wrapping_add(1);
            if let Some(cancel) = guard.download_cancel.take() {
                cancel.store(true, Ordering::SeqCst);
            }
            if let Some(mut proc) = guard.active.take() {
                drop(guard);
                // Drop JobObject first without calling child.kill() so JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE terminates the child.
                drop(proc.job);
                drop(proc.stdin.take());
                let _ = proc.child.wait();
                if let Some(handle) = proc.reader_handle.take() {
                    let _ = handle.join();
                }
                if let Some(handle) = proc.stderr_handle.take() {
                    let _ = handle.join();
                }
            }
        }
    }
}

/// Weak handle to [`SidecarManager`] for background worker threads such as the audio forwarder.
#[derive(Clone)]
pub struct SidecarTranscriber {
    inner: Weak<SidecarInner>,
}

impl SidecarTranscriber {
    /// Returns `true` if the underlying sidecar manager is alive and `Ready`.
    pub fn is_ready(&self) -> bool {
        self.inner
            .upgrade()
            .is_some_and(|inner| SidecarManager::is_ready_inner(&inner))
    }

    /// Returns `true` if the underlying sidecar manager is currently `Ready`, `Loading`, or `Downloading`.
    pub fn is_loaded_or_loading(&self) -> bool {
        self.inner.upgrade().is_some_and(|inner| {
            let guard = inner.state.lock().expect("sidecar state mutex poisoned");
            matches!(
                guard.sm.state(),
                EngineState::Ready | EngineState::Loading | EngineState::Downloading { .. }
            )
        })
    }

    /// Enables Game Mode by killing the sidecar process and releasing VRAM.
    pub fn game_mode_on(&self) -> Result<(), SidecarError> {
        let Some(inner) = self.inner.upgrade() else {
            return Err(SidecarError::NotReady);
        };
        SidecarManager::game_mode_on_inner(&inner)
    }

    /// Disables Game Mode by spawning the sidecar and reloading the model.
    pub fn game_mode_off(&self) -> Result<(), SidecarError> {
        let Some(inner) = self.inner.upgrade() else {
            return Err(SidecarError::NotReady);
        };
        SidecarManager::game_mode_off_inner(&inner)
    }

    /// Sends a `Request::Transcribe` frame if the underlying sidecar manager is alive and `Ready`.
    pub fn transcribe_chunk(
        &self,
        id: u64,
        samples: &[f32],
        sample_rate: u32,
        is_final: bool,
    ) -> Result<(), SidecarError> {
        let Some(inner) = self.inner.upgrade() else {
            return Err(SidecarError::NotReady);
        };
        SidecarManager::transcribe_chunk_inner(&inner, id, samples, sample_rate, is_final)
    }
}
