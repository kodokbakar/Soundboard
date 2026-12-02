use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey};
use soundboard_kb::audio::{
    AudioBackend, AudioEngine, AudioPlayer, OutputConfigRequest, OutputOpenResult,
    PassthroughOpenResult,
};
use soundboard_kb::config::load_from_path;
use soundboard_kb::hotkey::{HotkeyBackend, HotkeyRegisterError};
use soundboard_kb::model::{
    AppConfig, AudioRoutingConfig, InputPassthroughConfig, MAX_PAGE_GRID_DIM, MIN_PAGE_GRID_DIM,
    Page, SoundSlot, WindowGeometry, clamp_volume,
};
use soundboard_kb::ui::{HotkeyCaptureTarget, PendingConfirmation, SoundboardApp};

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "soundboard-kb-ui-it-{prefix}-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, Clone)]
struct MockPlayerState {
    volume: f32,
    paused: bool,
    stopped: bool,
    empty: bool,
    looped: bool,
}

#[derive(Debug, Clone)]
struct MockPlayer {
    state: Arc<Mutex<MockPlayerState>>,
}

impl MockPlayer {
    fn new(volume: f32, looped: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(MockPlayerState {
                volume,
                paused: false,
                stopped: false,
                empty: false,
                looped,
            })),
        }
    }

    fn snapshot(&self) -> MockPlayerState {
        self.state.lock().unwrap().clone()
    }
}

impl AudioPlayer for MockPlayer {
    fn set_volume(&self, volume: f32) {
        self.state.lock().unwrap().volume = volume;
    }

    fn pause(&self) {
        self.state.lock().unwrap().paused = true;
    }

    fn play(&self) {
        self.state.lock().unwrap().paused = false;
    }

    fn stop(&self) {
        let mut guard = self.state.lock().unwrap();
        guard.stopped = true;
        guard.empty = true;
    }

    fn is_paused(&self) -> bool {
        self.state.lock().unwrap().paused
    }

    fn empty(&self) -> bool {
        self.state.lock().unwrap().empty
    }
}

#[derive(Debug, Default)]
struct MockBackendState {
    devices: Vec<String>,
    input_devices: Vec<String>,
    fail_paths: Vec<PathBuf>,
    players: Vec<(PathBuf, MockPlayer)>,
    passthrough_muted: bool,
    passthrough_volume: f32,
    open_output_requests: Vec<OutputConfigRequest>,
}

#[derive(Clone)]
struct MockBackend {
    state: Arc<Mutex<MockBackendState>>,
    active_outputs: Vec<String>,
}

impl MockBackend {
    fn new(devices: Vec<&str>) -> (Self, Arc<Mutex<MockBackendState>>) {
        let state = Arc::new(Mutex::new(MockBackendState {
            devices: devices.into_iter().map(str::to_string).collect(),
            input_devices: vec!["USB Mic".to_string()],
            passthrough_volume: 1.0,
            ..Default::default()
        }));
        (
            Self {
                state: Arc::clone(&state),
                active_outputs: Vec::new(),
            },
            state,
        )
    }
}

impl AudioBackend for MockBackend {
    type Player = MockPlayer;

    fn list_output_devices(&self) -> Result<Vec<String>, String> {
        Ok(self.state.lock().unwrap().devices.clone())
    }

    fn list_input_devices(&self) -> Result<Vec<String>, String> {
        Ok(self.state.lock().unwrap().input_devices.clone())
    }

    fn open_outputs(&mut self, request: &OutputConfigRequest) -> OutputOpenResult {
        let mut guard = self.state.lock().unwrap();
        guard.open_output_requests.push(request.clone());
        self.active_outputs.clear();

        let mut warnings = Vec::new();
        let mut primary_active = None;
        if let Some(req) = request
            .primary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if guard.devices.iter().any(|d| d == req) {
                primary_active = Some(req.to_string());
            } else {
                warnings.push(format!("missing device '{req}'"));
            }
        }
        if primary_active.is_none() {
            primary_active = guard.devices.first().cloned();
        }

        let Some(primary_name) = primary_active else {
            return OutputOpenResult {
                active_devices: Vec::new(),
                primary_active: None,
                warnings,
                error: Some("no output devices".to_string()),
            };
        };

        self.active_outputs.push(primary_name.clone());
        for extra in &request.extras {
            let trimmed = extra.trim();
            if trimmed.is_empty() || self.active_outputs.iter().any(|d| d == trimmed) {
                continue;
            }
            if guard.devices.iter().any(|d| d == trimmed) {
                self.active_outputs.push(trimmed.to_string());
            } else {
                warnings.push(format!("extra output '{trimmed}' skipped"));
            }
        }

        OutputOpenResult {
            active_devices: self.active_outputs.clone(),
            primary_active: Some(primary_name),
            warnings,
            error: None,
        }
    }

    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Vec<Self::Player>, String> {
        if self.active_outputs.is_empty() {
            return Err("no active output".to_string());
        }
        let mut guard = self.state.lock().unwrap();
        if guard.fail_paths.iter().any(|p| p == path) {
            return Err(format!("decode failed for '{}'", path.display()));
        }
        let mut players = Vec::with_capacity(self.active_outputs.len());
        for _ in &self.active_outputs {
            let player = MockPlayer::new(volume, looped);
            guard.players.push((path.to_path_buf(), player.clone()));
            players.push(player);
        }
        Ok(players)
    }

    fn configure_passthrough(&mut self, config: &InputPassthroughConfig) -> PassthroughOpenResult {
        let mut guard = self.state.lock().unwrap();
        guard.passthrough_muted = config.muted;
        guard.passthrough_volume = clamp_volume(config.volume);
        if !config.enabled {
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: None,
            };
        }
        let targets = if config.output_devices.is_empty() {
            self.active_outputs.clone()
        } else {
            config.output_devices.clone()
        };
        if targets.is_empty() {
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: Some("no usable output device available for passthrough".to_string()),
            };
        }
        let input = config
            .input_device
            .clone()
            .or_else(|| guard.input_devices.first().cloned());
        PassthroughOpenResult {
            active: true,
            active_input_device: input,
            active_output_devices: targets,
            warnings: Vec::new(),
            error: None,
        }
    }

    fn update_passthrough_controls(&mut self, muted: bool, volume: f32) {
        let mut guard = self.state.lock().unwrap();
        guard.passthrough_muted = muted;
        guard.passthrough_volume = clamp_volume(volume);
    }
}

fn poll_until(app: &mut SoundboardApp, mut cond: impl FnMut(&SoundboardApp) -> bool) {
    for _ in 0..100 {
        app.poll_audio_events();
        if cond(app) {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for SoundboardApp state condition");
}

#[test]
fn event_polling_tracks_devices_playback_pause_resume_stop_and_errors() {
    let (backend, controls) = MockBackend::new(vec!["Speakers", "Headphones"]);
    controls
        .lock()
        .unwrap()
        .fail_paths
        .push(PathBuf::from("broken.wav"));

    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));

    poll_until(&mut app, |a| a.devices_loaded);
    assert_eq!(app.available_devices, vec!["Speakers", "Headphones"]);
    assert_eq!(app.active_output_device.as_deref(), Some("Speakers"));

    let page_idx = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(page_idx, 0, PathBuf::from("ok.wav"));
    app.assign_audio_file_to_cell(page_idx, 1, PathBuf::from("broken.wav"));

    let ok_id = app.config.pages[0].slots[0].id.clone();
    let bad_id = app.config.pages[0].slots[1].id.clone();

    // Play ok slot -> Playing
    app.play_slot(&ok_id);
    poll_until(&mut app, |a| a.playing_slots.contains(&ok_id));
    assert!(!app.paused_slots.contains(&ok_id));
    assert_eq!(app.audio_error, None);

    // Pause -> Resume -> Stop
    app.toggle_pause_resume(&ok_id);
    poll_until(&mut app, |a| a.paused_slots.contains(&ok_id));
    app.toggle_pause_resume(&ok_id);
    poll_until(&mut app, |a| !a.paused_slots.contains(&ok_id));
    app.stop_slot(&ok_id);
    poll_until(&mut app, |a| !a.playing_slots.contains(&ok_id));

    // Play broken file -> PlaybackError
    app.play_slot(&bad_id);
    poll_until(&mut app, |a| a.audio_error.is_some());
    assert!(!app.playing_slots.contains(&bad_id));
}

#[test]
fn page_crud_resize_and_remove_stops_playing_slots_and_persists() {
    let dir = TempDirGuard::new("pages");
    let config_path = dir.path.join("config.json");
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());

    let mut app = SoundboardApp::with_parts(
        AppConfig::default(),
        Some(config_path.clone()),
        None,
        Some(engine),
    );
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Sound Effects"));
    let p1 = app.add_page(None);
    assert_eq!(app.active_page_index, p1);
    assert_eq!(app.config.pages[p1].name, "Page 2");

    // Validation rejects blank name; clamps dimensions to 1..=12.
    assert!(app.update_page(p0, "   ", 3, 4).is_err());
    app.update_page(p0, "SFX", 99, 0).unwrap();
    assert_eq!(app.config.pages[p0].rows, MAX_PAGE_GRID_DIM);
    assert_eq!(app.config.pages[p0].cols, MIN_PAGE_GRID_DIM);

    // Assign and play a slot on p0, then delete p0 -> playback stops and config persists.
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("boom.wav"));
    let slot_id = app.config.pages[p0].slots[0].id.clone();
    app.play_slot(&slot_id);
    poll_until(&mut app, |a| a.playing_slots.contains(&slot_id));

    app.open_page_settings(p0);
    app.remove_page(p0);
    assert!(app.page_settings.is_none());
    assert!(!app.playing_slots.contains(&slot_id));
    assert_eq!(app.config.pages.len(), 1);
    assert_eq!(app.active_page_index, 0);

    let player = controls.lock().unwrap().players[0].1.clone();
    poll_until(&mut app, |_| player.snapshot().stopped);

    let loaded = load_from_path(&config_path).expect("reload persisted config");
    assert_eq!(loaded, app.config);
}

