use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::model::{AppConfig, ValidationError};

pub const APP_DIR_NAME: &str = "soundboard-kb";
pub const CONFIG_FILE_NAME: &str = "config.json";

#[derive(Debug)]
pub enum ConfigError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    Serialize {
        source: serde_json::Error,
    },
    Validation(ValidationError),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "I/O error at '{}': {source}", path.display())
            }
            Self::Parse { path, source } => {
                write!(f, "failed to parse JSON at '{}': {source}", path.display())
            }
            Self::Serialize { source } => {
                write!(f, "failed to serialize config: {source}")
            }
            Self::Validation(err) => write!(f, "invalid config: {err}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Parse { source, .. } => Some(source),
            Self::Serialize { source } => Some(source),
            Self::Validation(err) => Some(err),
        }
    }
}

impl From<ValidationError> for ConfigError {
    fn from(err: ValidationError) -> Self {
        Self::Validation(err)
    }
}

pub fn resolve_config_path_with<F>(get_env: F) -> Option<PathBuf>
where
    F: Fn(&str) -> Option<OsString>,
{
    let non_empty = |key: &str| get_env(key).filter(|v| !v.is_empty());

    #[cfg(target_os = "windows")]
    let base_dir = non_empty("APPDATA").map(PathBuf::from).or_else(|| {
        non_empty("USERPROFILE").map(|home| PathBuf::from(home).join("AppData").join("Roaming"))
    });

    #[cfg(target_os = "macos")]
    let base_dir = non_empty("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
    });

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let base_dir = non_empty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| non_empty("HOME").map(|home| PathBuf::from(home).join(".config")));

    base_dir.map(|dir| dir.join(APP_DIR_NAME).join(CONFIG_FILE_NAME))
}

pub fn default_config_path() -> Option<PathBuf> {
    resolve_config_path_with(|key| std::env::var_os(key))
}

pub fn load_from_path(path: &Path) -> Result<AppConfig, ConfigError> {
    let contents = fs::read_to_string(path).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut config: AppConfig =
        serde_json::from_str(&contents).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
    config.normalize();
    config.validate()?;
    Ok(config)
}

pub fn load_or_default(path: &Path) -> Result<AppConfig, ConfigError> {
    match load_from_path(path) {
        Ok(config) => Ok(config),
        Err(ConfigError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            Ok(AppConfig::default())
        }
        Err(err) => Err(err),
    }
}

pub fn load_startup_config() -> (AppConfig, Option<PathBuf>, Option<String>) {
    let Some(path) = default_config_path() else {
        return (
            AppConfig::default(),
            None,
            Some(
                "Could not determine default config path; using default configuration.".to_string(),
            ),
        );
    };

    match load_or_default(&path) {
        Ok(config) => (config, Some(path), None),
        Err(err) => (
            AppConfig::default(),
            Some(path),
            Some(format!(
                "Failed to load config: {err}; using default configuration."
            )),
        ),
    }
}

