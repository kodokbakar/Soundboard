use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use soundboard_kb::config::{
    ConfigError, find_missing_audio_paths, load_from_path, load_or_default,
    relocate_missing_paths_in_folder, resolve_config_path_with, save_to_path,
};
use soundboard_kb::model::{
    AppConfig, CONFIG_SCHEMA_VERSION, DEFAULT_PAGE_COLS, DEFAULT_PAGE_ROWS, DEFAULT_VOLUME,
    DEFAULT_WINDOW_HEIGHT, HotkeyBinding, InputPassthroughConfig, MAX_BUFFER_FRAMES, MAX_VOLUME,
    MIN_BUFFER_FRAMES, MIN_VOLUME, MIN_WINDOW_WIDTH, Page, SoundSlot, ValidationError,
    WindowGeometry,
};

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "soundboard-kb-it-{prefix}-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp integration test dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn load_from_path_returns_not_found_for_missing_file() {
    let dir = TempDirGuard::new("not-found");
    let path = dir.path.join("missing.json");

    let err = load_from_path(&path).expect_err("missing file should fail");
    assert!(matches!(
        err,
        ConfigError::Io { ref source, .. } if source.kind() == ErrorKind::NotFound
    ));
}

#[test]
fn load_or_default_returns_parse_error_and_preserves_corrupt_file() {
    let dir = TempDirGuard::new("corrupt");
    let path = dir.path.join("config.json");
    let raw = "{corrupt json!!!";
    fs::write(&path, raw).unwrap();

    let err = load_or_default(&path).expect_err("corrupt JSON should return Parse error");
    assert!(matches!(err, ConfigError::Parse { .. }));
    assert_eq!(fs::read_to_string(&path).unwrap(), raw);
}

#[test]
fn load_from_path_rejects_cross_page_duplicate_slot_ids_in_json() {
    let dir = TempDirGuard::new("dup-ids");
    let path = dir.path.join("config.json");
    let json = r#"{
        "schema_version": 1,
        "pages": [
            {
                "id": "page-1",
                "name": "Page 1",
                "slots": [{ "id": "airhorn", "label": "Horn 1" }]
            },
            {
                "id": "page-2",
                "name": "Page 2",
                "slots": [{ "id": " airhorn ", "label": "Horn 2" }]
            }
        ]
    }"#;
    fs::write(&path, json).unwrap();

    let err = load_from_path(&path).expect_err("duplicate slot IDs should fail validation");
    assert!(matches!(
        err,
        ConfigError::Validation(ValidationError::DuplicateSlotId { ref id }) if id == "airhorn"
    ));
}

#[test]
fn load_from_path_normalizes_out_of_range_volumes_and_blank_optionals() {
    let dir = TempDirGuard::new("normalize-on-load");
    let path = dir.path.join("config.json");
    let json = r#"{
        "schema_version": 1,
        "audio": {
            "output_device": "   ",
            "master_volume": 2.5
        },
        "silence_hotkey": { "shortcut": "   " },
        "pages": [
            {
                "id": "  page-1 ",
                "name": "  Main ",
                "slots": [
                    {
                        "id": "  slot-1 ",
                        "label": "  Bell ",
                        "audio_path": "   ",
                        "hotkey": { "shortcut": "  " },
                        "volume": -0.5
                    }
                ]
            }
        ]
    }"#;
    fs::write(&path, json).unwrap();

    let cfg = load_from_path(&path).expect("out-of-range finite volumes should normalize");
    assert_eq!(cfg.audio.output_device, None);
    assert_eq!(cfg.audio.master_volume, MAX_VOLUME);
    assert_eq!(cfg.silence_hotkey, None);
    assert_eq!(cfg.pages.len(), 1);
    assert_eq!(cfg.pages[0].id, "page-1");
    assert_eq!(cfg.pages[0].name, "Main");
    assert_eq!(cfg.pages[0].slots.len(), 1);
    assert_eq!(cfg.pages[0].slots[0].id, "slot-1");
    assert_eq!(cfg.pages[0].slots[0].label, "Bell");
    assert_eq!(cfg.pages[0].slots[0].audio_path, None);
    assert_eq!(cfg.pages[0].slots[0].hotkey, None);
    assert_eq!(cfg.pages[0].slots[0].volume, MIN_VOLUME);
}

