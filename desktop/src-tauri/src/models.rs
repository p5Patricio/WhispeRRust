//! Model selection (auto VRAM detection via `nvidia-smi`), path resolution, and resumable-safe downloads.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;

use crate::state::ModelDownloadEvent;

/// Base URL for downloading official Whisper GGML weights.
pub const MODEL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

/// Maximum number of download attempts before reporting an error.
pub const DOWNLOAD_ATTEMPTS: usize = 3;

/// Connect and read timeout in seconds for each model download attempt.
pub const DOWNLOAD_TIMEOUT_SECS: u64 = 30;

/// Timeout in seconds for `nvidia-smi` VRAM probing.
pub const NVIDIA_SMI_TIMEOUT_SECS: u64 = 5;

/// Default VRAM fallback in GB when `nvidia-smi` is unavailable or fails (matches Python's 8 GB fallback -> `small`).
pub const FALLBACK_VRAM_GB: f64 = 8.0;

/// Minimum interval between throttled progress updates (~10 updates/second).
pub const PROGRESS_THROTTLE_INTERVAL: Duration = Duration::from_millis(100);

/// Errors returned by model selection and download operations.
#[derive(Debug, Error)]
pub enum ModelError {
    #[error("invalid model name '{0}'")]
    InvalidModelName(String),
    #[error("failed to download model '{model}' after {attempts} attempts: {cause}")]
    DownloadFailed {
        model: String,
        attempts: usize,
        cause: String,
    },
    #[error("download of model '{model}' was cancelled")]
    Cancelled { model: String },
}

/// GPU VRAM usage and capacity in gigabytes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct GpuMemory {
    pub used_gb: f64,
    pub total_gb: f64,
}

/// Abstraction for querying GPU VRAM in gigabytes.
pub trait VramDetector: Send + Sync + 'static {
    fn total_vram_gb(&self) -> Option<f64>;
}

/// Production VRAM detector invoking `nvidia-smi` without spawning a console window.
#[derive(Debug, Default)]
pub struct NvidiaSmiVramDetector;

fn run_nvidia_smi_query(query: &str) -> Option<String> {
    let query_arg = format!("--query-gpu={query}");
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([query_arg.as_str(), "--format=csv,noheader,nounits"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        cmd.creation_flags(CREATE_NO_WINDOW.0);
    }

    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader_handle = std::thread::spawn(move || {
        let mut out = String::new();
        let mut pipe = stdout;
        let _ = pipe.read_to_string(&mut out);
        out
    });

    let timeout = Duration::from_secs(NVIDIA_SMI_TIMEOUT_SECS);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let Some(exit_status) = status else {
        let _ = reader_handle.join();
        return None;
    };

    let out = reader_handle.join().ok()?;
    if !exit_status.success() {
        return None;
    }
    Some(out)
}

impl NvidiaSmiVramDetector {
    /// Queries used and total VRAM in gigabytes via `nvidia-smi`.
    pub fn query_gpu_memory(&self) -> Option<GpuMemory> {
        run_nvidia_smi_query("memory.used,memory.total")
            .and_then(|out| parse_nvidia_smi_memory_usage(&out))
    }
}

impl VramDetector for NvidiaSmiVramDetector {
    fn total_vram_gb(&self) -> Option<f64> {
        run_nvidia_smi_query("memory.total").and_then(|out| parse_nvidia_smi_output(&out))
    }
}

/// Streaming HTTP response returned by [`HttpDownloader::get`].
pub struct HttpResponseStream {
    pub content_length: Option<u64>,
    pub reader: Box<dyn Read + Send>,
}

/// Blocking HTTP download abstraction for unit and integration tests.
pub trait HttpDownloader: Send + Sync + 'static {
    fn get(&self, url: &str) -> Result<HttpResponseStream, String>;
}

/// Production HTTP downloader backed by `ureq` with rustls TLS and 30 s timeouts.
#[derive(Debug, Clone, Default)]
pub struct UreqDownloader;

impl HttpDownloader for UreqDownloader {
    fn get(&self, url: &str) -> Result<HttpResponseStream, String> {
        let timeout = Duration::from_secs(DOWNLOAD_TIMEOUT_SECS);
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(timeout)
            .timeout_read(timeout)
            .redirects(10)
            .build();

        let resp = agent.get(url).call().map_err(|err| match err {
            ureq::Error::Status(code, response) => {
                format!("HTTP {code} {}", response.status_text())
            }
            ureq::Error::Transport(transport) => transport.to_string(),
        })?;

        let content_length = resp
            .header("content-length")
            .and_then(|raw| raw.trim().parse::<u64>().ok());

        Ok(HttpResponseStream {
            content_length,
            reader: Box::new(resp.into_reader()),
        })
    }
}