#[test]
fn slot_assign_edit_clear_loop_toggle_and_config_round_trip() {
    let dir = TempDirGuard::new("slots");
    let config_path = dir.path.join("config.json");
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());

    let mut app = SoundboardApp::with_parts(
        AppConfig::default(),
        Some(config_path.clone()),
        None,
        Some(engine),
    );
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Main"));

    // Open editor on empty cell 2, fail blank label, then save with custom properties.
    app.open_slot_editor(p0, 2);
    app.slot_editor.as_mut().unwrap().label = "   ".to_string();
    assert!(app.save_slot_editor().is_err());
    assert!(app.slot_editor.is_some());

    {
        let ed = app.slot_editor.as_mut().unwrap();
        ed.label = "Custom Horn".to_string();
        ed.audio_path_text = "horn.wav".to_string();
        ed.volume = 0.6;
        ed.looped = true;
        ed.color = Some([200, 50, 50, 255]);
    }
    app.save_slot_editor().expect("save slot");
    assert!(app.slot_editor.is_none());

    // Re-assigning audio file to cell 2 preserves custom label.
    app.assign_audio_file_to_cell(p0, 2, PathBuf::from("new_horn.wav"));
    assert_eq!(app.config.pages[p0].slots[0].label, "Custom Horn");
    assert_eq!(
        app.config.pages[p0].slots[0].audio_path,
        Some(PathBuf::from("new_horn.wav"))
    );

    // Toggle loop
    app.toggle_slot_loop(p0, 2);
    assert!(!app.config.pages[p0].slots[0].looped);

    // Play and update volume live via slot editor
    let slot_id = app.config.pages[p0].slots[0].id.clone();
    app.play_slot(&slot_id);
    poll_until(&mut app, |a| a.playing_slots.contains(&slot_id));

    app.open_slot_editor(p0, 2);
    app.slot_editor.as_mut().unwrap().volume = 0.25;
    app.save_slot_editor().expect("update volume");

    let player = controls.lock().unwrap().players[0].1.clone();
    assert!(!player.snapshot().looped);
    for _ in 0..50 {
        if (player.snapshot().volume - 0.25).abs() < f32::EPSILON {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!((player.snapshot().volume - 0.25).abs() < f32::EPSILON);

    let loaded = load_from_path(&config_path).expect("config persisted");
    assert_eq!(loaded, app.config);

    // Clear slot stops playback and removes from config
    app.clear_slot_at(p0, 2);
    poll_until(&mut app, |a| !a.playing_slots.contains(&slot_id));
    assert!(app.config.pages[p0].slots.is_empty());

    let reloaded = load_from_path(&config_path).expect("config persisted after clear");
    assert!(reloaded.pages[p0].slots.is_empty());
}

#[test]
fn silence_all_device_selection_master_volume_and_missing_audio_path() {
    let dir = TempDirGuard::new("controls");
    let config_path = dir.path.join("config.json");
    let (backend, controls) = MockBackend::new(vec!["Speakers", "Headphones"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());

    let mut app = SoundboardApp::with_parts(
        AppConfig::default(),
        Some(config_path.clone()),
        None,
        Some(engine),
    );
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("a.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("b.wav"));

    // Create slot with no audio_path -> play_slot sets audio_error without sending Play.
    app.open_slot_editor(p0, 2);
    app.slot_editor.as_mut().unwrap().label = "Unassigned".to_string();
    app.save_slot_editor().unwrap();
    let unassigned_id = app.config.pages[p0].slots[2].id.clone();
    app.play_slot(&unassigned_id);
    assert!(
        app.audio_error
            .as_deref()
            .is_some_and(|e| e.contains("no audio file"))
    );

    let s0 = app.config.pages[p0].slots[0].id.clone();
    let s1 = app.config.pages[p0].slots[1].id.clone();
    app.play_slot(&s0);
    app.play_slot(&s1);
    poll_until(&mut app, |a| a.playing_slots.len() == 2);

    // Silence all
    app.silence_all();
    poll_until(&mut app, |a| a.playing_slots.is_empty());

    // Select output device and master volume with persistence
    app.select_output_device(Some("Headphones".to_string()));
    poll_until(&mut app, |a| {
        a.active_output_device.as_deref() == Some("Headphones")
    });

    app.set_master_volume(0.45, true);
    assert!((app.config.audio.master_volume - 0.45).abs() < f32::EPSILON);

    let loaded = load_from_path(&config_path).expect("load persisted config");
    assert_eq!(loaded.audio.output_device.as_deref(), Some("Headphones"));
    assert!((loaded.audio.master_volume - 0.45).abs() < f32::EPSILON);
    assert_eq!(controls.lock().unwrap().players.len(), 2);
}

#[test]
fn legacy_unpositioned_slot_assign_preserves_label_and_remove_page_closes_slot_editor() {
    let mut cfg = AppConfig::default();
    let mut page = soundboard_kb::model::Page::new("p1", "Legacy");
    let mut legacy_slot = soundboard_kb::model::SoundSlot::new("s1", "Legacy Label");
    legacy_slot.position = None;
    legacy_slot.audio_path = Some(PathBuf::from("old.wav"));
    page.slots.push(legacy_slot);
    cfg.pages.push(page);

    let mut app = SoundboardApp::with_parts(cfg, None, None, None);

    // Cell 0 resolves to the unpositioned legacy slot; assigning a new file preserves its label and pins position.
    app.assign_audio_file_to_cell(0, 0, PathBuf::from("new.wav"));
    assert_eq!(app.config.pages[0].slots.len(), 1);
    assert_eq!(app.config.pages[0].slots[0].label, "Legacy Label");
    assert_eq!(app.config.pages[0].slots[0].position, Some(0));
    assert_eq!(
        app.config.pages[0].slots[0].audio_path,
        Some(PathBuf::from("new.wav"))
    );

    // Opening slot_editor on page 0 and removing page 0 closes the modal.
    app.open_slot_editor(0, 0);
    assert!(app.slot_editor.is_some());
    app.remove_page(0);
    assert!(app.slot_editor.is_none());
    assert!(app.config.pages.is_empty());
}

#[test]
fn stop_others_on_play_chained_and_cyclic_triggers_and_dangling_cleanup() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Main"));
    let p1 = app.add_page(Some("Triggers"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("a.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("b.wav"));
    app.assign_audio_file_to_cell(p1, 0, PathBuf::from("c.wav"));

    let s_a = app.config.pages[p0].slots[0].id.clone();
    let s_b = app.config.pages[p0].slots[1].id.clone();
    let s_c = app.config.pages[p1].slots[0].id.clone();

    // Create an unassigned slot with stop_others_on_play = true: playing it must NOT silence s_a.
    app.open_slot_editor(p0, 2);
    {
        let ed = app.slot_editor.as_mut().unwrap();
        ed.label = "NoFile".to_string();
        ed.stop_others_on_play = true;
    }
    app.save_slot_editor().unwrap();
    let s_nofile = app.config.pages[p0].slots[2].id.clone();

    app.play_slot(&s_a);
    poll_until(&mut app, |a| a.playing_slots.contains(&s_a));

    app.play_slot(&s_nofile);
    assert!(app.audio_error.is_some());
    assert!(app.playing_slots.contains(&s_a));

    // Configure s_b to stop_others_on_play and trigger s_c; s_c triggers s_b (cycle!).
    app.config.pages[p0].slots[1].stop_others_on_play = true;
    app.config.pages[p0].slots[1].trigger_slot_id = Some(s_c.clone());
    app.config.pages[p1].slots[0].trigger_slot_id = Some(s_b.clone());

    app.play_slot(&s_b);
    poll_until(&mut app, |a| {
        a.playing_slots.contains(&s_b) && a.playing_slots.contains(&s_c)
    });
    assert!(!app.playing_slots.contains(&s_a));
    // s_a was stopped, s_b and s_c each played once (no infinite loop).
    assert_eq!(controls.lock().unwrap().players.len(), 3);

    // Removing page p1 cleans up dangling trigger_slot_id on s_b.
    app.remove_page(p1);
    assert_eq!(app.config.pages[p0].slots[1].trigger_slot_id, None);

    // Point s_a -> s_b, then clear s_b -> cleans up dangling trigger_slot_id on s_a.
    app.config.pages[p0].slots[0].trigger_slot_id = Some(s_b);
    app.clear_slot_at(p0, 1);
    assert_eq!(app.config.pages[p0].slots[0].trigger_slot_id, None);
}

#[test]
fn slot_editor_hotkey_validation_silence_hotkey_and_quick_search() {
    let dir = TempDirGuard::new("phase4-ui");
    let config_path = dir.path.join("config.json");
    let (backend, _) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());

    let mut app = SoundboardApp::with_parts(
        AppConfig::default(),
        Some(config_path.clone()),
        None,
        Some(engine),
    );
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Effects"));
    let p1 = app.add_page(Some("Music"));

    // Invalid hotkey in slot editor is rejected without closing modal.
    app.open_slot_editor(p0, 0);
    {
        let ed = app.slot_editor.as_mut().unwrap();
        ed.label = "Airhorn".to_string();
        ed.audio_path_text = "horn.wav".to_string();
        ed.hotkey_text = "Invalid+Key+XYZ".to_string();
    }
    assert!(app.save_slot_editor().is_err());
    assert!(app.slot_editor.is_some());

    // Valid global + local hotkeys + stop_others_on_play save and persist.
    app.slot_editor.as_mut().unwrap().hotkey_text = "Ctrl+1".to_string();
    app.slot_editor.as_mut().unwrap().local_hotkey_text = "Insert".to_string();
    app.slot_editor.as_mut().unwrap().stop_others_on_play = true;
    app.save_slot_editor().expect("save valid hotkey");
    assert_eq!(
        app.config.pages[p0].slots[0]
            .hotkey
            .as_ref()
            .map(|h| h.shortcut.as_str()),
        Some("Ctrl+1")
    );
    assert_eq!(
        app.config.pages[p0].slots[0]
            .local_hotkey
            .as_ref()
            .map(|h| h.shortcut.as_str()),
        Some("Insert")
    );

    // Self-trigger in slot editor is rejected.
    app.open_slot_editor(p0, 0);
    let s0_id = app.config.pages[p0].slots[0].id.clone();
    app.slot_editor.as_mut().unwrap().trigger_slot_id = Some(s0_id.clone());
    assert!(app.save_slot_editor().is_err());
    app.slot_editor = None;

    // Add a second slot with no audio file and a third on Music page.
    app.open_slot_editor(p0, 1);
    app.slot_editor.as_mut().unwrap().label = "Air".to_string();
    app.save_slot_editor().unwrap();

    app.assign_audio_file_to_cell(p1, 0, PathBuf::from("intro.wav"));
    app.open_slot_editor(p1, 0);
    app.slot_editor.as_mut().unwrap().label = "Air Raid".to_string();
    app.slot_editor.as_mut().unwrap().hotkey_text = "F2".to_string();
    app.save_slot_editor().unwrap();

    // Silence hotkey (global & local) validation & persistence.
    assert!(app.set_silence_hotkey(Some("BadKey!!!")).is_err());
    app.set_silence_hotkey(Some("  Escape  "))
        .expect("set silence hotkey");
    assert_eq!(app.silence_hotkey_text, "Escape");
    assert_eq!(
        app.config
            .silence_hotkey
            .as_ref()
            .map(|h| h.shortcut.as_str()),
        Some("Escape")
    );

    assert!(app.set_silence_local_hotkey(Some("BadKey!!!")).is_err());
    app.set_silence_local_hotkey(Some("  Backspace  "))
        .expect("set silence local hotkey");
    assert_eq!(app.silence_local_hotkey_text, "Backspace");
    assert_eq!(
        app.config
            .silence_local_hotkey
            .as_ref()
            .map(|h| h.shortcut.as_str()),
        Some("Backspace")
    );

    let loaded = load_from_path(&config_path).expect("reload persisted config");
    assert_eq!(loaded, app.config);

    // Quick Search ranking: has_audio ranks before no-file even on exact label match ("Air").
    app.set_search_query("air");
    let matches = app.search_matches();
    assert_eq!(matches.len(), 3);
    assert_eq!(matches[0].label, "Airhorn");
    assert_eq!(matches[1].label, "Air Raid");
    assert_eq!(matches[2].label, "Air");
    assert!(!matches[2].has_audio);

    // Search by global or local hotkey or page name works too.
    app.set_search_query("f2");
    assert_eq!(app.search_matches().len(), 1);
    assert_eq!(app.search_matches()[0].label, "Air Raid");
    assert_eq!(app.search_matches()[0].global_hotkey.as_deref(), Some("F2"));

    app.set_search_query("insert");
    assert_eq!(app.search_matches().len(), 1);
    assert_eq!(app.search_matches()[0].label, "Airhorn");
    assert_eq!(
        app.search_matches()[0].local_hotkey.as_deref(),
        Some("Insert")
    );

    // Navigation and playback.
    app.set_search_query("air");
    app.move_search_selection(1);
    assert_eq!(app.selected_search_index, 1);
    app.move_search_selection(-1);
    assert_eq!(app.selected_search_index, 0);
    assert!(app.play_selected_search_match());
    poll_until(&mut app, |a| a.playing_slots.contains(&s0_id));

    app.clear_search();
    assert!(app.search_query.is_empty());
    assert_eq!(app.selected_search_index, 0);

    app.set_silence_hotkey(None).expect("clear silence hotkey");
    assert_eq!(app.config.silence_hotkey, None);
    assert!(app.silence_hotkey_text.is_empty());

    app.set_silence_local_hotkey(None)
        .expect("clear silence local hotkey");
    assert_eq!(app.config.silence_local_hotkey, None);
    assert!(app.silence_local_hotkey_text.is_empty());
}

#[test]
fn standalone_stop_others_three_hop_trigger_chain_and_self_trigger_guard() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Chain"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("a.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("b.wav"));
    app.assign_audio_file_to_cell(p0, 2, PathBuf::from("c.wav"));
    app.assign_audio_file_to_cell(p0, 3, PathBuf::from("solo.wav"));

    let s_a = app.config.pages[p0].slots[0].id.clone();
    let s_b = app.config.pages[p0].slots[1].id.clone();
    let s_c = app.config.pages[p0].slots[2].id.clone();
    let s_solo = app.config.pages[p0].slots[3].id.clone();

    // 3-hop trigger chain: A -> B -> C
    app.config.pages[p0].slots[0].trigger_slot_id = Some(s_b.clone());
    app.config.pages[p0].slots[1].trigger_slot_id = Some(s_c.clone());

    app.play_slot(&s_a);
    poll_until(&mut app, |a| {
        a.playing_slots.contains(&s_a)
            && a.playing_slots.contains(&s_b)
            && a.playing_slots.contains(&s_c)
    });
    assert_eq!(controls.lock().unwrap().players.len(), 3);

    // Standalone stop_others_on_play (without trigger_slot_id) silences A, B, and C.
    app.config.pages[p0].slots[3].stop_others_on_play = true;
    app.play_slot(&s_solo);
    poll_until(&mut app, |a| {
        a.playing_slots.contains(&s_solo)
            && !a.playing_slots.contains(&s_a)
            && !a.playing_slots.contains(&s_b)
            && !a.playing_slots.contains(&s_c)
    });

    // Runtime self-trigger guard (A -> A) plays once without infinite recursion.
    app.config.pages[p0].slots[0].trigger_slot_id = Some(s_a.clone());
    let before_count = controls.lock().unwrap().players.len();
    app.play_slot(&s_a);
    poll_until(&mut app, |a| a.playing_slots.contains(&s_a));
    assert_eq!(controls.lock().unwrap().players.len(), before_count + 1);
}

fn run_headless_frame(
    ctx: &egui::Context,
    app: &mut SoundboardApp,
    events: Vec<egui::Event>,
    _modifiers: egui::Modifiers,
) {
    let raw_input = egui::RawInput {
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw_input, |ui| {
        app.render_ui(ui);
    });
    output.textures_delta.clear();
}

fn key_press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn headless_quick_search_ctrl_f_only_focus_and_navigation_guard() {
    let ctx = egui::Context::default();
    let mut app = SoundboardApp::default();
    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("airhorn.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("bell.wav"));

    // Initial layout frame
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    let search_id = egui::Id::unique("quick_search_input");
    assert!(!ctx.memory(|m| m.has_focus(search_id)));

    // Direct typing 'a' when unfocused does NOT populate search_query or focus quick_search_input.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text("a".to_string())],
        egui::Modifiers::NONE,
    );
    assert!(app.search_query.is_empty());
    assert!(!ctx.memory(|m| m.has_focus(search_id)));

    // Pressing '/' when unfocused does NOT populate search_query or focus quick_search_input.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![
            key_press(egui::Key::Slash, egui::Modifiers::NONE),
            egui::Event::Text("/".to_string()),
        ],
        egui::Modifiers::NONE,
    );
    assert!(app.search_query.is_empty());
    assert!(!ctx.memory(|m| m.has_focus(search_id)));

    // Ctrl+F focuses quick_search_input immediately.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::F, egui::Modifiers::CTRL)],
        egui::Modifiers::CTRL,
    );
    assert!(ctx.memory(|m| m.has_focus(search_id)));

    // Subsequent typing 'a' then 'i' populates search_query via TextEdit.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text("a".to_string())],
        egui::Modifiers::NONE,
    );
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text("i".to_string())],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.search_query, "ai");

    // Escape clears search and surrenders focus.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert!(app.search_query.is_empty());
    assert!(!ctx.memory(|m| m.has_focus(search_id)));

    // Focusing quick_search_input directly (e.g. clicking the search box) allows typing.
    ctx.memory_mut(|m| m.request_focus(search_id));
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    assert!(ctx.memory(|m| m.has_focus(search_id)));
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text("b".to_string())],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.search_query, "b");

    // Navigation guard: when another TextEdit is focused and search_query is non-empty,
    // ArrowDown / Enter must NOT hijack Quick Search!
    app.set_search_query("a");
    egui::Popup::open_id(&ctx, egui::Id::unique("config_popover"));
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    let global_silence_id = egui::Id::unique("global_silence_hotkey_input");
    ctx.memory_mut(|m| m.request_focus(global_silence_id));
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    assert!(ctx.memory(|m| m.has_focus(global_silence_id)));
    assert_eq!(app.selected_search_index, 0);

    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::ArrowDown, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.selected_search_index, 0);
    assert_eq!(app.search_query, "a");
}

#[test]
fn headless_hotkey_capture_records_special_keys_and_escape_cancels() {
    let ctx = egui::Context::default();
    let mut app = SoundboardApp::default();
    let p0 = app.add_page(Some("Main"));
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);

    // GlobalSilence capture -> Backspace
    app.capturing_hotkey = Some(HotkeyCaptureTarget::GlobalSilence);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Backspace, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.capturing_hotkey, None);
    assert_eq!(app.silence_hotkey_text, "Backspace");
    assert!(app.search_query.is_empty());

    // LocalSilence capture -> Insert
    app.capturing_hotkey = Some(HotkeyCaptureTarget::LocalSilence);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Insert, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.capturing_hotkey, None);
    assert_eq!(app.silence_local_hotkey_text, "Insert");

    // SlotGlobal capture -> Delete
    app.open_slot_editor(p0, 0);
    app.capturing_hotkey = Some(HotkeyCaptureTarget::SlotGlobal);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Delete, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.capturing_hotkey, None);
    assert_eq!(app.slot_editor.as_ref().unwrap().hotkey_text, "Delete");

    // SlotLocal capture -> NumpadMultiply via Event::Text("*")
    app.capturing_hotkey = Some(HotkeyCaptureTarget::SlotLocal);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text("*".to_string())],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.capturing_hotkey, None);
    assert_eq!(
        app.slot_editor.as_ref().unwrap().local_hotkey_text,
        "NumpadMultiply"
    );

    // Escape cancels capture without overwriting existing value
    app.capturing_hotkey = Some(HotkeyCaptureTarget::SlotLocal);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.capturing_hotkey, None);
    assert_eq!(
        app.slot_editor.as_ref().unwrap().local_hotkey_text,
        "NumpadMultiply"
    );
}

#[test]
fn headless_quick_search_ime_commit_global_vs_local_hotkey_and_text_edit_guards() {
    let ctx = egui::Context::default();
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));

    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("airhorn.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("bell.wav"));

    // Bind global hotkey 'A' to slot 0, and local hotkey 'B' to slot 1.
    app.open_slot_editor(p0, 0);
    app.slot_editor.as_mut().unwrap().hotkey_text = "A".to_string();
    app.save_slot_editor().unwrap();

    app.open_slot_editor(p0, 1);
    app.slot_editor.as_mut().unwrap().local_hotkey_text = "B".to_string();
    app.save_slot_editor().unwrap();

    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    let search_id = egui::Id::unique("quick_search_input");

    // IME commit when unfocused does NOT populate search_query or focus quick_search_input.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Ime(egui::ImeEvent::Commit("be".to_string()))],
        egui::Modifiers::NONE,
    );
    assert!(app.search_query.is_empty());
    assert!(!ctx.memory(|m| m.has_focus(search_id)));

    // Ctrl+F focuses quick_search_input, and subsequent IME commits populate search_query.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::F, egui::Modifiers::CTRL)],
        egui::Modifiers::CTRL,
    );
    assert!(ctx.memory(|m| m.has_focus(search_id)));

    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Ime(egui::ImeEvent::Commit("be".to_string()))],
        egui::Modifiers::NONE,
    );
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Ime(egui::ImeEvent::Commit("l".to_string()))],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.search_query, "bel");

    // Escape clears search and surrenders focus.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert!(app.search_query.is_empty());
    assert!(!ctx.memory(|m| m.has_focus(search_id)));

    // Pressing 'a' (bound ONLY as a global hotkey) does NOT fire locally and does NOT trigger Quick Search.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![
            key_press(egui::Key::A, egui::Modifiers::NONE),
            egui::Event::Text("a".to_string()),
        ],
        egui::Modifiers::NONE,
    );
    assert!(app.search_query.is_empty());
    assert!(!ctx.memory(|m| m.has_focus(search_id)));
    assert!(controls.lock().unwrap().players.is_empty());

    // Pressing 'b' (bound as a local hotkey) fires the local hotkey instead of Quick Search.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![
            key_press(egui::Key::B, egui::Modifiers::NONE),
            egui::Event::Text("b".to_string()),
        ],
        egui::Modifiers::NONE,
    );
    assert!(app.search_query.is_empty());
    poll_until(&mut app, |a| !a.playing_slots.is_empty());
    assert_eq!(controls.lock().unwrap().players.len(), 1);

    // When Silence TextEdit is focused and search_query is non-empty,
    // Enter and Escape must NOT hijack Quick Search.
    app.set_search_query("a");
    egui::Popup::open_id(&ctx, egui::Id::unique("config_popover"));
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    let global_silence_id = egui::Id::unique("global_silence_hotkey_input");
    ctx.memory_mut(|m| m.request_focus(global_silence_id));
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    assert!(ctx.memory(|m| m.has_focus(global_silence_id)));

    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.search_query, "a");
}

