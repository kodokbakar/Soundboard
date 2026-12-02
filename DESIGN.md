# Soundboard (`soundboard-kb`) — Material 3 Expressive Design System

**Status:** Phase 6.1 Implementation Record (`feat/phase6-1-m3e-redesign`, Round 11)  
**Target:** Desktop Rust Application (`eframe` / `egui` `0.37`) · **Reference Layout:** `Soundboard-App.figcraft` (Variant A)

---

## 1. Design Philosophy & Material 3 Expressive Grounding

Soundboard's Phase 6.1 interface synthesizes **Material Design 3 (M3)** and the **Material 3 Expressive (M3E, May 2025)** design system with desktop audio-performance ergonomics.

### 1.1 Official Grounding & Research Basis

- **Material Design 3** (`https://m3.material.io/`) — Core semantic color roles, tonal surface elevation, 10-step shape scale, type roles, and state layers.
- **Material 3 Design Kit** (`https://www.figma.com/community/file/1035203688168086460/material-3-design-kit`) — Canonical component anatomy, containment, and surface-container layering.
- **Google Design Research — *Expressive Material Design*** (`https://design.google/library/expressive-material-design-google-research`) — Backed by 46 research studies with 18,000+ participants, showing that expressive hierarchy (combining containment, size, shape, color, typography, motion, and component flexibility) helps users locate key UI elements up to **4× faster** while improving perceived clarity and usability.
- **Jetpack Compose Material 3** (`https://developer.android.com/develop/ui/compose/designsystems/material3`) — Canonical token naming (`SurfaceContainer*`, `CornerLargeIncreased`, `Emphasized` type scale, and `MotionScheme` spring physics).

### 1.2 Core Design Pipeline

Every screen and component in Soundboard follows the M3 design pipeline:

```text
User Goal
  -> Information Architecture
  -> Visual Hierarchy
  -> Adaptive Layout
  -> Semantic Tokens
  -> Components & Containment
  -> States (Idle / Hover / Active / Paused / Missing / Error)
  -> Interaction (Pointer, Keyboard, Hotkeys, Drag-and-Drop)
  -> Motion (Immediate / Responsive Transitions)
  -> Accessibility (WCAG AA Contrast & Multi-Modal Redundancy)
  -> Visual Expression (Live Audio Emphasis)
```

### 1.3 Restraint & Signal-to-Noise Rule

> **"If everything is expressive, nothing is emphasized."**

Soundboard is a live audio performance tool. Expressive weight is concentrated on **live performance triggers and active audio state**:
- **High Emphasis:** Sound Pads (`20px` idle -> `12px` active morph, high-contrast `primary_container` / `tertiary_container` / custom pad colors), `Silence` (`error_container`), `Mic: Live` / `Mic: Muted`, and `Master Volume`.
- **Calm / Utilitarian:** Secondary configuration popovers (`Config`, `Out:`), `Audio Routing & Passthrough`, `Page Settings`, `Edit Sound Slot`, `Missing Audio Files`, and confirmation dialogs use neutral `surface_container*` layers, `1px` `outline_variant` borders, and compact `TYPE_LABEL_SM` pills.

### 1.4 Canonical M3 / M3E Guidance vs. Desktop `eframe`/`egui` 0.37 Adaptations

| Dimension | Canonical M3 / M3E (Mobile / Compose) | Soundboard Desktop (`eframe`/`egui` 0.37) Adaptation |
|---|---|---|
| **Elevation & Depth** | Tonal surface steps + optional ambient/key shadows (`Level 0–5`) | **Flat tonal layering** (`surface` -> `surface_container_lowest..highest`) + crisp `1px` `outline_variant` borders with `Shadow::NONE` on windows and popovers (`src/ui/theme.rs`). |
| **Touch vs. Pointer Targets** | Minimum `48x48dp` touch targets | Compact desktop pointer targets: `34px` Top App Bar pills, `32px` Page Tabs, `28px` modal/popover pills, `24px` pad footer controls, `8px` spacing between adjacent hit targets. |
| **Custom Primitives** | Built-in `MotionScheme`, `MaterialShapes`, CSS/Compose rounded pills | Custom `egui::Painter` widgets (`icon_text_pill_button_sized`, `m3_capsule_slider`, `m3_switch`, `layout_pad_chip` / `paint_pad_chip_at`, `draw_dashed_rounded_rect`) for exact pixel geometry. |
| **Typeface** | Google Sans / Roboto (Brand + Plain) with optical size & tracking | `egui` default proportional & monospace fonts mapped to explicit pixel sizes (`TYPE_*`) and bold emphasis (`RichText::strong()`). |

---

## 2. Information Architecture & Screen Anatomy (Variant A)

Default startup window geometry is **`1024×720`** (minimum **`320×240`**) with `persist_window: false` in `eframe::NativeOptions` (`src/ui/mod.rs::build_native_options`), honoring `config.window` if saved or defaulting cleanly to `1024×720`.