/// Lifecycle kind of a [`ModelDownloadEvent`] emitted during [`ensure_model_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadEventKind {
    Started,
    Progress,
    Completed,
    Failed,
}

/// Outcome of [`ensure_model_with`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnsureModelResult {
    pub model_name: String,
    pub path: PathBuf,
    pub downloaded: bool,
}

/// Selects the Whisper model name for `auto` mode given total GPU VRAM in GB.
pub fn select_model_for_vram_gb(vram_gb: f64) -> &'static str {
    if vram_gb < 4.0 {
        "tiny"
    } else if vram_gb < 6.0 {
        "base"
    } else if vram_gb < 10.0 {
        "small"
    } else if vram_gb < 16.0 {
        "medium"
    } else {
        "large-v3"
    }
}

/// Parses `nvidia-smi --query-gpu=memory.total --format=csv,noheader,nounits` output (MiB) into GB.
pub fn parse_nvidia_smi_output(stdout: &str) -> Option<f64> {
    let first_line = stdout.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mib: f64 = first_line.parse().ok()?;
    if !mib.is_finite() || mib <= 0.0 {
        return None;
    }
    Some(mib / 1024.0)
}

/// Parses `nvidia-smi --query-gpu=memory.used,memory.total --format=csv,noheader,nounits` output (MiB) into GB.
pub fn parse_nvidia_smi_memory_usage(stdout: &str) -> Option<GpuMemory> {
    let first_line = stdout.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut parts = first_line.split(',');
    let used_raw = parts.next()?.trim();
    let total_raw = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }
    let used_mib: f64 = used_raw.parse().ok()?;
    let total_mib: f64 = total_raw.parse().ok()?;
    if !used_mib.is_finite() || used_mib < 0.0 || !total_mib.is_finite() || total_mib <= 0.0 {
        return None;
    }
    Some(GpuMemory {
        used_gb: used_mib / 1024.0,
        total_gb: total_mib / 1024.0,
    })
}

/// Resolves a configured model name (including `"auto"`) to a concrete Whisper model identifier.
pub fn resolve_model_name(configured: &str, vram: &dyn VramDetector) -> Result<String, ModelError> {
    if !crate::config::VALID_MODEL_NAMES.contains(&configured) {
        return Err(ModelError::InvalidModelName(configured.to_string()));
    }
    if configured == "auto" {
        let vram_gb = vram
            .total_vram_gb()
            .filter(|gb| gb.is_finite() && *gb > 0.0)
            .unwrap_or(FALLBACK_VRAM_GB);
        Ok(select_model_for_vram_gb(vram_gb).to_string())
    } else {
        Ok(configured.to_string())
    }
}

/// Resolves a configured model name (including `"auto"`) to a concrete Whisper model identifier,
/// taking into account whether the CPU engine is selected and which models are available locally.
///
/// For `"auto"`:
/// - Uses `"small"` as the recommendation when `use_cpu` is `true`; otherwise uses the VRAM table.
/// - If the recommended model is available locally, selects it.
/// - Otherwise, if `"small"` is available locally, selects `"small"` to avoid an unnecessary download.
/// - Otherwise returns the recommended model so it can be downloaded.
pub fn resolve_model_name_for_engine<F>(
    configured: &str,
    vram: &dyn VramDetector,
    use_cpu: bool,
    is_available: F,
) -> Result<String, ModelError>
where
    F: Fn(&str) -> bool,
{
    if !crate::config::VALID_MODEL_NAMES.contains(&configured) {
        return Err(ModelError::InvalidModelName(configured.to_string()));
    }
    if configured != "auto" {
        return Ok(configured.to_string());
    }

    let recommended = if use_cpu {
        "small".to_string()
    } else {
        resolve_model_name("auto", vram)?
    };

    if is_available(&recommended) {
        Ok(recommended)
    } else if recommended != "small" && is_available("small") {
        Ok("small".to_string())
    } else {
        Ok(recommended)
    }
}

/// Returns the GGML filename (`ggml-<name>.bin`) for a resolved model name.
pub fn model_filename(resolved_name: &str) -> String {
    format!("ggml-{resolved_name}.bin")
}

/// Returns the HuggingFace download URL for a resolved model name.
pub fn model_url(resolved_name: &str) -> String {
    format!("{MODEL_BASE_URL}/{}", model_filename(resolved_name))
}

