use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const MIN_VOLUME: f32 = 0.0;
pub const MAX_VOLUME: f32 = 1.0;
pub const DEFAULT_VOLUME: f32 = 1.0;
pub const DEFAULT_PAGE_ROWS: u16 = 3;
pub const DEFAULT_PAGE_COLS: u16 = 4;
pub const MIN_PAGE_GRID_DIM: u16 = 1;
pub const MAX_PAGE_GRID_DIM: u16 = 12;
pub const MIN_BUFFER_FRAMES: u32 = 64;
pub const MAX_BUFFER_FRAMES: u32 = 8192;
pub const OUTPUT_BUFFER_PRESETS: &[u32] = &[256, 512, 1024, 2048];
pub const INPUT_BUFFER_PRESETS: &[u32] = &[128, 256, 512, 1024, 2048];
pub const MIN_WINDOW_WIDTH: f32 = 320.0;
pub const MIN_WINDOW_HEIGHT: f32 = 240.0;
pub const DEFAULT_WINDOW_WIDTH: f32 = 1024.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 720.0;
pub const MAX_WINDOW_DIM: f32 = 16384.0;
pub const MAX_WINDOW_COORD: f32 = 16384.0;

fn default_schema_version() -> u32 {
    CONFIG_SCHEMA_VERSION
}

fn default_volume() -> f32 {
    DEFAULT_VOLUME
}

fn default_rows() -> u16 {
    DEFAULT_PAGE_ROWS
}

fn default_cols() -> u16 {
    DEFAULT_PAGE_COLS
}

fn default_true() -> bool {
    true
}

pub fn clamp_volume(value: f32) -> f32 {
    if !value.is_finite() {
        DEFAULT_VOLUME
    } else {
        value.clamp(MIN_VOLUME, MAX_VOLUME)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub audio: AudioRoutingConfig,
    #[serde(default)]
    pub pages: Vec<Page>,
    #[serde(default)]
    pub silence_hotkey: Option<HotkeyBinding>,
    #[serde(default)]
    pub silence_local_hotkey: Option<HotkeyBinding>,
    #[serde(default)]
    pub window: Option<WindowGeometry>,
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default = "default_true")]
    pub check_updates_on_startup: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default)]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub close_to_tray: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            audio: AudioRoutingConfig::default(),
            pages: Vec::new(),
            silence_hotkey: None,
            silence_local_hotkey: None,
            window: None,
            theme: ThemeMode::System,
            check_updates_on_startup: true,
            skipped_update_version: None,
            minimize_to_tray: false,
            close_to_tray: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputPassthroughConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub input_device: Option<String>,
    #[serde(default)]
    pub output_devices: Vec<String>,
    #[serde(default)]
    pub buffer_frames: Option<u32>,
    #[serde(default = "default_volume")]
    pub volume: f32,
}

impl Default for InputPassthroughConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            muted: false,
            input_device: None,
            output_devices: Vec::new(),
            buffer_frames: None,
            volume: DEFAULT_VOLUME,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioRoutingConfig {
    #[serde(default)]
    pub output_device: Option<String>,
    #[serde(default)]
    pub extra_output_devices: Vec<String>,
    #[serde(default)]
    pub output_buffer_frames: Option<u32>,
    #[serde(default)]
    pub keep_alive: bool,
    #[serde(default = "default_volume")]
    pub master_volume: f32,
    #[serde(default)]
    pub passthrough: InputPassthroughConfig,
}