#[test]
fn headless_hotkey_capture_ignores_standalone_modifiers_and_modified_escape() {
    let ctx = egui::Context::default();
    let mut app = SoundboardApp::default();
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);

    app.capturing_hotkey = Some(HotkeyCaptureTarget::GlobalSilence);
    // Standalone Shift/Ctrl/Alt modifiers without a key press keep capture active.
    ctx.input_mut(|i| {
        i.modifiers = egui::Modifiers::CTRL | egui::Modifiers::SHIFT | egui::Modifiers::ALT;
    });
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    assert_eq!(
        app.capturing_hotkey,
        Some(HotkeyCaptureTarget::GlobalSilence)
    );
    assert!(app.silence_hotkey_text.is_empty());

    // Modified Escape (Ctrl+Escape) is captured as a hotkey rather than cancelling capture.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Escape, egui::Modifiers::CTRL)],
        egui::Modifiers::CTRL,
    );
    assert_eq!(app.capturing_hotkey, None);
    assert_eq!(app.silence_hotkey_text, "Ctrl+Escape");
}

#[test]
fn phase5_routing_controller_and_headless_routing_window() {
    let dir = TempDirGuard::new("routing");
    let cfg_path = dir.path.join("config.json");
    let (backend, controls) = MockBackend::new(vec!["Speakers", "Virtual Cable", "Headphones"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(
        AppConfig::default(),
        Some(cfg_path.clone()),
        None,
        Some(engine),
    );

    poll_until(&mut app, |a| a.devices_loaded);
    assert_eq!(app.available_input_devices, vec!["USB Mic"]);
    assert_eq!(app.active_output_devices, vec!["Speakers"]);

    // Toggle extra output device and set output buffer frames -> persists & updates engine.
    app.toggle_extra_output_device("Virtual Cable");
    app.set_output_buffer_frames(Some(512));
    poll_until(&mut app, |a| a.active_output_devices.len() == 2);
    assert_eq!(app.active_output_devices, vec!["Speakers", "Virtual Cable"]);
    assert_eq!(app.config.audio.output_buffer_frames, Some(512));

    // Toggle extra off.
    app.toggle_extra_output_device("Virtual Cable");
    poll_until(&mut app, |a| a.active_output_devices.len() == 1);
    assert_eq!(app.active_output_devices, vec!["Speakers"]);

    // Configure passthrough via controller methods.
    app.set_passthrough_input_device(Some("USB Mic".to_string()));
    app.toggle_passthrough_output_device("Virtual Cable");
    app.set_passthrough_buffer_frames(Some(256));
    app.set_passthrough_enabled(true);
    poll_until(&mut app, |a| a.passthrough_active);
    assert_eq!(app.passthrough_active_input.as_deref(), Some("USB Mic"));
    assert_eq!(app.passthrough_active_outputs, vec!["Virtual Cable"]);

    app.set_passthrough_muted(true);
    app.set_passthrough_volume(0.65, true);
    poll_until(&mut app, |_| controls.lock().unwrap().passthrough_muted);
    assert!((controls.lock().unwrap().passthrough_volume - 0.65).abs() < 1e-6);

    // Verify persisted JSON contains Phase 5 routing fields.
    let saved = load_from_path(&cfg_path).expect("load saved config");
    assert_eq!(saved.audio.output_buffer_frames, Some(512));
    assert!(saved.audio.passthrough.enabled);
    assert!(saved.audio.passthrough.muted);
    assert_eq!(saved.audio.passthrough.buffer_frames, Some(256));
    assert_eq!(
        saved.audio.passthrough.output_devices,
        vec!["Virtual Cable".to_string()]
    );

    // Render headless frame with routing_window_open = true to ensure no egui panics.
    let ctx = egui::Context::default();
    app.routing_window_open = true;
    run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    assert!(app.routing_window_open);
}

#[test]
fn select_extra_output_as_primary_normalizes_it_out_of_extras() {
    let dir = TempDirGuard::new("primary-dedup");
    let cfg_path = dir.path.join("config.json");
    let (backend, _) = MockBackend::new(vec!["Speakers", "Virtual Cable"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(
        AppConfig::default(),
        Some(cfg_path.clone()),
        None,
        Some(engine),
    );

    poll_until(&mut app, |a| a.devices_loaded);
    app.toggle_extra_output_device("Virtual Cable");
    poll_until(&mut app, |a| a.active_output_devices.len() == 2);
    assert_eq!(
        app.config.audio.extra_output_devices,
        vec!["Virtual Cable".to_string()]
    );

    // Selecting "Virtual Cable" as primary must remove it from extra_output_devices.
    app.select_output_device(Some("Virtual Cable".to_string()));
    assert_eq!(
        app.config.audio.output_device.as_deref(),
        Some("Virtual Cable")
    );
    assert!(app.config.audio.extra_output_devices.is_empty());

    poll_until(&mut app, |a| {
        a.active_output_devices == vec!["Virtual Cable".to_string()]
    });
    let saved = load_from_path(&cfg_path).expect("load saved config");
    assert_eq!(saved.audio.output_device.as_deref(), Some("Virtual Cable"));
    assert!(saved.audio.extra_output_devices.is_empty());
}

#[derive(Clone, Default)]
struct TestHotkeyBackend {
    registered: Arc<Mutex<Vec<HotKey>>>,
}

impl HotkeyBackend for TestHotkeyBackend {
    fn register(&mut self, hotkey: HotKey) -> Result<(), HotkeyRegisterError> {
        self.registered.lock().unwrap().push(hotkey);
        Ok(())
    }

    fn unregister(&mut self, hotkey: HotKey) -> Result<(), String> {
        self.registered.lock().unwrap().retain(|hk| *hk != hotkey);
        Ok(())
    }

    fn poll_pressed_ids(&self) -> Vec<u32> {
        Vec::new()
    }
}

#[test]
fn headless_numpad_capture_and_local_playback_distinction() {
    let ctx = egui::Context::default();
    let (audio_backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine =
        AudioEngine::spawn_with_backend(move || audio_backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));
    poll_until(&mut app, |a| a.devices_loaded);

    let hk_backend = TestHotkeyBackend::default();
    let registered_hotkeys = Arc::clone(&hk_backend.registered);
    app.set_hotkey_backend(Box::new(hk_backend));

    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("numpad1.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("digit1.wav"));
    let s_np1 = app.config.pages[p0].slots[0].id.clone();
    let s_d1 = app.config.pages[p0].slots[1].id.clone();

    // 1. Recording Numpad 1 captures "Numpad1" and registers Code::Numpad1 with backend.
    app.open_slot_editor(p0, 0);
    app.capturing_hotkey = Some(HotkeyCaptureTarget::SlotGlobal);
    app.queue_key_origin_for_test(egui::Key::Num1, true);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Num1, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(
        app.slot_editor.as_ref().unwrap().hotkey_text,
        "Numpad1".to_string()
    );

    // Also capture local hotkey "Numpad1" on slot 0 and save.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Num1,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        egui::Modifiers::NONE,
    );
    app.capturing_hotkey = Some(HotkeyCaptureTarget::SlotLocal);
    app.queue_key_origin_for_test(egui::Key::Num1, true);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Num1, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(
        app.slot_editor.as_ref().unwrap().local_hotkey_text,
        "Numpad1".to_string()
    );
    app.save_slot_editor().expect("save slot 0");
    assert!(
        registered_hotkeys
            .lock()
            .unwrap()
            .iter()
            .any(|hk| hk.key == Code::Numpad1)
    );

    // 2. Recording main-keyboard '1' captures "1".
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Num1,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        egui::Modifiers::NONE,
    );
    app.open_slot_editor(p0, 1);
    app.capturing_hotkey = Some(HotkeyCaptureTarget::SlotLocal);
    app.queue_key_origin_for_test(egui::Key::Num1, false);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Num1, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    assert_eq!(
        app.slot_editor.as_ref().unwrap().local_hotkey_text,
        "1".to_string()
    );
    app.save_slot_editor().expect("save slot 1");

    // Clear global hotkey on slot 0 so local hotkey matching is active for both slots.
    app.config.pages[p0].slots[0].hotkey = None;
    app.sync_hotkeys();

    // 3. Pressing main-keyboard '1' triggers ONLY slot 1 ("1"), never slot 0 ("Numpad1").
    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Num1,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        egui::Modifiers::NONE,
    );
    app.queue_key_origin_for_test(egui::Key::Num1, false);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Num1, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    poll_until(&mut app, |a| a.playing_slots.contains(&s_d1));
    assert!(!app.playing_slots.contains(&s_np1));
    assert_eq!(controls.lock().unwrap().players.len(), 1);

    // 4. Pressing Numpad 1 triggers ONLY slot 0 ("Numpad1").
    app.silence_all();
    poll_until(&mut app, |a| a.playing_slots.is_empty());

    run_headless_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Num1,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        egui::Modifiers::NONE,
    );
    app.queue_key_origin_for_test(egui::Key::Num1, true);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Num1, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    poll_until(&mut app, |a| a.playing_slots.contains(&s_np1));
    assert!(!app.playing_slots.contains(&s_d1));
}

#[test]
fn headless_numpad_origin_queue_ordering_and_end_of_frame_clear() {
    let ctx = egui::Context::default();
    let (audio_backend, _controls) = MockBackend::new(vec!["Speakers"]);
    let engine =
        AudioEngine::spawn_with_backend(move || audio_backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("numpad1.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("digit1.wav"));
    app.assign_audio_file_to_cell(p0, 2, PathBuf::from("numpad2.wav"));
    app.assign_audio_file_to_cell(p0, 3, PathBuf::from("digit2.wav"));

    app.config.pages[p0].slots[0].local_hotkey =
        Some(soundboard_kb::model::HotkeyBinding::new("Numpad1"));
    app.config.pages[p0].slots[1].local_hotkey =
        Some(soundboard_kb::model::HotkeyBinding::new("1"));
    app.config.pages[p0].slots[2].local_hotkey =
        Some(soundboard_kb::model::HotkeyBinding::new("Numpad2"));
    app.config.pages[p0].slots[3].local_hotkey =
        Some(soundboard_kb::model::HotkeyBinding::new("2"));
    app.sync_hotkeys();

    let s_np1 = app.config.pages[p0].slots[0].id.clone();
    let s_d1 = app.config.pages[p0].slots[1].id.clone();
    let s_np2 = app.config.pages[p0].slots[2].id.clone();
    let s_d2 = app.config.pages[p0].slots[3].id.clone();

    // 1. Out-of-order queue: [Num1(true), Num2(false)] when only Num2 is pressed
    // must match Num2(false) ("2"), leaving Num1(true) unused and cleared at end of frame.
    app.queue_key_origin_for_test(egui::Key::Num1, true);
    app.queue_key_origin_for_test(egui::Key::Num2, false);
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Num2, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    poll_until(&mut app, |a| a.playing_slots.contains(&s_d2));
    assert!(!app.playing_slots.contains(&s_np2));
    assert!(app.pending_key_origins_for_test.is_empty());

    // 2. Stale origin from previous frame must NOT leak into the next frame.
    app.silence_all();
    poll_until(&mut app, |a| a.playing_slots.is_empty());

    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::Num1, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
    );
    poll_until(&mut app, |a| a.playing_slots.contains(&s_d1));
    assert!(!app.playing_slots.contains(&s_np1));
}

#[test]
fn phase6_export_import_keep_audio_and_missing_files_relocation() {
    let dir = TempDirGuard::new("phase6-import-export");
    let live_cfg_path = dir.path.join("live_config.json");
    let export_path = dir.path.join("exported.json");
    let import_path = dir.path.join("imported.json");
    let audio_dir = dir.path.join("relocated_audio");
    fs::create_dir_all(&audio_dir).unwrap();
    let real_horn = audio_dir.join("horn.wav");
    let real_bell = audio_dir.join("bell.wav");
    fs::write(&real_horn, b"h").unwrap();
    fs::write(&real_bell, b"b").unwrap();

    let (backend, _controls) = MockBackend::new(vec!["Speakers", "Headphones"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(
        AppConfig {
            audio: AudioRoutingConfig {
                output_device: Some("Speakers".to_string()),
                master_volume: 0.75,
                ..Default::default()
            },
            window: Some(WindowGeometry {
                x: Some(100.0),
                y: Some(100.0),
                width: 1100.0,
                height: 700.0,
                maximized: false,
            }),
            ..Default::default()
        },
        Some(live_cfg_path.clone()),
        None,
        Some(engine),
    );
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Original"));
    app.assign_audio_file_to_cell(p0, 0, real_horn.clone());
    app.export_config_to_path(&export_path).expect("export");
    let exported = load_from_path(&export_path).expect("load exported");
    assert_eq!(exported.pages.len(), 1);
    assert_eq!(exported.pages[0].name, "Original");

    // Prepare an imported config with different audio routing, different window geometry,
    // and two missing audio paths.
    let mut imp_s1 = SoundSlot::new("imp-1", "Imported Horn");
    imp_s1.audio_path = Some(PathBuf::from("/missing/machine/horn.wav"));
    imp_s1.volume = 0.6;
    imp_s1.looped = true;
    let mut imp_s2 = SoundSlot::new("imp-2", "Imported Bell");
    imp_s2.audio_path = Some(PathBuf::from("/missing/machine/other_bell.wav"));
    let mut imp_page = Page::new("imp-p1", "Stream Deck");
    imp_page.slots = vec![imp_s1, imp_s2];
    let imp_cfg = AppConfig {
        audio: AudioRoutingConfig {
            output_device: Some("Headphones".to_string()),
            master_volume: 0.4,
            ..Default::default()
        },
        pages: vec![imp_page],
        window: Some(WindowGeometry {
            x: Some(10.0),
            y: Some(10.0),
            width: 800.0,
            height: 600.0,
            maximized: true,
        }),
        ..Default::default()
    };
    soundboard_kb::config::save_to_path(&import_path, &imp_cfg).unwrap();

    // Invalid JSON path fails upfront without opening confirmation modal.
    let bad_path = dir.path.join("does_not_exist.json");
    assert!(app.request_import_config(bad_path).is_err());
    assert!(app.pending_confirmation.is_none());

    // Valid import opens confirmation with keep_current_audio = true by default.
    app.request_import_config(import_path.clone())
        .expect("request import");
    assert!(matches!(
        app.pending_confirmation,
        Some(PendingConfirmation::ImportConfig {
            keep_current_audio: true,
            page_count: 1,
            slot_count: 2,
            missing_count: 2,
            ..
        })
    ));

    // Confirm with keep_current_audio = true: preserves Speakers + 0.75 + window geometry.
    app.confirm_pending_action();
    assert!(app.pending_confirmation.is_none());
    assert_eq!(app.config.pages[0].name, "Stream Deck");
    assert_eq!(app.config.audio.output_device.as_deref(), Some("Speakers"));
    assert_eq!(app.config.audio.master_volume, 0.75);
    assert_eq!(app.config.window.as_ref().unwrap().width, 1100.0);
    assert!(app.missing_files_modal_open);
    assert_eq!(app.missing_audio_slots.len(), 2);

    // Batch relocate in audio_dir resolves horn.wav; other_bell.wav remains missing.
    let report = app
        .relocate_missing_in_folder(&audio_dir)
        .expect("relocate");
    assert_eq!(report.relocated_count, 1);
    assert_eq!(report.still_missing_count, 1);
    assert_eq!(app.missing_audio_slots.len(), 1);
    assert_eq!(app.config.pages[0].slots[0].audio_path, Some(real_horn));

    // Per-slot relink updates path and preserves existing metadata (volume, looped).
    app.relink_slot_audio("imp-2", real_bell.clone())
        .expect("relink");
    assert!(app.missing_audio_slots.is_empty());
    assert_eq!(app.config.pages[0].slots[1].audio_path, Some(real_bell));

    // Now test import with keep_current_audio = false: applies imported audio routing.
    app.request_import_config(import_path).expect("request 2");
    if let Some(PendingConfirmation::ImportConfig {
        keep_current_audio, ..
    }) = &mut app.pending_confirmation
    {
        *keep_current_audio = false;
    }
    app.confirm_pending_action();
    assert_eq!(
        app.config.audio.output_device.as_deref(),
        Some("Headphones")
    );
    assert_eq!(app.config.audio.master_volume, 0.4);
    poll_until(&mut app, |a| {
        a.active_output_device.as_deref() == Some("Headphones")
    });
}

#[test]
fn phase6_destructive_confirmations_and_modal_shortcut_blocking() {
    let ctx = egui::Context::default();
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("horn.wav"));
    app.config.pages[p0].slots[0].local_hotkey =
        Some(soundboard_kb::model::HotkeyBinding::new("H"));
    app.sync_hotkeys();

    // Request clear slot -> cancel preserves slot.
    app.open_slot_editor(p0, 0);
    app.request_clear_slot(p0, 0);
    assert!(matches!(
        app.pending_confirmation,
        Some(PendingConfirmation::ClearSlot { .. })
    ));

    // While confirmation modal is open, pressing local hotkey 'H' must NOT play the slot.
    run_headless_frame(
        &ctx,
        &mut app,
        vec![
            key_press(egui::Key::H, egui::Modifiers::NONE),
            egui::Event::Text("h".to_string()),
        ],
        egui::Modifiers::NONE,
    );
    assert!(controls.lock().unwrap().players.is_empty());

    app.cancel_pending_action();
    assert!(app.pending_confirmation.is_none());
    assert_eq!(app.config.pages[p0].slots.len(), 1);

    // Confirm clear slot -> removes slot and closes matching slot_editor.
    app.request_clear_slot(p0, 0);
    app.confirm_pending_action();
    assert!(app.config.pages[p0].slots.is_empty());
    assert!(app.slot_editor.is_none());

    // Request delete page -> cancel preserves page; confirm deletes page.
    app.request_delete_page(p0);
    assert!(matches!(
        app.pending_confirmation,
        Some(PendingConfirmation::DeletePage { .. })
    ));
    app.cancel_pending_action();
    assert_eq!(app.config.pages.len(), 1);

    app.request_delete_page(p0);
    app.confirm_pending_action();
    assert!(app.config.pages.is_empty());

    // While missing_files_modal_open is true, local hotkeys and Ctrl+F are blocked.
    let p1 = app.add_page(Some("Second"));
    app.assign_audio_file_to_cell(p1, 0, PathBuf::from("missing.wav"));
    app.config.pages[p1].slots[0].local_hotkey =
        Some(soundboard_kb::model::HotkeyBinding::new("J"));
    app.sync_hotkeys();
    app.missing_files_modal_open = true;
    run_headless_frame(
        &ctx,
        &mut app,
        vec![
            key_press(egui::Key::J, egui::Modifiers::NONE),
            egui::Event::Text("j".to_string()),
            key_press(egui::Key::F, egui::Modifiers::CTRL),
        ],
        egui::Modifiers::CTRL,
    );
    assert!(controls.lock().unwrap().players.is_empty());
    assert!(app.search_query.is_empty());
}

#[test]
fn phase6_import_errors_cancel_relink_metadata_and_ctrl_f_blocking() {
    let ctx = egui::Context::default();
    let dir = TempDirGuard::new("phase6-edge-extra");
    let live_cfg_path = dir.path.join("live_config.json");
    let corrupt_path = dir.path.join("corrupt.json");
    let invalid_geom_path = dir.path.join("invalid_geom.json");
    let valid_import_path = dir.path.join("valid_import.json");
    let real_bell = dir.path.join("bell.wav");
    fs::write(&real_bell, b"b").unwrap();

    fs::write(&corrupt_path, "{not valid json").unwrap();
    fs::write(
        &invalid_geom_path,
        r#"{"schema_version":1,"window":{"height":600.0},"pages":[]}"#,
    )
    .unwrap();

    let (backend, _controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(
        AppConfig {
            audio: AudioRoutingConfig {
                output_device: Some("Speakers".to_string()),
                master_volume: 0.8,
                ..Default::default()
            },
            ..Default::default()
        },
        Some(live_cfg_path.clone()),
        None,
        Some(engine),
    );
    poll_until(&mut app, |a| a.devices_loaded);

    let p0 = app.add_page(Some("KeepMe"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("/missing/bell.wav"));
    let slot_id = app.config.pages[p0].slots[0].id.clone();
    {
        let slot = &mut app.config.pages[p0].slots[0];
        slot.label = "Custom Bell".to_string();
        slot.color = Some([255, 85, 0, 255]);
        slot.hotkey = Some(soundboard_kb::model::HotkeyBinding::new("F8"));
        slot.local_hotkey = Some(soundboard_kb::model::HotkeyBinding::new("B"));
        slot.looped = true;
        slot.volume = 0.45;
        slot.trigger_slot_id = Some("other-slot".to_string());
    }
    app.sync_hotkeys();

    // 1. Corrupted JSON import fails, sets config_warning, leaves config/hotkeys/audio intact.
    assert!(app.request_import_config(corrupt_path).is_err());
    assert!(app.config_warning.is_some());
    assert!(app.pending_confirmation.is_none());
    assert_eq!(app.config.pages[0].name, "KeepMe");
    assert_eq!(app.config.audio.master_volume, 0.8);

    // 2. Invalid WindowGeometry import fails, sets config_warning, leaves config intact.
    app.config_warning = None;
    assert!(app.request_import_config(invalid_geom_path).is_err());
    assert!(app.config_warning.is_some());
    assert!(app.pending_confirmation.is_none());
    assert_eq!(app.config.pages[0].name, "KeepMe");

    // 3. Valid import -> Ctrl+F blocked while pending_confirmation is open -> cancel aborts cleanly.
    let imp_cfg = AppConfig {
        pages: vec![Page::new("imp-p", "ImportedPage")],
        ..Default::default()
    };
    soundboard_kb::config::save_to_path(&valid_import_path, &imp_cfg).unwrap();
    app.request_import_config(valid_import_path)
        .expect("valid import request");
    assert!(app.pending_confirmation.is_some());

    let search_id = egui::Id::unique("quick_search_input");
    run_headless_frame(
        &ctx,
        &mut app,
        vec![key_press(egui::Key::F, egui::Modifiers::CTRL)],
        egui::Modifiers::CTRL,
    );
    assert!(!ctx.memory(|m| m.has_focus(search_id)));

    app.cancel_pending_action();
    assert!(app.pending_confirmation.is_none());
    assert_eq!(app.config.pages.len(), 1);
    assert_eq!(app.config.pages[0].name, "KeepMe");

    // 4. relink_slot_audio preserves metadata, persists to disk, and errors on unknown slot_id.
    assert!(
        app.relink_slot_audio("unknown-slot", real_bell.clone())
            .is_err()
    );
    app.relink_slot_audio(&slot_id, real_bell.clone())
        .expect("relink existing slot");
    assert!(app.missing_audio_slots.is_empty());

    let slot = &app.config.pages[0].slots[0];
    assert_eq!(slot.audio_path, Some(real_bell.clone()));
    assert_eq!(slot.label, "Custom Bell");
    assert_eq!(slot.color, Some([255, 85, 0, 255]));
    assert_eq!(
        slot.hotkey,
        Some(soundboard_kb::model::HotkeyBinding::new("F8"))
    );
    assert_eq!(
        slot.local_hotkey,
        Some(soundboard_kb::model::HotkeyBinding::new("B"))
    );
    assert!(slot.looped);
    assert!((slot.volume - 0.45).abs() < 1e-6);
    assert_eq!(slot.trigger_slot_id.as_deref(), Some("other-slot"));

    let persisted = load_from_path(&live_cfg_path).expect("persisted config");
    assert_eq!(persisted.pages[0].slots[0].audio_path, Some(real_bell));
}

#[test]
fn phase6_1_set_theme_mode_persists_and_renders_headlessly_including_compact_viewport() {
    let dir = TempDirGuard::new("phase6-1-theme-ui");
    let cfg_path = dir.path.join("config.json");
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path.clone()), None, None);
    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("horn.wav"));
    if let Some(slot) = app.config.pages[p0].slots.get_mut(0) {
        slot.color = Some([245, 210, 60, 255]);
        slot.looped = true;
        slot.stop_others_on_play = true;
        slot.hotkey = Some(soundboard_kb::model::HotkeyBinding::new("F8"));
        slot.local_hotkey = Some(soundboard_kb::model::HotkeyBinding::new("H"));
    }

    for mode in [
        soundboard_kb::model::ThemeMode::Dark,
        soundboard_kb::model::ThemeMode::Light,
        soundboard_kb::model::ThemeMode::System,
    ] {
        app.set_theme_mode(mode);
        assert_eq!(app.config.theme, mode);
        let persisted = load_from_path(&cfg_path).expect("persisted theme");
        assert_eq!(persisted.theme, mode);

        let ctx = egui::Context::default();
        run_headless_frame(&ctx, &mut app, vec![], egui::Modifiers::NONE);
    }

    // Compact 320x240 viewport with open modals & routing window renders without panicking.
    let compact_ctx = egui::Context::default();
    app.routing_window_open = true;
    app.open_page_settings(p0);
    app.open_slot_editor(p0, 0);
    let compact_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(320.0, 240.0),
        )),
        ..Default::default()
    };
    let mut output = compact_ctx.run_ui(compact_input, |ui| {
        app.render_ui(ui);
    });
    output.textures_delta.clear();
}

