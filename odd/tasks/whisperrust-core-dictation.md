# WhispeRRust core dictation (block 1)

Objective: make WhispeRRust usable for real dictation without touching its window: global hotkeys, text injection into the focused app, single instance, verified with a live microphone.
Branch: `feat/whisperrust-core-dictation` (from local `main` 7a79074). Delivery: local only, no push (user decision 2026-12-05). Writers: Antigravity (`agy --model gemini-pro-orchestrator-neon`); parent may write Rust probes/tests. Test runner: `cargo test --workspace` in `desktop/`.

## Specs

- **S1 — Global hotkeys (parity with `whisperkey/hotkeys.py`).** Defaults, hardcoded until block 2 adds config: `F9` = push-to-talk (press starts recording, release stops it), `F10` = toggle (press starts; next press stops). They work while WhispeRRust is unfocused or minimized.
  - Key auto-repeat while F9 is held must not restart or stop recording.
  - F9 while a toggle recording is active is ignored, and F10 while PTT is held is ignored.
  - If the engine is not `Ready`, a hotkey press does not start recording and the UI shows an error. The Python app plays an error sound in this case; WhispeRRust has no sounds until block 2.
  - Hotkey start/stop reuse the existing `recording::start_recording` / `stop_recording`, so the UI `recording` event and the hold-to-talk button stay consistent.
- **S2 — Text injection (parity with `whisperkey/injection.py`, streaming).** Each non-empty chunk transcript is pasted into the focused application as it arrives, in `id` order. Every segment after the first in one utterance is prefixed with a single space. The utterance resets after the `is_final` transcript.
  - Procedure per segment: empty text → no-op. Save the previous clipboard only if it is text of at most 5 MB. Set the clipboard to the segment. Poll every 4 ms until the clipboard reads back the segment, for at most 500 ms; on timeout, log a warning and paste anyway. Send `Ctrl+V`. If a restore is due, wait 120 ms, then restore the previous clipboard. The restore runs even when the paste fails.
  - Injection runs on one dedicated worker thread, fed through a channel, so segments never interleave and the sidecar reader is never blocked.
  - The UI keeps showing transcripts as today.
- **S3 — Single instance.** A second launch of WhispeRRust does not start a second app or sidecar. It focuses the existing window and exits. The Python WhisperKey uses its own mutex, so both apps can be installed side by side. Their F9/F10 defaults collide if both run at once; that is a known limitation until block 2 makes keys configurable.
- **S4 — Live verification.** A real microphone recording, started by F9/F10 in the built app, pastes recognisable text into another application (for example Notepad).

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1, S3 | Antigravity agent 7 (hotkeys + single instance, `src-tauri`) | done | (block 1 commit) |
| T2 | S2 | Antigravity agent 7, same run (injection module + wiring) | done | (block 1 commit, shared with T1: `lib.rs`/`Cargo.toml` wiring overlaps) |
| T3 | S4 | user: speak into the headset mic in the installed app | done (user-verified) | — |

Route evidence: the user mandates external writers for production code (L1/L4 of `rust-tauri-migration.md`). T1 and T2 share `src-tauri/src/lib.rs` (wiring), so they run in one agent; they are committed separately.

## Log

- **L1 (2026-12-12, user request, verbatim):** "Arranca con el bloque 1". Block 1 as reported on 2026-12-12: global hotkeys F9/F10 (`hotkeys.py`), text injection with clipboard save and restore (`injection.py`), live microphone test in the installed app, single instance (mutex `Local\`).
- **L2 (parent decisions, conventional defaults):** injection streams per chunk instead of once per utterance, because the migration goal is near-instant dictation (L1 of the migration doc). Hotkeys stay hardcoded until block 2 adds config.
- **L3 (2026-12-12, evidence):** Agent 7 added `hotkeys.rs` (8 tests) and `injection.rs` (10 tests), with RED observed before GREEN. Parent re-ran `cargo test -p whisperkey-desktop`: 44 unit + 7 integration passed. The agent reported clippy clean and `pnpm build`/`pnpm tauri build` green. Installed-app checks by the parent:
  - F9 while the engine was stopped showed "Cannot start recording: inference engine is not ready."
  - Load Engine reached Ready.
  - F9 hold started recording; the UI error cleared on the `recording` event.
  - Three launches left one process (S3).
  - The live paste was not verified. The default input is a HyperX Cloud III headset, so TTS played through it reached the mic at max RMS 0.0128, below the VAD threshold 0.015 (0 of 200 frames). No chunk was produced, as S3 of the migration spec requires. S4 needs a human voice.
  - UX nit: the "engine not ready" error stays visible after the engine becomes Ready, until the next recording starts.
- **L4 (2026-12-12, user evidence, verbatim):** "hice la prueba, parece que todo está funcionando bien la transcripción de texto está funcionando en la herramienta de rust". S4 is verified by the user with a real voice in the installed app. Block 1 is complete.
