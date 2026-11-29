use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui;

use crate::audio::{AudioCommand, AudioEngine, AudioEvent, OutputConfigRequest};
use crate::config::{load_startup_config, save_to_path};
use crate::hotkey::{
    HotkeyAction, HotkeyBackend, HotkeyRegistry, OsHotkeyBackend, clear_os_key_origins,
    consume_os_key_origin, format_hotkey_from_egui_with_origin, format_hotkey_from_text,
    install_windows_numpad_hook, parse_hotkey,
};
use crate::model::{
    AppConfig, DEFAULT_VOLUME, HotkeyBinding, INPUT_BUFFER_PRESETS, MAX_PAGE_GRID_DIM,
    MIN_PAGE_GRID_DIM, OUTPUT_BUFFER_PRESETS, Page, SoundSlot, clamp_volume, resolve_page_grid,
};

const AUDIO_EXTENSIONS: &[&str] = &["wav", "mp3", "ogg", "flac", "m4a", "aac", "opus"];
const MAX_TRIGGER_CHAIN_DEPTH: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyCaptureTarget {
    GlobalSilence,
    LocalSilence,
    SlotGlobal,
    SlotLocal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub page_index: usize,
    pub page_name: String,
    pub slot_id: String,
    pub label: String,
    pub global_hotkey: Option<String>,
    pub local_hotkey: Option<String>,
    pub has_audio: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSettingsState {
    pub page_index: usize,
    pub name: String,
    pub rows: u16,
    pub cols: u16,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlotEditorState {
    pub page_index: usize,
    pub cell_index: u16,
    pub slot_id: Option<String>,
    pub label: String,
    pub audio_path_text: String,
    pub hotkey_text: String,
    pub local_hotkey_text: String,
    pub volume: f32,
    pub looped: bool,
    pub stop_others_on_play: bool,
    pub trigger_slot_id: Option<String>,
    pub color: Option<[u8; 4]>,
    pub error: Option<String>,
}

pub struct SoundboardApp {
    pub config: AppConfig,
    pub config_path: Option<PathBuf>,
    pub config_warning: Option<String>,
    pub audio: Option<AudioEngine>,
    pub available_devices: Vec<String>,
    pub available_input_devices: Vec<String>,
    pub active_output_device: Option<String>,
    pub active_output_devices: Vec<String>,
    pub devices_loaded: bool,
    pub playing_slots: HashSet<String>,
    pub paused_slots: HashSet<String>,
    pub audio_warning: Option<String>,
    pub audio_error: Option<String>,
    pub passthrough_active: bool,
    pub passthrough_active_input: Option<String>,
    pub passthrough_active_outputs: Vec<String>,
    pub passthrough_warning: Option<String>,
    pub passthrough_error: Option<String>,
    pub routing_window_open: bool,
    pub active_page_index: usize,
    pub page_settings: Option<PageSettingsState>,
    pub slot_editor: Option<SlotEditorState>,
    pub hotkey_registry: HotkeyRegistry,
    pub hotkey_warnings: Vec<String>,
    pub silence_hotkey_text: String,
    pub silence_local_hotkey_text: String,
    pub capturing_hotkey: Option<HotkeyCaptureTarget>,
    pub search_query: String,
    pub selected_search_index: usize,
    focus_search_requested: bool,
    pub pending_key_origins_for_test: VecDeque<(egui::Key, bool)>,
}

impl Default for SoundboardApp {
    fn default() -> Self {
        Self::with_parts(AppConfig::default(), None, None, None)
    }
}

impl SoundboardApp {
    pub fn from_startup() -> Self {
        install_windows_numpad_hook();
        let (config, config_path, config_warning) = load_startup_config();
        let audio = Some(AudioEngine::spawn(config.audio.clone()));
        let mut app = Self::with_parts(config, config_path, config_warning, audio);
        match OsHotkeyBackend::new() {
            Ok(backend) => app.set_hotkey_backend(Box::new(backend)),
            Err(err) => app.hotkey_warnings.push(err),
        }
        app
    }

    pub fn with_parts(
        config: AppConfig,
        config_path: Option<PathBuf>,
        config_warning: Option<String>,
        audio: Option<AudioEngine>,
    ) -> Self {
        let active_output_device = config.audio.output_device.clone();
        let silence_hotkey_text = config
            .silence_hotkey
            .as_ref()
            .map(|h| h.shortcut.clone())
            .unwrap_or_default();
        let silence_local_hotkey_text = config
            .silence_local_hotkey
            .as_ref()
            .map(|h| h.shortcut.clone())
            .unwrap_or_default();
        let mut app = Self {
            config,
            config_path,
            config_warning,
            audio,
            available_devices: Vec::new(),
            available_input_devices: Vec::new(),
            active_output_device,
            active_output_devices: Vec::new(),
            devices_loaded: false,
            playing_slots: HashSet::new(),
            paused_slots: HashSet::new(),
            audio_warning: None,
            audio_error: None,
            passthrough_active: false,
            passthrough_active_input: None,
            passthrough_active_outputs: Vec::new(),
            passthrough_warning: None,
            passthrough_error: None,
            routing_window_open: false,
            active_page_index: 0,
            page_settings: None,
            slot_editor: None,
            hotkey_registry: HotkeyRegistry::without_backend(),
            hotkey_warnings: Vec::new(),
            silence_hotkey_text,
            silence_local_hotkey_text,
            capturing_hotkey: None,
            search_query: String::new(),
            selected_search_index: 0,
            focus_search_requested: false,
            pending_key_origins_for_test: VecDeque::new(),
        };
        app.sync_hotkeys();
        app
    }

    pub fn set_hotkey_backend(&mut self, backend: Box<dyn HotkeyBackend>) {
        self.hotkey_registry.set_backend(Some(backend));
        self.sync_hotkeys();
    }

    pub fn sync_hotkeys(&mut self) {
        self.hotkey_warnings = self.hotkey_registry.sync_with_config(&self.config).to_vec();
    }

    pub fn set_silence_hotkey(&mut self, shortcut: Option<&str>) -> Result<(), String> {
        let trimmed = shortcut.map(str::trim).filter(|s| !s.is_empty());
        if let Some(s) = trimmed {
            parse_hotkey(s)?;
            self.config.silence_hotkey = Some(HotkeyBinding::new(s));
            self.silence_hotkey_text = s.to_string();
        } else {
            self.config.silence_hotkey = None;
            self.silence_hotkey_text.clear();
        }
        self.persist_config();
        self.sync_hotkeys();
        Ok(())
    }

    pub fn set_silence_local_hotkey(&mut self, shortcut: Option<&str>) -> Result<(), String> {
        let trimmed = shortcut.map(str::trim).filter(|s| !s.is_empty());
        if let Some(s) = trimmed {
            parse_hotkey(s)?;
            self.config.silence_local_hotkey = Some(HotkeyBinding::new(s));
            self.silence_local_hotkey_text = s.to_string();
        } else {
            self.config.silence_local_hotkey = None;
            self.silence_local_hotkey_text.clear();
        }
        self.persist_config();
        self.sync_hotkeys();
        Ok(())
    }

    pub fn persist_config(&mut self) {
        self.config.normalize();
        if let Some(path) = &self.config_path
            && let Err(err) = save_to_path(path, &self.config)
        {
            self.config_warning = Some(format!("Failed to save config: {err}"));
        }
    }

    pub fn poll_audio_events(&mut self) {
        let Some(audio) = &self.audio else {
            return;
        };
        while let Some(event) = audio.try_recv_event() {
            match event {
                AudioEvent::DevicesUpdated {
                    devices,
                    input_devices,
                    active_device,
                    active_devices,
                } => {
                    self.available_devices = devices;
                    self.available_input_devices = input_devices;
                    self.active_output_device = active_device;
                    self.active_output_devices = active_devices;
                    self.devices_loaded = true;
                }
                AudioEvent::OutputDeviceChanged {
                    active,
                    active_devices,
                    warnings,
                    fallback_reason,
                    ..
                } => {
                    self.active_output_device = active;
                    self.active_output_devices = active_devices;
                    self.audio_warning = if !warnings.is_empty() {
                        Some(warnings.join(" | "))
                    } else {
                        fallback_reason
                    };
                    self.devices_loaded = true;
                }
                AudioEvent::PassthroughStatusChanged {
                    active,
                    active_input_device,
                    active_output_devices,
                    warnings,
                    error,
                } => {
                    self.passthrough_active = active;
                    self.passthrough_active_input = active_input_device;
                    self.passthrough_active_outputs = active_output_devices;
                    self.passthrough_warning = if warnings.is_empty() {
                        None
                    } else {
                        Some(warnings.join(" | "))
                    };
                    self.passthrough_error = error;
                }
                AudioEvent::PlaybackStarted { slot_id, .. } => {
                    self.paused_slots.remove(&slot_id);
                    self.playing_slots.insert(slot_id);
                    self.audio_error = None;
                }
                AudioEvent::PlaybackPaused { slot_id } => {
                    self.paused_slots.insert(slot_id);
                }
                AudioEvent::PlaybackResumed { slot_id } => {
                    self.paused_slots.remove(&slot_id);
                }
                AudioEvent::PlaybackStopped { slot_id } => {
                    self.playing_slots.remove(&slot_id);
                    self.paused_slots.remove(&slot_id);
                }
                AudioEvent::PlaybackError { slot_id, message } => {
                    if let Some(id) = slot_id {
                        self.playing_slots.remove(&id);
                        self.paused_slots.remove(&id);
                    }
                    self.audio_error = Some(message);
                }
            }
        }
    }

    fn next_page_id(&self) -> (String, usize) {
        let mut n = 1usize;
        loop {
            let candidate = format!("page-{n}");
            if !self.config.pages.iter().any(|p| p.id == candidate) {
                return (candidate, n);
            }
            n += 1;
        }
    }

    fn next_slot_id(&self) -> String {
        let mut n = 1usize;
        loop {
            let candidate = format!("slot-{n}");
            let exists = self
                .config
                .pages
                .iter()
                .any(|p| p.slots.iter().any(|s| s.id == candidate));
            if !exists {
                return candidate;
            }
            n += 1;
        }
    }

    pub fn add_page(&mut self, name: Option<&str>) -> usize {
        let (id, n) = self.next_page_id();
        let page_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Page {n}"));

        self.config.pages.push(Page::new(id, page_name));
        self.active_page_index = self.config.pages.len() - 1;
        self.persist_config();
        self.active_page_index
    }

    pub fn update_page(
        &mut self,
        page_idx: usize,
        name: &str,
        rows: u16,
        cols: u16,
    ) -> Result<(), String> {
        let Some(page) = self.config.pages.get_mut(page_idx) else {
            return Err("Page not found.".to_string());
        };
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Page name cannot be empty.".to_string());
        }

        let new_rows = rows.clamp(MIN_PAGE_GRID_DIM, MAX_PAGE_GRID_DIM);
        let new_cols = cols.clamp(MIN_PAGE_GRID_DIM, MAX_PAGE_GRID_DIM);
        let old_cols = page.cols;

        if old_cols > 0 && old_cols != new_cols {
            let new_total = new_rows.saturating_mul(new_cols);
            for slot in &mut page.slots {
                if let Some(pos) = slot.position {
                    let r = pos / old_cols;
                    let c = pos % old_cols;
                    if r < new_rows && c < new_cols {
                        slot.position = Some(r * new_cols + c);
                    } else {
                        slot.position = Some(new_total.saturating_add(pos));
                    }
                }
            }
        }

        page.name = trimmed.to_string();
        page.rows = new_rows;
        page.cols = new_cols;
        self.persist_config();
        Ok(())
    }

    fn clear_dangling_triggers(&mut self, removed_ids: &[String]) {
        if removed_ids.is_empty() {
            return;
        }
        for page in &mut self.config.pages {
            for slot in &mut page.slots {
                if let Some(ref trig) = slot.trigger_slot_id
                    && removed_ids.iter().any(|id| id == trig)
                {
                    slot.trigger_slot_id = None;
                }
            }
        }
    }

    pub fn remove_page(&mut self, page_idx: usize) {
        if page_idx >= self.config.pages.len() {
            return;
        }

        let slot_ids: Vec<String> = self.config.pages[page_idx]
            .slots
            .iter()
            .map(|s| s.id.clone())
            .collect();
        for slot_id in &slot_ids {
            if self.playing_slots.contains(slot_id) {
                self.stop_slot(slot_id);
                self.playing_slots.remove(slot_id);
                self.paused_slots.remove(slot_id);
            }
        }

        self.config.pages.remove(page_idx);
        self.clear_dangling_triggers(&slot_ids);

        if self.config.pages.is_empty() {
            self.active_page_index = 0;
        } else if page_idx < self.active_page_index {
            self.active_page_index -= 1;
        } else if self.active_page_index >= self.config.pages.len() {
            self.active_page_index = self.config.pages.len() - 1;
        }

        if let Some(ps) = &mut self.page_settings {
            if ps.page_index == page_idx {
                self.page_settings = None;
            } else if ps.page_index > page_idx {
                ps.page_index -= 1;
            }
        }
        if let Some(se) = &mut self.slot_editor {
            if se.page_index == page_idx {
                self.slot_editor = None;
            } else if se.page_index > page_idx {
                se.page_index -= 1;
            }
        }

        self.persist_config();
        self.sync_hotkeys();
    }

    pub fn derive_label_from_path(path: &Path) -> String {
        path.file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| "Sound".to_string())
    }

    pub fn assign_audio_file_to_cell(&mut self, page_idx: usize, cell_idx: u16, path: PathBuf) {
        let Some(page) = self.config.pages.get(page_idx) else {
            return;
        };
        let grid = resolve_page_grid(page);
        let existing_slot_idx = grid.get(usize::from(cell_idx)).copied().flatten();

        if let Some(slot_idx) = existing_slot_idx {
            let slot = &mut self.config.pages[page_idx].slots[slot_idx];
            slot.audio_path = Some(path);
            slot.position = Some(cell_idx);
        } else {
            let id = self.next_slot_id();
            let label = Self::derive_label_from_path(&path);
            let mut slot = SoundSlot::new(id, label);
            slot.position = Some(cell_idx);
            slot.audio_path = Some(path);
            self.config.pages[page_idx].slots.push(slot);
        }

        self.persist_config();
    }

    pub fn open_page_settings(&mut self, page_idx: usize) {
        let Some(page) = self.config.pages.get(page_idx) else {
            return;
        };
        self.page_settings = Some(PageSettingsState {
            page_index: page_idx,
            name: page.name.clone(),
            rows: page.rows,
            cols: page.cols,
            error: None,
        });
    }

    pub fn open_slot_editor(&mut self, page_idx: usize, cell_idx: u16) {
        let Some(page) = self.config.pages.get(page_idx) else {
            return;
        };
        let grid = resolve_page_grid(page);
        let existing = grid
            .get(usize::from(cell_idx))
            .copied()
            .flatten()
            .and_then(|idx| page.slots.get(idx));

        self.slot_editor = Some(match existing {
            Some(slot) => SlotEditorState {
                page_index: page_idx,
                cell_index: cell_idx,
                slot_id: Some(slot.id.clone()),
                label: slot.label.clone(),
                audio_path_text: slot
                    .audio_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                hotkey_text: slot
                    .hotkey
                    .as_ref()
                    .map(|h| h.shortcut.clone())
                    .unwrap_or_default(),
                local_hotkey_text: slot
                    .local_hotkey
                    .as_ref()
                    .map(|h| h.shortcut.clone())
                    .unwrap_or_default(),
                volume: slot.volume,
                looped: slot.looped,
                stop_others_on_play: slot.stop_others_on_play,
                trigger_slot_id: slot.trigger_slot_id.clone(),
                color: slot.color,
                error: None,
            },
            None => SlotEditorState {
                page_index: page_idx,
                cell_index: cell_idx,
                slot_id: None,
                label: format!("Slot {}", usize::from(cell_idx) + 1),
                audio_path_text: String::new(),
                hotkey_text: String::new(),
                local_hotkey_text: String::new(),
                volume: DEFAULT_VOLUME,
                looped: false,
                stop_others_on_play: false,
                trigger_slot_id: None,
                color: None,
                error: None,
            },
        });
    }

    pub fn save_slot_editor(&mut self) -> Result<(), String> {
        let Some(mut editor) = self.slot_editor.take() else {
            return Ok(());
        };

        let trimmed_label = editor.label.trim().to_string();
        if trimmed_label.is_empty() {
            let msg = "Slot label cannot be empty.".to_string();
            editor.error = Some(msg.clone());
            self.slot_editor = Some(editor);
            return Err(msg);
        }

        if editor.page_index >= self.config.pages.len() {
            return Err("Target page no longer exists.".to_string());
        }

        let volume = clamp_volume(editor.volume);
        let audio_path = {
            let trimmed = editor.audio_path_text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(PathBuf::from(trimmed))
            }
        };

        let hotkey = {
            let trimmed = editor.hotkey_text.trim();
            if trimmed.is_empty() {
                None
            } else {
                if let Err(err) = parse_hotkey(trimmed) {
                    editor.error = Some(err.clone());
                    self.slot_editor = Some(editor);
                    return Err(err);
                }
                Some(HotkeyBinding::new(trimmed))
            }
        };

        let local_hotkey = {
            let trimmed = editor.local_hotkey_text.trim();
            if trimmed.is_empty() {
                None
            } else {
                if let Err(err) = parse_hotkey(trimmed) {
                    editor.error = Some(err.clone());
                    self.slot_editor = Some(editor);
                    return Err(err);
                }
                Some(HotkeyBinding::new(trimmed))
            }
        };

        let trigger_slot_id = editor
            .trigger_slot_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let (Some(slot_id), Some(trig_id)) = (&editor.slot_id, &trigger_slot_id)
            && trig_id == slot_id
        {
            let msg = "A slot cannot trigger itself.".to_string();
            editor.error = Some(msg.clone());
            self.slot_editor = Some(editor);
            return Err(msg);
        }

        let updated_existing = if let Some(ref slot_id) = editor.slot_id
            && let Some(slot) = self.config.pages[editor.page_index]
                .slots
                .iter_mut()
                .find(|s| s.id == *slot_id)
        {
            slot.label = trimmed_label.clone();
            slot.audio_path = audio_path.clone();
            slot.hotkey = hotkey.clone();
            slot.local_hotkey = local_hotkey.clone();
            slot.volume = volume;
            slot.looped = editor.looped;
            slot.stop_others_on_play = editor.stop_others_on_play;
            slot.trigger_slot_id = trigger_slot_id.clone();
            slot.color = editor.color;
            slot.position = Some(editor.cell_index);
            if self.playing_slots.contains(slot_id)
                && let Some(audio) = &self.audio
            {
                let _ = audio.send(AudioCommand::SetSlotVolume {
                    slot_id: slot_id.clone(),
                    volume,
                });
            }
            true
        } else {
            false
        };

        if !updated_existing {
            let id = self.next_slot_id();
            let mut slot = SoundSlot::new(id, trimmed_label);
            slot.audio_path = audio_path;
            slot.hotkey = hotkey;
            slot.local_hotkey = local_hotkey;
            slot.volume = volume;
            slot.looped = editor.looped;
            slot.stop_others_on_play = editor.stop_others_on_play;
            slot.trigger_slot_id = trigger_slot_id;
            slot.color = editor.color;
            slot.position = Some(editor.cell_index);
            self.config.pages[editor.page_index].slots.push(slot);
        }

        if matches!(
            self.capturing_hotkey,
            Some(HotkeyCaptureTarget::SlotGlobal | HotkeyCaptureTarget::SlotLocal)
        ) {
            self.capturing_hotkey = None;
        }
        self.persist_config();
        self.sync_hotkeys();
        Ok(())
    }

    pub fn clear_slot_at(&mut self, page_idx: usize, cell_idx: u16) {
        let Some(page) = self.config.pages.get(page_idx) else {
            return;
        };
        let grid = resolve_page_grid(page);
        let Some(slot_idx) = grid.get(usize::from(cell_idx)).copied().flatten() else {
            return;
        };

        let slot_id = self.config.pages[page_idx].slots[slot_idx].id.clone();
        if self.playing_slots.contains(&slot_id) {
            self.stop_slot(&slot_id);
        }
        self.config.pages[page_idx].slots.remove(slot_idx);
        if matches!(
            self.capturing_hotkey,
            Some(HotkeyCaptureTarget::SlotGlobal | HotkeyCaptureTarget::SlotLocal)
        ) {
            self.capturing_hotkey = None;
        }
        self.clear_dangling_triggers(&[slot_id]);
        self.persist_config();
        self.sync_hotkeys();
    }

    pub fn toggle_slot_loop(&mut self, page_idx: usize, cell_idx: u16) {
        let Some(page) = self.config.pages.get(page_idx) else {
            return;
        };
        let grid = resolve_page_grid(page);
        let Some(slot_idx) = grid.get(usize::from(cell_idx)).copied().flatten() else {
            return;
        };
        let slot = &mut self.config.pages[page_idx].slots[slot_idx];
        slot.looped = !slot.looped;
        self.persist_config();
    }

    pub fn play_slot(&mut self, slot_id: &str) {
        let mut visited = HashSet::new();
        self.play_slot_with_visited(slot_id, &mut visited, 0);
    }

    fn play_slot_with_visited(
        &mut self,
        slot_id: &str,
        visited: &mut HashSet<String>,
        depth: usize,
    ) {
        if depth >= MAX_TRIGGER_CHAIN_DEPTH || !visited.insert(slot_id.to_string()) {
            return;
        }

        let found = self
            .config
            .pages
            .iter()
            .flat_map(|p| p.slots.iter())
            .find(|s| s.id == slot_id)
            .cloned();

        let Some(slot) = found else {
            return;
        };

        let Some(path) = slot.audio_path else {
            self.audio_error = Some(format!("Slot '{}' has no audio file assigned.", slot.label));
            return;
        };

        if slot.stop_others_on_play {
            self.silence_all();
        }

        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::Play {
                slot_id: slot.id,
                path,
                volume: slot.volume,
                looped: slot.looped,
            })
        {
            self.audio_error = Some(err);
        }

        if let Some(next_id) = slot.trigger_slot_id {
            self.play_slot_with_visited(&next_id, visited, depth + 1);
        }
    }

    pub fn search_matches(&self) -> Vec<SearchMatch> {
        let query = self.search_query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }

        let mut ranked: Vec<((u8, u8, usize, usize), SearchMatch)> = Vec::new();
        for (page_index, page) in self.config.pages.iter().enumerate() {
            let page_lower = page.name.to_lowercase();
            for (slot_index, slot) in page.slots.iter().enumerate() {
                let label_lower = slot.label.to_lowercase();
                let global_hotkey_str = slot.hotkey.as_ref().map(|h| h.shortcut.clone());
                let global_hotkey_lower = global_hotkey_str.as_deref().unwrap_or("").to_lowercase();
                let local_hotkey_str = slot.local_hotkey.as_ref().map(|h| h.shortcut.clone());
                let local_hotkey_lower = local_hotkey_str.as_deref().unwrap_or("").to_lowercase();

                if !label_lower.contains(&query)
                    && !page_lower.contains(&query)
                    && !global_hotkey_lower.contains(&query)
                    && !local_hotkey_lower.contains(&query)
                {
                    continue;
                }

                let has_audio = slot.audio_path.is_some();
                let has_audio_rank = if has_audio { 0 } else { 1 };
                let match_rank = if label_lower == query {
                    0
                } else if label_lower.starts_with(&query) {
                    1
                } else if label_lower.contains(&query) {
                    2
                } else {
                    3
                };

                ranked.push((
                    (has_audio_rank, match_rank, page_index, slot_index),
                    SearchMatch {
                        page_index,
                        page_name: page.name.clone(),
                        slot_id: slot.id.clone(),
                        label: slot.label.clone(),
                        global_hotkey: global_hotkey_str,
                        local_hotkey: local_hotkey_str,
                        has_audio,
                    },
                ));
            }
        }

        ranked.sort_by_key(|(rank, _)| *rank);
        ranked.into_iter().map(|(_, m)| m).collect()
    }

    pub fn set_search_query(&mut self, query: impl Into<String>) {
        self.search_query = query.into();
        self.selected_search_index = 0;
    }

    pub fn move_search_selection(&mut self, delta: isize) {
        let len = self.search_matches().len();
        if len == 0 {
            self.selected_search_index = 0;
            return;
        }
        let current = self.selected_search_index.min(len - 1) as isize;
        let next = (current + delta).clamp(0, (len - 1) as isize) as usize;
        self.selected_search_index = next;
    }

    pub fn play_selected_search_match(&mut self) -> bool {
        let matches = self.search_matches();
        if matches.is_empty() {
            return false;
        }
        let idx = self.selected_search_index.min(matches.len() - 1);
        let slot_id = matches[idx].slot_id.clone();
        self.play_slot(&slot_id);
        true
    }

    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.selected_search_index = 0;
    }

    pub fn toggle_pause_resume(&mut self, slot_id: &str) {
        if !self.playing_slots.contains(slot_id) {
            return;
        }
        let Some(audio) = &self.audio else {
            return;
        };
        let cmd = if self.paused_slots.contains(slot_id) {
            AudioCommand::Resume {
                slot_id: slot_id.to_string(),
            }
        } else {
            AudioCommand::Pause {
                slot_id: slot_id.to_string(),
            }
        };
        if let Err(err) = audio.send(cmd) {
            self.audio_error = Some(err);
        }
    }

    pub fn stop_slot(&mut self, slot_id: &str) {
        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::Stop {
                slot_id: slot_id.to_string(),
            })
        {
            self.audio_error = Some(err);
        }
    }

    pub fn silence_all(&mut self) {
        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::SilenceAll)
        {
            self.audio_error = Some(err);
        }
    }

    pub fn select_output_device(&mut self, device_name: Option<String>) {
        let extras = self.config.audio.extra_output_devices.clone();
        let buffer_frames = self.config.audio.output_buffer_frames;
        self.set_output_routing(device_name, extras, buffer_frames);
    }

    pub fn set_output_routing(
        &mut self,
        primary: Option<String>,
        extras: Vec<String>,
        buffer_frames: Option<u32>,
    ) {
        self.config.audio.output_device = primary;
        self.config.audio.extra_output_devices = extras;
        self.config.audio.output_buffer_frames = buffer_frames;
        self.persist_config();

        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::ConfigureOutputs(OutputConfigRequest {
                primary: self.config.audio.output_device.clone(),
                extras: self.config.audio.extra_output_devices.clone(),
                buffer_frames: self.config.audio.output_buffer_frames,
            }))
        {
            self.audio_error = Some(err);
        }
    }

    pub fn toggle_extra_output_device(&mut self, device_name: &str) {
        let trimmed = device_name.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut extras = self.config.audio.extra_output_devices.clone();
        if let Some(pos) = extras.iter().position(|d| d == trimmed) {
            extras.remove(pos);
        } else {
            extras.push(trimmed.to_string());
        }
        let primary = self.config.audio.output_device.clone();
        let buffer_frames = self.config.audio.output_buffer_frames;
        self.set_output_routing(primary, extras, buffer_frames);
    }

    pub fn set_output_buffer_frames(&mut self, buffer_frames: Option<u32>) {
        let primary = self.config.audio.output_device.clone();
        let extras = self.config.audio.extra_output_devices.clone();
        self.set_output_routing(primary, extras, buffer_frames);
    }

    fn send_passthrough_config(&mut self) {
        self.persist_config();
        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::ConfigurePassthrough(
                self.config.audio.passthrough.clone(),
            ))
        {
            self.passthrough_error = Some(err);
        }
    }

    pub fn set_passthrough_enabled(&mut self, enabled: bool) {
        self.config.audio.passthrough.enabled = enabled;
        self.send_passthrough_config();
    }

    pub fn set_passthrough_muted(&mut self, muted: bool) {
        self.config.audio.passthrough.muted = muted;
        self.persist_config();
        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::SetPassthroughMuted { muted })
        {
            self.passthrough_error = Some(err);
        }
    }

    pub fn set_passthrough_input_device(&mut self, device_name: Option<String>) {
        self.config.audio.passthrough.input_device = device_name;
        self.send_passthrough_config();
    }

    pub fn toggle_passthrough_output_device(&mut self, device_name: &str) {
        let trimmed = device_name.trim();
        if trimmed.is_empty() {
            return;
        }
        let outputs = &mut self.config.audio.passthrough.output_devices;
        if let Some(pos) = outputs.iter().position(|d| d == trimmed) {
            outputs.remove(pos);
        } else {
            outputs.push(trimmed.to_string());
        }
        self.send_passthrough_config();
    }

    pub fn set_passthrough_buffer_frames(&mut self, buffer_frames: Option<u32>) {
        self.config.audio.passthrough.buffer_frames = buffer_frames;
        self.send_passthrough_config();
    }

    pub fn set_passthrough_volume(&mut self, volume: f32, persist: bool) {
        let clamped = clamp_volume(volume);
        self.config.audio.passthrough.volume = clamped;
        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::SetPassthroughVolume { volume: clamped })
        {
            self.passthrough_error = Some(err);
        }
        if persist {
            self.persist_config();
        }
    }

    pub fn set_master_volume(&mut self, volume: f32, persist: bool) {
        let clamped = clamp_volume(volume);
        self.config.audio.master_volume = clamped;
        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::SetMasterVolume { volume: clamped })
        {
            self.audio_error = Some(err);
        }
        if persist {
            self.persist_config();
        }
    }

    pub fn refresh_devices(&self) {
        if let Some(audio) = &self.audio {
            let _ = audio.send(AudioCommand::RefreshDevices);
        }
    }

    fn pick_audio_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("Audio", AUDIO_EXTENSIONS)
            .set_title("Select Audio File")
            .pick_file()
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Silence (Stop All)").clicked() {
                    self.silence_all();
                }

                ui.separator();

                ui.label("Output:");
                let mut selected_device = self.config.audio.output_device.clone();
                let selected_label = selected_device
                    .as_deref()
                    .or(self.active_output_device.as_deref())
                    .unwrap_or("System Default");

                egui::ComboBox::from_id_salt("output_device")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut selected_device, None, "System Default");
                        for device in &self.available_devices {
                            ui.selectable_value(
                                &mut selected_device,
                                Some(device.clone()),
                                device.as_str(),
                            );
                        }
                    });

                if selected_device != self.config.audio.output_device {
                    self.select_output_device(selected_device);
                }

                if ui.button("Refresh").clicked() {
                    self.refresh_devices();
                }

                let extra_count = self.config.audio.extra_output_devices.len();
                let routing_label = if extra_count > 0 {
                    format!("Routing (+{extra_count})")
                } else {
                    "Routing".to_string()
                };
                if ui
                    .selectable_label(self.routing_window_open, routing_label)
                    .clicked()
                {
                    self.routing_window_open = !self.routing_window_open;
                }

                if self.config.audio.passthrough.enabled {
                    let muted = self.config.audio.passthrough.muted;
                    let mic_label = if muted { "Mic: Muted" } else { "Mic: Live" };
                    if ui.selectable_label(!muted, mic_label).clicked() {
                        self.set_passthrough_muted(!muted);
                    }
                }

                ui.separator();

                let mut vol = self.config.audio.master_volume;
                let resp = ui.add(
                    egui::Slider::new(&mut vol, 0.0..=1.0)
                        .text("Master")
                        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32)),
                );
                if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                    self.set_master_volume(vol, true);
                } else if resp.changed() {
                    self.set_master_volume(vol, false);
                }

                ui.separator();

                let search_id = egui::Id::unique("quick_search_input");
                let search_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .id(search_id)
                        .desired_width(150.0)
                        .hint_text("Search (Ctrl+F)"),
                );
                if search_resp.changed() {
                    self.selected_search_index = 0;
                }
                if self.focus_search_requested {
                    search_resp.request_focus();
                    self.focus_search_requested = false;
                }
                if !self.search_query.is_empty() && ui.small_button("×").clicked() {
                    self.clear_search();
                }

                ui.separator();

                ui.label("Global Silence:");
                let global_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.silence_hotkey_text)
                        .id(egui::Id::unique("global_silence_hotkey_input"))
                        .desired_width(85.0)
                        .hint_text("e.g. Ctrl+F12"),
                );
                let global_listening =
                    self.capturing_hotkey == Some(HotkeyCaptureTarget::GlobalSilence);
                if ui
                    .small_button(if global_listening {
                        "Listening..."
                    } else {
                        "Record"
                    })
                    .clicked()
                {
                    ui.ctx().memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                    self.capturing_hotkey = if global_listening {
                        None
                    } else {
                        Some(HotkeyCaptureTarget::GlobalSilence)
                    };
                }
                let global_enter =
                    global_resp.lost_focus() && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                if ui.small_button("Set").clicked() || global_enter {
                    let text = self.silence_hotkey_text.clone();
                    if let Err(err) = self.set_silence_hotkey(Some(&text)) {
                        self.hotkey_warnings.push(err);
                    }
                    ui.ctx().memory_mut(|m| m.surrender_focus(global_resp.id));
                }
                if self.config.silence_hotkey.is_some() && ui.small_button("Clear").clicked() {
                    let _ = self.set_silence_hotkey(None);
                }

                ui.separator();

                ui.label("Local Silence:");
                let local_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.silence_local_hotkey_text)
                        .id(egui::Id::unique("local_silence_hotkey_input"))
                        .desired_width(85.0)
                        .hint_text("e.g. Escape"),
                );
                let local_listening =
                    self.capturing_hotkey == Some(HotkeyCaptureTarget::LocalSilence);
                if ui
                    .small_button(if local_listening {
                        "Listening..."
                    } else {
                        "Record"
                    })
                    .clicked()
                {
                    ui.ctx().memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                    self.capturing_hotkey = if local_listening {
                        None
                    } else {
                        Some(HotkeyCaptureTarget::LocalSilence)
                    };
                }
                let local_enter =
                    local_resp.lost_focus() && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                if ui.small_button("Set").clicked() || local_enter {
                    let text = self.silence_local_hotkey_text.clone();
                    if let Err(err) = self.set_silence_local_hotkey(Some(&text)) {
                        self.hotkey_warnings.push(err);
                    }
                    ui.ctx().memory_mut(|m| m.surrender_focus(local_resp.id));
                }
                if self.config.silence_local_hotkey.is_some() && ui.small_button("Clear").clicked()
                {
                    let _ = self.set_silence_local_hotkey(None);
                }
            });

            if let Some(warning) = self.config_warning.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warning);
                    if ui.small_button("Dismiss").clicked() {
                        self.config_warning = None;
                    }
                });
            }

            if !self.hotkey_warnings.is_empty() {
                let warnings = self.hotkey_warnings.clone();
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warnings.join(" | "));
                    if ui.small_button("Dismiss").clicked() {
                        self.hotkey_warnings.clear();
                    }
                });
            }

            if let Some(warning) = self.audio_warning.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warning);
                    if ui.small_button("Dismiss").clicked() {
                        self.audio_warning = None;
                    }
                });
            }

            if let Some(warning) = self.passthrough_warning.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warning);
                    if ui.small_button("Dismiss").clicked() {
                        self.passthrough_warning = None;
                    }
                });
            }

            if let Some(err) = self.passthrough_error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                    if ui.small_button("Dismiss").clicked() {
                        self.passthrough_error = None;
                    }
                });
            }

            if let Some(err) = self.audio_error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                    if ui.small_button("Dismiss").clicked() {
                        self.audio_error = None;
                    }
                });
            }
        });
    }

    fn render_quick_search_results(&mut self, ui: &mut egui::Ui) {
        if self.search_query.trim().is_empty() {
            return;
        }
        let matches = self.search_matches();
        let selected_idx = if matches.is_empty() {
            0
        } else {
            self.selected_search_index.min(matches.len() - 1)
        };
        let mut clicked_slot: Option<String> = None;

        egui::Panel::top("quick_search_results").show(ui, |ui| {
            if matches.is_empty() {
                ui.label("No matching sounds.");
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for (idx, m) in matches.iter().take(8).enumerate() {
                    let mut text = format!("{} ({})", m.label, m.page_name);
                    if let Some(hk) = &m.global_hotkey {
                        text.push_str(&format!(" [G: {hk}]"));
                    }
                    if let Some(lhk) = &m.local_hotkey {
                        text.push_str(&format!(" [L: {lhk}]"));
                    }
                    if !m.has_audio {
                        text.push_str(" [NO FILE]");
                    }
                    if ui.selectable_label(idx == selected_idx, text).clicked() {
                        clicked_slot = Some(m.slot_id.clone());
                    }
                }
            });
        });

        if let Some(slot_id) = clicked_slot {
            self.play_slot(&slot_id);
            self.clear_search();
        }
    }

    fn render_page_tabs(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("page_tabs").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (idx, page) in self.config.pages.iter().enumerate() {
                    if ui
                        .selectable_label(self.active_page_index == idx, &page.name)
                        .clicked()
                    {
                        self.active_page_index = idx;
                    }
                }

                if ui.button("+ Add Page").clicked() {
                    self.add_page(None);
                }

                if !self.config.pages.is_empty() && ui.button("Page Settings").clicked() {
                    self.open_page_settings(self.active_page_index);
                }
            });
        });
    }

    fn render_central_grid(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            if self.config.pages.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.heading("No pages yet");
                        ui.label("Create a page to start adding sound pads.");
                        if ui.button("+ Create Page").clicked() {
                            self.add_page(None);
                        }
                    });
                });
                return;
            }

            if self.active_page_index >= self.config.pages.len() {
                self.active_page_index = self.config.pages.len() - 1;
            }
            let page_idx = self.active_page_index;

            let (dropped_paths, is_hovering_files, pointer_pos) = ui.ctx().input(|i| {
                let dropped: Vec<PathBuf> = i
                    .raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect();
                let hovering = !i.raw.hovered_files.is_empty();
                let pos = i.pointer.hover_pos().or_else(|| i.pointer.interact_pos());
                (dropped, hovering, pos)
            });

            let page = self.config.pages[page_idx].clone();
            let grid = resolve_page_grid(&page);
            let mut cell_rects: Vec<(u16, egui::Rect)> = Vec::with_capacity(grid.len());

            enum GridAction {
                Play(String),
                TogglePause(String),
                Stop(String),
                ToggleLoop(u16),
                OpenEditor(u16),
                ClearSlot(u16),
                AssignPickedFile(u16, PathBuf),
            }
            let mut action: Option<GridAction> = None;

            egui::ScrollArea::both().show(ui, |ui| {
                egui::Grid::new("sound_grid")
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for row in 0..page.rows {
                            for col in 0..page.cols {
                                let cell_idx = row * page.cols + col;
                                let slot = grid
                                    .get(usize::from(cell_idx))
                                    .copied()
                                    .flatten()
                                    .and_then(|s_idx| page.slots.get(s_idx));

                                ui.vertical(|ui| {
                                    let is_playing =
                                        slot.is_some_and(|s| self.playing_slots.contains(&s.id));
                                    let is_paused =
                                        slot.is_some_and(|s| self.paused_slots.contains(&s.id));

                                    let button_text = match slot {
                                        Some(s) => {
                                            let mut tags: Vec<String> = Vec::new();
                                            if is_paused {
                                                tags.push("PAUSED".to_string());
                                            } else if is_playing {
                                                tags.push("PLAYING".to_string());
                                            }
                                            if s.looped {
                                                tags.push("LOOP".to_string());
                                            }
                                            if let Some(hk) = &s.hotkey {
                                                tags.push(format!("G: {}", hk.shortcut));
                                            }
                                            if let Some(lhk) = &s.local_hotkey {
                                                tags.push(format!("L: {}", lhk.shortcut));
                                            }
                                            match &s.audio_path {
                                                Some(p) if !p.exists() => {
                                                    tags.push("MISSING".to_string())
                                                }
                                                None => tags.push("NO FILE".to_string()),
                                                Some(_) => {}
                                            }
                                            if tags.is_empty() {
                                                s.label.clone()
                                            } else {
                                                format!("{}\n[{}]", s.label, tags.join(" | "))
                                            }
                                        }
                                        None => "Empty\n(Click or Drop)".to_string(),
                                    };

                                    let mut btn = egui::Button::new(button_text)
                                        .min_size(egui::vec2(140.0, 80.0));
                                    if let Some(s) = slot
                                        && let Some([r, g, b, a]) = s.color
                                    {
                                        btn = btn.fill(egui::Color32::from_rgba_unmultiplied(
                                            r, g, b, a,
                                        ));
                                    }

                                    let resp = ui.add(btn);
                                    cell_rects.push((cell_idx, resp.rect));

                                    if is_hovering_files
                                        && pointer_pos.is_some_and(|p| resp.rect.contains(p))
                                    {
                                        ui.painter().rect_stroke(
                                            resp.rect,
                                            4.0,
                                            egui::Stroke::new(2.0, egui::Color32::LIGHT_BLUE),
                                            egui::StrokeKind::Inside,
                                        );
                                    }

                                    if resp.clicked() {
                                        if let Some(s) = slot
                                            && s.audio_path.is_some()
                                        {
                                            action = Some(GridAction::Play(s.id.clone()));
                                        } else if let Some(path) = Self::pick_audio_file() {
                                            action =
                                                Some(GridAction::AssignPickedFile(cell_idx, path));
                                        }
                                    }

                                    resp.context_menu(|ui| {
                                        if ui.button("Edit Slot").clicked() {
                                            action = Some(GridAction::OpenEditor(cell_idx));
                                            ui.close();
                                        }
                                        if ui.button("Pick Audio File...").clicked() {
                                            if let Some(path) = Self::pick_audio_file() {
                                                action = Some(GridAction::AssignPickedFile(
                                                    cell_idx, path,
                                                ));
                                            }
                                            ui.close();
                                        }
                                        if slot.is_some() {
                                            if ui.button("Toggle Loop").clicked() {
                                                action = Some(GridAction::ToggleLoop(cell_idx));
                                                ui.close();
                                            }
                                            if ui.button("Clear Slot").clicked() {
                                                action = Some(GridAction::ClearSlot(cell_idx));
                                                ui.close();
                                            }
                                        }
                                    });

                                    if let Some(s) = slot {
                                        ui.horizontal(|ui| {
                                            if is_playing {
                                                let icon = if is_paused { "▶" } else { "⏸" };
                                                if ui.small_button(icon).clicked() {
                                                    action =
                                                        Some(GridAction::TogglePause(s.id.clone()));
                                                }
                                                if ui.small_button("⏹").clicked() {
                                                    action = Some(GridAction::Stop(s.id.clone()));
                                                }
                                            }
                                            let loop_text =
                                                if s.looped { "Loop: On" } else { "Loop" };
                                            if ui.small_button(loop_text).clicked() {
                                                action = Some(GridAction::ToggleLoop(cell_idx));
                                            }
                                            if ui.small_button("Edit").clicked() {
                                                action = Some(GridAction::OpenEditor(cell_idx));
                                            }
                                        });
                                    }
                                });
                            }
                            ui.end_row();
                        }
                    });
            });

            if let Some(act) = action {
                match act {
                    GridAction::Play(id) => self.play_slot(&id),
                    GridAction::TogglePause(id) => self.toggle_pause_resume(&id),
                    GridAction::Stop(id) => self.stop_slot(&id),
                    GridAction::ToggleLoop(cell) => self.toggle_slot_loop(page_idx, cell),
                    GridAction::OpenEditor(cell) => self.open_slot_editor(page_idx, cell),
                    GridAction::ClearSlot(cell) => self.clear_slot_at(page_idx, cell),
                    GridAction::AssignPickedFile(cell, path) => {
                        self.assign_audio_file_to_cell(page_idx, cell, path);
                    }
                }
            }

            if !dropped_paths.is_empty()
                && let Some(pos) = pointer_pos
                && let Some(&(target_cell, _)) =
                    cell_rects.iter().find(|(_, rect)| rect.contains(pos))
            {
                let total_cells = page.rows.saturating_mul(page.cols);
                for (offset, path) in dropped_paths.into_iter().enumerate() {
                    let Some(cell) = target_cell.checked_add(offset as u16) else {
                        break;
                    };
                    if cell >= total_cells {
                        break;
                    }
                    self.assign_audio_file_to_cell(page_idx, cell, path);
                }
            }
        });
    }

    fn render_slot_editor_modal(&mut self, ui: &mut egui::Ui) {
        let Some(mut editor) = self.slot_editor.take() else {
            return;
        };

        let mut keep_open = true;
        let mut save_requested = false;
        let mut clear_requested = false;

        egui::Window::new("Edit Sound Slot")
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Label:");
                    ui.text_edit_singleline(&mut editor.label);
                });

                ui.horizontal(|ui| {
                    ui.label("Audio File:");
                    ui.text_edit_singleline(&mut editor.audio_path_text);
                    if ui.button("Browse...").clicked()
                        && let Some(path) = Self::pick_audio_file()
                    {
                        editor.audio_path_text = path.to_string_lossy().into_owned();
                    }
                    if ui.button("Clear").clicked() {
                        editor.audio_path_text.clear();
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Global Hotkey:");
                    ui.text_edit_singleline(&mut editor.hotkey_text);
                    let listening = self.capturing_hotkey == Some(HotkeyCaptureTarget::SlotGlobal);
                    if ui
                        .button(if listening { "Listening..." } else { "Record" })
                        .clicked()
                    {
                        ui.ctx().memory_mut(|m| {
                            if let Some(id) = m.focused() {
                                m.surrender_focus(id);
                            }
                        });
                        self.capturing_hotkey = if listening {
                            None
                        } else {
                            Some(HotkeyCaptureTarget::SlotGlobal)
                        };
                    }
                    if ui.button("Clear").clicked() {
                        editor.hotkey_text.clear();
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Local Hotkey:");
                    ui.text_edit_singleline(&mut editor.local_hotkey_text);
                    let listening = self.capturing_hotkey == Some(HotkeyCaptureTarget::SlotLocal);
                    if ui
                        .button(if listening { "Listening..." } else { "Record" })
                        .clicked()
                    {
                        ui.ctx().memory_mut(|m| {
                            if let Some(id) = m.focused() {
                                m.surrender_focus(id);
                            }
                        });
                        self.capturing_hotkey = if listening {
                            None
                        } else {
                            Some(HotkeyCaptureTarget::SlotLocal)
                        };
                    }
                    if ui.button("Clear").clicked() {
                        editor.local_hotkey_text.clear();
                    }
                });

                ui.small(
                    "Supports Backspace, Insert, Delete, Numpad0..9 (distinct from 0..9), etc.",
                );

                ui.add(
                    egui::Slider::new(&mut editor.volume, 0.0..=1.0)
                        .text("Volume")
                        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32)),
                );

                ui.checkbox(&mut editor.looped, "Loop playback");
                ui.checkbox(&mut editor.stop_others_on_play, "Stop other sounds on play");

                let mut trigger_candidates: Vec<(String, String)> = Vec::new();
                for p in &self.config.pages {
                    for s in &p.slots {
                        if editor.slot_id.as_deref() != Some(s.id.as_str()) {
                            trigger_candidates
                                .push((s.id.clone(), format!("{} / {}", p.name, s.label)));
                        }
                    }
                }
                let selected_trigger_text = editor
                    .trigger_slot_id
                    .as_deref()
                    .and_then(|id| {
                        trigger_candidates
                            .iter()
                            .find(|(cid, _)| cid == id)
                            .map(|(_, label)| label.clone())
                            .or_else(|| Some(id.to_string()))
                    })
                    .unwrap_or_else(|| "None".to_string());
                ui.horizontal(|ui| {
                    ui.label("Trigger another sound:");
                    egui::ComboBox::from_id_salt("trigger_slot_combo")
                        .selected_text(selected_trigger_text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.trigger_slot_id, None, "None");
                            for (id, label) in &trigger_candidates {
                                ui.selectable_value(
                                    &mut editor.trigger_slot_id,
                                    Some(id.clone()),
                                    label,
                                );
                            }
                        });
                });

                ui.horizontal(|ui| {
                    ui.label("Pad Color:");
                    match &mut editor.color {
                        Some(rgba) => {
                            ui.color_edit_button_srgba_unmultiplied(rgba);
                            if ui.button("Reset").clicked() {
                                editor.color = None;
                            }
                        }
                        None => {
                            if ui.button("Set Color").clicked() {
                                editor.color = Some([70, 130, 180, 255]);
                            }
                        }
                    }
                });

                if let Some(err) = &editor.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save_requested = true;
                    }
                    if editor.slot_id.is_some() && ui.button("Clear Slot").clicked() {
                        clear_requested = true;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if clear_requested {
            self.clear_slot_at(editor.page_index, editor.cell_index);
            return;
        }
        if save_requested {
            self.slot_editor = Some(editor);
            let _ = self.save_slot_editor();
            return;
        }
        if keep_open {
            self.slot_editor = Some(editor);
        } else if matches!(
            self.capturing_hotkey,
            Some(HotkeyCaptureTarget::SlotGlobal | HotkeyCaptureTarget::SlotLocal)
        ) {
            self.capturing_hotkey = None;
        }
    }

    fn render_page_settings_modal(&mut self, ui: &mut egui::Ui) {
        let Some(mut ps) = self.page_settings.take() else {
            return;
        };

        let mut keep_open = true;
        let mut apply_requested = false;
        let mut delete_requested = false;

        egui::Window::new("Page Settings")
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    ui.text_edit_singleline(&mut ps.name);
                });
                ui.horizontal(|ui| {
                    ui.label("Rows:");
                    ui.add(
                        egui::DragValue::new(&mut ps.rows)
                            .range(MIN_PAGE_GRID_DIM..=MAX_PAGE_GRID_DIM),
                    );
                    ui.label("Cols:");
                    ui.add(
                        egui::DragValue::new(&mut ps.cols)
                            .range(MIN_PAGE_GRID_DIM..=MAX_PAGE_GRID_DIM),
                    );
                });

                if let Some(err) = &ps.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply_requested = true;
                    }
                    if ui.button("Delete Page").clicked() {
                        delete_requested = true;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if delete_requested {
            self.remove_page(ps.page_index);
            return;
        }
        if apply_requested {
            match self.update_page(ps.page_index, &ps.name, ps.rows, ps.cols) {
                Ok(()) => return,
                Err(err) => {
                    ps.error = Some(err);
                    self.page_settings = Some(ps);
                    return;
                }
            }
        }
        if keep_open {
            self.page_settings = Some(ps);
        }
    }

    fn render_routing_window(&mut self, ctx: &egui::Context) {
        if !self.routing_window_open {
            return;
        }

        let mut open = self.routing_window_open;
        let mut next_primary = self.config.audio.output_device.clone();
        let mut toggle_extra: Option<String> = None;
        let mut next_output_buf = self.config.audio.output_buffer_frames;
        let mut next_pt_enabled = self.config.audio.passthrough.enabled;
        let mut next_pt_muted = self.config.audio.passthrough.muted;
        let mut next_pt_input = self.config.audio.passthrough.input_device.clone();
        let mut toggle_pt_output: Option<String> = None;
        let mut next_pt_buf = self.config.audio.passthrough.buffer_frames;
        let mut next_pt_vol = self.config.audio.passthrough.volume;
        let mut pt_vol_commit = false;
        let mut pt_vol_changed = false;

        egui::Window::new("Audio Routing & Passthrough")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.heading("Multi-Output Playback");
                ui.horizontal(|ui| {
                    ui.label("Primary Output:");
                    let primary_label = next_primary
                        .as_deref()
                        .or(self.active_output_device.as_deref())
                        .unwrap_or("System Default");
                    egui::ComboBox::from_id_salt("routing_primary_output")
                        .selected_text(primary_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_primary, None, "System Default");
                            for dev in &self.available_devices {
                                ui.selectable_value(&mut next_primary, Some(dev.clone()), dev);
                            }
                        });
                });

                ui.label("Additional Outputs:");
                let primary_resolved = self
                    .config
                    .audio
                    .output_device
                    .as_deref()
                    .or(self.active_output_device.as_deref());
                let other_outputs: Vec<String> = self
                    .available_devices
                    .iter()
                    .filter(|d| primary_resolved != Some(d.as_str()))
                    .cloned()
                    .collect();
                if other_outputs.is_empty() {
                    ui.small("No additional output devices detected.");
                } else {
                    for dev in &other_outputs {
                        let mut checked = self
                            .config
                            .audio
                            .extra_output_devices
                            .iter()
                            .any(|d| d == dev);
                        if ui.checkbox(&mut checked, dev).changed() {
                            toggle_extra = Some(dev.clone());
                        }
                    }
                }

                ui.horizontal(|ui| {
                    ui.label("Output Buffer Size:");
                    let buf_label = next_output_buf
                        .map(|f| format!("{f} frames"))
                        .unwrap_or_else(|| "Auto (Default)".to_string());
                    egui::ComboBox::from_id_salt("routing_output_buffer")
                        .selected_text(buf_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_output_buf, None, "Auto (Default)");
                            for &frames in OUTPUT_BUFFER_PRESETS {
                                ui.selectable_value(
                                    &mut next_output_buf,
                                    Some(frames),
                                    format!("{frames} frames"),
                                );
                            }
                        });
                });
                ui.small("Note: Multiple OS output streams run on independent hardware clocks and may drift slightly.");

                ui.separator();
                ui.heading("Mic Input Passthrough");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut next_pt_enabled, "Enable Passthrough");
                    ui.checkbox(&mut next_pt_muted, "Mute Mic");
                });

                ui.horizontal(|ui| {
                    ui.label("Input Device:");
                    let in_label = next_pt_input
                        .as_deref()
                        .or(self.passthrough_active_input.as_deref())
                        .unwrap_or("System Default");
                    egui::ComboBox::from_id_salt("routing_pt_input")
                        .selected_text(in_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_pt_input, None, "System Default");
                            for dev in &self.available_input_devices {
                                ui.selectable_value(&mut next_pt_input, Some(dev.clone()), dev);
                            }
                        });
                });

                ui.label("Target Output Devices:");
                ui.small("When none selected, follows Soundboard outputs.");
                for dev in &self.available_devices {
                    let mut checked = self
                        .config
                        .audio
                        .passthrough
                        .output_devices
                        .iter()
                        .any(|d| d == dev);
                    if ui.checkbox(&mut checked, dev).changed() {
                        toggle_pt_output = Some(dev.clone());
                    }
                }

                let routing_to_primary = next_pt_enabled
                    && !next_pt_muted
                    && (self.config.audio.passthrough.output_devices.is_empty()
                        || primary_resolved.is_some_and(|p| {
                            self.config
                                .audio
                                .passthrough
                                .output_devices
                                .iter()
                                .any(|d| d == p)
                        }));
                if routing_to_primary {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "Caution: Routing live mic to your primary speakers can cause audio feedback.",
                    );
                }

                ui.horizontal(|ui| {
                    ui.label("Input Buffer Size:");
                    let buf_label = next_pt_buf
                        .map(|f| format!("{f} frames"))
                        .unwrap_or_else(|| "Auto (Default)".to_string());
                    egui::ComboBox::from_id_salt("routing_pt_buffer")
                        .selected_text(buf_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_pt_buf, None, "Auto (Default)");
                            for &frames in INPUT_BUFFER_PRESETS {
                                ui.selectable_value(
                                    &mut next_pt_buf,
                                    Some(frames),
                                    format!("{frames} frames"),
                                );
                            }
                        });
                });

                let vol_resp = ui.add(
                    egui::Slider::new(&mut next_pt_vol, 0.0..=1.0)
                        .text("Passthrough Volume")
                        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32)),
                );
                if vol_resp.drag_stopped() || (vol_resp.changed() && !vol_resp.dragged()) {
                    pt_vol_commit = true;
                } else if vol_resp.changed() {
                    pt_vol_changed = true;
                }

                ui.separator();
                let status = if self.passthrough_active {
                    "Active"
                } else {
                    "Inactive"
                };
                let in_str = self
                    .passthrough_active_input
                    .as_deref()
                    .unwrap_or("None");
                let out_str = if self.passthrough_active_outputs.is_empty() {
                    "None".to_string()
                } else {
                    self.passthrough_active_outputs.join(", ")
                };
                ui.small(format!(
                    "Passthrough Status: {status} | Input: {in_str} | Outputs: {out_str}"
                ));
            });

        self.routing_window_open = open;

        if next_primary != self.config.audio.output_device {
            self.select_output_device(next_primary);
        }
        if let Some(dev) = toggle_extra {
            self.toggle_extra_output_device(&dev);
        }
        if next_output_buf != self.config.audio.output_buffer_frames {
            self.set_output_buffer_frames(next_output_buf);
        }
        if next_pt_enabled != self.config.audio.passthrough.enabled {
            self.set_passthrough_enabled(next_pt_enabled);
        }
        if next_pt_muted != self.config.audio.passthrough.muted {
            self.set_passthrough_muted(next_pt_muted);
        }
        if next_pt_input != self.config.audio.passthrough.input_device {
            self.set_passthrough_input_device(next_pt_input);
        }
        if let Some(dev) = toggle_pt_output {
            self.toggle_passthrough_output_device(&dev);
        }
        if next_pt_buf != self.config.audio.passthrough.buffer_frames {
            self.set_passthrough_buffer_frames(next_pt_buf);
        }
        if pt_vol_commit {
            self.set_passthrough_volume(next_pt_vol, true);
        } else if pt_vol_changed {
            self.set_passthrough_volume(next_pt_vol, false);
        }
    }

    fn poll_global_hotkeys(&mut self) {
        for action in self.hotkey_registry.poll_triggered() {
            match action {
                HotkeyAction::SilenceAll => self.silence_all(),
                HotkeyAction::PlaySlot { slot_id } => self.play_slot(&slot_id),
            }
        }
    }

    pub fn queue_key_origin_for_test(&mut self, key: egui::Key, is_numpad: bool) {
        self.pending_key_origins_for_test
            .push_back((key, is_numpad));
    }

    fn take_key_origin(&mut self, key: egui::Key) -> bool {
        if let Some(pos) = self
            .pending_key_origins_for_test
            .iter()
            .position(|(k, _)| *k == key)
        {
            return self
                .pending_key_origins_for_test
                .remove(pos)
                .map(|(_, is_numpad)| is_numpad)
                .unwrap_or(false);
        }
        consume_os_key_origin(key)
    }

    pub fn handle_hotkey_capture(&mut self, ctx: &egui::Context) -> bool {
        let Some(target) = self.capturing_hotkey else {
            return false;
        };

        let (events, current_mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        let mut captured: Option<String> = None;
        let mut cancelled = false;

        for event in &events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            {
                if *key == egui::Key::Escape
                    && !modifiers.ctrl
                    && !modifiers.alt
                    && !modifiers.shift
                    && !modifiers.mac_cmd
                {
                    cancelled = true;
                    break;
                }
                let is_numpad = self.take_key_origin(*key);
                if let Some(formatted) =
                    format_hotkey_from_egui_with_origin(*key, *modifiers, is_numpad)
                {
                    captured = Some(formatted);
                    break;
                }
            }
        }

        if !cancelled && captured.is_none() {
            for event in &events {
                if let egui::Event::Text(text) = event
                    && let Some(formatted) = format_hotkey_from_text(text, current_mods)
                {
                    captured = Some(formatted);
                    break;
                }
            }
        }

        if cancelled {
            self.capturing_hotkey = None;
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_)
                    )
                });
            });
            ctx.request_repaint();
            return true;
        }

        if let Some(shortcut) = captured {
            match target {
                HotkeyCaptureTarget::GlobalSilence => {
                    if let Err(err) = self.set_silence_hotkey(Some(&shortcut)) {
                        self.hotkey_warnings.push(err);
                    }
                }
                HotkeyCaptureTarget::LocalSilence => {
                    if let Err(err) = self.set_silence_local_hotkey(Some(&shortcut)) {
                        self.hotkey_warnings.push(err);
                    }
                }
                HotkeyCaptureTarget::SlotGlobal => {
                    if let Some(ed) = self.slot_editor.as_mut() {
                        ed.hotkey_text = shortcut;
                        ed.error = None;
                    }
                }
                HotkeyCaptureTarget::SlotLocal => {
                    if let Some(ed) = self.slot_editor.as_mut() {
                        ed.local_hotkey_text = shortcut;
                        ed.error = None;
                    }
                }
            }
            self.capturing_hotkey = None;
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_)
                    )
                });
            });
            ctx.request_repaint();
            return true;
        }

        ctx.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_)
                )
            });
        });
        true
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        if self.page_settings.is_some() || self.slot_editor.is_some() || ctx.any_popup_open() {
            return;
        }

        let search_id = egui::Id::unique("quick_search_input");
        let global_silence_id = egui::Id::unique("global_silence_hotkey_input");
        let local_silence_id = egui::Id::unique("local_silence_hotkey_input");
        let search_focused = ctx.memory(|m| m.has_focus(search_id));
        let text_focused = ctx.text_edit_focused();
        let events = ctx.input(|i| i.events.clone());

        // egui's Memory::begin_pass clears focus on Escape before render_ui runs, so also check
        // whether a non-search TextEdit just lost focus to Escape on this frame.
        let escape_pressed = events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                }
            )
        });
        let other_text_edit_had_focus_on_escape = escape_pressed
            && ctx.memory(|m| {
                m.had_focus_last_frame(global_silence_id)
                    || m.had_focus_last_frame(local_silence_id)
            });
        let block_search_nav =
            (text_focused && !search_focused) || other_text_edit_had_focus_on_escape;

        if search_focused || (!block_search_nav && !self.search_query.trim().is_empty()) {
            for event in &events {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = event
                {
                    match key {
                        egui::Key::ArrowUp => self.move_search_selection(-1),
                        egui::Key::ArrowDown => self.move_search_selection(1),
                        egui::Key::Enter => {
                            if self.play_selected_search_match() {
                                self.clear_search();
                                ctx.memory_mut(|m| m.surrender_focus(search_id));
                            }
                        }
                        egui::Key::Escape => {
                            self.clear_search();
                            ctx.memory_mut(|m| m.surrender_focus(search_id));
                        }
                        _ => {}
                    }
                }
            }
        }

        if text_focused || other_text_edit_had_focus_on_escape {
            return;
        }

        for event in &events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            {
                let is_numpad = self.take_key_origin(*key);
                if let Some(action) = self
                    .hotkey_registry
                    .match_local_with_origin(*key, *modifiers, is_numpad)
                {
                    match action {
                        HotkeyAction::SilenceAll => self.silence_all(),
                        HotkeyAction::PlaySlot { slot_id } => self.play_slot(&slot_id),
                    }
                    continue;
                }

                if *key == egui::Key::F && (modifiers.ctrl || modifiers.mac_cmd) && !modifiers.alt {
                    self.focus_search_requested = true;
                    ctx.memory_mut(|m| m.request_focus(search_id));
                    ctx.request_repaint();
                }
            }
        }

        let current_mods = ctx.input(|i| i.modifiers);
        for event in &events {
            if let egui::Event::Text(text) = event
                && let Some(action) = self.hotkey_registry.match_local_text(text, current_mods)
            {
                match action {
                    HotkeyAction::SilenceAll => self.silence_all(),
                    HotkeyAction::PlaySlot { slot_id } => self.play_slot(&slot_id),
                }
            }
        }
    }

    pub fn render_ui(&mut self, ui: &mut egui::Ui) {
        self.poll_audio_events();
        self.poll_global_hotkeys();
        if !self.handle_hotkey_capture(ui.ctx()) {
            self.handle_keyboard_shortcuts(ui.ctx());
        }
        if !self.playing_slots.is_empty()
            || (self.audio.is_some() && !self.devices_loaded)
            || self.hotkey_registry.has_active_global_hotkeys()
        {
            ui.ctx().request_repaint_after(Duration::from_millis(75));
        }

        self.render_top_bar(ui);
        self.render_quick_search_results(ui);
        self.render_page_tabs(ui);
        self.render_central_grid(ui);
        self.render_slot_editor_modal(ui);
        self.render_page_settings_modal(ui);
        self.render_routing_window(ui.ctx());
        self.pending_key_origins_for_test.clear();
        clear_os_key_origins();
    }
}

