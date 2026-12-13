//! Real-GPU acceptance test exercising `SidecarManager` with `wk-inference` and `ggml-small.bin`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hound::WavReader;
use whisperkey_desktop_lib::sidecar::{EventSink, SidecarConfig, SidecarManager};
use whisperkey_desktop_lib::state::{EngineStatus, RecordingEvent, TranscriptEvent};

#[derive(Default)]
struct AcceptanceEvents {
    statuses: Vec<EngineStatus>,
    transcripts: Vec<TranscriptEvent>,
    stderr_lines: Vec<String>,
}

struct AcceptanceSink {
    events: Mutex<AcceptanceEvents>,
    cv: Condvar,
}

impl AcceptanceSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(AcceptanceEvents::default()),
            cv: Condvar::new(),
        })
    }

    fn ready_count(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .statuses
            .iter()
            .filter(|s| s.state == "ready")
            .count()
    }

    fn wait_for_ready_after(&self, prior_ready_count: usize, timeout: Duration) -> EngineStatus {
        let deadline = Instant::now() + timeout;
        let mut guard = self.events.lock().unwrap();
        loop {
            let ready_events: Vec<&EngineStatus> = guard
                .statuses
                .iter()
                .filter(|s| s.state == "ready")
                .collect();
            if ready_events.len() > prior_ready_count {
                return (*ready_events.last().unwrap()).clone();
            }
            if let Some(err) = guard.statuses.iter().rev().find(|s| s.state == "error") {
                panic!(
                    "engine entered error state while waiting for ready: {:?}; stderr={:?}",
                    err, guard.stderr_lines
                );
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for ready status; statuses={:?}; stderr={:?}",
                    guard.statuses, guard.stderr_lines
                );
            }
            let (next, _) = self.cv.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }

    fn wait_for_transcript(&self, id: u64, timeout: Duration) -> TranscriptEvent {
        let deadline = Instant::now() + timeout;
        let mut guard = self.events.lock().unwrap();
        loop {
            if let Some(found) = guard.transcripts.iter().find(|t| t.id == id).cloned() {
                return found;
            }
            if let Some(err) = guard.statuses.iter().rev().find(|s| s.state == "error") {
                panic!(
                    "engine entered error state while waiting for transcript id={id}: {:?}; stderr={:?}",
                    err, guard.stderr_lines
                );
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for transcript id={id}; transcripts={:?}; statuses={:?}; stderr={:?}",
                    guard.transcripts, guard.statuses, guard.stderr_lines
                );
            }
            let (next, _) = self.cv.wait_timeout(guard, remaining).unwrap();
            guard = next;
        }
    }
}

impl EventSink for AcceptanceSink {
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

    fn log_stderr(&self, line: &str) {
        let mut guard = self.events.lock().unwrap();
        guard.stderr_lines.push(line.to_string());
        self.cv.notify_all();
    }
}

fn resolve_release_inference_binary() -> PathBuf {
    let bin_name = if cfg!(windows) {
        "wk-inference.exe"
    } else {
        "wk-inference"
    };

    let mut candidates = Vec::new();
    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR").filter(|v| !v.is_empty()) {
        candidates.push(PathBuf::from(target_dir).join("release").join(bin_name));
    }
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target")
            .join("release")
            .join(bin_name),
    );
    candidates.push(PathBuf::from("C:/wkt/release").join(bin_name));

    for candidate in &candidates {
        if candidate.is_file() {
            return candidate.clone();
        }
    }

    panic!(
        "release wk-inference binary not found; build it first with `cargo build --release -p wk-inference` (checked: {candidates:?})"
    );
}

fn resolve_small_model() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .expect("USERPROFILE or HOME must be set");
    let model = home
        .join(".whisperkey")
        .join("models")
        .join("ggml-small.bin");
    assert!(
        model.is_file(),
        "expected ggml-small.bin at {}",
        model.display()
    );
    model
}