### 2.1 Workspace Architecture (`1024×720`)

```text
+----------------------------------------------------------------------------------+
| [16px outer margin]                                                              |
| +------------------------------------------------------------------------------+ |
| | FLOATING TOP APP BAR (52px height, 18px radius, surface_container, 1px bdr)  | |
| | [Silence] [Out: ... v] [Routing] [Mic: Live] <---> [116x34 Vol] [Search] [Config v] [Theme v] |
| +------------------------------------------------------------------------------+ |
| [Optional Contextual Strip: Status Banners / Quick Search Results (top 8)]       |
|                                                                                  |
| [Main] [SFX] [+ Page]                                          [Page Settings]   |
| (32px Page Tabs Strip, 16px horizontal margin, 6px vertical margin)              |
|                                                                                  |
| +-------------------+  +-------------------+  +-------------------+  +---------+ |
| | Pad 1 (Playing)   |  | Pad 2 (Idle)      |  | Pad 3 (Missing)   |  | + Click | |
| | 12px radius, 2px  |  | 20px radius, 1px  |  | 20px radius, 2px  |  | or Drop | |
| | primary border    |  | outline_variant   |  | error border      |  | Audio   | |
| +-------------------+  +-------------------+  +-------------------+  +---------+ |
| ... (Reactive cols x rows grid, default 4x3, 12px gap, min cell 150x110px) ...   |
+----------------------------------------------------------------------------------+
```

### 2.2 Floating Top App Bar (`src/ui/views/top_bar.rs`)

- **Container:** `52px` total card height (`inner_margin: Margin::symmetric(12, 9)`, `outer_margin: 16/14/16/6px`, `corner_radius: 18px`, `surface_container` fill, `1px outline_variant` stroke).
- **Uniform Control Height:** Every control in the Top App Bar is **`34.0px`** tall and vertically centered.
- **Leading (Live Performance):**
  - `Silence`: `Icon::VolumeX`, `TYPE_LABEL_LG` bold, `error_container` / `on_error_container` (`1px error` stroke when any slot is playing).
  - `Out: <device>`: Truncated to `18` characters (`truncate_device_label`) + `Icon::ChevronDown`; full device name shown in `.on_hover_text(...)`. Opens output device popover with `System Default`, detected devices, and `Refresh Devices` (`Icon::RefreshCw`).
  - `Routing` / `Routing (+N)`: `Icon::SlidersHorizontal`, `secondary_container` / `on_secondary_container` (`1px primary` stroke when open).
  - `Mic: Live` / `Mic: Muted` *(shown when passthrough enabled)*: `Icon::Mic` (`positive_container` / `on_positive_container`) or `Icon::MicOff` (`error_container` / `on_error_container` + `1px error` stroke).
- **Trailing (Workspace / Global, rendered right-to-left on `>= 860px`):**
  - `Master Volume` capsule: `116×34px` `m3_capsule_slider`.
  - `Quick Search`: `156×34px` pill (`17.0px` radius, `Icon::Search`, vertically centered borderless `TextEdit::singleline` with `"Search (Ctrl+F)"` hint, `Icon::X` clear button when non-empty).
  - `Config`: `34px` pill (`Icon::ChevronDown`, `primary_container` + `1px primary` stroke when open). Opens `336px`-min-width popover containing `Global Silence Hotkey`, `Local Silence Hotkey` (`116px` `TextEdit` + `Record` / `Set` / `Clear` pills), `Theme` selector (`[System | Dark | Light]`), and `Configuration Backup` (`Export JSON...`, `Import JSON...`).
  - `Theme`: `34px` quick-toggle pill (`Icon::Monitor` / `Icon::Moon` / `Icon::Sun` + `Icon::ChevronDown`, `primary_container` / `on_primary_container`).

### 2.3 Contextual Strips & Page Tabs

- **Status Banners:** Rendered below the top bar for missing audio files (`warning_container` + `1px warning` stroke), relocation feedback (`primary_container`), config/hotkey warnings (`warning_container`), and audio/passthrough errors (`error_container`).
- **Quick Search Results Strip:** Appears when `search_query` is non-empty; displays up to **8** matching slots with keyboard navigation (`Up` / `Down` / `Enter` / `Esc`) and click-to-play + clear.
- **Page Tabs Strip:** `surface` background, `Margin::symmetric(16, 6)`. All tabs, `+ Page`, and `Page Settings` use **`32.0px`** `icon_text_pill_button_sized` with `TYPE_LABEL_LG`:
  - Active page: `primary_container` / `on_primary_container` + `1px primary` stroke.
  - Inactive page: `surface_container_high` / `on_surface_variant` + `Stroke::NONE`.
  - `+ Page`: `Icon::Plus`, `surface_container` / `primary` + `1px outline_variant`.
  - `Page Settings`: Right-aligned on wide viewports (`>= 520px`), `surface_container` / `on_surface_variant` + `1px outline_variant`.

