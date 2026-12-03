mod controller;
mod fonts;
mod icons;
mod input;
mod theme;
mod views;
#[cfg(windows)]
mod windows_tray;

pub use fonts::configure_fonts;

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::audio::AudioEngine;
use crate::config::MissingAudioSlot;
use crate::hotkey::{HotkeyRegistry, clear_os_key_origins};
use crate::model::{
    AppConfig, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MAX_WINDOW_COORD, MAX_WINDOW_DIM,
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, WindowGeometry,
};
use crate::updater::{UpdateCheckResult, UpdateInfo};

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

#[derive(Debug, Clone, PartialEq)]
pub enum PendingConfirmation {
    DeletePage {
        page_index: usize,
        page_name: String,
        slot_count: usize,
    },
    ClearSlot {
        page_index: usize,
        cell_index: u16,
        slot_label: String,
    },
    ImportConfig {
        path: PathBuf,
        config: Box<AppConfig>,
        keep_current_audio: bool,
        page_count: usize,
        slot_count: usize,
        missing_count: usize,
    },
}

pub fn load_app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon-192.png")).ok()
}

pub fn build_native_options(window: Option<&WindowGeometry>) -> eframe::NativeOptions {
    let mut viewport =
        egui::ViewportBuilder::default().with_min_inner_size([MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    if let Some(w) = window {
        let width = if w.width.is_finite() && w.width > 0.0 {
            w.width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_DIM)
        } else {
            DEFAULT_WINDOW_WIDTH
        };
        let height = if w.height.is_finite() && w.height > 0.0 {
            w.height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_DIM)
        } else {
            DEFAULT_WINDOW_HEIGHT
        };
        viewport = viewport.with_inner_size([width, height]);

        if let (Some(x), Some(y)) = (w.x, w.y)
            && x.is_finite()
            && y.is_finite()
            && (-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&x)
            && (-MAX_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&y)
        {
            viewport = viewport.with_position([x, y]);
        }

        viewport = viewport.with_maximized(w.maximized);
    } else {
        viewport = viewport.with_inner_size([DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT]);
    }

    eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        persist_window: false,
        ..Default::default()
    }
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
    pub pending_confirmation: Option<PendingConfirmation>,
    pub missing_audio_slots: Vec<MissingAudioSlot>,
    pub missing_slot_ids: HashSet<String>,
    pub missing_files_modal_open: bool,
    pub missing_banner_dismissed: bool,
    pub relocation_status: Option<String>,
    pub available_update: Option<UpdateInfo>,
    update_check_rx: Option<std::sync::mpsc::Receiver<UpdateCheckResult>>,
    startup_update_check_pending: bool,
    window_geometry_dirty: bool,
    last_window_geometry_change: Option<Instant>,
    cached_theme: Option<theme::CachedThemeState>,
    #[cfg(windows)]
    tray: windows_tray::Tray,
}

impl Default for SoundboardApp {
    fn default() -> Self {
        Self::with_parts(AppConfig::default(), None, None, None)
    }
}

impl SoundboardApp {
    pub fn into_native_app(self) -> Box<dyn eframe::App> {
        #[cfg(windows)]
        {
            Box::new(windows_tray::NativeApp::new(self))
        }
        #[cfg(not(windows))]
        {
            Box::new(self)
        }
    }

    pub fn render_ui(&mut self, ui: &mut egui::Ui) {
        self.update_logic(ui.ctx());
        self.render_contents(ui);
    }

    fn update_logic(&mut self, ctx: &egui::Context) {
        let (inner_rect, outer_rect, maximized, minimized, close_requested) = ctx.input(|i| {
            let vp = i.viewport();
            (
                vp.inner_rect,
                vp.outer_rect,
                vp.maximized.unwrap_or(false),
                vp.minimized.unwrap_or(false),
                vp.close_requested(),
            )
        });
        #[cfg(windows)]
        let track_geometry = !self.tray.is_hidden();
        #[cfg(not(windows))]
        let track_geometry = true;
        if track_geometry {
            self.update_window_geometry_from_viewport(inner_rect, outer_rect, maximized, minimized);
        }
        self.flush_window_geometry_if_needed(close_requested);
        if self.window_geometry_dirty {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        self.poll_audio_events();
        self.poll_global_hotkeys();
        self.poll_update_check();
    }

    fn render_contents(&mut self, ui: &mut egui::Ui) {
        if !self.handle_hotkey_capture(ui.ctx()) {
            self.handle_keyboard_shortcuts(ui.ctx());
        }

        let palette =
            theme::apply_m3_theme_cached(ui.ctx(), self.config.theme, &mut self.cached_theme);

        self.render_top_bar(ui, &palette);
        self.render_quick_search_results(ui, &palette);
        self.render_page_tabs(ui, &palette);
        self.render_central_grid(ui, &palette);
        self.render_slot_editor_modal(ui, &palette);
        self.render_page_settings_modal(ui, &palette);
        self.render_routing_window(ui.ctx(), &palette);
        self.render_missing_files_modal(ui.ctx(), &palette);
        self.render_confirmation_modal(ui.ctx(), &palette);
        self.render_update_available_modal(ui.ctx(), &palette);
        self.pending_key_origins_for_test.clear();
        clear_os_key_origins();
    }
}

impl eframe::App for SoundboardApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update_logic(ctx);
        #[cfg(windows)]
        self.poll_windows_tray(ctx, _frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render_contents(ui);
    }

