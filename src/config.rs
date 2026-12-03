use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingAudioSlot {
    pub page_index: usize,
    pub page_name: String,
    pub slot_index: usize,
    pub slot_id: String,
    pub slot_label: String,
    pub original_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelocationReport {
    pub relocated_count: usize,
    pub still_missing_count: usize,
    pub ambiguous_slots: Vec<String>,
}

pub fn find_missing_audio_paths(config: &AppConfig) -> Vec<MissingAudioSlot> {
    let mut missing = Vec::new();
    for (page_index, page) in config.pages.iter().enumerate() {
        for (slot_index, slot) in page.slots.iter().enumerate() {
            if let Some(path) = &slot.audio_path
                && !path.is_file()
            {
                missing.push(MissingAudioSlot {
                    page_index,
                    page_name: page.name.clone(),
                    slot_index,
                    slot_id: slot.id.clone(),
                    slot_label: slot.label.clone(),
                    original_path: path.clone(),
                });
            }
        }
    }
    missing
}

fn normal_components(path: &Path) -> Vec<&OsStr> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect()
}

fn suffix_matches(a: &[&OsStr], b: &[&OsStr], k: usize, case_insensitive: bool) -> bool {
    if a.len() < k || b.len() < k {
        return false;
    }
    let a_tail = &a[a.len() - k..];
    let b_tail = &b[b.len() - k..];
    if !case_insensitive {
        a_tail == b_tail
    } else {
        a_tail
            .iter()
            .zip(b_tail.iter())
            .all(|(x, y)| x.to_string_lossy().to_lowercase() == y.to_string_lossy().to_lowercase())
    }
}

