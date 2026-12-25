# WhispeRRust — Agent Guidelines & Project Architecture

Este documento define la arquitectura, normas y directrices operativas que **todo agente de IA** debe leer y respetar antes de interactuar o modificar este repositorio.

---

## 1. Reglas generales

- **Producto principal:** WhispeRRust (escrito así, con esa capitalización), app nativa de Windows en Rust + Tauri 2. Las versiones Python (WhisperKey) viven solo en las ramas `v1-python-fasterwhisper` y `v2-python-whispercpp`; no se agrega código Python a `main`.
- **Nombre del repositorio:** se renombró de `WhisperKey` a `WhispeRRust`. No crear otro repositorio `p5Patricio/WhisperKey`: rompería la redirección que usan el updater de la versión Python y los enlaces viejos.
- **Nombres que se conservan:** el identificador `com.whisperkey.desktop`, la carpeta `~/.whisperkey` y el paquete `whisperkey-desktop`. Cambiar los dos primeros haría perder datos de los usuarios.
- **Gestor de paquetes web (ESTRICTO):** para todo lo de Node/TypeScript (`desktop/`, `web/`) usar **solo `pnpm`**. Prohibido `npm` y `yarn`.
- **Commits y Git:**
  - Solo **Conventional Commits** (`feat:`, `fix:`, `refactor:`, `test:`, `chore:`, `docs:`).
  - **NUNCA** agregar atribuciones de IA (`Co-Authored-By: ...` o firmas automáticas).
- **Skills del proyecto:** se gestionan con `npx autoskills`; viven en `.agents/skills/` y se bloquean en `skills-lock.json`.
- **Tests:** desde `desktop/`, `cargo test --workspace` y `pnpm build` deben pasar sin regresiones. El test de GPU está marcado `#[ignore]` y se corre a mano en una máquina con CUDA.
- **Artefactos en inglés:** código, identificadores, comentarios y textos de UI van en inglés. La landing (`web/`) y este README están en español.

---

## 2. Arquitectura

**WhispeRRust** es dictado por voz 100% local y offline para Windows, bilingüe español/inglés (optimizado para Spanglish técnico), sobre Whisper (`whisper.cpp` vía `whisper-rs`, con CUDA o solo CPU).

### Componentes clave

