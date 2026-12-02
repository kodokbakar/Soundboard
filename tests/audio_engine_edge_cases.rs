use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use soundboard_kb::audio::{
    AudioBackend, AudioCommand, AudioEngine, AudioEvent, AudioPlayer, CpalRodioBackend,
    OutputConfigRequest, OutputOpenResult, PassthroughOpenResult, find_matching_device_index,
};
use soundboard_kb::model::{AudioRoutingConfig, InputPassthroughConfig, clamp_volume};

#[derive(Debug, Clone)]
struct MockPlayerState {
    volume: f32,
    paused: bool,
    stopped: bool,
    empty: bool,
    looped: bool,
}

#[derive(Debug, Clone)]
struct MockPlayer {
    state: Arc<Mutex<MockPlayerState>>,
}

impl MockPlayer {
    fn new(volume: f32, looped: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(MockPlayerState {
                volume,
                paused: false,
                stopped: false,
                empty: false,
                looped,
            })),
        }
    }

    fn snapshot(&self) -> MockPlayerState {
        self.state.lock().unwrap().clone()
    }
}

impl AudioPlayer for MockPlayer {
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

#[derive(Debug, Default)]
struct MockControls {
    devices: Vec<String>,
    input_devices: Vec<String>,
    fail_list_devices: bool,
    fail_open_devices: Vec<String>,
    players: Vec<(String, MockPlayer)>,
    passthrough_active: bool,
    passthrough_muted: bool,
    passthrough_volume: f32,
    passthrough_configure_calls: Vec<InputPassthroughConfig>,
    passthrough_async_error: Option<String>,
    open_output_requests: Vec<OutputConfigRequest>,
}

#[derive(Clone)]
struct MockBackend {
    controls: Arc<Mutex<MockControls>>,
    active_outputs: Vec<String>,
}

impl MockBackend {
    fn new(devices: Vec<&str>) -> (Self, Arc<Mutex<MockControls>>) {
        let controls = Arc::new(Mutex::new(MockControls {
            devices: devices.into_iter().map(str::to_string).collect(),
            input_devices: vec!["Default Mic".to_string()],
            passthrough_volume: 1.0,
            ..Default::default()
        }));
        (
            Self {
                controls: Arc::clone(&controls),
                active_outputs: Vec::new(),
            },
            controls,
        )
    }
}

impl AudioBackend for MockBackend {
    type Player = MockPlayer;

    fn list_output_devices(&self) -> Result<Vec<String>, String> {
        let guard = self.controls.lock().unwrap();
        if guard.fail_list_devices {
            Err("enumeration failed".to_string())
        } else {
            Ok(guard.devices.clone())
        }
    }

    fn list_input_devices(&self) -> Result<Vec<String>, String> {
        let guard = self.controls.lock().unwrap();
        if guard.fail_list_devices {
            Err("input enumeration failed".to_string())
        } else {
            Ok(guard.input_devices.clone())
        }
    }

    fn open_outputs(&mut self, request: &OutputConfigRequest) -> OutputOpenResult {
        let mut guard = self.controls.lock().unwrap();
        guard.open_output_requests.push(request.clone());
        self.active_outputs.clear();

        let requested = request
            .primary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let mut warnings = Vec::new();
        let mut primary_active = None;

        if let Some(req) = requested {
            if let Some(idx) = find_matching_device_index(&guard.devices, req) {
                let name = guard.devices[idx].clone();
                if !guard.fail_open_devices.contains(&name) {
                    primary_active = Some(name);
                } else {
                    warnings.push(format!("failed to open '{req}'; falling back"));
                }
            } else {
                warnings.push(format!("'{req}' not found; falling back"));
            }
        }

        if primary_active.is_none() {
            primary_active = guard
                .devices
                .iter()
                .find(|d| !guard.fail_open_devices.contains(d))
                .cloned();
        }

        let Some(primary_name) = primary_active else {
            return OutputOpenResult {
                active_devices: Vec::new(),
                primary_active: None,
                warnings,
                error: Some("no usable output device".to_string()),
            };
        };

        self.active_outputs.push(primary_name.clone());
        for extra in &request.extras {
            let trimmed = extra.trim();
            if trimmed.is_empty() || self.active_outputs.iter().any(|d| d == trimmed) {
                continue;
            }
            if find_matching_device_index(&guard.devices, trimmed).is_some()
                && !guard.fail_open_devices.contains(&trimmed.to_string())
            {
                self.active_outputs.push(trimmed.to_string());
            } else {
                warnings.push(format!("extra output '{trimmed}' skipped"));
            }
        }

        OutputOpenResult {
            active_devices: self.active_outputs.clone(),
            primary_active: Some(primary_name),
            warnings,
            error: None,
        }
    }

    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Vec<Self::Player>, String> {
        if self.active_outputs.is_empty() {
            return Err("no active output".to_string());
        }
        let mut guard = self.controls.lock().unwrap();
        let mut players = Vec::with_capacity(self.active_outputs.len());
        for _ in &self.active_outputs {
            let player = MockPlayer::new(volume, looped);
            guard
                .players
                .push((path.to_string_lossy().into_owned(), player.clone()));
            players.push(player);
        }
        Ok(players)
    }