/// Returns the temporary `.part` file path corresponding to a destination `.bin` path.
pub fn part_path_for(dest: &Path) -> PathBuf {
    let mut os = dest.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

/// Computes an integer download percentage in `0..=100`.
pub fn calculate_percent(downloaded: u64, total: Option<u64>) -> u8 {
    match total {
        Some(t) if t > 0 => ((u128::from(downloaded.min(t)) * 100) / u128::from(t)) as u8,
        _ => 0,
    }
}

/// Ensures the configured model exists in `home_dir/.whisperkey/models/` or `exe_dir/models/`,
/// downloading into `home_dir/.whisperkey/models/` only when neither location has the file.
#[allow(clippy::too_many_arguments)]
pub fn ensure_model_with_bundled<F>(
    home_dir: &Path,
    exe_dir: Option<&Path>,
    configured_model: &str,
    use_cpu: bool,
    vram: &dyn VramDetector,
    downloader: &dyn HttpDownloader,
    cancel: &AtomicBool,
    on_event: F,
) -> Result<EnsureModelResult, ModelError>
where
    F: FnMut(ModelDownloadEvent, DownloadEventKind),
{
    let model_name = resolve_model_name_for_engine(configured_model, vram, use_cpu, |name| {
        crate::resolver::resolve_model_path_with_bundled(home_dir, exe_dir, name, |p| p.is_file())
            .is_ok()
    })?;
    match crate::resolver::resolve_model_path_with_bundled(home_dir, exe_dir, &model_name, |p| {
        p.is_file()
    }) {
        Ok(path) => Ok(EnsureModelResult {
            model_name,
            path,
            downloaded: false,
        }),
        Err(dest) => {
            download_model_with(&model_name, &dest, downloader, cancel, on_event)?;
            Ok(EnsureModelResult {
                model_name,
                path: dest,
                downloaded: true,
            })
        }
    }
}

/// Ensures the configured model exists under `home_dir/.whisperkey/models/`, downloading it if missing.
pub fn ensure_model_with<F>(
    home_dir: &Path,
    configured_model: &str,
    vram: &dyn VramDetector,
    downloader: &dyn HttpDownloader,
    cancel: &AtomicBool,
    on_event: F,
) -> Result<EnsureModelResult, ModelError>
where
    F: FnMut(ModelDownloadEvent, DownloadEventKind),
{
    ensure_model_with_bundled(
        home_dir,
        None,
        configured_model,
        false,
        vram,
        downloader,
        cancel,
        on_event,
    )
}

enum AttemptOutcome {
    Retryable(String),
    Cancelled,
}

fn download_once<F>(
    model_name: &str,
    url: &str,
    part_path: &Path,
    dest: &Path,
    downloader: &dyn HttpDownloader,
    cancel: &AtomicBool,
    on_event: &mut F,
) -> Result<(u64, Option<u64>), AttemptOutcome>
where
    F: FnMut(ModelDownloadEvent, DownloadEventKind),
{
    if cancel.load(Ordering::SeqCst) {
        return Err(AttemptOutcome::Cancelled);
    }

    let _ = fs::remove_file(part_path);
    let mut resp = downloader
        .get(url)
        .map_err(AttemptOutcome::Retryable)?;
    let total_bytes = resp.content_length;

    let mut file = File::create(part_path)
        .map_err(|e| AttemptOutcome::Retryable(format!("failed to create '{}': {e}", part_path.display())))?;

    let mut written: u64 = 0;
    let mut last_emit = Instant::now()
        .checked_sub(PROGRESS_THROTTLE_INTERVAL)
        .unwrap_or_else(Instant::now);
    let mut buf = [0u8; 65_536];

    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = fs::remove_file(part_path);
            return Err(AttemptOutcome::Cancelled);
        }

        let read_bytes = match resp.reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => {
                drop(file);
                let _ = fs::remove_file(part_path);
                return Err(AttemptOutcome::Retryable(err.to_string()));
            }
        };

        if let Err(err) = file.write_all(&buf[..read_bytes]) {
            drop(file);
            let _ = fs::remove_file(part_path);
            return Err(AttemptOutcome::Retryable(format!(
                "failed to write '{}': {err}",
                part_path.display()
            )));
        }

        written = written.saturating_add(read_bytes as u64);

        if last_emit.elapsed() >= PROGRESS_THROTTLE_INTERVAL {
            on_event(
                ModelDownloadEvent {
                    model: model_name.to_string(),
                    downloaded_bytes: written,
                    total_bytes,
                    percent: calculate_percent(written, total_bytes),
                },
                DownloadEventKind::Progress,
            );
            last_emit = Instant::now();
        }
    }

    if let Err(err) = file.flush() {
        drop(file);
        let _ = fs::remove_file(part_path);
        return Err(AttemptOutcome::Retryable(format!(
            "failed to flush '{}': {err}",
            part_path.display()
        )));
    }
    drop(file);

    if let Some(expected) = total_bytes {
        if written != expected {
            let _ = fs::remove_file(part_path);
            return Err(AttemptOutcome::Retryable(format!(
                "incomplete download: received {written} of {expected} bytes"
            )));
        }
    }

    if let Err(err) = fs::rename(part_path, dest) {
        let _ = fs::remove_file(part_path);
        return Err(AttemptOutcome::Retryable(format!(
            "failed to rename '{}' to '{}': {err}",
            part_path.display(),
            dest.display()
        )));
    }

    Ok((written, total_bytes))
}