### 2.4 Sound Pad Grid & Strict 3-Zone Pad Anatomy (`src/ui/views/grid.rs`)

- **Grid Layout:** Explicit `ui.vertical` / `ui.horizontal` rows (`12px` gap, `ScrollArea::both()`). Cell dimensions scale reactively to fill available viewport (`min 150×110px`), with `pad_margin = 10.0px` when `cell_w < 170` or `cell_h < 130`, and `14.0px` otherwise.
- **Zero-Jump, Zero-Clip 3-Zone Anatomy:** Metadata chips are isolated from playback status/controls so starting, pausing, or stopping playback **never clips or shifts** `LOOP`, `STOP OTHERS`, `G: ...`, or `L: ...`:

```text
+-------------------------------------------------------+  <- card_rect (20px idle / 12px active)
| [Header Zone]                                         |
|  Title (16px strong, truncated)        [Pencil 28x24] |
|  Subtitle (11px, 78% fg, truncated)                   |
| - - - - - - - - - - - - - - - - - - - - - - - - - - - |  <- top_content_bottom + 8px
| [Metadata Chips Zone — full inner_w, fixed Y]         |
|  (LOOP) (STOP OTHERS) (G: Numpad1) (L: F1)            |  <- 20px tall, 10px radius, 5px gap
|                                                       |
| [Footer Zone — inner_rect.bottom() - 24px, 24px band] |
|  (PLAYING / PAUSED / MISSING + RELINK)  [||] [■]      |  <- left chip (20px) | right 64x24
+-------------------------------------------------------+
```

### 2.5 Modals & Supporting Windows (`src/ui/views/modals.rs`, `src/ui/views/routing.rs`)

All floating windows (`Edit Sound Slot`, `Page Settings`, `Missing Audio Files`, `Audio Routing & Passthrough`, `Update Available`, and Confirmation Dialogs) use `theme::modal_frame(palette)`: `SHAPE_XL` (`28px`) corner radius, `surface_container_high` fill, `1px outline_variant` stroke, `16px` inner margin, `Shadow::NONE`, viewport clamping (`max_w = avail.width() - 24`, `max_h = avail.height() - 56` on general modals, and `scroll_max_h = avail.height() - 92` beneath the pinned header of `Edit Sound Slot` and `Audio Routing & Passthrough`), and an internal `ScrollArea::vertical()`. `Edit Sound Slot` (`480px`), `Audio Routing & Passthrough` (`460px`), `Missing Audio Files` (`520px`), and `Update Available` (`440px`) lock fixed widths with `.resizable(false).min_width(modal_w).max_width(modal_w)` and account for `26px` (`24px` inner margin + `2px` border) on nested `section_card_frame` cards to prevent per-frame auto-widening.

- **`Edit Sound Slot` (`480px` fixed width):** Uses `.title_bar(false)` with a pinned custom header (`TYPE_HEADLINE_SM` `"Edit Sound Slot"` left, `40×40px` `icons::icon_pill_button(Icon::X, 20.0)` close button right, `ui.separator()`), dedicated non-floating scrollbar lane (`scroll.floating = false`, `bar_width = 8px`, `bar_inner_margin = 14px`), and 4 equal-width `theme::section_card_frame` cards (`ui.set_width(inner_card_w)` for `Identity & Audio Source`, `Hotkeys`, `Playback & Chaining`, `Pad Color`) with aligned 2-column `egui::Grid` rows (`134px` label column on `>= 320px`, `86px` on compact widths), `error_container` validation banner, and a split `38px` footer (`Clear Slot` left, `Save` + `Cancel` right on `>= 340px`).
- **`Audio Routing & Passthrough` (`460px` fixed width):** Uses `.title_bar(false)` with a pinned custom header (`TYPE_HEADLINE_SM` `"Audio Routing & Passthrough"` left, `40×40px` `icons::icon_pill_button(Icon::X, 20.0)` close button right, `ui.separator()`), dedicated non-floating scrollbar lane (`scroll.floating = false`, `bar_width = 8px`, `bar_inner_margin = 14px`) plus a `14px` inner right gutter inside `ScrollArea`, and 2 equal-width `theme::section_card_frame` cards (`ui.set_width(inner_card_w)` for `Multi-Output Playback` and `Mic Input Passthrough` with live `Active`/`Inactive` pill badge, `Target Output Devices` empty-state handling, `warning_container` feedback caution, and bottom summary strip) plus a right-aligned `112×38px` `Close` footer.
- **`Update Available` (`440px` fixed width):** Uses `.title_bar(false)` with a pinned custom header (`TYPE_HEADLINE_SM` `"Update Available"` left, `40×40px` `icons::icon_pill_button(Icon::X, 20.0)` close button right, `ui.separator()`), `ScrollArea::vertical()` capped at `(avail.height() - 150.0).max(86.0)` containing a `theme::section_card_frame` (`Current: v<pkg>` -> `Latest: <tag>` plus optional `RELEASE NOTES` `overline_label` + wrapped `TYPE_BODY_SM`), and a pinned `38px` `pill_button_sized` footer (`Open Release` primary, `Skip This Version` secondary, `Later` secondary) that wraps cleanly down to `320×240` and dismisses on `Esc`.