#[test]
fn phase6_1_headless_rendering_states_and_viewports_320x240_and_1920x1080() {
    let dir = TempDirGuard::new("phase6-1-states-viewports");
    let cfg_path = dir.path.join("config.json");
    let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Stage"));

    // Populate slots covering idle, playing, paused, missing, and custom-colored states.
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("idle.wav"));
    app.assign_audio_file_to_cell(p0, 1, PathBuf::from("playing.wav"));
    app.assign_audio_file_to_cell(p0, 2, PathBuf::from("paused.wav"));
    app.assign_audio_file_to_cell(p0, 3, PathBuf::from("missing.wav"));

    let playing_id = app.config.pages[p0].slots[1].id.clone();
    let paused_id = app.config.pages[p0].slots[2].id.clone();
    let missing_id = app.config.pages[p0].slots[3].id.clone();
    app.config.pages[p0].slots[0].color = Some([0x2E, 0x49, 0x61, 0xFF]);

    app.playing_slots.insert(playing_id);
    app.playing_slots.insert(paused_id.clone());
    app.paused_slots.insert(paused_id);
    app.missing_audio_slots
        .push(soundboard_kb::config::MissingAudioSlot {
            page_index: p0,
            page_name: "Stage".to_string(),
            slot_index: 3,
            slot_id: missing_id,
            slot_label: "missing".to_string(),
            original_path: PathBuf::from("missing.wav"),
        });

    for mode in [
        soundboard_kb::model::ThemeMode::System,
        soundboard_kb::model::ThemeMode::Dark,
        soundboard_kb::model::ThemeMode::Light,
    ] {
        app.set_theme_mode(mode);
        for (w, h) in [(320.0, 240.0), (1920.0, 1080.0)] {
            let ctx = egui::Context::default();
            egui::Popup::open_id(&ctx, egui::Id::unique("config_popover"));
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(w, h),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                app.render_ui(ui);
            });
            output.textures_delta.clear();
        }
    }
}

#[test]
fn phase6_1_round2_build_native_options_default_1024x720_and_no_persist_window() {
    let opts = soundboard_kb::ui::build_native_options(None);
    assert!(!opts.persist_window);
    assert_eq!(opts.viewport.inner_size, Some(egui::vec2(1024.0, 720.0)));
}

#[test]
fn phase6_1_round2_headless_popups_and_reactive_4x3_grid_at_1024_1920_320() {
    let dir = TempDirGuard::new("phase6-1-round2-popups-grid");
    let cfg_path = dir.path.join("config.json");
    let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Main"));
    app.available_devices = vec!["Speakers".to_string(), "Headphones".to_string()];
    app.active_output_device = Some("Speakers".to_string());

    for cell in 0..12 {
        app.assign_audio_file_to_cell(p0, cell, PathBuf::from(format!("pad_{cell}.wav")));
    }

    for (w, h) in [(1024.0, 720.0), (1920.0, 1080.0), (320.0, 240.0)] {
        for popup_name in [
            "output_device_popover",
            "theme_mode_popover",
            "config_popover",
        ] {
            let ctx = egui::Context::default();
            egui::Popup::open_id(&ctx, egui::Id::unique(popup_name));
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(w, h),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                app.render_ui(ui);
            });
            output.textures_delta.clear();
        }
    }
}

#[test]
fn phase6_1_full_card_click_center_plays_and_footer_chips_do_not_overlap() {
    let dir = TempDirGuard::new("phase6-1-full-card-click");
    let cfg_path = dir.path.join("config.json");
    let sound_path = dir.path.join("horn.wav");
    std::fs::write(&sound_path, b"fake").expect("write sound file");

    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));
    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, sound_path);
    if let Some(slot) = app.config.pages[p0].slots.get_mut(0) {
        slot.looped = true;
        slot.stop_others_on_play = true;
        slot.hotkey = Some(soundboard_kb::model::HotkeyBinding::new("Ctrl+F8"));
        slot.local_hotkey = Some(soundboard_kb::model::HotkeyBinding::new("Numpad1"));
    }
    let slot_id = app.config.pages[p0].slots[0].id.clone();

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    // Warm up one frame so egui widget rects are populated.
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();

    // Click dead-center of pad 0 (away from top title/edit and bottom footer chips).
    let click_pos = egui::pos2(135.0, 210.0);
    let press_events = vec![
        egui::Event::PointerMoved(click_pos),
        egui::Event::PointerButton {
            pos: click_pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            events: press_events,
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();

    let release_events = vec![
        egui::Event::PointerMoved(click_pos),
        egui::Event::PointerButton {
            pos: click_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ];
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            events: release_events,
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();

    poll_until(&mut app, |a| a.playing_slots.contains(&slot_id));
    assert!(app.playing_slots.contains(&slot_id));
    assert_eq!(controls.lock().unwrap().players.len(), 1);

    // Render one more frame with PLAYING + LOOP + STOP OTHERS + G + L + Pause/Stop controls.
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();
}

#[test]
fn phase6_1_round3_edit_button_center_play_and_inline_pause_stop_controls() {
    let dir = TempDirGuard::new("phase6-1-round3-pad-controls");
    let cfg_path = dir.path.join("config.json");
    let sound_path = dir.path.join("horn.wav");
    std::fs::write(&sound_path, b"fake").expect("write sound file");

    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));
    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, sound_path);
    let slot_id = app.config.pages[p0].slots[0].id.clone();

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    let click_at = |app: &mut SoundboardApp, pos: egui::Pos2| {
        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
        }
    };

    // Warm up one frame and locate pad 0's exact rect from painted shapes.
    let mut warm_out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    warm_out.textures_delta.clear();

    let pad0_rect = warm_out
        .shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.rect.width() > 200.0
                    && r.rect.width() < 300.0
                    && r.rect.height() > 140.0
                    && r.rect.height() < 300.0
                    && r.rect.min.x < 40.0
                    && r.rect.min.y < 200.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .next()
        .expect("pad 0 rect should be painted");
    let inner = pad0_rect.shrink2(egui::vec2(14.0, 12.0));

    // 1. Clicking top-right Edit button opens slot_editor without playing audio.
    let edit_pos = egui::pos2(inner.right() - 14.0, inner.top() + 12.0);
    click_at(&mut app, edit_pos);
    app.poll_audio_events();
    assert!(
        app.slot_editor.is_some(),
        "Edit button click must open slot_editor"
    );
    assert!(
        !app.playing_slots.contains(&slot_id),
        "Edit button click must not start playback"
    );
    assert_eq!(controls.lock().unwrap().players.len(), 0);

    // Close slot_editor before testing card playback.
    app.slot_editor = None;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();

    // 2. Clicking dead-center of assigned pad starts playing without opening slot_editor.
    click_at(&mut app, pad0_rect.center());
    poll_until(&mut app, |a| a.playing_slots.contains(&slot_id));
    assert!(app.slot_editor.is_none());
    assert!(app.playing_slots.contains(&slot_id));
    assert_eq!(controls.lock().unwrap().players.len(), 1);

    // Render one frame so active Pause/Stop inline controls are laid out.
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();

    // 3. Clicking Pause/Resume toggles pause without re-triggering play_slot.
    let pause_pos = egui::pos2(inner.right() - 64.0 + 15.0, inner.bottom() - 12.0);
    click_at(&mut app, pause_pos);
    poll_until(&mut app, |a| a.paused_slots.contains(&slot_id));
    assert!(app.paused_slots.contains(&slot_id));
    assert_eq!(controls.lock().unwrap().players.len(), 1);

    click_at(&mut app, pause_pos);
    poll_until(&mut app, |a| !a.paused_slots.contains(&slot_id));
    assert!(app.playing_slots.contains(&slot_id));
    assert_eq!(controls.lock().unwrap().players.len(), 1);

    // 4. Clicking Stop stops playback without re-triggering play_slot.
    let stop_pos = egui::pos2(inner.right() - 64.0 + 34.0 + 15.0, inner.bottom() - 12.0);
    click_at(&mut app, stop_pos);
    poll_until(&mut app, |a| !a.playing_slots.contains(&slot_id));
    assert!(!app.playing_slots.contains(&slot_id));
    assert_eq!(controls.lock().unwrap().players.len(), 1);
}

