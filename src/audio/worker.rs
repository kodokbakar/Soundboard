use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::model::{AudioRoutingConfig, InputPassthroughConfig, clamp_volume};

use super::backend::CpalRodioBackend;
use super::protocol::{
    AudioBackend, AudioCommand, AudioEvent, AudioPlayer, OutputConfigRequest, effective_volume,
};

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(50);

struct ActiveSlot<P: AudioPlayer> {
    players: Vec<P>,
    volume: f32,
}

struct AudioWorkerState<B: AudioBackend> {
    backend: B,
    master_volume: f32,
    active_device: Option<String>,
    active_devices: Vec<String>,
    last_output_request: OutputConfigRequest,
    last_passthrough_config: InputPassthroughConfig,
    passthrough_active: bool,
    slots: HashMap<String, ActiveSlot<B::Player>>,
}

impl<B: AudioBackend> AudioWorkerState<B> {
    fn new(backend: B, initial_audio: &AudioRoutingConfig) -> Self {
        Self {
            backend,
            master_volume: clamp_volume(initial_audio.master_volume),
            active_device: None,
            active_devices: Vec::new(),
            last_output_request: OutputConfigRequest {
                primary: initial_audio.output_device.clone(),
                extras: initial_audio.extra_output_devices.clone(),
                buffer_frames: initial_audio.output_buffer_frames,
            },
            last_passthrough_config: initial_audio.passthrough.clone(),
            passthrough_active: false,
            slots: HashMap::new(),
        }
    }

    fn needs_polling(&self) -> bool {
        !self.slots.is_empty() || self.passthrough_active
    }

    fn initialize(&mut self, initial_audio: AudioRoutingConfig, event_tx: &Sender<AudioEvent>) {
        self.configure_outputs(
            OutputConfigRequest {
                primary: initial_audio.output_device,
                extras: initial_audio.extra_output_devices,
                buffer_frames: initial_audio.output_buffer_frames,
            },
            event_tx,
        );
        if initial_audio.passthrough.enabled {
            self.configure_passthrough(initial_audio.passthrough, event_tx);
        } else {
            self.backend.update_passthrough_controls(
                initial_audio.passthrough.muted,
                initial_audio.passthrough.volume,
            );
        }
        self.refresh_devices(event_tx);
    }

    fn stop_all_slots(&mut self, event_tx: &Sender<AudioEvent>) {
        for (slot_id, slot) in self.slots.drain() {
            for player in slot.players {
                player.stop();
            }
            let _ = event_tx.send(AudioEvent::PlaybackStopped { slot_id });
        }
    }

    fn configure_outputs(&mut self, request: OutputConfigRequest, event_tx: &Sender<AudioEvent>) {
        self.stop_all_slots(event_tx);
        self.last_output_request = request.clone();

        let result = self.backend.open_outputs(&request);
        self.active_device = result.primary_active.clone();
        self.active_devices = result.active_devices.clone();

        let fallback_reason = if result.warnings.is_empty() {
            None
        } else {
            Some(result.warnings.join(" | "))
        };

        let _ = event_tx.send(AudioEvent::OutputDeviceChanged {
            requested: request.primary,
            active: result.primary_active,
            active_devices: result.active_devices,
            warnings: result.warnings,
            fallback_reason,
        });

        if let Some(message) = result.error {
            let _ = event_tx.send(AudioEvent::PlaybackError {
                slot_id: None,
                message,
            });
        }

        if self.last_passthrough_config.enabled {
            let cfg = self.last_passthrough_config.clone();
            self.configure_passthrough(cfg, event_tx);
        }
    }

    fn configure_passthrough(
        &mut self,
        config: InputPassthroughConfig,
        event_tx: &Sender<AudioEvent>,
    ) {
        self.last_passthrough_config = config.clone();
        let result = self.backend.configure_passthrough(&config);
        self.passthrough_active = result.active;

        let _ = event_tx.send(AudioEvent::PassthroughStatusChanged {
            active: result.active,
            active_input_device: result.active_input_device,
            active_output_devices: result.active_output_devices,
            warnings: result.warnings,
            error: result.error,
        });
    }