    fn configure_passthrough(&mut self, config: &InputPassthroughConfig) -> PassthroughOpenResult {
        let mut guard = self.controls.lock().unwrap();
        guard.passthrough_configure_calls.push(config.clone());
        guard.passthrough_muted = config.muted;
        guard.passthrough_volume = clamp_volume(config.volume);
        if !config.enabled {
            guard.passthrough_active = false;
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: None,
            };
        }
        let targets = if config.output_devices.is_empty() {
            self.active_outputs.clone()
        } else {
            config.output_devices.clone()
        };
        if targets.is_empty() {
            guard.passthrough_active = false;
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: Some("no usable output device available for passthrough".to_string()),
            };
        }
        let input = config
            .input_device
            .as_deref()
            .and_then(|req| {
                guard
                    .input_devices
                    .iter()
                    .find(|d| d.as_str() == req)
                    .cloned()
            })
            .or_else(|| guard.input_devices.first().cloned());
        if input.is_none() {
            guard.passthrough_active = false;
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: Some("no usable audio input device available".to_string()),
            };
        }
        guard.passthrough_active = true;
        PassthroughOpenResult {
            active: true,
            active_input_device: input,
            active_output_devices: targets,
            warnings: Vec::new(),
            error: None,
        }
    }

    fn update_passthrough_controls(&mut self, muted: bool, volume: f32) {
        let mut guard = self.controls.lock().unwrap();
        guard.passthrough_muted = muted;
        guard.passthrough_volume = clamp_volume(volume);
    }

    fn take_passthrough_async_error(&mut self) -> Option<String> {
        self.controls.lock().unwrap().passthrough_async_error.take()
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
fn manual_stop_does_not_double_emit_and_unknown_slot_commands_are_noops() {
    let (backend, _) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            master_volume: 1.0,
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    // Commands targeting non-existent slots must be silent no-ops.
    engine
        .send(AudioCommand::Pause {
            slot_id: "missing".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::Resume {
            slot_id: "missing".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::Stop {
            slot_id: "missing".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::SetSlotVolume {
            slot_id: "missing".to_string(),
            volume: 0.5,
        })
        .unwrap();

    // Start slot, pause twice (only one PlaybackPaused), resume when playing (ignored after first).
    engine
        .send(AudioCommand::Play {
            slot_id: "s1".to_string(),
            path: PathBuf::from("clip.wav"),
            volume: 0.8,
            looped: false,
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
    );

    engine
        .send(AudioCommand::Pause {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::Pause {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::Resume {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::Resume {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::Stop {
            slot_id: "s1".to_string(),
        })
        .unwrap();

    // Wait past poll interval, then use RefreshDevices as a synchronization barrier.
    thread::sleep(Duration::from_millis(80));
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    let paused_count = evs
        .iter()
        .filter(|ev| matches!(ev, AudioEvent::PlaybackPaused { slot_id } if slot_id == "s1"))
        .count();
    let resumed_count = evs
        .iter()
        .filter(|ev| matches!(ev, AudioEvent::PlaybackResumed { slot_id } if slot_id == "s1"))
        .count();
    let stopped_count = evs
        .iter()
        .filter(|ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "s1"))
        .count();

    assert_eq!(paused_count, 1);
    assert_eq!(resumed_count, 1);
    assert_eq!(stopped_count, 1);
    assert!(
        !evs.iter()
            .any(|ev| matches!(ev, AudioEvent::PlaybackError { .. }))
    );
}

#[test]
fn looped_playback_propagates_flag_and_persists_until_stopped() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            master_volume: 1.0,
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    engine
        .send(AudioCommand::Play {
            slot_id: "loop1".to_string(),
            path: PathBuf::from("loop.wav"),
            volume: 0.7,
            looped: true,
        })
        .unwrap();
    let evs = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "loop1"),
    );
    assert!(evs.contains(&AudioEvent::PlaybackStarted {
        slot_id: "loop1".to_string(),
        looped: true,
    }));

    let player = controls.lock().unwrap().players[0].1.clone();
    assert!(player.snapshot().looped);

    // Confirm it does not auto-stop across worker poll intervals.
    thread::sleep(Duration::from_millis(80));
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let poll_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(
        !poll_evs
            .iter()
            .any(|ev| matches!(ev, AudioEvent::PlaybackStopped { .. }))
    );

    engine
        .send(AudioCommand::Stop {
            slot_id: "loop1".to_string(),
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "loop1"),
    );
    assert!(player.snapshot().stopped);
}

#[test]
fn select_output_device_falls_back_when_open_fails_and_handles_all_failing() {
    let (backend, controls) = MockBackend::new(vec!["Fallback", "Broken"]);
    controls
        .lock()
        .unwrap()
        .fail_open_devices
        .push("Broken".to_string());

    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Fallback".to_string()),
            master_volume: 1.0,
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    // Selecting a device that fails to open falls back to working device with reason.
    engine
        .send(AudioCommand::SelectOutputDevice {
            device_name: Some("Broken".to_string()),
        })
        .unwrap();
    let evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::OutputDeviceChanged { .. })
    });
    assert!(matches!(
        evs.last(),
        Some(AudioEvent::OutputDeviceChanged {
            requested: Some(req),
            active: Some(act),
            fallback_reason: Some(_),
            ..
        }) if req == "Broken" && act == "Fallback"
    ));

    // If all devices fail to open, active becomes None and PlaybackError is emitted.
    controls
        .lock()
        .unwrap()
        .fail_open_devices
        .push("Fallback".to_string());
    engine
        .send(AudioCommand::SelectOutputDevice { device_name: None })
        .unwrap();
    let evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::PlaybackError { slot_id: None, .. })
    });
    assert!(
        evs.iter()
            .any(|ev| matches!(ev, AudioEvent::OutputDeviceChanged { active: None, .. }))
    );
}

