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
- Delivery: forecast ~600 authored lines -> two slices (A: T1-T3, B: T4-T7).
  Strategy `ask-on-risk`; chain strategy to be asked before slice B commits.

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
- [ ] T4 Keep the keyboard hook fast: run `on_unload` off the hook thread; latch the
  "no model" error beep so key auto-repeat does not spawn a beep per keydown.
- [ ] T5 Microphone recovery: reopen the input stream when it stops (unplug, device switch,
  sleep/resume); the audio callback only sets flags, no Tk/overlay calls.
- [ ] T6 Engine hang recovery: on inference `Timeout`, restart the server once; use a
  timeout proportional to audio duration; a user-initiated stop/quit must not be undone by
  `ensure_alive` (no orphan servers).
- [ ] T7 Download progress & cleanup: compute progress from `written/total` (tqdm is
  disabled in the windowed build); delete `*.part` on failed downloads.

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

## Next step
Native review of slice A, then ask chain strategy, then slice B writer.
