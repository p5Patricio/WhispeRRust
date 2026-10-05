# Web — Symmetrical Code redesign

## Objective

Redesign the WhisperKey landing page (`web/`, built into `docs/` for GitHub Pages) using the Symmetrical Code design system, credit Symmetrical Code as the studio that built the tool, and keep the visual cues that say "this is a voice transcription tool".

## Problem / why

The current page follows Apple's visual language (`.agents/skills/apple-design/DESIGN.md`). WhisperKey is a Symmetrical Code product, so its page should share the studio's brand: tokens, type, cut-corner shape, hairline layout, and attribution.

## Scope

- `web/src/App.tsx`, `web/src/index.css`, `web/src/main.tsx`, `web/index.html`, `web/package.json` (+ lockfile), `web/public/` (Symmetrical Code mark).
- Rebuilt output in `docs/` (Vite `outDir`).

## Constraints

- Source of truth: `C:\Users\Usuario\Documents\Symmetrical-Code\DESIGN.md` and the files it cites (`src/index.css`, `src/components/ui/{Button,CutCard,SectionHeading,SymmetryBackdrop}.css`, `HeroSection.css`, `Navbar.tsx`, `Footer.tsx`, `ThemeContext.tsx`).
- pnpm only. Fonts self-hosted via `@fontsource-variable` (no Google Fonts).
- Dark-first, light theme toggle. One primary button per view. No border-radius. No continuous animation; respect `prefers-reduced-motion`.
- Copy in Spanish (MX, "tú"), sentence case; no unverifiable metrics (DESIGN.md §10). Artifact language rules: no voseo in UI copy.
- Keep transcription identity: F9 push-to-talk demo, status pill screenshots, product screenshots, waveform/transcript motifs.
- Delivery strategy: `ask-on-risk` (default). Forecast ≈ 1,200 authored changed lines → chain strategy question deferred to PR time (push/PR are the user's decision).

## TDD

Mode: off (source: no project/session TDD config for `web/`; no test runner in `web/package.json`). Checks: `pnpm build`, `pnpm lint`, browser verification (dark/light, mobile 375px).

## Tasks

- [x] T1 — Rebuild the landing page on the Symmetrical Code design system (tokens, fonts, Button/CutCard/SectionHeading/SymmetryBackdrop, theme toggle, all sections, Symmetrical Code attribution, copy voice). Route: delegated direct (writer trigger: 2+ non-trivial files — App.tsx, index.css, index.html).
- [x] T2 — Rebuild `docs/` and verify in the browser (dark, light, mobile). Route: inline (build + preview).

## Acceptance criteria

- Page uses SC tokens/fonts/shape; no Apple tokens left.
- Navbar and footer show "by Symmetrical Code" with the SC mark + wordmark and link to https://www.symmetricalcode.com/.
- Demo (hold button or F9) still works; pills and screenshots still shown.
- Dark/light toggle persists; no horizontal scroll at 375px; build and lint pass.

## Progress

- Branch `feat/web-symmetrical-code-design` created from `main` (d84f034).

- T1 done by delegated writer: SC tokens/fonts/components, sections split under `web/src/components/`, waveform motif, SC credit (navbar, "Hecho por" section, footer, meta author), copy to "tú", unverifiable metrics removed.
- T2 done inline: parent fixed navbar overlap at 1024–1199px (desktop links now from 1200px), rebuilt `docs/`, reviewed light theme full page in the browser.
- Evidence: commit 351d2eb `feat(web): redesign landing page with the Symmetrical Code design system`. `pnpm build`: pass. `pnpm lint`: pass, no warnings. Grep checks for Apple tokens/Google Fonts/voseo: empty.
- Review: assessed medium, `review_due: slice_budget_reached`. User granted review, but START stopped with `lens_context_budget_exceeded` (candidate too large, mostly built `docs/` + lockfile). User chose to leave it unreviewed and publish; delivery under ordinary repository policy.

## Next step

Merged into `main` and pushed to publish on GitHub Pages (user request).