#[test]
fn refresh_devices_error_emits_playback_error_and_empty_device_list() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            master_volume: 1.0,
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    controls.lock().unwrap().fail_list_devices = true;
    engine.send(AudioCommand::RefreshDevices).unwrap();

    let evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(
        evs.iter()
            .any(|ev| matches!(ev, AudioEvent::PlaybackError { slot_id: None, .. }))
    );
    assert!(evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::DevicesUpdated {
            devices,
            active_device: Some(active),
            ..
        } if devices.is_empty() && active == "Speakers"
    )));
}

#[test]
fn set_master_volume_updates_multiple_active_slots_and_clamps() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            master_volume: 0.5,
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    engine
        .send(AudioCommand::Play {
            slot_id: "a".to_string(),
            path: PathBuf::from("a.wav"),
            volume: 0.8,
            looped: false,
        })
        .unwrap();
    engine
        .send(AudioCommand::Play {
            slot_id: "b".to_string(),
            path: PathBuf::from("b.wav"),
            volume: 0.4,
            looped: false,
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "b"),
    );

    engine
        .send(AudioCommand::SetMasterVolume { volume: 1.5 })
        .unwrap();
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    {
        let guard = controls.lock().unwrap();
        assert!((guard.players[0].1.snapshot().volume - 0.8).abs() < f32::EPSILON);
        assert!((guard.players[1].1.snapshot().volume - 0.4).abs() < f32::EPSILON);
    }

    engine
        .send(AudioCommand::SetMasterVolume { volume: 0.25 })
        .unwrap();
    engine
        .send(AudioCommand::SetSlotVolume {
            slot_id: "a".to_string(),
            volume: -0.5,
        })
        .unwrap();
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    let guard = controls.lock().unwrap();
    assert!((guard.players[0].1.snapshot().volume - 0.0).abs() < f32::EPSILON);
    assert!((guard.players[1].1.snapshot().volume - 0.1).abs() < f32::EPSILON);
}