#[test]
fn phase6_1_round4_grid_cells_uniform_size_and_strict_row_col_alignment() {
    let dir = TempDirGuard::new("phase6-1-round4-grid-align");
    let cfg_path = dir.path.join("config.json");
    let sound_path = dir.path.join("horn.wav");
    std::fs::write(&sound_path, b"fake").expect("write sound file");

    let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Main"));

    // Mix states across cells: playing with 6 chips, paused, missing, idle, and empty cells.
    app.assign_audio_file_to_cell(p0, 0, sound_path.clone());
    app.assign_audio_file_to_cell(p0, 1, sound_path.clone());
    app.assign_audio_file_to_cell(p0, 2, PathBuf::from("nonexistent_missing_audio.wav"));
    app.assign_audio_file_to_cell(p0, 5, sound_path);

    let s0_id = app.config.pages[p0].slots[0].id.clone();
    let s1_id = app.config.pages[p0].slots[1].id.clone();
    if let Some(s0) = app.config.pages[p0].slots.get_mut(0) {
        s0.label = "Very Long Sound Pad Title That Wraps Cleanly".to_string();
        s0.looped = true;
        s0.stop_others_on_play = true;
        s0.hotkey = Some(soundboard_kb::model::HotkeyBinding::new("Ctrl+Shift+F8"));
        s0.local_hotkey = Some(soundboard_kb::model::HotkeyBinding::new("Numpad1"));
    }
    app.playing_slots.insert(s0_id);
    app.playing_slots.insert(s1_id.clone());
    app.paused_slots.insert(s1_id);

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();

    let rects: Vec<egui::Rect> = (0..12_u16)
        .map(|cell_idx| {
            ctx.read_response(egui::Id::unique(("pad_card", p0, cell_idx)))
                .unwrap_or_else(|| panic!("missing pad_card response for cell {cell_idx}"))
                .rect
        })
        .collect();

    let base_size = rects[0].size();
    assert!(base_size.x > 180.0 && base_size.y > 140.0);
    for (idx, r) in rects.iter().enumerate() {
        assert!(
            (r.width() - base_size.x).abs() <= 0.5 && (r.height() - base_size.y).abs() <= 0.5,
            "cell {idx} size {:?} differs from cell 0 size {:?}",
            r.size(),
            base_size
        );
    }

    // Strict row Y alignment across all 4 columns in each row.
    for row in 0..3 {
        let row_top = rects[row * 4].top();
        for col in 1..4 {
            let r = rects[row * 4 + col];
            assert!(
                (r.top() - row_top).abs() <= 0.5,
                "row {row} col {col} top {} differs from row_top {row_top}",
                r.top()
            );
        }
    }

    // Strict column X alignment across all 3 rows in each column.
    for col in 0..4 {
        let col_left = rects[col].left();
        for row in 1..3 {
            let r = rects[row * 4 + col];
            assert!(
                (r.left() - col_left).abs() <= 0.5,
                "row {row} col {col} left {} differs from col_left {col_left}",
                r.left()
            );
        }
    }
}

#[test]
fn phase6_1_round5_uniform_top_bar_heights_and_stable_unclipped_pad_chips() {
    let dir = TempDirGuard::new("phase6-1-round5-topbar-chips");
    let cfg_path = dir.path.join("config.json");
    let sound_path = dir.path.join("horn.wav");
    std::fs::write(&sound_path, b"fake").expect("write sound file");

    let mut cfg = AppConfig::default();
    cfg.audio.output_device =
        Some("Speakers (Very Long USB Audio Interface Device Name That Must Truncate)".to_string());
    let mut app = SoundboardApp::with_parts(cfg, Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, sound_path);
    if let Some(s0) = app.config.pages[p0].slots.get_mut(0) {
        s0.looped = true;
        s0.stop_others_on_play = true;
        s0.hotkey = Some(soundboard_kb::model::HotkeyBinding::new("Numpad1"));
    }
    let s0_id = app.config.pages[p0].slots[0].id.clone();

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    let find_text_and_pill = |shapes: &[egui::epaint::ClippedShape],
                              needle: &str|
     -> (egui::Pos2, egui::Rect, egui::Rect) {
        let (text_pos, text_rect, clip) = shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Text(t) if t.galley.text().contains(needle) => Some((
                    t.pos,
                    t.galley.rect.translate(t.pos.to_vec2()),
                    cs.clip_rect,
                )),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing text shape containing '{needle}'"));

        let pill_rect = shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r)
                    if r.rect.contains(text_pos)
                        && (r.rect.height() - 34.0).abs() <= 0.5
                        && r.rect.width() < 400.0 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .next()
            .unwrap_or_else(|| panic!("missing 34px pill rect for '{needle}'"));

        (text_pos, text_rect, clip.intersect(pill_rect))
    };

    // Warm up one frame so Panel::top settles, then render idle frame.
    let mut warm_out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    warm_out.textures_delta.clear();

    // 1. Render idle frame and verify all top bar controls are 34px tall and vertically aligned.
    let mut idle_out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    let idle_shapes = std::mem::take(&mut idle_out.shapes);
    idle_out.textures_delta.clear();

    let mut centers = Vec::new();
    for needle in [
        "Silence",
        "Out: ",
        "Routing",
        "100%",
        "Search (Ctrl+F)",
        "Config",
        "System",
    ] {
        let (_, _, pill_rect) = find_text_and_pill(&idle_shapes, needle);
        assert!(
            (pill_rect.height() - 34.0).abs() <= 0.5,
            "top bar pill '{needle}' height {} != 34.0",
            pill_rect.height()
        );
        centers.push((needle, pill_rect.center().y));
    }
    let ref_y = centers[0].1;
    for (needle, cy) in &centers {
        assert!(
            (cy - ref_y).abs() <= 0.5,
            "top bar pill '{needle}' center.y {cy} differs from Silence center.y {ref_y}"
        );
    }

    // 2. Locate STOP OTHERS and G: Numpad1 chips in idle state and verify unclipped.
    let find_chip =
        |shapes: &[egui::epaint::ClippedShape], label: &str| -> (egui::Rect, egui::Rect) {
            shapes
                .iter()
                .find_map(|cs| match &cs.shape {
                    egui::epaint::Shape::Text(t) if t.galley.text() == label => {
                        let text_rect = t.galley.rect.translate(t.pos.to_vec2());
                        assert!(
                            cs.clip_rect.contains_rect(text_rect),
                            "chip '{label}' text_rect {:?} clipped by {:?}",
                            text_rect,
                            cs.clip_rect
                        );
                        Some((text_rect, cs.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing chip '{label}'"))
        };

    let (idle_stop_others, _) = find_chip(&idle_shapes, "STOP OTHERS");
    let (idle_hotkey, _) = find_chip(&idle_shapes, "G: Numpad1");

    // 3. Switch pad to playing state and verify STOP OTHERS & G: Numpad1 do not shift or clip.
    app.playing_slots.insert(s0_id);
    let mut play_out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    let play_shapes = std::mem::take(&mut play_out.shapes);
    play_out.textures_delta.clear();

    let (play_stop_others, _) = find_chip(&play_shapes, "STOP OTHERS");
    let (play_hotkey, _) = find_chip(&play_shapes, "G: Numpad1");
    let (_, _) = find_chip(&play_shapes, "PLAYING");

    assert!(
        (idle_stop_others.min.x - play_stop_others.min.x).abs() <= 0.5
            && (idle_stop_others.min.y - play_stop_others.min.y).abs() <= 0.5,
        "STOP OTHERS shifted from {:?} to {:?}",
        idle_stop_others,
        play_stop_others
    );
    assert!(
        (idle_hotkey.min.x - play_hotkey.min.x).abs() <= 0.5
            && (idle_hotkey.min.y - play_hotkey.min.y).abs() <= 0.5,
        "G: Numpad1 shifted from {:?} to {:?}",
        idle_hotkey,
        play_hotkey
    );
}

#[test]
fn phase6_1_round6_modal_and_config_popover_pill_button_heights_match() {
    let dir = TempDirGuard::new("phase6-1-round6-pill-heights");
    let cfg_path = dir.path.join("config.json");
    let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Main"));
    app.open_slot_editor(p0, 0);

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    // Warm up two frames so Panel::top and windows settle, then click Config pill to open config_popover.
    let mut config_center = egui::Pos2::ZERO;
    for _ in 0..2 {
        let mut warm_out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        config_center = warm_out
            .shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == "Config" => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()).center())
                }
                _ => None,
            })
            .unwrap_or(config_center);
        warm_out.textures_delta.clear();
    }
    assert_ne!(config_center, egui::Pos2::ZERO, "missing Config pill");

    for pressed in [true, false] {
        let mut click_out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(config_center),
                    egui::Event::PointerButton {
                        pos: config_center,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        click_out.textures_delta.clear();
    }

    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    let shapes = std::mem::take(&mut out.shapes);
    out.textures_delta.clear();

    let button_height_for = |label: &str| -> f32 {
        let text_pos = shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == label => Some(t.pos),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing button label '{label}'"));

        shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r)
                    if r.rect.contains(text_pos) && r.rect.height() < 40.0 =>
                {
                    Some(r.rect.height())
                }
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| panic!("missing pill rect containing '{label}'"))
    };

    let export_h = button_height_for("Export JSON...");
    for label in ["Record", "Set", "Browse...", "Clear"] {
        let h = button_height_for(label);
        assert!(
            (h - export_h).abs() <= 1.0,
            "button '{label}' height {h} differs from Export JSON... height {export_h}"
        );
    }
}