impl Default for AudioRoutingConfig {
    fn default() -> Self {
        Self {
            output_device: None,
            extra_output_devices: Vec::new(),
            output_buffer_frames: None,
            keep_alive: false,
            master_volume: DEFAULT_VOLUME,
            passthrough: InputPassthroughConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: String,
    pub name: String,
    #[serde(default = "default_rows")]
    pub rows: u16,
    #[serde(default = "default_cols")]
    pub cols: u16,
    #[serde(default)]
    pub slots: Vec<SoundSlot>,
}

impl Page {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            rows: DEFAULT_PAGE_ROWS,
            cols: DEFAULT_PAGE_COLS,
            slots: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundSlot {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub audio_path: Option<PathBuf>,
    #[serde(default)]
    pub hotkey: Option<HotkeyBinding>,
    #[serde(default)]
    pub local_hotkey: Option<HotkeyBinding>,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub looped: bool,
    #[serde(default)]
    pub color: Option<[u8; 4]>,
    #[serde(default)]
    pub position: Option<u16>,
    #[serde(default)]
    pub stop_others_on_play: bool,
    #[serde(default)]
    pub trigger_slot_id: Option<String>,
}

impl SoundSlot {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            audio_path: None,
            hotkey: None,
            local_hotkey: None,
            volume: DEFAULT_VOLUME,
            looped: false,
            color: None,
            position: None,
            stop_others_on_play: false,
            trigger_slot_id: None,
        }
    }
}

pub fn resolve_page_grid(page: &Page) -> Vec<Option<usize>> {
    let total_cells = usize::from(page.rows) * usize::from(page.cols);
    let mut grid = vec![None; total_cells];
    let mut placed = vec![false; page.slots.len()];

    // Pass 1: place slots with explicit in-bounds positions into empty cells.
    for (slot_idx, slot) in page.slots.iter().enumerate() {
        if let Some(pos) = slot.position {
            let cell = usize::from(pos);
            if cell < total_cells && grid[cell].is_none() {
                grid[cell] = Some(slot_idx);
                placed[slot_idx] = true;
            }
        }
    }

    // Pass 2: place unpositioned slots and in-bounds collisions into the first free cells;
    // out-of-bounds positioned slots remain off-grid (preserved in page.slots).
    let mut next_free = 0usize;
    for (slot_idx, slot) in page.slots.iter().enumerate() {
        if placed[slot_idx] {
            continue;
        }
        if slot
            .position
            .is_some_and(|pos| usize::from(pos) >= total_cells)
        {
            continue;
        }
        while next_free < total_cells && grid[next_free].is_some() {
            next_free += 1;
        }
        if next_free >= total_cells {
            break;
        }
        grid[next_free] = Some(slot_idx);
        next_free += 1;
    }

    grid
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub shortcut: String,
}

impl HotkeyBinding {
    pub fn new(shortcut: impl Into<String>) -> Self {
        Self {
            shortcut: shortcut.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    UnsupportedSchemaVersion {
        found: u32,
        supported: u32,
    },
    InvalidVolume {
        target: String,
    },
    EmptyPageId {
        index: usize,
    },
    DuplicatePageId {
        id: String,
    },
    EmptyPageName {
        id: String,
    },
    InvalidGridDimensions {
        page_id: String,
        rows: u16,
        cols: u16,
    },
    EmptySlotId {
        page_id: String,
        index: usize,
    },
    DuplicateSlotId {
        id: String,
    },
    EmptySlotLabel {
        id: String,
    },
    BlankOptionalField {
        target: String,
    },
    BlankHotkey {
        target: String,
    },
    SelfTriggerSlot {
        slot_id: String,
    },
    InvalidBufferSize {
        target: String,
        frames: u32,
    },
    InvalidWindowGeometry {
        reason: String,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion { found, supported } => {
                write!(
                    f,
                    "unsupported schema version {found} (supported: 1..={supported})"
                )
            }
            Self::InvalidVolume { target } => {
                write!(
                    f,
                    "invalid volume for {target} (must be finite within {MIN_VOLUME}..={MAX_VOLUME})"
                )
            }
            Self::EmptyPageId { index } => write!(f, "page at index {index} has an empty id"),
            Self::DuplicatePageId { id } => write!(f, "duplicate page id: {id}"),
            Self::EmptyPageName { id } => write!(f, "page '{id}' has an empty name"),
            Self::InvalidGridDimensions {
                page_id,
                rows,
                cols,
            } => {
                write!(
                    f,
                    "page '{page_id}' has invalid grid dimensions ({rows}x{cols})"
                )
            }
            Self::EmptySlotId { page_id, index } => {
                write!(
                    f,
                    "slot at index {index} in page '{page_id}' has an empty id"
                )
            }
            Self::DuplicateSlotId { id } => write!(f, "duplicate slot id: {id}"),
            Self::EmptySlotLabel { id } => write!(f, "slot '{id}' has an empty label"),
            Self::BlankOptionalField { target } => {
                write!(f, "optional field {target} must not be blank")
            }
            Self::BlankHotkey { target } => {
                write!(f, "hotkey {target} must not be blank")
            }
            Self::SelfTriggerSlot { slot_id } => {
                write!(f, "slot '{slot_id}' cannot trigger itself")
            }
            Self::InvalidBufferSize { target, frames } => {
                write!(
                    f,
                    "invalid buffer size {frames} for {target} (must be within {MIN_BUFFER_FRAMES}..={MAX_BUFFER_FRAMES})"
                )
            }
            Self::InvalidWindowGeometry { reason } => {
                write!(f, "invalid window geometry: {reason}")
            }
        }
    }
}

impl std::error::Error for ValidationError {}

fn normalize_optional_string(opt: &mut Option<String>) {
    *opt = opt
        .take()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
}

fn normalize_optional_hotkey(opt: &mut Option<HotkeyBinding>) {
    *opt = opt.take().and_then(|mut hk| {
        hk.shortcut = hk.shortcut.trim().to_string();
        if hk.shortcut.is_empty() {
            None
        } else {
            Some(hk)
        }
    });
}

fn is_blank_path(path: &Path) -> bool {
    path.to_string_lossy().trim().is_empty()
}

fn is_valid_volume(value: f32) -> bool {
    value.is_finite() && (MIN_VOLUME..=MAX_VOLUME).contains(&value)
}

fn normalize_device_list(devices: &mut Vec<String>, exclude: Option<&str>) {
    let mut seen = HashSet::new();
    let mut normalized = Vec::with_capacity(devices.len());
    for dev in devices.drain(..) {
        let trimmed = dev.trim();
        if trimmed.is_empty() || exclude.is_some_and(|ex| ex == trimmed) {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            normalized.push(trimmed.to_string());
        }
    }
    *devices = normalized;
}

fn normalize_buffer_frames(frames: &mut Option<u32>) {
    *frames = frames
        .take()
        .filter(|&f| f != 0)
        .map(|f| f.clamp(MIN_BUFFER_FRAMES, MAX_BUFFER_FRAMES));
}

fn is_valid_buffer_frames(frames: u32) -> bool {
    (MIN_BUFFER_FRAMES..=MAX_BUFFER_FRAMES).contains(&frames)
}

impl AppConfig {
    pub fn total_slots(&self) -> usize {
        self.pages.iter().map(|page| page.slots.len()).sum()
    }