fn collect_regular_files_in_dir(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    max_files: usize,
    out: &mut Vec<PathBuf>,
) {
    if depth > max_depth || out.len() >= max_files {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= max_files {
            break;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_file() {
            out.push(path);
        } else if ft.is_dir() && depth < max_depth {
            collect_regular_files_in_dir(&path, depth + 1, max_depth, max_files, out);
        }
    }
}

pub fn relocate_missing_paths_in_folder(
    config: &mut AppConfig,
    root: &Path,
) -> Result<RelocationReport, ConfigError> {
    const MAX_DEPTH: usize = 16;
    const MAX_FILES: usize = 50_000;

    // Validate root is an accessible directory before scanning.
    let _ = fs::read_dir(root).map_err(|source| ConfigError::Io {
        path: root.to_path_buf(),
        source,
    })?;

    let mut candidates = Vec::new();
    collect_regular_files_in_dir(root, 0, MAX_DEPTH, MAX_FILES, &mut candidates);
    let candidate_comps: Vec<Vec<&OsStr>> =
        candidates.iter().map(|p| normal_components(p)).collect();

    let mut relocated_count = 0usize;
    let mut ambiguous_slots = Vec::new();

    for page in &mut config.pages {
        for slot in &mut page.slots {
            let Some(orig) = &slot.audio_path else {
                continue;
            };
            if orig.is_file() {
                continue;
            }

            let orig_comps = normal_components(orig);
            if orig_comps.is_empty() {
                continue;
            }

            let mut resolved: Option<PathBuf> = None;
            let mut is_ambiguous = false;

            // Pass 1: trailing multi-component suffix match (k >= 2, longest first).
            let max_k = orig_comps.len();
            if max_k >= 2 {
                for k in (2..=max_k).rev() {
                    let exact: Vec<usize> = candidate_comps
                        .iter()
                        .enumerate()
                        .filter(|(_, cc)| suffix_matches(&orig_comps, cc, k, false))
                        .map(|(i, _)| i)
                        .collect();
                    if exact.len() == 1 {
                        resolved = Some(candidates[exact[0]].clone());
                        break;
                    } else if exact.len() > 1 {
                        is_ambiguous = true;
                        break;
                    }

                    let ci: Vec<usize> = candidate_comps
                        .iter()
                        .enumerate()
                        .filter(|(_, cc)| suffix_matches(&orig_comps, cc, k, true))
                        .map(|(i, _)| i)
                        .collect();
                    if ci.len() == 1 {
                        resolved = Some(candidates[ci[0]].clone());
                        break;
                    } else if ci.len() > 1 {
                        is_ambiguous = true;
                        break;
                    }
                }
            }

            // Pass 2: unique file_name() fallback.
            if resolved.is_none() && !is_ambiguous {
                let exact: Vec<usize> = candidate_comps
                    .iter()
                    .enumerate()
                    .filter(|(_, cc)| suffix_matches(&orig_comps, cc, 1, false))
                    .map(|(i, _)| i)
                    .collect();
                if exact.len() == 1 {
                    resolved = Some(candidates[exact[0]].clone());
                } else if exact.len() > 1 {
                    is_ambiguous = true;
                } else {
                    let ci: Vec<usize> = candidate_comps
                        .iter()
                        .enumerate()
                        .filter(|(_, cc)| suffix_matches(&orig_comps, cc, 1, true))
                        .map(|(i, _)| i)
                        .collect();
                    if ci.len() == 1 {
                        resolved = Some(candidates[ci[0]].clone());
                    } else if ci.len() > 1 {
                        is_ambiguous = true;
                    }
                }
            }

            if let Some(new_path) = resolved {
                slot.audio_path = Some(new_path);
                relocated_count += 1;
            } else if is_ambiguous {
                ambiguous_slots.push(slot.id.clone());
            }
        }
    }

    let still_missing_count = find_missing_audio_paths(config).len();
    Ok(RelocationReport {
        relocated_count,
        still_missing_count,
        ambiguous_slots,
    })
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
            window: None,
            theme: crate::model::ThemeMode::System,
            check_updates_on_startup: true,
            skipped_update_version: None,
            minimize_to_tray: false,
            close_to_tray: false,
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

    #[test]
    fn find_missing_audio_paths_ignores_none_and_existing_files() {
        let dir = TempDirGuard::new("missing-paths");
        let existing = dir.path.join("horn.wav");
        fs::write(&existing, b"RIFF").unwrap();
        let missing = dir.path.join("missing.wav");

        let mut s_ok = SoundSlot::new("s-ok", "Horn");
        s_ok.audio_path = Some(existing);

        let mut s_none = SoundSlot::new("s-none", "Empty");
        s_none.audio_path = None;

        let mut s_missing = SoundSlot::new("s-missing", "Missing");
        s_missing.audio_path = Some(missing.clone());

        let mut page = Page::new("p1", "Main");
        page.slots = vec![s_ok, s_none, s_missing];
        let cfg = AppConfig {
            pages: vec![page],
            ..Default::default()
        };

        let found = find_missing_audio_paths(&cfg);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].slot_id, "s-missing");
        assert_eq!(found[0].page_index, 0);
        assert_eq!(found[0].slot_index, 2);
        assert_eq!(found[0].original_path, missing);
    }

    #[test]
    fn relocate_missing_paths_disambiguates_suffix_and_preserves_ambiguous() {
        let dir = TempDirGuard::new("relocate");
        let sub_a = dir.path.join("pack_a");
        let sub_b = dir.path.join("pack_b");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();

        let a_kick = sub_a.join("kick.wav");
        let b_kick = sub_b.join("kick.wav");
        let a_snare = sub_a.join("snare.wav");
        let b_snare = sub_b.join("snare.wav");
        let unique_horn = sub_b.join("airhorn.wav");
        fs::write(&a_kick, b"a").unwrap();
        fs::write(&b_kick, b"b").unwrap();
        fs::write(&a_snare, b"a").unwrap();
        fs::write(&b_snare, b"b").unwrap();
        fs::write(&unique_horn, b"h").unwrap();

        // Suffix disambiguates pack_b/kick.wav even though pack_a/kick.wav also exists.
        let mut s_suffix = SoundSlot::new("s1", "Kick B");
        s_suffix.audio_path = Some(PathBuf::from("/old/root/pack_b/kick.wav"));

        // Unique filename match without matching parent folder.
        let mut s_unique = SoundSlot::new("s2", "Horn");
        s_unique.audio_path = Some(PathBuf::from("/completely/different/airhorn.wav"));

        // Ambiguous filename match (snare.wav exists in both pack_a and pack_b, neither parent matches).
        let orig_ambig = PathBuf::from("/unrelated/snare.wav");
        let mut s_ambig = SoundSlot::new("s3", "Snare");
        s_ambig.audio_path = Some(orig_ambig.clone());

        // Completely missing file.
        let orig_gone = PathBuf::from("/unrelated/never_existed.wav");
        let mut s_gone = SoundSlot::new("s4", "Gone");
        s_gone.audio_path = Some(orig_gone.clone());

        let mut page = Page::new("p1", "Main");
        page.slots = vec![s_suffix, s_unique, s_ambig, s_gone];
        let mut cfg = AppConfig {
            pages: vec![page],
            ..Default::default()
        };

        let report = relocate_missing_paths_in_folder(&mut cfg, &dir.path).expect("relocate");
        assert_eq!(report.relocated_count, 2);
        assert_eq!(report.still_missing_count, 2);
        assert_eq!(report.ambiguous_slots, vec!["s3".to_string()]);
        assert_eq!(cfg.pages[0].slots[0].audio_path, Some(b_kick));
        assert_eq!(cfg.pages[0].slots[1].audio_path, Some(unique_horn));
        assert_eq!(cfg.pages[0].slots[2].audio_path, Some(orig_ambig));
        assert_eq!(cfg.pages[0].slots[3].audio_path, Some(orig_gone));
    }

    #[test]
    fn relocate_missing_paths_rejects_invalid_root_folder() {
        let dir = TempDirGuard::new("invalid-root");
        let missing_dir = dir.path.join("does-not-exist");
        let mut cfg = AppConfig::default();

        let err = relocate_missing_paths_in_folder(&mut cfg, &missing_dir)
            .expect_err("non-existent folder should fail");
        assert!(matches!(err, ConfigError::Io { .. }));
    }
}
