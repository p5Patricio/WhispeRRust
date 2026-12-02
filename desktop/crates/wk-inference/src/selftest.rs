//! Development `--selftest` runner for manual GPU verification.

use std::time::Instant;

use hound::{SampleFormat, WavReader};

use crate::engine::{InferenceEngine, LoadConfig, WhisperEngine};

/// Load `model_path`, transcribe 16 kHz mono `wav_path`, and print timings + text to stderr.
pub fn run(model_path: &str, wav_path: &str) -> Result<(), String> {
    let mut reader = WavReader::open(wav_path)
        .map_err(|e| format!("failed to open WAV '{wav_path}': {e}"))?;
    let spec = reader.spec();
    if spec.channels != 1 {
        return Err(format!(
            "expected mono WAV (1 channel), got {} channels",
            spec.channels
        ));
    }
    if spec.sample_rate != 16_000 {
        return Err(format!(
            "expected 16000 Hz WAV, got {} Hz",
            spec.sample_rate
        ));
    }

    let samples: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed reading f32 WAV samples: {e}"))?,
        (SampleFormat::Int, 16) => reader
            .samples::<i16>()
            .map(|res| res.map(|s| f32::from(s) / 32768.0))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed reading i16 WAV samples: {e}"))?,
        (SampleFormat::Int, 24) => {
            const SCALE: f32 = 8_388_608.0;
            reader
                .samples::<i32>()
                .map(|res| res.map(|s| s as f32 / SCALE))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("failed reading i24 WAV samples: {e}"))?
        }
        (SampleFormat::Int, 32) => {
            const SCALE: f32 = 2_147_483_648.0;
            reader
                .samples::<i32>()
                .map(|res| res.map(|s| s as f32 / SCALE))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("failed reading i32 WAV samples: {e}"))?
        }
        (fmt, bits) => {
            return Err(format!(
                "unsupported WAV sample format: {fmt:?} {bits}-bit"
            ));
        }
    };

    let audio_sec = samples.len() as f64 / 16_000.0;
    let mut engine = WhisperEngine::new();

    let load_start = Instant::now();
    let info = engine.load(LoadConfig {
        model_path: model_path.to_string(),
        language: None,
        initial_prompt: None,
    })?;
    let load_ms = load_start.elapsed().as_millis();

    let infer_start = Instant::now();
    let text = engine.transcribe(&samples, 16_000, true)?;
    let inference_ms = infer_start.elapsed().as_millis();

    engine.unload();

    eprintln!(
        "selftest: model={} gpu={} audio_sec={:.2} load_ms={} inference_ms={}",
        info.model, info.gpu, audio_sec, load_ms, inference_ms
    );
    eprintln!("selftest text: {text}");

    Ok(())
}