---

## 3. Color System & Semantic Tokens (`src/ui/theme.rs`)

### 3.1 HCT Color Space & Tonal Architecture

M3 color roles are derived in **HCT (Hue `0–360`, Chroma `0–~120`, Tone `0–100`)** from a **Teal** seed (`#006A62` light primary / `#63D6CB` dark primary). Surfaces step monotonically across 5 `surface_container` tones instead of relying on drop shadows. Every foreground role is paired with its background role (`role` + `on_role`) to guarantee legibility.

### 3.2 Complete Hex Token Tables

| Token | `DARK_PALETTE` | `LIGHT_PALETTE` | Semantic Usage |
|---|---|---|---|
| `primary` | `#63D6CB` | `#006A62` | Primary actions, active slider fill, active borders |
| `on_primary` | `#003733` | `#FFFFFF` | Text/icons on `primary` (`PLAYING` chip, slider readout) |
| `primary_container` | `#00504A` | `#8AF3E7` | Playing pad fill, active page tab, active theme pill |
| `on_primary_container` | `#8AF3E7` | `#00201D` | Text/icons on `primary_container` |
| `secondary` | `#B0CCC8` | `#4A6360` | Secondary accent, looped/chained idle pad border |
| `on_secondary` | `#1B3532` | `#FFFFFF` | Text/icons on `secondary` |
| `secondary_container` | `#324B48` | `#CCE8E4` | `Routing` pill, `Set` hotkey pill |
| `on_secondary_container` | `#CCE8E4` | `#05201D` | Text/icons on `secondary_container` |
| `tertiary` | `#AEC9E6` | `#46617A` | Paused pad border, `PAUSED` chip |
| `on_tertiary` | `#163349` | `#FFFFFF` | Text/icons on `tertiary` |
| `tertiary_container` | `#2E4961` | `#CEE5FF` | Paused pad fill |
| `on_tertiary_container` | `#CEE5FF` | `#001D32` | Text/icons on `tertiary_container` |
| `positive_container` *(ext)* | `#134D3D` | `#BEEFD8` | `Mic: Live` pill fill |
| `on_positive_container` *(ext)* | `#A6F4D6` | `#063726` | `Mic: Live` pill text/icon |
| `error` | `#FFB4AB` | `#BA1A1A` | Missing pad border, `MISSING` chip, active `Silence` border |
| `on_error` | `#690005` | `#FFFFFF` | Text on `error` |
| `error_container` | `#93000A` | `#FFDAD6` | `Silence`, `Mic: Muted`, `Stop`, missing pad, delete actions |
| `on_error_container` | `#FFDAD6` | `#410002` | Text/icons on `error_container` |
| `warning` *(ext)* | `#F5C451` | `#785900` | Warning banner border, `warn_fg_color` |
| `on_warning` *(ext)* | `#3E2E00` | `#FFFFFF` | Text on `warning` |
| `warning_container` *(ext)* | `#594300` | `#FFE08E` | `NO FILE` chip, missing/warning banners |
| `on_warning_container` *(ext)* | `#FFE08E` | `#251A00` | Text on `warning_container` |
| `surface` | `#0E1514` | `#F4FBF9` | App canvas, page tabs strip |
| `on_surface` | `#DFE3E2` | `#161D1C` | Primary body/title text |
| `surface_variant` | `#3F4947` | `#DAE5E2` | Variant surface |
| `on_surface_variant` | `#BEC9C6` | `#3F4947` | Subtitles, overlines, secondary icons |
| `surface_container_lowest` | `#0A0F0F` | `#FFFFFF` | Text inputs, `Pause`/`Resume` & `RELINK` pad buttons |
| `surface_container_low` | `#171D1C` | `#EEF5F3` | Empty dashed pad fill, active pad chip background |
| `surface_container` | `#1B2120` | `#E9EFED` | Floating Top Bar, section cards, secondary buttons |
| `surface_container_high` | `#252B2A` | `#E3EAE8` | Idle pad fill, modals, `Out:` / `Config` / `Search` / `Record` pills |
| `surface_container_highest` | `#303635` | `#DDE4E2` | Idle pad chips, slider/switch tracks |
| `outline` | `#899391` | `#6F7977` | Unchecked switch border/thumb |
| `outline_variant` | `#3F4947` | `#BEC9C6` | Card/pill/modal `1px` borders, empty pad dashed stroke |
| `inverse_surface` | `#DFE3E2` | `#2B3230` | Inverse surface |
| `inverse_on_surface` | `#2C3130` | `#ECF2F0` | Inverse foreground |
| `inverse_primary` | `#006A62` | `#63D6CB` | Inverse primary |

