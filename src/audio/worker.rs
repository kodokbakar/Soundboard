use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::model::{AudioRoutingConfig, InputPassthroughConfig, clamp_volume};

use super::backend::CpalRodioBackend;
use super::protocol::{
    AudioBackend, AudioCommand, AudioEvent, AudioPlayer, OutputConfigRequest, effective_volume,
};

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(50);
const DEVICE_POLL_INTERVAL: Duration = Duration::from_millis(400);

type WakeCallbackSlot = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

#[derive(Clone)]
struct EventNotifier {
    tx: Sender<AudioEvent>,
    wake: WakeCallbackSlot,
}

impl EventNotifier {
    fn send(&self, event: AudioEvent) -> Result<(), mpsc::SendError<AudioEvent>> {
        self.tx.send(event)?;
        let cb = {
            let guard = self.wake.lock().unwrap_or_else(|e| e.into_inner());
            guard.clone()
        };
        if let Some(cb) = cb {
            cb();
        }
        Ok(())
    }
}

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
    active_passthrough_input: Option<String>,
    active_passthrough_outputs: Vec<String>,
    known_output_devices: Option<Vec<String>>,
    known_input_devices: Option<Vec<String>>,
    last_device_poll: Instant,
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
                keep_alive: initial_audio.keep_alive,
            },
            last_passthrough_config: initial_audio.passthrough.clone(),
            passthrough_active: false,
            active_passthrough_input: None,
            active_passthrough_outputs: Vec::new(),
            known_output_devices: None,
            known_input_devices: None,
            last_device_poll: Instant::now(),
            slots: HashMap::new(),
        }
    }

    fn needs_polling(&self) -> bool {
        !self.slots.is_empty() || self.passthrough_active
    }

    fn initialize(&mut self, initial_audio: AudioRoutingConfig, event_tx: &EventNotifier) {
        self.configure_outputs(
            OutputConfigRequest {
                primary: initial_audio.output_device,
                extras: initial_audio.extra_output_devices,
                buffer_frames: initial_audio.output_buffer_frames,
                keep_alive: initial_audio.keep_alive,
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
        self.refresh_devices(event_tx, false);
    }

    fn stop_all_slots(&mut self, event_tx: &EventNotifier) {
        for (slot_id, slot) in self.slots.drain() {
            for player in slot.players {
                player.stop();
            }
            let _ = event_tx.send(AudioEvent::PlaybackStopped { slot_id });
        }
    }

    fn configure_outputs(&mut self, request: OutputConfigRequest, event_tx: &EventNotifier) {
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

    fn configure_passthrough(&mut self, config: InputPassthroughConfig, event_tx: &EventNotifier) {
        self.last_passthrough_config = config.clone();
        let result = self.backend.configure_passthrough(&config);
        self.passthrough_active = result.active;
        self.active_passthrough_input = result.active_input_device.clone();
        self.active_passthrough_outputs = result.active_output_devices.clone();

        let _ = event_tx.send(AudioEvent::PassthroughStatusChanged {
            active: result.active,
            active_input_device: result.active_input_device,
            active_output_devices: result.active_output_devices,
            warnings: result.warnings,
            error: result.error,
        });
    }

    fn reconcile_device_changes(
        &mut self,
        changed_outputs: Option<&[String]>,
        changed_inputs: Option<&[String]>,
        event_tx: &EventNotifier,
    ) {
        let mut outputs_reconfigured = false;

        if let Some(outs) = changed_outputs {
            let active_missing = self
                .active_devices
                .iter()
                .any(|d| !outs.iter().any(|o| o == d));
            let no_active_but_available = self.active_device.is_none() && !outs.is_empty();
            let requested_primary_recovered = self
                .last_output_request
                .primary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some_and(|req| {
                    outs.iter().any(|o| o == req) && self.active_device.as_deref() != Some(req)
                });
            let requested_extra_recovered = self
                .last_output_request
                .extras
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .any(|req| {
                    outs.iter().any(|o| o == req) && !self.active_devices.iter().any(|a| a == req)
                });

            if active_missing
                || no_active_but_available
                || requested_primary_recovered
                || requested_extra_recovered
            {
                self.configure_outputs(self.last_output_request.clone(), event_tx);
                outputs_reconfigured = true;
            }
        }

        if self.last_passthrough_config.enabled && !outputs_reconfigured {
            let input_needs_reconfig = changed_inputs.is_some_and(|ins| {
                (!self.passthrough_active && !ins.is_empty())
                    || self
                        .active_passthrough_input
                        .as_ref()
                        .is_some_and(|active_in| !ins.iter().any(|d| d == active_in))
                    || self
                        .last_passthrough_config
                        .input_device
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .is_some_and(|req_in| {
                            ins.iter().any(|d| d == req_in)
                                && self.active_passthrough_input.as_deref() != Some(req_in)
                        })
            });

            let explicit_outputs_need_reconfig = changed_outputs.is_some_and(|outs| {
                !self.last_passthrough_config.output_devices.is_empty()
                    && (self
                        .active_passthrough_outputs
                        .iter()
                        .any(|active_out| !outs.iter().any(|o| o == active_out))
                        || self
                            .last_passthrough_config
                            .output_devices
                            .iter()
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty())
                            .any(|req_out| {
                                outs.iter().any(|o| o == req_out)
                                    && !self.active_passthrough_outputs.iter().any(|a| a == req_out)
                            })
                        || (!self.passthrough_active && !outs.is_empty()))
            });

            if input_needs_reconfig || explicit_outputs_need_reconfig {
                self.configure_passthrough(self.last_passthrough_config.clone(), event_tx);
            }
        }
    }

    fn refresh_devices(&mut self, event_tx: &EventNotifier, reconcile: bool) {
        let mut errors = Vec::new();
        let outs_res = self.backend.list_output_devices();
        let ins_res = self.backend.list_input_devices();

        let changed_outputs = if reconcile {
            outs_res
                .as_ref()
                .ok()
                .filter(|outs| self.known_output_devices.as_ref() != Some(*outs))
                .cloned()
        } else {
            None
        };
        let changed_inputs = if reconcile {
            ins_res
                .as_ref()
                .ok()
                .filter(|ins| self.known_input_devices.as_ref() != Some(*ins))
                .cloned()
        } else {
            None
        };

        if reconcile && (changed_outputs.is_some() || changed_inputs.is_some()) {
            self.reconcile_device_changes(
                changed_outputs.as_deref(),
                changed_inputs.as_deref(),
                event_tx,
            );
        }

        let devices = match outs_res {
            Ok(d) => {
                self.known_output_devices = Some(d.clone());
                d
            }
            Err(err) => {
                errors.push(err);
                Vec::new()
            }
        };
        let input_devices = match ins_res {
            Ok(d) => {
                self.known_input_devices = Some(d.clone());
                d
            }
            Err(err) => {
                errors.push(err);
                Vec::new()
            }
        };
        self.last_device_poll = Instant::now();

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

    fn poll_device_changes(&mut self, event_tx: &EventNotifier) {
        let outs_res = self.backend.list_output_devices();
        let ins_res = self.backend.list_input_devices();

        let changed_outputs = outs_res
            .as_ref()
            .ok()
            .filter(|outs| self.known_output_devices.as_ref() != Some(*outs))
            .cloned();
        let changed_inputs = ins_res
            .as_ref()
            .ok()
            .filter(|ins| self.known_input_devices.as_ref() != Some(*ins))
            .cloned();

        if changed_outputs.is_none() && changed_inputs.is_none() {
            return;
        }

        self.reconcile_device_changes(
            changed_outputs.as_deref(),
            changed_inputs.as_deref(),
            event_tx,
        );

        if let Some(outs) = changed_outputs {
            self.known_output_devices = Some(outs);
        }
        if let Some(ins) = changed_inputs {
            self.known_input_devices = Some(ins);
        }

        let _ = event_tx.send(AudioEvent::DevicesUpdated {
            devices: self.known_output_devices.clone().unwrap_or_default(),
            input_devices: self.known_input_devices.clone().unwrap_or_default(),
            active_device: self.active_device.clone(),
            active_devices: self.active_devices.clone(),
        });
    }

    fn handle_command(&mut self, cmd: AudioCommand, event_tx: &EventNotifier) -> bool {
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
                    keep_alive: self.last_output_request.keep_alive,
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
                self.refresh_devices(event_tx, true);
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

    fn poll_periodic(&mut self, event_tx: &EventNotifier) {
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
            let mut disabled = self.last_passthrough_config.clone();
            disabled.enabled = false;
            let _ = self.backend.configure_passthrough(&disabled);
            self.passthrough_active = false;
            self.active_passthrough_input = None;
            self.active_passthrough_outputs.clear();
            let _ = event_tx.send(AudioEvent::PassthroughStatusChanged {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: Some(err),
            });
        }

        if self.last_device_poll.elapsed() >= DEVICE_POLL_INTERVAL {
            self.last_device_poll = Instant::now();
            self.poll_device_changes(event_tx);
        }
    }
}

fn run_worker<B: AudioBackend>(
    backend: B,
    initial_audio: AudioRoutingConfig,
    cmd_rx: Receiver<AudioCommand>,
    event_tx: EventNotifier,
) {
    let mut state = AudioWorkerState::new(backend, &initial_audio);
    state.initialize(initial_audio, &event_tx);

    loop {
        let timeout = if state.needs_polling() {
            WORKER_POLL_INTERVAL
        } else {
            DEVICE_POLL_INTERVAL
        };
        match cmd_rx.recv_timeout(timeout) {
            Ok(cmd) => {
                if !state.handle_command(cmd, &event_tx) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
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
    wake: WakeCallbackSlot,
    worker: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn try_spawn(initial_audio: AudioRoutingConfig) -> Result<Self, String> {
        Self::try_spawn_with_backend(CpalRodioBackend::new, initial_audio)
    }

    pub fn try_spawn_with_backend<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_audio: AudioRoutingConfig,
    ) -> Result<Self, String>
    where
        B: AudioBackend,
    {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let wake: WakeCallbackSlot = Arc::new(Mutex::new(None));
        let notifier = EventNotifier {
            tx: event_tx,
            wake: Arc::clone(&wake),
        };

        let worker = thread::Builder::new()
            .name("soundboard-audio".to_string())
            .spawn(move || {
                let backend = backend_factory();
                run_worker(backend, initial_audio, cmd_rx, notifier);
            })
            .map_err(|err| format!("failed to spawn audio worker thread: {err}"))?;

        Ok(Self {
            cmd_tx,
            event_rx,
            wake,
            worker: Some(worker),
        })
    }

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
        let wake: WakeCallbackSlot = Arc::new(Mutex::new(None));
        let worker_notifier = EventNotifier {
            tx: event_tx.clone(),
            wake: Arc::clone(&wake),
        };

        match thread::Builder::new()
            .name("soundboard-audio".to_string())
            .spawn(move || {
                let backend = backend_factory();
                run_worker(backend, initial_audio, cmd_rx, worker_notifier);
            }) {
            Ok(worker) => Self {
                cmd_tx,
                event_rx,
                wake,
                worker: Some(worker),
            },
            Err(err) => {
                let _ = event_tx.send(AudioEvent::PlaybackError {
                    slot_id: None,
                    message: format!("failed to spawn audio worker thread: {err}"),
                });
                Self {
                    cmd_tx,
                    event_rx,
                    wake,
                    worker: None,
                }
            }
        }
    }

    pub fn set_wake_callback(&self, wake: impl Fn() + Send + Sync + 'static) {
        let mut guard = self.wake.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(Arc::new(wake));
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
