//! Inference engine abstraction and whisper.cpp CUDA backend.

use std::path::Path;

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

use crate::logging;

/// 1.1 seconds of 16 kHz mono silence used to warm up GPU kernels before reporting `ready`.
const WARMUP_SAMPLES: usize = 17_600;

/// Error message returned when the host x86/x86_64 processor lacks AVX2 or FMA support.
const UNSUPPORTED_CPU_ERROR: &str = "This PC's processor is not supported: AVX2 is required.";

/// Returns the inference thread count: 4 when using CUDA, or `(available_parallelism / 2).clamp(2, 8)` on CPU.
pub(crate) fn compute_thread_count(using_cuda: bool, available_parallelism: usize) -> i32 {
    if using_cuda {
        4
    } else {
        (available_parallelism / 2).clamp(2, 8) as i32
    }
}

/// Number of 16 kHz samples per whisper encoder context frame.
const SAMPLES_PER_AUDIO_CTX_FRAME: usize = 320;

/// Extra context frames added beyond the audio length.
const AUDIO_CTX_MARGIN_FRAMES: usize = 64;

/// Context frame alignment granularity on CPU.
const AUDIO_CTX_ROUNDING: usize = 64;

/// Minimum CPU `audio_ctx`. whisper.cpp runs language detection with the context size
/// of the previous call, so a very small value would hurt the next dictation.
const AUDIO_CTX_MIN: usize = 512;

/// Maximum `audio_ctx` (whisper's full 30 s context).
const AUDIO_CTX_MAX: usize = 1500;

/// Computes the whisper encoder `audio_ctx` for a dictation.
/// Returns `0` (full context) when CUDA is in use; on CPU sizes the context to cover
/// `sample_count` plus margin, rounded up to a multiple of 64 and clamped to `512..=1500`.
fn audio_ctx_for(using_cuda: bool, sample_count: usize) -> i32 {
    if using_cuda {
        return 0;
    }
    let frames = sample_count.div_ceil(SAMPLES_PER_AUDIO_CTX_FRAME);
    let with_margin = frames.saturating_add(AUDIO_CTX_MARGIN_FRAMES);
    let rounded = with_margin
        .div_ceil(AUDIO_CTX_ROUNDING)
        .saturating_mul(AUDIO_CTX_ROUNDING);
    rounded.clamp(AUDIO_CTX_MIN, AUDIO_CTX_MAX) as i32
}

fn check_cpu_features_with(avx2_and_fma_supported: bool) -> Result<(), String> {
    if avx2_and_fma_supported {
        Ok(())
    } else {
        Err(UNSUPPORTED_CPU_ERROR.to_string())
    }
}

fn check_cpu_features() -> Result<(), String> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        check_cpu_features_with(
            std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma"),
        )
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        Ok(())
    }
}

/// Configuration passed when loading a Whisper model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadConfig {
    pub model_path: String,
    pub language: Option<String>,
    pub initial_prompt: Option<String>,
}

/// Metadata reported once a model is loaded and ready for inference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadInfo {
    pub gpu: bool,
    pub model: String,
}

/// Abstract inference engine so the protocol loop can be tested without a GPU.
pub trait InferenceEngine {
    fn load(&mut self, config: LoadConfig) -> Result<LoadInfo, String>;
    fn transcribe(
        &mut self,
        samples: &[f32],
        sample_rate: u32,
        is_final: bool,
    ) -> Result<String, String>;
    fn unload(&mut self);
}

struct LoadedModel {
    // Declare `state` before `_ctx` so `WhisperState` drops before `WhisperContext`.
    state: WhisperState,
    _ctx: WhisperContext,
    params_template: FullParams<'static, 'static>,
    using_cuda: bool,
}

/// Real `whisper-rs` inference engine holding one resident context and state.
pub struct WhisperEngine {
    loaded: Option<LoadedModel>,
}

impl WhisperEngine {
    pub fn new() -> Self {
        Self { loaded: None }
    }

    fn validate_no_nul(field: &str, value: &str) -> Result<(), String> {
        if value.contains('\0') {
            return Err(format!("{field} contains an interior NUL byte"));
        }
        Ok(())
    }

    fn build_params(
        language: Option<&str>,
        initial_prompt: Option<&str>,
        n_threads: i32,
    ) -> FullParams<'static, 'static> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_no_context(true);
        params.set_single_segment(false);
        params.set_n_threads(n_threads);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_print_special(false);

        match language {
            Some(lang) if !lang.is_empty() && !lang.eq_ignore_ascii_case("auto") => {
                // Box::leak once per model load avoids per-chunk CString allocations in transcribe().
                let leaked: &'static str = Box::leak(lang.to_string().into_boxed_str());
                params.set_language(Some(leaked));
            }
            _ => {
                params.set_language(None);
            }
        }

        if let Some(prompt) = initial_prompt {
            if !prompt.is_empty() {
                params.set_initial_prompt(prompt);
            }
        }

        params
    }
}