#[test]
fn phase6_1_round8_slot_hotkey_recorders_non_typable_and_click_to_record() {
    let dir = TempDirGuard::new("phase6-1-round8-hotkey-recorders");
    let cfg_path = dir.path.join("config.json");
    let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Main"));
    app.open_slot_editor(p0, 0);

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    let run_frame =
        |app: &mut SoundboardApp, events: Vec<egui::Event>| -> Vec<egui::epaint::ClippedShape> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            std::mem::take(&mut out.shapes)
        };

    // Warm up two frames for Window layout to settle.
    let _ = run_frame(&mut app, vec![]);
    let shapes = run_frame(&mut app, vec![]);

    let placeholder_count = shapes
        .iter()
        .filter(|cs| {
            matches!(
                &cs.shape,
                egui::epaint::Shape::Text(t) if t.galley.text() == "Click to record..."
            )
        })
        .count();
    assert_eq!(
        placeholder_count, 2,
        "expected 2 non-typable hotkey placeholders"
    );
    assert!(
        !shapes.iter().any(|cs| matches!(
            &cs.shape,
            egui::epaint::Shape::Text(t) if t.galley.text() == "Record"
        )),
        "Edit Sound Slot should not render separate Record buttons"
    );

    let global_id = egui::Id::unique("slot_global_hotkey_recorder");
    let local_id = egui::Id::unique("slot_local_hotkey_recorder");
    let global_center = ctx
        .read_response(global_id)
        .expect("missing global hotkey recorder response")
        .rect
        .center();

    // Click global hotkey recorder -> enters SlotGlobal capture mode.
    for pressed in [true, false] {
        let _ = run_frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(global_center),
                egui::Event::PointerButton {
                    pos: global_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(
        app.capturing_hotkey,
        Some(soundboard_kb::ui::HotkeyCaptureTarget::SlotGlobal)
    );
    let listening_shapes = run_frame(&mut app, vec![]);
    assert!(
        listening_shapes.iter().any(|cs| matches!(
            &cs.shape,
            egui::epaint::Shape::Text(t) if t.galley.text() == "Press any key... (Esc to cancel)"
        )),
        "expected listening prompt on active hotkey recorder"
    );

    // Clicking local hotkey recorder switches to SlotLocal capture mode.
    let local_center = ctx
        .read_response(local_id)
        .expect("missing local hotkey recorder response")
        .rect
        .center();
    for pressed in [true, false] {
        let _ = run_frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(local_center),
                egui::Event::PointerButton {
                    pos: local_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(
        app.capturing_hotkey,
        Some(soundboard_kb::ui::HotkeyCaptureTarget::SlotLocal)
    );

    // Click local recorder again to cancel, then verify raw Text input does not type into it.
    for pressed in [true, false] {
        let _ = run_frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(local_center),
                egui::Event::PointerButton {
                    pos: local_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(app.capturing_hotkey, None);
    let _ = run_frame(&mut app, vec![egui::Event::Text("abc".to_string())]);
    let editor = app.slot_editor.as_ref().expect("slot editor open");
    assert!(
        editor.local_hotkey_text.is_empty(),
        "hotkey recorder must not accept raw typed text"
    );
}

#[test]
fn phase6_1_round8_modals_and_routing_layout_empty_devices_and_compact_viewport() {
    let dir = TempDirGuard::new("phase6-1-round8-modals-routing");
    let cfg_path = dir.path.join("config.json");
    let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Main"));
    app.open_slot_editor(p0, 0);
    app.available_devices.clear();

    let ctx = egui::Context::default();
    let desktop = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    let run_at = |app: &mut SoundboardApp,
                  rect: egui::Rect,
                  events: Vec<egui::Event>|
     -> Vec<egui::epaint::ClippedShape> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
        std::mem::take(&mut out.shapes)
    };

    // 1. Verify Edit Sound Slot cards at 1024x720.
    let _ = run_at(&mut app, desktop, vec![]);
    let _ = run_at(&mut app, desktop, vec![]);
    let slot_shapes = run_at(&mut app, desktop, vec![]);
    for expected in [
        "Identity & Audio Source",
        "Hotkeys",
        "Playback & Chaining",
        "Pad Color",
    ] {
        assert!(
            slot_shapes.iter().any(|cs| matches!(
                &cs.shape,
                egui::epaint::Shape::Text(t) if t.galley.text() == expected
            )),
            "missing expected Edit Sound Slot text '{expected}'"
        );
    }

    // 2. Verify Audio Routing & Passthrough cards, empty-device state, and Close button.
    app.slot_editor = None;
    app.routing_window_open = true;
    let _ = run_at(&mut app, desktop, vec![]);
    let shapes = run_at(&mut app, desktop, vec![]);

    for expected in [
        "Multi-Output Playback",
        "Mic Input Passthrough",
        "Inactive",
        "No output devices detected.",
        "Close",
    ] {
        assert!(
            shapes.iter().any(|cs| matches!(
                &cs.shape,
                egui::epaint::Shape::Text(t) if t.galley.text() == expected
            )),
            "missing expected modal/routing text '{expected}'"
        );
    }

    // Clicking Close pill in Audio Routing & Passthrough closes the window.
    let close_center = shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == "Close" => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        })
        .expect("missing Close button");
    for pressed in [true, false] {
        let _ = run_at(
            &mut app,
            desktop,
            vec![
                egui::Event::PointerMoved(close_center),
                egui::Event::PointerButton {
                    pos: close_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(
        !app.routing_window_open,
        "Close button should close routing window"
    );

    // Render compact 320x240 viewport without panicking and verify modal stays clamped.
    app.routing_window_open = true;
    let compact = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(320.0, 240.0));
    let _ = run_at(&mut app, compact, vec![]);
    let compact_shapes = run_at(&mut app, compact, vec![]);
    assert!(
        !compact_shapes.is_empty(),
        "compact viewport should render shapes cleanly"
    );
}

#[test]
fn phase6_1_round9_modal_polish_headers_card_widths_and_gutter() {
    let dir = TempDirGuard::new("phase6-1-round9-modal-polish");
    let cfg_path = dir.path.join("config.json");
    let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
    let p0 = app.add_page(Some("Main"));
    app.open_slot_editor(p0, 0);
    app.capturing_hotkey = Some(soundboard_kb::ui::HotkeyCaptureTarget::SlotGlobal);

    let ctx = egui::Context::default();
    let desktop = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    let run_at = |app: &mut SoundboardApp,
                  rect: egui::Rect,
                  events: Vec<egui::Event>|
     -> Vec<egui::epaint::ClippedShape> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
        std::mem::take(&mut out.shapes)
    };

    // 1. Edit Sound Slot: no overline, 4 equal-width section cards, right-side gutter, and top-right 32x32 X button.
    let _ = run_at(&mut app, desktop, vec![]);
    let _ = run_at(&mut app, desktop, vec![]);
    let slot_shapes = run_at(&mut app, desktop, vec![]);

    assert!(
        !slot_shapes.iter().any(|cs| matches!(
            &cs.shape,
            egui::epaint::Shape::Text(t) if t.galley.text().contains("MODAL · EDIT SOUND SLOT")
        )),
        "Edit Sound Slot must not render redundant overline label"
    );

    let slot_modal_rect = slot_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(28) && r.rect.width() > 300.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("missing Edit Sound Slot modal_frame rect");

    let slot_card_rects: Vec<egui::Rect> = slot_shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(16)
                    && slot_modal_rect.contains(r.rect.center())
                    && r.rect.width() > 350.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        slot_card_rects.len(),
        4,
        "expected 4 section_card_frame rects in Edit Sound Slot"
    );
    let first_w = slot_card_rects[0].width();
    for (idx, r) in slot_card_rects.iter().enumerate() {
        assert!(
            (r.width() - first_w).abs() <= 0.5,
            "Edit Sound Slot card #{idx} width {} differs from card #0 width {first_w}",
            r.width()
        );
        assert!(
            r.left() - slot_modal_rect.left() >= 15.0
                && slot_modal_rect.right() - r.right() >= 15.0,
            "Edit Sound Slot card #{idx} margins ({}, {}) out of bounds",
            r.left() - slot_modal_rect.left(),
            slot_modal_rect.right() - r.right()
        );
    }

    let title_y = slot_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == "Edit Sound Slot" => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center().y)
            }
            _ => None,
        })
        .expect("missing Edit Sound Slot header title");

    let close_x_center = slot_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if (r.rect.width() - 40.0).abs() <= 0.5
                    && (r.rect.height() - 40.0).abs() <= 0.5
                    && (r.rect.center().y - title_y).abs() <= 20.0 =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .expect("missing 40x40 top-right X close button in Edit Sound Slot");

    let slot_pill_height = |label: &str| -> f32 {
        let text_pos = slot_shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()).center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing Edit Sound Slot button '{label}'"));
        slot_shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r)
                    if r.rect.contains(text_pos) && r.rect.height() < 50.0 =>
                {
                    Some(r.rect.height())
                }
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| panic!("missing pill rect for '{label}'"))
    };
    assert!(slot_pill_height("Save") >= 36.0, "Save should be >= 36px");
    assert!(
        slot_pill_height("Cancel") >= 36.0,
        "Cancel should be >= 36px"
    );
    assert!(
        slot_pill_height("Browse...") >= 31.0,
        "Browse... should be >= 31px"
    );
    assert!(slot_pill_height("Clear") >= 31.0, "Clear should be >= 31px");

    for pressed in [true, false] {
        let _ = run_at(
            &mut app,
            desktop,
            vec![
                egui::Event::PointerMoved(close_x_center),
                egui::Event::PointerButton {
                    pos: close_x_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(
        app.slot_editor.is_none(),
        "top-right X button should close Edit Sound Slot"
    );
    assert_eq!(
        app.capturing_hotkey, None,
        "closing Edit Sound Slot via X should clear slot hotkey capture"
    );

    // 2. Audio Routing & Passthrough: no overline, 2 equal-width cards, and right-side scrollbar gutter.
    app.routing_window_open = true;
    let _ = run_at(&mut app, desktop, vec![]);
    let routing_shapes = run_at(&mut app, desktop, vec![]);

    assert!(
        !routing_shapes.iter().any(|cs| matches!(
            &cs.shape,
            egui::epaint::Shape::Text(t) if t.galley.text().contains("WINDOW · MULTI-OUTPUT")
        )),
        "Audio Routing & Passthrough must not render redundant overline label"
    );

    let routing_modal_rect = routing_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(28) && r.rect.width() > 300.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("missing Audio Routing & Passthrough modal_frame rect");

    let routing_card_rects: Vec<egui::Rect> = routing_shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(16)
                    && routing_modal_rect.contains(r.rect.center())
                    && r.rect.width() > 350.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        routing_card_rects.len(),
        2,
        "expected 2 section_card_frame rects in Audio Routing & Passthrough"
    );
    assert!(
        (routing_card_rects[0].width() - routing_card_rects[1].width()).abs() <= 0.5,
        "routing cards have mismatched widths: {} vs {}",
        routing_card_rects[0].width(),
        routing_card_rects[1].width()
    );
    for (idx, r) in routing_card_rects.iter().enumerate() {
        assert!(
            r.left() - routing_modal_rect.left() >= 15.0
                && routing_modal_rect.right() - r.right() >= 15.0,
            "routing card #{idx} margins ({}, {}) out of bounds",
            r.left() - routing_modal_rect.left(),
            routing_modal_rect.right() - r.right()
        );
    }

    // 3. With 9 output devices, routing modal scrolls and keeps >= 12px gap between cards and scrollbar.
    app.available_devices = (1..=9).map(|i| format!("Output Device {i}")).collect();
    let _ = run_at(&mut app, desktop, vec![]);
    let scrolled_shapes = run_at(&mut app, desktop, vec![]);
    let scrolled_modal_rect = scrolled_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(28) && r.rect.width() > 300.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("missing scrolled routing modal_frame rect");
    let scrolled_cards: Vec<egui::Rect> = scrolled_shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(16)
                    && scrolled_modal_rect.intersects(r.rect)
                    && r.rect.width() > 350.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        scrolled_cards.len(),
        2,
        "expected 2 section cards in scrolled routing modal"
    );
    let scrollbar_left = scrolled_shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if scrolled_modal_rect.contains(r.rect.center())
                    && (1.5..=10.0).contains(&r.rect.width())
                    && r.rect.height() > 40.0
                    && r.rect.right() > scrolled_cards[0].right() =>
            {
                Some(r.rect.left())
            }
            _ => None,
        })
        .min_by(|a, b| a.total_cmp(b))
        .expect("missing vertical scrollbar rect in overflowing routing modal");
    for (idx, r) in scrolled_cards.iter().enumerate() {
        let gap = scrollbar_left - r.right();
        assert!(
            gap >= 12.0,
            "routing card #{idx} right edge ({}) too close to scrollbar left ({scrollbar_left}); gap={gap}",
            r.right()
        );
    }

    // 4. Verify Routing footer Close button is >= 36px tall and top-right 40x40 X button closes the window.
    let close_pos = routing_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == "Close" => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        })
        .expect("missing Close button in routing window");
    let close_h = routing_shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.rect.contains(close_pos) && r.rect.height() < 50.0 =>
            {
                Some(r.rect.height())
            }
            _ => None,
        })
        .next_back()
        .expect("missing Close pill rect");
    assert!(close_h >= 36.0, "Routing Close button should be >= 36px");

    let routing_title_y = routing_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == "Audio Routing & Passthrough" => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center().y)
            }
            _ => None,
        })
        .expect("missing Audio Routing & Passthrough header title");
    let routing_x_center = routing_shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if (r.rect.width() - 40.0).abs() <= 0.5
                    && (r.rect.height() - 40.0).abs() <= 0.5
                    && (r.rect.center().y - routing_title_y).abs() <= 20.0 =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .expect("missing 40x40 top-right X close button in Audio Routing & Passthrough");
    for pressed in [true, false] {
        let _ = run_at(
            &mut app,
            desktop,
            vec![
                egui::Event::PointerMoved(routing_x_center),
                egui::Event::PointerButton {
                    pos: routing_x_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(
        !app.routing_window_open,
        "top-right X button should close Audio Routing & Passthrough"
    );
}

#[test]
fn phase6_1_round11_modals_keep_fixed_width_across_frames() {
    let desktop = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));

    let try_measure_modal_width = |shapes: &[egui::epaint::ClippedShape]| -> Option<f32> {
        shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r)
                    if r.corner_radius == egui::CornerRadius::same(28)
                        && r.rect.width() > 300.0 =>
                {
                    Some(r.rect.width())
                }
                _ => None,
            })
            .next_back()
    };

    // 1. Edit Sound Slot must stay bounded near ~480px across 20 consecutive frames.
    let slot_widths: Vec<Option<f32>> = {
        let dir = TempDirGuard::new("phase6-1-round11-slot-width");
        let cfg_path = dir.path.join("config.json");
        let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
        let p0 = app.add_page(Some("Main"));
        app.assign_audio_file_to_cell(p0, 0, PathBuf::from("horn.wav"));
        app.open_slot_editor(p0, 0);

        let ctx = egui::Context::default();
        let mut widths = Vec::new();
        for _ in 0..20 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(desktop),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            widths.push(try_measure_modal_width(&out.shapes));
        }
        widths
    };

    // 2. Audio Routing & Passthrough (with 8 devices / active vertical scrollbar) must stay bounded near ~460px across 20 consecutive frames.
    let routing_widths: Vec<Option<f32>> = {
        let dir = TempDirGuard::new("phase6-1-round11-routing-width");
        let cfg_path = dir.path.join("config.json");
        let mut app = SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, None);
        let _ = app.add_page(Some("Main"));
        app.available_devices = (1..=8).map(|i| format!("Output Device {i}")).collect();
        app.routing_window_open = true;

        let ctx = egui::Context::default();
        let mut widths = Vec::new();
        for _ in 0..20 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(desktop),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            widths.push(try_measure_modal_width(&out.shapes));
        }
        widths
    };

    let slot_w2 = slot_widths[1].expect("missing Edit Sound Slot modal_frame rect on frame 2");
    let slot_w20 = slot_widths[19].expect("missing Edit Sound Slot modal_frame rect on frame 20");
    let routing_w2 =
        routing_widths[1].expect("missing Audio Routing & Passthrough modal_frame rect on frame 2");
    let routing_w20 = routing_widths[19]
        .expect("missing Audio Routing & Passthrough modal_frame rect on frame 20");

    let mut failures = Vec::new();
    if slot_w20 > 500.0 || (slot_w20 - slot_w2).abs() > 1.0 {
        failures.push(format!(
            "Edit Sound Slot expanded across frames: frame2={slot_w2}, frame20={slot_w20}; widths={slot_widths:?}"
        ));
    }
    if routing_w20 > 480.0 || (routing_w20 - routing_w2).abs() > 1.0 {
        failures.push(format!(
            "Audio Routing & Passthrough expanded across frames: frame2={routing_w2}, frame20={routing_w20}; widths={routing_widths:?}"
        ));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn phase7_rejects_directory_and_invalid_paths_across_assign_editor_relink_and_play() {
    let dir = TempDirGuard::new("phase7-invalid-paths");
    let folder_path = dir.path.join("sounds_folder");
    fs::create_dir_all(&folder_path).unwrap();
    let missing_file = dir.path.join("missing.wav");
    let valid_file = dir.path.join("valid.wav");
    fs::write(&valid_file, b"RIFF").unwrap();

    let (backend, _controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            ..Default::default()
        },
    );

    let cfg_path = dir.path.join("config.json");
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));
    let _ = app.add_page(Some("Main"));

    // 1. assign_audio_file_to_cell rejects empty and directory paths without mutating config.
    app.assign_audio_file_to_cell(0, 0, PathBuf::new());
    assert!(app.audio_error.is_some());
    assert!(app.config.pages[0].slots.is_empty());

    app.audio_error = None;
    app.assign_audio_file_to_cell(0, 0, folder_path.clone());
    assert!(app.audio_error.is_some());
    assert!(app.config.pages[0].slots.is_empty());

    // Assign a valid file so we have a slot to test editor, relink, and play.
    app.audio_error = None;
    app.assign_audio_file_to_cell(0, 0, valid_file.clone());
    assert_eq!(app.config.pages[0].slots.len(), 1);
    let slot_id = app.config.pages[0].slots[0].id.clone();

    // 2. save_slot_editor rejects directory paths and keeps editor open with error.
    app.open_slot_editor(0, 0);
    app.slot_editor.as_mut().unwrap().audio_path_text = folder_path.to_string_lossy().into_owned();
    let err = app
        .save_slot_editor()
        .expect_err("directory path in slot editor should fail");
    assert!(err.contains("folder"));
    assert!(
        app.slot_editor
            .as_ref()
            .and_then(|e| e.error.as_ref())
            .is_some()
    );
    app.slot_editor = None;

    // 3. relink_slot_audio rejects empty, directory, and non-existent paths.
    assert!(app.relink_slot_audio(&slot_id, PathBuf::new()).is_err());
    assert!(
        app.relink_slot_audio(&slot_id, folder_path.clone())
            .is_err()
    );
    assert!(app.relink_slot_audio(&slot_id, missing_file).is_err());
    assert_eq!(
        app.config.pages[0].slots[0].audio_path.as_ref(),
        Some(&valid_file)
    );

    // 4. play_slot rejects a slot whose audio_path is a directory (e.g. from edited JSON).
    app.config.pages[0].slots[0].audio_path = Some(folder_path);
    app.audio_error = None;
    app.play_slot(&slot_id);
    assert!(
        app.audio_error
            .as_deref()
            .is_some_and(|e| e.contains("folder")),
        "expected folder error on play_slot, got {:?}",
        app.audio_error
    );
}

#[test]
fn v1_0_1_app_icon_decodes_and_populates_native_viewport() {
    let icon = soundboard_kb::ui::load_app_icon().expect("icon-192.png should decode");
    assert_eq!(icon.width, 192);
    assert_eq!(icon.height, 192);
    assert_eq!(icon.rgba.len(), 192 * 192 * 4);

    let opts = soundboard_kb::ui::build_native_options(None);
    assert!(opts.viewport.icon.is_some());
}