### 3.3 Theme Modes & Custom Pad Color Adaptation

- **Theme Resolution (`palette_for_mode`):** `ThemeMode::System` (default for backward-compatible JSON config) follows `ctx.theme()`; `Dark` and `Light` override explicitly.
- **Custom Pad Colors:** Pads with user-assigned RGBA colors compute WCAG sRGB relative luminance (`0.2126*R_lin + 0.7152*G_lin + 0.0722*B_lin`).
  - `auto_contrast_on_color(bg)`: returns `#111615` when luminance `> 0.179`, else `#F6FAF9`.
  - `auto_contrast_chip_bg(bg)`: returns `rgba(0, 0, 0, 0.12)` (`0x1F`) on light pads, else `rgba(255, 255, 255, 0.14)` (`0x24`).
- **Automated WCAG AA Verification:** Unit test `palettes_meet_wcag_aa_text_contrast` in `src/ui/theme.rs` enforces **`>= 4.5:1`** contrast across all primary, container, surface, and custom-pad pairings in both palettes.

---

## 4. Typography Scale & Editorial Discipline

### 4.1 Canonical M3 / M3E Scale vs. Soundboard `egui` Tokens

Canonical M3E defines **30 styles** (5 roles × 3 sizes × Baseline + Emphasized, Major Second `1.125` ratio from `14sp`, where emphasized `Title Medium`/`Small` and all `Label` sizes shift **Medium -> Bold**). Soundboard maps the active desktop subset to explicit `egui` pixel tokens (`src/ui/theme.rs`):

| Soundboard Token | Size | Weight / Font | M3 Role Equivalent | Applied To |
|---|---|---|---|---|
| `TYPE_HEADLINE_SM` | `20.0px` | Strong Proportional | Headline Small | Empty-state `"No pages yet"` heading |
| `TYPE_TITLE_LG` | `16.0px` | Strong Proportional | Title Medium (Emph.) | Sound Pad title, empty pad prompt |
| `TYPE_TITLE_MD` | `15.0px` | Strong Proportional | Title Small (Emph.) | Routing window section headings |
| `TYPE_BODY_MD` | `13.0px` | Regular Proportional | Body Medium | Empty-state description, modal copy |
| `TYPE_LABEL_LG` | `13.0px` | Strong / Regular Prop. | Label Large (Emph.) | Top App Bar pills, Search input, Page Tabs |
| `TYPE_BODY_SM` | `11.5px` | Regular Proportional | Body Small | Status banners, validation/error text |
| `TYPE_LABEL_SM` | `11.0px` | Regular Proportional | Label Small | Pad subtitles, `20px` pad chips, modal/popover pills |
| `overline_label` *(helper)* | `10.5px` | Strong Monospace | Overline | Popover & Routing section headers |
| Capsule readout | `11.5px` / `10.5px` | Monospace | Tabular Numeric | `m3_capsule_slider` percentage (`100%`, `80%`) |

### 4.2 Copy & Formatting Rules

- **Concise Action Verbs:** Sentence case (`Browse...`, `Record`, `Set`, `Clear`, `Locate Folder...`, `Export JSON...`).
- **Zero Emoji:** All UI iconography uses native `src/ui/icons.rs` vector paths.
- **Truncation + Tooltip:** Long pad titles/subtitles use `.truncate()`; `Out:` truncates at `18` characters (`...`) with the full device name in `.on_hover_text(...)`.

---

## 5. Shape Scale, Optical Roundness & Tonal Elevation

### 5.1 Corner Radius Scale

M3E defines a 10-step corner scale (`0, 4, 8, 12, 16, 20, 28, 32, 48, Full`). Soundboard binds the following tokens:

| Token | Value | Applied To |
|---|---|---|
| `SHAPE_MD` | `12px` | **Active (`Playing` / `Paused`) Sound Pad**, status banners, missing-file item cards |
| `SHAPE_LG` | `16px` | Section cards (`section_card_frame`), default `egui` interactive widgets |
| *(Top Bar Card)* | `18px` | Floating Top App Bar frame |
| `SHAPE_PAD_IDLE` | `20px` | **Idle / Empty Sound Pad** (`CornerLargeIncreased`) |
| `SHAPE_XL` | `28px` | Modals, dialogs, floating windows (`modal_frame`), empty-state card |
| `SHAPE_PILL` | `255` (`height * 0.5`) | Top Bar pills, Page Tabs, Modal/Popover pills, Search, Volume Capsule, `m3_switch`, `20px` Pad Chips (`10px`) |

### 5.2 Optical Nesting & State Shape Morphing

