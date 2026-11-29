use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use soundboard_kb::audio::{
    AudioBackend, AudioCommand, AudioEngine, AudioEvent, AudioPlayer, CpalRodioBackend,
    OutputOpenResult, find_matching_device_index,
};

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
    fail_list_devices: bool,
    fail_open_devices: Vec<String>,
    players: Vec<(String, MockPlayer)>,
}

#[derive(Clone)]
struct MockBackend {
    controls: Arc<Mutex<MockControls>>,
    has_active_output: bool,
}

impl MockBackend {
    fn new(devices: Vec<&str>) -> (Self, Arc<Mutex<MockControls>>) {
        let controls = Arc::new(Mutex::new(MockControls {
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

    fn open_output(&mut self, requested: Option<&str>) -> OutputOpenResult {
        let guard = self.controls.lock().unwrap();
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
                fallback_reason = Some(format!("failed to open '{req}'; falling back"));
            } else {
                fallback_reason = Some(format!("'{req}' not found; falling back"));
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
            error: Some("no usable output device".to_string()),
        }
    }

    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Self::Player, String> {
        if !self.has_active_output {
            return Err("no active output".to_string());
        }
        let player = MockPlayer::new(volume, looped);
        self.controls
            .lock()
            .unwrap()
            .players
            .push((path.to_string_lossy().into_owned(), player.clone()));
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
fn manual_stop_does_not_double_emit_and_unknown_slot_commands_are_noops() {
    let (backend, _) = MockBackend::new(vec!["Speakers"]);
    let engine =
        AudioEngine::spawn_with_backend(move || backend, Some("Speakers".to_string()), 1.0);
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
    let engine =
        AudioEngine::spawn_with_backend(move || backend, Some("Speakers".to_string()), 1.0);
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

    let engine =
        AudioEngine::spawn_with_backend(move || backend, Some("Fallback".to_string()), 1.0);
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
    let engine =
        AudioEngine::spawn_with_backend(move || backend, Some("Speakers".to_string()), 1.0);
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
        } if devices.is_empty() && active == "Speakers"
    )));
}

#[test]
fn set_master_volume_updates_multiple_active_slots_and_clamps() {
    let (backend, controls) = MockBackend::new(vec!["Speakers"]);
    let engine =
        AudioEngine::spawn_with_backend(move || backend, Some("Speakers".to_string()), 0.5);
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
    let engine =
        AudioEngine::spawn_with_backend(move || backend, Some("Speakers".to_string()), 1.0);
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
