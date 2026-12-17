# WhispeRRust parity with the Python app (block 2)

Objective: port the remaining user-facing features of `whisperkey/` so WhispeRRust can fully replace the Python app.
Branch: one feature branch per unit off local `main`, fast-forwarded into local `main` when done. Delivery: local only, no push. Writers: Antigravity (`agy --model gemini-pro-orchestrator-neon`); parent may write Rust probes/tests. Test runner: `cargo test --workspace` and `pnpm build` in `desktop/`.

## Specs

- **S1 — Config.** A TOML config with the Python schema and defaults (`whisperkey/config.py:13-50`) and its validation rules (`:142-230`). Missing file → written from a commented template. `audio.device` is a first-class key, fixing the Python bug where `write_config` drops it. Location (D1, decided): own `%APPDATA%\WhispeRRust\config.toml`. When it is missing and `%APPDATA%\WhisperKey\config.toml` exists, the Python file is imported once (valid keys kept, invalid ones replaced by defaults) and the Python file is never written.
- **S2 — Configurable hotkeys.** `hotkeys.ptt` (default f9), `toggle` (f10), `cancel` (esc: discards the recording in progress without transcribing it, only while recording), `load_model_key` ("" = off; toggles Game Mode).
- **S3 — Sounds.** Generated beeps, no asset files: start 1200 Hz/100 ms, stop 800/100, ready 1000/80 + 1200/80, done 1400/60, error 400/300. Gated by `audio.notification_sounds`.
- **S4 — History.** `~/.whisperkey/history.jsonl`, `{"timestamp": UTC ISO-8601, "text": stripped}`, empty text skipped, newest first (default 100), trimmed to the last 500 lines after each utterance, clear deletes the file. One entry per completed utterance.
- **S5 — Models.** `model.name` in auto, tiny, base, small, medium, large-v1, large-v2, large-v3, large-v3-turbo.
  - Auto picks by VRAM (via `nvidia-smi`): under 4 GB tiny, 4-6 base, 6-10 small, 10-16 medium, 16 or more large-v3.
  - Download from `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-<name>.bin` to `~/.whisperkey/models/`, through a `.part` file, with 3 attempts, a 30 s timeout, a content-length check and progress events.
  - `transcription.language` and `prompt` are passed to the sidecar `load`.
- **S6 — Tray.** A tray icon reflecting idle, loading, ready and error. Menu: Load or Download model / Game Mode, Settings, Quit. Closing the window hides it to the tray.
- **S7 — Overlay pill.** A floating always-on-top, click-through pill near the taskbar corner from `overlay.position`.
  - States, texts and colours as in `overlay.py:35-43`, in English: Listening, Recording, Transcribing, Preparing, Cancelled, Error.
  - Error auto-hides after 5 s and Cancelled after 1.2 s. Transcribing shows elapsed seconds after 3 s. `overlay.enabled` and `opacity` are respected.
- **S8 — Settings and onboarding.** A settings view with Model, Audio, Hotkeys, Overlay, History and System tabs (fields as in `settings_gui.py`), plus autostart via `HKCU\...\Run`, value `WhispeRRust`. First-run onboarding: Welcome, Hardware, Microphone, Hotkeys, Autostart, Tutorial, then `app.first_run=false`.
- **S9 — Updater.** Release channel pending decision D2. It must never be picked up by the Python updater, which takes the last `.exe` of the latest release in `p5Patricio/WhisperKey`.

## Open decisions

- **D1 — Config location:** decided 2026-12-12: own file plus one-time import (see S1).
- **D2 — Release channel for WhispeRRust:** a separate repo, or the same repo with a scheme the Python updater cannot pick up.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1, S2 | Antigravity agents 8+9 (config + hotkey wiring) | done, live test pending | a333296, 4f3fd5a |
| T2 | S3, S4 | Antigravity agent 11 (sounds + history) | done, verified live | 4e92fa5 |
| T3 | S5 | Antigravity agent 12 (model management) | done, verified live (download path by probe) | 287b1ac |
| T4 | S6 | Antigravity agent 10 (tray) | done, verified live | 666a535 |
| T5 | S7 | Antigravity agent 13 (overlay window) | done, verified live | 13b745f |
| T6 | S8 | Antigravity (T6a settings + autostart, T6b onboarding) | T6a done, verified live; T6b pending | c054134 |
| T7 | S9 | Antigravity (updater) | blocked on D2 | — |

Order: T1 first, because every other unit reads config. Then T2-T5, then T6, because the settings view edits every key. T7 runs last.

## Log

