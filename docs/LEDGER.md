# PROJECT LEDGER — soundboard-KB

## Context
- **Goal**: Desktop soundboard application powered by Rust (`eframe` + `egui`, `rodio`, `cpal`, `global-hotkey`, `rfd`, `serde` + `serde_json`).
- **Current Objective**: Cargo & Rust project initialization (`feat/init`). Git initialized on `main`.
- **Constraints**:
  - Strict worktree isolation (max 3 concurrent pipelines; single writer per worktree).
  - Forbidden git commands: `stash`, `reset`, force-push, history rewrite.
  - Protected paths: `target/`, `.worktrees/`.

## Tasks

| ID / Ref | Task | Owner | Branch / Worktree | Status | Evidence / Next |
| --- | --- | --- | --- | --- | --- |
| `init` | Initialize Rust Cargo project (`.gitignore`, `Cargo.toml`, minimal `src/main.rs` + smoke test) | `developer` | `feat/init` / `../soundboard-KB-wt/init` | `WIP` | Commit `842128f`: `tester` PASS, `reviewer` APPROVE; awaiting human approval to merge via `integrator` |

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