    pub fn normalize(&mut self) {
        normalize_optional_string(&mut self.audio.output_device);
        let primary = self.audio.output_device.clone();
        normalize_device_list(&mut self.audio.extra_output_devices, primary.as_deref());
        normalize_buffer_frames(&mut self.audio.output_buffer_frames);
        self.audio.master_volume = clamp_volume(self.audio.master_volume);
        normalize_optional_string(&mut self.audio.passthrough.input_device);
        normalize_device_list(&mut self.audio.passthrough.output_devices, None);
        normalize_buffer_frames(&mut self.audio.passthrough.buffer_frames);
        self.audio.passthrough.volume = clamp_volume(self.audio.passthrough.volume);
        normalize_optional_hotkey(&mut self.silence_hotkey);
        normalize_optional_hotkey(&mut self.silence_local_hotkey);
        normalize_optional_string(&mut self.skipped_update_version);
        if let Some(w) = &mut self.window {
            if !w.width.is_finite() || w.width <= 0.0 {
                w.width = DEFAULT_WINDOW_WIDTH;
            } else {
                w.width = w.width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_DIM);
            }
            if !w.height.is_finite() || w.height <= 0.0 {
                w.height = DEFAULT_WINDOW_HEIGHT;
            } else {
                w.height = w.height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_DIM);
            }
            if w.x.is_some_and(|x| {
                !x.is_finite() || !(-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&x)
            }) {
                w.x = None;
            }
            if w.y.is_some_and(|y| {
                !y.is_finite() || !(-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&y)
            }) {
                w.y = None;
            }
        }

        for page in &mut self.pages {
            page.id = page.id.trim().to_string();
            page.name = page.name.trim().to_string();

            for slot in &mut page.slots {
                slot.id = slot.id.trim().to_string();
                slot.label = slot.label.trim().to_string();
                if slot.audio_path.as_deref().is_some_and(is_blank_path) {
                    slot.audio_path = None;
                }
                normalize_optional_hotkey(&mut slot.hotkey);
                normalize_optional_hotkey(&mut slot.local_hotkey);
                slot.volume = clamp_volume(slot.volume);
                normalize_optional_string(&mut slot.trigger_slot_id);
            }
        }
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.schema_version == 0 || self.schema_version > CONFIG_SCHEMA_VERSION {
            return Err(ValidationError::UnsupportedSchemaVersion {
                found: self.schema_version,
                supported: CONFIG_SCHEMA_VERSION,
            });
        }

        if let Some(device) = &self.audio.output_device
            && device.trim().is_empty()
        {
            return Err(ValidationError::BlankOptionalField {
                target: "audio.output_device".to_string(),
            });
        }

        if let Some(version) = &self.skipped_update_version
            && version.trim().is_empty()
        {
            return Err(ValidationError::BlankOptionalField {
                target: "skipped_update_version".to_string(),
            });
        }

        for (idx, device) in self.audio.extra_output_devices.iter().enumerate() {
            if device.trim().is_empty() {
                return Err(ValidationError::BlankOptionalField {
                    target: format!("audio.extra_output_devices[{idx}]"),
                });
            }
        }

        if let Some(frames) = self.audio.output_buffer_frames
            && !is_valid_buffer_frames(frames)
        {
            return Err(ValidationError::InvalidBufferSize {
                target: "audio.output_buffer_frames".to_string(),
                frames,
            });
        }

        if !is_valid_volume(self.audio.master_volume) {
            return Err(ValidationError::InvalidVolume {
                target: "audio.master_volume".to_string(),
            });
        }

        if let Some(device) = &self.audio.passthrough.input_device
            && device.trim().is_empty()
        {
            return Err(ValidationError::BlankOptionalField {
                target: "audio.passthrough.input_device".to_string(),
            });
        }

        for (idx, device) in self.audio.passthrough.output_devices.iter().enumerate() {
            if device.trim().is_empty() {
                return Err(ValidationError::BlankOptionalField {
                    target: format!("audio.passthrough.output_devices[{idx}]"),
                });
            }
        }

        if let Some(frames) = self.audio.passthrough.buffer_frames
            && !is_valid_buffer_frames(frames)
        {
            return Err(ValidationError::InvalidBufferSize {
                target: "audio.passthrough.buffer_frames".to_string(),
                frames,
            });
        }

        if !is_valid_volume(self.audio.passthrough.volume) {
            return Err(ValidationError::InvalidVolume {
                target: "audio.passthrough.volume".to_string(),
            });
        }

        if let Some(silence) = &self.silence_hotkey
            && silence.shortcut.trim().is_empty()
        {
            return Err(ValidationError::BlankHotkey {
                target: "silence_hotkey".to_string(),
            });
        }

