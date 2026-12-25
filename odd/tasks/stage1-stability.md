# Stage 1 — Critical stability fixes (distributed C++ engine build)

## Objective
Fix the confirmed stability defects from the October 2026 audit in the build that is
publicly distributed (`main` == release `v1.4.3`, resident `whisper-server.exe` engine).

## Problem
Startup and runtime failures are silent or destructive: the windowed app exits without a
message when the mic or a hotkey is invalid, the chosen microphone is never persisted, a
malformed string corrupts `config.toml`, the clipboard can be wiped, dictations can be lost,
the global keyboard hook can be stalled, an unplugged mic is never recovered, a hung engine
blocks every later dictation, and download progress always shows 0%.

## Why
These hit non-technical users of the public installer directly and have no workaround
other than editing files or restarting.

## Scope (authorized)
Only the defects listed below, each with a regression test. No UI copy changes (Stage 2),
no icon work (Stage 3), no refactors beyond what each fix needs.

## Constraints
- Branch: `fix/stage1-stability` (base `main` @ d84f034).
- Python 3.12 venv; tests: `.venv/Scripts/pytest tests/` (418 passed, 3 skipped at base).
- TDD mode: off (source: `openspec/config.yaml` `strict_tdd: false`). Ordinary functional
  checks + one regression test per fix.
- Conventional Commits, no AI attribution. One work-unit commit per task.
- Do not touch `.atl/skill-registry.md` (tool-regenerated, unrelated).
- Delivery: user chose "finish everything, then release once" (2026-10-02) ->
  `feature-branch-chain` semantics: `fix/stage1-stability` is the integration branch; all
  slices accumulate here; one release from it. Slices: A (T1-T3), B (T4-T7), C (T8-T13),
  D (T14-T15). Each slice is a native review candidate.

## Tasks

### Slice A — startup & config resilience
- [x] T1 Startup failures are visible: wrap `start_stream` / `start_listener` in
  `__main__.py` with `log.exception` + user-visible error dialog; validate hotkeys with
  `resolve_key` inside `config._validate`; reject multi-key lists for `toggle`/`ptt`
  (only `[0]` is used today, so `["ctrl","alt","d"]` toggles on any Ctrl).
- [x] T2 Config persistence: add `device = ""` under `[audio]` in `DEFAULT_TOML_CONTENT`;
  escape TOML strings in `write_config`; write atomically (temp + `os.replace`); on
  `TOMLDecodeError` back up the bad file, regenerate defaults, and keep the app running.
- [x] T3 Clipboard & history safety: restore the clipboard only when the previous content
  was non-empty text; write history before injecting; log transcription length, not text.

### Slice B — runtime resilience
- [x] T4 Keep the keyboard hook fast: run `on_unload` off the hook thread; latch the
  "no model" error beep so key auto-repeat does not spawn a beep per keydown.
- [x] T5 Microphone recovery: reopen the input stream when it stops (unplug, device switch,
  sleep/resume); the audio callback only sets flags, no Tk/overlay calls.
- [x] T6 Engine hang recovery: on inference `Timeout`, restart the server once; use a
  timeout proportional to audio duration; a user-initiated stop/quit must not be undone by
  `ensure_alive` (no orphan servers).
- [x] T7 Download progress & cleanup: compute progress from `written/total` (tqdm is
  disabled in the windowed build); delete `*.part` on failed downloads.

### Stage 2 — UX, copy and cleanup (scope extended by user on 2026-10-02:
"finish everything pending, then cut the new version")
- [x] T8 Visible error states: use `tray_error` on load/download failure; persistent,
  actionable message with "Reintentar" on model/engine download or load failure; clear
  "model not loaded" feedback (overlay text) instead of only a beep.
- [x] T9 Download transparency: tell the user the download size and that internet is
  needed (onboarding hardware step + splash); splash shows MB progress; cap the automatic
  model at `small` when there is no NVIDIA GPU.
- [x] T10 Settings: plain-language labels (audit table); hide sample rate / queue size;
  validate numeric fields; restart prompt only when a restart-requiring setting changed,
  with "Reiniciar ahora"; confirm before clearing history.
