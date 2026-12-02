//! Stderr logging setup and whisper.cpp log hook redirection.
//!
//! stdout is reserved exclusively for NDJSON protocol messages, so all Rust and
//! whisper.cpp / GGML logs are routed to stderr.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use log::{Level, LevelFilter, Log, Metadata, Record};

static CUDA_DETECTED: AtomicBool = AtomicBool::new(false);
static LOGGER: StderrLogger = StderrLogger;
static INIT_ONCE: OnceLock<()> = OnceLock::new();

struct StderrLogger;

impl StderrLogger {
    fn is_cuda_log(msg: &str) -> bool {
        let lower = msg.to_ascii_lowercase();
        lower.contains("using cuda") || lower.contains("ggml_cuda_init: found")
    }
}

impl Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let max_level = if std::env::var_os("WK_LOG_DEBUG").is_some() {
            Level::Debug
        } else {
            Level::Info
        };
        metadata.level() <= max_level
    }

    fn log(&self, record: &Record<'_>) {
        // Inspect every message regardless of level filter so CUDA init lines
        // are captured even if emitted at Debug/Info.
        let message = format!("{}", record.args());
        if Self::is_cuda_log(&message) {
            CUDA_DETECTED.store(true, Ordering::SeqCst);
        }

        if !self.enabled(record.metadata()) {
            return;
        }

        let trimmed = message.trim_end();
        if trimmed.is_empty() {
            return;
        }

        let mut stderr = io::stderr().lock();
        let _ = writeln!(stderr, "[{}] {}: {}", record.level(), record.target(), trimmed);
    }

    fn flush(&self) {
        let _ = io::stderr().flush();
    }
}

/// Install the stderr logger and redirect whisper.cpp / GGML logging hooks.
pub fn init() {
    INIT_ONCE.get_or_init(|| {
        let _ = log::set_logger(&LOGGER);
        log::set_max_level(LevelFilter::Debug);
        whisper_rs::install_logging_hooks();
    });
}

/// Reset the CUDA-detected flag prior to loading a model.
pub fn reset_cuda_detected() {
    CUDA_DETECTED.store(false, Ordering::SeqCst);
}

/// Return whether whisper.cpp / GGML reported initializing CUDA during model load.
pub fn cuda_detected() -> bool {
    CUDA_DETECTED.load(Ordering::SeqCst)
}
