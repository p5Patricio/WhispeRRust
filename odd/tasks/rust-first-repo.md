# Rust-first repository

Objective: present the project as a Rust tool. WhispeRRust becomes the main product; the Python versions stay as secondary options on their own branches.
Branch: `feat/rust-first-repo`, fast-forwarded into local `main` after the user's check. Delivery: local only, no push. Writers: parent for docs and deletions; Antigravity for landing code. Checks: `cargo test --workspace`, `pnpm build` in `desktop/` and `web/`.

## Specs

- **S1 — Remove the Python app from `main`.** Delete the Python source, tests, build tools, installer scripts, icons and Python-era planning folders. The Python code stays available on `v1-python-fasterwhisper` and `v2-python-whispercpp`. WhispeRRust keeps its one-time import of the Python config and the shared `~/.whisperkey/models` folder.
- **S2 — Docs.** Rewrite `README.md` and `AGENTS.md` for WhispeRRust (Rust + Tauri): architecture, build, tests, install. The Python versions are listed as secondary options with links to their branches.
- **S3 — Landing page.** User request (L1): "Hay que mover la landing page y la documentación totalmente a la versión de Rust." Rewrite `web/` (built into `docs/`) to present WhispeRRust as the main product, with the Python versions as secondary options.

## Open decisions

- **D2 — Release channel**, inherited from `whisperrust-parity.md`. It decides the landing download link.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1 | inline (deletions) | done | see Log |
| T2 | S2 | inline (docs) | done | 408e069 |
| T3 | S3 | Antigravity agent 18 (landing rewrite) | done | see Log |

## Log

- **L1 (2026-12-17, user request, verbatim):** "Hay que mover la landing page y la documentación totalmente a la versión de Rust. La versión principal de esta herramienta ya va a ser la de Rust y la de Python y su versión en los binarios de c++ van a quedar como dos opciones secundarias. Así que Vamos a presentar este proyecto como una herramienta principalmente hecha en Rust."
- **L2 (T1 evidence):** removed `whisperkey/`, `tests/`, `tools/`, `installer/`, `assets/`, `openspec/`, `sdd/`, `WhisperKey.spec`, `pyproject.toml`, `requirements.txt`, `install.py`. A grep of `desktop/` and `web/` shows no build reference to any removed path. Parent re-ran `cargo test --workspace`: 150 + 12 + 1 + 13 + 5 + 11 passed (1 GPU test ignored).
- **L3 (2026-12-17, user decision on D2, verbatim):** "Same repo, latest". WhispeRRust releases go to `p5Patricio/WhisperKey` as latest (`v2.x`); Python stays on v1.x releases.
- **L4 (T3 evidence):** agent 18 rewrote `web/` with real app screenshots and the brand palette, added a secondary-versions section, rebuilt `docs/`. Agent reported `pnpm --dir web build` and `lint` passing; parent re-ran the build: passed. Visual review pending.
- **L5 (2026-12-23, visual review):** rendered `docs/` in Edge at 1280, 375 and 320 px, plus the light theme. Fixed: the download button would have offered the Python v1.4.3 installer until a v2 release exists (now only v2+ releases are used, otherwise it opens the releases page); broken words in the comparison table, the studio wordmark leaving its card and the cramped hotkey hint on phones. Build and lint pass; no horizontal overflow.
- **L6 (2026-12-23, user confirmation of the new notification sounds, commit `f06ce41`, verbatim):** "Sound great". The intermittent crackle still needs a check after hours of use.
