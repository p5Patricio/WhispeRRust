//! Pure path resolution helpers for the `wk-inference` sidecar binary and Whisper models.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Platform filename of the inference sidecar binary.
pub const SIDECAR_BIN_NAME: &str = if cfg!(windows) {
    "wk-inference.exe"
} else {
    "wk-inference"
};

/// Inputs required to resolve the sidecar executable path deterministically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarResolveContext {
    pub is_debug: bool,
    pub cargo_target_dir: Option<PathBuf>,
    pub manifest_dir: PathBuf,
    pub current_exe_dir: Option<PathBuf>,
}

impl SidecarResolveContext {
    /// Captures resolution inputs from the running process environment.
    pub fn from_env() -> Self {
        let current_exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));

        Self {
            is_debug: cfg!(debug_assertions),
            cargo_target_dir: std::env::var_os("CARGO_TARGET_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            manifest_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
            current_exe_dir,
        }
    }
}

/// Resolves the `wk-inference` executable path using a caller-supplied existence predicate.
pub fn resolve_sidecar_path_with<F>(
    ctx: &SidecarResolveContext,
    exists: F,
) -> Result<PathBuf, Vec<PathBuf>>
where
    F: Fn(&Path) -> bool,
{
    let mut candidates = Vec::new();

    if ctx.is_debug {
        if let Some(target_dir) = &ctx.cargo_target_dir {
            candidates.push(target_dir.join("release").join(SIDECAR_BIN_NAME));
            candidates.push(target_dir.join("debug").join(SIDECAR_BIN_NAME));
        }

        let crate_target = ctx.manifest_dir.join("..").join("target");
        candidates.push(crate_target.join("release").join(SIDECAR_BIN_NAME));
        candidates.push(crate_target.join("debug").join(SIDECAR_BIN_NAME));

        if let Some(exe_dir) = &ctx.current_exe_dir {
            candidates.push(exe_dir.join(SIDECAR_BIN_NAME));
        }
    } else if let Some(exe_dir) = &ctx.current_exe_dir {
        candidates.push(exe_dir.join(SIDECAR_BIN_NAME));
    }

    for candidate in &candidates {
        if exists(candidate) {
            return Ok(candidate.clone());
        }
    }

    Err(candidates)
}

/// Resolves the `wk-inference` executable path on disk for the current build mode.
pub fn resolve_sidecar_path() -> Result<PathBuf, Vec<PathBuf>> {
    let ctx = SidecarResolveContext::from_env();
    resolve_sidecar_path_with(&ctx, |path| path.is_file())
}

/// Returns the directory where Whisper GGML models are stored (`<home>/.whisperkey/models`).
pub fn models_dir_in(home_dir: &Path) -> PathBuf {
    home_dir.join(".whisperkey").join("models")
}

/// Returns the expected path for a resolved Whisper model (`ggml-<name>.bin`) under `home_dir`.
pub fn model_path_in(home_dir: &Path, resolved_model_name: &str) -> PathBuf {
    models_dir_in(home_dir).join(format!("ggml-{resolved_model_name}.bin"))
}

/// Resolves the configured Whisper model path under `home_dir/.whisperkey/models/` using `exists`.
pub fn resolve_model_path_with<F>(
    home_dir: &Path,
    resolved_model_name: &str,
    exists: F,
) -> Result<PathBuf, PathBuf>
where
    F: Fn(&Path) -> bool,
{
    let expected = model_path_in(home_dir, resolved_model_name);
    if exists(&expected) {
        Ok(expected)
    } else {
        Err(expected)
    }
}

/// Resolves the current user's home directory from `USERPROFILE` (falling back to `HOME`, then `.`).
pub fn default_home_dir() -> PathBuf {
    home_dir_from_env(std::env::var_os("USERPROFILE"), std::env::var_os("HOME"))
}

/// Resolves the configured Whisper model path from the current user's home directory.
pub fn resolve_model_path(resolved_model_name: &str) -> Result<PathBuf, PathBuf> {
    let home = default_home_dir();
    resolve_model_path_with(&home, resolved_model_name, |path| path.is_file())
}

