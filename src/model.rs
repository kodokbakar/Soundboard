use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const MIN_VOLUME: f32 = 0.0;
pub const MAX_VOLUME: f32 = 1.0;
pub const DEFAULT_VOLUME: f32 = 1.0;

fn default_schema_version() -> u32 {
    CONFIG_SCHEMA_VERSION
}

fn default_volume() -> f32 {
    DEFAULT_VOLUME
}

pub fn clamp_volume(value: f32) -> f32 {
    if !value.is_finite() {
        DEFAULT_VOLUME
    } else {
        value.clamp(MIN_VOLUME, MAX_VOLUME)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub audio: AudioConfig,
    #[serde(default)]
    pub pads: Vec<SoundPad>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            audio: AudioConfig::default(),
            pads: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioConfig {
    #[serde(default)]
    pub output_device: Option<String>,
    #[serde(default = "default_volume")]
    pub master_volume: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            output_device: None,
            master_volume: DEFAULT_VOLUME,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundPad {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub audio_path: Option<PathBuf>,
    #[serde(default)]
    pub hotkey: Option<String>,
    #[serde(default = "default_volume")]
    pub volume: f32,
}

impl SoundPad {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            audio_path: None,
            hotkey: None,
            volume: DEFAULT_VOLUME,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    UnsupportedSchemaVersion { found: u32, supported: u32 },
    InvalidVolume { target: String },
    EmptyPadId { index: usize },
    DuplicatePadId { id: String },
    EmptyPadLabel { id: String },
    BlankOptionalField { target: String },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion { found, supported } => {
                write!(
                    f,
                    "unsupported schema version {found} (supported: 1..={supported})"
                )
            }
            Self::InvalidVolume { target } => {
                write!(
                    f,
                    "invalid volume for {target} (must be finite within {MIN_VOLUME}..={MAX_VOLUME})"
                )
            }
            Self::EmptyPadId { index } => write!(f, "pad at index {index} has an empty id"),
            Self::DuplicatePadId { id } => write!(f, "duplicate pad id: {id}"),
            Self::EmptyPadLabel { id } => write!(f, "pad '{id}' has an empty label"),
            Self::BlankOptionalField { target } => {
                write!(f, "optional field {target} must not be blank")
            }
        }
    }
}

impl std::error::Error for ValidationError {}

fn normalize_optional_string(opt: &mut Option<String>) {
    *opt = opt
        .take()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
}

fn is_valid_volume(value: f32) -> bool {
    value.is_finite() && (MIN_VOLUME..=MAX_VOLUME).contains(&value)
}

impl AppConfig {
    pub fn normalize(&mut self) {
        normalize_optional_string(&mut self.audio.output_device);
        self.audio.master_volume = clamp_volume(self.audio.master_volume);

        for pad in &mut self.pads {
            pad.id = pad.id.trim().to_string();
            pad.label = pad.label.trim().to_string();
            normalize_optional_string(&mut pad.hotkey);
            pad.volume = clamp_volume(pad.volume);
        }
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.schema_version == 0 || self.schema_version > CONFIG_SCHEMA_VERSION {
            return Err(ValidationError::UnsupportedSchemaVersion {
                found: self.schema_version,
                supported: CONFIG_SCHEMA_VERSION,
            });
        }

        if let Some(device) = &self.audio.output_device
            && device.trim().is_empty()
        {
            return Err(ValidationError::BlankOptionalField {
                target: "audio.output_device".to_string(),
            });
        }

        if !is_valid_volume(self.audio.master_volume) {
            return Err(ValidationError::InvalidVolume {
                target: "audio.master_volume".to_string(),
            });
        }

        let mut seen_ids = HashSet::with_capacity(self.pads.len());
        for (index, pad) in self.pads.iter().enumerate() {
            let trimmed_id = pad.id.trim();
            if trimmed_id.is_empty() {
                return Err(ValidationError::EmptyPadId { index });
            }
            if !seen_ids.insert(trimmed_id) {
                return Err(ValidationError::DuplicatePadId {
                    id: trimmed_id.to_string(),
                });
            }
            if pad.label.trim().is_empty() {
                return Err(ValidationError::EmptyPadLabel {
                    id: trimmed_id.to_string(),
                });
            }
            if let Some(hotkey) = &pad.hotkey
                && hotkey.trim().is_empty()
            {
                return Err(ValidationError::BlankOptionalField {
                    target: format!("pads[{index}].hotkey"),
                });
            }
            if !is_valid_volume(pad.volume) {
                return Err(ValidationError::InvalidVolume {
                    target: format!("pads[{index}].volume"),
                });
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(cfg.audio.output_device, None);
        assert_eq!(cfg.audio.master_volume, DEFAULT_VOLUME);
        assert!(cfg.pads.is_empty());
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn clamp_volume_handles_bounds_and_non_finite() {
        assert_eq!(clamp_volume(-0.5), MIN_VOLUME);
        assert_eq!(clamp_volume(0.0), 0.0);
        assert_eq!(clamp_volume(0.42), 0.42);
        assert_eq!(clamp_volume(1.0), 1.0);
        assert_eq!(clamp_volume(2.5), MAX_VOLUME);
        assert_eq!(clamp_volume(f32::NAN), DEFAULT_VOLUME);
        assert_eq!(clamp_volume(f32::INFINITY), DEFAULT_VOLUME);
        assert_eq!(clamp_volume(f32::NEG_INFINITY), DEFAULT_VOLUME);
    }

    #[test]
    fn normalize_trims_and_clamps_fields() {
        let mut pad = SoundPad::new("  pad-1  ", "  Airhorn ");
        pad.hotkey = Some("   ".to_string());
        pad.volume = 1.75;

        let mut cfg = AppConfig {
            schema_version: CONFIG_SCHEMA_VERSION,
            audio: AudioConfig {
                output_device: Some("  Speakers  ".to_string()),
                master_volume: f32::NAN,
            },
            pads: vec![pad],
        };

        cfg.normalize();

        assert_eq!(cfg.audio.output_device.as_deref(), Some("Speakers"));
        assert_eq!(cfg.audio.master_volume, DEFAULT_VOLUME);
        assert_eq!(cfg.pads[0].id, "pad-1");
        assert_eq!(cfg.pads[0].label, "Airhorn");
        assert_eq!(cfg.pads[0].hotkey, None);
        assert_eq!(cfg.pads[0].volume, MAX_VOLUME);
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn validate_rejects_unsupported_schema_version() {
        let mut cfg = AppConfig {
            schema_version: 0,
            ..Default::default()
        };
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::UnsupportedSchemaVersion {
                found: 0,
                supported: CONFIG_SCHEMA_VERSION,
            })
        );

        cfg.schema_version = CONFIG_SCHEMA_VERSION + 1;
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::UnsupportedSchemaVersion {
                found: CONFIG_SCHEMA_VERSION + 1,
                supported: CONFIG_SCHEMA_VERSION,
            })
        );
    }

    #[test]
    fn validate_rejects_invalid_volumes() {
        let mut cfg = AppConfig::default();
        cfg.audio.master_volume = -0.1;
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::InvalidVolume {
                target: "audio.master_volume".to_string(),
            })
        );

        cfg.audio.master_volume = f32::NAN;
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::InvalidVolume {
                target: "audio.master_volume".to_string(),
            })
        );

        cfg.audio.master_volume = 0.8;
        let mut pad = SoundPad::new("p1", "Beep");
        pad.volume = 1.1;
        cfg.pads.push(pad);
        assert_eq!(
            cfg.validate(),
            Err(ValidationError::InvalidVolume {
                target: "pads[0].volume".to_string(),
            })
        );
    }

    #[test]
    fn validate_rejects_empty_and_duplicate_pad_ids_and_empty_labels() {
        let cfg_empty_id = AppConfig {
            pads: vec![SoundPad::new("  ", "Label")],
            ..Default::default()
        };
        assert_eq!(
            cfg_empty_id.validate(),
            Err(ValidationError::EmptyPadId { index: 0 })
        );

        let cfg_dup_id = AppConfig {
            pads: vec![SoundPad::new("p1", "One"), SoundPad::new("p1", "Two")],
            ..Default::default()
        };
        assert_eq!(
            cfg_dup_id.validate(),
            Err(ValidationError::DuplicatePadId {
                id: "p1".to_string(),
            })
        );

        let cfg_empty_label = AppConfig {
            pads: vec![SoundPad::new("p1", "   ")],
            ..Default::default()
        };
        assert_eq!(
            cfg_empty_label.validate(),
            Err(ValidationError::EmptyPadLabel {
                id: "p1".to_string(),
            })
        );
    }

    #[test]
    fn validate_rejects_blank_optional_fields() {
        let cfg_blank_device = AppConfig {
            audio: AudioConfig {
                output_device: Some("   ".to_string()),
                master_volume: 1.0,
            },
            ..Default::default()
        };
        assert_eq!(
            cfg_blank_device.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "audio.output_device".to_string(),
            })
        );

        let mut pad = SoundPad::new("p1", "One");
        pad.hotkey = Some("".to_string());
        let cfg_blank_hotkey = AppConfig {
            pads: vec![pad],
            ..Default::default()
        };
        assert_eq!(
            cfg_blank_hotkey.validate(),
            Err(ValidationError::BlankOptionalField {
                target: "pads[0].hotkey".to_string(),
            })
        );
    }
}
