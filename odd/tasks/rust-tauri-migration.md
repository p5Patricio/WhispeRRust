# Rust/Tauri migration of WhisperKey

Objective: rebuild WhisperKey as a native Windows app (Rust backend, Tauri + React/TypeScript UI) with near-instant CUDA transcription on an RTX 4060 (sm_89) and an instant full VRAM release ("Game Mode").
Branch: `feat/rust-tauri-migration`. Delivery strategy: `ask-on-risk`. Writers: Antigravity CLI agents (`agy --model gemini-pro-orchestrator-neon --dangerously-skip-permissions -p ...`), orchestrated by the parent. OpenCode is not used (L4). Test runner: `cargo test` (Rust), `pnpm` for the frontend. The Python app stays untouched and fully working during the migration.

## Specs

- **S1 — Workspace layout.** All new code lives under `desktop/`:
  - `desktop/Cargo.toml`: Cargo workspace, members `src-tauri`, `crates/wk-protocol`, `crates/wk-audio`, `crates/wk-inference`.
  - `desktop/.cargo/config.toml` with `[env]`: `LIBCLANG_PATH = "C:\\Program Files\\LLVM\\bin"`, `CUDA_PATH_V12_9 = "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v12.9"`, `CMAKE_CUDA_ARCHITECTURES = "89"`.
  - Frontend at `desktop/` root (Vite + React + TypeScript), package manager **pnpm only** (never npm/yarn).
  - Build note: if CMake reports `No CMAKE_C_COMPILER could be found` or MSBuild `FTK1011`, the cause is MAX_PATH; build with `CARGO_TARGET_DIR=C:/wkt`. CMake is in `C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin` (add to PATH for builds).
- **S2 — Agent 1, UI infrastructure.** User request: "inicialice el proyecto Tauri con React/TypeScript, configurando Tailwind CSS y una interfaz minimalista en modo oscuro." Tauri v2. One window showing: engine status (`stopped | loading | ready | error`), a "Game Mode" toggle, the last transcript, and a recording indicator. UI calls backend commands from S5 by name; until they exist, wire them to the stub commands in `src-tauri`.
- **S3 — Agent 2, audio streaming (`crates/wk-audio`, lib).** User request: "implemente la captura del micrófono usando la librería de bajo nivel `cpal`, cortando el audio en bloques (chunks) pequeños mediante un VAD (Voice Activity Detection) e inyectándolos a un hilo paralelo."
  - Public API: `Recorder::new(config: AudioConfig) -> Result<Recorder>`, `start(&self)`, `stop(&self)` (flushes a final chunk), `chunks(&self) -> crossbeam_channel::Receiver<AudioChunk>`.
  - `AudioChunk { seq: u64, samples: Vec<f32>, is_final: bool }`, always 16 kHz mono f32 (downmix + resample from the device format inside the crate).
  - cpal callback is O(1) and never allocates or blocks: it pushes into a bounded lock-free ring buffer; a worker thread does resampling + VAD + chunking. On overflow, drop oldest and count drops (never silently).
  - VAD: RMS energy with hangover. A chunk is emitted when silence lasts ≥ 300 ms after speech, or speech reaches 8 s (hard cut), or `stop()` is called (`is_final: true`). Pure silence never produces a chunk.
  - VAD and chunker are unit-tested on synthetic buffers without a microphone.
- **S4 — Agent 3, CUDA inference sidecar (`crates/wk-inference`, bin `wk-inference`).** User request: "integre los bindings `whisper-rs` (conectados a `whisper.cpp` con soporte CUDA). El modelo (large-v3-turbo o distil-whisper) debe residir en la VRAM de la RTX 4060 y procesar los chunks del Agente 2 al instante."
  - `whisper-rs` with feature `cuda`. Separate process (decision L3): it is the only process that touches CUDA.
  - Speaks the protocol in S6 over stdin/stdout. Logs go to stderr only.
  - Loads the model once on `load`, keeps one `WhisperState` alive and reuses it for every chunk (no reload per chunk). Greedy decoding, `no_context = true` between chunks, language and initial prompt from `load`.
  - Default model `~/.whisperkey/models/ggml-large-v3-turbo.bin`; dev fallback `ggml-small.bin`. Model download is out of scope.
