use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use soundboard_kb::config::{
    ConfigError, load_from_path, load_or_default, resolve_config_path_with,
};
use soundboard_kb::model::{
    AppConfig, CONFIG_SCHEMA_VERSION, DEFAULT_VOLUME, MAX_VOLUME, MIN_VOLUME, SoundPad,
    ValidationError,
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
fn load_from_path_rejects_duplicate_pad_ids_in_json() {
    let dir = TempDirGuard::new("dup-ids");
    let path = dir.path.join("config.json");
    let json = r#"{
        "schema_version": 1,
        "pads": [
            { "id": "airhorn", "label": "Horn 1" },
            { "id": " airhorn ", "label": "Horn 2" }
        ]
    }"#;
    fs::write(&path, json).unwrap();

    let err = load_from_path(&path).expect_err("duplicate pad IDs should fail validation");
    assert!(matches!(
        err,
        ConfigError::Validation(ValidationError::DuplicatePadId { ref id }) if id == "airhorn"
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
        "pads": [
            {
                "id": "  pad-1 ",
                "label": "  Bell ",
                "hotkey": "  ",
                "volume": -0.5
            }
        ]
    }"#;
    fs::write(&path, json).unwrap();

    let cfg = load_from_path(&path).expect("out-of-range finite volumes should normalize");
    assert_eq!(cfg.audio.output_device, None);
    assert_eq!(cfg.audio.master_volume, MAX_VOLUME);
    assert_eq!(cfg.pads.len(), 1);
    assert_eq!(cfg.pads[0].id, "pad-1");
    assert_eq!(cfg.pads[0].label, "Bell");
    assert_eq!(cfg.pads[0].hotkey, None);
    assert_eq!(cfg.pads[0].volume, MIN_VOLUME);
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

    let partial_pad = dir.path.join("partial_pad.json");
    fs::write(&partial_pad, r#"{"pads":[{"id":"bell","label":"Bell"}]}"#).unwrap();

    let cfg_pad = load_from_path(&partial_pad).expect("partial pad JSON should deserialize");
    assert_eq!(cfg_pad.schema_version, CONFIG_SCHEMA_VERSION);
    assert_eq!(cfg_pad.pads.len(), 1);
    assert_eq!(cfg_pad.pads[0].volume, DEFAULT_VOLUME);
    assert_eq!(cfg_pad.pads[0].hotkey, None);
    assert_eq!(cfg_pad.pads[0].audio_path, None);
}

#[test]
fn resolve_config_path_ignores_empty_env_vars() {
    let resolved = resolve_config_path_with(|_| Some(OsString::from("")));
    assert_eq!(resolved, None);
}

#[test]
fn validate_rejects_non_finite_pad_volume_and_whitespace_duplicate_ids() {
    let mut pad = SoundPad::new("p1", "One");
    pad.volume = f32::INFINITY;
    let cfg_inf = AppConfig {
        pads: vec![pad],
        ..Default::default()
    };
    assert_eq!(
        cfg_inf.validate(),
        Err(ValidationError::InvalidVolume {
            target: "pads[0].volume".to_string(),
        })
    );

    let cfg_ws_dup = AppConfig {
        pads: vec![SoundPad::new("p1", "One"), SoundPad::new(" p1 ", "Two")],
        ..Default::default()
    };
    assert_eq!(
        cfg_ws_dup.validate(),
        Err(ValidationError::DuplicatePadId {
            id: "p1".to_string(),
        })
    );
}
