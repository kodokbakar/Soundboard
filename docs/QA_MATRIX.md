# Manual QA Matrix — Soundboard `v1.0.0`

Use this checklist to verify end-to-end runtime behavior across audio routing, hotkeys, device hot-plugging, file/config resilience, and Material 3 Expressive UI responsiveness before release.

**Status legend:** `PENDING` | `PASS` | `FAIL` | `BLOCKED`

---

## 1. Single-Output & Multi-Output Playback

| ID | Area | Scenario / Steps | Expected Result | Status | Note |
|---|---|---|---|---|---|
| QA-1.1 | Single Output | Select a primary output device in the top bar `Output Device` selector and trigger a pad. | Audio plays cleanly through the selected device; pad transitions to active `Playing` state with inline `Pause`/`Resume` and `Stop` controls. | `DONE` | |
| QA-1.2 | Multi-Output | Open `Routing` (`Audio Routing & Passthrough`), check one or more extra output devices (e.g., headphones + Virtual Audio Cable), and play a pad. | Audio plays simultaneously to the primary output and all checked extra outputs; top bar updates to `Routing (+N)`. | `DONE` | |
| QA-1.3 | Buffer Presets | In `Audio Routing & Passthrough`, switch `Output Buffer Size` across presets `256`, `512`, `1024`, and `2048` frames and play audio. | Audio stream reconfigures cleanly without glitches, hangs, or crashes; preset persists in `config.json`. | `DONE` | |
| QA-1.4 | Volume Controls | Adjust `Master Volume` capsule slider (drag and mouse-wheel 5% steps) and per-slot volume in `Edit Sound Slot`. | Playback gain scales smoothly (`master_volume × slot.volume`) and persists on release/save. | `DONE` | |
| QA-1.5 | Loop & Stop Others | Enable `Loop playback` and `Stop others on play` on a pad, start another pad, then trigger the configured pad. | Existing playing sounds stop immediately; the new pad loops continuously until `Stop` or `Silence` is pressed. | `DONE` | |
| QA-1.6 | Trigger Chaining | Set *Trigger another sound* on Pad A -> Pad B (and test a cycle A -> B -> A). | Triggering Pad A plays Pad B as configured; cyclic chains are guarded against infinite recursion. | `DONE` | |

---

## 2. Global & Local Hotkeys + Quick Search

| ID | Area | Scenario / Steps | Expected Result | Status | Note |
|---|---|---|---|---|---|
| QA-2.1 | Click-to-Record Slot | Open `Edit Sound Slot`, click the Global or Local hotkey field, press a key combo (e.g., `Ctrl+Shift+1`), and save. | Placeholder enters listening state, captures the exact binding, and displays it as a `G:` or `L:` pill chip on the pad. | `DONE` | |
| QA-2.2 | Numpad vs Main Digits | Bind `Numpad1` (or `NumpadMultiply`) to Pad A and `1` (main keyboard) to Pad B; press each. | `Numpad1` triggers only Pad A and `1` triggers only Pad B, both globally and locally. | `DONE` | |
| QA-2.3 | Global & Local Silence | Open `Config` popover, record `Global Silence Hotkey` and `Local Silence Hotkey`, start a looping sound, and test both (with app unfocused and focused). | Global Silence stops all sounds even when another window has focus; Local Silence stops all sounds when Soundboard is focused. | `DONE` | |
| QA-2.4 | OS Conflict Warning | Bind a Global hotkey already claimed by the OS or another app (or duplicate binding). | App displays a non-intrusive hotkey conflict warning without crashing; other hotkeys remain operational. | `DONE` | |
| QA-2.5 | Quick Search | Press `Ctrl+F` (or click `Search (Ctrl+F)`), type a partial label/page/hotkey, navigate with `Up`/`Down`, press `Enter`, then `Esc`. | Results filter live across all pages; `Up`/`Down` moves selection, `Enter` plays the selected sound, and `Esc` closes/clears search. | `DONE` | |

---

## 3. Mic Input Passthrough

| ID | Area | Scenario / Steps | Expected Result | Status | Note |
|---|---|---|---|---|---|
| QA-3.1 | Enable & Mute Toggle | Open `Audio Routing & Passthrough`, enable `Enable Passthrough`, and toggle `Mic: Live` / `Mic: Muted` in both the top bar and Routing modal. | Top bar shows `Mic: Live` when unmuted and `Mic: Muted` when muted; microphone audio stops immediately on mute. | `PENDING` | Fixed non-fatal cpal Xrun handling & fatal stream cleanup (v1.0.2); awaiting manual live-mic re-test. |
| QA-3.2 | Passthrough Volume | Adjust `Passthrough Volume` slider while speaking into the microphone. | Routed mic output level scales smoothly without clipping or restarting the stream unnecessarily. | `PENDING` | |
| QA-3.3 | Output Targets | Test passthrough with no target output devices checked (follows Soundboard outputs) vs explicit target output device(s) selected. | With no explicit targets checked, passthrough follows Soundboard's configured outputs; explicit selection routes mic only to the checked target device(s). | `PENDING` | |
| QA-3.4 | Feedback Caution | Enable live mic passthrough while routing to the primary speakers. | Caution banner appears: *"Caution: Routing live mic to your primary speakers can cause audio feedback."* | `PENDING` | |
| QA-3.5 | Input Buffer Presets | Switch `Input Buffer Size` across `128`, `256`, `512`, `1024`, and `2048` frames. | Passthrough stream reconfigures cleanly and persists the chosen frame size. | `PENDING` | |