fn home_dir_from_env(userprofile: Option<OsString>, home: Option<OsString>) -> PathBuf {
    userprofile
        .filter(|v| !v.is_empty())
        .or_else(|| home.filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn ctx(
        is_debug: bool,
        cargo_target_dir: Option<&str>,
        manifest_dir: &str,
        current_exe_dir: Option<&str>,
    ) -> SidecarResolveContext {
        SidecarResolveContext {
            is_debug,
            cargo_target_dir: cargo_target_dir.map(PathBuf::from),
            manifest_dir: PathBuf::from(manifest_dir),
            current_exe_dir: current_exe_dir.map(PathBuf::from),
        }
    }

    #[test]
    fn debug_prefers_cargo_target_dir_release_over_workspace_targets() {
        let target_release = PathBuf::from("C:/wkt/release").join(SIDECAR_BIN_NAME);
        let crate_release = PathBuf::from("C:/repo/desktop/src-tauri")
            .join("..")
            .join("target")
            .join("release")
            .join(SIDECAR_BIN_NAME);
        let existing: HashSet<PathBuf> = [target_release.clone(), crate_release].into();

        let c = ctx(
            true,
            Some("C:/wkt"),
            "C:/repo/desktop/src-tauri",
            Some("C:/wkt/debug"),
        );

        let resolved = resolve_sidecar_path_with(&c, |p| existing.contains(p)).unwrap();
        assert_eq!(resolved, target_release);
    }

    #[test]
    fn debug_falls_back_to_cargo_target_dir_debug_when_release_absent() {
        let target_debug = PathBuf::from("C:/wkt/debug").join(SIDECAR_BIN_NAME);
        let existing: HashSet<PathBuf> = [target_debug.clone()].into();

        let c = ctx(
            true,
            Some("C:/wkt"),
            "C:/repo/desktop/src-tauri",
            Some("C:/wkt/debug"),
        );

        let resolved = resolve_sidecar_path_with(&c, |p| existing.contains(p)).unwrap();
        assert_eq!(resolved, target_debug);
    }

    #[test]
    fn debug_without_cargo_target_dir_checks_relative_release_then_debug() {
        let crate_release = PathBuf::from("C:/repo/desktop/src-tauri")
            .join("..")
            .join("target")
            .join("release")
            .join(SIDECAR_BIN_NAME);
        let crate_debug = PathBuf::from("C:/repo/desktop/src-tauri")
            .join("..")
            .join("target")
            .join("debug")
            .join(SIDECAR_BIN_NAME);

        let c = ctx(true, None, "C:/repo/desktop/src-tauri", None);

        let both: HashSet<PathBuf> = [crate_release.clone(), crate_debug.clone()].into();
        assert_eq!(
            resolve_sidecar_path_with(&c, |p| both.contains(p)).unwrap(),
            crate_release
        );

        let only_debug: HashSet<PathBuf> = [crate_debug.clone()].into();
        assert_eq!(
            resolve_sidecar_path_with(&c, |p| only_debug.contains(p)).unwrap(),
            crate_debug
        );
    }

    #[test]
    fn release_resolves_sidecar_next_to_current_exe_only() {
        let cargo_release = PathBuf::from("C:/wkt/release").join(SIDECAR_BIN_NAME);
        let exe_sidecar = PathBuf::from("C:/Program Files/WhisperKey").join(SIDECAR_BIN_NAME);

        // Even if CARGO_TARGET_DIR binary exists, release must ignore it.
        let only_cargo: HashSet<PathBuf> = [cargo_release].into();
        let c = ctx(
            false,
            Some("C:/wkt"),
            "C:/repo/desktop/src-tauri",
            Some("C:/Program Files/WhisperKey"),
        );
        assert!(resolve_sidecar_path_with(&c, |p| only_cargo.contains(p)).is_err());

        let with_exe: HashSet<PathBuf> = [exe_sidecar.clone()].into();
        assert_eq!(
            resolve_sidecar_path_with(&c, |p| with_exe.contains(p)).unwrap(),
            exe_sidecar
        );
    }

    #[test]
    fn missing_sidecar_returns_all_searched_candidates() {
        let c = ctx(
            true,
            Some("C:/wkt"),
            "C:/repo/desktop/src-tauri",
            Some("C:/wkt/debug"),
        );
        let searched = resolve_sidecar_path_with(&c, |_| false).unwrap_err();
        assert!(searched.len() >= 4);
        assert!(searched.iter().any(|p| p.ends_with(SIDECAR_BIN_NAME)));
    }

    #[test]
    fn model_resolver_resolves_configured_model_without_hardcoded_fallback() {
        let home = Path::new("C:/Users/Test");
        let models_dir = home.join(".whisperkey").join("models");
        let base = models_dir.join("ggml-base.bin");
        let turbo = models_dir.join("ggml-large-v3-turbo.bin");
        let small = models_dir.join("ggml-small.bin");

        let present: HashSet<PathBuf> = [base.clone(), turbo, small].into();
        assert_eq!(
            resolve_model_path_with(home, "base", |p| present.contains(p)).unwrap(),
            base
        );

        // If the configured model is absent, do not fall back to turbo or small.
        let err = resolve_model_path_with(home, "medium", |p| present.contains(p)).unwrap_err();
        assert_eq!(err, models_dir.join("ggml-medium.bin"));
    }
}