#[test]
fn partial_json_deserializes_via_serde_defaults() {
    let dir = TempDirGuard::new("partial-json");
    let empty_obj = dir.path.join("empty.json");
    fs::write(&empty_obj, "{}").unwrap();

    let cfg = load_from_path(&empty_obj).expect("empty JSON object should deserialize");
    assert_eq!(cfg, AppConfig::default());
    assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
    assert_eq!(cfg.audio.master_volume, DEFAULT_VOLUME);

    let partial_page = dir.path.join("partial_page.json");
    fs::write(
        &partial_page,
        r#"{"pages":[{"id":"main","name":"Main","slots":[{"id":"bell","label":"Bell"}]}]}"#,
    )
    .unwrap();

    let cfg_page = load_from_path(&partial_page).expect("partial page JSON should deserialize");
    assert_eq!(cfg_page.schema_version, CONFIG_SCHEMA_VERSION);
    assert_eq!(cfg_page.pages.len(), 1);
    assert_eq!(cfg_page.pages[0].rows, DEFAULT_PAGE_ROWS);
    assert_eq!(cfg_page.pages[0].cols, DEFAULT_PAGE_COLS);
    assert_eq!(cfg_page.pages[0].slots.len(), 1);
    assert_eq!(cfg_page.pages[0].slots[0].volume, DEFAULT_VOLUME);
    assert_eq!(cfg_page.pages[0].slots[0].hotkey, None);
    assert_eq!(cfg_page.pages[0].slots[0].audio_path, None);
}

#[test]
fn resolve_config_path_ignores_empty_env_vars() {
    let resolved = resolve_config_path_with(|_| Some(OsString::from("")));
    assert_eq!(resolved, None);
}

#[test]
fn validate_rejects_zero_grid_dimensions_and_blank_hotkey_and_non_finite_volume() {
    let mut bad_page = Page::new("p1", "Main");
    bad_page.cols = 0;
    let cfg_zero_cols = AppConfig {
        pages: vec![bad_page],
        ..Default::default()
    };
    assert_eq!(
        cfg_zero_cols.validate(),
        Err(ValidationError::InvalidGridDimensions {
            page_id: "p1".to_string(),
            rows: DEFAULT_PAGE_ROWS,
            cols: 0,
        })
    );

    let mut slot = SoundSlot::new("s1", "One");
    slot.hotkey = Some(HotkeyBinding::new("   "));
    let mut page_blank_hk = Page::new("p1", "Main");
    page_blank_hk.slots.push(slot);
    let cfg_blank_hk = AppConfig {
        pages: vec![page_blank_hk],
        ..Default::default()
    };
    assert_eq!(
        cfg_blank_hk.validate(),
        Err(ValidationError::BlankHotkey {
            target: "pages[0].slots[0].hotkey".to_string(),
        })
    );

    let mut inf_slot = SoundSlot::new("s1", "One");
    inf_slot.volume = f32::INFINITY;
    let mut page_inf = Page::new("p1", "Main");
    page_inf.slots.push(inf_slot);
    let cfg_inf = AppConfig {
        pages: vec![page_inf],
        ..Default::default()
    };
    assert_eq!(
        cfg_inf.validate(),
        Err(ValidationError::InvalidVolume {
            target: "pages[0].slots[0].volume".to_string(),
        })
    );
}