- [x] T11 Onboarding: mic test verdict based on measured level; note that the app lives in
  the tray (Windows 11 overflow "^"); reject PTT/toggle equal to the cancel key; tutorial
  names the actual keys.
- [x] T12 Updater: Spanish dialog with "Más tarde"; download off the UI thread; require the
  `.sha256` asset and compare case-insensitively; safe `/DIR=` argument.
- [x] T13 Cleanup of Python-era leftovers: delete obsolete `tools/` scripts that import
  `faster_whisper`/`torch`, drop torch from `install.py` and the spec excludes, fix the
  "faster-whisper" docstring; frozen `remove_autostart` also removes a stale Startup `.vbs`.

### Stage 3 — visual modernization
- [x] T14 Icons: SVG master + regenerated assets: monochrome mic glyph, shape-based states
  (outline idle / arc loading / solid ready / "!" badge error), light and dark taskbar
  variants, PNGs 16-48; `app.ico` with 16,20,24,32,40,48,64,256; ICNS; `SetupIconFile` and
  `UninstallDisplayIcon` in `installer/whisperkey.iss`.
- [x] T15 Theme & contrast: tray picks the variant from `SystemUsesLightTheme`; raise
  `TEXT_FAINT` and border contrast in `theme.py`.

### Release (only after all of the above; publishing needs explicit user confirmation)
- [ ] T16 Bump version, CHANGELOG, build exe + installer, GitHub release with `.sha256`.

## Copy voice decision
New and rewritten Spanish UI strings use neutral Spanish ("tú": "Conecta", "Revisa"), as the
T1 strings already do, instead of the existing voseo. Changed strings are normalized as they
are touched. Reversible if the user prefers voseo.

## Acceptance criteria
- Each task has at least one regression test that fails on base and passes after the fix.
- Full suite green, no regressions.

## Route per task
| Task | Route | Trigger evidence |
|---|---|---|
| T1-T3 | delegated writer (slice A) | 4 non-trivial source files + tests |
| T4-T7 | delegated writer (slice B) | 5 non-trivial source files + tests |

## Progress / evidence
- Base: 418 passed, 3 skipped (skip count is environment-dependent: 2-3).
- T1 `a8f31ac` fix(startup): `_start_input` + `_fail_startup` dialog; stream/listener now start
  before worker/loader/splash so a failure exits before `whisper-server.exe` spawns;
  `_validate_hotkeys` via lazy `resolve_key`, multi-key lists rejected. 10 tests (8 RED on base).
- T2 `d3db337` fix(config): `[audio] device` in template + DEFAULTS; TOML escaping; atomic
  temp + `os.replace`; corrupt TOML -> `config.toml.bak` + defaults (first_run resets to true).
  Also fixed flat `{"first_run": False}` payload in the no-ctk path. 6 tests (5 RED on base).
- T3 `f2e3537` fix(injection): restore only non-empty text; history before inject; log length.
  3 tests (3 RED on base).
- Slice A: parent re-run 437 passed, 3 skipped. 519 authored lines (test-heavy).
- RDD assess (base d84f034, committed-only): risk high (process_boundary in config.py) -> review due.

- Review consent: GRANTED by user. Lineage `review-4b6c6154bd5c65f4`, revision
  `sha256:59864330…`, target `sha256:002cc07a…`, candidate tree `b749ad4`, base `d84f034`.
  4-lens capture BLOCKED: reviewer transport (`claude` CLI) returned 401 "OAuth access token
  has been revoked" for all 4 lenses. Bound STATUS re-offers the same 4 slots (no state lost).

- T4 `0cf3b32` hotkeys: on_unload on a daemon thread; per-press latch for no-model beep. 5 tests (5 RED).
- T5 `9866641` audio: `ManagedInputStream` holder + supervisor reopens with backoff (inactive or
  4 s without callbacks); callback only flags. Audit claim "overlay.hide not thread-safe" was
  false (it uses root.after); work moved out of the callback anyway. 7 tests.
- T6 `76c08d4` engine: restart once on Timeout; timeout clamp(5x wav duration, 30, 600);
  `_stopped_by_user` + `EngineStoppedError`; loopback Session trust_env=False. 14 tests (13 RED).
- T7 `c6040e0` download: progress counted from bytes, throttled 0.1 s; `.part` removed on
  any failure. 5 tests (4 RED).
