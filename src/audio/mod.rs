mod backend;
mod passthrough;
mod protocol;
#[cfg(target_os = "windows")]
mod windows_notify;
mod worker;

pub use backend::CpalRodioBackend;
pub use passthrough::{PassthroughSource, SpscAudioRing};
pub use protocol::{
    AudioBackend, AudioCommand, AudioEvent, AudioPlayer, OutputConfigRequest, OutputOpenResult,
    PassthroughOpenResult, effective_volume, find_matching_device_index,
};
pub use worker::AudioEngine;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use rodio::Source;

    use crate::model::{AudioRoutingConfig, InputPassthroughConfig, clamp_volume};

    #[derive(Debug, Clone)]
    struct FakePlayerState {
        volume: f32,
        paused: bool,
        stopped: bool,
        empty: bool,
        empty_checks: usize,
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
                    empty_checks: 0,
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
            let mut guard = self.state.lock().unwrap();
            guard.empty_checks += 1;
            guard.empty
        }
    }

    #[derive(Default, Clone)]
    struct FakeBackendControls {
        devices: Vec<String>,
        input_devices: Vec<String>,
        default_output_device: Option<String>,
        default_input_device: Option<String>,
        list_output_calls: usize,
        list_input_calls: usize,
        fail_list_devices: bool,
        fail_open_devices: Vec<String>,
        fail_paths: Vec<PathBuf>,
        open_calls: Vec<OutputConfigRequest>,
        output_active: bool,
        output_transitions: Vec<(bool, Instant)>,
        output_drain_time: Duration,
        fail_output_start: bool,
        output_errors: Vec<(String, String)>,
        output_error_waker: Option<Arc<dyn Fn() + Send + Sync>>,
        notifications_enabled: bool,
        playback_completions: Vec<Arc<dyn Fn() + Send + Sync>>,
        passthrough_error_waker: Option<Arc<dyn Fn() + Send + Sync>>,
        passthrough_error_checks: usize,
        created_players: Vec<(PathBuf, FakePlayer)>,
        passthrough_active: bool,
        passthrough_uses_playback: bool,
        passthrough_muted: bool,
        passthrough_volume: f32,
        passthrough_async_error: Option<String>,
    }

    #[derive(Clone)]
    struct FakeBackend {
        controls: Arc<Mutex<FakeBackendControls>>,
        active_outputs: Vec<String>,
    }

    impl FakeBackend {
        fn new(devices: Vec<&str>) -> (Self, Arc<Mutex<FakeBackendControls>>) {
            let controls = Arc::new(Mutex::new(FakeBackendControls {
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

    impl AudioBackend for FakeBackend {
        type Player = FakePlayer;

        fn list_output_devices(&self) -> Result<Vec<String>, String> {
            let mut guard = self.controls.lock().unwrap();
            guard.list_output_calls += 1;
            if guard.fail_list_devices {
                Err("simulated device enumeration failure".to_string())
            } else {
                Ok(guard.devices.clone())
            }
        }

        fn list_input_devices(&self) -> Result<Vec<String>, String> {
            let mut guard = self.controls.lock().unwrap();
            guard.list_input_calls += 1;
            if guard.fail_list_devices {
                Err("simulated input enumeration failure".to_string())
            } else {
                Ok(guard.input_devices.clone())
            }
        }

        fn default_output_device_name(&self) -> Option<String> {
            self.controls.lock().unwrap().default_output_device.clone()
        }

        fn default_input_device_name(&self) -> Option<String> {
            self.controls.lock().unwrap().default_input_device.clone()
        }

        fn open_outputs(&mut self, request: &OutputConfigRequest) -> OutputOpenResult {
            let mut guard = self.controls.lock().unwrap();
            guard.open_calls.push(request.clone());
            guard.output_active = false;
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
                        warnings.push(format!(
                            "failed to open requested output device '{req}'; falling back to default"
                        ));
                    }
                } else {
                    warnings.push(format!(
                        "requested output device '{req}' not found; falling back to default"
                    ));
                }
            }

            if primary_active.is_none() {
                if let Some(def) = guard.default_output_device.as_ref()
                    && find_matching_device_index(&guard.devices, def).is_some()
                    && !guard.fail_open_devices.contains(def)
                {
                    primary_active = Some(def.clone());
                } else {
                    primary_active = guard
                        .devices
                        .iter()
                        .find(|d| !guard.fail_open_devices.contains(d))
                        .cloned();
                }
            }

            let Some(primary_name) = primary_active else {
                return OutputOpenResult {
                    active_devices: Vec::new(),
                    primary_active: None,
                    warnings,
                    error: Some("no usable audio output device found".to_string()),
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

            guard.output_active = request.keep_alive;
            OutputOpenResult {
                active_devices: self.active_outputs.clone(),
                primary_active: Some(primary_name),
                warnings,
                error: None,
            }
        }

        fn set_output_error_waker(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
            self.controls.lock().unwrap().output_error_waker = Some(wake);
        }

        fn take_output_stream_errors(&mut self) -> Vec<(String, String)> {
            let mut guard = self.controls.lock().unwrap();
            let errors = std::mem::take(&mut guard.output_errors);
            if errors
                .iter()
                .any(|(name, _)| self.active_outputs.contains(name))
            {
                guard.output_active = false;
            }
            errors
        }

        fn set_output_streams_active(&mut self, active: bool) -> Result<(), String> {
            let mut guard = self.controls.lock().unwrap();
            if active && guard.fail_output_start {
                return Err("simulated output stream start failure".to_string());
            }
            if !active && guard.passthrough_uses_playback {
                return Ok(());
            }
            if guard.output_active != active {
                guard.output_active = active;
                guard.output_transitions.push((active, Instant::now()));
            }
            Ok(())
        }

        fn output_drain_time(&self) -> Duration {
            self.controls.lock().unwrap().output_drain_time
        }

        fn start_playback(
            &self,
            path: &Path,
            volume: f32,
            looped: bool,
        ) -> Result<Vec<Self::Player>, String> {
            if self.active_outputs.is_empty() {
                return Err("no active audio output device".to_string());
            }

            let mut guard = self.controls.lock().unwrap();
            if !guard.output_active {
                return Err("playback attempted on an inactive output stream".to_string());
            }
            if guard.fail_paths.iter().any(|p| p == path) {
                return Err(format!("failed to decode audio file '{}'", path.display()));
            }

            let mut players = Vec::with_capacity(self.active_outputs.len());
            for _ in &self.active_outputs {
                let player = FakePlayer::new(path.to_path_buf(), volume, looped);
                guard
                    .created_players
                    .push((path.to_path_buf(), player.clone()));
                players.push(player);
            }
            Ok(players)
        }

        fn start_playback_with_completion(
            &self,
            path: &Path,
            volume: f32,
            looped: bool,
            completion: Arc<dyn Fn() + Send + Sync>,
        ) -> Result<(Vec<Self::Player>, bool), String> {
            let players = self.start_playback(path, volume, looped)?;
            let mut guard = self.controls.lock().unwrap();
            if guard.notifications_enabled {
                guard.playback_completions.push(completion);
            }
            Ok((players, guard.notifications_enabled))
        }

        fn set_passthrough_error_waker(&mut self, wake: Arc<dyn Fn() + Send + Sync>) -> bool {
            let mut guard = self.controls.lock().unwrap();
            if guard.notifications_enabled {
                guard.passthrough_error_waker = Some(wake);
            }
            guard.notifications_enabled
        }

        fn configure_passthrough(
            &mut self,
            config: &InputPassthroughConfig,
        ) -> PassthroughOpenResult {
            let mut guard = self.controls.lock().unwrap();
            guard.passthrough_muted = config.muted;
            guard.passthrough_volume = clamp_volume(config.volume);
            guard.passthrough_uses_playback = false;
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
            let mut targets = if config.output_devices.is_empty() {
                self.active_outputs.clone()
            } else {
                config.output_devices.clone()
            };
            if guard.fail_output_start {
                targets.retain(|name| !self.active_outputs.contains(name));
            }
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
            guard.passthrough_uses_playback = targets
                .iter()
                .any(|name| self.active_outputs.contains(name));
            if guard.passthrough_uses_playback && !guard.output_active {
                guard.output_active = true;
                guard.output_transitions.push((true, Instant::now()));
            }

            let input = config
                .input_device
                .clone()
                .or_else(|| guard.default_input_device.clone())
                .or_else(|| guard.input_devices.first().cloned());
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
            let mut guard = self.controls.lock().unwrap();
            guard.passthrough_error_checks += 1;
            guard.passthrough_async_error.take()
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

    fn wait_for_output_pause(controls: &Mutex<FakeBackendControls>) -> Instant {
        for _ in 0..100 {
            {
                let guard = controls.lock().unwrap();
                if let Some(&(false, at)) = guard.output_transitions.last() {
                    return at;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("audio worker did not pause idle outputs");
    }

    #[test]
    fn output_streams_resume_for_playback_and_drain_on_completion() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers", "Headphones"]);
        let drain_time = Duration::from_millis(75);
        controls.lock().unwrap().output_drain_time = drain_time;
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            AudioRoutingConfig {
                extra_output_devices: vec!["Headphones".to_string()],
                ..Default::default()
            },
        );
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(!controls.lock().unwrap().output_active);

        let play = AudioCommand::Play {
            slot_id: "slot".to_string(),
            path: PathBuf::from("clip.wav"),
            volume: 1.0,
            looped: false,
        };
        engine.send(play.clone()).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStarted { .. })
        });

        let slot_id = "slot".to_string();
        engine
            .send(AudioCommand::Pause {
                slot_id: slot_id.clone(),
            })
            .unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackPaused { .. })
        });
        assert!(controls.lock().unwrap().output_active);
        engine.send(AudioCommand::Resume { slot_id }).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackResumed { .. })
        });

        let players = {
            let guard = controls.lock().unwrap();
            assert_eq!(guard.created_players.len(), 2);
            guard.created_players.clone()
        };
        players[0].1.mark_finished();
        // Synchronize with another worker turn while one output is still playing.
        engine.send(AudioCommand::RefreshDevices).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(controls.lock().unwrap().output_active);

        let finished_at = Instant::now();
        players[1].1.mark_finished();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStopped { .. })
        });
        assert!(wait_for_output_pause(&controls).duration_since(finished_at) >= drain_time);

        engine.send(play).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStarted { .. })
        });
        engine.send(AudioCommand::SilenceAll).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStopped { .. })
        });
        wait_for_output_pause(&controls);
        let transitions: Vec<bool> = controls
            .lock()
            .unwrap()
            .output_transitions
            .iter()
            .map(|(active, _)| *active)
            .collect();
        assert_eq!(transitions, vec![true, false, true, false]);
    }

    #[test]
    fn output_stream_start_and_decode_failures_leave_worker_idle() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers"]);
        let path = PathBuf::from("broken.wav");
        {
            let mut guard = controls.lock().unwrap();
            guard.fail_output_start = true;
            guard.fail_paths.push(path.clone());
        }
        let engine =
            AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        let play = AudioCommand::Play {
            slot_id: "slot".to_string(),
            path,
            volume: 1.0,
            looped: false,
        };
        engine.send(play.clone()).unwrap();
        recv_until(&engine, |ev| {
            matches!(
                ev,
                AudioEvent::PlaybackError { slot_id: Some(_), message }
                    if message == "simulated output stream start failure"
            )
        });
        assert!(controls.lock().unwrap().output_transitions.is_empty());

        controls.lock().unwrap().fail_output_start = false;
        engine.send(play).unwrap();
        recv_until(&engine, |ev| {
            matches!(
                ev,
                AudioEvent::PlaybackError { slot_id: Some(_), message }
                    if message.contains("failed to decode")
            )
        });
        wait_for_output_pause(&controls);
        let guard = controls.lock().unwrap();
        assert!(guard.created_players.is_empty());
        assert_eq!(guard.output_transitions.len(), 2);
    }

    #[test]
    fn passthrough_demand_and_keep_alive_hold_output_streams_active() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers"]);
        let engine =
            AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        let config = InputPassthroughConfig {
            enabled: true,
            muted: true,
            ..Default::default()
        };
        engine
            .send(AudioCommand::ConfigurePassthrough(config.clone()))
            .unwrap();
        recv_until(&engine, |ev| {
            matches!(
                ev,
                AudioEvent::PassthroughStatusChanged { active: true, .. }
            )
        });
        {
            let mut guard = controls.lock().unwrap();
            assert!(guard.output_active);
            guard.passthrough_async_error = Some("simulated input failure".to_string());
        }
        recv_until(&engine, |ev| {
            matches!(
                ev,
                AudioEvent::PassthroughStatusChanged {
                    active: false,
                    error: Some(_),
                    ..
                }
            )
        });
        wait_for_output_pause(&controls);

        engine
            .send(AudioCommand::ConfigureOutputs(OutputConfigRequest {
                keep_alive: true,
                ..Default::default()
            }))
            .unwrap();
        recv_until(&engine, |ev| {
            matches!(
                ev,
                AudioEvent::PassthroughStatusChanged { active: true, .. }
            )
        });
        engine
            .send(AudioCommand::ConfigurePassthrough(InputPassthroughConfig {
                enabled: false,
                ..config
            }))
            .unwrap();
        recv_until(&engine, |ev| {
            matches!(
                ev,
                AudioEvent::PassthroughStatusChanged { active: false, .. }
            )
        });
        engine.send(AudioCommand::RefreshDevices).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(controls.lock().unwrap().output_active);

        engine
            .send(AudioCommand::ConfigureOutputs(
                OutputConfigRequest::default(),
            ))
            .unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::OutputDeviceChanged { .. })
        });
        assert!(!controls.lock().unwrap().output_active);
    }

    #[test]
    fn passthrough_only_output_ignores_unusable_playback_output() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers", "Cable"]);
        controls.lock().unwrap().fail_output_start = true;
        let engine =
            AudioEngine::spawn_with_backend(move || backend, AudioRoutingConfig::default());
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        engine
            .send(AudioCommand::ConfigurePassthrough(InputPassthroughConfig {
                enabled: true,
                output_devices: vec!["Cable".to_string()],
                ..Default::default()
            }))
            .unwrap();
        let events = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PassthroughStatusChanged { .. })
        });
        assert!(matches!(
            events.last(),
            Some(AudioEvent::PassthroughStatusChanged { active: true, active_output_devices, .. })
                if active_output_devices == &["Cable".to_string()]
        ));
        let guard = controls.lock().unwrap();
        assert!(guard.passthrough_active);
        assert!(!guard.output_active);
    }

    fn fail_output(controls: &Mutex<FakeBackendControls>, name: &str) {
        let wake = {
            let mut guard = controls.lock().unwrap();
            guard
                .output_errors
                .push((name.to_string(), format!("{name} stream failed")));
            guard
                .output_error_waker
                .clone()
                .expect("worker registered output error waker")
        };
        wake();
    }

    #[test]
    fn async_output_failures_stop_affected_sources_and_allow_playback_to_restart() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers", "Cable"]);
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            AudioRoutingConfig {
                passthrough: InputPassthroughConfig {
                    enabled: true,
                    output_devices: vec!["Cable".to_string()],
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        let play = AudioCommand::Play {
            slot_id: "slot".to_string(),
            path: PathBuf::from("clip.wav"),
            volume: 1.0,
            looped: false,
        };
        engine.send(play.clone()).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStarted { .. })
        });

        fail_output(&controls, "Speakers");
        let events = recv_until(&engine, |ev| {
            matches!(
                ev, AudioEvent::PlaybackError { message, .. } if message == "Speakers stream failed"
            )
        });
        assert!(
            events.iter().any(
                |ev| matches!(ev, AudioEvent::PlaybackStopped { slot_id } if slot_id == "slot")
            )
        );
        {
            let guard = controls.lock().unwrap();
            assert!(guard.created_players[0].1.snapshot().stopped);
            assert!(guard.passthrough_active);
        }

        engine.send(play).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStarted { .. })
        });
        fail_output(&controls, "Cable");
        recv_until(&engine, |ev| {
            matches!(
                ev, AudioEvent::PassthroughStatusChanged { active: false, error: Some(err), .. }
                    if err == "Cable stream failed"
            )
        });
        let guard = controls.lock().unwrap();
        assert!(!guard.created_players[1].1.snapshot().stopped);
        assert!(!guard.passthrough_active);
    }

    #[test]
    fn idle_keep_alive_reports_fatal_output_stream_error() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers"]);
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            AudioRoutingConfig {
                keep_alive: true,
                ..Default::default()
            },
        );
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        fail_output(&controls, "Speakers");
        recv_until(&engine, |ev| {
            matches!(
                ev, AudioEvent::PlaybackError { slot_id: None, message } if message == "Speakers stream failed"
            )
        });

        engine
            .send(AudioCommand::Play {
                slot_id: "slot".to_string(),
                path: PathBuf::from("clip.wav"),
                volume: 1.0,
                looped: false,
            })
            .unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStarted { .. })
        });
        assert!(controls.lock().unwrap().output_active);
    }

    #[test]
    fn notified_playback_waits_for_all_outputs_and_ignores_older_playback() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers", "Headphones"]);
        controls.lock().unwrap().notifications_enabled = true;
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            AudioRoutingConfig {
                extra_output_devices: vec!["Headphones".to_string()],
                passthrough: InputPassthroughConfig {
                    enabled: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        let play = AudioCommand::Play {
            slot_id: "slot".to_string(),
            path: PathBuf::from("clip.wav"),
            volume: 1.0,
            looped: false,
        };
        engine.send(play.clone()).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStarted { .. })
        });
        thread::sleep(Duration::from_millis(170));
        {
            let guard = controls.lock().unwrap();
            assert_eq!(guard.passthrough_error_checks, 0);
            assert!(
                guard
                    .created_players
                    .iter()
                    .all(|(_, p)| p.snapshot().empty_checks == 0)
            );
        }

        engine.send(play).unwrap();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStarted { .. })
        });
        let (old_complete, complete, first, last) = {
            let guard = controls.lock().unwrap();
            (
                Arc::clone(&guard.playback_completions[0]),
                Arc::clone(&guard.playback_completions[1]),
                guard.created_players[2].1.clone(),
                guard.created_players[3].1.clone(),
            )
        };
        first.mark_finished();
        old_complete();
        engine.send(AudioCommand::RefreshDevices).unwrap();
        let events = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(
            events
                .iter()
                .all(|ev| !matches!(ev, AudioEvent::PlaybackStopped { .. }))
        );
        assert_eq!(
            first.snapshot().empty_checks,
            0,
            "stale completion must not inspect a new player"
        );

        complete();
        engine.send(AudioCommand::RefreshDevices).unwrap();
        let events = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(
            events
                .iter()
                .all(|ev| !matches!(ev, AudioEvent::PlaybackStopped { .. }))
        );
        assert_eq!(last.snapshot().empty_checks, 1);

        last.mark_finished();
        complete();
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::PlaybackStopped { .. })
        });
    }

    #[test]
    fn notified_passthrough_errors_wake_worker_and_stop_capture() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers"]);
        controls.lock().unwrap().notifications_enabled = true;
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            AudioRoutingConfig {
                passthrough: InputPassthroughConfig {
                    enabled: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        let wake = {
            let mut guard = controls.lock().unwrap();
            assert!(guard.passthrough_active);
            guard.passthrough_async_error = Some("capture invalidated".to_string());
            guard.passthrough_error_waker.clone().unwrap()
        };
        wake();
        recv_until(&engine, |ev| {
            matches!(
                ev, AudioEvent::PassthroughStatusChanged { active: false, error: Some(err), .. }
                    if err == "capture invalidated"
            )
        });
        let guard = controls.lock().unwrap();
        assert!(!guard.passthrough_active);
        assert_eq!(guard.passthrough_error_checks, 1);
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
            AudioRoutingConfig {
                output_device: Some("Missing Device".to_string()),
                master_volume: 0.8,
                ..Default::default()
            },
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
                ..
            } if req == "Missing Device" && act == "Speakers"
        ));
        assert!(matches!(
            &events[1],
            AudioEvent::DevicesUpdated {
                devices,
                active_device: Some(act),
                ..
            } if devices == &vec!["Speakers".to_string(), "Headphones".to_string()] && act == "Speakers"
        ));
        drop(engine);

        // Case 2: no usable devices emits PlaybackError and Play fails cleanly.
        let (empty_backend, _) = FakeBackend::new(vec![]);
        let engine =
            AudioEngine::spawn_with_backend(move || empty_backend, AudioRoutingConfig::default());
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
            active_devices: vec!["Headphones".to_string()],
            warnings: Vec::new(),
            fallback_reason: None,
        }));
    }

    #[test]
    fn spsc_audio_ring_atomic_frames_cap_and_drain() {
        let ring = SpscAudioRing::new(2, 4, 2);
        assert!(ring.push_frame(&[0.25, -0.25]));
        assert!(ring.push_frame(&[0.5, -0.5]));
        // Capped at max_buffered_frames = 2
        assert!(!ring.push_frame(&[0.75, -0.75]));
        // Wrong channel count rejected
        assert!(!ring.push_frame(&[1.0]));

        let mut out = [0.0f32; 2];
        assert!(ring.pop_frame(&mut out));
        assert_eq!(out, [0.25, -0.25]);
        assert!(ring.pop_frame(&mut out));
        assert_eq!(out, [0.5, -0.5]);
        assert!(!ring.pop_frame(&mut out));

        // Drain clears buffered frames
        assert!(ring.push_frame(&[0.9, -0.9]));
        ring.drain();
        assert!(!ring.pop_frame(&mut out));
    }

    #[test]
    fn passthrough_source_underrun_mute_gain_and_stop() {
        let ring = Arc::new(SpscAudioRing::new(2, 8, 4));
        let stopped = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(false));
        let gain_bits = Arc::new(AtomicU32::new(0.5f32.to_bits()));

        let mut src = PassthroughSource::new(
            Arc::clone(&ring),
            2,
            48_000,
            Arc::clone(&stopped),
            Arc::clone(&muted),
            Arc::clone(&gain_bits),
        );
        assert_eq!(src.channels().get(), 2);
        assert_eq!(src.sample_rate().get(), 48_000);

        // Underrun produces 0.0
        assert_eq!(src.next(), Some(0.0));
        assert_eq!(src.next(), Some(0.0));

        // Frame with gain = 0.5
        assert!(ring.push_frame(&[0.8, -0.4]));
        assert!((src.next().unwrap() - 0.4).abs() < 1e-6);
        assert!((src.next().unwrap() - (-0.2)).abs() < 1e-6);

        // Mute drains ring and outputs 0.0
        assert!(ring.push_frame(&[0.9, -0.9]));
        muted.store(true, Ordering::Release);
        assert_eq!(src.next(), Some(0.0));
        assert_eq!(src.next(), Some(0.0));
        muted.store(false, Ordering::Release);
        assert_eq!(src.next(), Some(0.0));

        // Stop ends iterator
        stopped.store(true, Ordering::Release);
        assert_eq!(src.next(), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn os_notifications_idle_worker_does_not_poll_devices() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers"]);
        let engine = AudioEngine::spawn_with_backend_os_notify_for_test(
            move || backend,
            AudioRoutingConfig::default(),
        );
        let _ = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        {
            let guard = controls.lock().unwrap();
            assert_eq!(guard.list_output_calls, 1);
            assert_eq!(guard.list_input_calls, 1);
        }

        // Wait longer than the 400ms fallback polling interval; zero extra calls should occur.
        thread::sleep(Duration::from_millis(550));

        let guard = controls.lock().unwrap();
        assert_eq!(guard.list_output_calls, 1);
        assert_eq!(guard.list_input_calls, 1);
    }

    #[test]
    fn os_device_changed_reconciles_fallback_recovery_and_ignores_transient_errors() {
        let (backend, controls) = FakeBackend::new(vec!["Speakers", "Headphones"]);
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            AudioRoutingConfig {
                output_device: Some("Headphones".to_string()),
                ..Default::default()
            },
        );
        let _ = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        // Remove Headphones -> OsDeviceChanged triggers fallback to Speakers.
        controls.lock().unwrap().devices = vec!["Speakers".to_string()];
        engine.send(AudioCommand::OsDeviceChanged).unwrap();
        let fallback_evs = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(fallback_evs.iter().any(|ev| matches!(
            ev,
            AudioEvent::OutputDeviceChanged {
                active: Some(act),
                ..
            } if act == "Speakers"
        )));

        // Transient enumeration failure during OsDeviceChanged is ignored cleanly.
        controls.lock().unwrap().fail_list_devices = true;
        engine.send(AudioCommand::OsDeviceChanged).unwrap();
        thread::sleep(Duration::from_millis(50));
        assert!(
            engine.try_recv_event().is_none(),
            "transient enumeration error on OsDeviceChanged should not emit events"
        );

        // Restore Headphones -> OsDeviceChanged recovers to Headphones.
        {
            let mut guard = controls.lock().unwrap();
            guard.fail_list_devices = false;
            guard.devices = vec!["Speakers".to_string(), "Headphones".to_string()];
        }
        engine.send(AudioCommand::OsDeviceChanged).unwrap();
        let recovery_evs = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(recovery_evs.iter().any(|ev| matches!(
            ev,
            AudioEvent::OutputDeviceChanged {
                active: Some(act),
                ..
            } if act == "Headphones"
        )));
    }

    #[test]
    fn os_device_changed_switches_system_default_but_keeps_explicit_device() {
        // Case 1: System Default (output_device = None, passthrough.input_device = None)
        let (backend, controls) = FakeBackend::new(vec!["Speakers", "Headphones"]);
        {
            let mut guard = controls.lock().unwrap();
            guard.input_devices = vec!["Mic A".to_string(), "Mic B".to_string()];
            guard.default_output_device = Some("Speakers".to_string());
            guard.default_input_device = Some("Mic A".to_string());
        }
        let engine = AudioEngine::spawn_with_backend(
            move || backend,
            AudioRoutingConfig {
                output_device: None,
                passthrough: InputPassthroughConfig {
                    enabled: true,
                    input_device: None,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let _ = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });

        // Switch system defaults without changing device lists.
        {
            let mut guard = controls.lock().unwrap();
            guard.default_output_device = Some("Headphones".to_string());
            guard.default_input_device = Some("Mic B".to_string());
        }
        engine.send(AudioCommand::OsDeviceChanged).unwrap();
        let switch_evs = recv_until(&engine, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(switch_evs.iter().any(|ev| matches!(
            ev,
            AudioEvent::OutputDeviceChanged {
                active: Some(act),
                ..
            } if act == "Headphones"
        )));
        assert!(switch_evs.iter().any(|ev| matches!(
            ev,
            AudioEvent::PassthroughStatusChanged {
                active: true,
                active_input_device: Some(in_dev),
                ..
            } if in_dev == "Mic B"
        )));
        drop(engine);

        // Case 2: Explicit output device does not switch when OS default changes.
        let (backend2, controls2) = FakeBackend::new(vec!["Speakers", "Headphones"]);
        controls2.lock().unwrap().default_output_device = Some("Speakers".to_string());
        let engine2 = AudioEngine::spawn_with_backend(
            move || backend2,
            AudioRoutingConfig {
                output_device: Some("Speakers".to_string()),
                ..Default::default()
            },
        );
        let _ = recv_until(&engine2, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        let initial_opens = controls2.lock().unwrap().open_calls.len();

        controls2.lock().unwrap().default_output_device = Some("Headphones".to_string());
        engine2.send(AudioCommand::OsDeviceChanged).unwrap();
        engine2.send(AudioCommand::RefreshDevices).unwrap();
        let evs2 = recv_until(&engine2, |ev| {
            matches!(ev, AudioEvent::DevicesUpdated { .. })
        });
        assert!(
            !evs2
                .iter()
                .any(|ev| matches!(ev, AudioEvent::OutputDeviceChanged { .. })),
            "explicit device should not reconfigure when OS default changes"
        );
        assert_eq!(controls2.lock().unwrap().open_calls.len(), initial_opens);
    }
}