#[test]
fn phase4_legacy_compatibility_normalize_and_trigger_validation() {
    let dir = TempDirGuard::new("phase4-triggers");
    let path = dir.path.join("legacy.json");
    let legacy_json = r#"{
        "schema_version": 1,
        "pages": [{
            "id": "p1",
            "name": "Main",
            "slots": [
                { "id": "s1", "label": "Horn", "looped": true, "position": 0 },
                { "id": "s2", "label": "Bell", "trigger_slot_id": "   " }
            ]
        }]
    }"#;
    fs::write(&path, legacy_json).unwrap();

    let cfg = load_from_path(&path).expect("load and normalize legacy + blank trigger");
    assert!(!cfg.pages[0].slots[0].stop_others_on_play);
    assert_eq!(cfg.pages[0].slots[0].trigger_slot_id, None);
    assert_eq!(cfg.pages[0].slots[1].trigger_slot_id, None);

    // Direct validate() rejects blank trigger_slot_id and self-trigger, but allows dangling target.
    let mut s1 = SoundSlot::new("s1", "Horn");
    s1.trigger_slot_id = Some("   ".to_string());
    let mut page = Page::new("p1", "Main");
    page.slots.push(s1);
    let mut bad_cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };
    assert_eq!(
        bad_cfg.validate(),
        Err(ValidationError::BlankOptionalField {
            target: "pages[0].slots[0].trigger_slot_id".to_string(),
        })
    );

    bad_cfg.pages[0].slots[0].trigger_slot_id = Some(" s1 ".to_string());
    assert_eq!(
        bad_cfg.validate(),
        Err(ValidationError::SelfTriggerSlot {
            slot_id: "s1".to_string(),
        })
    );

    bad_cfg.pages[0].slots[0].trigger_slot_id = Some("nonexistent-slot".to_string());
    assert_eq!(bad_cfg.validate(), Ok(()));
}

#[test]
fn local_hotkeys_backward_compat_normalize_and_validate() {
    let dir = TempDirGuard::new("local-hotkeys");
    let path = dir.path.join("config.json");
    let json = r#"{
        "schema_version": 1,
        "silence_hotkey": { "shortcut": "  Ctrl+F12  " },
        "silence_local_hotkey": { "shortcut": "   " },
        "pages": [{
            "id": "p1",
            "name": "Main",
            "slots": [
                { "id": "s1", "label": "Legacy" },
                { "id": "s2", "label": "Local", "local_hotkey": { "shortcut": "  Insert  " } },
                { "id": "s3", "label": "BlankLocal", "local_hotkey": { "shortcut": "  " } }
            ]
        }]
    }"#;
    fs::write(&path, json).unwrap();

    let cfg = load_from_path(&path).expect("load and normalize local hotkeys");
    assert_eq!(cfg.silence_hotkey, Some(HotkeyBinding::new("Ctrl+F12")));
    assert_eq!(cfg.silence_local_hotkey, None);
    assert_eq!(cfg.pages[0].slots[0].local_hotkey, None);
    assert_eq!(
        cfg.pages[0].slots[1].local_hotkey,
        Some(HotkeyBinding::new("Insert"))
    );
    assert_eq!(cfg.pages[0].slots[2].local_hotkey, None);

    let bad_silence_local = AppConfig {
        silence_local_hotkey: Some(HotkeyBinding::new("   ")),
        ..Default::default()
    };
    assert_eq!(
        bad_silence_local.validate(),
        Err(ValidationError::BlankHotkey {
            target: "silence_local_hotkey".to_string(),
        })
    );

    let mut slot = SoundSlot::new("s1", "One");
    slot.local_hotkey = Some(HotkeyBinding::new(""));
    let mut page = Page::new("p1", "Main");
    page.slots.push(slot);
    let bad_slot_local = AppConfig {
        pages: vec![page],
        ..Default::default()
    };
    assert_eq!(
        bad_slot_local.validate(),
        Err(ValidationError::BlankHotkey {
            target: "pages[0].slots[0].local_hotkey".to_string(),
        })
    );
}

