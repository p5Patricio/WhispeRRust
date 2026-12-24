//! Settings view helpers: device option mapping, model download status, hotkey field validation, and restart diffing.

use std::path::Path;

use serde::Serialize;

use crate::config::{Config, HotkeysConfig};
use crate::models::VramDetector;

/// Selectable audio input device option exposed to the Settings Audio tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AudioDeviceOption {
    pub value: String,
    pub label: String,
}

/// Download status for a single configurable Whisper model option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelOptionInfo {
    pub name: String,
    pub downloaded: bool,
}

/// Model availability overview for the Settings Model tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelsOverview {
    pub auto_resolved_model: String,
    pub models: Vec<ModelOptionInfo>,
}

/// Classification of persisted config changes returned by `save_config`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct SaveConfigOutcome {
    pub restart_required: Vec<String>,
    pub next_load_changes: Vec<String>,
}

/// Per-field validation messages for the Hotkeys settings tab.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct HotkeyFieldErrors {
    pub ptt: Option<String>,
    pub toggle: Option<String>,
    pub cancel: Option<String>,
    pub load_model_key: Option<String>,
}

impl HotkeyFieldErrors {
    /// Returns `true` when all hotkey fields are valid and non-conflicting.
    pub fn is_empty(&self) -> bool {
        self.ptt.is_none()
            && self.toggle.is_none()
            && self.cancel.is_none()
            && self.load_model_key.is_none()
    }
}

/// Read-only runtime metadata shown on the Settings System tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemInfo {
    pub version: String,
    pub config_path: String,
}

/// Prepends the `"System default"` option and maps deduplicated cpal input device names.
pub fn map_input_devices(raw_devices: Vec<String>) -> Vec<AudioDeviceOption> {
    let mut options = vec![AudioDeviceOption {
        value: String::new(),
        label: "System default".to_string(),
    }];
    for name in wk_audio::deduplicate_device_names(raw_devices) {
        options.push(AudioDeviceOption {
            value: name.clone(),
            label: name,
        });
    }
    options
}

/// Resolves `"auto"` via the shared engine resolver and checks download presence for every model option.
pub fn build_models_overview_for_engine<F>(
    vram: &dyn VramDetector,
    use_cpu: bool,
    is_downloaded: F,
) -> ModelsOverview
where
    F: Fn(&str) -> bool,
{
    let auto_resolved_model =
        crate::models::resolve_model_name_for_engine("auto", vram, use_cpu, &is_downloaded)
            .unwrap_or_else(|_| "small".to_string());
    let models = crate::config::VALID_MODEL_NAMES
        .iter()
        .map(|&name| {
            let target = if name == "auto" {
                auto_resolved_model.as_str()
            } else {
                name
            };
            ModelOptionInfo {
                name: name.to_string(),
                downloaded: is_downloaded(target),
            }
        })
        .collect();

    ModelsOverview {
        auto_resolved_model,
        models,
    }
}

/// Resolves `"auto"` via `vram` and checks download presence for every valid model option.
pub fn build_models_overview<F>(vram: &dyn VramDetector, is_downloaded: F) -> ModelsOverview
where
    F: Fn(&str) -> bool,
{
    build_models_overview_for_engine(vram, false, is_downloaded)
}

/// Inspects `home_dir/.whisperkey/models` and optional bundled `exe_dir/models` to build a [`ModelsOverview`].
pub fn get_models_overview_in_with(
    home_dir: &Path,
    exe_dir: Option<&Path>,
    vram: &dyn VramDetector,
    use_cpu: bool,
) -> ModelsOverview {
    build_models_overview_for_engine(vram, use_cpu, |name| {
        crate::resolver::resolve_model_path_with_bundled(home_dir, exe_dir, name, |p| p.is_file())
            .is_ok()
    })
}

/// Inspects `~/.whisperkey/models` under `home_dir` and GPU VRAM to build a [`ModelsOverview`].
pub fn get_models_overview_in(home_dir: &Path, vram: &dyn VramDetector) -> ModelsOverview {
    get_models_overview_in_with(home_dir, None, vram, false)
}