        if let Some(silence_local) = &self.silence_local_hotkey
            && silence_local.shortcut.trim().is_empty()
        {
            return Err(ValidationError::BlankHotkey {
                target: "silence_local_hotkey".to_string(),
            });
        }

        if let Some(w) = &self.window {
            if !w.width.is_finite() || !(MIN_WINDOW_WIDTH..=MAX_WINDOW_DIM).contains(&w.width) {
                return Err(ValidationError::InvalidWindowGeometry {
                    reason: format!(
                        "width {} must be finite within {MIN_WINDOW_WIDTH}..={MAX_WINDOW_DIM}",
                        w.width
                    ),
                });
            }
            if !w.height.is_finite() || !(MIN_WINDOW_HEIGHT..=MAX_WINDOW_DIM).contains(&w.height) {
                return Err(ValidationError::InvalidWindowGeometry {
                    reason: format!(
                        "height {} must be finite within {MIN_WINDOW_HEIGHT}..={MAX_WINDOW_DIM}",
                        w.height
                    ),
                });
            }
            if let Some(x) = w.x
                && (!x.is_finite() || !(-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&x))
            {
                return Err(ValidationError::InvalidWindowGeometry {
                    reason: format!(
                        "x coordinate {x} must be finite within -{MAX_WINDOW_COORD}..={MAX_WINDOW_COORD}"
                    ),
                });
            }
            if let Some(y) = w.y
                && (!y.is_finite() || !(-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&y))
            {
                return Err(ValidationError::InvalidWindowGeometry {
                    reason: format!(
                        "y coordinate {y} must be finite within -{MAX_WINDOW_COORD}..={MAX_WINDOW_COORD}"
                    ),
                });
            }
        }

        let mut seen_page_ids = HashSet::with_capacity(self.pages.len());
        let mut seen_slot_ids = HashSet::with_capacity(self.total_slots());

