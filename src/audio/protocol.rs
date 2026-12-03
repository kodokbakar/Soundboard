use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rodio::Player;

use crate::model::{InputPassthroughConfig, clamp_volume};

#[derive(Debug, Clone, PartialEq)]
pub enum AudioCommand {
    Play {
        slot_id: String,
        path: PathBuf,
        volume: f32,
        looped: bool,
    },
    Pause {
        slot_id: String,
    },
    Resume {
        slot_id: String,
    },
    Stop {
        slot_id: String,
    },
    SilenceAll,
    SetSlotVolume {
        slot_id: String,
        volume: f32,
    },
    SetMasterVolume {
        volume: f32,
    },
    SelectOutputDevice {
        device_name: Option<String>,
    },
    ConfigureOutputs(OutputConfigRequest),
    ConfigurePassthrough(InputPassthroughConfig),
    SetPassthroughMuted {
        muted: bool,
    },
    SetPassthroughVolume {
        volume: f32,
    },
    RefreshDevices,
    OsDeviceChanged,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEvent {
    DevicesUpdated {
        devices: Vec<String>,
        input_devices: Vec<String>,
        active_device: Option<String>,
        active_devices: Vec<String>,
    },
    OutputDeviceChanged {
        requested: Option<String>,
        active: Option<String>,
        active_devices: Vec<String>,
        warnings: Vec<String>,
        fallback_reason: Option<String>,
    },
    PassthroughStatusChanged {
        active: bool,
        active_input_device: Option<String>,
        active_output_devices: Vec<String>,
        warnings: Vec<String>,
        error: Option<String>,
    },
    PlaybackStarted {
        slot_id: String,
        looped: bool,
    },
    PlaybackPaused {
        slot_id: String,
    },
    PlaybackResumed {
        slot_id: String,
    },
    PlaybackStopped {
        slot_id: String,
    },
    PlaybackError {
        slot_id: Option<String>,
        message: String,
    },
}

pub fn effective_volume(master_volume: f32, slot_volume: f32) -> f32 {
    clamp_volume(master_volume) * clamp_volume(slot_volume)
}

pub fn find_matching_device_index(devices: &[String], requested: &str) -> Option<usize> {
    devices.iter().position(|device| device == requested)
}

pub trait AudioPlayer {
    fn set_volume(&self, volume: f32);
    fn pause(&self);
    fn play(&self);
    fn stop(&self);
    fn is_paused(&self) -> bool;
    fn empty(&self) -> bool;
}

impl AudioPlayer for Player {
    fn set_volume(&self, volume: f32) {
        Player::set_volume(self, volume);
    }

    fn pause(&self) {
        Player::pause(self);
    }

    fn play(&self) {
        Player::play(self);
    }

    fn stop(&self) {
        Player::stop(self);
    }

    fn is_paused(&self) -> bool {
        Player::is_paused(self)
    }

    fn empty(&self) -> bool {
        Player::empty(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputConfigRequest {
    pub primary: Option<String>,
    pub extras: Vec<String>,
    pub buffer_frames: Option<u32>,
    pub keep_alive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputOpenResult {
    pub active_devices: Vec<String>,
    pub primary_active: Option<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassthroughOpenResult {
    pub active: bool,
    pub active_input_device: Option<String>,
    pub active_output_devices: Vec<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

pub trait AudioBackend {
    type Player: AudioPlayer;

    fn list_output_devices(&self) -> Result<Vec<String>, String>;
    fn list_input_devices(&self) -> Result<Vec<String>, String>;
    fn default_output_device_name(&self) -> Option<String> {
        None
    }
    fn default_input_device_name(&self) -> Option<String> {
        None
    }
    fn open_outputs(&mut self, request: &OutputConfigRequest) -> OutputOpenResult;
    /// Wake the worker when an output stream has an asynchronous failure to report.
    fn set_output_error_waker(&mut self, _wake: Arc<dyn Fn() + Send + Sync>) {}
    /// Return device names and fatal errors from current streams, retiring those streams.
    fn take_output_stream_errors(&mut self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// Start playback outputs, or suspend unused outputs after their sources have finished.
    /// Active passthrough targets are excluded from suspension.
    /// Calls are idempotent.
    fn set_output_streams_active(&mut self, _active: bool) -> Result<(), String> {
        Ok(())
    }
    /// Allow buffered samples to reach the hardware before pausing the output.
    fn output_drain_time(&self) -> Duration {
        Duration::ZERO
    }
    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Vec<Self::Player>, String>;
    /// Returns whether the backend will notify the worker after a player source ends.
    /// Legacy backends can keep using the original polling contract.
    fn start_playback_with_completion(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
        _on_completion: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(Vec<Self::Player>, bool), String> {
        self.start_playback(path, volume, looped)
            .map(|players| (players, false))
    }
    /// Returns whether asynchronous capture errors wake the audio worker.
    fn set_passthrough_error_waker(&mut self, _wake: Arc<dyn Fn() + Send + Sync>) -> bool {
        false
    }
    fn configure_passthrough(&mut self, config: &InputPassthroughConfig) -> PassthroughOpenResult;
    fn update_passthrough_controls(&mut self, muted: bool, volume: f32);
    fn take_passthrough_async_error(&mut self) -> Option<String> {
        None
    }
}
