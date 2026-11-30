# Soundboard (`soundboard-kb`)

A fast, lightweight desktop soundboard application written in Rust (`v1.0.0`), featuring a Material 3 Expressive UI, multi-output audio routing, microphone input passthrough, OS-wide global hotkeys, and portable JSON configuration.

## Tech Stack

- **Language:** Rust (edition 2024)
- **Window & GUI:** `eframe` 0.37 + `egui` 0.37 (Material 3 Expressive Teal theme)
- **Audio Engine & Routing:** `rodio` 0.23 + `cpal` 0.18
- **Global Shortcuts:** `global-hotkey` 0.10
- **Native File Picker:** `rfd` 0.18
- **Configuration:** `serde` 1.0 + `serde_json` 1.0

---

## Key Features

- **Multi-Page Soundboard Grid:** Organize sounds across multiple pages (default `4×3` grid — 3 rows × 4 columns — configurable from `1×1` up to `12×12` per page). Assign audio via native file picker or direct drag-and-drop onto any pad.
- **Per-Pad Customization & Chaining:** Custom pad colors with automatic WCAG-aware text/chip contrast, per-slot volume, loop toggle, *Stop others on play*, and *Trigger another sound* chaining (with cycle/loop protection).
- **Live Playback Controls:** Top-bar `Silence` (Stop All) button, inline per-pad `Pause`/`Resume` and `Stop` controls on active pads, and a `Master Volume` capsule slider supporting `5%` mouse-wheel increments.
- **Global & Local Hotkeys:** Separate OS-wide **Global** hotkeys and in-app **Local** hotkeys for both individual slots (click-to-record in `Edit Sound Slot`) and Silence (inside the `Config` popover). Distinguishes `Numpad0`–`Numpad9` and numpad operators (`NumpadMultiply`, `NumpadAdd`, `NumpadSubtract`, `NumpadDivide`, `NumpadDecimal`, `NumpadEnter`) from main-keyboard keys, with non-crashing conflict warnings.
- **Quick Search (`Ctrl+F`):** Filter sounds instantaneously by slot label, page name, or hotkey, and navigate/trigger with `Up` / `Down` / `Enter` / `Esc`.
- **Multi-Output & Mic Input Passthrough (`Routing`):** Play soundboard audio simultaneously to a primary output device and extra output devices (e.g., headphones + Virtual Audio Cable). Configure output/input buffer sizes (`64..=8192` frames, with presets), route microphone input (`Mic: Live` / `Mic: Muted`) to follow primary or explicit output targets, see feedback caution warnings when routing live mic to primary speakers, and recover automatically from device hot-unplug/replug events.
- **Portability & Themes:** Switch between `System`, `Dark`, and `Light` Material 3 Expressive themes (`DESIGN.md`). Export and import `JSON` configurations with missing-audio detection, batch folder relocation (`Locate Folder...`), and per-slot relinking (`Relink...`), backed by atomic config writes and confirmation dialogs for destructive actions.

---

## Build & Run

### Prerequisites

- **Rust toolchain** supporting **Edition 2024** (install via [rustup](https://rustup.rs/)).
- **Platform audio & windowing dependencies:**
  - **Windows:** WASAPI and Win32 windowing are built-in.
  - **Linux:** ALSA, X11/Wayland, and OpenGL/GTK development libraries (e.g., `libasound2-dev`, `libx11-dev`, `libxi-dev`, `libgl-dev`, `libgtk-3-dev` on Debian/Ubuntu).
  - **macOS:** CoreAudio and Cocoa frameworks (included with Xcode Command Line Tools).

### Commands

```sh
# Run in development mode
cargo run

# Build optimized release binary
cargo build --release
# Output: target/release/soundboard-kb (Linux/macOS) or target/release/soundboard-kb.exe (Windows)

# Run the full test suite
cargo test
```

---

## Configuration Storage

Configuration is saved automatically using atomic writes (temporary file + sync + rename) to:

- **Windows:** `%APPDATA%\soundboard-kb\config.json` (fallback: `%USERPROFILE%\AppData\Roaming\soundboard-kb\config.json`)
- **macOS:** `~/Library/Application Support/soundboard-kb/config.json`
- **Linux:** `$XDG_CONFIG_HOME/soundboard-kb/config.json` (fallback: `~/.config/soundboard-kb/config.json`)

---

## Troubleshooting

- **Missing or Corrupt Audio Files:** Missing files show a `MISSING` chip on the pad and can be resolved via `Missing Audio Files` (`Locate Folder...` for batch folder relocation or `Relink...` per slot). Corrupt, 0-byte, or directory paths report a non-intrusive error banner without crashing the audio engine.
- **Hotkey Conflicts:** If a global hotkey is already claimed by the OS or another application, Soundboard displays a warning while keeping the rest of the app functional. Use Local hotkeys for in-app-only shortcuts.
- **Virtual Audio Cable Clock Drift:** When routing simultaneously to multiple physical/virtual output devices, separate OS audio streams may experience minor clock drift over long playback durations. Adjust buffer frame presets in `Audio Routing & Passthrough` if needed.

---

## Documentation

- [Development Roadmap](ROADMAP.md)
- [UI Design Specification](DESIGN.md)
- [Manual QA Matrix](docs/QA_MATRIX.md)