    fn refresh_devices(&self, event_tx: &Sender<AudioEvent>) {
        let mut errors = Vec::new();
        let devices = match self.backend.list_output_devices() {
            Ok(d) => d,
            Err(err) => {
                errors.push(err);
                Vec::new()
            }
        };
        let input_devices = match self.backend.list_input_devices() {
            Ok(d) => d,
            Err(err) => {
                errors.push(err);
                Vec::new()
            }
        };
        for message in errors {
            let _ = event_tx.send(AudioEvent::PlaybackError {
                slot_id: None,
                message,
            });
        }
        let _ = event_tx.send(AudioEvent::DevicesUpdated {
            devices,
            input_devices,
            active_device: self.active_device.clone(),
            active_devices: self.active_devices.clone(),
        });
    }

    fn handle_command(&mut self, cmd: AudioCommand, event_tx: &Sender<AudioEvent>) -> bool {
        match cmd {
            AudioCommand::Play {
                slot_id,
                path,
                volume,
                looped,
            } => {
                if let Some(prev) = self.slots.remove(&slot_id) {
                    for p in prev.players {
                        p.stop();
                    }
                    let _ = event_tx.send(AudioEvent::PlaybackStopped {
                        slot_id: slot_id.clone(),
                    });
                }

                let slot_volume = clamp_volume(volume);
                let eff = effective_volume(self.master_volume, slot_volume);
                match self.backend.start_playback(&path, eff, looped) {
                    Ok(players) => {
                        self.slots.insert(
                            slot_id.clone(),
                            ActiveSlot {
                                players,
                                volume: slot_volume,
                            },
                        );
                        let _ = event_tx.send(AudioEvent::PlaybackStarted { slot_id, looped });
                    }
                    Err(message) => {
                        let _ = event_tx.send(AudioEvent::PlaybackError {
                            slot_id: Some(slot_id),
                            message,
                        });
                    }
                }
            }
            AudioCommand::Pause { slot_id } => {
                if let Some(slot) = self.slots.get(&slot_id)
                    && slot.players.iter().any(|p| !p.is_paused())
                {
                    for p in &slot.players {
                        p.pause();
                    }
                    let _ = event_tx.send(AudioEvent::PlaybackPaused { slot_id });
                }
            }
            AudioCommand::Resume { slot_id } => {
                if let Some(slot) = self.slots.get(&slot_id)
                    && slot.players.iter().any(|p| p.is_paused())
                {
                    for p in &slot.players {
                        p.play();
                    }
                    let _ = event_tx.send(AudioEvent::PlaybackResumed { slot_id });
                }
            }
            AudioCommand::Stop { slot_id } => {
                if let Some(slot) = self.slots.remove(&slot_id) {
                    for p in slot.players {
                        p.stop();
                    }
                    let _ = event_tx.send(AudioEvent::PlaybackStopped { slot_id });
                }
            }
            AudioCommand::SilenceAll => {
                self.stop_all_slots(event_tx);
            }
            AudioCommand::SetSlotVolume { slot_id, volume } => {
                let slot_volume = clamp_volume(volume);
                if let Some(slot) = self.slots.get_mut(&slot_id) {
                    slot.volume = slot_volume;
                    let eff = effective_volume(self.master_volume, slot.volume);
                    for p in &slot.players {
                        p.set_volume(eff);
                    }
                }
            }
            AudioCommand::SetMasterVolume { volume } => {
                self.master_volume = clamp_volume(volume);
                for slot in self.slots.values() {
                    let eff = effective_volume(self.master_volume, slot.volume);
                    for p in &slot.players {
                        p.set_volume(eff);
                    }
                }
            }
            AudioCommand::SelectOutputDevice { device_name } => {
                let req = OutputConfigRequest {
                    primary: device_name,
                    extras: self.last_output_request.extras.clone(),
                    buffer_frames: self.last_output_request.buffer_frames,
                };
                self.configure_outputs(req, event_tx);
            }
            AudioCommand::ConfigureOutputs(request) => {
                self.configure_outputs(request, event_tx);
            }
            AudioCommand::ConfigurePassthrough(config) => {
                self.configure_passthrough(config, event_tx);
            }
            AudioCommand::SetPassthroughMuted { muted } => {
                self.last_passthrough_config.muted = muted;
                self.backend
                    .update_passthrough_controls(muted, self.last_passthrough_config.volume);
            }
            AudioCommand::SetPassthroughVolume { volume } => {
                let clamped = clamp_volume(volume);
                self.last_passthrough_config.volume = clamped;
                self.backend
                    .update_passthrough_controls(self.last_passthrough_config.muted, clamped);
            }
            AudioCommand::RefreshDevices => {
                self.refresh_devices(event_tx);
            }
            AudioCommand::Shutdown => {
                self.stop_all_slots(event_tx);
                if self.passthrough_active {
                    let mut disabled = self.last_passthrough_config.clone();
                    disabled.enabled = false;
                    let _ = self.backend.configure_passthrough(&disabled);
                    self.passthrough_active = false;
                }
                return false;
            }
        }
        true
    }