- **Optical Roundness:** Nested elements step down radius relative to their parent (`inner_radius ≈ outer_radius - padding`): e.g. `20px` idle pad (`14px` margin) or `12px` active pad houses `10px`-radius chips and `12px`-radius (`24px / 2`) pill buttons.
- **State Shape Morphing:** Idle/empty Sound Pads rest at `20px` (`SHAPE_PAD_IDLE`); when playing or paused, they morph to `12px` (`SHAPE_MD`) with a `2px` `primary` or `tertiary` stroke, creating immediate geometric tension against idle neighbors.

### 5.3 Tonal Elevation & Stroke Hierarchy

- **No Drop Shadows:** `window_shadow = Shadow::NONE`, `popup_shadow = Shadow::NONE`.
- **Stroke Hierarchy:**
  - `1.0px outline_variant`: Floating Top Bar, modals, secondary pills, idle Sound Pads, dashed empty slots.
  - `1.0px primary`: Open popovers (`Out:`, `Routing`, `Config`), active page tab.
  - `1.5px primary`: Focused `Quick Search` pill, hovered/dragged `m3_capsule_slider`, unchecked `m3_switch` (`outline`).
  - `2.0px primary / tertiary / error`: Playing, Paused, and Missing Sound Pads.
  - `2.5px primary`: Drag-and-drop file hover target on a Sound Pad.

---

## 6. Component Specifications & State Matrix

### 6.1 Pill Buttons (`src/ui/icons.rs`, `src/ui/theme.rs`)

- **`icon_text_pill_button_sized(..., height, ...)`:** Custom-painted full-pill (`height * 0.5`) button with `12px` horizontal padding, `13px` icons, `5px` icon-text gap, and hover brightening (`gamma_multiply(1.08)`).
  - Top App Bar: `height = 34.0px`, `TYPE_LABEL_LG`.
  - Page Tabs / `+ Page` / `Page Settings`: `height = 32.0px`, `TYPE_LABEL_LG`.
- **`theme::pill_button(...)` / `theme::pill_button_sized(...)`:** Standard `egui::Button` with `SHAPE_PILL` corner radius. `pill_button` defaults to `32.0px` height (`min_size = (0.0, 32.0)`), used uniformly across `Config` popover (`Record`, `Set`, `Clear`, `[System | Dark | Light]`, `Export JSON...`, `Import JSON...`) and inline modal buttons (`Browse...`, `Clear`, `Reset`, `Custom...`, `Relink...` at `TYPE_LABEL_LG`). `pill_button_sized` renders `38.0px`-tall (`14.5px` strong) modal footer actions (`Save`, `Clear Slot`, `Cancel`, `Close`, `Apply`, `Delete Page`, `Locate Folder...`).

### 6.2 Master Volume & Modal Capsule Sliders (`m3_capsule_slider`)

| Property | Top App Bar (`render_volume_capsule`) | Modals & Routing |
|---|---|---|
| **Size** | `116 × 34px` | `150 × 22px` |
| **Inner Fill Inset** | `4.0px` (`26px` inner `primary` pill) | `3.0px` (`16px` inner `primary` pill) |
| **Readout Font** | `11.5pt` monospace (`inner_w >= 40.0` threshold) | `10.5pt` monospace |
| **Border** | `1px outline_variant` (`1.5px primary` on hover/drag) | `1px outline_variant` (`1.5px primary` on hover/drag) |
| **Interaction** | Click, drag, and mouse-wheel `5%` (`0.05`) step | Click, drag, and mouse-wheel `5%` (`0.05`) step |

### 6.3 Quick Search Pill (`render_search_pill`)

- **Dimensions:** `156 × 34px`, `17.0px` corner radius, `surface_container_high` fill.
- **States:** Default `1px outline_variant` stroke -> Focused `1.5px primary` stroke.
- **Anatomy:** `14×14px` `Icon::Search` at `left + 19px`, vertically centered borderless `TextEdit::singleline` (`20px` height), conditional `18×18px` `Icon::X` clear button at `right - 17px`.

### 6.4 Sound Pad Card State Matrix

| State | Corner Radius | Fill | Border | Status / Footer |
|---|---|---|---|---|
| **Idle** | `20px` | `surface_container_high` (or custom) | `1px outline_variant` (or `1px secondary` if looped/chained) | None (or `NO FILE` warning chip) |
| **Hovered** | `20px` / `12px` | `card_fill.gamma_multiply(1.05)` | Unchanged | Unchanged |
| **Playing** | `12px` | `primary_container` (or custom) | `2px primary` | `PLAYING` chip + `[Pause] [Stop]` (`30×24px` each) |
| **Paused** | `12px` | `tertiary_container` (or custom) | `2px tertiary` | `PAUSED` chip + `[Resume] [Stop]` (`30×24px` each) |
| **Missing File** | `20px` | `error_container` (or custom) | `2px error` | `MISSING` chip + `RELINK` action pill (`20px` height) |
| **Empty Slot** | `20px` | `surface_container_low` | Dashed `1px outline_variant` (`6px` dash, `4px` gap) | `"+ Click or Drop Audio"` + `"Slot N"` |
| **File Drag Hover** | Active/Idle | Active/Idle | `2.5px primary` | Highlights target drop cell |