#[test]
fn drop_stops_active_slots_and_joins_worker_cleanly() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            master_volume: 1.0,
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    engine
        .send(AudioCommand::Play {
            slot_id: "s1".to_string(),
            path: PathBuf::from("a.wav"),
            volume: 1.0,
            looped: true,
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
    );

    let player = controls.lock().unwrap().players[0].1.clone();
    assert!(!player.snapshot().stopped);

    drop(engine);
    assert!(player.snapshot().stopped);
}

#[test]
fn cpal_backend_start_playback_without_sink_returns_error() {
    let backend = CpalRodioBackend::new();
    let err = backend
        .start_playback(Path::new("nonexistent.wav"), 1.0, false)
        .err()
        .expect("start_playback without an active sink should fail");
    assert!(err.contains("no active audio output device"));
}

#[test]
fn multi_output_playback_controls_all_players_and_warns_on_missing_extra() {
    let (backend, controls) = MockBackend::new(vec!["Speakers", "Virtual Cable"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            extra_output_devices: vec!["Virtual Cable".to_string(), "Missing".to_string()],
            output_buffer_frames: Some(512),
            master_volume: 0.5,
            ..Default::default()
        },
    );
    let startup_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(startup_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::OutputDeviceChanged {
            active: Some(primary),
            active_devices,
            warnings,
            ..
        } if primary == "Speakers"
            && active_devices == &vec!["Speakers".to_string(), "Virtual Cable".to_string()]
            && warnings.len() == 1
    )));

    engine
        .send(AudioCommand::Play {
            slot_id: "s1".to_string(),
            path: PathBuf::from("multi.wav"),
            volume: 0.8,
            looped: false,
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
    );

    assert_eq!(controls.lock().unwrap().players.len(), 2);

    engine
        .send(AudioCommand::SetMasterVolume { volume: 1.0 })
        .unwrap();
    engine
        .send(AudioCommand::Pause {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    engine
        .send(AudioCommand::Resume {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    {
        let guard = controls.lock().unwrap();
        for (_, p) in &guard.players {
            let snap = p.snapshot();
            assert!((snap.volume - 0.8).abs() < f32::EPSILON);
            assert!(!snap.paused);
            assert!(!snap.stopped);
        }
    }

    engine
        .send(AudioCommand::Stop {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "s1"),
    );
    for (_, p) in &controls.lock().unwrap().players {
        assert!(p.snapshot().stopped);
    }
}

#[test]
fn passthrough_lifecycle_reattaches_on_configure_outputs_and_reports_async_error() {
    let (backend, controls) = MockBackend::new(vec!["Speakers", "Headphones"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    engine
        .send(AudioCommand::ConfigurePassthrough(InputPassthroughConfig {
            enabled: true,
            muted: false,
            input_device: Some("Default Mic".to_string()),
            output_devices: Vec::new(),
            buffer_frames: Some(256),
            volume: 0.9,
        }))
        .unwrap();
    let pt_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::PassthroughStatusChanged { .. })
    });
    assert!(pt_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: true,
            active_input_device: Some(inp),
            active_output_devices,
            error: None,
            ..
        } if inp == "Default Mic" && active_output_devices == &vec!["Speakers".to_string()]
    )));

    engine
        .send(AudioCommand::SetPassthroughMuted { muted: true })
        .unwrap();
    engine
        .send(AudioCommand::SetPassthroughVolume { volume: 1.4 })
        .unwrap();
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    {
        let guard = controls.lock().unwrap();
        assert!(guard.passthrough_muted);
        assert!((guard.passthrough_volume - 1.0).abs() < f32::EPSILON);
    }

    // Reconfiguring outputs re-attaches active passthrough to new outputs.
    engine
        .send(AudioCommand::ConfigureOutputs(OutputConfigRequest {
            primary: Some("Headphones".to_string()),
            extras: vec![],
            buffer_frames: None,
            ..Default::default()
        }))
        .unwrap();
    let reattach_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::PassthroughStatusChanged { .. })
    });
    assert!(reattach_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: true,
            active_output_devices,
            ..
        } if active_output_devices == &vec!["Headphones".to_string()]
    )));

    // Async stream error is surfaced via polling.
    controls.lock().unwrap().passthrough_async_error = Some("mic disconnected".to_string());
    let err_evs = recv_until(&engine, |ev| {
        matches!(
            ev,
            AudioEvent::PassthroughStatusChanged {
                active: false,
                error: Some(_),
                ..
            }
        )
    });
    assert!(err_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: false,
            error: Some(msg),
            ..
        } if msg == "mic disconnected"
    )));
}