    #[cfg(windows)]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.tray.filter_close_input(raw_input);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_window_geometry_if_needed(true);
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

    #[test]
    fn build_native_options_applies_defaults_and_saved_geometry() {
        let default_opts = build_native_options(None);
        assert_eq!(default_opts.renderer, eframe::Renderer::Glow);
        assert!(!default_opts.persist_window);
        assert_eq!(
            default_opts.viewport.inner_size,
            Some(egui::vec2(DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT))
        );
        assert_eq!(
            default_opts.viewport.min_inner_size,
            Some(egui::vec2(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT))
        );
        assert_eq!(default_opts.viewport.position, None);
        assert_ne!(default_opts.viewport.maximized, Some(true));

        let saved = WindowGeometry {
            x: Some(-800.0),
            y: Some(120.0),
            width: 1280.0,
            height: 800.0,
            maximized: true,
        };
        let saved_opts = build_native_options(Some(&saved));
        assert_eq!(saved_opts.renderer, eframe::Renderer::Glow);
        assert_eq!(
            saved_opts.viewport.inner_size,
            Some(egui::vec2(1280.0, 800.0))
        );
        assert_eq!(
            saved_opts.viewport.position,
            Some(egui::pos2(-800.0, 120.0))
        );
        assert_eq!(saved_opts.viewport.maximized, Some(true));

        // Out-of-bounds sentinel position is ignored.
        let sentinel = WindowGeometry {
            x: Some(-32000.0),
            y: Some(-32000.0),
            width: 100.0,
            height: f32::NAN,
            maximized: false,
        };
        let clamped_opts = build_native_options(Some(&sentinel));
        assert_eq!(
            clamped_opts.viewport.inner_size,
            Some(egui::vec2(MIN_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT))
        );
        assert_eq!(clamped_opts.viewport.position, None);
    }

    #[test]
    fn window_geometry_tracking_ignores_minimized_preserves_normal_on_maximize_and_flushes() {
        let dir =
            std::env::temp_dir().join(format!("soundboard-kb-ui-win-geom-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");

        let mut app =
            SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path.clone()), None, None);

        let inner = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(1100.0, 750.0));
        let outer = egui::Rect::from_min_size(egui::pos2(92.0, 70.0), egui::vec2(1116.0, 788.0));
        app.update_window_geometry_from_viewport(Some(inner), Some(outer), false, false);
        assert!(app.window_geometry_dirty);
        assert_eq!(
            app.config.window,
            Some(WindowGeometry {
                x: Some(92.0),
                y: Some(70.0),
                width: 1100.0,
                height: 750.0,
                maximized: false,
            })
        );

        // Minimized or Windows -32000 sentinel must be ignored.
        let sentinel_outer =
            egui::Rect::from_min_size(egui::pos2(-32000.0, -32000.0), egui::vec2(160.0, 28.0));
        app.update_window_geometry_from_viewport(Some(inner), Some(sentinel_outer), false, true);
        app.update_window_geometry_from_viewport(Some(inner), Some(sentinel_outer), false, false);
        assert_eq!(app.config.window.as_ref().unwrap().x, Some(92.0));

        // Maximizing preserves prior normal bounds while setting maximized = true.
        let max_inner = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1080.0));
        let max_outer = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1080.0));
        app.update_window_geometry_from_viewport(Some(max_inner), Some(max_outer), true, false);
        assert_eq!(
            app.config.window,
            Some(WindowGeometry {
                x: Some(92.0),
                y: Some(70.0),
                width: 1100.0,
                height: 750.0,
                maximized: true,
            })
        );

        // Debounced flush does not write immediately; force flush writes immediately.
        app.flush_window_geometry_if_needed(false);
        assert!(app.window_geometry_dirty);
        assert!(!cfg_path.exists());

        app.flush_window_geometry_if_needed(true);
        assert!(!app.window_geometry_dirty);
        assert!(cfg_path.exists());
        let loaded = crate::config::load_from_path(&cfg_path).expect("reload config");
        assert_eq!(loaded.window, app.config.window);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