pub fn save_to_path(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    config.validate()?;

    let mut json =
        serde_json::to_string_pretty(config).map_err(|source| ConfigError::Serialize { source })?;
    json.push('\n');

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(CONFIG_FILE_NAME);
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_path = path.with_file_name(format!("{file_name}.tmp.{}.{seq}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp_path)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)?;
        Ok(())
    })();

    if let Err(source) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(ConfigError::Io {
            path: path.to_path_buf(),
            source,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AudioRoutingConfig, HotkeyBinding, Page, SoundSlot};

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);
            let seq = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "soundboard-kb-test-{prefix}-{}-{seq}",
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

    #[test]
    fn resolve_config_path_uses_platform_env() {
        #[cfg(target_os = "windows")]
        {
            let p = resolve_config_path_with(|k| match k {
                "APPDATA" => Some(OsString::from(r"C:\Users\Alice\AppData\Roaming")),
                _ => None,
            });
            assert_eq!(
                p,
                Some(
                    PathBuf::from(r"C:\Users\Alice\AppData\Roaming")
                        .join(APP_DIR_NAME)
                        .join(CONFIG_FILE_NAME)
                )
            );

            let fallback = resolve_config_path_with(|k| match k {
                "USERPROFILE" => Some(OsString::from(r"C:\Users\Alice")),
                _ => None,
            });
            assert_eq!(
                fallback,
                Some(
                    PathBuf::from(r"C:\Users\Alice")
                        .join("AppData")
                        .join("Roaming")
                        .join(APP_DIR_NAME)
                        .join(CONFIG_FILE_NAME)
                )
            );
        }

        #[cfg(target_os = "macos")]
        {
            let p = resolve_config_path_with(|k| match k {
                "HOME" => Some(OsString::from("/Users/alice")),
                _ => None,
            });
            assert_eq!(
                p,
                Some(
                    PathBuf::from("/Users/alice")
                        .join("Library")
                        .join("Application Support")
                        .join(APP_DIR_NAME)
                        .join(CONFIG_FILE_NAME)
                )
            );
        }

        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            let p = resolve_config_path_with(|k| match k {
                "XDG_CONFIG_HOME" => Some(OsString::from("/home/alice/.xdg")),
                _ => None,
            });
            assert_eq!(
                p,
                Some(
                    PathBuf::from("/home/alice/.xdg")
                        .join(APP_DIR_NAME)
                        .join(CONFIG_FILE_NAME)
                )
            );

            let fallback = resolve_config_path_with(|k| match k {
                "HOME" => Some(OsString::from("/home/alice")),
                _ => None,
            });
            assert_eq!(
                fallback,
                Some(
                    PathBuf::from("/home/alice")
                        .join(".config")
                        .join(APP_DIR_NAME)
                        .join(CONFIG_FILE_NAME)
                )
            );
        }

        assert_eq!(resolve_config_path_with(|_| None), None);
    }

    #[test]
    fn load_or_default_returns_default_when_missing_without_creating_file() {
        let dir = TempDirGuard::new("missing");
        let path = dir.path.join("config.json");

        let cfg = load_or_default(&path).expect("missing file should return default");
        assert_eq!(cfg, AppConfig::default());
        assert!(!path.exists());
    }

    #[test]
    fn load_from_path_reports_parse_and_validation_errors() {
        let dir = TempDirGuard::new("errors");
        let bad_json = dir.path.join("bad.json");
        fs::write(&bad_json, "{not valid json").unwrap();
        assert!(matches!(
            load_from_path(&bad_json),
            Err(ConfigError::Parse { .. })
        ));

        let bad_schema = dir.path.join("bad_schema.json");
        fs::write(&bad_schema, r#"{"schema_version": 99}"#).unwrap();
        assert!(matches!(
            load_from_path(&bad_schema),
            Err(ConfigError::Validation(
                ValidationError::UnsupportedSchemaVersion { found: 99, .. }
            ))
        ));
    }

    #[test]
    fn save_and_load_round_trip_creates_parents_and_overwrites() {
        let dir = TempDirGuard::new("roundtrip");
        let path = dir.path.join("nested").join("config.json");

        let mut slot = SoundSlot::new("horn", "Airhorn");
        slot.hotkey = Some(HotkeyBinding::new("Ctrl+1"));
        slot.volume = 0.75;
        slot.audio_path = Some(PathBuf::from("sounds/horn.wav"));

        let mut page = Page::new("main", "Main");
        page.slots.push(slot);

        let cfg = AppConfig {
            schema_version: 1,
            audio: AudioRoutingConfig {
                output_device: Some("Headphones".to_string()),
                master_volume: 0.9,
                ..Default::default()
            },
            pages: vec![page],
            silence_hotkey: Some(HotkeyBinding::new("Escape")),
            silence_local_hotkey: Some(HotkeyBinding::new("Backspace")),
        };

        save_to_path(&path, &cfg).expect("save should succeed");
        let loaded = load_from_path(&path).expect("load should succeed");
        assert_eq!(loaded, cfg);

        // Overwrite with updated config and ensure no temp files remain.
        let updated = AppConfig::default();
        save_to_path(&path, &updated).expect("overwrite should succeed");
        let reloaded = load_from_path(&path).expect("reload should succeed");
        assert_eq!(reloaded, updated);

        let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![OsString::from("config.json")]);
    }

    #[test]
    fn save_to_path_rejects_invalid_config_before_writing() {
        let dir = TempDirGuard::new("invalid-save");
        let path = dir.path.join("config.json");

        let mut slot = SoundSlot::new("s1", "No Path");
        slot.audio_path = Some(PathBuf::from("   "));
        let mut page = Page::new("p1", "Main");
        page.slots.push(slot);

        let invalid = AppConfig {
            pages: vec![page],
            ..Default::default()
        };

        let res = save_to_path(&path, &invalid);
        assert!(matches!(
            res,
            Err(ConfigError::Validation(
                ValidationError::BlankOptionalField { ref target }
            )) if target == "pages[0].slots[0].audio_path"
        ));
        assert!(!path.exists());
    }
}