### 6.5 Toggle Switch (`m3_switch`) & Vector Iconography (`src/ui/icons.rs`)

- **`m3_switch`:** `44 × 24px` pill track (`primary` when checked, `surface_container_highest` + `1.5px outline` when unchecked) with `animate_bool_responsive` interpolating thumb radius (`7.0 -> 9.0px`) and horizontal center.
- **Vector Icons (`Icon` enum, 16 variants on a `24×24` Lucide-style grid):** `Play`, `Pause`, `Square`, `Pencil`, `X`, `Search`, `Plus`, `ChevronDown`, `Mic`, `MicOff`, `Sun`, `Moon`, `Monitor`, `SlidersHorizontal`, `RefreshCw`, `VolumeX`.
- **Brand Mark & Application Icons (`v1.0.1`):**
  - **In-App Brand Symbol (`src/ui/icons.rs::paint_brand_symbol`):** Vector mark on a `256×256` coordinate grid matching `assets/logo-symbol.svg` / `assets/logo-symbol-dark.svg` (3 rounded `on_surface` pads + 3 `primary` waveform bars). Rendered as a `56×56px` centerpiece above `"No pages yet"` in the empty-state card (`src/ui/views/grid.rs`), keeping the Floating Top App Bar free of a brand badge.
  - **Window Icon (`src/ui/mod.rs::load_app_icon`):** Embeds `assets/icon-192.png` via `eframe::icon_data::from_png_bytes` and attaches it to `ViewportBuilder::with_icon` in `build_native_options`.
  - **Windows Executable Icon & `VERSIONINFO` (`build.rs`):** On Windows targets, compiles a headerless `.rc` script with `rc.exe` to embed `assets/soundboard-app.ico` and `VERSIONINFO` into `soundboard-kb.exe`.

### 6.6 Dialog & Action Hierarchy

- **Primary Action:** `primary` fill / `on_primary` text (`Save`, `Apply`, `Locate Folder...`, `+ Create Page`).
- **Secondary / Tonal Action:** `surface_container` or `surface_container_high` + `1px outline_variant` (`Cancel`, `Close`, `Browse...`, `Record`, `Clear`).
- **Destructive Action:** `error_container` / `on_error_container` + `1px error` stroke (`Delete Page`, `Clear Slot`, `Delete`, `Stop`, `Silence`).

### 6.7 Hotkey Recorder Pill (`theme::hotkey_recorder`)

In `Edit Sound Slot`, `Global Hotkey` and `Local Hotkey` use a non-typable, clickable pill (`min 110 × 32px`, `16px` corner radius) instead of a `TextEdit` + separate `Record` button:

| State | Fill | Border | Text / Typography |
|---|---|---|---|
| **Empty Placeholder** | `surface_container_lowest` (`surface_container_high` hover) | `1px outline_variant` (`1px primary` hover) | `"Click to record..."` (`TYPE_LABEL_LG`, `on_surface_variant`) |
| **Bound Shortcut** | `surface_container_lowest` (`surface_container_high` hover) | `1px outline_variant` (`1px primary` hover) | `<shortcut>` (`12.5pt` monospace, `on_surface`) |
| **Listening** | `primary_container` | `1.5px primary` | `"Press any key... (Esc to cancel)"` (`TYPE_LABEL_LG`, `on_primary_container`) |

Clicking the pill surrenders any active `TextEdit` focus and toggles `HotkeyCaptureTarget::SlotGlobal` / `SlotLocal`; `Clear` resets the shortcut and cancels capture if active.

---

## 7. Motion Physics System (M3 Expressive Springs)

### 7.1 Canonical M3E Spring Tokens

M3 Expressive replaces fixed easing curves with spring physics (`stiffness`, `damping`), strictly separating **Spatial** (geometry/position, allowed to overshoot) from **Effects** (color/opacity, `damping = 1.0`, never overshoots):

| Token | Expressive Scheme (Default) | Standard Scheme (Utilitarian) | Use Case |
|---|---|---|---|
| `spatial.fast` | `damping: 0.6`, `stiffness: 800` | `damping: 0.9`, `stiffness: 1400` | Switches, small pill buttons, pad corner morph |
| `spatial.default` | `damping: 0.8`, `stiffness: 380` | `damping: 0.9`, `stiffness: 700` | Popovers, sheets, grid reflow |
| `spatial.slow` | `damping: 0.8`, `stiffness: 200` | `damping: 0.9`, `stiffness: 300` | Large layout transitions |
| `effects.fast` | `damping: 1.0`, `stiffness: 3800` | `damping: 1.0`, `stiffness: 3800` | Switch thumb/track color, hover state layer |
| `effects.default` | `damping: 1.0`, `stiffness: 1600` | `damping: 1.0`, `stiffness: 1600` | Pad tonal fill transitions |
| `effects.slow` | `damping: 1.0`, `stiffness: 800` | `damping: 1.0`, `stiffness: 800` | Full-panel theme switch |
| Stagger offsets | `30ms` tight / `40ms` list | `30ms` tight / `40ms` list | Sequential list/grid reveal |

