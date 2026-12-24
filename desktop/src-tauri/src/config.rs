//! Application configuration loading, validation, one-time Python import, and atomic persistence.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const VALID_MODEL_NAMES: &[&str] = &[
    "auto",
    "tiny",
    "base",
    "small",
    "medium",
    "large-v1",
    "large-v2",
    "large-v3",
    "large-v3-turbo",
];

pub const VALID_MODEL_DEVICES: &[&str] = &["auto", "cuda", "cpu"];

pub const VALID_OVERLAY_POSITIONS: &[&str] =
    &["bottom-right", "bottom-left", "top-right", "top-left"];

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub app: AppConfig,
    pub model: ModelConfig,
    pub audio: AudioSettings,
    pub hotkeys: HotkeysConfig,
    pub overlay: OverlayConfig,
    pub transcription: TranscriptionConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub first_run: bool,
    pub load_on_start: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            first_run: true,
            load_on_start: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelConfig {
    pub name: String,
    pub device: String,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            name: "auto".to_string(),
            device: "auto".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub device: String,
    pub sample_rate: i64,
    pub channels: i64,
    pub dtype: String,
    pub queue_maxsize: i64,
    pub notification_sounds: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            device: String::new(),
            sample_rate: 16_000,
            channels: 1,
            dtype: "float32".to_string(),
            queue_maxsize: 100,
            notification_sounds: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToggleKey {
    Single(String),
    Combo(Vec<String>),
}

impl Default for ToggleKey {
    fn default() -> Self {
        Self::Single("f10".to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysConfig {
    pub ptt: String,
    pub toggle: ToggleKey,
    pub load_model_key: String,
    pub cancel: String,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self {
            ptt: "f9".to_string(),
            toggle: ToggleKey::default(),
            load_model_key: String::new(),
            cancel: "esc".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    pub enabled: bool,
    pub position: String,
    pub opacity: f64,
    pub font_size: i64,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: "bottom-right".to_string(),
            opacity: 0.85,
            font_size: 14,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranscriptionConfig {
    pub language: String,
    pub prompt: String,
    pub min_duration: f64,
    pub max_duration: f64,
    pub threads: i64,
    pub beam_size: i64,
    pub suppress_non_speech: bool,
    pub vad: bool,
}

impl Default for TranscriptionConfig {
    fn default() -> Self {
        Self {
            language: String::new(),
            prompt: "Nota técnica. Testing code, PRs, backend logs. Spanglish mode.".to_string(),
            min_duration: 0.3,
            max_duration: 600.0,
            threads: 0,
            beam_size: 5,
            suppress_non_speech: true,
            vad: false,
        }
    }
}

/// Returns the `%APPDATA%` directory if set and non-empty.
pub fn default_appdata_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Returns the WhispeRRust config file path under `base_dir`.
pub fn config_path_in(base_dir: &Path) -> PathBuf {
    base_dir.join("WhispeRRust").join("config.toml")
}

/// Returns the canonical WhispeRRust config file path under `%APPDATA%`, if `APPDATA` is set.
pub fn default_config_path() -> Option<PathBuf> {
    default_appdata_dir().map(|base| config_path_in(&base))
}

/// Returns the legacy Python WhisperKey config file path under `base_dir`.
pub fn python_config_path_in(base_dir: &Path) -> PathBuf {
    base_dir.join("WhisperKey").join("config.toml")
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn validate_model_name(name: &str) -> Result<(), String> {
    if !VALID_MODEL_NAMES.contains(&name) {
        return Err(format!(
            "model.name must be one of {VALID_MODEL_NAMES:?}, got '{name}'"
        ));
    }
    Ok(())
}

fn validate_model_device(device: &str) -> Result<(), String> {
    let lower = device.to_ascii_lowercase();
    if !VALID_MODEL_DEVICES.contains(&lower.as_str()) {
        return Err(format!(
            "model.device must be one of {VALID_MODEL_DEVICES:?}, got '{device}'"
        ));
    }
    Ok(())
}

fn validate_audio_channels(channels: i64) -> Result<(), String> {
    if !(1..=2).contains(&channels) {
        return Err(format!(
            "audio.channels must be 1 or 2, got {channels}"
        ));
    }
    Ok(())
}

fn validate_audio_sample_rate(sample_rate: i64) -> Result<(), String> {
    if sample_rate < 8_000 {
        return Err(format!(
            "audio.sample_rate must be an integer >= 8000, got {sample_rate}"
        ));
    }
    Ok(())
}

fn validate_audio_queue_maxsize(queue_maxsize: i64) -> Result<(), String> {
    if queue_maxsize < 0 {
        return Err(format!(
            "audio.queue_maxsize must be an integer >= 0, got {queue_maxsize}"
        ));
    }
    Ok(())
}

fn validate_min_duration(min_duration: f64) -> Result<(), String> {
    if !min_duration.is_finite() || min_duration <= 0.0 {
        return Err(format!(
            "transcription.min_duration must be > 0.0, got {min_duration}"
        ));
    }
    Ok(())
}

fn validate_threads(threads: i64) -> Result<(), String> {
    if threads < 0 {
        return Err(format!(
            "transcription.threads must be an integer >= 0 (0 = auto), got {threads}"
        ));
    }
    Ok(())
}

fn validate_beam_size(beam_size: i64) -> Result<(), String> {
    if beam_size < 1 {
        return Err(format!(
            "transcription.beam_size must be an integer >= 1, got {beam_size}"
        ));
    }
    Ok(())
}

fn validate_overlay_position(position: &str) -> Result<(), String> {
    if !VALID_OVERLAY_POSITIONS.contains(&position) {
        return Err(format!(
            "overlay.position must be one of {VALID_OVERLAY_POSITIONS:?}, got '{position}'"
        ));
    }
    Ok(())
}

fn validate_overlay_opacity(opacity: f64) -> Result<(), String> {
    if !opacity.is_finite() || !(0.1..=1.0).contains(&opacity) {
        return Err(format!(
            "overlay.opacity must be between 0.1 and 1.0, got {opacity}"
        ));
    }
    Ok(())
}

fn validate_overlay_font_size(font_size: i64) -> Result<(), String> {
    if font_size < 1 {
        return Err(format!(
            "overlay.font_size must be a positive integer, got {font_size}"
        ));
    }
    Ok(())
}

fn validate_ptt(ptt: &str) -> Result<(), String> {
    if ptt.trim().is_empty() {
        return Err(format!(
            "hotkeys.ptt must be a non-empty string, got '{ptt}'"
        ));
    }
    crate::hotkeys::validate_shortcut(ptt).map_err(|e| format!("hotkeys.ptt: {e}"))?;
    Ok(())
}

fn validate_toggle(toggle: &ToggleKey) -> Result<(), String> {
    match toggle {
        ToggleKey::Single(key) => {
            if key.trim().is_empty() {
                return Err(format!(
                    "hotkeys.toggle must be a non-empty string or non-empty list of strings, got '{key}'"
                ));
            }
        }
        ToggleKey::Combo(keys) => {
            if keys.is_empty() {
                return Err(
                    "hotkeys.toggle must not be an empty list (expected non-empty key strings)"
                        .to_string(),
                );
            }
            let mut normalized = BTreeSet::new();
            for key in keys {
                let trimmed = key.trim();
                if trimmed.is_empty() {
                    return Err(format!(
                        "hotkeys.toggle must contain only non-empty strings, got {keys:?}"
                    ));
                }
                normalized.insert(trimmed.to_ascii_lowercase());
            }
            if normalized.len() == 2 && normalized.contains("win") && normalized.contains("l") {
                eprintln!(
                    "[whisperkey] warning: hotkeys.toggle = ['win', 'l'] conflicts with Windows screen lock"
                );
            }
        }
    }
    crate::hotkeys::validate_toggle_shortcut(toggle).map_err(|e| format!("hotkeys.toggle: {e}"))?;
    Ok(())
}

fn validate_cancel(cancel: &str) -> Result<(), String> {
    if cancel.trim().is_empty() {
        return Ok(());
    }
    crate::hotkeys::validate_shortcut(cancel).map_err(|e| format!("hotkeys.cancel: {e}"))
}

fn validate_load_model_key(load_model_key: &str) -> Result<(), String> {
    if load_model_key.trim().is_empty() {
        return Ok(());
    }
    crate::hotkeys::validate_shortcut(load_model_key)
        .map_err(|e| format!("hotkeys.load_model_key: {e}"))
}

/// Validates all configuration values using the Python WhisperKey rules.
pub fn validate_config(config: &Config) -> Result<(), String> {
    validate_model_name(&config.model.name)?;
    validate_model_device(&config.model.device)?;
    validate_audio_channels(config.audio.channels)?;
    validate_audio_sample_rate(config.audio.sample_rate)?;
    validate_audio_queue_maxsize(config.audio.queue_maxsize)?;
    validate_min_duration(config.transcription.min_duration)?;
    validate_threads(config.transcription.threads)?;
    validate_beam_size(config.transcription.beam_size)?;
    validate_overlay_position(&config.overlay.position)?;
    validate_overlay_opacity(config.overlay.opacity)?;
    validate_overlay_font_size(config.overlay.font_size)?;
    validate_ptt(&config.hotkeys.ptt)?;
    validate_toggle(&config.hotkeys.toggle)?;
    validate_cancel(&config.hotkeys.cancel)?;
    validate_load_model_key(&config.hotkeys.load_model_key)?;
    Ok(())
}

fn format_toml_str(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

fn format_toml_float(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        toml::Value::Float(value).to_string()
    }
}

fn format_toggle_key(toggle: &ToggleKey) -> String {
    match toggle {
        ToggleKey::Single(key) => format_toml_str(key),
        ToggleKey::Combo(keys) => toml::Value::Array(
            keys.iter()
                .map(|k| toml::Value::String(k.clone()))
                .collect(),
        )
        .to_string(),
    }
}

/// Renders a commented TOML template populated with the values in `config`.
pub fn render_config_toml(config: &Config) -> String {
    format!(
        "\
# WhispeRRust — Configuration
# Edit this file to customize the application.
# Changes apply on the next application start (unless saved via settings).

[model]
# Whisper model. Options: auto, tiny, base, small, medium, large-v1, large-v2, large-v3, large-v3-turbo
name = {model_name}
# Compute backend: \"auto\" detects NVIDIA GPU; \"cuda\" forces GPU; \"cpu\" forces CPU
device = {model_device}

[audio]
# Microphone device name substring (\"\" = system default input device)
device = {audio_device}
# Capture sample rate in Hz (do not change unless troubleshooting audio)
sample_rate = {sample_rate}
# Number of audio channels (1 = mono recommended, 2 = stereo)
channels = {channels}
# Internal audio sample format
dtype = {dtype}
# Maximum audio queue capacity; oldest chunks are dropped when full (0 = unbounded)
queue_maxsize = {queue_maxsize}
# Play notification beeps for start, stop, ready, and errors
notification_sounds = {notification_sounds}

[hotkeys]
# Push-to-Talk key (hold while speaking)
ptt = {ptt}
# Toggle key or key combination (press to start recording, press again to stop)
toggle = {toggle}
# Optional key to toggle Game Mode (load/unload model); \"\" = disabled
load_model_key = {load_model_key}
# Key to discard the active recording without transcribing it (\"\" = disabled)
cancel = {cancel}

[overlay]
# Show floating recording status indicator on screen
enabled = {overlay_enabled}
# Indicator corner: \"bottom-right\", \"bottom-left\", \"top-right\", or \"top-left\"
position = {overlay_position}
# Indicator opacity (0.1 = nearly invisible, 1.0 = solid)
opacity = {opacity}
# Indicator font size in points
font_size = {font_size}

[app]
# Whether this is the first launch of the application
first_run = {first_run}
# Automatically load the Whisper model when the application starts
load_on_start = {load_on_start}

[transcription]
# Transcription language (\"\" = auto-detect, recommended for Spanglish)
language = {language}
# Initial prompt guiding bilingual transcription
prompt = {prompt}
# Minimum speech duration in seconds before transcribing (avoids noise)
min_duration = {min_duration}
# Maximum recording duration in seconds before cutting and transcribing
max_duration = {max_duration}
# CPU threads for inference (0 = automatic)
threads = {threads}
# Beam search width (1 = greedy, faster and less accurate)
beam_size = {beam_size}
# Suppress non-speech tokens (music, applause, noise) in the decoder
suppress_non_speech = {suppress_non_speech}
# Voice activity detection (VAD) to trim silence before transcribing
vad = {vad}
",
        model_name = format_toml_str(&config.model.name),
        model_device = format_toml_str(&config.model.device),
        audio_device = format_toml_str(&config.audio.device),
        sample_rate = config.audio.sample_rate,
        channels = config.audio.channels,
        dtype = format_toml_str(&config.audio.dtype),
        queue_maxsize = config.audio.queue_maxsize,
        notification_sounds = config.audio.notification_sounds,
        ptt = format_toml_str(&config.hotkeys.ptt),
        toggle = format_toggle_key(&config.hotkeys.toggle),
        load_model_key = format_toml_str(&config.hotkeys.load_model_key),
        cancel = format_toml_str(&config.hotkeys.cancel),
        overlay_enabled = config.overlay.enabled,
        overlay_position = format_toml_str(&config.overlay.position),
        opacity = format_toml_float(config.overlay.opacity),
        font_size = config.overlay.font_size,
        first_run = config.app.first_run,
        load_on_start = config.app.load_on_start,
        language = format_toml_str(&config.transcription.language),
        prompt = format_toml_str(&config.transcription.prompt),
        min_duration = format_toml_float(config.transcription.min_duration),
        max_duration = format_toml_float(config.transcription.max_duration),
        threads = config.transcription.threads,
        beam_size = config.transcription.beam_size,
        suppress_non_speech = config.transcription.suppress_non_speech,
        vad = config.transcription.vad,
    )
}

/// Validates `config` and atomically writes it to `path` via a same-directory temp file.
pub fn write_config_to(path: &Path, config: &Config) -> Result<(), String> {
    validate_config(config)?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("config path '{}' has no parent directory", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create config directory '{}': {e}", parent.display()))?;

    let rendered = render_config_toml(config);
    let pid = std::process::id();
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    let tmp_path = parent.join(format!("{file_name}.tmp-{pid}-{seq}"));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(rendered.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("failed to write config '{}': {err}", path.display()));
    }
    Ok(())
}

/// Validates and atomically writes `config` to `%APPDATA%\WhispeRRust\config.toml`.
pub fn write_config(config: &Config) -> Result<(), String> {
    let base_dir = default_appdata_dir()
        .ok_or_else(|| "APPDATA environment variable is not set".to_string())?;
    write_config_to(&config_path_in(&base_dir), config)
}

fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn backup_bad_config(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let ts = unix_timestamp_secs();
    let mut candidate = parent.join(format!("config.toml.bak-{ts}"));
    let mut suffix = 1u32;
    while candidate.exists() {
        candidate = parent.join(format!("config.toml.bak-{ts}-{suffix}"));
        suffix += 1;
    }
    match fs::copy(path, &candidate) {
        Ok(_) => {
            eprintln!(
                "[whisperkey] warning: backed up invalid config to '{}'",
                candidate.display()
            );
            true
        }
        Err(err) => {
            eprintln!(
                "[whisperkey] warning: failed to back up invalid config '{}': {err}",
                path.display()
            );
            false
        }
    }
}

fn recover_invalid_own_config(path: &Path) -> Config {
    let defaults = Config::default();
    if backup_bad_config(path) {
        if let Err(err) = write_config_to(path, &defaults) {
            eprintln!(
                "[whisperkey] warning: failed to write default config '{}': {err}",
                path.display()
            );
        }
    }
    defaults
}

fn deep_merge_tables(base: &mut toml::Table, override_table: &toml::Table) {
    for (key, val) in override_table {
        match (base.get_mut(key), val) {
            (Some(toml::Value::Table(base_sub)), toml::Value::Table(over_sub)) => {
                deep_merge_tables(base_sub, over_sub);
            }
            _ => {
                base.insert(key.clone(), val.clone());
            }
        }
    }
}

fn parse_and_validate_existing(text: &str) -> Result<Config, String> {
    let user_table: toml::Table =
        toml::from_str(text).map_err(|e| format!("TOML parse error: {e}"))?;
    let mut base_table = match toml::Value::try_from(Config::default())
        .map_err(|e| format!("default serialization error: {e}"))?
    {
        toml::Value::Table(t) => t,
        _ => return Err("default config did not serialize to a table".to_string()),
    };
    deep_merge_tables(&mut base_table, &user_table);
    let config: Config = toml::Value::Table(base_table)
        .try_into()
        .map_err(|e| format!("config deserialization error: {e}"))?;
    validate_config(&config)?;
    Ok(config)
}

fn extract_table<'a>(root: &'a toml::Table, section: &str) -> Option<&'a toml::Table> {
    root.get(section).and_then(toml::Value::as_table)
}

fn value_as_f64(value: &toml::Value) -> Option<f64> {
    match value {
        toml::Value::Float(f) => Some(*f),
        toml::Value::Integer(i) => Some(*i as f64),
        _ => None,
    }
}

fn import_key_or_default<T, F>(
    section_table: Option<&toml::Table>,
    section: &str,
    key: &str,
    target: &mut T,
    extract: F,
    validate: impl Fn(&T) -> Result<(), String>,
) where
    F: Fn(&toml::Value) -> Option<T>,
{
    let Some(table) = section_table else {
        return;
    };
    let Some(raw) = table.get(key) else {
        return;
    };
    let Some(parsed) = extract(raw) else {
        eprintln!(
            "[whisperkey] warning: ignoring unparseable {section}.{key} during Python config import; using default"
        );
        return;
    };
    if let Err(err) = validate(&parsed) {
        eprintln!(
            "[whisperkey] warning: ignoring invalid {section}.{key} ({err}) during Python config import; using default"
        );
        return;
    }
    *target = parsed;
}

fn import_python_table(root: &toml::Table) -> Config {
    let mut cfg = Config::default();

    // Users migrating from Python WhisperKey always see the welcome tour on first WhispeRRust launch.
    cfg.app.first_run = true;

    let model_tbl = extract_table(root, "model");
    import_key_or_default(
        model_tbl,
        "model",
        "name",
        &mut cfg.model.name,
        |v| v.as_str().map(str::to_string),
        |v| validate_model_name(v),
    );
    import_key_or_default(
        model_tbl,
        "model",
        "device",
        &mut cfg.model.device,
        |v| v.as_str().map(str::to_string),
        |v| validate_model_device(v),
    );

    let audio_tbl = extract_table(root, "audio");
    import_key_or_default(
        audio_tbl,
        "audio",
        "device",
        &mut cfg.audio.device,
        |v| v.as_str().map(str::to_string),
        |_| Ok(()),
    );
    import_key_or_default(
        audio_tbl,
        "audio",
        "sample_rate",
        &mut cfg.audio.sample_rate,
        toml::Value::as_integer,
        |v| validate_audio_sample_rate(*v),
    );
    import_key_or_default(
        audio_tbl,
        "audio",
        "channels",
        &mut cfg.audio.channels,
        toml::Value::as_integer,
        |v| validate_audio_channels(*v),
    );
    import_key_or_default(
        audio_tbl,
        "audio",
        "dtype",
        &mut cfg.audio.dtype,
        |v| v.as_str().map(str::to_string),
        |_| Ok(()),
    );
    import_key_or_default(
        audio_tbl,
        "audio",
        "queue_maxsize",
        &mut cfg.audio.queue_maxsize,
        toml::Value::as_integer,
        |v| validate_audio_queue_maxsize(*v),
    );
    import_key_or_default(
        audio_tbl,
        "audio",
        "notification_sounds",
        &mut cfg.audio.notification_sounds,
        toml::Value::as_bool,
        |_| Ok(()),
    );

    let hotkeys_tbl = extract_table(root, "hotkeys");
    import_key_or_default(
        hotkeys_tbl,
        "hotkeys",
        "ptt",
        &mut cfg.hotkeys.ptt,
        |v| v.as_str().map(str::to_string),
        |v| validate_ptt(v),
    );
    import_key_or_default(
        hotkeys_tbl,
        "hotkeys",
        "toggle",
        &mut cfg.hotkeys.toggle,
        |v| match v {
            toml::Value::String(s) => Some(ToggleKey::Single(s.clone())),
            toml::Value::Array(arr) => {
                let mut items = Vec::with_capacity(arr.len());
                for elem in arr {
                    items.push(elem.as_str()?.to_string());
                }
                Some(ToggleKey::Combo(items))
            }
            _ => None,
        },
        validate_toggle,
    );
    import_key_or_default(
        hotkeys_tbl,
        "hotkeys",
        "load_model_key",
        &mut cfg.hotkeys.load_model_key,
        |v| v.as_str().map(str::to_string),
        |v| validate_load_model_key(v),
    );
    import_key_or_default(
        hotkeys_tbl,
        "hotkeys",
        "cancel",
        &mut cfg.hotkeys.cancel,
        |v| v.as_str().map(str::to_string),
        |v| validate_cancel(v),
    );

    let overlay_tbl = extract_table(root, "overlay");
    import_key_or_default(
        overlay_tbl,
        "overlay",
        "enabled",
        &mut cfg.overlay.enabled,
        toml::Value::as_bool,
        |_| Ok(()),
    );
    import_key_or_default(
        overlay_tbl,
        "overlay",
        "position",
        &mut cfg.overlay.position,
        |v| v.as_str().map(str::to_string),
        |v| validate_overlay_position(v),
    );
    import_key_or_default(
        overlay_tbl,
        "overlay",
        "opacity",
        &mut cfg.overlay.opacity,
        value_as_f64,
        |v| validate_overlay_opacity(*v),
    );
    import_key_or_default(
        overlay_tbl,
        "overlay",
        "font_size",
        &mut cfg.overlay.font_size,
        toml::Value::as_integer,
        |_| Ok(()),
    );

    let trans_tbl = extract_table(root, "transcription");
    import_key_or_default(
        trans_tbl,
        "transcription",
        "language",
        &mut cfg.transcription.language,
        |v| v.as_str().map(str::to_string),
        |_| Ok(()),
    );
    import_key_or_default(
        trans_tbl,
        "transcription",
        "prompt",
        &mut cfg.transcription.prompt,
        |v| v.as_str().map(str::to_string),
        |_| Ok(()),
    );
    import_key_or_default(
        trans_tbl,
        "transcription",
        "min_duration",
        &mut cfg.transcription.min_duration,
        value_as_f64,
        |v| validate_min_duration(*v),
    );
    import_key_or_default(
        trans_tbl,
        "transcription",
        "max_duration",
        &mut cfg.transcription.max_duration,
        value_as_f64,
        |_| Ok(()),
    );
    import_key_or_default(
        trans_tbl,
        "transcription",
        "threads",
        &mut cfg.transcription.threads,
        toml::Value::as_integer,
        |v| validate_threads(*v),
    );
    import_key_or_default(
        trans_tbl,
        "transcription",
        "beam_size",
        &mut cfg.transcription.beam_size,
        toml::Value::as_integer,
        |v| validate_beam_size(*v),
    );
    import_key_or_default(
        trans_tbl,
        "transcription",
        "suppress_non_speech",
        &mut cfg.transcription.suppress_non_speech,
        toml::Value::as_bool,
        |_| Ok(()),
    );
    import_key_or_default(
        trans_tbl,
        "transcription",
        "vad",
        &mut cfg.transcription.vad,
        toml::Value::as_bool,
        |_| Ok(()),
    );

    cfg
}

/// Loads configuration from `base_dir`, importing from Python or writing defaults as needed.
pub fn load_config_from(base_dir: &Path) -> Config {
    let whispe_path = config_path_in(base_dir);
    if whispe_path.exists() {
        let text = match fs::read_to_string(&whispe_path) {
            Ok(text) => text,
            Err(err) => {
                eprintln!(
                    "[whisperkey] warning: failed to read '{}': {err}; using default config",
                    whispe_path.display()
                );
                return recover_invalid_own_config(&whispe_path);
            }
        };

        return match parse_and_validate_existing(&text) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!(
                    "[whisperkey] warning: invalid config '{}': {err}; using default config",
                    whispe_path.display()
                );
                recover_invalid_own_config(&whispe_path)
            }
        };
    }

    let python_path = python_config_path_in(base_dir);
    if python_path.exists() {
        let imported = match fs::read_to_string(&python_path) {
            Ok(text) => match toml::from_str::<toml::Table>(&text) {
                Ok(table) => import_python_table(&table),
                Err(err) => {
                    eprintln!(
                        "[whisperkey] warning: failed to parse Python config '{}': {err}; using defaults",
                        python_path.display()
                    );
                    Config::default()
                }
            },
            Err(err) => {
                eprintln!(
                    "[whisperkey] warning: failed to read Python config '{}': {err}; using defaults",
                    python_path.display()
                );
                Config::default()
            }
        };

        if let Err(err) = write_config_to(&whispe_path, &imported) {
            eprintln!(
                "[whisperkey] warning: failed to write imported config '{}': {err}",
                whispe_path.display()
            );
        }
        return imported;
    }

    let defaults = Config::default();
    if let Err(err) = write_config_to(&whispe_path, &defaults) {
        eprintln!(
            "[whisperkey] warning: failed to write default config '{}': {err}",
            whispe_path.display()
        );
    }
    defaults
}

/// Loads configuration from `%APPDATA%`, falling back to defaults if `APPDATA` is unset.
pub fn load_config() -> Config {
    match default_appdata_dir() {
        Some(base_dir) => load_config_from(&base_dir),
        None => {
            eprintln!("[whisperkey] warning: APPDATA environment variable not set; using default config");
            Config::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn defaults_round_trip() {
        let defaults = Config::default();
        let toml_text = render_config_toml(&defaults);
        let parsed: Config = toml::from_str(&toml_text).expect("rendered defaults must parse");
        assert_eq!(parsed, defaults);
        validate_config(&parsed).expect("defaults must validate");
    }

    #[test]
    fn missing_file_writes_commented_template() {
        let tmp = tempfile::tempdir().unwrap();
        let loaded = load_config_from(tmp.path());
        assert_eq!(loaded, Config::default());

        let target = config_path_in(tmp.path());
        assert!(target.exists(), "expected template at {}", target.display());
        let text = fs::read_to_string(&target).unwrap();
        assert!(text.contains('#'), "template must include comments");
        assert!(
            text.contains("device = \"\""),
            "template must include audio.device"
        );
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn partial_file_deep_merges_and_ignores_unknown_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let target = config_path_in(tmp.path());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(
            &target,
            r#"
unknown_top = "ignored"

[audio]
sample_rate = 48000
unknown_audio_key = 123

[hotkeys]
ptt = "f8"
"#,
        )
        .unwrap();

        let loaded = load_config_from(tmp.path());
        let mut expected = Config::default();
        expected.audio.sample_rate = 48_000;
        expected.hotkeys.ptt = "f8".to_string();
        assert_eq!(loaded, expected);
    }

    #[test]
    fn validation_rejects_invalid_model_name_and_device() {
        let mut cfg = Config::default();
        cfg.model.name = "huge".to_string();
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("model.name"), "err: {err}");
        assert!(err.contains("huge"), "err: {err}");

        let mut cfg = Config::default();
        cfg.model.device = "tpu".to_string();
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("model.device"), "err: {err}");
        assert!(err.contains("tpu"), "err: {err}");

        let mut cfg = Config::default();
        cfg.model.device = "CUDA".to_string();
        validate_config(&cfg).expect("device check should be case-insensitive");
    }

    #[test]
    fn validation_rejects_invalid_audio_settings() {
        for bad_channels in [0, 3] {
            let mut cfg = Config::default();
            cfg.audio.channels = bad_channels;
            let err = validate_config(&cfg).unwrap_err();
            assert!(err.contains("audio.channels"), "err: {err}");
            assert!(err.contains(&bad_channels.to_string()), "err: {err}");
        }

        for bad_rate in [7999, -1] {
            let mut cfg = Config::default();
            cfg.audio.sample_rate = bad_rate;
            let err = validate_config(&cfg).unwrap_err();
            assert!(err.contains("audio.sample_rate"), "err: {err}");
            assert!(err.contains(&bad_rate.to_string()), "err: {err}");
        }

        let mut cfg = Config::default();
        cfg.audio.queue_maxsize = -1;
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("audio.queue_maxsize"), "err: {err}");
        assert!(err.contains("-1"), "err: {err}");
    }

    #[test]
    fn validation_rejects_invalid_transcription_settings() {
        for bad_min in [0.0, -0.5, f64::NAN] {
            let mut cfg = Config::default();
            cfg.transcription.min_duration = bad_min;
            let err = validate_config(&cfg).unwrap_err();
            assert!(err.contains("transcription.min_duration"), "err: {err}");
        }

        let mut cfg = Config::default();
        cfg.transcription.threads = -1;
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("transcription.threads"), "err: {err}");
        assert!(err.contains("-1"), "err: {err}");

        let mut cfg = Config::default();
        cfg.transcription.beam_size = 0;
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("transcription.beam_size"), "err: {err}");
        assert!(err.contains('0'), "err: {err}");
    }

    #[test]
    fn validation_rejects_invalid_overlay_and_hotkeys() {
        let mut cfg = Config::default();
        cfg.overlay.position = "center".to_string();
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("overlay.position"), "err: {err}");
        assert!(err.contains("center"), "err: {err}");

        for bad_opacity in [0.05, 1.1, f64::NAN] {
            let mut cfg = Config::default();
            cfg.overlay.opacity = bad_opacity;
            let err = validate_config(&cfg).unwrap_err();
            assert!(err.contains("overlay.opacity"), "err: {err}");
        }

        for bad_ptt in ["", "   "] {
            let mut cfg = Config::default();
            cfg.hotkeys.ptt = bad_ptt.to_string();
            let err = validate_config(&cfg).unwrap_err();
            assert!(err.contains("hotkeys.ptt"), "err: {err}");
        }

        let mut cfg = Config::default();
        cfg.hotkeys.toggle = ToggleKey::Single("  ".to_string());
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("hotkeys.toggle"), "err: {err}");

        let mut cfg = Config::default();
        cfg.hotkeys.toggle = ToggleKey::Combo(vec![]);
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("hotkeys.toggle"), "err: {err}");

        let mut cfg = Config::default();
        cfg.hotkeys.toggle = ToggleKey::Combo(vec!["ctrl".to_string(), " ".to_string()]);
        let err = validate_config(&cfg).unwrap_err();
        assert!(err.contains("hotkeys.toggle"), "err: {err}");

        // ["win", "l"] warns but does not fail validation.
        let mut cfg = Config::default();
        cfg.hotkeys.toggle = ToggleKey::Combo(vec!["win".to_string(), "l".to_string()]);
        validate_config(&cfg).expect("win+l combo should warn, not fail");
    }

    #[test]
    fn corrupt_toml_file_is_backed_up_and_defaults_used() {
        let tmp = tempfile::tempdir().unwrap();
        let target = config_path_in(tmp.path());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        let bad_bytes = b"this is not = [valid toml";
        fs::write(&target, bad_bytes).unwrap();

        let loaded = load_config_from(tmp.path());
        assert_eq!(loaded, Config::default());
        let rewritten: Config = toml::from_str(&fs::read_to_string(&target).unwrap())
            .expect("defaults must replace corrupt config after backup");
        assert_eq!(rewritten, Config::default());

        let backups: Vec<_> = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("config.toml.bak-")
            })
            .collect();
        assert_eq!(backups.len(), 1, "expected exactly one backup file");
        assert_eq!(fs::read(backups[0].path()).unwrap(), bad_bytes);
    }

    #[test]
    fn invalid_values_file_is_backed_up_and_defaults_used() {
        let tmp = tempfile::tempdir().unwrap();
        let target = config_path_in(tmp.path());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        let bad_bytes = b"[audio]\nchannels = 9\n";
        fs::write(&target, bad_bytes).unwrap();

        let loaded = load_config_from(tmp.path());
        assert_eq!(loaded, Config::default());
        let rewritten: Config = toml::from_str(&fs::read_to_string(&target).unwrap())
            .expect("defaults must replace invalid config after backup");
        assert_eq!(rewritten, Config::default());

        let backups: Vec<_> = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("config.toml.bak-")
            })
            .collect();
        assert_eq!(backups.len(), 1, "expected backup of invalid config");
        assert_eq!(fs::read(backups[0].path()).unwrap(), bad_bytes);
    }

    #[test]
    fn python_import_keeps_valid_keys_replaces_invalid_and_leaves_python_file_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let py_path = python_config_path_in(tmp.path());
        fs::create_dir_all(py_path.parent().unwrap()).unwrap();

        let py_bytes = br#"