        for (pi, page) in self.pages.iter().enumerate() {
            let trimmed_page_id = page.id.trim();
            if trimmed_page_id.is_empty() {
                return Err(ValidationError::EmptyPageId { index: pi });
            }
            if !seen_page_ids.insert(trimmed_page_id) {
                return Err(ValidationError::DuplicatePageId {
                    id: trimmed_page_id.to_string(),
                });
            }
            if page.name.trim().is_empty() {
                return Err(ValidationError::EmptyPageName {
                    id: trimmed_page_id.to_string(),
                });
            }
            if page.rows == 0 || page.cols == 0 {
                return Err(ValidationError::InvalidGridDimensions {
                    page_id: trimmed_page_id.to_string(),
                    rows: page.rows,
                    cols: page.cols,
                });
            }

            for (si, slot) in page.slots.iter().enumerate() {
                let trimmed_slot_id = slot.id.trim();
                if trimmed_slot_id.is_empty() {
                    return Err(ValidationError::EmptySlotId {
                        page_id: trimmed_page_id.to_string(),
                        index: si,
                    });
                }
                if !seen_slot_ids.insert(trimmed_slot_id) {
                    return Err(ValidationError::DuplicateSlotId {
                        id: trimmed_slot_id.to_string(),
                    });
                }
                if slot.label.trim().is_empty() {
                    return Err(ValidationError::EmptySlotLabel {
                        id: trimmed_slot_id.to_string(),
                    });
                }
                if let Some(audio_path) = &slot.audio_path
                    && is_blank_path(audio_path)
                {
                    return Err(ValidationError::BlankOptionalField {
                        target: format!("pages[{pi}].slots[{si}].audio_path"),
                    });
                }
                if let Some(hotkey) = &slot.hotkey
                    && hotkey.shortcut.trim().is_empty()
                {
                    return Err(ValidationError::BlankHotkey {
                        target: format!("pages[{pi}].slots[{si}].hotkey"),
                    });
                }
                if let Some(local_hotkey) = &slot.local_hotkey
                    && local_hotkey.shortcut.trim().is_empty()
                {
                    return Err(ValidationError::BlankHotkey {
                        target: format!("pages[{pi}].slots[{si}].local_hotkey"),
                    });
                }
                if !is_valid_volume(slot.volume) {
                    return Err(ValidationError::InvalidVolume {
                        target: format!("pages[{pi}].slots[{si}].volume"),
                    });
                }
                if let Some(trigger_id) = &slot.trigger_slot_id {
                    let trimmed_trigger = trigger_id.trim();
                    if trimmed_trigger.is_empty() {
                        return Err(ValidationError::BlankOptionalField {
                            target: format!("pages[{pi}].slots[{si}].trigger_slot_id"),
                        });
                    }
                    if trimmed_trigger == trimmed_slot_id {
                        return Err(ValidationError::SelfTriggerSlot {
                            slot_id: trimmed_slot_id.to_string(),
                        });
                    }
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(cfg.audio.output_device, None);
        assert_eq!(cfg.audio.master_volume, DEFAULT_VOLUME);
        assert!(cfg.pages.is_empty());
        assert_eq!(cfg.silence_hotkey, None);
        assert_eq!(cfg.silence_local_hotkey, None);
        assert_eq!(cfg.total_slots(), 0);
        assert_eq!(cfg.validate(), Ok(()));

        let page = Page::new("main", "Main");
        assert_eq!(page.rows, DEFAULT_PAGE_ROWS);
        assert_eq!(page.cols, DEFAULT_PAGE_COLS);
        assert!(page.slots.is_empty());
    }

    #[test]
    fn clamp_volume_handles_bounds_and_non_finite() {
        assert_eq!(clamp_volume(-0.5), MIN_VOLUME);
        assert_eq!(clamp_volume(0.0), 0.0);
        assert_eq!(clamp_volume(0.42), 0.42);
        assert_eq!(clamp_volume(1.0), 1.0);
        assert_eq!(clamp_volume(2.5), MAX_VOLUME);
        assert_eq!(clamp_volume(f32::NAN), DEFAULT_VOLUME);
        assert_eq!(clamp_volume(f32::INFINITY), DEFAULT_VOLUME);
        assert_eq!(clamp_volume(f32::NEG_INFINITY), DEFAULT_VOLUME);
    }

    #[test]
    fn normalize_trims_and_clamps_fields() {
        let mut slot1 = SoundSlot::new("  slot-1  ", "  Airhorn ");
        slot1.audio_path = Some(PathBuf::from("   "));
        slot1.hotkey = Some(HotkeyBinding::new("   "));
        slot1.volume = 1.75;

        let mut slot2 = SoundSlot::new("slot-2", "Bell");
        slot2.audio_path = Some(PathBuf::from("sounds/bell.wav"));
        slot2.hotkey = Some(HotkeyBinding::new("  Ctrl+2 "));

        let mut page = Page::new("  page-1 ", "  Main Page  ");
        page.slots = vec![slot1, slot2];

        let mut cfg = AppConfig {
            schema_version: CONFIG_SCHEMA_VERSION,
            audio: AudioRoutingConfig {
                output_device: Some("  Speakers  ".to_string()),
                master_volume: f32::NAN,
                ..Default::default()
            },
            pages: vec![page],
            silence_hotkey: Some(HotkeyBinding::new("  Escape  ")),
            silence_local_hotkey: Some(HotkeyBinding::new("  Backspace  ")),
            window: None,
            theme: ThemeMode::System,
            check_updates_on_startup: true,
            skipped_update_version: None,
            minimize_to_tray: false,
            close_to_tray: false,
        };

        cfg.normalize();

        assert_eq!(cfg.audio.output_device.as_deref(), Some("Speakers"));
        assert_eq!(cfg.audio.master_volume, DEFAULT_VOLUME);
        assert_eq!(cfg.silence_hotkey, Some(HotkeyBinding::new("Escape")));
        assert_eq!(
            cfg.silence_local_hotkey,
            Some(HotkeyBinding::new("Backspace"))
        );
        assert_eq!(cfg.pages[0].id, "page-1");
        assert_eq!(cfg.pages[0].name, "Main Page");
        assert_eq!(cfg.pages[0].slots[0].id, "slot-1");
        assert_eq!(cfg.pages[0].slots[0].label, "Airhorn");
        assert_eq!(cfg.pages[0].slots[0].audio_path, None);
        assert_eq!(cfg.pages[0].slots[0].hotkey, None);
        assert_eq!(cfg.pages[0].slots[0].volume, MAX_VOLUME);
        assert_eq!(
            cfg.pages[0].slots[1].audio_path,
            Some(PathBuf::from("sounds/bell.wav"))
        );
        assert_eq!(
            cfg.pages[0].slots[1].hotkey,
            Some(HotkeyBinding::new("Ctrl+2"))
        );
        assert_eq!(cfg.total_slots(), 2);
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn validate_rejects_unsupported_schema_version() {
        let mut cfg = AppConfig {
            schema_version: 0,
            ..Default::default()
        };
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::UnsupportedSchemaVersion {
                found: 0,
                supported: CONFIG_SCHEMA_VERSION,
            })
        );

        cfg.schema_version = CONFIG_SCHEMA_VERSION + 1;
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::UnsupportedSchemaVersion {
                found: CONFIG_SCHEMA_VERSION + 1,
                supported: CONFIG_SCHEMA_VERSION,
            })
        );
    }