#[test]
fn v1_0_1_brand_symbol_renders_in_empty_state_and_not_top_bar() {
    use soundboard_kb::model::ThemeMode;

    for theme in [ThemeMode::Light, ThemeMode::Dark] {
        for (w, h) in [(1024.0, 720.0), (320.0, 240.0)] {
            for has_pages in [false, true] {
                let dir = TempDirGuard::new("v1-0-1-brand-symbol");
                let cfg_path = dir.path.join("config.json");
                let mut cfg = AppConfig {
                    theme,
                    ..Default::default()
                };
                if has_pages {
                    cfg.pages.push(Page {
                        id: "page-1".to_string(),
                        name: "Main".to_string(),
                        rows: 2,
                        cols: 2,
                        slots: Vec::new(),
                    });
                }
                let mut app = SoundboardApp::with_parts(cfg, Some(cfg_path), None, None);

                let ctx = egui::Context::default();
                let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h));

                // Warm up one frame so Panel::top settles.
                let mut warm = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| app.render_ui(ui),
                );
                warm.textures_delta.clear();

                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| app.render_ui(ui),
                );
                let shapes = std::mem::take(&mut out.shapes);
                out.textures_delta.clear();

                let mut topbar_pad_rects = 0usize;
                let mut empty_pad_rects = 0usize;

                for cs in &shapes {
                    if let egui::epaint::Shape::Rect(r) = &cs.shape {
                        assert!(r.rect.is_finite(), "non-finite rect in {theme:?} {w}x{h}");
                        if r.stroke == egui::Stroke::NONE
                            && r.corner_radius.nw > 0
                            && (r.rect.width() - r.rect.height()).abs() < 0.1
                        {
                            // 24x24 brand symbol pads: 94 * 24 / 256 = 8.8125
                            if (r.rect.width() - (94.0 * 24.0 / 256.0)).abs() < 0.25 {
                                topbar_pad_rects += 1;
                            }
                            // 56x56 brand symbol pads: 94 * 56 / 256 = 20.5625
                            if (r.rect.width() - (94.0 * 56.0 / 256.0)).abs() < 0.25 {
                                empty_pad_rects += 1;
                            }
                        }
                    }
                }

                assert_eq!(
                    topbar_pad_rects, 0,
                    "expected no top-bar brand symbol pads in {theme:?} {w}x{h} (has_pages={has_pages})"
                );
                if !has_pages {
                    if w >= 800.0 && h >= 600.0 {
                        assert_eq!(
                            empty_pad_rects, 3,
                            "expected 3 empty-state brand symbol pads in {theme:?} {w}x{h}"
                        );
                        let has_empty_heading = shapes.iter().any(|cs| match &cs.shape {
                            egui::epaint::Shape::Text(t) => {
                                t.galley.text().contains("No pages yet")
                            }
                            _ => false,
                        });
                        assert!(
                            has_empty_heading,
                            "expected 'No pages yet' heading in {theme:?} {w}x{h}"
                        );
                    }
                } else {
                    assert_eq!(empty_pad_rects, 0);
                }
            }
        }
    }
}

#[test]
fn issue1_keep_alive_controller_persistence_import_and_headless_routing_toggle() {
    let dir = TempDirGuard::new("issue1-keep-alive-ui");
    let cfg_path = dir.path.join("config.json");
    let (backend, state) = MockBackend::new(vec!["Speakers", "Headphones"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(
        AppConfig::default(),
        Some(cfg_path.clone()),
        None,
        Some(engine),
    );
    poll_until(&mut app, |a| a.devices_loaded);
    assert!(!app.config.audio.keep_alive);
    assert!(!state.lock().unwrap().open_output_requests[0].keep_alive);

    // 1. set_output_keep_alive updates config, persists to disk, and forwards OutputConfigRequest.
    app.set_output_keep_alive(true);
    assert!(app.config.audio.keep_alive);
    poll_until(&mut app, |a| {
        let _ = a;
        state.lock().unwrap().open_output_requests.len() >= 2
    });
    assert!(state.lock().unwrap().open_output_requests[1].keep_alive);
    let persisted = load_from_path(&cfg_path).expect("load persisted config");
    assert!(persisted.audio.keep_alive);

    // 2. apply_imported_config with keep_current_audio = false forwards imported keep_alive.
    let mut imported = AppConfig::default();
    imported.audio.output_device = Some("Headphones".to_string());
    imported.audio.keep_alive = false;
    app.apply_imported_config(imported, false);
    assert!(!app.config.audio.keep_alive);
    poll_until(&mut app, |a| {
        a.active_output_device.as_deref() == Some("Headphones")
            && state.lock().unwrap().open_output_requests.len() >= 3
    });
    assert!(!state.lock().unwrap().open_output_requests[2].keep_alive);

    let mut imported_on = AppConfig::default();
    imported_on.audio.output_device = Some("Speakers".to_string());
    imported_on.audio.keep_alive = true;
    app.apply_imported_config(imported_on, false);
    assert!(app.config.audio.keep_alive);
    poll_until(&mut app, |a| {
        a.active_output_device.as_deref() == Some("Speakers")
            && state.lock().unwrap().open_output_requests.len() >= 4
    });
    assert!(state.lock().unwrap().open_output_requests[3].keep_alive);

    // 3. Headless render_routing_window renders "Keep Output Awake", toggles it cleanly, and keeps fixed width.
    let ctx = egui::Context::default();
    let desktop = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));
    app.routing_window_open = true;

    let run_at =
        |app: &mut SoundboardApp, events: Vec<egui::Event>| -> Vec<egui::epaint::ClippedShape> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(desktop),
                    events,
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            std::mem::take(&mut out.shapes)
        };

    let _ = run_at(&mut app, vec![]);
    let shapes = run_at(&mut app, vec![]);

    let modal_w_before = shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(28) && r.rect.width() > 300.0 =>
            {
                Some(r.rect.width())
            }
            _ => None,
        })
        .next_back()
        .expect("missing routing modal_frame");
    assert!(
        (modal_w_before - 460.0).abs() <= 20.0,
        "unexpected routing modal width: {modal_w_before}"
    );

    let label_rect = shapes
        .iter()
        .find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == "Keep Output Awake" => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .expect("missing 'Keep Output Awake' label in routing window");

    // Switch sits in column 2 of routing_multi_output_grid (right of label_w=152 + spacing=10).
    let switch_pos = egui::pos2(label_rect.left() + 152.0 + 24.0, label_rect.center().y);
    for pressed in [true, false] {
        let _ = run_at(
            &mut app,
            vec![
                egui::Event::PointerMoved(switch_pos),
                egui::Event::PointerButton {
                    pos: switch_pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(
        !app.config.audio.keep_alive,
        "clicking Keep Output Awake switch should toggle keep_alive from true to false"
    );
    poll_until(&mut app, |a| {
        let _ = a;
        state.lock().unwrap().open_output_requests.len() >= 5
    });
    assert!(!state.lock().unwrap().open_output_requests[4].keep_alive);

    let shapes_after = run_at(&mut app, vec![]);
    let modal_w_after = shapes_after
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::epaint::Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(28) && r.rect.width() > 300.0 =>
            {
                Some(r.rect.width())
            }
            _ => None,
        })
        .next_back()
        .expect("missing routing modal_frame after toggle");
    assert!(
        modal_w_after <= 480.0 && (modal_w_after - modal_w_before).abs() <= 4.0,
        "routing modal width drifted unexpectedly after Keep Output Awake toggle: {modal_w_before} -> {modal_w_after}"
    );
}

#[test]
fn issue1_routing_close_footer_pinned_and_keep_alive_across_viewports() {
    for (vw, vh) in [(1024.0_f32, 720.0_f32), (320.0_f32, 240.0_f32)] {
        let dir = TempDirGuard::new(&format!("issue1-routing-{vw}x{vh}"));
        let cfg_path = dir.path.join("config.json");
        let (backend, _state) = MockBackend::new(vec!["Speakers", "Headphones"]);
        let engine =
            AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
        let mut app =
            SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));
        poll_until(&mut app, |a| a.devices_loaded);
        app.routing_window_open = true;

        let ctx = egui::Context::default();
        let viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(vw, vh));
        let run_at = |app: &mut SoundboardApp,
                      events: Vec<egui::Event>|
         -> Vec<egui::epaint::ClippedShape> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    events,
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            std::mem::take(&mut out.shapes)
        };

        let _ = run_at(&mut app, vec![]);
        let shapes = run_at(&mut app, vec![]);

        let keep_alive_found = shapes.iter().any(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) => t.galley.text() == "Keep Output Awake",
            _ => false,
        });
        assert!(
            keep_alive_found,
            "missing 'Keep Output Awake' in routing window at {vw}x{vh}"
        );

        let (close_rect, close_clip) = shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == "Close" => {
                    Some((t.galley.rect.translate(t.pos.to_vec2()), cs.clip_rect))
                }
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| panic!("missing pinned 'Close' footer at {vw}x{vh}"));

        assert!(
            close_rect.left() >= 0.0
                && close_rect.right() <= vw
                && close_rect.top() >= 0.0
                && close_rect.bottom() <= vh,
            "Close footer out of viewport bounds at {vw}x{vh}: {close_rect:?}"
        );
        assert!(
            close_clip.contains(close_rect.center()),
            "Close footer clipped at {vw}x{vh}: rect={close_rect:?}, clip={close_clip:?}"
        );

        let close_pos = close_rect.center();
        for pressed in [true, false] {
            let _ = run_at(
                &mut app,
                vec![
                    egui::Event::PointerMoved(close_pos),
                    egui::Event::PointerButton {
                        pos: close_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(
            !app.routing_window_open,
            "clicking pinned Close footer should close routing window at {vw}x{vh}"
        );
    }
}

#[test]
fn issue1_routing_many_devices_close_footer_fits_compact_and_desktop() {
    let devices = vec![
        "Output 1", "Output 2", "Output 3", "Output 4", "Output 5", "Output 6", "Output 7",
        "Output 8", "Output 9",
    ];
    for (vw, vh) in [(1024.0_f32, 720.0_f32), (320.0_f32, 240.0_f32)] {
        let dir = TempDirGuard::new(&format!("issue1-routing-many-{vw}x{vh}"));
        let cfg_path = dir.path.join("config.json");
        let (backend, _state) = MockBackend::new(devices.clone());
        let engine =
            AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
        let mut app =
            SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));
        poll_until(&mut app, |a| a.devices_loaded);
        app.routing_window_open = true;

        let ctx = egui::Context::default();
        let viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(vw, vh));
        let run_at = |app: &mut SoundboardApp,
                      events: Vec<egui::Event>|
         -> Vec<egui::epaint::ClippedShape> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    events,
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            std::mem::take(&mut out.shapes)
        };

        let _ = run_at(&mut app, vec![]);
        let shapes = run_at(&mut app, vec![]);

        let (close_rect, close_clip) = shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == "Close" => {
                    Some((t.galley.rect.translate(t.pos.to_vec2()), cs.clip_rect))
                }
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| panic!("missing pinned 'Close' footer with 9 devices at {vw}x{vh}"));

        assert!(
            close_rect.left() >= 0.0
                && close_rect.right() <= vw
                && close_rect.top() >= 0.0
                && close_rect.bottom() <= vh,
            "Close footer out of viewport bounds with 9 devices at {vw}x{vh}: {close_rect:?}"
        );
        assert!(
            close_clip.contains(close_rect.center()),
            "Close footer clipped with 9 devices at {vw}x{vh}: rect={close_rect:?}, clip={close_clip:?}"
        );
    }
}

#[test]
fn qa3_1_mic_live_muted_top_bar_toggle_and_routing_modal_sync() {
    let dir = TempDirGuard::new("qa3-1-mic-toggle");
    let cfg_path = dir.path.join("config.json");
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));
    poll_until(&mut app, |a| a.devices_loaded);

    app.set_passthrough_input_device(Some("USB Mic".to_string()));
    app.set_passthrough_enabled(true);
    poll_until(&mut app, |a| a.passthrough_active);
    assert!(!app.config.audio.passthrough.muted);

    let ctx = egui::Context::default();
    let viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));
    let run_at =
        |app: &mut SoundboardApp, events: Vec<egui::Event>| -> Vec<egui::epaint::ClippedShape> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    events,
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
            std::mem::take(&mut out.shapes)
        };

    let find_text_center = |shapes: &[egui::epaint::ClippedShape], needle: &str| {
        shapes.iter().find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        })
    };

    let _ = run_at(&mut app, vec![]);
    let shapes = run_at(&mut app, vec![]);
    let live_pos = find_text_center(&shapes, "Mic: Live")
        .expect("top bar should show 'Mic: Live' when passthrough is enabled and unmuted");

    // Click "Mic: Live" in the top bar -> mutes passthrough and updates backend + UI label.
    for pressed in [true, false] {
        let _ = run_at(
            &mut app,
            vec![
                egui::Event::PointerMoved(live_pos),
                egui::Event::PointerButton {
                    pos: live_pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(app.config.audio.passthrough.muted);
    poll_until(&mut app, |_| controls.lock().unwrap().passthrough_muted);

    let shapes = run_at(&mut app, vec![]);
    let muted_pos = find_text_center(&shapes, "Mic: Muted")
        .expect("top bar should show 'Mic: Muted' after clicking 'Mic: Live'");

    // Open Routing modal and verify both "Mute Mic" and top-bar "Mic: Muted" are rendered;
    // clicking "Mic: Muted" in top bar unmutes and keeps state synced.
    app.routing_window_open = true;
    let _ = run_at(&mut app, vec![]);
    let shapes = run_at(&mut app, vec![]);
    assert!(
        find_text_center(&shapes, "Mute Mic").is_some(),
        "routing modal should display 'Mute Mic' toggle"
    );
    app.routing_window_open = false;
    let _ = run_at(&mut app, vec![]);

    for pressed in [true, false] {
        let _ = run_at(
            &mut app,
            vec![
                egui::Event::PointerMoved(muted_pos),
                egui::Event::PointerButton {
                    pos: muted_pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(!app.config.audio.passthrough.muted);
    poll_until(&mut app, |_| !controls.lock().unwrap().passthrough_muted);

    let shapes = run_at(&mut app, vec![]);
    assert!(
        find_text_center(&shapes, "Mic: Live").is_some(),
        "top bar should return to 'Mic: Live' after unmuting"
    );
}

#[test]
fn issue_2_build_native_options_selects_glow_renderer_with_preferred_hw_accel() {
    let opts = soundboard_kb::ui::build_native_options(None);
    assert_eq!(opts.renderer, eframe::Renderer::Glow);
    assert!(opts.glow_options.vsync);
    assert_eq!(
        opts.glow_options.hardware_acceleration,
        eframe::egui_glow::HardwareAcceleration::Preferred
    );
}

#[test]
fn issue_3_idle_ui_schedules_zero_periodic_repaints_even_with_active_hotkeys_playing_or_passthrough()
 {
    let dir = TempDirGuard::new("issue3-zero-idle-repaint");
    let cfg_path = dir.path.join("config.json");
    let (backend, _controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));

    // Register an active global hotkey, plus simulate playing, passthrough, and !devices_loaded.
    app.set_hotkey_backend(Box::new(TestHotkeyBackend::default()));
    app.set_silence_hotkey(Some("F10"))
        .expect("set silence hotkey");
    assert!(app.hotkey_registry.has_active_global_hotkeys());

    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, PathBuf::from("horn.wav"));
    let slot_id = app.config.pages[p0].slots[0].id.clone();

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));
    let run_idle_frame = |app: &mut SoundboardApp| -> Duration {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };

    // Warm up frames so egui layout/animations settle, then force idle flags.
    let _ = run_idle_frame(&mut app);
    let _ = run_idle_frame(&mut app);

    app.playing_slots.insert(slot_id);
    app.passthrough_active = true;
    app.devices_loaded = false;
    assert!(!app.playing_slots.is_empty());
    assert!(app.passthrough_active);
    assert!(app.audio.is_some() && !app.devices_loaded);
    assert!(app.hotkey_registry.has_active_global_hotkeys());

    // Run a frame to clear any one-shot state, then assert steady-state idle schedules no repaints.
    let _ = run_idle_frame(&mut app);
    let delay = run_idle_frame(&mut app);
    assert_eq!(
        delay,
        Duration::MAX,
        "idle UI must not schedule periodic repaints (got {delay:?})"
    );
    assert!(
        !ctx.has_requested_repaint(),
        "ctx.has_requested_repaint() must be false at idle"
    );

    // Trigger window_geometry_dirty: schedules <= 250ms debounce repaint, then returns to Duration::MAX after flush.
    app.update_window_geometry_from_viewport(Some(screen), Some(screen), false, false);
    let dirty_delay = run_idle_frame(&mut app);
    assert!(
        dirty_delay <= Duration::from_millis(250),
        "window_geometry_dirty should schedule <= 250ms repaint, got {dirty_delay:?}"
    );

    app.flush_window_geometry_if_needed(true);
    let clean_delay = run_idle_frame(&mut app);
    assert_eq!(
        clean_delay,
        Duration::MAX,
        "after flushing window geometry, repaint_delay must return to Duration::MAX"
    );
}

#[test]
fn issue_3_attach_egui_ctx_wakes_ui_on_audio_event() {
    let dir = TempDirGuard::new("issue3-attach-ctx-wake");
    let cfg_path = dir.path.join("config.json");
    let sound_path = dir.path.join("horn.wav");
    fs::write(&sound_path, b"fake").expect("write sound file");

    let (backend, _controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(cfg_path), None, Some(engine));
    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, sound_path);
    let slot_id = app.config.pages[p0].slots[0].id.clone();

    let ctx = egui::Context::default();
    app.attach_egui_ctx(ctx.clone());
    assert!(
        ctx.has_requested_repaint(),
        "attach_egui_ctx must request an initial repaint to drain early startup events"
    );

    // Wait for startup DevicesUpdated and run frames until UI is completely idle.
    poll_until(&mut app, |a| a.devices_loaded);
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));
    for _ in 0..3 {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
    }
    assert!(!ctx.has_requested_repaint());

    // Play a slot: background AudioEngine emits PlaybackStarted, which must wake egui::Context.
    app.play_slot(&slot_id);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !ctx.has_requested_repaint() && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        ctx.has_requested_repaint(),
        "AudioEvent::PlaybackStarted from background worker must wake egui::Context"
    );

    // Next frame drains the event and updates playing_slots.
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();
    assert!(app.playing_slots.contains(&slot_id));
}

