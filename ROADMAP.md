# Development Roadmap — Soundboard (Rust)

A modular desktop soundboard application written in Rust and inspired by `SoundBoard` (.NET/WPF), designed to be lightweight for daily use and straightforward to extend.

**Tech Stack:** `eframe` + `egui` (GUI), `rodio` + `cpal` (audio & routing), `global-hotkey` (global shortcuts), `rfd` (file picker), `serde` + `serde_json` (configuration).

---

## Current Status
- **Phase 0 — Project Initialization (`DONE`)**
  - Git repository (`main`) and Cargo project (`soundboard-kb`, Rust edition 2024) initialized with core dependencies and `eframe` window skeleton.
- **Phase 1 — Core Domain Model & Configuration (`v0.1`, `DONE`)**
  - Domain schemas (`AppConfig`, `Page`, `SoundSlot`, `HotkeyBinding`, `AudioRoutingConfig` with `schema_version`) and atomic `JSON` persistence implemented and unit tested.
- **Phase 2 — Core Audio Engine & Output Selection (`v0.2`, `DONE`)**
  - Command/event-driven `audio` worker thread with `rodio` playback controls and `cpal` output device enumeration/fallback.
- **Phase 3 — Basic Soundboard UI & Grid Management (`v0.3` — Alpha, `DONE`)**
  - Multi-page grid UI, customizable sound buttons, `rfd`/drag-and-drop import, control bar, and automatic `JSON` persistence.
- **Phase 4 — Global/Local Hotkeys & Quick Search (`v0.4`, `DONE`)**
  - Separated Global and Local hotkeys with conflict warnings, `Ctrl+F` / click-only Quick Search, Numpad vs main-digit key distinction, and advanced button behaviors (*Stop other sounds on play*, *Trigger another sound*).
- **Phase 5 — Advanced Audio Routing (`v0.5`, `DONE`)**
  - Multi-output simultaneous playback and `cpal` microphone input passthrough with buffer/latency settings and mute toggle.
- **Phase 5.1 — Modular Refactoring & Maintainability Split (`DONE`)**
- **Phase 6 — Portability, UX Polish & Extensibility (`v0.8` — Beta, `DONE`)**
  - JSON export/import with missing-audio detection & relocation, persisted window size/position/maximized state, and destructive action confirmation prompts.
- **Phase 6.1 — Material 3 Expressive UI Redesign (`DONE`)**
  - Teal Material 3 Expressive UI with `System`/`Dark`/`Light` theme modes, Variant A top bar with `Config ▾` popover, morphed sound pads, and responsive `28dp` modals.
- **Phase 7 — Stability Hardening & `v1.0.0` Release (`DONE`)**
  - Audio hot-unplug/replug and corrupt/missing file resilience verified, manual QA matrix added (`docs/QA_MATRIX.md`), and `v1.0.0` user/build guide published in `README.md`.
- **v1.0.1 — Logo & Brand Asset Integration (`DONE`)**
  - Embedded `assets/soundboard-app.ico` + `VERSIONINFO` (`1.0.1.0`) via zero-dependency `build.rs`, wired `assets/icon-192.png` into `ViewportBuilder::with_icon`, rendered `paint_brand_symbol` in the empty-state card, and updated `README.md` / `DESIGN.md`.
- **v1.0.2 — Output Keep-Alive, Passthrough Fix & Windows GitHub Release (`DONE`)**
  - Implemented Issue #1 configurable output keep-alive, fixed `QA-3.1` mic passthrough resilience, and added `.github/workflows/release.yml` for Windows `x86_64` GitHub Releases (Linux and macOS deferred).
