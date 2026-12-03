# Changelog

All notable changes to `soundboard-kb` (`Soundboard`) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Pre-`1.0.0` entries are labeled by their `ROADMAP.md` phase and milestone designations rather than retroactive Cargo package versions (`Cargo.toml` remained `0.1.0` until `1.0.0`).

## [Unreleased]

## [1.0.4]

Issues #10–#13: audio stream lifecycle and playback caching, release size reduction, and optional Windows system tray behavior (`Cargo.toml` bumped to `1.0.4`, embedding `1.0.4.0` in `soundboard-kb.exe`).

### Added
- `src/ui/windows_tray.rs`: optional **Minimize to tray** and **Close to tray** settings, with **Show / Hide**, **Silence All**, and **Exit** actions. Hidden global hotkeys and audio playback remain active.
- `src/audio/backend/pcm_cache.rs`: a bounded LRU cache for short decoded clips, limited to 4 MiB of samples per clip and 24 MiB total, with file metadata invalidation and streaming for larger clips.
- `src/audio/worker.rs`: event-driven playback completion notifications in place of 50 ms active-player polling.

### Changed
- `src/audio/backend.rs`: suspend idle output streams and reopen Windows WASAPI streams on demand, preserving keep-alive and active passthrough behavior.
- `Cargo.toml`: replace the default font bundle with licensed compact subsets and optimize release profiles. The Windows release archive includes font license notices.

### Documentation
- `README.md` and `ROADMAP.md`: document V1.0.4 audio behavior, bundled fonts, tray settings, and verified build measurements.

### Testing
- Passed 171 tests, `cargo check --all-targets`, strict Clippy, formatting, build, and locked release build on the integrated V1.0.4 candidate.

## [1.0.3] - 2026-12-02