impl Default for WhisperEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl InferenceEngine for WhisperEngine {
    fn load(&mut self, config: LoadConfig) -> Result<LoadInfo, String> {
        // Release any previously loaded model/state before loading a new one.
        self.loaded = None;

        check_cpu_features()?;

        Self::validate_no_nul("model_path", &config.model_path)?;
        if let Some(ref lang) = config.language {
            Self::validate_no_nul("language", lang)?;
        }
        if let Some(ref prompt) = config.initial_prompt {
            Self::validate_no_nul("initial_prompt", prompt)?;
        }

        let path = Path::new(&config.model_path);
        if !path.is_file() {
            return Err(format!("model file not found: {}", config.model_path));
        }

        logging::reset_cuda_detected();

        let mut ctx_params = WhisperContextParameters::default();
        ctx_params.use_gpu(cfg!(feature = "cuda"));

        let ctx = WhisperContext::new_with_params(path, ctx_params)
            .map_err(|e| format!("failed to initialize whisper context: {e}"))?;
        let mut state = ctx
            .create_state()
            .map_err(|e| format!("failed to create whisper state: {e}"))?;

        let gpu = cfg!(feature = "cuda") && logging::cuda_detected();
        let parallelism = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(4);
        let n_threads = compute_thread_count(gpu, parallelism);

        let params_template = Self::build_params(
            config.language.as_deref(),
            config.initial_prompt.as_deref(),
            n_threads,
        );

        if gpu {
            // Warm up GPU kernels and catch a broken CUDA backend before reporting ready.
            // Skipped on CPU, where warm-up adds ~9 s to every load with no kernels to compile.
            let warmup_silence = vec![0.0_f32; WARMUP_SAMPLES];
            state
                .full(params_template.clone(), &warmup_silence)
                .map_err(|e| format!("whisper warm-up inference failed: {e}"))?;
        }

        let model = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| config.model_path.clone());

        self.loaded = Some(LoadedModel {
            state,
            _ctx: ctx,
            params_template,
            using_cuda: gpu,
        });

        Ok(LoadInfo { gpu, model })
    }

    fn transcribe(
        &mut self,
        samples: &[f32],
        sample_rate: u32,
        _is_final: bool,
    ) -> Result<String, String> {
        let model = self
            .loaded
            .as_mut()
            .ok_or_else(|| "model not loaded".to_string())?;

        if sample_rate != 16_000 {
            return Err(format!(
                "unsupported sample_rate {sample_rate}: expected 16000 Hz"
            ));
        }

        if samples.is_empty() {
            return Ok(String::new());
        }

        let mut params = model.params_template.clone();
        params.set_audio_ctx(audio_ctx_for(model.using_cuda, samples.len()));
        model
            .state
            .full(params, samples)
            .map_err(|e| format!("whisper inference failed: {e}"))?;

        let mut text = String::new();
        for segment in model.state.as_iter() {
            let seg = segment
                .to_str_lossy()
                .map_err(|e| format!("failed to read segment text: {e}"))?;
            text.push_str(&seg);
        }

        Ok(text.trim().to_string())
    }

    fn unload(&mut self) {
        self.loaded = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_thread_count_keeps_four_for_cuda_and_clamps_half_cores_for_cpu() {
        for cores in [1, 2, 4, 8, 16, 32] {
            assert_eq!(compute_thread_count(true, cores), 4);
        }

        assert_eq!(compute_thread_count(false, 1), 2);
        assert_eq!(compute_thread_count(false, 2), 2);
        assert_eq!(compute_thread_count(false, 4), 2);
        assert_eq!(compute_thread_count(false, 6), 3);
        assert_eq!(compute_thread_count(false, 8), 4);
        assert_eq!(compute_thread_count(false, 12), 6);
        assert_eq!(compute_thread_count(false, 16), 8);
        assert_eq!(compute_thread_count(false, 32), 8);
    }

    #[test]
    fn check_cpu_features_with_returns_clear_error_when_missing() {
        assert_eq!(check_cpu_features_with(true), Ok(()));
        assert_eq!(
            check_cpu_features_with(false),
            Err("This PC's processor is not supported: AVX2 is required.".to_string())
        );
    }

    #[test]
    fn audio_ctx_for_returns_zero_for_cuda() {
        for samples in [0, WARMUP_SAMPLES, 16_000 * 12, 16_000 * 30, 16_000 * 60] {
            assert_eq!(audio_ctx_for(true, samples), 0);
        }
    }

    #[test]
    fn audio_ctx_for_clamps_and_rounds_for_cpu() {
        assert_eq!(audio_ctx_for(false, 0), 512);
        assert_eq!(audio_ctx_for(false, WARMUP_SAMPLES), 512);
        assert_eq!(audio_ctx_for(false, 16_000 * 3), 512);

        let twelve_secs_samples = 16_000 * 12;
        let ctx_12s = audio_ctx_for(false, twelve_secs_samples);
        assert_eq!(ctx_12s, 704);
        assert_eq!(ctx_12s % AUDIO_CTX_ROUNDING as i32, 0);
        assert!(
            ctx_12s
                >= (twelve_secs_samples.div_ceil(SAMPLES_PER_AUDIO_CTX_FRAME)
                    + AUDIO_CTX_MARGIN_FRAMES) as i32
        );

        assert_eq!(audio_ctx_for(false, 16_000 * 30), 1500);
        assert_eq!(audio_ctx_for(false, 16_000 * 45), 1500);
    }
}