[app]
first_run = false

[model]
name = "small"
device = "bogus"

[audio]
device = "Blue Yeti"
sample_rate = 48000
channels = 9
queue_maxsize = "not-an-int"

[hotkeys]
ptt = "f8"
toggle = ["ctrl", "shift", "f10"]

[overlay]
opacity = 2.0
position = "top-left"

[transcription]
language = "es"
beam_size = 0
"#;
        fs::write(&py_path, py_bytes).unwrap();

        let loaded = load_config_from(tmp.path());

        // Migrating from Python WhisperKey always shows the welcome tour once.
        assert!(loaded.app.first_run);
        assert_eq!(loaded.model.name, "small");
        assert_eq!(loaded.audio.device, "Blue Yeti");
        assert_eq!(loaded.audio.sample_rate, 48_000);
        assert_eq!(loaded.hotkeys.ptt, "f8");
        assert_eq!(
            loaded.hotkeys.toggle,
            ToggleKey::Combo(vec![
                "ctrl".to_string(),
                "shift".to_string(),
                "f10".to_string(),
            ])
        );
        assert_eq!(loaded.overlay.position, "top-left");
        assert_eq!(loaded.transcription.language, "es");

        // Invalid / wrong-type keys replaced by defaults
        let defaults = Config::default();
        assert_eq!(loaded.model.device, defaults.model.device);
        assert_eq!(loaded.audio.channels, defaults.audio.channels);
        assert_eq!(loaded.audio.queue_maxsize, defaults.audio.queue_maxsize);
        assert!((loaded.overlay.opacity - defaults.overlay.opacity).abs() < f64::EPSILON);
        assert_eq!(loaded.transcription.beam_size, defaults.transcription.beam_size);

        // WhispeRRust file was written with sanitized config
        let rs_path = config_path_in(tmp.path());
        assert!(rs_path.exists());
        let rs_loaded: Config = toml::from_str(&fs::read_to_string(&rs_path).unwrap()).unwrap();
        assert_eq!(rs_loaded, loaded);

        // Python file is untouched and byte-identical
        assert_eq!(fs::read(&py_path).unwrap(), py_bytes);

        // Modify WhispeRRust file and verify second load reads WhispeRRust (does not re-import Python)
        let mut modified = loaded.clone();
        modified.model.name = "medium".to_string();
        write_config_to(&rs_path, &modified).unwrap();
        let reloaded = load_config_from(tmp.path());
        assert_eq!(reloaded.model.name, "medium");
    }

    #[test]
    fn audio_device_survives_write_and_read() {
        let tmp = tempfile::tempdir().unwrap();
        let rs_path = config_path_in(tmp.path());
        let mut cfg = Config::default();
        cfg.audio.device = "USB Condenser Mic".to_string();

        write_config_to(&rs_path, &cfg).expect("write_config_to should succeed");
        let reloaded = load_config_from(tmp.path());
        assert_eq!(reloaded.audio.device, "USB Condenser Mic");
    }

    #[test]
    fn validation_rejects_unparsable_and_lone_modifier_hotkeys() {
        for bad_ptt in ["banana", "ctrl", "ctrl+unknown"] {
            let mut cfg = Config::default();
            cfg.hotkeys.ptt = bad_ptt.to_string();
            let err = validate_config(&cfg)
                .expect_err(&format!("ptt='{bad_ptt}' should fail validation"));
            assert!(err.contains("hotkeys.ptt"), "err: {err}");
        }

        for bad_toggle in [
            ToggleKey::Single("banana".to_string()),
            ToggleKey::Single("alt".to_string()),
            ToggleKey::Combo(vec!["ctrl".to_string(), "shift".to_string()]),
            ToggleKey::Combo(vec!["ctrl".to_string(), "banana".to_string()]),
        ] {
            let mut cfg = Config::default();
            cfg.hotkeys.toggle = bad_toggle.clone();
            let err = validate_config(&cfg)
                .expect_err(&format!("toggle={bad_toggle:?} should fail validation"));
            assert!(err.contains("hotkeys.toggle"), "err: {err}");
        }

        for bad_cancel in ["not_a_key", "shift"] {
            let mut cfg = Config::default();
            cfg.hotkeys.cancel = bad_cancel.to_string();
            let err = validate_config(&cfg)
                .expect_err(&format!("cancel='{bad_cancel}' should fail validation"));
            assert!(err.contains("hotkeys.cancel"), "err: {err}");
        }

        for bad_load in ["not_a_key", "win"] {
            let mut cfg = Config::default();
            cfg.hotkeys.load_model_key = bad_load.to_string();
            let err = validate_config(&cfg)
                .expect_err(&format!("load_model_key='{bad_load}' should fail validation"));
            assert!(err.contains("hotkeys.load_model_key"), "err: {err}");
        }

        // Empty cancel and load_model_key mean disabled and must remain valid.
        let mut cfg = Config::default();
        cfg.hotkeys.cancel = String::new();
        cfg.hotkeys.load_model_key = String::new();
        validate_config(&cfg).expect("empty cancel and load_model_key should be accepted");
    }

    #[test]
    fn python_import_falls_back_per_key_for_unparsable_hotkeys() {
        let tmp = tempfile::tempdir().unwrap();
        let py_path = python_config_path_in(tmp.path());
        fs::create_dir_all(py_path.parent().unwrap()).unwrap();
        fs::write(
            &py_path,
            r#"
[hotkeys]
ptt = "ctrl"
toggle = "caps_lock"
cancel = "bogus_key"
load_model_key = "pause"
"#,
        )
        .unwrap();

        let loaded = load_config_from(tmp.path());
        let defaults = Config::default();
        assert_eq!(loaded.hotkeys.ptt, defaults.hotkeys.ptt);
        assert_eq!(loaded.hotkeys.cancel, defaults.hotkeys.cancel);
        assert_eq!(
            loaded.hotkeys.toggle,
            ToggleKey::Single("caps_lock".to_string())
        );
        assert_eq!(loaded.hotkeys.load_model_key, "pause");

        // Also verify unparsable toggle & load_model_key fall back per-key while keeping valid ptt & cancel.
        let tmp2 = tempfile::tempdir().unwrap();
        let py_path2 = python_config_path_in(tmp2.path());
        fs::create_dir_all(py_path2.parent().unwrap()).unwrap();
        fs::write(
            &py_path2,
            r#"
[hotkeys]
ptt = "scroll_lock"
toggle = "banana"
cancel = ""
load_model_key = "shift"
"#,
        )
        .unwrap();

        let loaded2 = load_config_from(tmp2.path());
        assert_eq!(loaded2.hotkeys.ptt, "scroll_lock");
        assert_eq!(loaded2.hotkeys.toggle, defaults.hotkeys.toggle);
        assert_eq!(loaded2.hotkeys.cancel, "");
        assert_eq!(
            loaded2.hotkeys.load_model_key,
            defaults.hotkeys.load_model_key
        );
    }

    #[test]
    fn own_config_with_unparsable_hotkey_is_backed_up_and_defaults_used() {
        let tmp = tempfile::tempdir().unwrap();
        let target = config_path_in(tmp.path());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "[hotkeys]\nptt = \"ctrl\"\n").unwrap();

        let loaded = load_config_from(tmp.path());
        assert_eq!(loaded, Config::default());

        let backups: Vec<_> = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("config.toml.bak-")
            })
            .collect();
        assert_eq!(backups.len(), 1, "expected backup of invalid own config");
    }

    #[test]
    fn invalid_own_config_writes_defaults_after_backup_so_next_launch_creates_no_second_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let target = config_path_in(tmp.path());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        let bad_bytes = b"[hotkeys]\nptt = \"ctrl\"\n";
        fs::write(&target, bad_bytes).unwrap();

        let first_loaded = load_config_from(tmp.path());
        assert_eq!(first_loaded, Config::default());

        let count_backups = || {
            fs::read_dir(target.parent().unwrap())
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("config.toml.bak-")
                })
                .collect::<Vec<_>>()
        };

        let backups_after_first = count_backups();
        assert_eq!(backups_after_first.len(), 1, "expected one backup on first launch");
        assert_eq!(fs::read(backups_after_first[0].path()).unwrap(), bad_bytes);

        let rewritten: Config =
            toml::from_str(&fs::read_to_string(&target).unwrap()).expect("defaults must be written");
        assert_eq!(rewritten, Config::default());

        let second_loaded = load_config_from(tmp.path());
        assert_eq!(second_loaded, Config::default());
        assert_eq!(
            count_backups().len(),
            1,
            "second launch must not create another backup"
        );
    }

    #[test]
    fn validation_rejects_non_positive_overlay_font_size() {
        for bad_size in [0, -4] {
            let mut cfg = Config::default();
            cfg.overlay.font_size = bad_size;
            let err = validate_config(&cfg).unwrap_err();
            assert!(err.contains("overlay.font_size"), "err: {err}");
        }
    }

    #[test]
    fn missing_load_on_start_defaults_to_true_and_false_round_trips_with_comment() {
        let tmp = tempfile::tempdir().unwrap();
        let target = config_path_in(tmp.path());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "[app]\nfirst_run = false\n").unwrap();

        let loaded = load_config_from(tmp.path());
        assert!(!loaded.app.first_run, "existing own config must keep first_run");
        assert!(
            loaded.app.load_on_start,
            "missing load_on_start key must default to true"
        );

        let mut updated = loaded.clone();
        updated.app.load_on_start = false;
        let rendered = render_config_toml(&updated);
        assert!(
            rendered.contains("# Automatically load the Whisper model when the application starts"),
            "rendered template must comment load_on_start"
        );
        assert!(rendered.contains("load_on_start = false"));

        write_config_to(&target, &updated).unwrap();
        let reloaded = load_config_from(tmp.path());
        assert!(!reloaded.app.load_on_start);
        assert!(!reloaded.app.first_run);
    }
}
