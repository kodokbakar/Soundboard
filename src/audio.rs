use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::HostTrait;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use crate::model::clamp_volume;

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(50);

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
    RefreshDevices,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEvent {
    DevicesUpdated {
        devices: Vec<String>,
        active_device: Option<String>,
    },
    OutputDeviceChanged {
        requested: Option<String>,
        active: Option<String>,
        fallback_reason: Option<String>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputOpenResult {
    pub active_device: Option<String>,
    pub fallback_reason: Option<String>,
    pub error: Option<String>,
}

pub trait AudioBackend {
    type Player: AudioPlayer;

    fn list_output_devices(&self) -> Result<Vec<String>, String>;
    fn open_output(&mut self, requested: Option<&str>) -> OutputOpenResult;
    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Self::Player, String>;
}

pub struct CpalRodioBackend {
    host: cpal::Host,
    sink: Option<MixerDeviceSink>,
}

impl CpalRodioBackend {
    pub fn new() -> Self {
        Self {
            host: cpal::default_host(),
            sink: None,
        }
    }

    fn open_device_sink(device: cpal::Device) -> Result<MixerDeviceSink, String> {
        let mut sink = DeviceSinkBuilder::from_device(device)
            .map_err(|err| err.to_string())?
            .open_stream()
            .map_err(|err| err.to_string())?;
        sink.log_on_drop(false);
        Ok(sink)
    }
}

impl Default for CpalRodioBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioBackend for CpalRodioBackend {
    type Player = Player;

    fn list_output_devices(&self) -> Result<Vec<String>, String> {
        let devices = self
            .host
            .output_devices()
            .map_err(|err| format!("failed to enumerate output devices: {err}"))?;
        Ok(devices.map(|device| device.to_string()).collect())
    }

    fn open_output(&mut self, requested: Option<&str>) -> OutputOpenResult {
        // Drop the previous sink before opening a new stream on the same or another device.
        self.sink = None;

        let requested = requested.map(str::trim).filter(|name| !name.is_empty());
        let mut fallback_reason = None;

        if let Some(req_name) = requested {
            match self.host.output_devices() {
                Ok(devices) => {
                    let matched = devices.into_iter().find(|d| d.to_string() == req_name);
                    match matched {
                        Some(device) => match Self::open_device_sink(device) {
                            Ok(sink) => {
                                self.sink = Some(sink);
                                return OutputOpenResult {
                                    active_device: Some(req_name.to_string()),
                                    fallback_reason: None,
                                    error: None,
                                };
                            }
                            Err(err) => {
                                fallback_reason = Some(format!(
                                    "failed to open requested output device '{req_name}': {err}; falling back to default"
                                ));
                            }
                        },
                        None => {
                            fallback_reason = Some(format!(
                                "requested output device '{req_name}' was not found; falling back to default"
                            ));
                        }
                    }
                }
                Err(err) => {
                    fallback_reason = Some(format!(
                        "failed to enumerate output devices while selecting '{req_name}': {err}; falling back to default"
                    ));
                }
            }
        }

        let mut last_error;

        if let Some(default_device) = self.host.default_output_device() {
            let default_name = default_device.to_string();
            match Self::open_device_sink(default_device) {
                Ok(sink) => {
                    self.sink = Some(sink);
                    return OutputOpenResult {
                        active_device: Some(default_name),
                        fallback_reason,
                        error: None,
                    };
                }
                Err(err) => {
                    last_error = Some(format!(
                        "failed to open default output device '{default_name}': {err}"
                    ));
                }
            }
        } else {
            last_error = Some("no default audio output device available".to_string());
        }

        if let Ok(devices) = self.host.output_devices() {
            for device in devices {
                let device_name = device.to_string();
                match Self::open_device_sink(device) {
                    Ok(sink) => {
                        self.sink = Some(sink);
                        return OutputOpenResult {
                            active_device: Some(device_name),
                            fallback_reason,
                            error: None,
                        };
                    }
                    Err(err) => {
                        last_error = Some(format!(
                            "failed to open output device '{device_name}': {err}"
                        ));
                    }
                }
            }
        }

        OutputOpenResult {
            active_device: None,
            fallback_reason,
            error: last_error.or_else(|| Some("no usable audio output device found".to_string())),
        }
    }

    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Self::Player, String> {
        let sink = self
            .sink
            .as_ref()
            .ok_or_else(|| "no active audio output device".to_string())?;
        let file = File::open(path)
            .map_err(|err| format!("failed to open audio file '{}': {err}", path.display()))?;
        let decoder = Decoder::try_from(file)
            .map_err(|err| format!("failed to decode audio file '{}': {err}", path.display()))?;

        let player = Player::connect_new(sink.mixer());
        player.set_volume(clamp_volume(volume));
        if looped {
            player.append(decoder.repeat_infinite());
        } else {
            player.append(decoder);
        }
        Ok(player)
    }
}

struct ActiveSlot<P: AudioPlayer> {
    player: P,
    volume: f32,
}

struct AudioWorkerState<B: AudioBackend> {
    backend: B,
    master_volume: f32,
    active_device: Option<String>,
    slots: HashMap<String, ActiveSlot<B::Player>>,
}

impl<B: AudioBackend> AudioWorkerState<B> {
    fn new(backend: B, master_volume: f32) -> Self {
        Self {
            backend,
            master_volume: clamp_volume(master_volume),
            active_device: None,
            slots: HashMap::new(),
        }
    }

    fn has_active_slots(&self) -> bool {
        !self.slots.is_empty()
    }

    fn initialize(&mut self, initial_device: Option<&str>, event_tx: &Sender<AudioEvent>) {
        self.select_output_device(initial_device.map(str::to_string), event_tx);
        self.refresh_devices(event_tx);
    }

    fn stop_all_slots(&mut self, event_tx: &Sender<AudioEvent>) {
        for (slot_id, slot) in self.slots.drain() {
            slot.player.stop();
            let _ = event_tx.send(AudioEvent::PlaybackStopped { slot_id });
        }
    }

    fn select_output_device(&mut self, requested: Option<String>, event_tx: &Sender<AudioEvent>) {
        self.stop_all_slots(event_tx);

        let result = self.backend.open_output(requested.as_deref());
        self.active_device = result.active_device.clone();

        let _ = event_tx.send(AudioEvent::OutputDeviceChanged {
            requested,
            active: result.active_device,
            fallback_reason: result.fallback_reason,
        });

        if let Some(message) = result.error {
            let _ = event_tx.send(AudioEvent::PlaybackError {
                slot_id: None,
                message,
            });
        }
    }

    fn refresh_devices(&self, event_tx: &Sender<AudioEvent>) {
        match self.backend.list_output_devices() {
            Ok(devices) => {
                let _ = event_tx.send(AudioEvent::DevicesUpdated {
                    devices,
                    active_device: self.active_device.clone(),
                });
            }
            Err(message) => {
                let _ = event_tx.send(AudioEvent::PlaybackError {
                    slot_id: None,
                    message,
                });
                let _ = event_tx.send(AudioEvent::DevicesUpdated {
                    devices: Vec::new(),
                    active_device: self.active_device.clone(),
                });
            }
        }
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
                    prev.player.stop();
                    let _ = event_tx.send(AudioEvent::PlaybackStopped {
                        slot_id: slot_id.clone(),
                    });
                }

                let slot_volume = clamp_volume(volume);
                let eff = effective_volume(self.master_volume, slot_volume);
                match self.backend.start_playback(&path, eff, looped) {
                    Ok(player) => {
                        self.slots.insert(
                            slot_id.clone(),
                            ActiveSlot {
                                player,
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
                    && !slot.player.is_paused()
                {
                    slot.player.pause();
                    let _ = event_tx.send(AudioEvent::PlaybackPaused { slot_id });
                }
            }
            AudioCommand::Resume { slot_id } => {
                if let Some(slot) = self.slots.get(&slot_id)
                    && slot.player.is_paused()
                {
                    slot.player.play();
                    let _ = event_tx.send(AudioEvent::PlaybackResumed { slot_id });
                }
            }
            AudioCommand::Stop { slot_id } => {
                if let Some(slot) = self.slots.remove(&slot_id) {
                    slot.player.stop();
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
                    slot.player
                        .set_volume(effective_volume(self.master_volume, slot.volume));
                }
            }
            AudioCommand::SetMasterVolume { volume } => {
                self.master_volume = clamp_volume(volume);
                for slot in self.slots.values() {
                    slot.player
                        .set_volume(effective_volume(self.master_volume, slot.volume));
                }
            }
            AudioCommand::SelectOutputDevice { device_name } => {
                self.select_output_device(device_name, event_tx);
            }
            AudioCommand::RefreshDevices => {
                self.refresh_devices(event_tx);
            }
            AudioCommand::Shutdown => {
                self.stop_all_slots(event_tx);
                return false;
            }
        }
        true
    }

    fn prune_finished(&mut self, event_tx: &Sender<AudioEvent>) {
        let finished: Vec<String> = self
            .slots
            .iter()
            .filter_map(|(slot_id, slot)| {
                if slot.player.empty() {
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
    }
}

fn run_worker<B: AudioBackend>(
    backend: B,
    initial_device: Option<String>,
    master_volume: f32,
    cmd_rx: Receiver<AudioCommand>,
    event_tx: Sender<AudioEvent>,
) {
    let mut state = AudioWorkerState::new(backend, master_volume);
    state.initialize(initial_device.as_deref(), &event_tx);

    loop {
        if state.has_active_slots() {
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

        state.prune_finished(&event_tx);
    }
}

pub struct AudioEngine {
    cmd_tx: Sender<AudioCommand>,
    event_rx: Receiver<AudioEvent>,
    worker: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn spawn(initial_device: Option<String>, master_volume: f32) -> Self {
        Self::spawn_with_backend(CpalRodioBackend::new, initial_device, master_volume)
    }

    pub fn spawn_with_backend<B>(
        backend_factory: impl FnOnce() -> B + Send + 'static,
        initial_device: Option<String>,
        master_volume: f32,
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
                run_worker(backend, initial_device, master_volume, cmd_rx, event_tx);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone)]
    struct FakePlayerState {
        volume: f32,
        paused: bool,
        stopped: bool,
        empty: bool,
        looped: bool,
        path: PathBuf,
    }

    #[derive(Debug, Clone)]
    struct FakePlayer {
        state: Arc<Mutex<FakePlayerState>>,
    }

    impl FakePlayer {
        fn new(path: PathBuf, volume: f32, looped: bool) -> Self {
            Self {
                state: Arc::new(Mutex::new(FakePlayerState {
                    volume,
                    paused: false,
                    stopped: false,
                    empty: false,
                    looped,
                    path,
                })),
            }
        }

        fn snapshot(&self) -> FakePlayerState {
            self.state.lock().unwrap().clone()
        }

        fn mark_finished(&self) {
            self.state.lock().unwrap().empty = true;
        }
    }

    impl AudioPlayer for FakePlayer {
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

    #[derive(Debug, Default, Clone)]
    struct FakeBackendControls {
        devices: Vec<String>,
        fail_list_devices: bool,
        fail_open_devices: Vec<String>,
        fail_paths: Vec<PathBuf>,
        open_calls: Vec<Option<String>>,
        created_players: Vec<(PathBuf, FakePlayer)>,
    }

    #[derive(Clone)]
    struct FakeBackend {
        controls: Arc<Mutex<FakeBackendControls>>,
        has_active_output: bool,
    }

    impl FakeBackend {
        fn new(devices: Vec<&str>) -> (Self, Arc<Mutex<FakeBackendControls>>) {
            let controls = Arc::new(Mutex::new(FakeBackendControls {
                devices: devices.into_iter().map(str::to_string).collect(),
                ..Default::default()
            }));
            (
                Self {
                    controls: Arc::clone(&controls),
                    has_active_output: false,
                },
                controls,
            )
        }
    }

    impl AudioBackend for FakeBackend {
        type Player = FakePlayer;

        fn list_output_devices(&self) -> Result<Vec<String>, String> {
            let guard = self.controls.lock().unwrap();
            if guard.fail_list_devices {
                Err("simulated device enumeration failure".to_string())
            } else {
                Ok(guard.devices.clone())
            }
        }

        fn open_output(&mut self, requested: Option<&str>) -> OutputOpenResult {
            let mut guard = self.controls.lock().unwrap();
            guard.open_calls.push(requested.map(str::to_string));

            let requested = requested.map(str::trim).filter(|s| !s.is_empty());
            let mut fallback_reason = None;

            if let Some(req) = requested {
                if let Some(idx) = find_matching_device_index(&guard.devices, req) {
                    let name = guard.devices[idx].clone();
                    if !guard.fail_open_devices.contains(&name) {
                        self.has_active_output = true;
                        return OutputOpenResult {
                            active_device: Some(name),
                            fallback_reason: None,
                            error: None,
                        };
                    }
                    fallback_reason = Some(format!(
                        "failed to open requested output device '{req}'; falling back to default"
                    ));
                } else {
                    fallback_reason = Some(format!(
                        "requested output device '{req}' not found; falling back to default"
                    ));
                }
            }

            if let Some(fallback) = guard
                .devices
                .iter()
                .find(|d| !guard.fail_open_devices.contains(d))
                .cloned()
            {
                self.has_active_output = true;
                return OutputOpenResult {
                    active_device: Some(fallback),
                    fallback_reason,
                    error: None,
                };
            }

            self.has_active_output = false;
            OutputOpenResult {
                active_device: None,
                fallback_reason,
                error: Some("no usable audio output device found".to_string()),
            }
        }

        fn start_playback(
            &self,
            path: &Path,
            volume: f32,
            looped: bool,
        ) -> Result<Self::Player, String> {
            if !self.has_active_output {
                return Err("no active audio output device".to_string());
            }

            let mut guard = self.controls.lock().unwrap();
            if guard.fail_paths.iter().any(|p| p == path) {
                return Err(format!("failed to decode audio file '{}'", path.display()));
            }

            let player = FakePlayer::new(path.to_path_buf(), volume, looped);
            guard
                .created_players
                .push((path.to_path_buf(), player.clone()));
            Ok(player)
        }
    }

    fn recv_until<F>(engine: &AudioEngine, mut predicate: F) -> Vec<AudioEvent>
    where
        F: FnMut(&AudioEvent) -> bool,
    {
        let mut events = Vec::new();
        for _ in 0..100 {
            while let Some(ev) = engine.try_recv_event() {
                let done = predicate(&ev);
                events.push(ev);
                if done {
                    return events;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for expected AudioEvent; received: {events:?}");
    }

    #[test]
    fn effective_volume_clamps_bounds_and_non_finite() {
        assert!((effective_volume(0.5, 0.5) - 0.25).abs() < f32::EPSILON);
        assert_eq!(effective_volume(-1.0, 0.8), 0.0);
        assert_eq!(effective_volume(1.5, 2.0), 1.0);
        assert_eq!(effective_volume(f32::NAN, 0.5), 0.5);
        assert_eq!(effective_volume(0.4, f32::INFINITY), 0.4);
        assert_eq!(effective_volume(f32::NEG_INFINITY, f32::NAN), 1.0);
    }

    #[test]
    fn find_matching_device_index_matches_exact_name() {
        let devices = vec![
            "Speakers".to_string(),
            "Headphones".to_string(),
            "Virtual Cable".to_string(),
        ];
        assert_eq!(find_matching_device_index(&devices, "Headphones"), Some(1));
        assert_eq!(find_matching_device_index(&devices, "headphones"), None);
        assert_eq!(find_matching_device_index(&devices, "Missing"), None);
    }

    #[test]
    fn startup_device_fallback_and_no_devices_error_without_panic() {
        // Case 1: missing requested device falls back to first available device.
        let (backend, _controls) = FakeBackend::new(vec!["Speakers", "Headphones"]);
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            Some("Missing Device".to_string()),
            0.8,
        );
        let events = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(matches!(
            &events[0],
            AudioEvent::OutputDeviceChanged {
                requested: Some(req),
                active: Some(act),
                fallback_reason: Some(_),
            } if req == "Missing Device" && act == "Speakers"
        ));
        assert!(matches!(
            &events[1],
            AudioEvent::DevicesUpdated {
                devices,
                active_device: Some(act),
            } if devices == &vec!["Speakers".to_string(), "Headphones".to_string()] && act == "Speakers"
        ));
        drop(engine);

        // Case 2: no usable devices emits PlaybackError and Play fails cleanly.
        let (empty_backend, _) = FakeBackend::new(vec![]);
        let engine = AudioEngine::spawn_with_backend(move || empty_backend, None, 1.0);
        let events = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(
            events
                .iter()
                .any(|ev| matches!(ev, AudioEvent::OutputDeviceChanged { active: None, .. }))
        );
        assert!(
            events
                .iter()
                .any(|ev| matches!(ev, AudioEvent::PlaybackError { slot_id: None, .. }))
        );

        engine
            .send(AudioCommand::Play {
                slot_id: "s1".to_string(),
                path: PathBuf::from("horn.wav"),
                volume: 1.0,
                looped: false,
            })
            .unwrap();
        let play_events = recv_until(&engine, |ev| {
            matches!(
                ev,
                AudioEvent::PlaybackError {
                    slot_id: Some(_),
                    ..
                }
            )
        });
        assert!(matches!(
            play_events.last(),
            Some(AudioEvent::PlaybackError {
                slot_id: Some(id),
                ..
            }) if id == "s1"
        ));
    }

    #[test]
    fn playback_lifecycle_volumes_replay_and_natural_completion() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers"]);
        let engine =
            AudioEngine::spawn_with_backend(move || backend, Some("Speakers".to_string()), 0.5);
        let _ = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        // Play slot s1
        engine
            .send(AudioCommand::Play {
                slot_id: "s1".to_string(),
                path: PathBuf::from("a.wav"),
                volume: 0.8,
                looped: false,
            })
            .unwrap();
        let evs = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
        );
        assert!(evs.contains(&AudioEvent::PlaybackStarted {
            slot_id: "s1".to_string(),
            looped: false,
        }));

        let first_player = controls.lock().unwrap().created_players[0].1.clone();
        assert!((first_player.snapshot().volume - 0.4).abs() < f32::EPSILON);
        assert!(!first_player.snapshot().looped);

        // Pause & Resume
        engine
            .send(AudioCommand::Pause {
                slot_id: "s1".to_string(),
            })
            .unwrap();
        let _ = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackPaused { slot_id } if slot_id == "s1"),
        );
        assert!(first_player.is_paused());

        engine
            .send(AudioCommand::Resume {
                slot_id: "s1".to_string(),
            })
            .unwrap();
        let _ = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackResumed { slot_id } if slot_id == "s1"),
        );
        assert!(!first_player.is_paused());

        // SetSlotVolume & SetMasterVolume live updates
        engine
            .send(AudioCommand::SetSlotVolume {
                slot_id: "s1".to_string(),
                volume: 0.5,
            })
            .unwrap();
        engine
            .send(AudioCommand::SetMasterVolume { volume: 1.0 })
            .unwrap();
        // Send a RefreshDevices as a barrier to ensure previous commands were processed.
        engine.send(AudioCommand::RefreshDevices).unwrap();
        let _ = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!((first_player.snapshot().volume - 0.5).abs() < f32::EPSILON);

        // Replaying s1 stops the previous player before starting the new one.
        engine
            .send(AudioCommand::Play {
                slot_id: "s1".to_string(),
                path: PathBuf::from("b.wav"),
                volume: 0.6,
                looped: false,
            })
            .unwrap();
        let replay_evs = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
        );
        assert!(replay_evs.contains(&AudioEvent::PlaybackStopped {
            slot_id: "s1".to_string(),
        }));
        assert!(first_player.snapshot().stopped);

        let second_player = controls.lock().unwrap().created_players[1].1.clone();
        assert_eq!(second_player.snapshot().path, PathBuf::from("b.wav"));

        // Natural completion via empty() polling
        second_player.mark_finished();
        let finish_evs = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "s1"),
        );
        assert_eq!(
            finish_evs,
            vec![AudioEvent::PlaybackStopped {
                slot_id: "s1".to_string(),
            }]
        );
    }

    #[test]
    fn silence_all_select_device_and_corrupt_file_error() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers", "Headphones"]);
        controls
            .lock()
            .unwrap()
            .fail_paths
            .push(PathBuf::from("corrupt.wav"));

        let engine =
            AudioEngine::spawn_with_backend(move || backend, Some("Speakers".to_string()), 1.0);
        let _ = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        // Corrupt/missing file emits PlaybackError without crashing worker.
        engine
            .send(AudioCommand::Play {
                slot_id: "bad".to_string(),
                path: PathBuf::from("corrupt.wav"),
                volume: 1.0,
                looped: false,
            })
            .unwrap();
        let _ = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackError { slot_id: Some(id), .. } if id == "bad"),
        );

        // Start two slots, then SilenceAll
        engine
            .send(AudioCommand::Play {
                slot_id: "s1".to_string(),
                path: PathBuf::from("one.wav"),
                volume: 1.0,
                looped: true,
            })
            .unwrap();
        engine
            .send(AudioCommand::Play {
                slot_id: "s2".to_string(),
                path: PathBuf::from("two.wav"),
                volume: 1.0,
                looped: false,
            })
            .unwrap();
        let _ = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s2"),
        );

        engine.send(AudioCommand::SilenceAll).unwrap();
        let mut stopped = Vec::new();
        for _ in 0..100 {
            while let Some(ev) = engine.try_recv_event() {
                if let AudioEvent::PlaybackStopped { slot_id } = ev {
                    stopped.push(slot_id);
                }
            }
            if stopped.len() == 2 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        stopped.sort();
        assert_eq!(stopped, vec!["s1".to_string(), "s2".to_string()]);

        // Start s3 then SelectOutputDevice stops s3 before switching device.
        engine
            .send(AudioCommand::Play {
                slot_id: "s3".to_string(),
                path: PathBuf::from("three.wav"),
                volume: 1.0,
                looped: true,
            })
            .unwrap();
        let _ = recv_until(
            &engine,
            |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s3"),
        );

        engine
            .send(AudioCommand::SelectOutputDevice {
                device_name: Some("Headphones".to_string()),
            })
            .unwrap();
        let switch_evs = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::OutputDeviceChanged { .. })
        });
        assert!(switch_evs.contains(&AudioEvent::PlaybackStopped {
            slot_id: "s3".to_string(),
        }));
        assert!(switch_evs.contains(&AudioEvent::OutputDeviceChanged {
            requested: Some("Headphones".to_string()),
            active: Some("Headphones".to_string()),
            fallback_reason: None,
        }));
    }
}