#[test]
fn multi_output_natural_completion_waits_for_all_players() {
    let (backend, controls) = MockBackend::new(vec!["Speakers", "Virtual Cable"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            extra_output_devices: vec!["Virtual Cable".to_string()],
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    engine
        .send(AudioCommand::Play {
            slot_id: "s1".to_string(),
            path: PathBuf::from("multi.wav"),
            volume: 1.0,
            looped: false,
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
    );

    let (p0, p1) = {
        let guard = controls.lock().unwrap();
        assert_eq!(guard.players.len(), 2);
        (guard.players[0].1.clone(), guard.players[1].1.clone())
    };

    // Only the first output finishes: PlaybackStopped must NOT be emitted yet.
    p0.state.lock().unwrap().empty = true;
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let mid_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(
        !mid_evs
            .iter()
            .any(|ev| matches!(ev, AudioEvent::PlaybackStopped { .. }))
    );

    // Once all outputs finish, PlaybackStopped is emitted.
    p1.state.lock().unwrap().empty = true;
    let done_evs = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "s1"),
    );
    assert!(done_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PlaybackStopped { slot_id } if slot_id == "s1"
    )));
}

#[test]
fn hot_unplug_falls_back_and_replug_recovers_primary_and_extra_outputs() {
    let (backend, controls) = MockBackend::new(vec!["Fallback", "USB Headset", "Virtual Cable"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("USB Headset".to_string()),
            extra_output_devices: vec!["Virtual Cable".to_string()],
            ..Default::default()
        },
    );
    let init_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(init_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::OutputDeviceChanged {
            active: Some(act),
            active_devices,
            ..
        } if act == "USB Headset"
            && active_devices == &vec!["USB Headset".to_string(), "Virtual Cable".to_string()]
    )));

    // Hot-unplug primary "USB Headset": background poll should fall back to "Fallback".
    {
        let mut guard = controls.lock().unwrap();
        guard.devices = vec!["Fallback".to_string(), "Virtual Cable".to_string()];
    }
    let unplug_evs = recv_until(&engine, |ev| {
        matches!(
            ev,
            AudioEvent::OutputDeviceChanged {
                active: Some(act),
                ..
            } if act == "Fallback"
        )
    });
    assert!(unplug_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::OutputDeviceChanged {
            active: Some(act),
            active_devices,
            ..
        } if act == "Fallback"
            && active_devices == &vec!["Fallback".to_string(), "Virtual Cable".to_string()]
    )));

    // Replug "USB Headset": background poll should recover requested primary + extra.
    {
        let mut guard = controls.lock().unwrap();
        guard.devices = vec![
            "Fallback".to_string(),
            "USB Headset".to_string(),
            "Virtual Cable".to_string(),
        ];
    }
    let replug_evs = recv_until(&engine, |ev| {
        matches!(
            ev,
            AudioEvent::OutputDeviceChanged {
                active: Some(act),
                ..
            } if act == "USB Headset"
        )
    });
    assert!(replug_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::OutputDeviceChanged {
            active: Some(act),
            active_devices,
            ..
        } if act == "USB Headset"
            && active_devices == &vec!["USB Headset".to_string(), "Virtual Cable".to_string()]
    )));
}