/// Downloads a resolved model to `dest` via `dest.bin.part`, retrying up to [`DOWNLOAD_ATTEMPTS`] times.
pub fn download_model_with<F>(
    model_name: &str,
    dest: &Path,
    downloader: &dyn HttpDownloader,
    cancel: &AtomicBool,
    mut on_event: F,
) -> Result<(), ModelError>
where
    F: FnMut(ModelDownloadEvent, DownloadEventKind),
{
    if cancel.load(Ordering::SeqCst) {
        return Err(ModelError::Cancelled {
            model: model_name.to_string(),
        });
    }

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| ModelError::DownloadFailed {
            model: model_name.to_string(),
            attempts: 0,
            cause: format!("failed to create directory '{}': {err}", parent.display()),
        })?;
    }

    let url = model_url(model_name);
    let part_path = part_path_for(dest);

    on_event(
        ModelDownloadEvent {
            model: model_name.to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0,
        },
        DownloadEventKind::Started,
    );

    let mut last_cause = String::from("unknown download error");

    for _attempt in 1..=DOWNLOAD_ATTEMPTS {
        match download_once(
            model_name,
            &url,
            &part_path,
            dest,
            downloader,
            cancel,
            &mut on_event,
        ) {
            Ok((written, total_bytes)) => {
                on_event(
                    ModelDownloadEvent {
                        model: model_name.to_string(),
                        downloaded_bytes: written,
                        total_bytes: total_bytes.or(Some(written)),
                        percent: 100,
                    },
                    DownloadEventKind::Completed,
                );
                return Ok(());
            }
            Err(AttemptOutcome::Cancelled) => {
                let _ = fs::remove_file(&part_path);
                on_event(
                    ModelDownloadEvent {
                        model: model_name.to_string(),
                        downloaded_bytes: 0,
                        total_bytes: None,
                        percent: 0,
                    },
                    DownloadEventKind::Failed,
                );
                return Err(ModelError::Cancelled {
                    model: model_name.to_string(),
                });
            }
            Err(AttemptOutcome::Retryable(cause)) => {
                last_cause = cause;
            }
        }
    }

    let _ = fs::remove_file(&part_path);
    on_event(
        ModelDownloadEvent {
            model: model_name.to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0,
        },
        DownloadEventKind::Failed,
    );

    Err(ModelError::DownloadFailed {
        model: model_name.to_string(),
        attempts: DOWNLOAD_ATTEMPTS,
        cause: last_cause,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Mutex};

    use crate::config::VALID_MODEL_NAMES;

    struct FixedVram(Option<f64>);
    impl VramDetector for FixedVram {
        fn total_vram_gb(&self) -> Option<f64> {
            self.0
        }
    }

    type Responder = Box<dyn FnMut(&str, usize, &Path) -> Result<HttpResponseStream, String> + Send>;

    struct ScriptedDownloader {
        calls: AtomicUsize,
        urls: Mutex<Vec<String>>,
        part_path: PathBuf,
        responder: Mutex<Responder>,
    }

    impl ScriptedDownloader {
        fn new<F>(part_path: PathBuf, responder: F) -> Self
        where
            F: FnMut(&str, usize, &Path) -> Result<HttpResponseStream, String> + Send + 'static,
        {
            Self {
                calls: AtomicUsize::new(0),
                urls: Mutex::new(Vec::new()),
                part_path,
                responder: Mutex::new(Box::new(responder)),
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn urls(&self) -> Vec<String> {
            self.urls.lock().unwrap().clone()
        }
    }

    impl HttpDownloader for ScriptedDownloader {
        fn get(&self, url: &str) -> Result<HttpResponseStream, String> {
            let attempt = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            self.urls.lock().unwrap().push(url.to_string());
            let mut guard = self.responder.lock().unwrap();
            (guard)(url, attempt, &self.part_path)
        }
    }

    struct ChunkedReader {
        chunks: Vec<Vec<u8>>,
        index: usize,
        offset: usize,
        delay: Duration,
    }

    impl Read for ChunkedReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            while self.index < self.chunks.len() {
                let chunk = &self.chunks[self.index];
                if self.offset < chunk.len() {
                    let n = (chunk.len() - self.offset).min(buf.len());
                    buf[..n].copy_from_slice(&chunk[self.offset..self.offset + n]);
                    self.offset += n;
                    if self.offset == chunk.len() {
                        self.index += 1;
                        self.offset = 0;
                        if !self.delay.is_zero() {
                            std::thread::sleep(self.delay);
                        }
                    }
                    return Ok(n);
                }
                self.index += 1;
                self.offset = 0;
            }
            Ok(0)
        }
    }

    #[test]
    fn auto_vram_thresholds_at_every_boundary() {
        let cases = [
            (3.9, "tiny"),
            (4.0, "base"),
            (5.9, "base"),
            (6.0, "small"),
            (9.9, "small"),
            (10.0, "medium"),
            (15.9, "medium"),
            (16.0, "large-v3"),
        ];
        for (gb, expected) in cases {
            assert_eq!(
                select_model_for_vram_gb(gb),
                expected,
                "expected {expected} for {gb} GB"
            );
            let resolved = resolve_model_name("auto", &FixedVram(Some(gb))).unwrap();
            assert_eq!(resolved, expected);
        }
    }

    #[test]
    fn auto_vram_detection_failure_falls_back_to_8gb_small() {
        assert_eq!(resolve_model_name("auto", &FixedVram(None)).unwrap(), "small");
        assert_eq!(
            resolve_model_name("auto", &FixedVram(Some(0.0))).unwrap(),
            "small"
        );
        assert_eq!(
            resolve_model_name("auto", &FixedVram(Some(f64::NAN))).unwrap(),
            "small"
        );
    }

    #[test]
    fn parse_nvidia_smi_output_handles_mib_multiline_and_invalid() {
        assert_eq!(parse_nvidia_smi_output("8192\r\n"), Some(8.0));
        assert_eq!(parse_nvidia_smi_output("4096\n8192\n"), Some(4.0));
        assert_eq!(parse_nvidia_smi_output("  16384  "), Some(16.0));
        assert_eq!(parse_nvidia_smi_output(""), None);
        assert_eq!(parse_nvidia_smi_output("N/A"), None);
        assert_eq!(parse_nvidia_smi_output("0"), None);
        assert_eq!(parse_nvidia_smi_output("-1024"), None);
    }

    #[test]
    fn parse_nvidia_smi_memory_usage_handles_valid_multiline_and_invalid() {
        assert_eq!(
            parse_nvidia_smi_memory_usage("1843, 8192\r\n"),
            Some(GpuMemory {
                used_gb: 1843.0 / 1024.0,
                total_gb: 8.0,
            })
        );
        assert_eq!(
            parse_nvidia_smi_memory_usage("0, 8192\n"),
            Some(GpuMemory {
                used_gb: 0.0,
                total_gb: 8.0,
            })
        );
        assert_eq!(
            parse_nvidia_smi_memory_usage("512, 4096\n1024, 8192\n"),
            Some(GpuMemory {
                used_gb: 0.5,
                total_gb: 4.0,
            })
        );
        assert_eq!(parse_nvidia_smi_memory_usage(""), None);
        assert_eq!(parse_nvidia_smi_memory_usage("N/A, N/A"), None);
        assert_eq!(parse_nvidia_smi_memory_usage("8192"), None);
        assert_eq!(parse_nvidia_smi_memory_usage("-10, 8192"), None);
        assert_eq!(parse_nvidia_smi_memory_usage("100, 0"), None);
        assert_eq!(parse_nvidia_smi_memory_usage("100, -8192"), None);
    }

    #[test]
    fn explicit_model_names_map_to_expected_filename_and_url() {
        let vram = FixedVram(Some(24.0));
        let explicit: Vec<&str> = VALID_MODEL_NAMES
            .iter()
            .copied()
            .filter(|name| *name != "auto")
            .collect();
        assert_eq!(explicit.len(), 8);

        for name in explicit {
            let resolved = resolve_model_name(name, &vram).unwrap();
            assert_eq!(resolved, name);
            assert_eq!(model_filename(&resolved), format!("ggml-{name}.bin"));
            assert_eq!(
                model_url(&resolved),
                format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin")
            );
        }

        assert!(matches!(
            resolve_model_name("nonexistent", &vram),
            Err(ModelError::InvalidModelName(_))
        ));
    }

    #[test]
    fn existing_model_file_skips_download() {
        let tmp = tempfile::tempdir().unwrap();
        let models_dir = tmp.path().join(".whisperkey").join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        let existing = models_dir.join("ggml-small.bin");
        std::fs::write(&existing, b"already-here").unwrap();

        let part = part_path_for(&existing);
        let downloader = ScriptedDownloader::new(part, |_, _, _| {
            panic!("HTTP downloader must not be called when model file already exists")
        });
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();

        let res = ensure_model_with(
            tmp.path(),
            "small",
            &FixedVram(Some(8.0)),
            &downloader,
            &cancel,
            |ev, kind| events.push((ev, kind)),
        )
        .unwrap();

        assert_eq!(res.model_name, "small");
        assert_eq!(res.path, existing);
        assert!(!res.downloaded);
        assert_eq!(downloader.calls(), 0);
        assert!(events.is_empty());
    }

    #[test]
    fn missing_model_downloads_once_and_renames_part_to_bin() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp
            .path()
            .join(".whisperkey")
            .join("models")
            .join("ggml-tiny.bin");
        let part = part_path_for(&dest);
        let payload = b"ggml-tiny-weights-payload".to_vec();
        let payload_len = payload.len() as u64;

        let downloader = ScriptedDownloader::new(part.clone(), move |_url, _attempt, _| {
            Ok(HttpResponseStream {
                content_length: Some(payload_len),
                reader: Box::new(Cursor::new(payload.clone())),
            })
        });
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();

        let res = ensure_model_with(
            tmp.path(),
            "tiny",
            &FixedVram(Some(16.0)),
            &downloader,
            &cancel,
            |ev, kind| events.push((ev, kind)),
        )
        .unwrap();

        assert!(res.downloaded);
        assert_eq!(res.model_name, "tiny");
        assert_eq!(res.path, dest);
        assert_eq!(downloader.calls(), 1);
        assert_eq!(
            downloader.urls(),
            vec!["https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin"]
        );
        assert_eq!(std::fs::read(&dest).unwrap(), b"ggml-tiny-weights-payload");
        assert!(!part.exists());

        let (final_ev, final_kind) = events.last().expect("final download event should exist");
        assert_eq!(*final_kind, DownloadEventKind::Completed);
        assert_eq!(final_ev.model, "tiny");
        assert_eq!(final_ev.downloaded_bytes, payload_len);
        assert_eq!(final_ev.total_bytes, Some(payload_len));
        assert_eq!(final_ev.percent, 100);
    }

    #[test]
    fn content_length_mismatch_deletes_part_and_retries_until_success() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp
            .path()
            .join(".whisperkey")
            .join("models")
            .join("ggml-base.bin");
        let part = part_path_for(&dest);
        let full_body = b"complete-model-payload-1234567890".to_vec();
        let expected_len = full_body.len() as u64;
        let part_existed_before_retry = Arc::new(AtomicBool::new(false));
        let part_flag = Arc::clone(&part_existed_before_retry);

        let downloader = ScriptedDownloader::new(part.clone(), move |_url, attempt, part_path| {
            if attempt == 1 {
                Ok(HttpResponseStream {
                    content_length: Some(expected_len),
                    reader: Box::new(Cursor::new(b"short".to_vec())),
                })
            } else {
                part_flag.store(
                    part_path.exists(),
                    std::sync::atomic::Ordering::SeqCst,
                );
                Ok(HttpResponseStream {
                    content_length: Some(expected_len),
                    reader: Box::new(Cursor::new(full_body.clone())),
                })
            }
        });
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();

        let res = ensure_model_with(
            tmp.path(),
            "base",
            &FixedVram(Some(8.0)),
            &downloader,
            &cancel,
            |ev, kind| events.push((ev, kind)),
        )
        .unwrap();

        assert!(res.downloaded);
        assert_eq!(downloader.calls(), 2);
        assert!(
            !part_existed_before_retry.load(std::sync::atomic::Ordering::SeqCst),
            ".part must be removed after content-length mismatch before retry"
        );
        assert!(!dest.with_extension("bin.part").exists());
        assert_eq!(
            std::fs::read(&dest).unwrap(),
            b"complete-model-payload-1234567890"
        );
        assert_eq!(events.last().unwrap().1, DownloadEventKind::Completed);
    }

    #[test]
    fn three_failures_returns_error_with_model_and_cause_and_leaves_no_bin_or_part() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp
            .path()
            .join(".whisperkey")
            .join("models")
            .join("ggml-medium.bin");
        let part = part_path_for(&dest);

        let downloader = ScriptedDownloader::new(part.clone(), |_url, attempt, _| {
            if attempt < 3 {
                Ok(HttpResponseStream {
                    content_length: Some(100),
                    reader: Box::new(Cursor::new(b"truncated".to_vec())),
                })
            } else {
                Err("connection reset by peer".to_string())
            }
        });
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();

        let err = ensure_model_with(
            tmp.path(),
            "medium",
            &FixedVram(Some(12.0)),
            &downloader,
            &cancel,
            |ev, kind| events.push((ev, kind)),
        )
        .unwrap_err();

        assert_eq!(downloader.calls(), 3);
        let msg = err.to_string();
        assert!(msg.contains("medium"), "error should name model: {msg}");
        assert!(
            msg.contains("connection reset by peer"),
            "error should include cause: {msg}"
        );
        assert!(!dest.exists(), "no .bin file should remain on failure");
        assert!(!part.exists(), "no .part file should remain on failure");
        assert_eq!(
            events.last().map(|(_, k)| *k),
            Some(DownloadEventKind::Failed)
        );
    }

    #[test]
    fn progress_events_are_throttled_and_always_emit_final() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp
            .path()
            .join(".whisperkey")
            .join("models")
            .join("ggml-small.bin");
        let part = part_path_for(&dest);
        let chunk_count = 40;
        let chunks = vec![vec![b'a'; 1024]; chunk_count];
        let total = (chunk_count * 1024) as u64;

        let downloader = ScriptedDownloader::new(part, move |_url, _attempt, _| {
            Ok(HttpResponseStream {
                content_length: Some(total),
                reader: Box::new(ChunkedReader {
                    chunks: chunks.clone(),
                    index: 0,
                    offset: 0,
                    delay: Duration::ZERO,
                }),
            })
        });
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();

        download_model_with("small", &dest, &downloader, &cancel, |ev, kind| {
            events.push((ev, kind));
        })
        .unwrap();

        let progress_count = events
            .iter()
            .filter(|(_, kind)| *kind == DownloadEventKind::Progress)
            .count();
        assert!(
            progress_count < chunk_count,
            "expected throttled progress events (< {chunk_count}), got {progress_count}"
        );
        let (last_ev, last_kind) = events.last().unwrap();
        assert_eq!(*last_kind, DownloadEventKind::Completed);
        assert_eq!(last_ev.percent, 100);
        assert_eq!(last_ev.downloaded_bytes, total);
    }

    #[test]
    fn auto_prefers_recommended_when_available_even_if_small_is_bundled() {
        let home = tempfile::tempdir().unwrap();
        let exe = tempfile::tempdir().unwrap();
        let user_dir = home.path().join(".whisperkey").join("models");
        let bundled_dir = exe.path().join("models");
        std::fs::create_dir_all(&user_dir).unwrap();
        std::fs::create_dir_all(&bundled_dir).unwrap();
        let user_medium = user_dir.join("ggml-medium.bin");
        std::fs::write(&user_medium, b"user-medium").unwrap();
        std::fs::write(bundled_dir.join("ggml-small.bin"), b"bundled-small").unwrap();

        let downloader = ScriptedDownloader::new(part_path_for(&user_medium), |_, _, _| {
            panic!("must not download when recommended model is present")
        });
        let cancel = AtomicBool::new(false);

        let res = ensure_model_with_bundled(
            home.path(),
            Some(exe.path()),
            "auto",
            false,
            &FixedVram(Some(12.0)),
            &downloader,
            &cancel,
            |_, _| {},
        )
        .unwrap();

        assert_eq!(res.model_name, "medium");
        assert_eq!(res.path, user_medium);
        assert!(!res.downloaded);
        assert_eq!(downloader.calls(), 0);
    }

    #[test]
    fn auto_falls_back_to_bundled_small_in_place_without_copying_or_downloading() {
        let home = tempfile::tempdir().unwrap();
        let exe = tempfile::tempdir().unwrap();
        let bundled_dir = exe.path().join("models");
        std::fs::create_dir_all(&bundled_dir).unwrap();
        let bundled_small = bundled_dir.join("ggml-small.bin");
        std::fs::write(&bundled_small, b"bundled-small").unwrap();

        let downloader = ScriptedDownloader::new(part_path_for(&bundled_small), |_, _, _| {
            panic!("must not download when bundled small is present")
        });
        let cancel = AtomicBool::new(false);

        let res = ensure_model_with_bundled(
            home.path(),
            Some(exe.path()),
            "auto",
            false,
            &FixedVram(Some(12.0)),
            &downloader,
            &cancel,
            |_, _| {},
        )
        .unwrap();

        assert_eq!(res.model_name, "small");
        assert_eq!(res.path, bundled_small);
        assert!(!res.downloaded);
        assert_eq!(downloader.calls(), 0);
        assert!(!home
            .path()
            .join(".whisperkey")
            .join("models")
            .join("ggml-small.bin")
            .exists());
    }

    #[test]
    fn auto_prefers_user_small_over_bundled_small_when_recommended_missing() {
        let home = tempfile::tempdir().unwrap();
        let exe = tempfile::tempdir().unwrap();
        let user_dir = home.path().join(".whisperkey").join("models");
        let bundled_dir = exe.path().join("models");
        std::fs::create_dir_all(&user_dir).unwrap();
        std::fs::create_dir_all(&bundled_dir).unwrap();
        let user_small = user_dir.join("ggml-small.bin");
        std::fs::write(&user_small, b"user-small").unwrap();
        std::fs::write(bundled_dir.join("ggml-small.bin"), b"bundled-small").unwrap();

        let downloader = ScriptedDownloader::new(part_path_for(&user_small), |_, _, _| {
            panic!("must not download when user small is present")
        });
        let cancel = AtomicBool::new(false);

        let res = ensure_model_with_bundled(
            home.path(),
            Some(exe.path()),
            "auto",
            false,
            &FixedVram(Some(12.0)),
            &downloader,
            &cancel,
            |_, _| {},
        )
        .unwrap();

        assert_eq!(res.model_name, "small");
        assert_eq!(res.path, user_small);
        assert!(!res.downloaded);
        assert_eq!(downloader.calls(), 0);
    }

    #[test]
    fn auto_downloads_recommended_when_neither_recommended_nor_small_is_present() {
        let home = tempfile::tempdir().unwrap();
        let exe = tempfile::tempdir().unwrap();
        let dest = home
            .path()
            .join(".whisperkey")
            .join("models")
            .join("ggml-medium.bin");
        let payload = b"downloaded-medium".to_vec();
        let payload_len = payload.len() as u64;

        let downloader = ScriptedDownloader::new(part_path_for(&dest), move |_, _, _| {
            Ok(HttpResponseStream {
                content_length: Some(payload_len),
                reader: Box::new(Cursor::new(payload.clone())),
            })
        });
        let cancel = AtomicBool::new(false);

        let res = ensure_model_with_bundled(
            home.path(),
            Some(exe.path()),
            "auto",
            false,
            &FixedVram(Some(12.0)),
            &downloader,
            &cancel,
            |_, _| {},
        )
        .unwrap();

        assert_eq!(res.model_name, "medium");
        assert_eq!(res.path, dest);
        assert!(res.downloaded);
        assert_eq!(downloader.calls(), 1);
    }

    #[test]
    fn auto_recommends_small_on_cpu_even_when_larger_model_is_available() {
        let home = tempfile::tempdir().unwrap();
        let exe = tempfile::tempdir().unwrap();
        let user_dir = home.path().join(".whisperkey").join("models");
        let bundled_dir = exe.path().join("models");
        std::fs::create_dir_all(&user_dir).unwrap();
        std::fs::create_dir_all(&bundled_dir).unwrap();
        std::fs::write(user_dir.join("ggml-large-v3.bin"), b"large").unwrap();
        let bundled_small = bundled_dir.join("ggml-small.bin");
        std::fs::write(&bundled_small, b"small").unwrap();

        let downloader = ScriptedDownloader::new(part_path_for(&bundled_small), |_, _, _| {
            panic!("must not download")
        });
        let cancel = AtomicBool::new(false);

        let res = ensure_model_with_bundled(
            home.path(),
            Some(exe.path()),
            "auto",
            true,
            &FixedVram(Some(24.0)),
            &downloader,
            &cancel,
            |_, _| {},
        )
        .unwrap();

        assert_eq!(res.model_name, "small");
        assert_eq!(res.path, bundled_small);
        assert!(!res.downloaded);
        assert_eq!(downloader.calls(), 0);
    }

    #[test]
    fn explicit_model_name_downloads_requested_model_even_when_small_is_bundled() {
        let home = tempfile::tempdir().unwrap();
        let exe = tempfile::tempdir().unwrap();
        let bundled_dir = exe.path().join("models");
        std::fs::create_dir_all(&bundled_dir).unwrap();
        std::fs::write(bundled_dir.join("ggml-small.bin"), b"bundled-small").unwrap();

        let dest = home
            .path()
            .join(".whisperkey")
            .join("models")
            .join("ggml-medium.bin");
        let payload = b"explicit-medium".to_vec();
        let payload_len = payload.len() as u64;
        let downloader = ScriptedDownloader::new(part_path_for(&dest), move |_, _, _| {
            Ok(HttpResponseStream {
                content_length: Some(payload_len),
                reader: Box::new(Cursor::new(payload.clone())),
            })
        });
        let cancel = AtomicBool::new(false);

        let res = ensure_model_with_bundled(
            home.path(),
            Some(exe.path()),
            "medium",
            true,
            &FixedVram(Some(12.0)),
            &downloader,
            &cancel,
            |_, _| {},
        )
        .unwrap();

        assert_eq!(res.model_name, "medium");
        assert_eq!(res.path, dest);
        assert!(res.downloaded);
        assert_eq!(downloader.calls(), 1);
    }
}