1. **Sidecar de inferencia (`desktop/crates/wk-inference`):** proceso aparte que carga el modelo con `whisper-rs` y habla NDJSON por stdin/stdout. La app lo lanza dentro de un **Win32 Job Object** (`src-tauri/src/job.rs`) con `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: si la app termina o crashea, Windows mata el sidecar y libera la VRAM. El Modo Juego detiene el sidecar. Se distribuyen dos binarios: `wk-inference.exe` (feature `cuda`, activa por defecto) y `wk-inference-cpu.exe` (`--no-default-features`, sin dependencias de NVIDIA). Con `model.device = "auto"` la app usa CUDA si existe `nvcuda.dll` y pasa a CPU si falla o si no termina de cargar en 120 s (`DEFAULT_CUDA_LOAD_TIMEOUT`; la primera carga en GPU anteriores a RTX 20 compila los kernels).
2. **Protocolo (`desktop/crates/wk-protocol`):** tipos de los mensajes NDJSON compartidos por la app y el sidecar.
3. **Audio (`desktop/crates/wk-audio`):** captura con `cpal`, resampleo a 16 kHz, RMS para el VAD y `AudioChunker`. Un dictado se acumula entero y se transcribe al soltar; solo se parte después de 25 s, en el punto más silencioso de los últimos 6 s (corte duro a 30 s). Los dictados cortos o en silencio se descartan con un transcript final vacío.
4. **App Tauri (`desktop/src-tauri/src`):**
   - `state.rs`, `sidecar.rs`: ciclo de vida del motor (stopped, downloading, loading, ready, error) con reinicio ante crash.
   - `hotkeys.rs`, `recording.rs`: atajos globales (push-to-talk F9, manos libres F10, cancelar Esc solo mientras graba), épocas de grabación y cancelación.
   - `injection.rs`, `text_clean.rs`: limpieza de marcadores de no-voz y pegado con `arboard` + `SendInput` (`Ctrl+V`), restaurando el portapapeles.
   - `config.rs`, `settings.rs`: `%APPDATA%\WhispeRRust\config.toml`, con importación única de `%APPDATA%\WhisperKey\config.toml` (versión Python) y escritura atómica.
   - `models.rs`, `resolver.rs`: selección automática por VRAM (`nvidia-smi`) y descarga desde Hugging Face a `~/.whisperkey/models` (compartida con la versión Python). El instalador incluye `models/ggml-small.bin`, que se usa sin copiarlo.
   - `tray.rs`, `overlay.rs`, `sounds.rs`, `history.rs`, `autostart.rs`: bandeja, píldora flotante sin foco, sonidos (WAV de `src-tauri/sounds/`, generados con `scripts/generate_sounds.py`), historial `~/.whisperkey/history.jsonl` y `HKCU\...\Run` (valor `WhispeRRust`).
5. **UI (`desktop/src`):** React + TypeScript + Tailwind v4. Dos entradas de Vite: la ventana principal (`index.html`) y el overlay (`overlay.html`).

---

## 3. Estructura de directorios

```
WhispeRRust/
├── .agents/        Skills del agente instaladas vía autoskills
├── desktop/        WhispeRRust: app Tauri, crates de Rust y UI
│   ├── crates/     wk-protocol, wk-audio, wk-inference
│   ├── src/        UI React (ventana principal y overlay)
│   ├── src-tauri/  App Tauri (Rust), íconos y configuración del bundle
│   └── scripts/    stage-sidecar.mjs (sidecars CUDA y CPU, DLL de CUDA y modelo incluido), generate_icons.py, generate_sounds.py
├── docs/           Landing compilada (GitHub Pages). No se edita a mano
├── web/            Código de la landing (Vite + React, pnpm); compila a docs/
├── odd/            Documentos de features (specs, tareas y bitácora)
├── CHANGELOG.md
└── AGENTS.md       Este archivo
```

---

## 4. Distribución y empaquetado

- **Instalador:** `cd desktop && pnpm tauri build` genera el instalador NSIS en `desktop/target/release/bundle/nsis/` (~1 GB; incluye los dos sidecars, el modelo `small` y `cudart64_12.dll`, `cublas64_12.dll` y `cublasLt64_12.dll`). Requiere Rust estable MSVC, CUDA 12.x (`CUDA_PATH`), Node y pnpm.
- **Flags de compilación (`desktop/.cargo/config.toml`):** `CMAKE_CUDA_ARCHITECTURES` cubre de GTX 900 a RTX 50, `GGML_NATIVE=OFF` evita atar el binario al procesador que compila, y `CMAKE_C(XX)_FLAGS_RELEASE` repone `/O2`, que el crate `cmake` omite con el generador de Visual Studio. No los quites.
- **Hooks del instalador (`desktop/src-tauri/nsis/hooks.nsh`):** NSIS busca la carpeta anterior en `HKCU\Software\<publisher>\<producto>`. Si cambia `bundle.publisher`, hay que migrar esa clave; si no, la actualización falla con "Error launching installer".
- **Releases:** cada release lleva también el `.sha256` del instalador (lo verifica el updater de la versión Python).
- **Publicación:** los releases van en este mismo repo (`p5Patricio/WhispeRRust`) como release "latest" con tags `v2.x`. Las versiones Python quedan en los releases `v1.x`. El updater de la versión Python ofrece el último release; tenelo en cuenta al publicar.
- **Landing:** `pnpm --dir web build` regenera `docs/`, que GitHub Pages sirve desde `main`.