fn read_vram_used_mib() -> i64 {
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=memory.used",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .expect("failed to execute nvidia-smi");
    assert!(
        output.status.success(),
        "nvidia-smi failed with status {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout
        .lines()
        .find(|line| !line.trim().is_empty())
        .expect("nvidia-smi returned empty output")
        .trim();
    first_line
        .parse::<i64>()
        .unwrap_or_else(|e| panic!("failed to parse nvidia-smi VRAM '{first_line}': {e}"))
}

fn generate_speech_samples_16khz() -> Vec<f32> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let wav_path = std::env::temp_dir().join(format!("wk_gpu_accept_{stamp}.wav"));
    let escaped_path = wav_path.to_string_lossy().replace('\'', "''");

    let script = format!(
        "Add-Type -AssemblyName System.Speech; \
         $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $enVoice = $synth.GetInstalledVoices() | Where-Object {{ $_.VoiceInfo.Culture.Name -like 'en*' }} | Select-Object -First 1; \
         if ($enVoice) {{ $synth.SelectVoice($enVoice.VoiceInfo.Name) }}; \
         $fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono); \
         $synth.SetOutputToWaveFile('{escaped_path}', $fmt); \
         $synth.Speak('Hello from WhisperKey GPU acceptance test. One two three four.'); \
         $synth.Dispose()"
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .expect("failed to run PowerShell SAPI speech synthesis");
    assert!(
        output.status.success(),
        "PowerShell speech synthesis failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let samples = load_wav_16khz_mono(&wav_path);
    let _ = std::fs::remove_file(&wav_path);
    assert!(
        !samples.is_empty(),
        "generated speech WAV contained zero samples"
    );
    samples
}

fn load_wav_16khz_mono(path: &Path) -> Vec<f32> {
    let mut reader = WavReader::open(path)
        .unwrap_or_else(|e| panic!("failed to open generated WAV {}: {e}", path.display()));
    let spec = reader.spec();
    assert_eq!(spec.sample_rate, 16_000, "expected 16000 Hz WAV");
    assert_eq!(spec.channels, 1, "expected mono WAV");

    reader
        .samples::<i16>()
        .map(|s| f32::from(s.expect("failed reading i16 WAV sample")) / 32_768.0)
        .collect()
}

#[test]
#[ignore = "requires CUDA GPU, release wk-inference binary, and ggml-small.bin"]
fn real_gpu_transcribe_and_game_mode_vram_release() {
    let bin_path = resolve_release_inference_binary();
    let model_path = resolve_small_model();
    let samples = generate_speech_samples_16khz();
    let audio_sec = samples.len() as f64 / 16_000.0;

    let baseline_vram = read_vram_used_mib();
    println!(
        "[gpu_acceptance] binary={} model={} audio_sec={audio_sec:.2} baseline_vram_mib={baseline_vram}",
        bin_path.display(),
        model_path.display()
    );

    let sink = AcceptanceSink::new();
    let manager = SidecarManager::with_config(
        sink.clone(),
        SidecarConfig {
            binary_path: Some(bin_path),
            extra_args: Vec::new(),
            model_path: Some(model_path),
            ..SidecarConfig::default()
        },
    );

    let load_start = Instant::now();
    manager.engine_load().expect("engine_load should succeed");
    let ready = sink.wait_for_ready_after(0, Duration::from_secs(60));
    let load_latency_ms = load_start.elapsed().as_millis();
    assert_eq!(
        ready.gpu,
        Some(true),
        "expected CUDA GPU inference to be active; status={ready:?}"
    );

    let loaded_vram = read_vram_used_mib();
    println!(
        "[gpu_acceptance] loaded_vram_mib={loaded_vram} load_latency_ms={load_latency_ms} model={:?} gpu={:?}",
        ready.model, ready.gpu
    );

    let infer1_start = Instant::now();
    manager
        .transcribe_chunk(1, &samples, 16_000, true)
        .expect("transcribe_chunk #1 should succeed");
    let event1 = sink.wait_for_transcript(1, Duration::from_secs(30));
    let infer1_wall_ms = infer1_start.elapsed().as_millis();
    println!(
        "[gpu_acceptance] transcribe_1 text={:?} inference_ms={} wall_ms={} is_final={}",
        event1.text, event1.inference_ms, infer1_wall_ms, event1.is_final
    );
    assert!(
        !event1.text.trim().is_empty(),
        "expected non-empty transcript on first pass"
    );
    assert!(event1.is_final, "expected is_final=true on transcript #1");

    let gm_on_start = Instant::now();
    manager.game_mode_on().expect("game_mode_on should succeed");
    let gm_on_ms = gm_on_start.elapsed().as_millis();
    assert_eq!(manager.status().state, "stopped");

    std::thread::sleep(Duration::from_secs(1));
    let released_vram = read_vram_used_mib();
    let freed_vram = loaded_vram - released_vram;
    println!(
        "[gpu_acceptance] game_mode_on_ms={gm_on_ms} released_vram_mib={released_vram} freed_vram_mib={freed_vram}"
    );
    assert!(
        freed_vram >= 300,
        "expected at least 300 MiB VRAM released after game_mode_on (loaded={loaded_vram}, released={released_vram}, freed={freed_vram})"
    );

    let prior_ready = sink.ready_count();
    let reload_start = Instant::now();
    manager
        .game_mode_off()
        .expect("game_mode_off should succeed");
    let reloaded_ready = sink.wait_for_ready_after(prior_ready, Duration::from_secs(60));
    let reload_latency_ms = reload_start.elapsed().as_millis();
    let reloaded_vram = read_vram_used_mib();
    assert_eq!(reloaded_ready.gpu, Some(true));
    println!(
        "[gpu_acceptance] reloaded_vram_mib={reloaded_vram} reload_latency_ms={reload_latency_ms}"
    );

    let infer2_start = Instant::now();
    manager
        .transcribe_chunk(2, &samples, 16_000, true)
        .expect("transcribe_chunk #2 should succeed");
    let event2 = sink.wait_for_transcript(2, Duration::from_secs(30));
    let infer2_wall_ms = infer2_start.elapsed().as_millis();
    println!(
        "[gpu_acceptance] transcribe_2 text={:?} inference_ms={} wall_ms={} is_final={}",
        event2.text, event2.inference_ms, infer2_wall_ms, event2.is_final
    );
    assert!(
        !event2.text.trim().is_empty(),
        "expected non-empty transcript after game_mode_off"
    );
    assert!(event2.is_final, "expected is_final=true on transcript #2");

    manager
        .game_mode_on()
        .expect("cleanup game_mode_on should succeed");
}