impl eframe::App for SoundboardApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render_ui(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_initializes() {
        let app = SoundboardApp::default();
        assert_eq!(app.config, AppConfig::default());
        assert_eq!(app.config_path, None);
        assert_eq!(app.config_warning, None);
        assert!(app.audio.is_none());
        assert!(app.available_devices.is_empty());
        assert_eq!(app.active_output_device, None);
        assert!(!app.devices_loaded);
        assert!(app.playing_slots.is_empty());
        assert!(app.paused_slots.is_empty());
        assert_eq!(app.audio_error, None);
        assert_eq!(app.active_page_index, 0);
        assert!(app.page_settings.is_none());
        assert!(app.slot_editor.is_none());
    }

    #[test]
    fn derive_label_from_path_extracts_stem_or_falls_back() {
        assert_eq!(
            SoundboardApp::derive_label_from_path(Path::new("sounds/airhorn.wav")),
            "airhorn"
        );
        assert_eq!(
            SoundboardApp::derive_label_from_path(Path::new("   ")),
            "Sound"
        );
    }

    #[test]
    fn unique_id_generation_across_pages_and_deletions() {
        let mut app = SoundboardApp::default();
        let p0 = app.add_page(None);
        let p1 = app.add_page(Some("SFX"));
        assert_eq!(app.config.pages[p0].id, "page-1");
        assert_eq!(app.config.pages[p1].id, "page-2");

        app.assign_audio_file_to_cell(p0, 0, PathBuf::from("a.wav"));
        app.assign_audio_file_to_cell(p1, 0, PathBuf::from("b.wav"));
        assert_eq!(app.config.pages[p0].slots[0].id, "slot-1");
        assert_eq!(app.config.pages[p1].slots[0].id, "slot-2");

        app.remove_page(p0);
        let p_new = app.add_page(None);
        assert_eq!(app.config.pages[p_new].id, "page-1");

        app.clear_slot_at(0, 0); // clears slot-2 on SFX
        app.assign_audio_file_to_cell(0, 1, PathBuf::from("c.wav"));
        assert_eq!(app.config.pages[0].slots[0].id, "slot-1");
    }

    #[test]
    fn page_resize_remaps_positions_when_cols_change() {
        let mut app = SoundboardApp::default();
        let p0 = app.add_page(Some("Main"));
        // Default is 3x4 (cols=4). Cell (1, 1) is index 5; cell (0, 3) is index 3.
        app.assign_audio_file_to_cell(p0, 5, PathBuf::from("mid.wav"));
        app.assign_audio_file_to_cell(p0, 3, PathBuf::from("edge.wav"));

        app.update_page(p0, "Main", 3, 2).expect("resize");
        // (1, 1) in 3x2 is 1 * 2 + 1 = 3.
        assert_eq!(app.config.pages[p0].slots[0].position, Some(3));
        // (0, 3) is out of bounds in 3x2, so its position is >= 6 (off-grid).
        assert!(app.config.pages[p0].slots[1].position.unwrap() >= 6);
    }

    #[test]
    fn save_failure_sets_config_warning_without_panicking() {
        let dir =
            std::env::temp_dir().join(format!("soundboard-kb-ui-save-fail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Passing a directory path as config_path forces save_to_path to fail.
        let mut app =
            SoundboardApp::with_parts(AppConfig::default(), Some(dir.clone()), None, None);
        app.add_page(Some("Test"));
        assert!(
            app.config_warning
                .as_deref()
                .is_some_and(|w| w.starts_with("Failed to save config:"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
