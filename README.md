# Soundboard
![Soundboard Banner](assets/soundboard-banner.png)

Desktop soundboard application in Rust (`eframe`/`egui`, `rodio`, `cpal`) with multi-output routing, microphone passthrough, global/local hotkeys, and JSON-backed configuration.

## Features

- **Multi-page pad grid** — Configurable grids (`1×1` to `12×12`, default `4×3`) with drag-and-drop audio assignment, custom colors, per-slot volume, loop, *Stop others*, and chained triggers.
- **Playback controls** — Master volume with scroll-wheel increments, per-pad pause/resume/stop, and global/local **Silence** (stop all).
- **Global & local hotkeys** — OS-wide and in-app bindings with numpad key distinction (`Numpad1` vs `1`) and non-fatal conflict warnings.
- **Quick Search (`Ctrl+F`)** — Instant filtering across pages, labels, and hotkeys with keyboard navigation (`Up`/`Down`/`Enter`/`Esc`).
- **Audio routing & mic passthrough** — Simultaneous primary + extra output devices, configurable buffer sizes, live/muted mic passthrough, and automatic recovery on device unplug/replug.
- **Portability & themes** — `System`, `Dark`, and `Light` themes, JSON export/import, and batch/per-slot relinking for missing audio files.
- **Bundled fonts** — Compact font subsets are embedded for proportional text, monospace hotkeys, and common symbols and emoji. The Windows release ZIP includes the font license notices.

## Audio Playback Behavior

When keep-alive is off and playback and mic passthrough are idle, unused output streams are suspended. On Windows, Soundboard releases the idle WASAPI stream and reopens it when playback resumes. Keep-alive keeps output active.

Short clips are decoded once and reused from a cache capped at 24 MiB, with a 4 MiB decoded-sample limit per clip. Larger clips stream normally. Cached clips are refreshed when the file size or modification time changes. Playback sources signal completion to the audio worker, avoiding periodic polling of active players.

## Getting Started

### Prebuilt Releases

Prebuilt Windows (`x86_64`) `.zip` archives and `.sha256` checksums are available on [GitHub Releases](https://github.com/kodokbakar/Soundboard/releases). Linux and macOS release builds are planned for a future release.

### Prerequisites

- **Rust** (Edition 2024, via [rustup](https://rustup.rs/))
- **Windows:** No extra system packages required (WASAPI/Win32).
- **Linux:** ALSA, X11/Wayland, OpenGL, and GTK3 dev libraries (e.g., `libasound2-dev libx11-dev libxi-dev libgl-dev libgtk-3-dev` on Debian/Ubuntu).
- **macOS:** Xcode Command Line Tools (CoreAudio/Cocoa).

### Commands

```sh
cargo run                  # Run in debug mode
cargo build --release      # Build release binary (target/release/soundboard-kb)
cargo test                 # Run unit and integration tests
cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

### Release Size and Memory

The v1.0.3 Windows executable was 9,696,768 bytes. The standalone issue #11 build measured 6,453,760 bytes. After integrating issues #10–#13, the Windows executable reported version `1.0.4.0` and measured 6,478,336 bytes, 33.19% smaller than v1.0.3. The standalone #11 measurement excludes the audio and tray changes.

In a visible idle-window comparison with startup update checks disabled, isolated configuration, a 12-second warm-up, and three consistent samples, private working set measured 42,618,880 bytes for v1.0.3 and 42,758,144 bytes for the integrated v1.0.4 candidate. Dedicated GPU memory remained 34,050,048 bytes and shared GPU memory remained 8,196,096 bytes. These measurements showed no idle memory reduction in that test.

## Project Layout

```text
assets/            # Brand logos, banner, and app icons (.ico, .png, .svg)
build.rs           # Windows .exe icon and VERSIONINFO resource embedding
src/
├── main.rs        # Application entry point
├── model.rs       # Domain models, validation, and config schema
├── config.rs      # Atomic JSON persistence and import/export
├── hotkey.rs      # Global/local hotkey parsing and key mapping
├── audio/         # Playback worker, device backend, and mic passthrough
└── ui/            # egui controller, M3 theme, input handling, and views
```

## Configuration

Settings are saved automatically via atomic file replacement (`temp` + `sync` + `rename`) to:

| OS | Path |
| --- | --- |
| Windows | `%APPDATA%\soundboard-kb\config.json` |
| macOS | `~/Library/Application Support/soundboard-kb/config.json` |
| Linux | `$XDG_CONFIG_HOME/soundboard-kb/config.json` (fallback: `~/.config/soundboard-kb/config.json`) |

### Windows System Tray

Open **Config ▾** and enable **Minimize to tray** and/or **Close to tray** to keep Soundboard running when the window is minimized or closed. Both options are off by default. Use the tray menu to choose **Show / Hide**, **Silence All**, or **Exit**. Global hotkeys and audio playback remain available while the window is hidden.

## Troubleshooting

- **Missing or invalid audio files:** Missing files show a `MISSING` badge and can be restored from **Missing Audio Files** (`Locate Folder...` or `Relink...`). Corrupt or 0-byte files surface a warning without crashing the audio engine.
- **Global hotkey conflicts:** If a shortcut is already claimed by the OS or another app, Soundboard warns on registration while keeping other hotkeys active; use Local hotkeys for app-focused bindings.
- **Multi-output clock drift:** When mirroring audio across separate physical/virtual devices (e.g., speakers + Virtual Audio Cable), long sessions may drift slightly; adjust buffer presets in **Audio Routing & Passthrough** if needed.

## Documentation

- [Roadmap](ROADMAP.md)
- [UI Design Spec](DESIGN.md)
- [Manual QA Matrix](docs/QA_MATRIX.md)

## Acknowledgments

Heavily inspired by [micahmo/SoundBoard](https://github.com/micahmo/SoundBoard) by micahmo
