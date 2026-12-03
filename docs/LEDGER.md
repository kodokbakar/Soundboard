# PROJECT LEDGER — soundboard-KB

## Context
- **Goal**: Desktop soundboard application powered by Rust (`eframe` + `egui`, `rodio`, `cpal`, `global-hotkey`, `rfd`, `serde` + `serde_json`).
- **Current Objective**: V1.0.4 issues #10–#13 are implemented and verified. The Windows release candidate is 6,478,336 bytes with VersionInfo 1.0.4.0. Local main integration was approved by the owner.
- **Constraints**:
  - Strict worktree isolation (max 3 concurrent pipelines; single writer per worktree).
  - Forbidden git commands: `stash`, `reset`, force-push, history rewrite.
  - Protected paths: `target/`, `.worktrees/`.

## Tasks

| ID / Ref | Task | Branch / Worktree | Status | Evidence / Next |
| --- | --- | --- | --- | --- |
| `init` | Initialize Rust Cargo project (`.gitignore`, `Cargo.toml`, minimal `src/main.rs` + smoke test) | `main` (merged `feat/init`) | `DONE` | Merged `842128f` → `bf739fe`; `tester` PASS, `reviewer` APPROVE; `cargo test`/`clippy`/`fmt`/`build` pass on `main` |
| `phase-1` | Phase 1 — Core Domain Model & Configuration (v0.1) | `main` (merged `feat/phase1-domain-config`) | `DONE` | Merged `ca0f802` → `680a5b0`; `tester` PASS (21 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `phase-2` | Phase 2 — Core Audio Engine & Output Selection (v0.2) | `main` (merged `feat/phase2-audio-engine`) | `DONE` | Merged `47a6b75` → `b95fa50`; `tester` PASS (33 tests), `reviewer` APPROVE; `fmt`/`clippy`/`test`/`build` pass on `main` |
| `phase-3` | Phase 3 — Basic Soundboard UI & Grid Management (v0.3 — Alpha) | `main` (merged `feat/phase3-ui-grid`) | `DONE` | Merged `c3c1230` → `14c596d`; `tester` PASS (45 tests), `reviewer` APPROVE; `fmt`/`clippy`/`test`/`build` pass on `main` |
| `phase-4` | Phase 4 — Global/Local Hotkeys & Quick Search (v0.4) | `main` (merged `feat/phase4-hotkeys-search`) | `DONE` | Merged `85feb65` → `597ec06`; `tester` PASS (57 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `fix-phase4-ux` | Fix Phase 4 Global/Local Hotkey separation, Ctrl+F/click-only Quick Search trigger, and Backspace/Ins/Del/Numpad capture | `main` (merged `fix/phase4-hotkey-search-ui`) | `DONE` | Merged `7c3372d` → `b1deee7`; `tester` PASS (65 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `phase-5` | Phase 5 — Advanced Audio Routing (v0.5) | `main` (merged `feat/phase5-audio-routing`) | `DONE` | Merged `23bd0f6` → `177ba38`; `tester` PASS (75 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `fix-numpad-distinction` | Distinguish Numpad keys (e.g. Numpad1) from main-keyboard keys (e.g. 1) in capture and local/global hotkeys | `main` (merged `fix/numpad-key-distinction`) | `DONE` | Merged `2031887` → `775646e`; `tester` PASS (81 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `phase-5.1` | Phase 5.1 — Modular Refactoring & Maintainability Split (`src/audio/` & `src/ui/`) | `main` (merged `refactor/phase5-1-modular-split`) | `DONE` | Merged `957aee0` → `974def8`; `tester` PASS (81 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `sync-agents-md` | Align `AGENTS.md` §1 Project Profile with current Rust codebase state on `main` (explicit human authorization) | `main` (direct commit) | `DONE` | Commit `fee94d4`; `fmt`/`check`/`clippy -D warnings`/`test` (81 passed)/`build` pass on `main` |
| `phase-6` | Phase 6 — Portability, UX Polish & Extensibility (v0.8 — Beta) | `main` (merged `feat/phase6-portability-ux`) | `DONE` | Merged `4fa8be9` → `6a7540a`; `tester` PASS (93 tests), `reviewer` APPROVE; `fmt`/`clippy -D warnings`/`test`/`build` pass on `main` |
| `phase-6.1-roadmap` | Document explicit Phase 6.1 Material 3 Expressive UI Redesign spec (Variant A top bar, Teal palette, Dark/Light/System) in `ROADMAP.md` | `main` (merged `docs/phase6-1-roadmap`) | `DONE` | Merged `b21e9e4` → `c1e9f87`; `ROADMAP.md` updated on `main`; FigCraft spec saved (`Soundboard-App.figcraft`) |
| `phase-6.1` | Phase 6.1 — Material 3 Expressive UI Redesign (Variant A) | `main` (merged `feat/phase6-1-m3e-redesign`) | `DONE` | Merged `5b54219` → `c592ced`; `tester` PASS (110 tests), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test` pass on `main`; comprehensive `DESIGN.md` in tree |
| `phase-7` | Phase 7 — Stability Hardening & `v1.0.0` Release | `main` (merged `integrate/phase-7`) | `DONE` | Merged `2d2818c` → `e4033fa`; `tester` PASS (116 tests + `cargo build --release`), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test`/`build --release` pass on `main`; `v1.0.0` ready |
| `v1.0.1-logo` | `v1.0.1` — Integrate `./assets` logos & icons (window icon, Windows `.exe` `.ico` resource, in-app brand symbol, docs, `1.0.1` bump) | `main` (merged `feat/v1-0-1-logo`) | `DONE` | Merged `87c1959` → `b888237`; `tester` PASS (118 tests + release build), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test`/`build --release` + `VersionInfo` `1.0.1.0` pass on `main` |
| `docs-changelog` | Author explicit `CHANGELOG.md` covering full release & phase history (`Phase 0`–`v1.0.1`) | `main` (merged `docs/changelog`) | `DONE` | Merged `3b3addb` → `1d61a63`; `reviewer` APPROVE (Round 2), `tester` PASS; `fmt`/`check`/`clippy -D warnings`/`test -j 1` (118 passed) pass on integrated state |
| `v1.0.2-issue1` | `v1.0.2` (1/3) — Implement Issue #1: configurable output keep-alive signal (`keep_alive`) to prevent Bluetooth/DAC sleep start-cutoff | `main` (merged `feat/v1-0-2-issue1`) | `DONE` | Merged `77d1142` → `dbf9d4e`; `tester` PASS (124 tests), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test -j 1` pass on `main` |
| `v1.0.2-qa3-1` | `v1.0.2` (2/3) — Fix `QA-3.1` fail in `docs/QA_MATRIX.md` (`input passthrough stream error: A buffer underrun or overrun occurred.`) | `main` (merged `fix/v1-0-2-qa3-1`) | `DONE` | Merged `2a97680` → `8953008`; `tester` PASS (127 tests), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test -j 1` pass on `main` |
| `v1.0.2-release` | `v1.0.2` (3/3) — Add GitHub Release workflow for Windows (Linux/macOS deferred) + `1.0.2` version/docs prep | `main` (merged `feat/v1-0-2-release`) | `DONE` | Merged `a921b37` → `9f2b5a3`; `tester` PASS (127 tests + `release --locked` + `VersionInfo` `1.0.2.0`), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test --locked -j 1`/`build --release --locked` pass on `main` |
| `issue-2` | Issue #2 — Switch `eframe` from default `wgpu` to `glow` (or `LowPower` DX12) to cut VRAM, RAM, and threads | `main` (merged `integrate/issues-2-3-4` from `feat/issue-2-eframe-glow`) | `DONE` | Merged `776fc16` → `d03c9a6`; `tester` PASS (136 tests + `10.91 MB` `glow` release build), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test --locked -j 1`/`build --release --locked` pass on `main` |
| `issue-3` | Issue #3 — Eliminate `75ms` idle repaint polling loop in favor of event-driven wakeups | `main` (merged `integrate/issues-2-3-4` from `feat/issue-3-event-driven-ui`) | `DONE` | Merged `776fc16` → `d03c9a6`; `tester` PASS (136 tests), `reviewer` APPROVE; event-driven `GlobalHotkeyBridge` + `AudioEngine::set_wake_callback`, 0 idle repaints on `main` |
| `issue-4` | Issue #4 — Replace `400ms` CPAL audio device polling with Windows `IMMNotificationClient` / on-demand refresh | `main` (merged `integrate/issues-2-3-4` from `feat/issue-4-os-device-notify`) | `DONE` | Merged `776fc16` → `d03c9a6`; `tester` PASS (136 tests), `reviewer` APPROVE; Windows `DeviceWatcher` + idle `cmd_rx.recv()` + UI on-demand refresh on `main` |
| `issue-5` | Issue #5 — Remove per-frame `Path::is_file()` syscalls in `grid.rs` using cached `missing_slot_ids` | `main` (merged `integrate/issues-5-6-7` from `feat/issue-5-cached-missing-paths`) | `DONE` | Merged `e4a86b3` → `1391037`; `tester` PASS (140 tests), `reviewer` APPROVE; 0 `is_file()`/`exists(` in `src/ui/views/`, `fmt`/`check`/`clippy -D warnings`/`test --locked -j 1`/`build --release --locked` pass on `main` |
| `issue-6` | Issue #6 — Avoid per-frame `Page` cloning, theme style rebuilding, and redundant heap allocations | `main` (merged `integrate/issues-5-6-7` from `feat/issue-6-render-alloc-cache`) | `DONE` | Merged `e4a86b3` → `1391037`; `tester` PASS (140 tests), `reviewer` APPROVE; `apply_m3_theme_cached`, borrowed `&Page` + streaming chips/`Cow` subtitle, stack `stroke_polyline` on `main` |
| `issue-7` | Issue #7 — Trim heavy `eframe` default features (`system_fonts`/`fontique`, `accesskit`) and document/verify trade-offs | `main` (merged `integrate/issues-5-6-7` from `feat/issue-7-trim-eframe-features`) | `DONE` | Merged `e4a86b3` → `1391037`; `tester` PASS (140 tests + `9.45 MB` release `.exe`), `reviewer` APPROVE; trimmed `eframe` (`clipboard`, `default_fonts`, `glow`; Linux/BSD `wayland`/`x11`) on `main` |
| `issue-8` | Issue #8 — Decode audio once per playback instead of per output sink in multi-output mode | `main` (merged `integrate/issues-8-9` from `feat/issue-8-decode-once`) | `DONE` | Merged `d1c12dc` → `f8df142`; `tester` PASS (144 tests), `reviewer` APPROVE; bounded `SharedPcmData`/`SharedPcmSource` + streaming fallback on `main` |
| `issue-9` | Issue #9 — Add `[profile.release]` (LTO, single codegen-unit, strip) and trim unused `rodio` features | `main` (merged `integrate/issues-8-9` from `feat/issue-9-release-profile-rodio`) | `DONE` | Merged `d1c12dc` → `f8df142`; `tester` PASS (144 tests + `9.18 MB` release `.exe`), `reviewer` APPROVE; `[profile.release]` + trimmed `rodio` (`fmt`/`check`/`clippy -D warnings`/`test --locked -j 1`/`build --release --locked`) pass on `main` |
| `v1.0.3-update-popup` | `v1.0.3` — Implement new-version update notification popup (`GitHub Releases` check + M3E modal) | `main` (merged `feat/v1-0-3-update-popup`) | `DONE` | Merged `2f1f870` → `c063986`; `tester` PASS (153 tests + `9.25 MB` release `.exe` `1.0.3.0`), `reviewer` APPROVE; `fmt`/`check`/`clippy -D warnings`/`test --locked -j 1`/`build --release --locked` pass on `main` |

| issue-10 | V1.0.4: pause idle output streams | feat/issue-10-idle-audio / ../soundboard-KB-wt/issue-10 | DONE | Tester PASS (159 tests and all Cargo checks) and reviewer APPROVE on f4266cf. Included in integrate/v1-0-4 via issue-12. ACOME A10 retired the WASAPI output thread on both silent plays. |
| issue-11 | V1.0.4: trim embedded fonts and release binary | feat/issue-11-build-size / ../soundboard-KB-wt/issue-11 | DONE | Tester PASS (154 tests and release build), reviewer APPROVE on 95fe9fd, README 88a4ee3. Included in integrate/v1-0-4. Visible idle, updater disabled: EXE 9,696,768 to 6,453,760 B, private WS 42,618,880 to 42,835,968 B, GPU dedicated/shared steady at 34,050,048/8,196,096 B. |
| issue-12 | V1.0.4: bounded PCM cache and event-driven playback completion | feat/issue-12-pcm-events / ../soundboard-KB-wt/issue-12 | DONE | Tester PASS (166 tests and all Cargo checks), reviewer APPROVE on 00ffcff, README 1c1459e. Included in integrate/v1-0-4. Physical playback probe for this candidate remains unverified. |
| issue-13 | V1.0.4: Windows system tray and working-set trim | feat/issue-13-tray / ../soundboard-KB-wt/issue-13 | DONE | Tester PASS (157 tests and all Cargo checks), reviewer APPROVE on 7b2a863, README e87c34f. Included in integrate/v1-0-4. Developer Windows smoke passed hide/restore/exit, simulated TaskbarCreated and isolated config. Debug private WS 40.12 to 0.57 MiB, GPU engine 0% across three idle samples. |
| `v1.0.4` | Windows idle audio, smaller release build, PCM cache and event-driven completion, and Windows tray | `integrate/v1-0-4` | `DONE` | Combined candidate `82522dd`, docs `8eeefe2`. Tester PASS (171 tests), reviewer APPROVE. Format, check, strict Clippy, build and locked release build passed. Windows EXE 6,478,336 B, VersionInfo 1.0.4.0, visible startup smoke passed. Owner approved local integration. |

Status: `TODO` · `WIP` · `BLOCKED` · `DONE`

## Decisions

| Ref | Decision / Reason |
| --- | --- |
| `init-git` | Initialized Git repository on default branch `main` (`159f2e4`). |
| `phase-6.1-design` | Phase 6.1 UI redesign uses Material 3 Expressive Teal seed palette, `Dark` + `Light` + `System` theme support, and **Top Bar Variant A** (single-row bar + Config popover for Global/Local Silence hotkeys & Export/Import), specified in `C:\Users\ASUS\Documents\figcraft\Soundboard-App.figcraft`. |

## Rules
- Read this ledger before starting or resuming work.
- Claim a unique task before work; parallel tasks use isolated branches/worktrees when editing code.
- Orchestrator is the sole writer; agents report changes and evidence via task ID in handoff reports.
- Update only on claim (`WIP`), blocker (`BLOCKED`), handoff, or completion (`DONE`). Keep entries short and factual.
- Mark `DONE` only when acceptance criteria are met and checks are verified; cite test/commit/PR evidence. Record blockers with next action.
- Keep shared decisions only. No transcripts, duplicate docs, secrets, or verbose logs.
- Archive completed rows when no longer needed; retain durable references in git history or project specs.