- **S5 — Agent 4, VRAM manager (`src-tauri/src/sidecar.rs` + commands).** User request: "exponga un comando en Rust que destruya el puntero del modelo en memoria, liberando los 2GB de VRAM al instante hacia el sistema operativo cuando el usuario active el 'Modo Juego'."
  - Adapted by decision L3: Game Mode kills the sidecar process; the OS frees 100% of its VRAM (measured: in-process drop leaves 70–320 MiB). 
  - `SidecarManager` spawns `wk-inference` as a Tauri sidecar, assigns it to a Win32 Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, sends/receives S6 messages, restarts it once on unexpected death.
  - Tauri commands: `engine_status() -> EngineStatus`, `engine_load()`, `game_mode_on()` (kill sidecar, wait for exit, emit status `stopped`), `game_mode_off()` (spawn + `load`), `transcribe_chunk` is internal (fed from wk-audio, not exposed to UI).
  - Events to UI: `engine-status`, `transcript`.
- **S6 — IPC protocol (`crates/wk-protocol`, lib).** Newline-delimited JSON, one message per line, serde with `#[serde(tag = "type", rename_all = "snake_case")]`.
  - Requests (app → sidecar): `load { model_path, language, initial_prompt }`, `transcribe { id: u64, sample_rate: u32, samples_f32le_b64: String, is_final: bool }`, `shutdown {}`.
  - Responses (sidecar → app): `ready { gpu: bool, model: String, load_ms: u64 }`, `transcript { id, text, inference_ms: u64 }`, `error { id: Option<u64>, message }`.
  - Helpers `encode_samples(&[f32]) -> String` / `decode_samples(&str) -> Result<Vec<f32>>`, round-trip unit tested.
- **S7 — Phase 3 packaging (later).** User request: "Asegura que los binarios de `whisper.cpp` (DLLs de CUDA) estén referenciados en el archivo `tauri.conf.json`", "Ejecuta `cargo tauri build`", "Verifica que en la carpeta `src-tauri/target/release/bundle/nsis/` se haya generado el instalador". Not part of Phase 2.
- **Out of scope for Phase 2 (gap, not requested):** global hotkeys (F9/F10), text injection, config migration, updater. Needed for parity before the Python app can be retired.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1, S2, S6 stubs | Antigravity agent 1 (sequential: everyone builds on it) | done | e73e1af |
| T2 | S3 | Antigravity agent 2 (parallel with T3, owns `crates/wk-audio/**`) | done | 3e869af |
| T3 | S4, S6 | Antigravity agent 3 (parallel with T2, owns `crates/wk-inference/**`, `crates/wk-protocol/**`) | done | c461fb9 |
| T4 | S5 | Antigravity agent 4 (after T3: needs wk-protocol types, owns `src-tauri/**`) | done | 8e47541 |
| T5 | integration | Antigravity agent 5: wire audio → sidecar, hold-to-talk UI, real-GPU acceptance test | done | 807fd96 |
| T6 | S7 | Antigravity agent 6: stage sidecar + CUDA/VC runtime DLLs, NSIS bundle | done | (this commit) |

Route evidence: the user mandates external CLI writers (L1), now Antigravity with the Neon orchestrator (L4). T2–T4 have disjoint edit surfaces and are each multi-file units; T1 runs first because the others need its workspace.

## Log