fn normalized_optional_shortcut(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

fn shortcuts_equal_opt(old: &str, new: &str) -> bool {
    let old_trimmed = old.trim();
    let new_trimmed = new.trim();
    if old_trimmed.is_empty() && new_trimmed.is_empty() {
        return true;
    }
    #[cfg(desktop)]
    if let (Ok(a), Ok(b)) = (
        crate::hotkeys::parse_shortcut(old_trimmed),
        crate::hotkeys::parse_shortcut(new_trimmed),
    ) {
        return a == b;
    }
    normalized_optional_shortcut(old) == normalized_optional_shortcut(new)
}

fn toggle_keys_equal(old: &crate::config::ToggleKey, new: &crate::config::ToggleKey) -> bool {
    #[cfg(desktop)]
    if let (Ok(a), Ok(b)) = (
        crate::hotkeys::parse_toggle_shortcut(old),
        crate::hotkeys::parse_toggle_shortcut(new),
    ) {
        return a == b;
    }
    old == new
}

fn hotkeys_changed(old: &HotkeysConfig, new: &HotkeysConfig) -> bool {
    !shortcuts_equal_opt(&old.ptt, &new.ptt)
        || !toggle_keys_equal(&old.toggle, &new.toggle)
        || !shortcuts_equal_opt(&old.cancel, &new.cancel)
        || !shortcuts_equal_opt(&old.load_model_key, &new.load_model_key)
}

/// Compares `old` and `new` configurations and classifies changes by restart vs next-model-load scope.
pub fn diff_config_changes(old: &Config, new: &Config) -> SaveConfigOutcome {
    let mut restart_required = Vec::new();
    let mut next_load_changes = Vec::new();

    if hotkeys_changed(&old.hotkeys, &new.hotkeys) {
        restart_required.push("Hotkeys".to_string());
    }
    if old.audio.notification_sounds != new.audio.notification_sounds {
        restart_required.push("Notification sounds".to_string());
    }
    if old.audio.sample_rate != new.audio.sample_rate
        || old.audio.channels != new.audio.channels
        || old.audio.queue_maxsize != new.audio.queue_maxsize
        || old.audio.dtype != new.audio.dtype
    {
        restart_required.push("Audio capture".to_string());
    }
    if old.overlay.enabled != new.overlay.enabled
        || old.overlay.position != new.overlay.position
        || (old.overlay.opacity - new.overlay.opacity).abs() > 1e-6
        || old.overlay.font_size != new.overlay.font_size
    {
        restart_required.push("Overlay".to_string());
    }

    if old.model.name != new.model.name
        || !old.model.device.eq_ignore_ascii_case(&new.model.device)
    {
        next_load_changes.push("Model".to_string());
    }
    if old.transcription.language != new.transcription.language {
        next_load_changes.push("Language".to_string());
    }
    if old.transcription.prompt != new.transcription.prompt {
        next_load_changes.push("Prompt".to_string());
    }

    SaveConfigOutcome {
        restart_required,
        next_load_changes,
    }
}

/// Validates every hotkey field individually and flags duplicate shortcut bindings.
pub fn validate_hotkey_fields(hotkeys_cfg: &HotkeysConfig) -> HotkeyFieldErrors {
    let mut errors = HotkeyFieldErrors::default();

    #[cfg(desktop)]
    {
        use tauri_plugin_global_shortcut::Shortcut;

        let mut seen: Vec<(&'static str, Shortcut)> = Vec::new();

        let ptt_trimmed = hotkeys_cfg.ptt.trim();
        if ptt_trimmed.is_empty() {
            errors.ptt = Some("Push-to-Talk hotkey must not be empty".to_string());
        } else {
            match crate::hotkeys::parse_shortcut(ptt_trimmed) {
                Ok(shortcut) => seen.push(("Push-to-Talk", shortcut)),
                Err(err) => errors.ptt = Some(err),
            }
        }

        match crate::hotkeys::parse_toggle_shortcut(&hotkeys_cfg.toggle) {
            Ok(shortcut) => {
                if let Some((owner, _)) = seen.iter().find(|(_, existing)| *existing == shortcut) {
                    errors.toggle = Some(format!("Conflicts with {owner}"));
                } else {
                    seen.push(("Toggle", shortcut));
                }
            }
            Err(err) => errors.toggle = Some(err),
        }

        let cancel_trimmed = hotkeys_cfg.cancel.trim();
        if !cancel_trimmed.is_empty() {
            match crate::hotkeys::parse_shortcut(cancel_trimmed) {
                Ok(shortcut) => {
                    if let Some((owner, _)) = seen.iter().find(|(_, existing)| *existing == shortcut)
                    {
                        errors.cancel = Some(format!("Conflicts with {owner}"));
                    } else {
                        seen.push(("Cancel recording", shortcut));
                    }
                }
                Err(err) => errors.cancel = Some(err),
            }
        }

        let load_trimmed = hotkeys_cfg.load_model_key.trim();
        if !load_trimmed.is_empty() {
            match crate::hotkeys::parse_shortcut(load_trimmed) {
                Ok(shortcut) => {
                    if let Some((owner, _)) = seen.iter().find(|(_, existing)| *existing == shortcut)
                    {
                        errors.load_model_key = Some(format!("Conflicts with {owner}"));
                    }
                }
                Err(err) => errors.load_model_key = Some(err),
            }
        }
    }

    #[cfg(not(desktop))]
    {
        if hotkeys_cfg.ptt.trim().is_empty() {
            errors.ptt = Some("Push-to-Talk hotkey must not be empty".to_string());
        }
        if let Err(err) = crate::hotkeys::validate_toggle_shortcut(&hotkeys_cfg.toggle) {
            errors.toggle = Some(err);
        }
    }

    errors
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::config::ToggleKey;

    struct FixedVram(Option<f64>);

    impl VramDetector for FixedVram {
        fn total_vram_gb(&self) -> Option<f64> {
            self.0
        }
    }

    #[test]
    fn map_input_devices_prepends_system_default_deduplicates_and_skips_blank() {
        let mapped = map_input_devices(vec![
            "".to_string(),
            "  USB Mic ".to_string(),
            "Headset".to_string(),
            "USB Mic".to_string(),
            "   ".to_string(),
        ]);

        assert_eq!(
            mapped,
            vec![
                AudioDeviceOption {
                    value: String::new(),
                    label: "System default".to_string(),
                },
                AudioDeviceOption {
                    value: "USB Mic".to_string(),
                    label: "USB Mic".to_string(),
                },
                AudioDeviceOption {
                    value: "Headset".to_string(),
                    label: "Headset".to_string(),
                },
            ]
        );
    }

    #[test]
    fn build_models_overview_maps_auto_vram_and_download_status_for_all_models() {
        let present: HashSet<&'static str> = ["tiny", "small"].into();
        let overview = build_models_overview(&FixedVram(Some(8.0)), |name| present.contains(name));

        assert_eq!(overview.auto_resolved_model, "small");
        assert_eq!(overview.models.len(), crate::config::VALID_MODEL_NAMES.len());

        let auto_entry = overview.models.iter().find(|m| m.name == "auto").unwrap();
        assert!(auto_entry.downloaded, "auto resolves to small which is downloaded");

        let tiny_entry = overview.models.iter().find(|m| m.name == "tiny").unwrap();
        assert!(tiny_entry.downloaded);

        let medium_entry = overview.models.iter().find(|m| m.name == "medium").unwrap();
        assert!(!medium_entry.downloaded);

        // When VRAM is lower (3 GB -> tiny) and tiny is missing but small is present, auto uses small.
        let low_vram_with_small =
            build_models_overview(&FixedVram(Some(3.0)), |name| name == "small");
        assert_eq!(low_vram_with_small.auto_resolved_model, "small");
        assert!(low_vram_with_small
            .models
            .iter()
            .find(|m| m.name == "auto")
            .unwrap()
            .downloaded);

        // When neither recommended tiny nor small is present, auto stays on tiny and reports missing.
        let low_vram_empty = build_models_overview(&FixedVram(Some(3.0)), |_| false);
        assert_eq!(low_vram_empty.auto_resolved_model, "tiny");
        assert!(!low_vram_empty
            .models
            .iter()
            .find(|m| m.name == "auto")
            .unwrap()
            .downloaded);
    }

    #[test]
    fn get_models_overview_in_with_reports_bundled_models_and_matches_cpu_resolution() {
        let home = tempfile::tempdir().unwrap();
        let exe = tempfile::tempdir().unwrap();
        let user_dir = home.path().join(".whisperkey").join("models");
        let bundled_dir = exe.path().join("models");
        std::fs::create_dir_all(&user_dir).unwrap();
        std::fs::create_dir_all(&bundled_dir).unwrap();
        std::fs::write(bundled_dir.join("ggml-small.bin"), b"bundled").unwrap();

        let gpu_overview =
            get_models_overview_in_with(home.path(), Some(exe.path()), &FixedVram(Some(12.0)), false);
        assert_eq!(gpu_overview.auto_resolved_model, "small");
        assert!(gpu_overview
            .models
            .iter()
            .find(|m| m.name == "small")
            .unwrap()
            .downloaded);
        assert!(gpu_overview
            .models
            .iter()
            .find(|m| m.name == "auto")
            .unwrap()
            .downloaded);
        assert!(!gpu_overview
            .models
            .iter()
            .find(|m| m.name == "medium")
            .unwrap()
            .downloaded);

        // On CPU, auto recommends small even when medium is present locally.
        std::fs::write(user_dir.join("ggml-medium.bin"), b"medium").unwrap();
        let cpu_overview =
            get_models_overview_in_with(home.path(), Some(exe.path()), &FixedVram(Some(12.0)), true);
        assert_eq!(cpu_overview.auto_resolved_model, "small");
        assert!(cpu_overview
            .models
            .iter()
            .find(|m| m.name == "auto")
            .unwrap()
            .downloaded);
    }

    #[test]
    fn diff_config_changes_detects_no_changes_as_empty() {
        let cfg = Config::default();
        let outcome = diff_config_changes(&cfg, &cfg);
        assert!(outcome.restart_required.is_empty());
        assert!(outcome.next_load_changes.is_empty());
    }

    #[test]
    fn diff_config_changes_classifies_restart_fields_hotkeys_sounds_overlay_audio_device() {
        let old = Config::default();
        let mut new = old.clone();
        new.hotkeys.ptt = "f8".to_string();
        new.audio.device = "USB Mic".to_string();
        new.audio.notification_sounds = false;
        new.overlay.position = "top-left".to_string();

        let outcome = diff_config_changes(&old, &new);
        assert_eq!(
            outcome.restart_required,
            vec!["Hotkeys", "Notification sounds", "Overlay"]
        );
        assert!(outcome.next_load_changes.is_empty());
    }

    #[test]
    fn diff_config_changes_audio_device_does_not_require_restart() {
        let old = Config::default();
        let mut new = old.clone();
        new.audio.device = "USB Mic".to_string();

        let outcome = diff_config_changes(&old, &new);
        assert!(outcome.restart_required.is_empty());
        assert!(outcome.next_load_changes.is_empty());
    }

    #[test]
    fn diff_config_changes_classifies_next_load_fields_model_language_prompt() {
        let old = Config::default();
        let mut new = old.clone();
        new.model.name = "medium".to_string();
        new.transcription.language = "es".to_string();
        new.transcription.prompt = "Custom prompt".to_string();

        let outcome = diff_config_changes(&old, &new);
        assert!(outcome.restart_required.is_empty());
        assert_eq!(
            outcome.next_load_changes,
            vec!["Model", "Language", "Prompt"]
        );
    }

    #[test]
    fn diff_config_changes_handles_mixed_restart_and_next_load_changes() {
        let old = Config::default();
        let mut new = old.clone();
        new.overlay.opacity = 0.5;
        new.model.device = "cpu".to_string();

        let outcome = diff_config_changes(&old, &new);
        assert_eq!(outcome.restart_required, vec!["Overlay"]);
        assert_eq!(outcome.next_load_changes, vec!["Model"]);
    }

    #[test]
    fn diff_config_changes_treats_equivalent_toggle_single_and_combo_as_unchanged() {
        let mut old = Config::default();
        old.hotkeys.toggle = ToggleKey::Combo(vec![
            "ctrl".to_string(),
            "shift".to_string(),
            "f10".to_string(),
        ]);

        let mut new = old.clone();
        new.hotkeys.toggle = ToggleKey::Single("CTRL + Shift + F10".to_string());

        let outcome = diff_config_changes(&old, &new);
        assert!(
            outcome.restart_required.is_empty(),
            "equivalent toggle shortcut should not trigger restart notice: {:?}",
            outcome.restart_required
        );
    }

    #[test]
    fn validate_hotkey_fields_reports_syntax_errors_and_canonical_duplicates() {
        let defaults = HotkeysConfig::default();
        assert!(validate_hotkey_fields(&defaults).is_empty());

        let bad_syntax = HotkeysConfig {
            ptt: "ctrl".to_string(),
            toggle: ToggleKey::Single("banana".to_string()),
            cancel: "also_bad".to_string(),
            load_model_key: "shift".to_string(),
        };
        let errs = validate_hotkey_fields(&bad_syntax);
        assert!(errs.ptt.is_some());
        assert!(errs.toggle.is_some());
        assert!(errs.cancel.is_some());
        assert!(errs.load_model_key.is_some());

        let dup = HotkeysConfig {
            ptt: "f9".to_string(),
            toggle: ToggleKey::Single("F9".to_string()),
            cancel: "escape".to_string(),
            load_model_key: "esc".to_string(),
        };
        let dup_errs = validate_hotkey_fields(&dup);
        assert!(dup_errs.ptt.is_none());
        assert!(dup_errs.toggle.as_deref().is_some_and(|m| m.contains("Push-to-Talk")));
        assert!(dup_errs.cancel.is_none());
        assert!(dup_errs
            .load_model_key
            .as_deref()
            .is_some_and(|m| m.contains("Cancel")));
    }
}
