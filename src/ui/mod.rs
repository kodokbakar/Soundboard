mod controller;
mod input;
mod views;

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;

use crate::audio::AudioEngine;
use crate::hotkey::{HotkeyRegistry, clear_os_key_origins};
use crate::model::AppConfig;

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
    use std::path::Path;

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