#[test]
fn phase5_audio_routing_and_passthrough_persistence_roundtrip() {
    let dir = TempDirGuard::new("phase5-routing");
    let path = dir.path.join("config.json");

    // Legacy Phase 1-4 JSON loads with Phase 5 defaults.
    let legacy = r#"{
        "schema_version": 1,
        "audio": { "output_device": "Speakers", "master_volume": 0.75 },
        "pages": []
    }"#;
    fs::write(&path, legacy).unwrap();
    let loaded = load_from_path(&path).expect("load legacy config");
    assert!(loaded.audio.extra_output_devices.is_empty());
    assert_eq!(loaded.audio.output_buffer_frames, None);
    assert_eq!(loaded.audio.passthrough, InputPassthroughConfig::default());

    // Save Phase 5 config with out-of-range/duplicate fields -> normalize & roundtrip.
    let mut cfg = AppConfig::default();
    cfg.audio.output_device = Some("  Speakers  ".to_string());
    cfg.audio.extra_output_devices = vec![
        "Speakers".to_string(),
        "  Virtual Cable ".to_string(),
        "Virtual Cable".to_string(),
        "".to_string(),
    ];
    cfg.audio.output_buffer_frames = Some(MAX_BUFFER_FRAMES + 100);
    cfg.audio.passthrough = InputPassthroughConfig {
        enabled: true,
        muted: true,
        input_device: Some("  USB Mic ".to_string()),
        output_devices: vec![" Virtual Cable ".to_string(), "Virtual Cable".to_string()],
        buffer_frames: Some(MIN_BUFFER_FRAMES - 10),
        volume: 1.5,
    };

    cfg.normalize();
    save_to_path(&path, &cfg).expect("save normalized phase 5 config");
    let reloaded = load_from_path(&path).expect("reload phase 5 config");
    assert_eq!(reloaded.audio.output_device.as_deref(), Some("Speakers"));
    assert_eq!(
        reloaded.audio.extra_output_devices,
        vec!["Virtual Cable".to_string()]
    );
    assert_eq!(reloaded.audio.output_buffer_frames, Some(MAX_BUFFER_FRAMES));
    assert!(reloaded.audio.passthrough.enabled);
    assert!(reloaded.audio.passthrough.muted);
    assert_eq!(
        reloaded.audio.passthrough.input_device.as_deref(),
        Some("USB Mic")
    );
    assert_eq!(
        reloaded.audio.passthrough.output_devices,
        vec!["Virtual Cable".to_string()]
    );
    assert_eq!(
        reloaded.audio.passthrough.buffer_frames,
        Some(MIN_BUFFER_FRAMES)
    );
    assert_eq!(reloaded.audio.passthrough.volume, MAX_VOLUME);
}

#[test]
fn phase6_window_geometry_persistence_and_missing_audio_relocation() {
    let dir = TempDirGuard::new("phase6-portability");
    let audio_root = dir.path.join("audio_pack");
    let drums = audio_root.join("drums");
    let synth = audio_root.join("synth");
    fs::create_dir_all(&drums).unwrap();
    fs::create_dir_all(&synth).unwrap();

    let drums_hit = drums.join("hit.wav");
    let synth_hit = synth.join("hit.wav");
    let bass = synth.join("bass.wav");
    fs::write(&drums_hit, b"d").unwrap();
    fs::write(&synth_hit, b"s").unwrap();
    fs::write(&bass, b"b").unwrap();

    let mut s1 = SoundSlot::new("s1", "Drums Hit");
    s1.audio_path = Some(PathBuf::from(r"C:\OldMachine\drums\hit.wav"));
    let mut s2 = SoundSlot::new("s2", "Bass");
    s2.audio_path = Some(PathBuf::from("/Users/old/bass.wav"));
    let mut s3 = SoundSlot::new("s3", "Ambiguous Hit");
    s3.audio_path = Some(PathBuf::from("/Users/old/other/hit.wav"));
    let mut page = Page::new("p1", "Live");
    page.slots = vec![s1, s2, s3];

    let mut cfg = AppConfig {
        pages: vec![page],
        window: Some(WindowGeometry {
            x: Some(-32000.0),
            y: Some(150.0),
            width: 100.0,
            height: f32::NAN,
            maximized: true,
        }),
        ..Default::default()
    };
    cfg.normalize();

    let cfg_path = dir.path.join("exported.json");
    save_to_path(&cfg_path, &cfg).expect("save normalized phase 6 config");
    let mut loaded = load_from_path(&cfg_path).expect("reload phase 6 config");

    assert_eq!(
        loaded.window,
        Some(WindowGeometry {
            x: None,
            y: Some(150.0),
            width: MIN_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            maximized: true,
        })
    );

    let missing_before = find_missing_audio_paths(&loaded);
    assert_eq!(missing_before.len(), 3);

    let report = relocate_missing_paths_in_folder(&mut loaded, &audio_root).expect("relocate");
    assert_eq!(report.relocated_count, 2);
    assert_eq!(report.still_missing_count, 1);
    assert_eq!(report.ambiguous_slots, vec!["s3".to_string()]);
    assert_eq!(loaded.pages[0].slots[0].audio_path, Some(drums_hit));
    assert_eq!(loaded.pages[0].slots[1].audio_path, Some(bass));
    assert_eq!(
        loaded.pages[0].slots[2].audio_path,
        Some(PathBuf::from("/Users/old/other/hit.wav"))
    );
}