    fn poll_periodic(&mut self, event_tx: &Sender<AudioEvent>) {
        let finished: Vec<String> = self
            .slots
            .iter()
            .filter_map(|(slot_id, slot)| {
                if slot.players.iter().all(|p| p.empty()) {
                    Some(slot_id.clone())
                } else {
                    None
                }
            })
            .collect();

        for slot_id in finished {
            self.slots.remove(&slot_id);
            let _ = event_tx.send(AudioEvent::PlaybackStopped { slot_id });
        }

        if self.passthrough_active
            && let Some(err) = self.backend.take_passthrough_async_error()
        {
            self.passthrough_active = false;
            let _ = event_tx.send(AudioEvent::PassthroughStatusChanged {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: Some(err),
            });
        }
    }
}

fn run_worker<B: AudioBackend>(
    backend: B,
    initial_audio: AudioRoutingConfig,
    cmd_rx: Receiver<AudioCommand>,
    event_tx: Sender<AudioEvent>,
) {
    let mut state = AudioWorkerState::new(backend, &initial_audio);
    state.initialize(initial_audio, &event_tx);

    loop {
        if state.needs_polling() {
            match cmd_rx.recv_timeout(WORKER_POLL_INTERVAL) {
                Ok(cmd) => {
                    if !state.handle_command(cmd, &event_tx) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => {
                    if !state.handle_command(cmd, &event_tx) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }

        while let Ok(cmd) = cmd_rx.try_recv() {
            if !state.handle_command(cmd, &event_tx) {
                return;
            }
        }

        state.poll_periodic(&event_tx);
    }
}

pub struct AudioEngine {
    cmd_tx: Sender<AudioCommand>,
    event_rx: Receiver<AudioEvent>,
    worker: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn spawn(initial_audio: AudioRoutingConfig) -> Self {
        Self::spawn_with_backend(CpalRodioBackend::new, initial_audio)
    }

    pub fn spawn_with_backend<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_audio: AudioRoutingConfig,
    ) -> Self
    where
        B: AudioBackend,
    {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();

        let worker = thread::Builder::new()
            .name("soundboard-audio".to_string())
            .spawn(move || {
                let backend = backend_factory();
                run_worker(backend, initial_audio, cmd_rx, event_tx);
            })
            .expect("failed to spawn audio worker thread");

        Self {
            cmd_tx,
            event_rx,
            worker: Some(worker),
        }
    }

    pub fn send(&self, cmd: AudioCommand) -> Result<(), String> {
        self.cmd_tx
            .send(cmd)
            .map_err(|err| format!("audio worker channel closed: {err}"))
    }

    pub fn try_recv_event(&self) -> Option<AudioEvent> {
        self.event_rx.try_recv().ok()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(AudioCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
