//! Pure path resolution helpers for the `wk-inference` sidecar binary and Whisper models.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Platform filename of the CUDA inference sidecar binary.
pub const SIDECAR_BIN_NAME: &str = if cfg!(windows) {
    "wk-inference.exe"
} else {
    "wk-inference"
};

/// Platform filename of the CPU-only inference sidecar binary.
pub const SIDECAR_CPU_BIN_NAME: &str = if cfg!(windows) {
    "wk-inference-cpu.exe"
} else {
    "wk-inference-cpu"
};

/// Inference engine binary variant selected for loading a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    Cuda,
    Cpu,
}

/// Returns the directory containing the currently running executable, if available.
pub fn default_exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

/// Abstraction for checking whether an NVIDIA CUDA driver (`nvcuda.dll`) is installed.
pub trait CudaDriverChecker: Send + Sync + 'static {
    fn has_cuda_driver(&self) -> bool;
}

impl<F> CudaDriverChecker for F
where
    F: Fn() -> bool + Send + Sync + 'static,
{
    fn has_cuda_driver(&self) -> bool {
        (self)()
    }
}

/// Returns the expected `nvcuda.dll` path under `system_root`.
pub fn nvcuda_dll_path(system_root: &Path) -> PathBuf {
    system_root.join("System32").join("nvcuda.dll")
}

/// Production CUDA driver check inspecting `%SystemRoot%\System32\nvcuda.dll`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemCudaDriverChecker;