#[test]
fn phase6_multipage_missing_paths_and_case_insensitive_relocation() {
    let dir = TempDirGuard::new("phase6-ci-relocate");
    let audio_root = dir.path.join("audio");
    fs::create_dir_all(&audio_root).unwrap();
    let real_horn = audio_root.join("airhorn.wav");
    fs::write(&real_horn, b"h").unwrap();

    let mut p0_ok = SoundSlot::new("s0", "Existing");
    p0_ok.audio_path = Some(real_horn.clone());
    let p0_none = SoundSlot::new("s1", "Empty");
    let mut p0 = Page::new("p0", "Page 0");
    p0.slots = vec![p0_ok, p0_none];

    let mut p1_missing = SoundSlot::new("s2", "UpperCaseHorn");
    p1_missing.audio_path = Some(PathBuf::from("/old/machine/AIRHORN.WAV"));
    let mut p1 = Page::new("p1", "Page 1");
    p1.slots = vec![p1_missing];

    let mut cfg = AppConfig {
        pages: vec![p0, p1],
        ..Default::default()
    };

    let missing = find_missing_audio_paths(&cfg);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].page_index, 1);
    assert_eq!(missing[0].slot_index, 0);
    assert_eq!(missing[0].slot_id, "s2");

    let report = relocate_missing_paths_in_folder(&mut cfg, &audio_root).expect("relocate");
    assert_eq!(report.relocated_count, 1);
    assert_eq!(report.still_missing_count, 0);
    assert!(report.ambiguous_slots.is_empty());
    assert_eq!(cfg.pages[1].slots[0].audio_path, Some(real_horn));
}

#[test]
fn phase6_1_theme_mode_legacy_json_defaults_to_system_and_round_trips() {
    let legacy_json = r#"{"schema_version": 1}"#;
    let decoded: AppConfig = serde_json::from_str(legacy_json).expect("legacy json");
    assert_eq!(decoded.theme, soundboard_kb::model::ThemeMode::System);
    assert_eq!(decoded.validate(), Ok(()));

    let dir = TempDirGuard::new("phase6-1-theme-roundtrip");
    for mode in [
        soundboard_kb::model::ThemeMode::System,
        soundboard_kb::model::ThemeMode::Dark,
        soundboard_kb::model::ThemeMode::Light,
    ] {
        let path = dir.path.join(format!("cfg-{mode:?}.json"));
        let cfg = AppConfig {
            theme: mode,
            ..Default::default()
        };
        save_to_path(&path, &cfg).expect("save themed config");
        let loaded = load_from_path(&path).expect("load themed config");
        assert_eq!(loaded.theme, mode);
    }
}