Performance & Stability Hardening (Issues #2–#9) and Startup Update Checker Popup (`Cargo.toml` bumped from `1.0.2` to `1.0.3`).

### Added
- `src/updater.rs`: zero-new-crate background GitHub release checker (`WinHTTP` on Windows, `curl` on Unix/macOS) with strict semver comparison, `https://github.com/kodokbakar/Soundboard/` URL validation, `ShellExecuteW` / `open` / `xdg-open` browser launch, and non-blocking `mpsc` wake integration.
- `Update Available` modal (`src/ui/views/modals.rs`): M3E `28px` modal displaying current vs. latest version, scrollable release notes, and `Open Release`, `Skip This Version`, and `Later` actions, plus a `Check updates on startup` toggle in the `Config ▾` popover (`AppConfig::check_updates_on_startup`, `AppConfig::skipped_update_version`).
- Issues #2–#9: Glow renderer selection, event-driven UI repaints with zero idle polling, cached missing-audio slot IDs, cached M3 theme styles, and audio worker performance improvements.

### Changed
- `Cargo.toml` & `Cargo.lock`: bumped package version to `1.0.3` (embedding `1.0.3.0` `VersionInfo` in `soundboard-kb.exe`) and enabled `Win32_Networking_WinHttp`, `Win32_UI_Shell`, and `Win32_UI_WindowsAndMessaging` features on `windows`.

### Documentation
- `ROADMAP.md`, `CHANGELOG.md`, and `DESIGN.md` (§2.5 `Update Available` modal).

### Testing
- Added unit and integration tests for `updater`, update config persistence/validation, background poll/skip/offline controller behavior, and `1024×720` / `320×240` headless `Update Available` modal rendering.

---

## [1.0.2] - 2026-12-02

Output Keep-Alive, Mic Passthrough Resilience & Windows GitHub Release (`Cargo.toml` bumped from `1.0.1` to `1.0.2`).

### Added
- Issue #1 configurable output keep-alive (`AudioRoutingConfig::keep_alive`, `KeepAliveSource`, `Keep Output Awake` switch in `Audio Routing & Passthrough`, plus pinned `Close` footer height clamp for `720p`/`240p`).
- `.github/workflows/release.yml`: automated Windows `x86_64` GitHub Release workflow triggered on `v*` tags and `workflow_dispatch` (Linux and macOS release targets deferred to a future release).

### Fixed
- `QA-3.1` mic passthrough resilience: `classify_input_stream_error` ignoring non-fatal `cpal::ErrorKind::Xrun`, `DeviceChanged`, and `RealtimeDenied` notifications, clean backend passthrough teardown on fatal async stream errors, and UI repaint scheduling while `passthrough_active` is true.

### Changed
- `Cargo.toml` & `Cargo.lock`: bumped package version to `1.0.2` (embedding `1.0.2.0` `VersionInfo` in `soundboard-kb.exe`).

### Documentation
- `ROADMAP.md`, `README.md`, and `docs/QA_MATRIX.md` (`QA-3.1` set to `PENDING` live mic re-test).

### Testing
- Added regression coverage for Issue #1 keep-alive and `QA-3.1` passthrough/mute behavior (suite total: 127 tests).

---

## [1.0.1] - 2026-12-01

Logo & Brand Asset Integration (`Cargo.toml` bumped from `1.0.0` to `1.0.1`).

### Added
- `build.rs`: zero-dependency Windows resource embedding script using `rc.exe` (via `PATH` or Windows Kits 10) to embed `assets/soundboard-app.ico` and `VERSIONINFO` (`1.0.1.0`, `ProductName: Soundboard`, `OriginalFilename: soundboard-kb.exe`) on Windows targets.
- `src/ui/mod.rs`: application window icon loaded from `assets/icon-192.png` via `eframe::icon_data::from_png_bytes` and wired into `ViewportBuilder::with_icon`.
- `src/ui/icons.rs` & `src/ui/views/grid.rs`: `paint_brand_symbol` rendered inside the `"No pages yet"` empty-state card.

### Changed
- `Cargo.toml` & `Cargo.lock`: bumped package version to `1.0.1`.
- `src/ui/views/top_bar.rs`: removed the top bar brand badge (`87c1959`) to keep the Variant A top bar uncluttered.

### Documentation
- `README.md`: added the `assets/soundboard-banner.png` banner and updated feature summaries and project layout (`assets/`, `build.rs`).
- `DESIGN.md` & `ROADMAP.md`: recorded `v1.0.1` brand asset integration details.
- `docs/QA_MATRIX.md`: updated verified QA test case statuses.

### Testing
- `tests/ui_controller_edge_cases.rs`: added branding/icon and top-bar regression coverage (suite total: 118 tests).

---

## [1.0.0] - 2026-12-01

Phase 7 — Stability Hardening & `v1.0.0` Release (`Cargo.toml` bumped from `0.1.0` to `1.0.0`).

### Added
- `docs/QA_MATRIX.md`: manual QA matrix covering single/multi-output playback, global/local hotkeys, Quick Search, mic input passthrough, hot-unplug/replug resilience, file/path/config resilience, and M3E UI/theme responsiveness.

### Changed
- `Cargo.toml` & `Cargo.lock`: bumped package version to `1.0.0`.
- `src/audio/backend.rs` & `src/audio/worker.rs`: hardened audio device hot-unplug/replug recovery (automatic fallback when primary output is disconnected, recovery when preferred primary or extra outputs return, and graceful handling when all outputs or active mic input disconnect).
- `src/ui/controller.rs` & `src/ui/views/grid.rs`: hardened handling for corrupt, 0-byte, missing, or directory audio paths so decode/drop errors surface cleanly without panicking or leaving pads stuck in `Playing`.

### Documentation
- `README.md`: published the `v1.0.0` user guide, OS-specific prerequisites and config paths, build/test commands, and troubleshooting section.
- `ROADMAP.md`: marked Phase 7 as `DONE`.

### Testing
- `tests/audio_engine_edge_cases.rs`, `tests/domain_config_edge_cases.rs`, and `tests/ui_controller_edge_cases.rs`: added hardening regression tests for device unplug/replug, corrupt/0-byte audio files, and directory path rejection (suite total: 116 tests; verified with `cargo build --release`).

---

## [Phase 6.1] - 2026-11-30

Material 3 Expressive UI Redesign (`Variant A`).

### Added
- `src/ui/theme.rs`: Material 3 Expressive Teal seed palette with semantic `M3Palette` color roles (`DARK_PALETTE` / `LIGHT_PALETTE`), flat tonal `surface_container*` layering with `1px` `outline_variant` borders (`Shadow::NONE`), WCAG AA contrast, and `ThemeMode` (`System`, `Dark`, and `Light`).
- `src/ui/icons.rs`: custom `egui::Painter` icon primitives and Lucide-inspired vector icons.
- `DESIGN.md`: Material 3 Expressive design system specification documenting tokens, Variant A workspace anatomy, pad states, and modal geometry.

### Changed
- `src/ui/views/top_bar.rs`: implemented Variant A single-row floating top bar (`Silence`, `Out:` device selector, `Routing (+N)`, `Mic: Live`/`Mic: Muted` toggle, capsule `Master Volume` slider, `Search (Ctrl+F)` pill, `Config` popover housing Global/Local Silence hotkeys and JSON Export/Import, and `Theme` selector).
- `src/ui/views/grid.rs`: deterministic reactive pad grid (`1024×720` default window, `320×240` minimum) with corner radius morphing (`20px` idle to `12px` active `Playing`/`Paused`), inline `Pause`/`Resume` and `Stop` pill controls, separate metadata pill chips (`G:`, `L:`, `LOOP`, `STOP OTHERS`, `MISSING`), pad edit button, and auto-contrast text/chips for custom pad colors.
- `src/ui/views/modals.rs` & `src/ui/views/routing.rs`: `28px`-rounded modals (`Edit Sound Slot`, `Page Settings`, `Missing Audio Files`, `Confirmation`, and `Audio Routing & Passthrough`) with fixed locked widths, scrollable content on short viewports, `40×40` `X` close buttons on `Edit Sound Slot` and `Audio Routing & Passthrough`, and click-to-record hotkey fields.
- `src/model.rs` & `src/ui/mod.rs`: persisted theme preference via backward-compatible `#[serde(default)]` field in `AppConfig` and configured `build_native_options` (`1024×720` default, `320×240` min).

### Testing
- `tests/ui_controller_edge_cases.rs`: added Phase 6.1 edge-case and regression tests for Variant A layout, `1024×720` / `320×240` responsiveness, click-to-record hotkeys, inline pad controls, and fixed modal widths (suite total: 110 tests).

---

## [v0.8 / Phase 6] - 2026-11-29

Portability, UX Polish & Extensibility (`Beta`).

### Added
- `src/config.rs`: JSON configuration export and import with missing-audio path detection (`MissingAudioSlot`), batch folder relocation (`Locate Folder...`), and per-slot relinking (`Relink...`).
- `src/model.rs` & `src/main.rs`: `WindowGeometry` persistence (window width, height, position, and maximized state) with bounds validation (`MIN_WINDOW_WIDTH`/`MIN_WINDOW_HEIGHT` to `MAX_WINDOW_DIM`/`MAX_WINDOW_COORD`).
- `src/ui/mod.rs` & `src/ui/views/modals.rs`: `PendingConfirmation` modal prompts for destructive actions (`DeletePage`, `ClearSlot`, `ImportConfig` with option to keep current `AudioRoutingConfig` or replace it) and `Missing Audio Files` dialog.

### Testing
- `tests/domain_config_edge_cases.rs` & `tests/ui_controller_edge_cases.rs`: added edge-case tests for config export/import, missing-audio relocation, window geometry persistence, and destructive confirmations (suite total: 93 tests).

---

## [Phase 5.1] - 2026-11-29

Modular Refactoring & Maintainability Split.

### Refactored
- Split monolithic `src/audio.rs` into `src/audio/` (`mod.rs`, `protocol.rs`, `passthrough.rs`, `backend.rs`, `worker.rs`), re-exporting all public `soundboard_kb::audio::*` symbols from `src/audio/mod.rs`.
- Split monolithic `src/ui.rs` into `src/ui/` (`mod.rs`, `controller.rs`, `input.rs`, `views/mod.rs`, `views/top_bar.rs`, `views/grid.rs`, `views/modals.rs`, `views/routing.rs`), preserving all public `soundboard_kb::ui::*` types and `src/main.rs` entry points with zero functional or JSON schema changes.

### Testing
- Verified all 81 existing unit and integration tests, `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, and `cargo fmt --check` pass unchanged.

---

## [v0.5 / Phase 5] - 2026-11-29

Advanced Audio Routing & Numpad Hotkey Distinction.

### Added
- `src/audio.rs` & `src/model.rs`: simultaneous **Multi-Output Playback** across a primary output device and configurable extra output devices, with configurable `Output Buffer Size` presets (`256`, `512`, `1024`, `2048` frames) and primary-device deduplication.
- `src/audio.rs` & `src/ui.rs`: **Mic Input Passthrough** via `cpal` input stream routed to Soundboard outputs or explicit target output devices, with configurable `Input Buffer Size` presets (`128`, `256`, `512`, `1024`, `2048` frames), `Passthrough Volume`, `Mic: Live`/`Mic: Muted` toggle, and speaker feedback caution banner.

### Fixed
- `src/hotkey.rs` & `src/ui.rs`: distinguished Numpad keys (e.g., `Numpad1`, `NumpadMultiply`) from main-keyboard keys (e.g., `1`) in hotkey capture, parsing, and global/local matching (`0740e4d`).

### Testing
- `tests/audio_engine_edge_cases.rs`, `tests/domain_config_edge_cases.rs`, `tests/hotkey_edge_cases.rs`, and `tests/ui_controller_edge_cases.rs`: added tests for multi-output completion, primary deduplication, passthrough routing, and numpad vs main-digit hotkey distinction (suite total: 81 tests).

---

## [v0.4 / Phase 4] - 2026-11-29

Global/Local Hotkeys & Quick Search.

### Added
- `src/hotkey.rs`: `global-hotkey` integration with `HotkeyRegistry`, OS-wide global shortcuts, in-app local shortcuts, and non-fatal conflict warnings when a key combination is already claimed.
- `src/ui.rs`: **Quick Search** (`Ctrl+F` or clicking the search box) filtering across pages, labels, and hotkeys with `Up`/`Down`/`Enter`/`Esc` keyboard navigation.
- `src/model.rs` & `src/ui.rs`: separated Global and Local hotkey bindings per `SoundSlot` and for **Silence (Stop All)**, plus advanced button behaviors (*Stop other sounds on play* and *Trigger another sound* with cycle protection).

### Fixed
- `src/hotkey.rs` & `src/ui.rs`: separated global/local hotkey handling, restricted Quick Search activation to `Ctrl+F` or clicking the search box, guarded focused `TextEdit` inputs from local shortcuts, and fixed special-key capture (`Backspace`, `Insert`, `Delete`, `Numpad`) (`a0ad580`, `39bec85`, `7c3372d`).

### Testing
- `tests/hotkey_edge_cases.rs`, `tests/domain_config_edge_cases.rs`, and `tests/ui_controller_edge_cases.rs`: added hotkey parsing, conflict, IME/TextEdit guard, and Quick Search tests (suite total: 65 tests after UX fixes).

---

## [v0.3 / Phase 3] - 2026-11-29

Basic Soundboard UI & Grid Management (`Alpha`).

### Added
- `src/ui.rs` & `src/model.rs`: multi-page tab management (add, rename, remove pages) with configurable `rows × cols` grid dimensions per page.
- `src/ui.rs`: customizable sound pad buttons with label display, active/playing/loop indicators, background color customization, `rfd` file picker, drag-and-drop audio assignment, `Silence (Stop All)` control bar, output device selector, non-intrusive decode/missing-file error feedback, and automatic `JSON` persistence.

### Testing
- `tests/ui_controller_edge_cases.rs`: added UI controller and grid management tests including legacy unpositioned slot assignment and closing `SlotEditorState` on page removal (suite total: 45 tests).

---

## [v0.2 / Phase 2] - 2026-11-29

Core Audio Engine & Output Selection.

### Added
- `src/audio.rs`: command/event-driven audio worker thread decoupled from the GUI render thread, using `rodio` for **Play**, **Pause/Resume**, per-sound **Stop**, **Loop**, per-sound volume, master volume, and **Silence (Stop All)**.
- `src/audio.rs`: `cpal` output device enumeration and selection with automatic fallback to the system default device when a saved device is unavailable.

### Testing
- `tests/audio_engine_edge_cases.rs`: added audio engine state-machine and edge-case integration tests (suite total: 33 tests).

---

## [v0.1 / Phase 1] - 2026-11-29

Core Domain Model & Configuration.

### Added
- `src/model.rs`: core domain schemas (`AppConfig`, `Page`, `SoundSlot`, `HotkeyBinding`, `AudioRoutingConfig`) with `schema_version` and validation helpers.
- `src/config.rs`: atomic `JSON` configuration load/save (temporary file + sync + rename) with safe fallback to defaults on missing or corrupted files.

### Testing
- `tests/domain_config_edge_cases.rs` & unit tests: added serialization/deserialization, default value, and config validation tests (suite total: 21 tests).

---

## [Phase 0] - 2026-11-29

Project Initialization.

### Added
- Initialized Git repository (`159f2e4`) and Rust Cargo crate `soundboard-kb` (`0.1.0`, Rust edition 2024) in `842128f` with `.gitignore`, `Cargo.toml`, `Cargo.lock`, core dependencies (`cpal`, `eframe`, `egui`, `global-hotkey`, `rfd`, `rodio`, `serde`, `serde_json`), and minimal `src/main.rs` entrypoint.