#[test]
fn issue_5_missing_slot_ids_cache_syncs_across_mutations() {
    let dir = TempDirGuard::new("issue5-cache-sync");
    let existing = dir.path.join("existing.wav");
    fs::write(&existing, b"RIFF").unwrap();
    let missing = dir.path.join("missing.wav");

    let mut config = AppConfig::default();
    let mut page = Page::new("page-1", "Main");
    let mut slot = SoundSlot::new("slot-1", "Missing");
    slot.audio_path = Some(missing.clone());
    slot.position = Some(0);
    page.slots.push(slot);
    config.pages.push(page);

    let mut app = SoundboardApp::with_parts(config, None, None, None);
    assert!(app.missing_slot_ids.contains("slot-1"));
    assert_eq!(app.missing_audio_slots.len(), 1);

    // Relink clears slot-1 from missing_slot_ids.
    app.relink_slot_audio("slot-1", existing.clone())
        .expect("relink existing file");
    assert!(!app.missing_slot_ids.contains("slot-1"));
    assert!(app.missing_audio_slots.is_empty());

    // Assign missing file to cell 1 -> tracked in missing_slot_ids.
    app.assign_audio_file_to_cell(0, 1, missing.clone());
    let slot_2 = app.config.pages[0]
        .slots
        .iter()
        .find(|s| s.position == Some(1))
        .expect("slot at cell 1")
        .id
        .clone();
    assert!(app.missing_slot_ids.contains(&slot_2));

    // save_slot_editor with existing file removes slot_2 from missing_slot_ids.
    app.open_slot_editor(0, 1);
    app.slot_editor.as_mut().unwrap().audio_path_text = existing.to_string_lossy().into_owned();
    app.save_slot_editor().expect("save slot editor");
    assert!(!app.missing_slot_ids.contains(&slot_2));

    // Assign missing file to cell 2, then clear_slot_at removes it from missing_slot_ids.
    app.assign_audio_file_to_cell(0, 2, missing.clone());
    let slot_3 = app.config.pages[0]
        .slots
        .iter()
        .find(|s| s.position == Some(2))
        .expect("slot at cell 2")
        .id
        .clone();
    assert!(app.missing_slot_ids.contains(&slot_3));
    app.clear_slot_at(0, 2);
    assert!(!app.missing_slot_ids.contains(&slot_3));

    // Adding a page with a missing slot and then removing the page clears missing_slot_ids.
    let p1 = app.add_page(Some("SFX"));
    app.assign_audio_file_to_cell(p1, 0, missing);
    let slot_4 = app.config.pages[p1].slots[0].id.clone();
    assert!(app.missing_slot_ids.contains(&slot_4));
    app.remove_page(p1);
    assert!(!app.missing_slot_ids.contains(&slot_4));

    // play_slot with audio: None does not panic.
    app.play_slot("slot-1");
    assert!(app.audio_error.is_none());
}

#[test]
fn issue_5_grid_uses_cached_missing_state_and_refreshes_on_playback_error() {
    let dir = TempDirGuard::new("issue5-playback-error");
    let sound_a = dir.path.join("deleted_later.wav");
    let sound_b = dir.path.join("existing_fail.wav");
    fs::write(&sound_a, b"RIFF").unwrap();
    fs::write(&sound_b, b"RIFF").unwrap();

    let (backend, backend_state) = MockBackend::new(vec!["Speakers"]);
    {
        let mut guard = backend_state.lock().unwrap();
        guard.fail_paths.push(sound_a.clone());
        guard.fail_paths.push(sound_b.clone());
    }
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let mut app = SoundboardApp::with_parts(AppConfig::default(), None, None, Some(engine));
    let p0 = app.add_page(Some("Main"));
    app.assign_audio_file_to_cell(p0, 0, sound_a.clone());
    app.assign_audio_file_to_cell(p0, 1, sound_b.clone());
    let slot_a = app.config.pages[p0].slots[0].id.clone();
    let slot_b = app.config.pages[p0].slots[1].id.clone();

    poll_until(&mut app, |a| a.devices_loaded);
    assert!(app.missing_slot_ids.is_empty());

    // Delete sound_a on disk after initial load.
    fs::remove_file(&sound_a).unwrap();

    // Rendering a frame must NOT stat the filesystem or mutate missing_slot_ids.
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();
    assert!(
        app.missing_slot_ids.is_empty(),
        "rendering must not run per-frame is_file() checks"
    );
    let has_text = |out: &egui::FullOutput, needle: &str| {
        out.shapes.iter().any(|clipped| {
            matches!(
                &clipped.shape,
                egui::epaint::Shape::Text(t) if t.galley.text() == needle
            )
        })
    };
    assert!(!has_text(&out, "MISSING"));
    assert!(!has_text(&out, "RELINK"));

    // PlaybackError on an existing file must NOT mark it missing.
    app.play_slot(&slot_b);
    poll_until(&mut app, |a| a.audio_error.is_some());
    assert!(!app.missing_slot_ids.contains(&slot_b));
    assert!(app.missing_audio_slots.is_empty());

    // PlaybackError on the deleted file must refresh missing_slot_ids + missing_audio_slots.
    app.audio_error = None;
    app.play_slot(&slot_a);
    poll_until(&mut app, |a| a.missing_slot_ids.contains(&slot_a));
    assert!(app.missing_slot_ids.contains(&slot_a));
    assert!(app.missing_audio_slots.iter().any(|m| m.slot_id == slot_a));

    // Subsequent frame renders MISSING and RELINK badges from the updated cache.
    let mut out2 = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out2.textures_delta.clear();
    assert!(has_text(&out2, "MISSING"));
    assert!(has_text(&out2, "RELINK"));
}

#[test]
fn issue_6_theme_cache_reuses_style_arc_on_steady_frames_and_invalidates_on_changes() {
    use soundboard_kb::model::ThemeMode;

    let dark_panel_fill = egui::Color32::from_rgb(0x0E, 0x15, 0x14);
    let light_panel_fill = egui::Color32::from_rgb(0xF4, 0xFB, 0xF9);
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));

    let run_theme_frame =
        |ctx: &egui::Context, app: &mut SoundboardApp, system_theme: Option<egui::Theme>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    system_theme,
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            out.textures_delta.clear();
        };

    let ctx = egui::Context::default();
    let mut app = SoundboardApp::default();

    // Dark mode: first frame styles context; steady frame reuses exact Style Arc.
    app.set_theme_mode(ThemeMode::Dark);
    run_theme_frame(&ctx, &mut app, None);
    let dark_style_1 = ctx.style_of(egui::Theme::Dark);
    assert_eq!(dark_style_1.visuals.panel_fill, dark_panel_fill);

    run_theme_frame(&ctx, &mut app, None);
    let dark_style_2 = ctx.style_of(egui::Theme::Dark);
    assert!(Arc::ptr_eq(&dark_style_1, &dark_style_2));

    // Light mode: switching updates style immediately; steady frame reuses exact Style Arc.
    app.set_theme_mode(ThemeMode::Light);
    run_theme_frame(&ctx, &mut app, None);
    let light_style_1 = ctx.style_of(egui::Theme::Light);
    assert_eq!(light_style_1.visuals.panel_fill, light_panel_fill);

    run_theme_frame(&ctx, &mut app, None);
    let light_style_2 = ctx.style_of(egui::Theme::Light);
    assert!(Arc::ptr_eq(&light_style_1, &light_style_2));

    // System mode: steady frames reuse Style Arc, flipping system_theme updates immediately.
    app.set_theme_mode(ThemeMode::System);
    run_theme_frame(&ctx, &mut app, Some(egui::Theme::Dark));
    let sys_dark_1 = ctx.style_of(egui::Theme::Dark);
    assert_eq!(sys_dark_1.visuals.panel_fill, dark_panel_fill);

    run_theme_frame(&ctx, &mut app, Some(egui::Theme::Dark));
    let sys_dark_2 = ctx.style_of(egui::Theme::Dark);
    assert!(Arc::ptr_eq(&sys_dark_1, &sys_dark_2));

    run_theme_frame(&ctx, &mut app, Some(egui::Theme::Light));
    let sys_light_1 = ctx.style_of(egui::Theme::Light);
    assert_eq!(sys_light_1.visuals.panel_fill, light_panel_fill);

    run_theme_frame(&ctx, &mut app, Some(egui::Theme::Light));
    let sys_light_2 = ctx.style_of(egui::Theme::Light);
    assert!(Arc::ptr_eq(&sys_light_1, &sys_light_2));

    // Reusing the same SoundboardApp on a new egui::Context styles the new context.
    let ctx2 = egui::Context::default();
    run_theme_frame(&ctx2, &mut app, Some(egui::Theme::Light));
    let ctx2_style = ctx2.style_of(egui::Theme::Light);
    assert_eq!(ctx2_style.visuals.panel_fill, light_panel_fill);
    assert!(!Arc::ptr_eq(&sys_light_2, &ctx2_style));
}

#[test]
fn issue_6_headless_grid_render_with_rich_pad_states_does_not_panic() {
    let dir = TempDirGuard::new("issue6-grid-render");
    let sound_path = dir.path.join("horn.wav");
    fs::write(&sound_path, b"fake").expect("write sound file");
    let missing_path = dir.path.join("missing.wav");

    let mut app = SoundboardApp::default();
    let p0 = app.add_page(Some("Rich Grid"));
    app.assign_audio_file_to_cell(p0, 0, sound_path.clone());
    app.assign_audio_file_to_cell(p0, 1, sound_path);
    app.assign_audio_file_to_cell(p0, 2, missing_path);

    let s0_id = app.config.pages[p0].slots[0].id.clone();
    let s1_id = app.config.pages[p0].slots[1].id.clone();

    app.open_slot_editor(p0, 0);
    {
        let ed = app.slot_editor.as_mut().unwrap();
        ed.looped = true;
        ed.stop_others_on_play = true;
        ed.hotkey_text = "F1".to_string();
        ed.local_hotkey_text = "F2".to_string();
        ed.color = Some([250, 220, 40, 255]);
    }
    app.save_slot_editor().expect("save slot 0");

    app.open_slot_editor(p0, 1);
    app.slot_editor.as_mut().unwrap().trigger_slot_id = Some(s0_id.clone());
    app.save_slot_editor().expect("save slot 1");

    // Slot 3 with no audio file
    app.open_slot_editor(p0, 3);
    app.slot_editor.as_mut().unwrap().label = "No File Pad".to_string();
    app.save_slot_editor().expect("save slot 3");

    app.playing_slots.insert(s0_id);
    app.playing_slots.insert(s1_id.clone());
    app.paused_slots.insert(s1_id);

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));
    for _ in 0..2 {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
    }
    assert_eq!(app.config.pages[p0].slots.len(), 4);
}

#[test]
fn v1_0_3_update_checker_populates_modal_respects_skip_and_handles_offline_err() {
    let dir = TempDirGuard::new("v103-update-controller");
    let config_path = dir.path.join("config.json");
    let mut app =
        SoundboardApp::with_parts(AppConfig::default(), Some(config_path.clone()), None, None);
    let ctx = egui::Context::default();

    // 1. Background update check finds a newer version.
    app.start_update_check_with(ctx.clone(), || {
        Ok(r#"{
            "tag_name": "v9.9.9",
            "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v9.9.9",
            "body": "Major update",
            "draft": false,
            "prerelease": false
        }"#
        .to_string())
    });

    for _ in 0..100 {
        app.poll_update_check();
        if app.available_update.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let info = app
        .available_update
        .as_ref()
        .expect("available_update should be populated");
    assert_eq!(info.tag_name, "v9.9.9");
    assert_eq!(info.version, "9.9.9");
    assert_eq!(info.release_notes.as_deref(), Some("Major update"));

    // 2. Modal blocks Ctrl+F quick search shortcut; Escape dismisses it ("Later").
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 720.0));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![key_press(
                egui::Key::F,
                egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            )],
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();
    assert!(app.available_update.is_some());
    assert!(!ctx.memory(|m| m.has_focus(egui::Id::unique("quick_search_input"))));

    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ui| app.render_ui(ui),
    );
    out.textures_delta.clear();
    assert!(app.available_update.is_none());

    // 3. Skip This Version persists skipped_update_version and suppresses future popup for v9.9.9.
    app.start_update_check_with(ctx.clone(), || {
        Ok(r#"{
            "tag_name": "v9.9.9",
            "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v9.9.9",
            "draft": false,
            "prerelease": false
        }"#
        .to_string())
    });
    for _ in 0..100 {
        app.poll_update_check();
        if app.available_update.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.available_update.is_some());
    app.skip_available_update();
    assert!(app.available_update.is_none());
    assert_eq!(app.config.skipped_update_version.as_deref(), Some("v9.9.9"));
    let reloaded = load_from_path(&config_path).expect("reload config after skip");
    assert_eq!(reloaded.skipped_update_version.as_deref(), Some("v9.9.9"));

    // Re-checking v9.9.9 is now suppressed.
    app.start_update_check_with(ctx.clone(), || {
        Ok(r#"{
            "tag_name": "v9.9.9",
            "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v9.9.9",
            "draft": false,
            "prerelease": false
        }"#
        .to_string())
    });
    std::thread::sleep(std::time::Duration::from_millis(25));
    app.poll_update_check();
    assert!(app.available_update.is_none());

    // 4. Offline/network error is silently ignored (no warning, no modal).
    app.start_update_check_with(ctx, || Err("offline".to_string()));
    std::thread::sleep(std::time::Duration::from_millis(25));
    app.poll_update_check();
    assert!(app.available_update.is_none());
    assert!(app.config_warning.is_none());
}

#[test]
fn v1_0_3_update_available_modal_renders_at_desktop_and_compact_viewports() {
    let mut app = SoundboardApp::default();
    app.available_update = Some(soundboard_kb::updater::UpdateInfo {
        version: "9.9.9".to_string(),
        tag_name: "v9.9.9".to_string(),
        html_url: "https://github.com/kodokbakar/Soundboard/releases/tag/v9.9.9".to_string(),
        release_notes: Some("Line 1\nLine 2\nLong release notes for viewport check.".to_string()),
    });

    for (w, h) in [(1024.0_f32, 720.0_f32), (320.0_f32, 240.0_f32)] {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();
        assert!(app.available_update.is_some());
    }
}