#[test]
fn phase6_1_invalid_theme_string_returns_parse_error() {
    let dir = TempDirGuard::new("phase6-1-invalid-theme");
    let path = dir.path.join("invalid-theme.json");
    fs::write(&path, r#"{"schema_version": 1, "theme": "neon"}"#).expect("write invalid theme");

    let err = load_from_path(&path).expect_err("invalid theme string must fail parsing");
    assert!(matches!(err, ConfigError::Parse { .. }));
}

#[test]
fn phase7_directory_audio_path_flagged_missing_and_io_errors_on_dir_config_paths() {
    let dir = TempDirGuard::new("phase7-dir-paths");
    let audio_dir = dir.path.join("not_a_file");
    fs::create_dir_all(&audio_dir).unwrap();

    let mut slot = SoundSlot::new("s1", "Folder");
    slot.audio_path = Some(audio_dir.clone());
    let mut page = Page::new("p1", "Main");
    page.slots.push(slot);
    let cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    let missing = find_missing_audio_paths(&cfg);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].slot_id, "s1");
    assert_eq!(missing[0].original_path, audio_dir);

    let load_err =
        load_from_path(&dir.path).expect_err("loading a directory as config should fail");
    assert!(matches!(load_err, ConfigError::Io { .. }));

    let save_err =
        save_to_path(&dir.path, &cfg).expect_err("saving config onto a directory should fail");
    assert!(matches!(save_err, ConfigError::Io { .. }));
}

#[test]
fn issue1_keep_alive_legacy_json_defaults_false_and_round_trips() {
    let legacy_json = r#"{
        "schema_version": 1,
        "audio": { "output_device": "Speakers", "master_volume": 0.75 }
    }"#;
    let decoded: AppConfig = serde_json::from_str(legacy_json).expect("legacy json");
    assert!(!decoded.audio.keep_alive);
    assert_eq!(decoded.validate(), Ok(()));

    let dir = TempDirGuard::new("issue1-keep-alive-roundtrip");
    let path = dir.path.join("config.json");
    let mut cfg = AppConfig::default();
    cfg.audio.keep_alive = true;
    save_to_path(&path, &cfg).expect("save keep_alive config");
    let loaded = load_from_path(&path).expect("load keep_alive config");
    assert!(loaded.audio.keep_alive);
    assert_eq!(loaded, cfg);
}

#[test]
fn v1_0_3_update_config_defaults_normalization_validation_and_roundtrip() {
    let legacy_json = r#"{"schema_version": 1}"#;
    let decoded: AppConfig = serde_json::from_str(legacy_json).expect("legacy json");
    assert!(decoded.check_updates_on_startup);
    assert_eq!(decoded.skipped_update_version, None);
    assert_eq!(decoded.validate(), Ok(()));

    let mut cfg = AppConfig {
        skipped_update_version: Some("   ".to_string()),
        ..Default::default()
    };
    assert_eq!(
        cfg.validate(),
        Err(ValidationError::BlankOptionalField {
            target: "skipped_update_version".to_string(),
        })
    );

    cfg.normalize();
    assert_eq!(cfg.skipped_update_version, None);
    assert_eq!(cfg.validate(), Ok(()));

    let dir = TempDirGuard::new("v103-update-config");
    let path = dir.path.join("config.json");
    cfg.check_updates_on_startup = false;
    cfg.skipped_update_version = Some("  v1.0.4  ".to_string());
    cfg.normalize();
    assert_eq!(cfg.skipped_update_version.as_deref(), Some("v1.0.4"));

    save_to_path(&path, &cfg).expect("save update config");
    let loaded = load_from_path(&path).expect("load update config");
    assert!(!loaded.check_updates_on_startup);
    assert_eq!(loaded.skipped_update_version.as_deref(), Some("v1.0.4"));
    assert_eq!(loaded, cfg);
}

#[test]
fn issue_13_tray_preferences_default_off_and_roundtrip() {
    let decoded: AppConfig =
        serde_json::from_str(r#"{"schema_version": 1}"#).expect("legacy config");
    assert!(!decoded.minimize_to_tray);
    assert!(!decoded.close_to_tray);

    let dir = TempDirGuard::new("issue13-tray-roundtrip");
    let path = dir.path.join("config.json");
    for (minimize_to_tray, close_to_tray) in [(true, false), (false, true)] {
        let cfg = AppConfig {
            minimize_to_tray,
            close_to_tray,
            ..AppConfig::default()
        };
        save_to_path(&path, &cfg).expect("save tray preferences");
        assert_eq!(load_from_path(&path).expect("load tray preferences"), cfg);
    }
}
