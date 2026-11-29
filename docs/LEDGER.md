# PROJECT LEDGER — soundboard-KB

## Context
- **Goal**: Desktop soundboard application powered by Rust (`eframe` + `egui`, `rodio`, `cpal`, `global-hotkey`, `rfd`, `serde` + `serde_json`).
- **Current Objective**: Phase 6 — Portability, UX Polish & Extensibility (`v0.8` — Beta) on `feat/phase6-portability-ux`.
- **Constraints**:
  - Strict worktree isolation (max 3 concurrent pipelines; single writer per worktree).
  - Forbidden git commands: `stash`, `reset`, force-push, history rewrite.
  - Protected paths: `target/`, `.worktrees/`.

## Tasks

| ID / Ref | Task | Owner | Branch / Worktree | Status | Evidence / Next |
| --- | --- | --- | --- | --- | --- |
| `init` | Initialize Rust Cargo project (`.gitignore`, `Cargo.toml`, minimal `src/main.rs` + smoke test) | `integrator` | `main` (merged `feat/init`) | `DONE` | Merged `842128f` → `bf739fe`; `tester` PASS, `reviewer` APPROVE; `cargo test`/`clippy`/`fmt`/`build` pass on `main` |
| `phase-1` | Phase 1 — Core Domain Model & Configuration (v0.1) | `integrator` | `main` (merged `feat/phase1-domain-config`) | `DONE` | Merged `ca0f802` → `680a5b0`; `tester` PASS (21 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `phase-2` | Phase 2 — Core Audio Engine & Output Selection (v0.2) | `integrator` | `main` (merged `feat/phase2-audio-engine`) | `DONE` | Merged `47a6b75` → `b95fa50`; `tester` PASS (33 tests), `reviewer` APPROVE; `fmt`/`clippy`/`test`/`build` pass on `main` |
| `phase-3` | Phase 3 — Basic Soundboard UI & Grid Management (v0.3 — Alpha) | `integrator` | `main` (merged `feat/phase3-ui-grid`) | `DONE` | Merged `c3c1230` → `14c596d`; `tester` PASS (45 tests), `reviewer` APPROVE; `fmt`/`clippy`/`test`/`build` pass on `main` |
| `phase-4` | Phase 4 — Global/Local Hotkeys & Quick Search (v0.4) | `integrator` | `main` (merged `feat/phase4-hotkeys-search`) | `DONE` | Merged `85feb65` → `597ec06`; `tester` PASS (57 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `fix-phase4-ux` | Fix Phase 4 Global/Local Hotkey separation, Ctrl+F/click-only Quick Search trigger, and Backspace/Ins/Del/Numpad capture | `integrator` | `main` (merged `fix/phase4-hotkey-search-ui`) | `DONE` | Merged `7c3372d` → `b1deee7`; `tester` PASS (65 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `phase-5` | Phase 5 — Advanced Audio Routing (v0.5) | `integrator` | `main` (merged `feat/phase5-audio-routing`) | `DONE` | Merged `23bd0f6` → `177ba38`; `tester` PASS (75 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `fix-numpad-distinction` | Distinguish Numpad keys (e.g. Numpad1) from main-keyboard keys (e.g. 1) in capture and local/global hotkeys | `integrator` | `main` (merged `fix/numpad-key-distinction`) | `DONE` | Merged `2031887` → `775646e`; `tester` PASS (81 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `phase-5.1` | Phase 5.1 — Modular Refactoring & Maintainability Split (`src/audio/` & `src/ui/`) | `integrator` | `main` (merged `refactor/phase5-1-modular-split`) | `DONE` | Merged `957aee0` → `974def8`; `tester` PASS (81 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `sync-agents-md` | Align `AGENTS.md` §1 Project Profile with current Rust codebase state on `main` (explicit human authorization) | `developer` | `main` (direct commit) | `DONE` | Commit `fee94d4`; `fmt`/`check`/`clippy -D warnings`/`test` (81 passed)/`build` pass on `main` |
| `phase-6` | Phase 6 — Portability, UX Polish & Extensibility (v0.8 — Beta) | `developer` / `tester` / `reviewer` | `feat/phase6-portability-ux` / `../soundboard-KB-wt/phase-6` | `WIP` | Commits `bee65ab` + `4fa8be9`: `tester` PASS (93 tests), `reviewer` APPROVE; awaiting human approval to merge via `integrator` |

Status: `TODO` · `WIP` · `BLOCKED` · `DONE`

## Decisions

| Ref | Decision / Reason |
| --- | --- |
| `init-git` | Initialized Git repository on default branch `main` (`159f2e4`). |

## Rules
- Read this ledger before starting or resuming work.
- Claim a unique task before work; parallel tasks use isolated branches/worktrees when editing code.
- Orchestrator is the sole writer; agents report changes and evidence via task ID in handoff reports.
- Update only on claim (`WIP`), blocker (`BLOCKED`), handoff, or completion (`DONE`). Keep entries short and factual.
- Mark `DONE` only when acceptance criteria are met and checks are verified; cite test/commit/PR evidence. Record blockers with next action.
- Keep shared decisions only. No transcripts, duplicate docs, secrets, or verbose logs.
- Archive completed rows when no longer needed; retain durable references in git history or project specs.