- Slice B: parent re-run 467 passed, 3 skipped; 1040 authored lines (test-heavy).
- 2026-10-02: review captures retried for slice A lineage -> same 401 (claude CLI not
  re-authenticated). Review of A+B deferred until auth is restored (do not open a second
  lineage while `review-4b6c6154bd5c65f4` is open).

- C1: T8 `52db2ae` (tray error state, retry dialog, plain error copy), T9 `f7c44d2`
  (downloads.py sizes, wizard/splash size notice, CPU capped at small), T12 `d020b33`
  (Spanish updater, "Más tarde", worker-thread download, sha256 required). Suite 609/2.
- C2: T10 `387fbb8` (plain labels, validation, restart diff + "Reiniciar ahora" relaunch with
  WHISPERKEY_RESTARTING mutex retry), T11 `1638a21` (mic verdict, hotkey conflicts, tray note;
  also fixed first_run never cleared after a normal wizard run), T13 `924a27e` (tools/ scripts
  deleted, torch/GPU steps out of install.py, stale .vbs removed). Kept torch excludes in
  build.py/spec (guarded by test_build.py). Suite 698/3. Settings layout not visually verified.
- D: T14 `91913d7` (16-unit mic glyph, tray_<state>_<dark|light>_<size>.png, ICO 8 sizes,
  ICNS retina, SetupIconFile), T15 `f054d78` (SystemUsesLightTheme, SM_CXSMICON size,
  TEXT_FAINT #8091AA, borders >=3:1). Parent inspected renders. Suite 742/3.
- T16 prep: version 1.5.0 + CHANGELOG committed. Build/publish pending user confirmation.

- 2026-10-04: slice A native review APPROVED and acknowledged (lineage review-4b6c6154bd5c65f4,
  `review-acknowledged/v1`); reviewed boundary = 3e8a927. 11 advisory findings; the real ones
  fixed: `5188884` history failure never blocks paste; `928f6ba` corrupt-config recovery never
  loses the original (timestamped .bak, UnicodeDecodeError, in-memory fallback); `9aa6096`
  multi-key hotkeys fall back to default instead of blocking startup; `96f7485` any config load
  failure reaches the dialog, `_fail_startup` NoReturn; `c905b68` test for older configs;
  `aac341a` no-ctk first_run write passes the full config (write_config rebuilds from template).
  Suite 757 passed, 2 skipped.
- Review of 3e8a927..aac341a (99 files, 6785 lines) consented but START refused:
  `lens_context_budget_exceeded` (no authority created). Must be split into smaller candidates.
- Clean-install test: dev instance + Startup .vbs + ~/.whisperkey moved to
  ~/WhisperKey-backup-2026-10-04/. User testing dist/WhisperKey-Setup.exe built at 0adc52c
  (before the review fixes) -> rebuild needed before release.

- Clean-install test by user: installer worked; two onboarding defects reported and fixed in
  `8cf1579` (root window no longer shown; wizard hosted with root.mainloop() so worker-thread
  after() calls work -> key capture completes; reproduced RuntimeError 'main thread is not in
  main loop' under wait_window()).
- Slice B native review (worktree at c6040e0, base 3e8a927) APPROVED + acknowledged
  (review-3689d2f92de36707). Follow-up fixes: `179ca27` slow-but-healthy server not restarted
  (timeout clamp(10x, 120, 900), probe before restart); `63c4fab` PortAudio refresh on reopen,
  no stream leak on stop; `1a4b98f` load/unload serialized through one SerialWorker.
  Suite 766 passed, 2 skipped. Installer rebuilt at 1a4b98f, sha256 b5c74235...
- NOT reviewed natively: C1 (03a87b8..d020b33), C2 (..924a27e), D (..f054d78), and the follow-up
  fixes after 70deba9. Reviewed boundary for slice B = c6040e0.

## Next step
Local build of v1.5.0 (PyInstaller + ISCC) and manual smoke test; then, with explicit user confirmation:
merge to main, tag v1.5.0, GitHub release with installer + .sha256. Native review still blocked
on claude CLI 401 (lineage review-4b6c6154bd5c65f4 covers slice A only).
