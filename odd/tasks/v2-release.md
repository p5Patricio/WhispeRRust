# WhispeRRust v2.0.0 release

Objective: a v2.0.0 installer that works on any supported PC right after running it, plus what the public release needs.
Branch: `feat/v2-release`. Delivery: work-unit commits, fast-forward into local `main` after the user's check. Tests: `cargo test --workspace` and `pnpm build` from `desktop/`.

## Specs

- **S1 License:** "la licencia MIT". A `LICENSE` file, plus notices for the third-party components the installer ships.
- **S2 Version:** "la versión". The app, crates and installer report `2.0.0`.
- **S3 Installer:** "este instalador funcione como cualquier otro en el que simplemente la gente lo descargue, lo ejecute y la herramienta quede funcionando. Incluyendo el modelo de whisper, la interfaz".
  - a. The `small` model ships inside the installer: the first dictation needs no download and no internet.
  - b. NVIDIA GPUs from GTX 900 to RTX 50 use CUDA. The binary is not tuned to the build machine's CPU (AVX2 is the baseline).
  - c. Without an NVIDIA GPU, or when the CUDA engine cannot start, the app uses a CPU engine on its own.
  - d. The compute device setting (`auto`, `cuda`, `cpu`) is honored; until now it was saved and ignored.
  - e. The model loads when the app starts, with a setting to turn that off.
- **S4 Welcome tour:** "un pequeño recorrido de bienvenida". Shown on the first run, can be opened again from settings. English, like the rest of the UI.
- **S5 Python branches:** "la que está escrita en Python y la mejora en C++, la dejaremos en ramas aparte en el repositorio de GitHub". `v1-python-fasterwhisper` and `v2-python-whispercpp` get pushed with `main`, because the README and the landing link to them.
- **S6 Docs:** README, AGENTS, CHANGELOG and landing describe the bundled model, CPU support and real installer size.

Out of scope: in-app updater, code signing certificate (needs a purchase or an application by the owner).

## Tasks

| Task | Specs | Route | Status | Evidence |
|---|---|---|---|---|
| T1 | S1, S2 | inline | pending | |
| T2 | S3 | build config inline; Rust by Antigravity agent 20 | pending | |
| T3 | S4, S3e | UI by Antigravity agent 21 | pending | |
| T4 | S3, S4 | inline: full suite, GPU and CPU runs, installer build | pending | |
| T5 | S6 | inline | pending | |
| T6 | S5 | inline, needs the user's go-ahead to publish | pending | |

T2 and T3 run in parallel with disjoint edit surfaces and one shared command contract.

## Log

- **L1 (2026-12-24, user request, verbatim):** "Muy bien, pues hay que trabajar en lo que nos falta para poder publicar la versión 2. Iniciaremos creando un plan que abarque la licencia MIT, la versión, las ramas de Python. Y así poder crear el instalador nuevo. También es importante de que como ya lo habíamos mencionado, este instalador funcione como cualquier otro en el que simplemente la gente lo descargue, lo ejecute y la herramienta quede funcionando. Incluyendo el modelo de whisper, la interfaz, obviamente también necesitaríamos un pequeño recorrido de bienvenida, y cuando tengas el plan que abarque todo eso, comienza a desarrollarlo. Recuerda que la herramienta que será la principal es la que está escrita en Rust, la que está escrita en Python y la mejora en C++, la dejaremos en ramas aparte en el repositorio de GitHub."
- **L2 (findings on the 0.1.0 installer):** `wk-inference.exe` imports `nvcuda.dll` at load time, so it cannot start without an NVIDIA driver. It was built with `CMAKE_CUDA_ARCHITECTURES=89` (RTX 40 code and PTX) and `GGML_NATIVE=ON` (tuned to the build CPU), so older GPUs and CPUs are not covered. The model is a separate download and only loads after pressing "Load model". `model.device` never reaches the sidecar.
- **L3 (Python updater):** `updater.py` offers any tag above v1.4.3 and runs the first `.exe` asset, so v1.4.x users will be offered WhispeRRust. It checks a `.sha256` asset, so the release needs one.
