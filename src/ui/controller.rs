use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::audio::{AudioCommand, AudioEngine, AudioEvent, OutputConfigRequest};
use crate::config::{
    RelocationReport, find_missing_audio_paths, load_from_path, load_startup_config,
    relocate_missing_paths_in_folder, save_to_path,
};
use crate::hotkey::{
    HotkeyBackend, HotkeyRegistry, OsHotkeyBackend, install_windows_numpad_hook, parse_hotkey,
};
use crate::model::{
    AppConfig, DEFAULT_VOLUME, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, HotkeyBinding,
    MAX_PAGE_GRID_DIM, MAX_WINDOW_COORD, MAX_WINDOW_DIM, MIN_PAGE_GRID_DIM, MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH, Page, SoundSlot, ThemeMode, WindowGeometry, clamp_volume, resolve_page_grid,
};

use super::{
    HotkeyCaptureTarget, PageSettingsState, PendingConfirmation, SearchMatch, SlotEditorState,
    SoundboardApp,
};

const MAX_TRIGGER_CHAIN_DEPTH: usize = 16;

impl SoundboardApp {
    pub fn from_startup() -> Self {
        let (config, config_path, config_warning) = load_startup_config();
        Self::from_loaded_startup(config, config_path, config_warning)
    }

    pub fn from_loaded_startup(
        config: AppConfig,
        config_path: Option<PathBuf>,
        config_warning: Option<String>,
    ) -> Self {
        install_windows_numpad_hook();
        let (audio, startup_audio_error) = match AudioEngine::try_spawn(config.audio.clone()) {
            Ok(engine) => (Some(engine), None),
            Err(err) => (None, Some(err)),
        };
        let mut app = Self::with_parts(config, config_path, config_warning, audio);
        if startup_audio_error.is_some() {
            app.audio_error = startup_audio_error;
        }
        match OsHotkeyBackend::new() {
            Ok(backend) => app.set_hotkey_backend(Box::new(backend)),
            Err(err) => app.hotkey_warnings.push(err),
        }
        app.startup_update_check_pending = app.config.check_updates_on_startup;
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
        let missing_audio_slots = find_missing_audio_paths(&config);
        let missing_slot_ids = missing_audio_slots
            .iter()
            .map(|m| m.slot_id.clone())
            .collect();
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
            pending_key_origins_for_test: std::collections::VecDeque::new(),
            pending_confirmation: None,
            missing_audio_slots,
            missing_slot_ids,
            missing_files_modal_open: false,
            missing_banner_dismissed: false,
            relocation_status: None,
            available_update: None,
            update_check_rx: None,
            startup_update_check_pending: false,
            window_geometry_dirty: false,
            last_window_geometry_change: None,
            cached_theme: None,
            #[cfg(windows)]
            tray: Default::default(),
        };
        app.sync_hotkeys();
        app
    }

    pub fn attach_egui_ctx(&mut self, ctx: egui::Context) {
        if let Some(audio) = &self.audio {
            let wake_ctx = ctx.clone();
            audio.set_wake_callback(move || wake_ctx.request_repaint());
        }
        let wake_ctx = ctx.clone();
        crate::hotkey::install_global_hotkey_waker(std::sync::Arc::new(move || {
            #[cfg(windows)]
            super::windows_tray::dispatch_hidden_hotkeys();
            wake_ctx.request_repaint();
        }));
        if self.startup_update_check_pending {
            self.startup_update_check_pending = false;
            self.start_update_check(ctx.clone());
        }
        ctx.request_repaint();
    }

    pub fn start_update_check(&mut self, ctx: egui::Context) {
        self.start_update_check_with(ctx, crate::updater::fetch_latest_release_json);
    }

    pub fn start_update_check_with<F>(&mut self, ctx: egui::Context, fetcher: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if self.update_check_rx.is_some() {
            return;
        }
        let wake_ctx = ctx.clone();
        let rx = crate::updater::spawn_update_check_with(
            env!("CARGO_PKG_VERSION").to_string(),
            fetcher,
            move || wake_ctx.request_repaint(),
        );
        self.update_check_rx = Some(rx);
    }

    pub fn poll_update_check(&mut self) {
        let Some(rx) = self.update_check_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(Some(info))) => {
                let skipped = self.config.skipped_update_version.as_deref();
                if skipped != Some(info.tag_name.as_str()) && skipped != Some(info.version.as_str())
                {
                    self.available_update = Some(info);
                }
                self.update_check_rx = None;
            }
            Ok(Ok(None)) | Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.update_check_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    pub fn set_check_updates_on_startup(&mut self, enabled: bool) {
        self.config.check_updates_on_startup = enabled;
        self.persist_config();
    }

    pub fn skip_available_update(&mut self) {
        if let Some(info) = self.available_update.take() {
            self.config.skipped_update_version = Some(info.tag_name);
            self.persist_config();
        }
    }

    pub fn dismiss_available_update(&mut self) {
        self.available_update = None;
    }

    pub fn open_available_update(&mut self) {
        if let Some(info) = self.available_update.take()
            && let Err(err) = crate::updater::open_release_url(&info.html_url)
        {
            self.config_warning = Some(err);
        }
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
        let mut needs_missing_refresh = false;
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
                        if !needs_missing_refresh
                            && self
                                .config
                                .pages
                                .iter()
                                .flat_map(|p| &p.slots)
                                .find(|s| s.id == id)
                                .and_then(|s| s.audio_path.as_ref())
                                .is_some_and(|p| !p.is_file())
                        {
                            needs_missing_refresh = true;
                        }
                        self.playing_slots.remove(&id);
                        self.paused_slots.remove(&id);
                    }
                    self.audio_error = Some(message);
                }
            }
        }
        if needs_missing_refresh {
            self.refresh_missing_paths();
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
        self.refresh_missing_paths();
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
        if path.as_os_str().is_empty() {
            self.audio_error = Some("Cannot assign an empty audio path.".to_string());
            return;
        }
        if path.is_dir() {
            self.audio_error = Some(format!(
                "Cannot assign folder '{}' as an audio file.",
                path.display()
            ));
            return;
        }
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
        self.refresh_missing_paths();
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
        if let Some(ref p) = audio_path
            && p.is_dir()
        {
            let msg = format!("Audio path '{}' is a folder, not a file.", p.display());
            editor.error = Some(msg.clone());
            self.slot_editor = Some(editor);
            return Err(msg);
        }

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
        self.refresh_missing_paths();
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
        if self
            .slot_editor
            .as_ref()
            .is_some_and(|se| se.page_index == page_idx && se.cell_index == cell_idx)
        {
            self.slot_editor = None;
        }
        if matches!(
            self.capturing_hotkey,
            Some(HotkeyCaptureTarget::SlotGlobal | HotkeyCaptureTarget::SlotLocal)
        ) {
            self.capturing_hotkey = None;
        }
        self.clear_dangling_triggers(&[slot_id]);
        self.persist_config();
        self.sync_hotkeys();
        self.refresh_missing_paths();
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
        if path.is_dir() {
            self.audio_error = Some(format!(
                "Slot '{}' points to a folder, not an audio file: '{}'.",
                slot.label,
                path.display()
            ));
            return;
        }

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

    fn send_output_config(&mut self) {
        self.persist_config();

        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::ConfigureOutputs(OutputConfigRequest {
                primary: self.config.audio.output_device.clone(),
                extras: self.config.audio.extra_output_devices.clone(),
                buffer_frames: self.config.audio.output_buffer_frames,
                keep_alive: self.config.audio.keep_alive,
            }))
        {
            self.audio_error = Some(err);
        }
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
        self.send_output_config();
    }

    pub fn set_output_keep_alive(&mut self, keep_alive: bool) {
        self.config.audio.keep_alive = keep_alive;
        self.send_output_config();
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

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        if self.config.theme != mode {
            self.config.theme = mode;
            self.persist_config();
        }
    }

    pub fn refresh_devices(&self) {
        if let Some(audio) = &self.audio {
            let _ = audio.send(AudioCommand::RefreshDevices);
        }
    }

    pub fn refresh_missing_paths(&mut self) {
        self.missing_audio_slots = find_missing_audio_paths(&self.config);
        self.missing_slot_ids = self
            .missing_audio_slots
            .iter()
            .map(|m| m.slot_id.clone())
            .collect();
    }

    pub fn export_config_to_path(&mut self, path: &Path) -> Result<(), String> {
        self.config.normalize();
        save_to_path(path, &self.config).map_err(|err| {
            let msg = format!("Failed to export config: {err}");
            self.config_warning = Some(msg.clone());
            msg
        })
    }

    pub fn request_import_config(&mut self, path: PathBuf) -> Result<(), String> {
        let imported = load_from_path(&path).map_err(|err| {
            let msg = format!("Failed to import config: {err}");
            self.config_warning = Some(msg.clone());
            msg
        })?;
        let page_count = imported.pages.len();
        let slot_count = imported.total_slots();
        let missing_count = find_missing_audio_paths(&imported).len();
        self.pending_confirmation = Some(PendingConfirmation::ImportConfig {
            path,
            config: Box::new(imported),
            keep_current_audio: true,
            page_count,
            slot_count,
            missing_count,
        });
        Ok(())
    }

    pub fn apply_imported_config(&mut self, mut imported: AppConfig, keep_current_audio: bool) {
        self.silence_all();
        self.playing_slots.clear();
        self.paused_slots.clear();
        self.page_settings = None;
        self.slot_editor = None;
        self.capturing_hotkey = None;
        self.pending_confirmation = None;
        self.search_query.clear();
        self.selected_search_index = 0;

        imported.window = self.config.window.clone();
        if keep_current_audio {
            imported.audio = self.config.audio.clone();
        }

        self.config = imported;
        self.silence_hotkey_text = self
            .config
            .silence_hotkey
            .as_ref()
            .map(|h| h.shortcut.clone())
            .unwrap_or_default();
        self.silence_local_hotkey_text = self
            .config
            .silence_local_hotkey
            .as_ref()
            .map(|h| h.shortcut.clone())
            .unwrap_or_default();
        self.active_page_index = 0;

        self.persist_config();
        self.sync_hotkeys();

        if !keep_current_audio {
            self.active_output_device = self.config.audio.output_device.clone();
            if let Some(audio) = &self.audio {
                if let Err(err) = audio.send(AudioCommand::ConfigureOutputs(OutputConfigRequest {
                    primary: self.config.audio.output_device.clone(),
                    extras: self.config.audio.extra_output_devices.clone(),
                    buffer_frames: self.config.audio.output_buffer_frames,
                    keep_alive: self.config.audio.keep_alive,
                })) {
                    self.audio_error = Some(err);
                }
                if let Err(err) = audio.send(AudioCommand::SetMasterVolume {
                    volume: self.config.audio.master_volume,
                }) {
                    self.audio_error = Some(err);
                }
                if let Err(err) = audio.send(AudioCommand::ConfigurePassthrough(
                    self.config.audio.passthrough.clone(),
                )) {
                    self.passthrough_error = Some(err);
                }
                if let Err(err) = audio.send(AudioCommand::SetPassthroughMuted {
                    muted: self.config.audio.passthrough.muted,
                }) {
                    self.passthrough_error = Some(err);
                }
                if let Err(err) = audio.send(AudioCommand::SetPassthroughVolume {
                    volume: self.config.audio.passthrough.volume,
                }) {
                    self.passthrough_error = Some(err);
                }
            }
        }

        self.refresh_missing_paths();
        self.missing_banner_dismissed = false;
        self.relocation_status = None;
        self.missing_files_modal_open = !self.missing_audio_slots.is_empty();
    }

    pub fn relocate_missing_in_folder(
        &mut self,
        folder: &Path,
    ) -> Result<RelocationReport, String> {
        let report = relocate_missing_paths_in_folder(&mut self.config, folder).map_err(|err| {
            let msg = format!("Failed to scan folder: {err}");
            self.relocation_status = Some(msg.clone());
            msg
        })?;
        self.refresh_missing_paths();
        if report.relocated_count > 0 {
            self.persist_config();
        }
        let mut status = format!(
            "Relocated {} file(s); {} still missing.",
            report.relocated_count, report.still_missing_count
        );
        if !report.ambiguous_slots.is_empty() {
            status.push_str(&format!(
                " Ambiguous ({} skipped): {}.",
                report.ambiguous_slots.len(),
                report.ambiguous_slots.join(", ")
            ));
        }
        self.relocation_status = Some(status);
        Ok(report)
    }

    pub fn relink_slot_audio(&mut self, slot_id: &str, new_path: PathBuf) -> Result<(), String> {
        if new_path.as_os_str().is_empty() {
            let msg = "Relink path cannot be empty.".to_string();
            self.audio_error = Some(msg.clone());
            return Err(msg);
        }
        if new_path.is_dir() {
            let msg = format!(
                "Cannot relink slot to folder '{}'; select an audio file.",
                new_path.display()
            );
            self.audio_error = Some(msg.clone());
            return Err(msg);
        }
        if !new_path.is_file() {
            let msg = format!(
                "Relink target '{}' does not exist or is not a file.",
                new_path.display()
            );
            self.audio_error = Some(msg.clone());
            return Err(msg);
        }
        let mut found = false;
        for page in &mut self.config.pages {
            if let Some(slot) = page.slots.iter_mut().find(|s| s.id == slot_id) {
                slot.audio_path = Some(new_path);
                found = true;
                break;
            }
        }
        if !found {
            return Err(format!("Slot '{slot_id}' not found."));
        }
        self.refresh_missing_paths();
        self.persist_config();
        Ok(())
    }

    pub fn request_delete_page(&mut self, page_idx: usize) {
        let Some(page) = self.config.pages.get(page_idx) else {
            return;
        };
        self.pending_confirmation = Some(PendingConfirmation::DeletePage {
            page_index: page_idx,
            page_name: page.name.clone(),
            slot_count: page.slots.len(),
        });
    }

    pub fn request_clear_slot(&mut self, page_idx: usize, cell_idx: u16) {
        let Some(page) = self.config.pages.get(page_idx) else {
            return;
        };
        let grid = resolve_page_grid(page);
        let Some(slot) = grid
            .get(usize::from(cell_idx))
            .copied()
            .flatten()
            .and_then(|idx| page.slots.get(idx))
        else {
            return;
        };
        self.pending_confirmation = Some(PendingConfirmation::ClearSlot {
            page_index: page_idx,
            cell_index: cell_idx,
            slot_label: slot.label.clone(),
        });
    }

    pub fn confirm_pending_action(&mut self) {
        let Some(pending) = self.pending_confirmation.take() else {
            return;
        };
        match pending {
            PendingConfirmation::DeletePage { page_index, .. } => {
                self.remove_page(page_index);
            }
            PendingConfirmation::ClearSlot {
                page_index,
                cell_index,
                ..
            } => {
                self.clear_slot_at(page_index, cell_index);
            }
            PendingConfirmation::ImportConfig {
                config,
                keep_current_audio,
                ..
            } => {
                self.apply_imported_config(*config, keep_current_audio);
            }
        }
    }

    pub fn cancel_pending_action(&mut self) {
        self.pending_confirmation = None;
    }

    pub fn update_window_geometry_from_viewport(
        &mut self,
        inner_rect: Option<egui::Rect>,
        outer_rect: Option<egui::Rect>,
        maximized: bool,
        minimized: bool,
    ) {
        if minimized {
            return;
        }
        if let Some(outer) = outer_rect
            && (outer.min.x <= -30000.0 || outer.min.y <= -30000.0)
        {
            return;
        }

        let prev = self.config.window.clone();
        let next = if maximized {
            match prev.clone() {
                Some(mut existing) => {
                    existing.maximized = true;
                    existing
                }
                None => {
                    let width = inner_rect
                        .map(|r| r.width())
                        .filter(|w| w.is_finite() && *w > 0.0)
                        .map(|w| w.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_DIM))
                        .unwrap_or(DEFAULT_WINDOW_WIDTH);
                    let height = inner_rect
                        .map(|r| r.height())
                        .filter(|h| h.is_finite() && *h > 0.0)
                        .map(|h| h.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_DIM))
                        .unwrap_or(DEFAULT_WINDOW_HEIGHT);
                    WindowGeometry {
                        x: None,
                        y: None,
                        width,
                        height,
                        maximized: true,
                    }
                }
            }
        } else {
            let Some(inner) = inner_rect else {
                return;
            };
            if !inner.width().is_finite()
                || !inner.height().is_finite()
                || inner.width() <= 0.0
                || inner.height() <= 0.0
            {
                return;
            }
            let width = inner.width().clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_DIM);
            let height = inner.height().clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_DIM);
            let (x, y) = match outer_rect {
                Some(outer)
                    if outer.min.x.is_finite()
                        && outer.min.y.is_finite()
                        && (-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&outer.min.x)
                        && (-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&outer.min.y) =>
                {
                    (Some(outer.min.x), Some(outer.min.y))
                }
                _ => prev.as_ref().map(|p| (p.x, p.y)).unwrap_or((None, None)),
            };
            WindowGeometry {
                x,
                y,
                width,
                height,
                maximized: false,
            }
        };

        let changed = match &prev {
            None => true,
            Some(p) => {
                p.maximized != next.maximized
                    || (p.width - next.width).abs() > 0.5
                    || (p.height - next.height).abs() > 0.5
                    || opt_coord_changed(p.x, next.x)
                    || opt_coord_changed(p.y, next.y)
            }
        };

        if changed {
            self.config.window = Some(next);
            self.window_geometry_dirty = true;
            self.last_window_geometry_change = Some(Instant::now());
        }
    }

    pub fn flush_window_geometry_if_needed(&mut self, force: bool) {
        if !self.window_geometry_dirty {
            return;
        }
        if !force {
            let ready = self
                .last_window_geometry_change
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(750));
            if !ready {
                return;
            }
        }
        self.persist_config();
        self.window_geometry_dirty = false;
        self.last_window_geometry_change = None;
    }
}

fn opt_coord_changed(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => (x - y).abs() > 0.5,
        _ => true,
    }
}