    #[test]
    fn validate_rejects_invalid_volumes() {
        let mut cfg = AppConfig::default();
        cfg.audio.master_volume = -0.1;
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::InvalidVolume {
                target: "audio.master_volume".to_string(),
            })
        );

        cfg.audio.master_volume = f32::NAN;
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::InvalidVolume {
                target: "audio.master_volume".to_string(),
            })
        );

        cfg.audio.master_volume = 0.8;
        let mut slot = SoundSlot::new("s1", "Beep");
        slot.volume = 1.1;
        let mut page = Page::new("p1", "Page 1");
        page.slots.push(slot);
        cfg.pages.push(page);
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::InvalidVolume {
                target: "pages[0].slots[0].volume".to_string(),
            })
        );
    }

    #[test]
    fn validate_rejects_page_errors() {
        let cfg_empty_page_id = AppConfig {
            pages: vec![Page::new("  ", "Main")],
            ..Default::default()
        };
        assert_eq!(
            cfg_empty_page_id.validate(),
            Err(ValidationError::EmptyPageId { index: 0 })
        );

        let cfg_dup_page_id = AppConfig {
            pages: vec![Page::new("p1", "One"), Page::new(" p1 ", "Two")],
            ..Default::default()
        };
        assert_eq!(
            cfg_dup_page_id.validate(),
            Err(ValidationError::DuplicatePageId {
                id: "p1".to_string(),
            })
        );

        let cfg_empty_page_name = AppConfig {
            pages: vec![Page::new("p1", "   ")],
            ..Default::default()
        };
        assert_eq!(
            cfg_empty_page_name.validate(),
            Err(ValidationError::EmptyPageName {
                id: "p1".to_string(),
            })
        );

        let mut zero_rows = Page::new("p1", "One");
        zero_rows.rows = 0;
        let cfg_bad_dims = AppConfig {
            pages: vec![zero_rows],
            ..Default::default()
        };
        assert_eq!(
            cfg_bad_dims.validate(),
            Err(ValidationError::InvalidGridDimensions {
                page_id: "p1".to_string(),
                rows: 0,
                cols: DEFAULT_PAGE_COLS,
            })
        );
    }

    #[test]
    fn validate_rejects_slot_errors_including_cross_page_duplicates() {
        let mut page_empty_slot = Page::new("p1", "Page 1");
        page_empty_slot.slots.push(SoundSlot::new("  ", "Label"));
        let cfg_empty_slot = AppConfig {
            pages: vec![page_empty_slot],
            ..Default::default()
        };
        assert_eq!(
            cfg_empty_slot.validate(),
            Err(ValidationError::EmptySlotId {
                page_id: "p1".to_string(),
                index: 0,
            })
        );

        let mut p1 = Page::new("p1", "Page 1");
        p1.slots.push(SoundSlot::new("shared-slot", "One"));
        let mut p2 = Page::new("p2", "Page 2");
        p2.slots.push(SoundSlot::new(" shared-slot ", "Two"));
        let cfg_dup_slot = AppConfig {
            pages: vec![p1, p2],
            ..Default::default()
        };
        assert_eq!(
            cfg_dup_slot.validate(),
            Err(ValidationError::DuplicateSlotId {
                id: "shared-slot".to_string(),
            })
        );

        let mut p_empty_label = Page::new("p1", "Page 1");
        p_empty_label.slots.push(SoundSlot::new("s1", "   "));
        let cfg_empty_label = AppConfig {
            pages: vec![p_empty_label],
            ..Default::default()
        };
        assert_eq!(
            cfg_empty_label.validate(),
            Err(ValidationError::EmptySlotLabel {
                id: "s1".to_string(),
            })
        );
    }

    #[test]
    fn validate_rejects_blank_optional_fields_and_blank_hotkeys() {
        let cfg_blank_device = AppConfig {
            audio: AudioRoutingConfig {
                output_device: Some("   ".to_string()),
                master_volume: 1.0,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(
            cfg_blank_device.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "audio.output_device".to_string(),
            })
        );

        let cfg_blank_silence = AppConfig {
            silence_hotkey: Some(HotkeyBinding::new("   ")),
            ..Default::default()
        };
        assert_eq!(
            cfg_blank_silence.validate(),
            Err(ValidationError::BlankHotkey {
                target: "silence_hotkey".to_string(),
            })
        );

        let mut slot_blank_path = SoundSlot::new("s1", "One");
        slot_blank_path.audio_path = Some(PathBuf::from("  "));
        let mut p1 = Page::new("p1", "Page 1");
        p1.slots.push(slot_blank_path);
        let cfg_blank_path = AppConfig {
            pages: vec![p1],
            ..Default::default()
        };
        assert_eq!(
            cfg_blank_path.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "pages[0].slots[0].audio_path".to_string(),
            })
        );

        let mut slot_blank_hk = SoundSlot::new("s1", "One");
        slot_blank_hk.hotkey = Some(HotkeyBinding::new(""));
        let mut p2 = Page::new("p1", "Page 1");
        p2.slots.push(slot_blank_hk);
        let cfg_blank_hk = AppConfig {
            pages: vec![p2],
            ..Default::default()
        };
        assert_eq!(
            cfg_blank_hk.validate(),
            Err(ValidationError::BlankHotkey {
                target: "pages[0].slots[0].hotkey".to_string(),
            })
        );
    }

    #[test]
    fn phase1_legacy_json_deserializes_with_default_slot_fields() {
        let legacy_json = r#"{
            "schema_version": 1,
            "audio": { "output_device": null, "master_volume": 0.8 },
            "pages": [{
                "id": "p1",
                "name": "Main",
                "rows": 2,
                "cols": 2,
                "slots": [{
                    "id": "s1",
                    "label": "Airhorn",
                    "audio_path": "horn.wav",
                    "hotkey": null,
                    "volume": 0.9
                }]
            }]
        }"#;

        let cfg: AppConfig = serde_json::from_str(legacy_json).expect("deserialize legacy json");
        let slot = &cfg.pages[0].slots[0];
        assert!(!slot.looped);
        assert_eq!(slot.color, None);
        assert_eq!(slot.position, None);
        assert!(!slot.stop_others_on_play);
        assert_eq!(slot.trigger_slot_id, None);
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn sound_slot_new_fields_round_trip_json() {
        let mut slot = SoundSlot::new("s1", "Loop Pad");
        slot.looped = true;
        slot.color = Some([255, 128, 64, 200]);
        slot.position = Some(5);
        slot.stop_others_on_play = true;
        slot.trigger_slot_id = Some("s2".to_string());

        let mut page = Page::new("p1", "Main");
        page.slots.push(slot.clone());

        let cfg = AppConfig {
            pages: vec![page],
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).expect("serialize");
        let decoded: AppConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.pages[0].slots[0], slot);
    }

    #[test]
    fn normalize_and_validate_trigger_slot_id() {
        let mut s1 = SoundSlot::new("s1", "First");
        s1.trigger_slot_id = Some("   ".to_string());
        let mut s2 = SoundSlot::new("s2", "Second");
        s2.trigger_slot_id = Some("  s1  ".to_string());

        let mut page = Page::new("p1", "Main");
        page.slots = vec![s1, s2];
        let mut cfg = AppConfig {
            pages: vec![page],
            ..Default::default()
        };

        assert_eq!(
            cfg.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "pages[0].slots[0].trigger_slot_id".to_string(),
            })
        );

        cfg.normalize();
        assert_eq!(cfg.pages[0].slots[0].trigger_slot_id, None);
        assert_eq!(cfg.pages[0].slots[1].trigger_slot_id.as_deref(), Some("s1"));
        assert_eq!(cfg.validate(), Ok(()));

        // Self-trigger rejected
        cfg.pages[0].slots[0].trigger_slot_id = Some(" s1 ".to_string());
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::SelfTriggerSlot {
                slot_id: "s1".to_string(),
            })
        );

        // Missing target allowed (non-destructive startup)
        cfg.pages[0].slots[0].trigger_slot_id = Some("missing-slot".to_string());
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn resolve_page_grid_handles_mixed_positions_collisions_and_shrunk_grid() {
        let mut page = Page::new("p1", "Main");
        page.rows = 2;
        page.cols = 2; // 4 cells: 0, 1, 2, 3

        let mut s0 = SoundSlot::new("s0", "Auto 0");
        s0.position = None;

        let mut s1 = SoundSlot::new("s1", "Pinned 2");
        s1.position = Some(2);

        let mut s2 = SoundSlot::new("s2", "Colliding 2");
        s2.position = Some(2);

        let mut s3 = SoundSlot::new("s3", "Off-grid 5");
        s3.position = Some(5);

        let mut s4 = SoundSlot::new("s4", "Auto 4");
        s4.position = None;

        page.slots = vec![s0, s1, s2, s3, s4];
        let grid = resolve_page_grid(&page);

        // Pass 1 places s1 at cell 2.
        // Pass 2 places s0 at cell 0, s2 (colliding with s1) at cell 1, skips s3 (out-of-bounds 5 >= 4), places s4 at cell 3.
        assert_eq!(grid, vec![Some(0), Some(2), Some(1), Some(4)]);
        assert_eq!(page.slots.len(), 5);
    }

    #[test]
    fn phase5_legacy_json_and_round_trip() {
        let legacy = r#"{
            "schema_version": 1,
            "audio": { "output_device": "Speakers", "master_volume": 0.7 }
        }"#;
        let decoded: AppConfig = serde_json::from_str(legacy).expect("legacy json");
        assert!(decoded.audio.extra_output_devices.is_empty());
        assert_eq!(decoded.audio.output_buffer_frames, None);
        assert_eq!(decoded.audio.passthrough, InputPassthroughConfig::default());
        assert_eq!(decoded.validate(), Ok(()));

        let mut cfg = AppConfig::default();
        cfg.audio.output_device = Some("Speakers".to_string());
        cfg.audio.extra_output_devices =
            vec!["Virtual Cable".to_string(), "Headphones".to_string()];
        cfg.audio.output_buffer_frames = Some(512);
        cfg.audio.passthrough = InputPassthroughConfig {
            enabled: true,
            muted: true,
            input_device: Some("Mic".to_string()),
            output_devices: vec!["Virtual Cable".to_string()],
            buffer_frames: Some(256),
            volume: 0.85,
        };
        let json = serde_json::to_string(&cfg).expect("serialize");
        let round_tripped: AppConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(round_tripped, cfg);
        assert_eq!(round_tripped.validate(), Ok(()));
    }

    #[test]
    fn phase5_normalize_dedup_clamp_and_validate() {
        let mut cfg = AppConfig::default();
        cfg.audio.output_device = Some("  Speakers ".to_string());
        cfg.audio.extra_output_devices = vec![
            "  ".to_string(),
            "Speakers".to_string(),
            " Headphones ".to_string(),
            "Headphones".to_string(),
            "Virtual Cable".to_string(),
        ];
        cfg.audio.output_buffer_frames = Some(16);
        cfg.audio.passthrough = InputPassthroughConfig {
            enabled: true,
            muted: false,
            input_device: Some("  ".to_string()),
            output_devices: vec![" Cable ".to_string(), "".to_string(), "Cable".to_string()],
            buffer_frames: Some(0),
            volume: 2.0,
        };

        cfg.normalize();
        assert_eq!(cfg.audio.output_device.as_deref(), Some("Speakers"));
        assert_eq!(
            cfg.audio.extra_output_devices,
            vec!["Headphones".to_string(), "Virtual Cable".to_string()]
        );
        assert_eq!(cfg.audio.output_buffer_frames, Some(MIN_BUFFER_FRAMES));
        assert_eq!(cfg.audio.passthrough.input_device, None);
        assert_eq!(
            cfg.audio.passthrough.output_devices,
            vec!["Cable".to_string()]
        );
        assert_eq!(cfg.audio.passthrough.buffer_frames, None);
        assert_eq!(cfg.audio.passthrough.volume, MAX_VOLUME);
        assert_eq!(cfg.validate(), Ok(()));

        // Validation errors
        let mut bad = AppConfig::default();
        bad.audio.extra_output_devices = vec!["  ".to_string()];
        assert_eq!(
            bad.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "audio.extra_output_devices[0]".to_string(),
            })
        );

        bad.audio.extra_output_devices.clear();
        bad.audio.output_buffer_frames = Some(MAX_BUFFER_FRAMES + 1);
        assert_eq!(
            bad.validate(),
            Err(ValidationError::InvalidBufferSize {
                target: "audio.output_buffer_frames".to_string(),
                frames: MAX_BUFFER_FRAMES + 1,
            })
        );

        bad.audio.output_buffer_frames = None;
        bad.audio.passthrough.input_device = Some("   ".to_string());
        assert_eq!(
            bad.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "audio.passthrough.input_device".to_string(),
            })
        );

        bad.audio.passthrough.input_device = None;
        bad.audio.passthrough.output_devices = vec!["Ok".to_string(), "".to_string()];
        assert_eq!(
            bad.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "audio.passthrough.output_devices[1]".to_string(),
            })
        );

        bad.audio.passthrough.output_devices.clear();
        bad.audio.passthrough.buffer_frames = Some(12);
        assert_eq!(
            bad.validate(),
            Err(ValidationError::InvalidBufferSize {
                target: "audio.passthrough.buffer_frames".to_string(),
                frames: 12,
            })
        );

        bad.audio.passthrough.buffer_frames = None;
        bad.audio.passthrough.volume = f32::NAN;
        assert_eq!(
            bad.validate(),
            Err(ValidationError::InvalidVolume {
                target: "audio.passthrough.volume".to_string(),
            })
        );
    }

    #[test]
    fn phase6_window_geometry_legacy_json_and_round_trip() {
        let legacy = r#"{"schema_version": 1}"#;
        let decoded: AppConfig = serde_json::from_str(legacy).expect("legacy without window");
        assert_eq!(decoded.window, None);
        assert_eq!(decoded.validate(), Ok(()));

        let cfg = AppConfig {
            window: Some(WindowGeometry {
                x: Some(-800.0),
                y: Some(120.0),
                width: 1280.0,
                height: 800.0,
                maximized: true,
            }),
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).expect("serialize");
        let round_tripped: AppConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(round_tripped, cfg);
        assert_eq!(round_tripped.validate(), Ok(()));
    }

    #[test]
    fn phase6_window_geometry_normalize_and_validate() {
        let mut cfg = AppConfig {
            window: Some(WindowGeometry {
                x: Some(-32000.0),
                y: Some(f32::NAN),
                width: 100.0,
                height: 0.0,
                maximized: false,
            }),
            ..Default::default()
        };
        assert!(matches!(
            cfg.validate(),
            Err(ValidationError::InvalidWindowGeometry { .. })
        ));

        cfg.normalize();
        let w = cfg.window.as_ref().expect("window");
        assert_eq!(w.x, None);
        assert_eq!(w.y, None);
        assert_eq!(w.width, MIN_WINDOW_WIDTH);
        assert_eq!(w.height, DEFAULT_WINDOW_HEIGHT);
        assert_eq!(cfg.validate(), Ok(()));

        // Negative multi-monitor coordinates within bounds are preserved.
        cfg.window = Some(WindowGeometry {
            x: Some(-1200.0),
            y: Some(-200.0),
            width: f32::INFINITY,
            height: 900.0,
            maximized: true,
        });
        cfg.normalize();
        let w = cfg.window.as_ref().expect("window");
        assert_eq!(w.x, Some(-1200.0));
        assert_eq!(w.y, Some(-200.0));
        assert_eq!(w.width, DEFAULT_WINDOW_WIDTH);
        assert_eq!(w.height, 900.0);
        assert_eq!(cfg.validate(), Ok(()));

        // Out-of-bounds y coordinate fails validation.
        cfg.window.as_mut().unwrap().y = Some(MAX_WINDOW_COORD + 1.0);
        assert!(matches!(
            cfg.validate(),
            Err(ValidationError::InvalidWindowGeometry { .. })
        ));
    }
}