- **L1 (2026-11-29, user request, verbatim excerpt):** "Tu misión es migrar el proyecto local "WhisperKey" (Python) a una arquitectura de alto rendimiento utilizando Rust (Backend) y Tauri (React/TypeScript Frontend) para generar un instalador `.exe` nativo de Windows. El objetivo crítico es lograr transcripciones casi instantáneas (streaming audio chunking) optimizadas específicamente para una GPU NVIDIA RTX 4060 (8GB VRAM, arquitectura sm_89), incluyendo la liberación inmediata de VRAM bajo demanda para que el usuario pueda abrir videojuegos sin cuellos de botella." "No intentes escribir el código Rust tú mismo; usa `opencode`." "Detente y repórtame tu progreso al terminar cada fase."
- **L2 (Phase 1):** Toolchain installed and validated: Rust 1.100.1 (MSVC), VS 2022 BuildTools 17.14, CUDA 12.9, LLVM 23.1.7. whisper-rs 0.15 + `cuda` builds and runs on sm_89. Gotchas recorded in S1. VRAM measurement with `ggml-small`: in-process drop left 247 MiB and 71 MiB above baseline in two runs; process exit returned to baseline.
- **L3 (2026-12-02, user decision):** "Separate sidecar process" — inference runs in its own killable process.
- **L4 (2026-12-02, user decision, verbatim):** "Descarta por completo el uso de OpenCode. Puedes utilizar Antigravity en la CLI ya que tiene modelos bastante buenos. De hecho, quiero que uses el Orquestador neón para las tareas de desarrollo de este proyecto." Resolved as model `gemini-pro-orchestrator-neon` in `agy` (OpenCode Go key had expired).
- **L5 (2026-12-02, Phase 2 evidence):** Parent re-ran: `cargo test --workspace` green (wk-audio 8, wk-protocol 11, wk-inference 5, whisperkey-desktop 26 unit + 7 integration), `cargo clippy --workspace --all-targets -D warnings` clean, `pnpm build` green. Real-GPU acceptance (`ggml-small`, RTX 4060): load 667 ms, 5.7 s audio transcribed in 458 ms, Game Mode returns in 51 ms and VRAM drops 867 MiB back to exact baseline (2739 MiB), reload 635 ms. Not yet exercised: live microphone inside the running Tauri window. Known gaps: sidecar needs CUDA bin on PATH until S7 bundles the DLLs; linear resampler without anti-alias filter; `Box::leak` of the language code per `load`. RDD assess: high (process_boundary); user chose "Omitir esta vez", decline recorded for target sha256:52ecdafa….
- **L6 (2026-12-02, Phase 3 evidence):** `pnpm tauri build` (same CLI as `cargo tauri build`; the `tauri-cli` crate is not installed) produced `desktop/target/release/bundle/nsis/WhisperKey_0.1.0_x64-setup.exe` (467.8 MiB; the path differs from the user's `src-tauri/target/...` because the Cargo workspace root is `desktop/`). `tauri.conf.json` references `externalBin: binaries/wk-inference` plus `cudart64_12`, `cublas64_12`, `cublasLt64_12`, `msvcp140`, `vcruntime140`, `vcruntime140_1` as resources at the install root (staged by `pnpm stage:sidecar`, gitignored). `nvcuda.dll` is not bundled (it comes from the driver). Parent check: a silent install to `%LOCALAPPDATA%\WhisperKey` ran `wk-inference --selftest` with PATH reduced to System32 and got `gpu=true` on the RTX 4060 (load 1027 ms, 3.8 s of audio in 421 ms). The installed app starts; the engine loads on demand ("Load engine"). Not exercised: Load engine and the microphone inside the installed window. `cargo test --workspace` passed (57) and clippy was clean. Gotcha: on a clean clone, run `pnpm stage:sidecar` before running workspace `cargo` commands, because tauri-build checks that `externalBin` exists.
- **L7 (2026-12-05, user decision, verbatim):** "el nombre para la herramienta en rust se va a llamar WhispeRRust" / "Solo lo visible, deja la carpeta de modelos compartida". The user-visible name (productName, mainBinaryName, window title, HTML title, UI header) is now WhispeRRust. The internals stay unchanged: crate names, the identifier `com.whisperkey.desktop`, and the shared model path `~/.whisperkey/models/`. Branches: local `main` = Rust (fast-forward), `v2-python-whispercpp` = previous Python main. Kept local; not pushed. Evidence: installer `WhispeRRust_0.1.0_x64-setup.exe` (467.8 MiB), `cargo test --workspace` green.

## Progress to parity (2026-12-12)

| Block | Scope | Status | Where |
|-------|-------|--------|-------|
| Phases 1-3 | Toolchain, audio + VAD, CUDA sidecar, Game Mode, hold-to-talk UI, NSIS installer | done | this document, commits e73e1af..f87d02b |
| Rename | Visible name WhispeRRust; internals and `~/.whisperkey/models/` unchanged | done | 7a79074 |
| Block 1 | Global F9/F10, streaming text injection, single instance, live mic verified by the user | done | `odd/tasks/whisperrust-core-dictation.md`, e338cc2, 556d998 |
| Block 2 | Config, configurable hotkeys, model download, tray, overlay, settings, onboarding, sounds, history, updater | in progress | `odd/tasks/whisperrust-parity.md` |
| Block 3 | Tech debt: anti-alias resampler, `Box::leak` per load, CPU fallback, independent review of the process boundary | pending | — |

Git state: local `main` holds Python (still runs) plus WhispeRRust in `desktop/`. `v2-python-whispercpp` holds the last Python-only main. Nothing has been pushed since `7798981`.