impl CudaDriverChecker for SystemCudaDriverChecker {
    fn has_cuda_driver(&self) -> bool {
        #[cfg(windows)]
        {
            let system_root = std::env::var_os("SystemRoot")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
            nvcuda_dll_path(&system_root).is_file()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

/// Chooses the inference engine binary from `model.device`, session failure memory, and driver presence.
pub fn select_engine_kind(
    device: &str,
    cuda_failed: bool,
    driver: &dyn CudaDriverChecker,
) -> EngineKind {
    match device.trim().to_ascii_lowercase().as_str() {
        "cpu" => EngineKind::Cpu,
        "cuda" => EngineKind::Cuda,
        _ => {
            if !cuda_failed && driver.has_cuda_driver() {
                EngineKind::Cuda
            } else {
                EngineKind::Cpu
            }
        }
    }
}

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
        Self {
            is_debug: cfg!(debug_assertions),
            cargo_target_dir: std::env::var_os("CARGO_TARGET_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            manifest_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
            current_exe_dir: default_exe_dir(),
        }
    }
}

/// Resolves the sidecar executable path for `kind` using a caller-supplied existence predicate.
pub fn resolve_sidecar_path_for_with<F>(
    ctx: &SidecarResolveContext,
    kind: EngineKind,
    exists: F,
) -> Result<PathBuf, Vec<PathBuf>>
where
    F: Fn(&Path) -> bool,
{
    let bin_name = match kind {
        EngineKind::Cuda => SIDECAR_BIN_NAME,
        EngineKind::Cpu => SIDECAR_CPU_BIN_NAME,
    };
    let mut candidates = Vec::new();

    if ctx.is_debug {
        if let Some(target_dir) = &ctx.cargo_target_dir {
            candidates.push(target_dir.join("release").join(bin_name));
            candidates.push(target_dir.join("debug").join(bin_name));
            if kind == EngineKind::Cpu {
                let cpu_release = target_dir.join("cpu").join("release");
                candidates.push(cpu_release.join(SIDECAR_CPU_BIN_NAME));
                candidates.push(cpu_release.join(SIDECAR_BIN_NAME));
            }
        }

        let crate_target = ctx.manifest_dir.join("..").join("target");
        candidates.push(crate_target.join("release").join(bin_name));
        candidates.push(crate_target.join("debug").join(bin_name));
        if kind == EngineKind::Cpu {
            let cpu_release = crate_target.join("cpu").join("release");
            candidates.push(cpu_release.join(SIDECAR_CPU_BIN_NAME));
            candidates.push(cpu_release.join(SIDECAR_BIN_NAME));
        }

        if let Some(exe_dir) = &ctx.current_exe_dir {
            candidates.push(exe_dir.join(bin_name));
        }
    } else if let Some(exe_dir) = &ctx.current_exe_dir {
        candidates.push(exe_dir.join(bin_name));
    }

    for candidate in &candidates {
        if exists(candidate) {
            return Ok(candidate.clone());
        }
    }

    Err(candidates)
}

/// Resolves the CUDA `wk-inference` executable path using a caller-supplied existence predicate.
pub fn resolve_sidecar_path_with<F>(
    ctx: &SidecarResolveContext,
    exists: F,
) -> Result<PathBuf, Vec<PathBuf>>
where
    F: Fn(&Path) -> bool,
{
    resolve_sidecar_path_for_with(ctx, EngineKind::Cuda, exists)
}

/// Resolves the requested inference sidecar binary on disk for the current build mode.
pub fn resolve_sidecar_path_for(kind: EngineKind) -> Result<PathBuf, Vec<PathBuf>> {
    let ctx = SidecarResolveContext::from_env();
    resolve_sidecar_path_for_with(&ctx, kind, |path| path.is_file())
}

/// Resolves the CUDA `wk-inference` executable path on disk for the current build mode.
pub fn resolve_sidecar_path() -> Result<PathBuf, Vec<PathBuf>> {
    resolve_sidecar_path_for(EngineKind::Cuda)
}

/// Returns the directory where Whisper GGML models are stored (`<home>/.whisperkey/models`).
pub fn models_dir_in(home_dir: &Path) -> PathBuf {
    home_dir.join(".whisperkey").join("models")
}

/// Returns the expected path for a resolved Whisper model (`ggml-<name>.bin`) under `home_dir`.
pub fn model_path_in(home_dir: &Path, resolved_model_name: &str) -> PathBuf {
    models_dir_in(home_dir).join(format!("ggml-{resolved_model_name}.bin"))
}

/// Returns the directory where bundled Whisper GGML models live (`<exe_dir>/models`).
pub fn bundled_models_dir_in(exe_dir: &Path) -> PathBuf {
    exe_dir.join("models")
}

/// Returns the expected bundled path for a resolved Whisper model (`ggml-<name>.bin`) next to the exe.
pub fn bundled_model_path_in(exe_dir: &Path, resolved_model_name: &str) -> PathBuf {
    bundled_models_dir_in(exe_dir).join(format!("ggml-{resolved_model_name}.bin"))
}

/// Resolves a model path checking `<home>/.whisperkey/models/` first, then `<exe_dir>/models/`.
/// On miss, returns `Err(<user_models_dir>/ggml-<name>.bin)` as the download destination.
pub fn resolve_model_path_with_bundled<F>(
    home_dir: &Path,
    exe_dir: Option<&Path>,
    resolved_model_name: &str,
    exists: F,
) -> Result<PathBuf, PathBuf>
where
    F: Fn(&Path) -> bool,
{
    let expected = model_path_in(home_dir, resolved_model_name);
    if exists(&expected) {
        return Ok(expected);
    }
    if let Some(exe) = exe_dir {
        let bundled = bundled_model_path_in(exe, resolved_model_name);
        if exists(&bundled) {
            return Ok(bundled);
        }
    }
    Err(expected)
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
    resolve_model_path_with_bundled(home_dir, None, resolved_model_name, exists)
}

/// Resolves the current user's home directory from `USERPROFILE` (falling back to `HOME`, then `.`).
pub fn default_home_dir() -> PathBuf {
    home_dir_from_env(std::env::var_os("USERPROFILE"), std::env::var_os("HOME"))
}

/// Resolves the configured Whisper model path from the user's home directory or bundled app directory.
pub fn resolve_model_path(resolved_model_name: &str) -> Result<PathBuf, PathBuf> {
    let home = default_home_dir();
    let exe_dir = default_exe_dir();
    resolve_model_path_with_bundled(&home, exe_dir.as_deref(), resolved_model_name, |path| {
        path.is_file()
    })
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

    #[test]
    fn model_lookup_prefers_user_dir_then_bundled_dir_then_returns_user_dest() {
        let home = Path::new("C:/Users/Test");
        let exe_dir = Path::new("C:/Program Files/WhispeRRust");
        let user_small = model_path_in(home, "small");
        let bundled_small = bundled_model_path_in(exe_dir, "small");

        // Both exist -> user dir wins.
        let both: HashSet<PathBuf> = [user_small.clone(), bundled_small.clone()].into();
        assert_eq!(
            resolve_model_path_with_bundled(home, Some(exe_dir), "small", |p| both.contains(p))
                .unwrap(),
            user_small
        );

        // Only bundled exists -> bundled path is returned in place.
        let only_bundled: HashSet<PathBuf> = [bundled_small.clone()].into();
        assert_eq!(
            resolve_model_path_with_bundled(home, Some(exe_dir), "small", |p| {
                only_bundled.contains(p)
            })
            .unwrap(),
            bundled_small
        );

        // Neither exists -> Err contains the user folder download destination.
        let err = resolve_model_path_with_bundled(home, Some(exe_dir), "small", |_| false)
            .unwrap_err();
        assert_eq!(err, user_small);
    }

    #[test]
    fn cpu_sidecar_resolution_checks_cpu_release_folder_in_debug_and_exe_dir_in_release() {
        let crate_cpu_release_cpu_name = PathBuf::from("C:/repo/desktop/src-tauri")
            .join("..")
            .join("target")
            .join("cpu")
            .join("release")
            .join(SIDECAR_CPU_BIN_NAME);
        let crate_cpu_release_default_name = PathBuf::from("C:/repo/desktop/src-tauri")
            .join("..")
            .join("target")
            .join("cpu")
            .join("release")
            .join(SIDECAR_BIN_NAME);

        let debug_ctx = ctx(true, None, "C:/repo/desktop/src-tauri", None);

        let with_cpu_name: HashSet<PathBuf> = [crate_cpu_release_cpu_name.clone()].into();
        assert_eq!(
            resolve_sidecar_path_for_with(&debug_ctx, EngineKind::Cpu, |p| {
                with_cpu_name.contains(p)
            })
            .unwrap(),
            crate_cpu_release_cpu_name
        );

        let with_default_name: HashSet<PathBuf> = [crate_cpu_release_default_name.clone()].into();
        assert_eq!(
            resolve_sidecar_path_for_with(&debug_ctx, EngineKind::Cpu, |p| {
                with_default_name.contains(p)
            })
            .unwrap(),
            crate_cpu_release_default_name
        );

        let exe_cpu = PathBuf::from("C:/Program Files/WhispeRRust").join(SIDECAR_CPU_BIN_NAME);
        let release_ctx = ctx(
            false,
            Some("C:/wkt"),
            "C:/repo/desktop/src-tauri",
            Some("C:/Program Files/WhispeRRust"),
        );
        let only_target_cpu: HashSet<PathBuf> = [PathBuf::from("C:/wkt")
            .join("cpu")
            .join("release")
            .join(SIDECAR_CPU_BIN_NAME)]
        .into();
        assert!(resolve_sidecar_path_for_with(&release_ctx, EngineKind::Cpu, |p| {
            only_target_cpu.contains(p)
        })
        .is_err());

        let with_exe_cpu: HashSet<PathBuf> = [exe_cpu.clone()].into();
        assert_eq!(
            resolve_sidecar_path_for_with(&release_ctx, EngineKind::Cpu, |p| {
                with_exe_cpu.contains(p)
            })
            .unwrap(),
            exe_cpu
        );
    }

    #[test]
    fn select_engine_kind_handles_all_device_modes_driver_presence_and_failure_memory() {
        let has_driver = || true;
        let no_driver = || false;

        assert_eq!(select_engine_kind("cpu", false, &has_driver), EngineKind::Cpu);
        assert_eq!(select_engine_kind("CPU", false, &has_driver), EngineKind::Cpu);
        assert_eq!(select_engine_kind("cpu", false, &no_driver), EngineKind::Cpu);

        assert_eq!(select_engine_kind("cuda", false, &has_driver), EngineKind::Cuda);
        assert_eq!(select_engine_kind("CUDA", false, &no_driver), EngineKind::Cuda);
        assert_eq!(select_engine_kind("cuda", true, &has_driver), EngineKind::Cuda);

        assert_eq!(select_engine_kind("auto", false, &has_driver), EngineKind::Cuda);
        assert_eq!(select_engine_kind("auto", false, &no_driver), EngineKind::Cpu);
        assert_eq!(select_engine_kind("auto", true, &has_driver), EngineKind::Cpu);
        assert_eq!(select_engine_kind("auto", true, &no_driver), EngineKind::Cpu);
    }

    #[test]
    fn nvcuda_dll_path_points_to_system32() {
        let path = nvcuda_dll_path(Path::new(r"C:\Windows"));
        assert_eq!(
            path,
            PathBuf::from(r"C:\Windows")
                .join("System32")
                .join("nvcuda.dll")
        );
    }
}