- **L1 (2026-12-12, user request, verbatim):** "Si sube todo a main, guarda el avance en documentacion y sigue con el bloque 2". Interpreted as fast-forwarding local `main` without a push, because the user asked on 2026-12-05 to keep everything local.
- **L2 (mapping evidence):** an explorer mapped `whisperkey/` (config, models, tray, overlay, settings, onboarding, sounds, history, updater) with path:line evidence. Specs above are taken from it.
- **L3 (2026-12-12, user decision on D1, verbatim):** "Own file + import".
- **L4 (2026-12-12, T1 evidence):** Agent 8 implemented S1+S2 (a333296). An independent verifier found no blockers and 9 advisories; agent 9 fixed 7 of them (4f3fd5a): extra key names (caps_lock, num_lock, arrows, print_screen, menu), hotkey parse validation with per-key fallback on import, startup errors surfaced via `get_startup_errors`, repaired invalid own config after backup, cancel gate per epoch (no longer drops earlier utterances), production-time chunk epoch, cancel failure fallback. Parent re-ran `cargo test --workspace`: 73 + 7 + 9 + 5 + 11 passed, 1 GPU test ignored. Installer built: `WhispeRRust_0.1.0_x64-setup.exe`. Open follow-ups: lone-modifier PTT ("ctrl", "alt") needs a low-level keyboard hook, because global shortcuts cannot register a modifier alone; key auto-repeat after Esc while PTT is held needs a live check. The user's Python config sets `ptt = "f7"`, so the import makes WhispeRRust use F7.
- **L5 (2026-12-13, user report, verbatim):** "El instalador funciono correctamente, pero todavia no veo el icono de la aplicacion en la bandeja de windows". T1 fast-forwarded into local `main`; T4 (tray) pulled ahead. Agent 10 added `tray.rs` (status mapping + menu model, 11 unit tests), status-driven updates from `TauriEventSink::emit_status`, hide-to-tray on close, and shared helpers `load_engine` / `enable_game_mode` / `show_main_window` used by both commands and the tray. Parent re-ran `cargo test --workspace`: 84 + 7 + 9 + 5 + 11 passed. Installer rebuilt.
- **L6 (2026-12-16, user request, verbatim):** "Sigue con los sonidos e historial y dime exactamente a que te refieres con descarga de modelos", then "Después sigue con la descarga de modelos". Agent 11 added `sounds.rs` (Win32 `Beep` on a "wk-sounds" worker, bounded queue, transition-only ready/error) and `history.rs` (shared `~/.whisperkey/history.jsonl`, one entry per non-cancelled utterance, atomic trim to 500) plus a History card. Parent re-ran tests: 99 + 8 + 9 + 5 + 11 passed.
- **L7 (2026-12-16, T3 evidence):** Agent 12 added `models.rs` (VRAM auto choice via nvidia-smi, `ureq` rustls download through `.part`, 3 attempts, content-length check, throttled `model-download` events, `downloading` engine status in UI and tray, single download under concurrent loads) and removed the hard-coded large-v3-turbo/small preference. Parent re-ran tests: 113 + 12 + 9 + 5 + 11 passed. Live probe: the real `UreqDownloader` downloaded `ggml-tiny.bin` from HuggingFace through the 302 redirect, 77,691,713 bytes = content-length, and `NvidiaSmiVramDetector` read 7.996 GB on the RTX 4060 (auto → small, which the user already has).
- **L8 (2026-12-16, user verification, verbatim):** "Parece que todo funciona correctamente" (installer with tray, sounds, history and models). The download UI was not exercised live because the user already has the auto-selected model; the real download path was verified by the L7 probe.
- **L9 (2026-12-16, T5 evidence):** Agent 13 added `overlay.rs` (pure state machine with Python states/colours/timings, corner math with DPI) and an `overlay` window (Vite entry `overlay.html`). Focus: built with `focusable(false)`/`focused(false)`, Win32 `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT`, shown with `SetWindowPos(SWP_NOACTIVATE)` + `ShowWindow(SW_SHOWNOACTIVATE)`, never `set_focus`. Capability `default` now also covers the `overlay` window. Parent re-ran tests: 121 + 12 + 9 + 5 + 11 passed. Live check pending: the pill must not take focus from the target app while dictating.
- **L10 (2026-12-16, user verification, verbatim):** "Parece que está funcionando bastante bien." (overlay pill). T6 split into T6a (settings view + autostart) and T6b (first-run onboarding) to keep each unit reviewable.
- **L11 (2026-12-16, user request, verbatim):** "Un detalle de diseño que estoy notando, en la barra de tareas el icono de la aplicacion se ve como pequeño o ocupando poco espacio comparado con los otros iconos y no se alcanza a apreciar completamente porque tiene fondo transparente, tal vez sea buena idea agregar un fondo blanco y ajustar el logo para que se vea mas grande el icono de la app". The parent regenerated the app icon (b610103): white rounded tile, glyph at 84% width, thicker strokes, deeper cyan-to-blue gradient for contrast on white; master in `desktop/src-tauri/icons/source/icon-master.png`.
- **L12 (2026-12-16, T6a evidence):** Agent 14 added the settings view (Model, Audio, Hotkeys, Overlay, History, System tabs; key capture with parser validation; restart-needed notice with `app.restart()`), `autostart.rs` (`HKCU\...\Run` value `WhispeRRust`, quoted exe path, fake registry in tests) and `settings.rs`; the tray Settings item opens the view. Parent re-ran tests: 136 + 12 + 1 + 9 + 5 + 11 passed.
- **L13 (2026-12-17, user verification and request, verbatim):** "Parece que esta funcionando todo correctamente, aunque la interfaz de la app sigue teniendo un diseño parecido al de antes y quisiera rediseñarlo para que tenga una interfaz de usuario mucho mas premium y detallada, tenemos que usar los colores del logo y que la experiencia de usuario sea lo mejor posible con los botones y funciones mas importantes a primera mano, y todo lo que se necesite para que la app tenga una estetica y funcionalidad premium, tambien me di cuenta que la imagen del logo en la barra de tareas se ve algo borrosa, tal vez tengamos que hacer un svg? o que me recomiendas? porque la verdad es que el logo se distingue poco. También el logo en la bandeja de segundo plano Tiene un logo diferente al de la aplicación. Para que sea distinguible, porque a primera vista pensaría una persona normal que son dos aplicaciones diferentes. Entonces hay que solucionarlo."