#[test]
fn hot_unplug_and_replug_re_evaluates_active_passthrough() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    {
        let mut guard = controls.lock().unwrap();
        guard.input_devices = vec!["Default Mic".to_string(), "USB Mic".to_string()];
    }
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            passthrough: InputPassthroughConfig {
                enabled: true,
                input_device: Some("USB Mic".to_string()),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let init_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(init_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: true,
            active_input_device: Some(in_dev),
            ..
        } if in_dev == "USB Mic"
    )));

    // Unplug USB Mic -> passthrough falls back to Default Mic.
    {
        let mut guard = controls.lock().unwrap();
        guard.input_devices = vec!["Default Mic".to_string()];
    }
    let fallback_evs = recv_until(&engine, |ev| {
        matches!(
            ev,
            AudioEvent::PassthroughStatusChanged {
                active: true,
                active_input_device: Some(in_dev),
                ..
            } if in_dev == "Default Mic"
        )
    });
    assert!(fallback_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: true,
            active_input_device: Some(in_dev),
            ..
        } if in_dev == "Default Mic"
    )));

    // Replug USB Mic -> passthrough recovers USB Mic.
    {
        let mut guard = controls.lock().unwrap();
        guard.input_devices = vec!["Default Mic".to_string(), "USB Mic".to_string()];
    }
    let recover_evs = recv_until(&engine, |ev| {
        matches!(
            ev,
            AudioEvent::PassthroughStatusChanged {
                active: true,
                active_input_device: Some(in_dev),
                ..
            } if in_dev == "USB Mic"
        )
    });
    assert!(recover_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: true,
            active_input_device: Some(in_dev),
            ..
        } if in_dev == "USB Mic"
    )));
}

#[test]
fn background_device_poll_ignores_transient_enumeration_errors() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    controls.lock().unwrap().fail_list_devices = true;
    thread::sleep(Duration::from_millis(600));

    let mut events = Vec::new();
    while let Some(ev) = engine.try_recv_event() {
        events.push(ev);
    }
    assert!(
        !events
            .iter()
            .any(|ev| matches!(ev, AudioEvent::PlaybackError { .. })),
        "background polling must ignore transient enumeration errors, got: {events:?}"
    );
}

#[test]
fn issue1_keep_alive_forwarded_on_startup_preserved_across_select_and_silence_and_toggled() {
    let (backend, controls) = MockBackend::new(vec!["Speakers", "Headphones"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            keep_alive: true,
            ..Default::default()
        },
    );
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    {
        let guard = controls.lock().unwrap();
        assert_eq!(guard.open_output_requests.len(), 1);
        assert!(guard.open_output_requests[0].keep_alive);
    }

    // Play a slot and SilenceAll: active slot stops, and keep_alive stays true in last_output_request.
    engine
        .send(AudioCommand::Play {
            slot_id: "s1".to_string(),
            path: PathBuf::from("tone.wav"),
            volume: 1.0,
            looped: true,
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
    );

    engine.send(AudioCommand::SilenceAll).unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "s1"),
    );
    assert!(controls.lock().unwrap().players[0].1.snapshot().stopped);

    // SelectOutputDevice must preserve keep_alive: true.
    engine
        .send(AudioCommand::SelectOutputDevice {
            device_name: Some("Headphones".to_string()),
        })
        .unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(
            ev,
            AudioEvent::OutputDeviceChanged {
                active: Some(dev),
                ..
            } if dev == "Headphones"
        )
    });
    {
        let guard = controls.lock().unwrap();
        assert_eq!(guard.open_output_requests.len(), 2);
        assert_eq!(
            guard.open_output_requests[1].primary.as_deref(),
            Some("Headphones")
        );
        assert!(guard.open_output_requests[1].keep_alive);
    }

    // ConfigureOutputs toggles keep_alive cleanly to false and back to true.
    engine
        .send(AudioCommand::ConfigureOutputs(OutputConfigRequest {
            primary: Some("Headphones".to_string()),
            extras: Vec::new(),
            buffer_frames: None,
            keep_alive: false,
        }))
        .unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::OutputDeviceChanged { .. })
    });
    assert!(!controls.lock().unwrap().open_output_requests[2].keep_alive);

    engine
        .send(AudioCommand::ConfigureOutputs(OutputConfigRequest {
            primary: Some("Headphones".to_string()),
            extras: Vec::new(),
            buffer_frames: None,
            keep_alive: true,
        }))
        .unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::OutputDeviceChanged { .. })
    });
    assert!(controls.lock().unwrap().open_output_requests[3].keep_alive);
}

