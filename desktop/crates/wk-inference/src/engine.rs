//! Inference engine abstraction and whisper.cpp CUDA backend.

use std::path::Path;

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

use crate::logging;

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
    ) -> FullParams<'static, 'static> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_no_context(true);
        params.set_single_segment(false);
        params.set_n_threads(4);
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
        ctx_params.use_gpu(true);

        let ctx = WhisperContext::new_with_params(path, ctx_params)
            .map_err(|e| format!("failed to initialize whisper context: {e}"))?;
        let state = ctx
            .create_state()
            .map_err(|e| format!("failed to create whisper state: {e}"))?;

        let params_template = Self::build_params(
            config.language.as_deref(),
            config.initial_prompt.as_deref(),
        );

        let model = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| config.model_path.clone());

        let gpu = logging::cuda_detected();

        self.loaded = Some(LoadedModel {
            state,
            _ctx: ctx,
            params_template,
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

        model
            .state
            .full(model.params_template.clone(), samples)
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