- **v1.0.3 — Performance/Stability Fixes (#2–#9) & Update Checker Popup (`DONE`)**
  - Resolved Issues #2–#9 (Glow hardware acceleration, event-driven UI repaints, cached missing-file state, cached theme styles, audio worker optimizations) and added the background GitHub release update checker with an M3E `Update Available` modal (`src/updater.rs`).
- **v1.0.4 — Audio, Build, and Windows Tray Improvements (`DONE`)**
  - Completed Issues #10–#13: idle output stream suspension, compact bundled fonts and release optimization, bounded PCM caching with event-driven playback completion, and optional Windows system tray controls.

---

## Phase 1 — Core Domain Model & Configuration (`v0.1`, `DONE`)
**Goal:** Establish core data structures and reliable configuration persistence before UI and audio logic grow in complexity.
- [x] Define core domain schemas (`AppConfig`, `Page`, `SoundSlot`, `HotkeyBinding`, `AudioRoutingConfig`) including `schema_version` to support future migrations.
- [x] Implement the `config` module: atomic `JSON` load/save (write to a temporary file, then rename) with safe fallback if the configuration file is missing or corrupted.
- [x] Add unit tests covering serialization/deserialization, default values, and configuration validation.
- **Completion Criteria:** Configuration can be read, modified, and saved consistently without depending on the UI.

---

## Phase 2 — Core Audio Engine & Output Selection (`v0.2`, `DONE`)
**Goal:** Decouple audio playback from the GUI render thread to keep the interface responsive.
- [x] Build the `audio` module around a command/event channel between the UI thread and the audio worker thread.
- [x] Implement core playback controls via `rodio`: **Play**, **Pause/Resume**, per-sound **Stop**, **Loop**, per-sound volume, master volume, and **Silence (Stop All)**.
- [x] Implement single output device enumeration and selection via `cpal`, falling back to the system default device if a saved device is unavailable.
- **Completion Criteria:** Audio files can be played, looped, stopped, and routed to a selected output device stably without blocking the GUI.

---

## Phase 3 — Basic Soundboard UI & Grid Management (`v0.3` — Alpha, `DONE`)
**Goal:** Deliver a functional first version suitable for everyday local soundboard use.
- [x] Multi-tab/page management: add, rename, and remove pages with configurable grid dimensions (`rows × cols`) per page.
- [x] Sound button component: label display, active/playing/loop status indicators, and background color customization.
- [x] Populate and edit sound slots via the `rfd` file picker and direct *drag-and-drop* of audio files onto buttons.
- [x] Top/control bar: **Silence (Stop All)** button, output device selector, and non-intrusive error feedback when an audio file is missing or fails to decode.
- **Completion Criteria:** Users can manage pages and sound buttons, trigger playback from the UI, and have changes automatically persisted to `JSON`.

---

## Phase 4 — Global/Local Hotkeys & Quick Search (`v0.4`, `DONE`)
**Goal:** Trigger sounds rapidly from the keyboard without needing to click on-screen buttons.
- [x] `global-hotkey` integration: separated Global and Local shortcut bindings per sound slot and **Silence (Stop All)**, with distinct Numpad vs main-keyboard key handling.
- [x] Shortcut conflict detection and UI warnings (when a key combination is already claimed by the OS or another application) without crashing.
- [x] Local shortcuts and **Quick Search**: focus search via `Ctrl+F` or clicking the search box to filter sounds, then press `Enter` to play.
- [x] Advanced button behaviors: *Stop other sounds on play* and *Trigger another sound*.
- **Completion Criteria:** Sounds can be triggered from outside the application via global hotkeys or quickly from the keyboard inside the app.

---

## Phase 5 — Advanced Audio Routing (`v0.5`, `DONE`)
**Goal:** Support streaming, voice calls, and virtual audio devices (such as Virtual Audio Cable, OBS, or Discord).
- [x] **Multi-Output Playback**: play a single audio source to more than one output device simultaneously (e.g., personal headphones + Virtual Audio Cable). *(Technical note: separate OS audio streams across devices may experience slight sync drift.)*
- [x] **Input Passthrough**: route microphone input (`cpal` input stream) to selected output device(s) with configurable buffer/latency settings and a mute/toggle control.
- **Completion Criteria:** Soundboard audio and microphone input can be routed simultaneously to multiple or virtual output devices stably.

## Phase 5.1 — Modular Refactoring & Maintainability Split (`DONE`)
**Goal:** Split monolithic `src/audio.rs` and `src/ui.rs` into focused submodules without changing behavior, public APIs, or configuration schemas before Phase 6.
- [x] Split `src/audio.rs` into `src/audio/` (`mod.rs`, `protocol.rs`, `passthrough.rs`, `backend.rs`, `worker.rs`) while re-exporting all existing public `soundboard_kb::audio::*` symbols from `mod.rs`.
- [x] Split `src/ui.rs` into `src/ui/` (`mod.rs`, `controller.rs`, `input.rs`, `views/{mod.rs, top_bar.rs, grid.rs, modals.rs, routing.rs}`) while preserving `soundboard_kb::ui::{HotkeyCaptureTarget, PageSettingsState, SearchMatch, SlotEditorState, SoundboardApp}` and `src/main.rs` entry points.
- [x] Keep `src/model.rs`, `src/config.rs`, `src/hotkey.rs`, `src/lib.rs`, `src/main.rs`, and `tests/*.rs` intact with zero functional or JSON schema changes.
- **Completion Criteria:** All existing unit and integration tests (`cargo test`), `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, and `cargo fmt --check` pass with unchanged public APIs and behavior.

---

## Phase 6 — Portability, UX Polish & Extensibility (`v0.8` — Beta, `DONE`)
**Goal:** Make the application comfortable for long-term use and ready for future features without reworking the core architecture.
- [x] **Export & Import Configuration** (`JSON`) with missing-path detection and relocation options when moving configurations to another machine.
- [x] Persist window size/position/maximized state and provide confirmation prompts for destructive actions (deleting pages, clearing slots, importing configs).
- [x] Maintain clean module boundaries (`model`, `config`, `audio`, `hotkey`, `ui`) so future features—such as audio trim, fade in/out, audio effects, or external triggers—can be added as independent modules.
- **Completion Criteria:** Configurations are portable across machines and the codebase remains cleanly separated by responsibility.

---

## Phase 6.1 — Material 3 Expressive UI Redesign (`DONE`)
**Goal:** Redesign the desktop GUI around Material 3 Expressive (`eframe`/`egui` 0.37) using the approved Figma/FigCraft design system (`Soundboard-App.figcraft`: `01 · Tokens & Components`, `02 · Desktop Workspace`, `03 · Modals & Audio Routing`) before `v1.0.0` hardening.
- [x] **Design Language & Teal M3 Expressive Palette:** Implement an `egui` desktop adaptation using solid tonal `surfaceContainer*` elevation and crisp strokes (zero blur/drop-shadow hacks) driven by a **Teal** seed palette with 36 semantic `M3 Theme` color roles meeting WCAG AA contrast (`>= 4.5:1` text, `>= 3:1` UI).
- [x] **Theme Modes (`Dark` / `Light` / `System`):** Support **Dark**, **Light**, and **System** (OS-following default + runtime theme switcher), persisted via a backward-compatible `#[serde(default)]` field in `AppConfig`.
- [x] **Top Bar Layout — Variant A (Approved):** Build a single-row primary app bar containing `Silence (Stop All)`, `Output Device` selector, `Routing (+N)` button, `Mic: Live/Muted` toggle, thick expressive `Master Volume` slider, `Quick Search (Ctrl+F)` pill input, `Config ▾` popover trigger, and `Theme` selector. House secondary/infrequent controls (**Global Silence Hotkey**, **Local Silence Hotkey** with `Record/Set/Clear`, **Export JSON**, **Import JSON**, and **System/Dark/Light** segmented selector) inside the `Config ▾` popover to keep the `1024×720` top bar uncluttered.
- [x] **Sound Pad Grid & Component Tokens:** Implement corner radius morphing (`20dp` idle -> `12dp` active `Playing`/`Paused`), tonal + stroke + status-badge pairing (never color-only), inline `Pause`/`Resume` & `Stop` pill controls on active pads, separate metadata pill chips (`G:`, `L:`, `LOOP`, `STOP OTHERS`, `MISSING`), and auto-contrast text/chips for custom pad colors.
- [x] **Modals & Responsive Layout:** Style modal/dialog containers (`Edit Sound Slot`, `Page Settings`, `Missing Audio Files`, `Confirmation Dialog`, `Audio Routing & Mic Passthrough`) with `28dp` corner radius, and ensure responsive adaptation down to compact window sizes (`320×240` min).
- **Completion Criteria:** All UI views match the approved Variant A layout and Teal M3 Expressive tokens across Dark, Light, and System themes, `AppConfig` remains backward-compatible, and all Cargo checks (`cargo check --all-targets`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`) pass.

---

## Phase 7 — Stability Hardening & `v1.0.0` Release (`DONE`)
**Goal:** Ensure the application handles real-world error conditions gracefully and is ready for a stable release.
- [x] Runtime resilience: safe handling of audio device hot-unplug/replug, corrupted audio files, and invalid or missing file paths.
- [x] Comprehensive verification: domain/config unit tests, audio state-machine tests, `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check`, and a manual QA matrix across single/multi-output, hotkeys, and passthrough (`docs/QA_MATRIX.md`).
- [x] Produce an optimized release build (`cargo build --release`) and update the user guide in `README.md`.
- **Completion Criteria (`v1.0.0`):** Zero critical/blocker bugs, all Cargo checks passing, and release binaries ready for distribution.

---

## V1.0.2 (`DONE`)
- [x] Implement issue 1 (configurable output keep-alive)
- [x] fix fail QA-3.1 in `docs/QA_MATRIX.md` (mic passthrough resilience; `PENDING` live mic re-test)
- [x] add release on github for windows (`.github/workflows/release.yml`; Linux and macOS release targets deferred to a future release)

## V1.0.3 (`DONE`)
- [x] implement issue #2-#9
- [x] implement popup that show if a new version of soundboard is available

## V1.0.4 (`DONE`)
- [x] Issue #10: suspend unused output streams, release idle Windows WASAPI streams, and reopen them on demand.
- [x] Issue #11: bundle licensed font subsets and optimize the Windows release build.
- [x] Issue #12: cache short decoded PCM clips within fixed memory limits and notify the worker when playback completes.
- [x] Issue #13: add optional Windows minimize-to-tray and close-to-tray behavior with tray actions.