#[test]
fn qa3_1_passthrough_async_error_stops_backend_stream_and_clears_active_state() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(
        move || backend,
        AudioRoutingConfig {
            output_device: Some("Speakers".to_string()),
            passthrough: InputPassthroughConfig {
                enabled: true,
                muted: false,
                input_device: Some("Default Mic".to_string()),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let init_evs = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(init_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: true,
            error: None,
            ..
        }
    )));
    assert!(controls.lock().unwrap().passthrough_active);

    // Simulate an async passthrough stream error arriving from the backend.
    controls.lock().unwrap().passthrough_async_error =
        Some("input passthrough stream error: A buffer underrun or overrun occurred.".to_string());

    let err_evs = recv_until(&engine, |ev| {
        matches!(
            ev,
            AudioEvent::PassthroughStatusChanged {
                active: false,
                error: Some(_),
                ..
            }
        )
    });
    assert!(err_evs.iter().any(|ev| matches!(
        ev,
        AudioEvent::PassthroughStatusChanged {
            active: false,
            error: Some(msg),
            ..
        } if msg.contains("A buffer underrun or overrun occurred.")
    )));

    // When the worker reports passthrough active: false due to an async error, it must also
    // stop/disable the backend passthrough stream rather than leaving it running in the background.
    assert!(
        !controls.lock().unwrap().passthrough_active,
        "backend passthrough stream remained active after worker emitted active=false"
    );
}

#[test]
fn issue_3_audio_engine_wake_callback_fires_on_events_without_deadlock() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (backend, _controls) = MockBackend::new(vec!["Speakers"]);
    let engine = AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });

    let wake_count = Arc::new(AtomicUsize::new(0));
    let wake_count_cb = Arc::clone(&wake_count);
    engine.set_wake_callback(move || {
        wake_count_cb.fetch_add(1, Ordering::SeqCst);
    });

    // 1. RefreshDevices emits DevicesUpdated and triggers wake callback.
    let before = wake_count.load(Ordering::SeqCst);
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(
        wake_count.load(Ordering::SeqCst) > before,
        "wake callback must fire on DevicesUpdated"
    );

    // 2. Play emits PlaybackStarted and triggers wake callback.
    let before_play = wake_count.load(Ordering::SeqCst);
    engine
        .send(AudioCommand::Play {
            slot_id: "s1".to_string(),
            path: PathBuf::from("wake.wav"),
            volume: 1.0,
            looped: false,
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStarted { slot_id, .. } if slot_id == "s1"),
    );
    assert!(
        wake_count.load(Ordering::SeqCst) > before_play,
        "wake callback must fire on PlaybackStarted"
    );

    // 3. Stop emits PlaybackStopped and triggers wake callback.
    let before_stop = wake_count.load(Ordering::SeqCst);
    engine
        .send(AudioCommand::Stop {
            slot_id: "s1".to_string(),
        })
        .unwrap();
    let _ = recv_until(
        &engine,
        |ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "s1"),
    );
    assert!(
        wake_count.load(Ordering::SeqCst) > before_stop,
        "wake callback must fire on PlaybackStopped"
    );

    // 4. Replacing wake callback and calling try_recv_event does not deadlock.
    let replaced_count = Arc::new(AtomicUsize::new(0));
    let replaced_cb = Arc::clone(&replaced_count);
    engine.set_wake_callback(move || {
        replaced_cb.fetch_add(1, Ordering::SeqCst);
    });
    assert!(engine.try_recv_event().is_none());
    engine.send(AudioCommand::RefreshDevices).unwrap();
    let _ = recv_until(&engine, |ev| {
        matches!(ev, AudioEvent::DevicesUpdated { .. })
    });
    assert!(replaced_count.load(Ordering::SeqCst) >= 1);
}
