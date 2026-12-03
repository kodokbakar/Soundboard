use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::model::{AudioRoutingConfig, InputPassthroughConfig, clamp_volume};

use super::backend::CpalRodioBackend;
use super::protocol::{
    AudioBackend, AudioCommand, AudioEvent, AudioPlayer, OutputConfigRequest, effective_volume,
};
#[cfg(target_os = "windows")]
use super::windows_notify::DeviceWatcher;

const LEGACY_AUDIO_POLL_INTERVAL: Duration = Duration::from_millis(50);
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

pub(super) enum WorkerMessage {
    Command(AudioCommand),
    OutputStreamError,
    PlaybackSourceFinished { slot_id: Arc<str>, generation: u64 },
    PassthroughError,
}

struct ActiveSlot<P: AudioPlayer> {
    players: Vec<P>,
    volume: f32,
    completion_generation: Option<u64>,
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
    os_notifications_active: bool,
    os_notify_pending: Arc<AtomicBool>,
    slots: HashMap<String, ActiveSlot<B::Player>>,
    output_streams_active: bool,
    output_pause_deadline: Option<Instant>,
    worker_tx: Sender<WorkerMessage>,
    next_playback_generation: u64,
    passthrough_error_notifies: bool,
}

impl<B: AudioBackend> AudioWorkerState<B> {
    fn new(
        backend: B,
        initial_audio: &AudioRoutingConfig,
        os_notifications_active: bool,
        os_notify_pending: Arc<AtomicBool>,
        worker_tx: Sender<WorkerMessage>,
        passthrough_error_notifies: bool,
    ) -> Self {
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
            os_notifications_active,
            os_notify_pending,
            slots: HashMap::new(),
            output_streams_active: false,
            output_pause_deadline: None,
            worker_tx,
            next_playback_generation: 0,
            passthrough_error_notifies,
        }
    }

    fn needs_legacy_audio_poll(&self) -> bool {
        (self.passthrough_active && !self.passthrough_error_notifies)
            || self
                .slots
                .values()
                .any(|slot| slot.completion_generation.is_none())
    }

    fn mark_outputs_used(&mut self) {
        // Even a partial start may leave routes that will need to be suspended.
        self.output_streams_active = true;
        self.output_pause_deadline = None;
    }

    fn activate_outputs(&mut self) -> Result<(), String> {
        self.mark_outputs_used();
        self.backend.set_output_streams_active(true)
    }

    fn pause_idle_outputs(&mut self, event_tx: &EventNotifier) {
        if !self.output_streams_active
            || self.last_output_request.keep_alive
            || !self.slots.is_empty()
        {
            return;
        }
        let now = Instant::now();
        let deadline = self
            .output_pause_deadline
            .get_or_insert_with(|| now + self.backend.output_drain_time());
        if now < *deadline {
            return;
        }

        // A platform that cannot pause may keep its stream running. Do not keep
        // waking an idle worker to retry indefinitely.
        self.output_pause_deadline = None;
        self.output_streams_active = false;
        if let Err(message) = self.backend.set_output_streams_active(false) {
            let _ = event_tx.send(AudioEvent::PlaybackError {
                slot_id: None,
                message,
            });
        }
    }

    fn receive_timeout(&self) -> Option<Duration> {
        let legacy_poll = self
            .needs_legacy_audio_poll()
            .then_some(LEGACY_AUDIO_POLL_INTERVAL);
        let device_poll = (!self.os_notifications_active)
            .then(|| DEVICE_POLL_INTERVAL.saturating_sub(self.last_device_poll.elapsed()));
        legacy_poll
            .into_iter()
            .chain(device_poll)
            .chain(
                self.output_pause_deadline
                    .map(|deadline| deadline.saturating_duration_since(Instant::now())),
            )
            .min()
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
        // configure_outputs already configures passthrough when enabled.
        if !initial_audio.passthrough.enabled {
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
        self.output_streams_active = request.keep_alive && !self.active_devices.is_empty();
        self.output_pause_deadline = None;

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
        if config.enabled || self.passthrough_active {
            self.mark_outputs_used();
        }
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
    ) -> bool {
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

        if !outputs_reconfigured
            && self
                .last_output_request
                .primary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none()
            && let Some(default_name) = self.backend.default_output_device_name()
            && self.active_device.as_deref() != Some(default_name.as_str())
        {
            self.configure_outputs(self.last_output_request.clone(), event_tx);
            outputs_reconfigured = true;
        }

        let mut passthrough_reconfigured = false;
        if self.last_passthrough_config.enabled && !outputs_reconfigured {
            let input_list_needs_reconfig = changed_inputs.is_some_and(|ins| {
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

            let default_input_changed = self
                .last_passthrough_config
                .input_device
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none()
                && self
                    .backend
                    .default_input_device_name()
                    .is_some_and(|default_in| {
                        self.active_passthrough_input.as_deref() != Some(default_in.as_str())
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

            if input_list_needs_reconfig || default_input_changed || explicit_outputs_need_reconfig
            {
                self.configure_passthrough(self.last_passthrough_config.clone(), event_tx);
                passthrough_reconfigured = true;
            }
        }

        outputs_reconfigured || passthrough_reconfigured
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

        let reconfigured = self.reconcile_device_changes(
            changed_outputs.as_deref(),
            changed_inputs.as_deref(),
            event_tx,
        );

        if changed_outputs.is_none() && changed_inputs.is_none() && !reconfigured {
            return;
        }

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
                let generation = self.next_playback_generation;
                self.next_playback_generation = generation.wrapping_add(1);
                let completion_tx = self.worker_tx.clone();
                let completion_slot_id: Arc<str> = Arc::from(slot_id.as_str());
                let completion = Arc::new(move || {
                    let _ = completion_tx.send(WorkerMessage::PlaybackSourceFinished {
                        slot_id: Arc::clone(&completion_slot_id),
                        generation,
                    });
                });
                match self.activate_outputs().and_then(|()| {
                    self.backend
                        .start_playback_with_completion(&path, eff, looped, completion)
                }) {
                    Ok((players, notifies)) => {
                        if players.is_empty() {
                            let _ = event_tx.send(AudioEvent::PlaybackStarted {
                                slot_id: slot_id.clone(),
                                looped,
                            });
                            let _ = event_tx.send(AudioEvent::PlaybackStopped { slot_id });
                        } else {
                            self.slots.insert(
                                slot_id.clone(),
                                ActiveSlot {
                                    players,
                                    volume: slot_volume,
                                    completion_generation: notifies.then_some(generation),
                                },
                            );
                            let _ = event_tx.send(AudioEvent::PlaybackStarted { slot_id, looped });
                        }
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
            AudioCommand::OsDeviceChanged => {
                self.os_notify_pending.store(false, Ordering::Release);
                self.poll_device_changes(event_tx);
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

    fn handle_message(&mut self, message: WorkerMessage, event_tx: &EventNotifier) -> bool {
        match message {
            WorkerMessage::Command(cmd) => self.handle_command(cmd, event_tx),
            WorkerMessage::OutputStreamError => {
                self.handle_output_stream_errors(event_tx);
                true
            }
            WorkerMessage::PlaybackSourceFinished {
                slot_id,
                generation,
            } => {
                if self.slots.get(slot_id.as_ref()).is_some_and(|slot| {
                    slot.completion_generation == Some(generation)
                        && slot.players.iter().all(|player| player.empty())
                }) {
                    self.slots.remove(slot_id.as_ref());
                    let _ = event_tx.send(AudioEvent::PlaybackStopped {
                        slot_id: slot_id.to_string(),
                    });
                }
                true
            }
            WorkerMessage::PassthroughError => {
                self.handle_passthrough_error(event_tx);
                true
            }
        }
    }

    fn handle_output_stream_errors(&mut self, event_tx: &EventNotifier) {
        for (device, message) in self.backend.take_output_stream_errors() {
            if self.active_passthrough_outputs.contains(&device) {
                self.stop_failed_passthrough(message.clone(), event_tx);
            }
            if self.active_devices.contains(&device) {
                // Each slot has one player per playback output. A lost sink
                // invalidates that playback, including any paused players.
                self.stop_all_slots(event_tx);
                let _ = event_tx.send(AudioEvent::PlaybackError {
                    slot_id: None,
                    message,
                });
            }
        }
    }

    fn stop_failed_passthrough(&mut self, error: String, event_tx: &EventNotifier) {
        let mut disabled = self.last_passthrough_config.clone();
        disabled.enabled = false;
        let _ = self.backend.configure_passthrough(&disabled);
        self.mark_outputs_used();
        self.passthrough_active = false;
        self.active_passthrough_input = None;
        self.active_passthrough_outputs.clear();
        let _ = event_tx.send(AudioEvent::PassthroughStatusChanged {
            active: false,
            active_input_device: None,
            active_output_devices: Vec::new(),
            warnings: Vec::new(),
            error: Some(error),
        });
    }

    fn handle_passthrough_error(&mut self, event_tx: &EventNotifier) {
        if self.passthrough_active
            && let Some(err) = self.backend.take_passthrough_async_error()
        {
            self.stop_failed_passthrough(err, event_tx);
        }
    }

    fn poll_fallbacks(&mut self, event_tx: &EventNotifier) {
        self.slots.retain(|slot_id, slot| {
            if slot.completion_generation.is_none() && slot.players.iter().all(|p| p.empty()) {
                let _ = event_tx.send(AudioEvent::PlaybackStopped {
                    slot_id: slot_id.clone(),
                });
                false
            } else {
                true
            }
        });

        if !self.passthrough_error_notifies {
            self.handle_passthrough_error(event_tx);
        }

        if !self.os_notifications_active && self.last_device_poll.elapsed() >= DEVICE_POLL_INTERVAL
        {
            self.last_device_poll = Instant::now();
            self.poll_device_changes(event_tx);
        }
    }
}

fn run_worker<B: AudioBackend>(
    backend_factory: impl FnOnce() -> B,
    initial_audio: AudioRoutingConfig,
    worker_tx: Sender<WorkerMessage>,
    cmd_rx: Receiver<WorkerMessage>,
    event_tx: EventNotifier,
    use_os_notifications: bool,
) {
    let os_notify_pending = Arc::new(AtomicBool::new(false));
    #[cfg(target_os = "windows")]
    let _watcher = if use_os_notifications {
        DeviceWatcher::new(worker_tx.clone(), Arc::clone(&os_notify_pending)).ok()
    } else {
        None
    };
    #[cfg(target_os = "windows")]
    let os_notifications_active = _watcher.is_some();
    #[cfg(not(target_os = "windows"))]
    let os_notifications_active = {
        let _ = use_os_notifications;
        false
    };

    let mut backend = backend_factory();
    let output_error_tx = worker_tx.clone();
    backend.set_output_error_waker(Arc::new(move || {
        let _ = output_error_tx.send(WorkerMessage::OutputStreamError);
    }));
    let passthrough_error_tx = worker_tx.clone();
    let passthrough_error_notifies = backend.set_passthrough_error_waker(Arc::new(move || {
        let _ = passthrough_error_tx.send(WorkerMessage::PassthroughError);
    }));
    let mut state = AudioWorkerState::new(
        backend,
        &initial_audio,
        os_notifications_active,
        os_notify_pending,
        worker_tx,
        passthrough_error_notifies,
    );
    state.initialize(initial_audio, &event_tx);

    state.pause_idle_outputs(&event_tx);

    loop {
        let next_command = if let Some(timeout) = state.receive_timeout() {
            match cmd_rx.recv_timeout(timeout) {
                Ok(cmd) => Some(cmd),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            }
        };
        if let Some(cmd) = next_command
            && !state.handle_message(cmd, &event_tx)
        {
            break;
        }

        while let Ok(cmd) = cmd_rx.try_recv() {
            if !state.handle_message(cmd, &event_tx) {
                return;
            }
        }

        state.poll_fallbacks(&event_tx);
        state.pause_idle_outputs(&event_tx);
    }
}

pub struct AudioEngine {
    cmd_tx: Sender<WorkerMessage>,
    event_rx: Receiver<AudioEvent>,
    wake: WakeCallbackSlot,
    worker: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn try_spawn(initial_audio: AudioRoutingConfig) -> Result<Self, String> {
        Self::try_spawn_with_backend_inner(CpalRodioBackend::new, initial_audio, true)
    }

    pub fn try_spawn_with_backend<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_audio: AudioRoutingConfig,
    ) -> Result<Self, String>
    where
        B: AudioBackend,
    {
        Self::try_spawn_with_backend_inner(backend_factory, initial_audio, false)
    }

    fn try_spawn_with_backend_inner<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_audio: AudioRoutingConfig,
        use_os_notifications: bool,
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
        let worker_tx = cmd_tx.clone();

        let worker = thread::Builder::new()
            .name("soundboard-audio".to_string())
            .spawn(move || {
                run_worker(
                    backend_factory,
                    initial_audio,
                    worker_tx,
                    cmd_rx,
                    notifier,
                    use_os_notifications,
                );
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
        Self::spawn_with_backend_inner(CpalRodioBackend::new, initial_audio, true)
    }

    pub fn spawn_with_backend<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_audio: AudioRoutingConfig,
    ) -> Self
    where
        B: AudioBackend,
    {
        Self::spawn_with_backend_inner(backend_factory, initial_audio, false)
    }

    #[cfg(test)]
    pub(crate) fn spawn_with_backend_os_notify_for_test<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_audio: AudioRoutingConfig,
    ) -> Self
    where
        B: AudioBackend,
    {
        Self::spawn_with_backend_inner(backend_factory, initial_audio, true)
    }

    fn spawn_with_backend_inner<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_audio: AudioRoutingConfig,
        use_os_notifications: bool,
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
        let worker_tx = cmd_tx.clone();

        match thread::Builder::new()
            .name("soundboard-audio".to_string())
            .spawn(move || {
                run_worker(
                    backend_factory,
                    initial_audio,
                    worker_tx,
                    cmd_rx,
                    worker_notifier,
                    use_os_notifications,
                );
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
            .send(WorkerMessage::Command(cmd))
            .map_err(|err| format!("audio worker channel closed: {err}"))
    }

    pub fn try_recv_event(&self) -> Option<AudioEvent> {
        self.event_rx.try_recv().ok()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self
            .cmd_tx
            .send(WorkerMessage::Command(AudioCommand::Shutdown));
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
