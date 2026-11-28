# PROJECT LEDGER — soundboard-KB

## Context
- **Goal**: Desktop soundboard application powered by Rust (`eframe` + `egui`, `rodio`, `cpal`, `global-hotkey`, `rfd`, `serde` + `serde_json`).
- **Current Objective**: Repository bootstrap (`.opencode` and `AGENTS.md` configured; awaiting Git & Cargo initialization).
- **Constraints**:
  - Strict worktree isolation (max 3 concurrent pipelines; single writer per worktree).
  - Forbidden git commands: `stash`, `reset`, force-push, history rewrite.
  - Protected paths: `target/`, `.worktrees/`.

## Tasks

| ID / Ref | Task | Owner | Branch / Worktree | Status | Evidence / Next |
| --- | --- | --- | --- | --- | --- |

Status: `TODO` · `WIP` · `BLOCKED` · `DONE`

## Decisions

| Ref | Decision / Reason |
| --- | --- |

## Rules
- Read this ledger before starting or resuming work.
- Claim a unique task before work; parallel tasks use isolated branches/worktrees when editing code.
- Orchestrator is the sole writer; agents report changes and evidence via task ID in handoff reports.
- Update only on claim (`WIP`), blocker (`BLOCKED`), handoff, or completion (`DONE`). Keep entries short and factual.
- Mark `DONE` only when acceptance criteria are met and checks are verified; cite test/commit/PR evidence. Record blockers with next action.
- Keep shared decisions only. No transcripts, duplicate docs, secrets, or verbose logs.
- Archive completed rows when no longer needed; retain durable references in git history or project specs.
