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
| T1 | S1, S2 | inline | done | `4b85313`, `e177867` |
| T2 | S3 | build config inline; Rust by Antigravity agents 20, 22, 23 | done | `e177867`, `b6ba64f`, `9940f24` and the retry fix after it; 224 tests pass |
| T3 | S4, S3e | UI by Antigravity agent 21 | done | `0f7a2cc`; every state captured at 820x560 and 960x640 |
| T4 | S3, S4 | inline: full suite, GPU and CPU runs, installer build | done | reopened by L10; load timeout `da92b53`, upgrade fix `7ccd071` |
| T5 | S6 | inline | done | |
| T6 | S5 | inline | done | tag `v2.0.0` on `09c5d03`; see L15 and L16 |

T2 and T3 run in parallel with disjoint edit surfaces and one shared command contract.

## Log

- **L1 (2026-12-24, user request, verbatim):** "Muy bien, pues hay que trabajar en lo que nos falta para poder publicar la versión 2. Iniciaremos creando un plan que abarque la licencia MIT, la versión, las ramas de Python. Y así poder crear el instalador nuevo. También es importante de que como ya lo habíamos mencionado, este instalador funcione como cualquier otro en el que simplemente la gente lo descargue, lo ejecute y la herramienta quede funcionando. Incluyendo el modelo de whisper, la interfaz, obviamente también necesitaríamos un pequeño recorrido de bienvenida, y cuando tengas el plan que abarque todo eso, comienza a desarrollarlo. Recuerda que la herramienta que será la principal es la que está escrita en Rust, la que está escrita en Python y la mejora en C++, la dejaremos en ramas aparte en el repositorio de GitHub."
- **L2 (findings on the 0.1.0 installer):** `wk-inference.exe` imports `nvcuda.dll` at load time, so it cannot start without an NVIDIA driver. It was built with `CMAKE_CUDA_ARCHITECTURES=89` (RTX 40 code and PTX) and `GGML_NATIVE=ON` (tuned to the build CPU), so older GPUs and CPUs are not covered. The model is a separate download and only loads after pressing "Load model". `model.device` never reaches the sidecar.
- **L3 (Python updater):** `updater.py` offers any tag above v1.4.3 and runs the first `.exe` asset, so v1.4.x users will be offered WhispeRRust. It checks a `.sha256` asset, so the release needs one.
- **L4 (missing optimization):** the `cmake` crate drops `/O2` from Release builds with the Visual Studio generator, so every whisper.cpp build so far was unoptimized. Fixed in `.cargo/config.toml` (`b6ba64f`). CPU engine, 5.1 s of audio, `small`, 4 threads, busy machine: 150 s before, 11.6 s after.
- **L5 (agents):** auto mode blocks `agy --dangerously-skip-permissions`. Agents ran with `--mode accept-edits` (file edits only); the parent ran every build and test.
- **L6 (independent verification of T2, high-risk item 4, concurrency):** no deadlock, leak or double retry. Two low findings fixed: CUDA is retried when loading from the stopped state (Game Mode off), and a CUDA engine that crashes and fails to restart falls back to CPU. Accepted: changing the device to `cpu` during a failing CUDA load needs one more load; a hung engine has no load timeout.
- **L7 (CPU speed, `c6bf93c`):** the CPU engine now encodes only the audio context it needs, uses llamafile kernels and skips the warm-up. Consecutive 3 to 7 s dictations take about 2 s (first one 4.8 s), down from about 8 s. GPU: 0.3 to 0.4 s. Transcripts of the test clips did not change.
- **L8 (open, GPU load stalls):** some CUDA loads stalled during the warm-up, one for 389 s. The previously installed engine stalled too, so it is not a regression. It coincided with Ollama (`llama-server`) holding most of the VRAM and stopped once it exited; the cause is not confirmed. The app has no load timeout, so it would keep waiting instead of using the CPU engine.
- **L9 (installer):** `WhispeRRust_2.0.0_x64-setup.exe`, 1,000,968,364 bytes, SHA-256 `bf58d6afae5b80c98dcf0a034748b877f7b0be4a121fb2abf61db36a7e209dc6`. The shipped engines, DLLs and model run from an isolated folder with only the Windows folders in `PATH`. Not tested: a real install, a PC without NVIDIA, other GPU generations.
- **L10 (user, 2026-12-24, verbatim):** "Sí, agrega un tiempo límite de carga antes de publicar. También me gustaría estar seguro de que en cualquier computadora con una tarjeta NVIDIA esta herramienta sirve. Compruébalo. Y también sería bueno probar si la herramienta sirve en una computadora que solo tiene CPU o si tiene una GPU de AMD. En general me gustaría que sirviera en cualquier tipo de computadora, así que comprueba qué tan cerca estamos de eso. También ejecuté el instalador que me mencionaste, la versión 2. Y efectivamente detectó que ya existía una versión previa de la herramienta. Y seleccioné la opción de desinstalarla y luego volverla a instalar, pero marcó un error, así que hay que revisar qué está pasando. Tienes permiso de usar mi computadora y cualquier herramienta que necesites para comprobar cuál fue el error y corregirlo. Igual aquí te paso algunas capturas." (screenshots: "Error launching installer", "Unable to uninstall!")
- **L11 (upgrade error, `7ccd071`):** the installer looks up the previous folder in `HKCU\Software\<publisher>\<product>`. 2.0.0 changed the publisher, so it ran the old uninstaller with an empty path. `nsis/hooks.nsh` migrates the key and keeps the "Start with Windows" value, which the old uninstaller deletes. Verified with real installs: 0.1.0, then the final 2.0.0 with "Uninstall before installing"; no error, version 2.0.0 registered, old key gone, autostart kept.
- **L12 (load timeout, `da92b53`, closes the wait in L8):** a CUDA load that takes over 120 s is stopped; `auto` switches to the CPU engine and `cuda` reports an error. The cause of the stalls in L8 is still unconfirmed.
- **L13 (compatibility):** checked on one PC (RTX 4060 Laptop, i7-12650H). RTX 4060: loads in 1.2 s. Older GPUs, simulated with a build that has only their portable kernels: correct transcripts, first load 17.4 s, then 1.6 s. NVIDIA driver without a usable GPU: transcribes on the CPU. CPU engine: 1.6 s for a 7 s clip once warm. AMD and Intel GPUs: the CPU engine is chosen (covered by tests), no GPU acceleration. Without AVX2 the app shows an error; a trial engine without AVX took 16 to 18 s for the same clip. No real PC with an AMD GPU, without NVIDIA or with another GPU generation was available.
- **L14 (installer, replaces L9):** `WhispeRRust_2.0.0_x64-setup.exe`, 1,000,999,931 bytes, SHA-256 `8e9974fe1b0576357f2b557407541ec06fadb36b64fe8e312adf69d3cdd8d8da`. In the installed app, the GPU and CPU engines both loaded and their files match the tested ones. A dictation with a real voice in the installed 2.0.0 is still to be done.
- **L15 (user, 2026-12-24, verbatim):** "Ya probé el dictado y funciona, publica la versión 2.0.0 En la documentación del repositorio deja claro en qué dispositivos estamos seguros de que funciona la herramienta y en cuáles no estamos seguros Aclara si se necesita una GPU o si solo se necesita una CPU, etc. Y deja el .exe listo para que cualquier persona lo pueda descargar Y usar la nueva herramienta en Rust."
- **L16 (published):** README, landing and release notes list tested and untested devices. `main`, `v1-python-fasterwhisper` and `v2-python-whispercpp` pushed. Release v2.0.0 is the latest one, with the installer and its `.sha256`; GitHub reports the same SHA-256 as L14.
- **L17 (repository, 2026-12-24):** renamed to `p5Patricio/WhispeRRust`; links updated. Eight remote branches already merged into `main` were deleted. The 31 unpublished commits of `fix/stage1-stability` (Python v1.5.0 work) were merged into `v2-python-whispercpp` as `8258c7a`; 761 tests pass there, and 2 path tests fail only when the folder is not named `WhisperKey`. The user no longer develops the Python version.
