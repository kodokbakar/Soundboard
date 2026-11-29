use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui;

use crate::audio::{AudioCommand, AudioEngine, AudioEvent};
use crate::config::{load_startup_config, save_to_path};
use crate::model::{
    AppConfig, DEFAULT_VOLUME, MAX_PAGE_GRID_DIM, MIN_PAGE_GRID_DIM, Page, SoundSlot, clamp_volume,
    resolve_page_grid,
};

const AUDIO_EXTENSIONS: &[&str] = &["wav", "mp3", "ogg", "flac", "m4a", "aac", "opus"];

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
    pub volume: f32,
    pub looped: bool,
    pub color: Option<[u8; 4]>,
    pub error: Option<String>,
}

pub struct SoundboardApp {
    pub config: AppConfig,
    pub config_path: Option<PathBuf>,
    pub config_warning: Option<String>,
    pub audio: Option<AudioEngine>,
    pub available_devices: Vec<String>,
    pub active_output_device: Option<String>,
    pub devices_loaded: bool,
    pub playing_slots: HashSet<String>,
    pub paused_slots: HashSet<String>,
    pub audio_error: Option<String>,
    pub active_page_index: usize,
    pub page_settings: Option<PageSettingsState>,
    pub slot_editor: Option<SlotEditorState>,
}

impl Default for SoundboardApp {
    fn default() -> Self {
        Self::with_parts(AppConfig::default(), None, None, None)
    }
}

impl SoundboardApp {
    pub fn from_startup() -> Self {
        let (config, config_path, config_warning) = load_startup_config();
        let audio = Some(AudioEngine::spawn(
            config.audio.output_device.clone(),
            config.audio.master_volume,
        ));
        Self::with_parts(config, config_path, config_warning, audio)
    }

    pub fn with_parts(
        config: AppConfig,
        config_path: Option<PathBuf>,
        config_warning: Option<String>,
        audio: Option<AudioEngine>,
    ) -> Self {
        let active_output_device = config.audio.output_device.clone();
        Self {
            config,
            config_path,
            config_warning,
            audio,
            available_devices: Vec::new(),
            active_output_device,
            devices_loaded: false,
            playing_slots: HashSet::new(),
            paused_slots: HashSet::new(),
            audio_error: None,
            active_page_index: 0,
            page_settings: None,
            slot_editor: None,
        }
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
                    active_device,
                } => {
                    self.available_devices = devices;
                    self.active_output_device = active_device;
                    self.devices_loaded = true;
                }
                AudioEvent::OutputDeviceChanged {
                    active,
                    fallback_reason,
                    ..
                } => {
                    self.active_output_device = active;
                    self.audio_error = fallback_reason;
                    self.devices_loaded = true;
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

    pub fn remove_page(&mut self, page_idx: usize) {
        if page_idx >= self.config.pages.len() {
            return;
        }

        let slot_ids: Vec<String> = self.config.pages[page_idx]
            .slots
            .iter()
            .map(|s| s.id.clone())
            .collect();
        for slot_id in slot_ids {
            if self.playing_slots.contains(&slot_id) {
                self.stop_slot(&slot_id);
                self.playing_slots.remove(&slot_id);
                self.paused_slots.remove(&slot_id);
            }
        }

        self.config.pages.remove(page_idx);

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
                volume: slot.volume,
                looped: slot.looped,
                color: slot.color,
                error: None,
            },
            None => SlotEditorState {
                page_index: page_idx,
                cell_index: cell_idx,
                slot_id: None,
                label: format!("Slot {}", usize::from(cell_idx) + 1),
                audio_path_text: String::new(),
                volume: DEFAULT_VOLUME,
                looped: false,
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

        let updated_existing = if let Some(ref slot_id) = editor.slot_id
            && let Some(slot) = self.config.pages[editor.page_index]
                .slots
                .iter_mut()
                .find(|s| s.id == *slot_id)
        {
            slot.label = trimmed_label.clone();
            slot.audio_path = audio_path.clone();
            slot.volume = volume;
            slot.looped = editor.looped;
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
            slot.volume = volume;
            slot.looped = editor.looped;
            slot.color = editor.color;
            slot.position = Some(editor.cell_index);
            self.config.pages[editor.page_index].slots.push(slot);
        }

        self.persist_config();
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
        self.persist_config();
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
        self.config.audio.output_device = device_name.clone();
        if let Some(audio) = &self.audio
            && let Err(err) = audio.send(AudioCommand::SelectOutputDevice { device_name })
        {
            self.audio_error = Some(err);
        }
        self.persist_config();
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
            });

            if let Some(warning) = self.config_warning.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warning);
                    if ui.small_button("Dismiss").clicked() {
                        self.config_warning = None;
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
                                            let mut tags = Vec::new();
                                            if is_paused {
                                                tags.push("PAUSED");
                                            } else if is_playing {
                                                tags.push("PLAYING");
                                            }
                                            if s.looped {
                                                tags.push("LOOP");
                                            }
                                            match &s.audio_path {
                                                Some(p) if !p.exists() => tags.push("MISSING"),
                                                None => tags.push("NO FILE"),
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

                ui.add(
                    egui::Slider::new(&mut editor.volume, 0.0..=1.0)
                        .text("Volume")
                        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32)),
                );

                ui.checkbox(&mut editor.looped, "Loop playback");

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
}

impl eframe::App for SoundboardApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_audio_events();
        if !self.playing_slots.is_empty() || (self.audio.is_some() && !self.devices_loaded) {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }

        self.render_top_bar(ui);
        self.render_page_tabs(ui);
        self.render_central_grid(ui);
        self.render_slot_editor_modal(ui);
        self.render_page_settings_modal(ui);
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