### 7.2 Current `egui` Implementation vs. Future Motion Spec

- **Currently Implemented:** `m3_switch` uses `egui`'s `animate_bool_responsive` for smooth thumb position & radius (`7px <-> 9px`) transitions. Pad corner morphing (`20px <-> 12px`), tonal fills, and hover states transition immediately per frame for zero-latency live audio feedback.
- **Future M3E Motion Spec:** If animated pad transitions are added, interpolate pad corner radius (`20px <-> 12px`) with `spatial.fast` and tonal container fills with `effects.fast` (`damping = 1.0`), falling back to non-overshooting `Standard` / instant transitions when reduced motion is preferred.

---

## 8. Accessibility, Responsive Breakpoints, Anti-Patterns & Compliance Audit

### 8.1 Accessibility Checklist

- **Contrast:** All palette pairs verified `>= 4.5:1` by `palettes_meet_wcag_aa_text_contrast`; custom pad colors dynamically switch foreground and chip contrast via `relative_luminance > 0.179`.
- **Non-Color-Only State Redundancy:**
  - *Playing:* `2px` border + `12px` corner morph + `PLAYING` text chip + `[Pause] [Stop]` buttons.
  - *Paused:* `2px` border + `12px` corner morph + `PAUSED` text chip + `[Resume] [Stop]` buttons.
  - *Missing:* `2px` border + `Missing: <file>` subtitle + `MISSING` text chip + `RELINK` button.
- **Keyboard Navigation:** `Ctrl+F` focuses Quick Search; `Up`/`Down`/`Enter`/`Esc` navigate and trigger search results; local & global hotkeys trigger pads and silence directly.
- **Tooltips & Spacing:** Icon-only buttons (`Edit Slot`, `Pause`/`Resume`, `Stop`) and truncated `Out:` device labels provide descriptive `.on_hover_text(...)`; interactive siblings maintain `>= 4px–8px` spacing.

### 8.2 Responsive Breakpoints

| Viewport Width | Top App Bar Layout | Page Tabs Layout | Sound Pad Grid |
|---|---|---|---|
| **`>= 860px`** (e.g. `1024×720`) | Single-row split (`left` performance pills, `right_to_left` trailing controls) | Single row (`tabs` left, `Page Settings` right) | Full-bleed reactive grid (`pad_margin = 14px` when `>= 170×130px`) |
| **`520–859px`** | Wrapping horizontal row (`horizontal_wrapped`) | Single row (`tabs` left, `Page Settings` right) | Reactive grid, switches to `pad_margin = 10px` below `170×130px` |
| **`320–519px`** | Wrapping horizontal row (`horizontal_wrapped`) | Wrapping row (`horizontal_wrapped`) | Horizontal/vertical `ScrollArea` preserving `150×110px` min cell size |

### 8.3 M3 Anti-Patterns Audit

- **No Drop Shadows on Flat Tonal Surfaces:** `Shadow::NONE` enforced across windows and popovers.
- **No Unbounded / Unscrollable Modals:** All modals clamp to viewport (`max_w`, `max_h`) and wrap content in `ScrollArea::vertical()`.
- **No Jumping / Clipping Chips:** Metadata chips live in a dedicated zone above the `24px` footer.
- **No Bouncing Opacity/Color:** Effects transitions never overshoot.
- **No Mixed Button Styles in Primary Chrome:** Top App Bar (`34px`), Page Tabs (`32px`), and Config/Modal action pills (`~28px` `pill_button`) share unified pill geometry.

### 8.4 Phase 6.1 Implementation Alignment & Remaining Polish Notes

As of Round 11, Variant A Top App Bar (`52px` card, `34px` uniform controls including `116×34px` Master Volume capsule), Page Tabs (`32px`), 3-zone Sound Pad Grid, `Config` popover (`32px` pills), `Edit Sound Slot` modal (fixed `480px` width, `40×40px` header `X`, 4 equal-width cards, `32px` non-typable hotkey pills & inline pills, `38px` footer actions), and `Audio Routing & Passthrough` modal (fixed `460px` width, `40×40px` header `X`, 2 equal-width cards, `14px` scrollbar gutter, `112×38px` `Close` footer) all conform to this specification.

**Known Minor Backlog Items (for future cleanup):**
1. `render_status_banners` in `src/ui/views/top_bar.rs` still uses `ui.small_button` for `Locate Folder...`, `Manage...`, and `Dismiss`.
2. `render_missing_files_modal` in `src/ui/views/modals.rs` still uses `ui.button("Relink...")` on individual missing-file rows.