---

## 4. Hot-Unplug / Replug Resilience

| ID | Area | Scenario / Steps | Expected Result | Status | Note |
|---|---|---|---|---|---|
| QA-4.1 | Active Primary Unplug | While audio is playing on a USB/removable primary output, unplug the device. | Engine falls back to an available default output device without panicking; UI displays a clear fallback status warning. | `PENDING` | |
| QA-4.2 | Preferred Primary Replug | Plug the previously selected primary output device back in. | Engine detects the restored preferred device and recovers routing automatically (or allows immediate reselection). | `PENDING` | |
| QA-4.3 | Extra Output Unplug/Replug | Unplug and replug a secondary output device during multi-output playback. | Primary output continues uninterrupted; error/warning is surfaced cleanly and extra output recovers on replug. | `PENDING` | |
| QA-4.4 | All Outputs Unplugged | Disconnect/disable all audio output devices, attempt playback, then reconnect an output device. | App reports a clean error state without panicking or freezing the UI, and resumes normal playback once an output returns. | `PENDING` | |
| QA-4.5 | Active Mic Unplug/Replug | With Mic Passthrough enabled and live, unplug the active input device, then plug it back in. | Passthrough handles stream loss gracefully with status feedback and recovers when the input device is reconnected. | `PENDING` | |

---

## 5. File, Path & Config Resilience

| ID | Area | Scenario / Steps | Expected Result | Status | Note |
|---|---|---|---|---|---|
| QA-5.1 | Corrupt Audio File | Assign a non-audio or corrupted `.wav`/`.mp3` file to a pad and trigger it. | Pad fails gracefully with an informative error banner; other pads and the audio worker continue working. | `PENDING` | |
| QA-5.2 | 0-Byte Audio File | Assign an empty (0-byte) audio file to a pad and trigger it. | Decode fails safely with a non-intrusive error message; no panic or stuck `Playing` indicator. | `PENDING` | |
| QA-5.3 | Missing File & Relink | Move/delete a referenced audio file, open `Missing Audio Files`, and test both `Locate Folder...` (batch) and `Relink...` (per-slot). | Pad displays `MISSING` chip; `Locate Folder...` batch-relocates matching files and `Relink...` updates the individual slot path. | `PENDING` | |
| QA-5.4 | Directory Path Drop/Entry | Drag-and-drop a folder onto a pad or enter a directory path in `Edit Sound Slot`. | Rejected cleanly without assigning a directory as playable audio or crashing `rodio`. | `PENDING` | |
| QA-5.5 | Corrupt `config.json` | Write invalid JSON into `config.json` and launch the app. | App falls back safely to default configuration with a startup warning banner instead of crashing. | `PENDING` | |
| QA-5.6 | Export & Import Config | Export config via `Config` -> `Export JSON`, then import via `Import JSON` testing both keeping current audio routing and replacing it. | `Confirm Import Configuration` modal appears; choosing keep-audio preserves local `AudioRoutingConfig` while loading pages/slots. | `PENDING` | |

---

## 6. UI, Themes & Responsive Layout

| ID | Area | Scenario / Steps | Expected Result | Status | Note |
|---|---|---|---|---|---|
| QA-6.1 | Theme Switching | Switch between `System`, `Dark`, and `Light` in the top bar and `Config` popover, then restart the app. | All surfaces, strokes, pills, and text update immediately with WCAG AA contrast; selected theme persists across restart. | `DONE` | |
| QA-6.2 | Default Viewport (`1024×720`) | Launch with fresh config at `1024×720`. | Top bar fits cleanly on a single row; `4×3` grid pads, status badges, and page tabs are aligned without clipping. | `DONE` | |
| QA-6.3 | Compact Viewport (`320×240`) | Resize window down to minimum `320×240`. | Controls wrap/scroll cleanly without overlapping or becoming unreachable; no egui layout panics. | `DONE` | |
| QA-6.4 | Modal Chrome & Close | Open `Edit Sound Slot`, `Page Settings`, `Missing Audio Files`, `Confirm`, and `Audio Routing & Passthrough`. | Fixed-width `28dp`-rounded modals render cleanly with scrollable content on short viewports; `Edit Sound Slot` and `Audio Routing & Passthrough` include the pinned `40×40` `X` header close button, and `Page Settings`, `Missing Audio Files`, and `Confirm` close cleanly via their action/cancel controls. | `DONE` | |
