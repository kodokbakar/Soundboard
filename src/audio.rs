use std::collections::HashMap;
use std::fs::File;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::Sample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use crate::model::{
    AudioRoutingConfig, InputPassthroughConfig, MAX_BUFFER_FRAMES, MIN_BUFFER_FRAMES, clamp_volume,
};

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(50);
const DEFAULT_PASSTHROUGH_RING_FRAMES: usize = 4096;
const DEFAULT_PASSTHROUGH_MAX_BUFFERED_FRAMES: usize = 2048;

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

pub struct SpscAudioRing {
    buffer: Box<[AtomicU32]>,
    head: AtomicUsize,
    tail: AtomicUsize,
    channels: usize,
    capacity: usize,
    max_buffered_samples: usize,
}

impl SpscAudioRing {
    pub fn new(channels: usize, ring_frames: usize, max_buffered_frames: usize) -> Self {
        let channels = channels.max(1);
        let ring_frames = ring_frames.max(1);
        let capacity = (ring_frames + 1) * channels;
        let max_buffered_samples = max_buffered_frames.max(1).min(ring_frames) * channels;
        let buffer = (0..capacity)
            .map(|_| AtomicU32::new(0.0f32.to_bits()))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            buffer,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            channels,
            capacity,
            max_buffered_samples,
        }
    }

    pub fn push_frame(&self, frame: &[f32]) -> bool {
        if frame.len() != self.channels {
            return false;
        }
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        let queued = if head >= tail {
            head - tail
        } else {
            self.capacity - tail + head
        };
        if queued + self.channels > self.max_buffered_samples
            || queued + self.channels >= self.capacity
        {
            return false;
        }
        for (i, &sample) in frame.iter().enumerate() {
            let idx = (head + i) % self.capacity;
            self.buffer[idx].store(sample.to_bits(), Ordering::Relaxed);
        }
        self.head
            .store((head + self.channels) % self.capacity, Ordering::Release);
        true
    }

    pub fn pop_frame(&self, out: &mut [f32]) -> bool {
        if out.len() < self.channels {
            return false;
        }
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        let queued = if head >= tail {
            head - tail
        } else {
            self.capacity - tail + head
        };
        if queued < self.channels {
            return false;
        }
        for (i, slot) in out.iter_mut().take(self.channels).enumerate() {
            let idx = (tail + i) % self.capacity;
            *slot = f32::from_bits(self.buffer[idx].load(Ordering::Relaxed));
        }
        self.tail
            .store((tail + self.channels) % self.capacity, Ordering::Release);
        true
    }

    pub fn drain(&self) {
        let head = self.head.load(Ordering::Acquire);
        self.tail.store(head, Ordering::Release);
    }
}

pub struct PassthroughSource {
    ring: Arc<SpscAudioRing>,
    channels: u16,
    sample_rate: u32,
    frame_buf: Vec<f32>,
    frame_pos: usize,
    stopped: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    gain_bits: Arc<AtomicU32>,
}

impl PassthroughSource {
    pub fn new(
        ring: Arc<SpscAudioRing>,
        channels: u16,
        sample_rate: u32,
        stopped: Arc<AtomicBool>,
        muted: Arc<AtomicBool>,
        gain_bits: Arc<AtomicU32>,
    ) -> Self {
        let ch = channels.max(1);
        Self {
            ring,
            channels: ch,
            sample_rate: sample_rate.max(1),
            frame_buf: vec![0.0; usize::from(ch)],
            frame_pos: usize::from(ch),
            stopped,
            muted,
            gain_bits,
        }
    }
}

impl Iterator for PassthroughSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped.load(Ordering::Acquire) {
            return None;
        }
        if self.frame_pos >= usize::from(self.channels) {
            self.frame_pos = 0;
            if self.muted.load(Ordering::Acquire) {
                self.ring.drain();
                self.frame_buf.fill(0.0);
            } else if !self.ring.pop_frame(&mut self.frame_buf) {
                self.frame_buf.fill(0.0);
            }
        }
        let sample = self.frame_buf[self.frame_pos];
        self.frame_pos += 1;
        if self.muted.load(Ordering::Acquire) {
            Some(0.0)
        } else {
            let gain = f32::from_bits(self.gain_bits.load(Ordering::Relaxed));
            Some(sample * gain)
        }
    }
}

impl Source for PassthroughSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        NonZero::new(self.channels).unwrap_or(NonZero::<u16>::MIN)
    }

    fn sample_rate(&self) -> NonZero<u32> {
        NonZero::new(self.sample_rate).unwrap_or(NonZero::<u32>::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputConfigRequest {
    pub primary: Option<String>,
    pub extras: Vec<String>,
    pub buffer_frames: Option<u32>,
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
    fn open_outputs(&mut self, request: &OutputConfigRequest) -> OutputOpenResult;
    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Vec<Self::Player>, String>;
    fn configure_passthrough(&mut self, config: &InputPassthroughConfig) -> PassthroughOpenResult;
    fn update_passthrough_controls(&mut self, muted: bool, volume: f32);
    fn take_passthrough_async_error(&mut self) -> Option<String> {
        None
    }
}

pub struct CpalRodioBackend {
    host: cpal::Host,
    playback_sinks: Vec<(String, MixerDeviceSink)>,
    passthrough_extra_sinks: Vec<(String, MixerDeviceSink)>,
    passthrough_stream: Option<cpal::Stream>,
    passthrough_players: Vec<(Player, Arc<AtomicBool>)>,
    passthrough_muted: Arc<AtomicBool>,
    passthrough_gain_bits: Arc<AtomicU32>,
    passthrough_async_error: Arc<Mutex<Option<String>>>,
}

impl CpalRodioBackend {
    pub fn new() -> Self {
        Self {
            host: cpal::default_host(),
            playback_sinks: Vec::new(),
            passthrough_extra_sinks: Vec::new(),
            passthrough_stream: None,
            passthrough_players: Vec::new(),
            passthrough_muted: Arc::new(AtomicBool::new(false)),
            passthrough_gain_bits: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            passthrough_async_error: Arc::new(Mutex::new(None)),
        }
    }

    fn open_device_sink(
        device: cpal::Device,
        buffer_frames: Option<u32>,
        warnings: &mut Vec<String>,
        label: &str,
    ) -> Result<MixerDeviceSink, String> {
        let clamped_frames = buffer_frames.map(|f| f.clamp(MIN_BUFFER_FRAMES, MAX_BUFFER_FRAMES));
        if let Some(frames) = clamped_frames {
            match DeviceSinkBuilder::from_device(device.clone()) {
                Ok(builder) => {
                    match builder
                        .with_buffer_size(cpal::BufferSize::Fixed(frames))
                        .open_stream()
                    {
                        Ok(mut sink) => {
                            sink.log_on_drop(false);
                            return Ok(sink);
                        }
                        Err(err) => {
                            warnings.push(format!(
                                "fixed buffer ({frames} frames) failed on '{label}': {err}; using default buffer"
                            ));
                        }
                    }
                }
                Err(err) => {
                    warnings.push(format!(
                        "fixed buffer ({frames} frames) unavailable on '{label}': {err}; using default buffer"
                    ));
                }
            }
        }

        let mut sink = DeviceSinkBuilder::from_device(device)
            .map_err(|err| err.to_string())?
            .open_stream()
            .map_err(|err| err.to_string())?;
        sink.log_on_drop(false);
        Ok(sink)
    }

    fn stop_passthrough_internal(&mut self) {
        for (player, stopped) in self.passthrough_players.drain(..) {
            stopped.store(true, Ordering::Release);
            player.stop();
        }
        self.passthrough_stream = None;
        self.passthrough_extra_sinks.clear();
        if let Ok(mut guard) = self.passthrough_async_error.lock() {
            *guard = None;
        }
    }

    fn open_named_output_device(
        &self,
        name: &str,
        buffer_frames: Option<u32>,
        warnings: &mut Vec<String>,
    ) -> Result<MixerDeviceSink, String> {
        let devices = self
            .host
            .output_devices()
            .map_err(|err| format!("failed to enumerate output devices: {err}"))?;
        let device = devices
            .into_iter()
            .find(|d| d.to_string() == name)
            .ok_or_else(|| format!("output device '{name}' was not found"))?;
        Self::open_device_sink(device, buffer_frames, warnings, name)
    }

    fn build_typed_input_stream<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        channels: usize,
        rings: Vec<Arc<SpscAudioRing>>,
        async_error: Arc<Mutex<Option<String>>>,
    ) -> Result<cpal::Stream, String>
    where
        T: cpal::SizedSample + Sample,
        f32: cpal::FromSample<T>,
    {
        let mut frame = vec![0.0f32; channels];
        device
            .build_input_stream(
                config,
                move |data: &[T], _| {
                    for chunk in data.chunks_exact(channels) {
                        for (dst, &src) in frame.iter_mut().zip(chunk.iter()) {
                            *dst = src.to_sample::<f32>();
                        }
                        for ring in &rings {
                            let _ = ring.push_frame(&frame);
                        }
                    }
                },
                move |err| {
                    if let Ok(mut guard) = async_error.lock() {
                        *guard = Some(format!("input passthrough stream error: {err}"));
                    }
                },
                None,
            )
            .map_err(|err| err.to_string())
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

    fn list_input_devices(&self) -> Result<Vec<String>, String> {
        let devices = self
            .host
            .input_devices()
            .map_err(|err| format!("failed to enumerate input devices: {err}"))?;
        Ok(devices.map(|device| device.to_string()).collect())
    }

    fn open_outputs(&mut self, request: &OutputConfigRequest) -> OutputOpenResult {
        // Drop previous sinks before opening new streams.
        self.stop_passthrough_internal();
        self.playback_sinks.clear();

        let mut warnings = Vec::new();
        let requested_primary = request
            .primary
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());

        let mut primary_opened: Option<(String, MixerDeviceSink)> = None;
        let mut last_error: Option<String> = None;

        if let Some(req_name) = requested_primary {
            match self.open_named_output_device(req_name, request.buffer_frames, &mut warnings) {
                Ok(sink) => {
                    primary_opened = Some((req_name.to_string(), sink));
                }
                Err(err) => {
                    warnings.push(format!("{err}; falling back to default"));
                }
            }
        }

        if primary_opened.is_none() {
            if let Some(default_device) = self.host.default_output_device() {
                let default_name = default_device.to_string();
                match Self::open_device_sink(
                    default_device,
                    request.buffer_frames,
                    &mut warnings,
                    &default_name,
                ) {
                    Ok(sink) => {
                        primary_opened = Some((default_name, sink));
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
        }

        if primary_opened.is_none()
            && let Ok(devices) = self.host.output_devices()
        {
            for device in devices {
                let device_name = device.to_string();
                match Self::open_device_sink(
                    device,
                    request.buffer_frames,
                    &mut warnings,
                    &device_name,
                ) {
                    Ok(sink) => {
                        primary_opened = Some((device_name, sink));
                        break;
                    }
                    Err(err) => {
                        last_error = Some(format!(
                            "failed to open output device '{device_name}': {err}"
                        ));
                    }
                }
            }
        }

        let Some((primary_name, primary_sink)) = primary_opened else {
            return OutputOpenResult {
                active_devices: Vec::new(),
                primary_active: None,
                warnings,
                error: last_error
                    .or_else(|| Some("no usable audio output device found".to_string())),
            };
        };

        self.playback_sinks
            .push((primary_name.clone(), primary_sink));

        for extra in &request.extras {
            let trimmed = extra.trim();
            if trimmed.is_empty()
                || self
                    .playback_sinks
                    .iter()
                    .any(|(existing, _)| existing == trimmed)
            {
                continue;
            }
            match self.open_named_output_device(trimmed, request.buffer_frames, &mut warnings) {
                Ok(sink) => {
                    self.playback_sinks.push((trimmed.to_string(), sink));
                }
                Err(err) => {
                    warnings.push(format!("extra output '{trimmed}' skipped: {err}"));
                }
            }
        }

        let active_devices = self
            .playback_sinks
            .iter()
            .map(|(name, _)| name.clone())
            .collect();

        OutputOpenResult {
            active_devices,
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
        if self.playback_sinks.is_empty() {
            return Err("no active audio output device".to_string());
        }

        let vol = clamp_volume(volume);
        let mut players = Vec::with_capacity(self.playback_sinks.len());
        for (_, sink) in &self.playback_sinks {
            let file = File::open(path)
                .map_err(|err| format!("failed to open audio file '{}': {err}", path.display()))?;
            let decoder = Decoder::try_from(file).map_err(|err| {
                format!("failed to decode audio file '{}': {err}", path.display())
            })?;

            let player = Player::connect_new(sink.mixer());
            player.set_volume(vol);
            if looped {
                player.append(decoder.repeat_infinite());
            } else {
                player.append(decoder);
            }
            players.push(player);
        }
        Ok(players)
    }

    fn configure_passthrough(&mut self, config: &InputPassthroughConfig) -> PassthroughOpenResult {
        self.stop_passthrough_internal();
        self.update_passthrough_controls(config.muted, config.volume);

        if !config.enabled {
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings: Vec::new(),
                error: None,
            };
        }

        let mut warnings = Vec::new();

        // Resolve target output sinks: empty means follow playback_sinks.
        let mut target_names: Vec<String> = Vec::new();
        if config.output_devices.is_empty() {
            for (name, _) in &self.playback_sinks {
                target_names.push(name.clone());
            }
        } else {
            for requested in &config.output_devices {
                let trimmed = requested.trim();
                if trimmed.is_empty() || target_names.iter().any(|n| n == trimmed) {
                    continue;
                }
                if self.playback_sinks.iter().any(|(n, _)| n == trimmed) {
                    target_names.push(trimmed.to_string());
                } else {
                    match self.open_named_output_device(trimmed, None, &mut warnings) {
                        Ok(sink) => {
                            self.passthrough_extra_sinks
                                .push((trimmed.to_string(), sink));
                            target_names.push(trimmed.to_string());
                        }
                        Err(err) => {
                            warnings.push(format!("passthrough target '{trimmed}' skipped: {err}"));
                        }
                    }
                }
            }
        }

        if target_names.is_empty() {
            self.passthrough_extra_sinks.clear();
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings,
                error: Some("no usable output device available for passthrough".to_string()),
            };
        }

        // Resolve input device.
        let requested_input = config
            .input_device
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let mut input_device: Option<cpal::Device> = None;

        if let Some(req_in) = requested_input {
            match self.host.input_devices() {
                Ok(devices) => {
                    if let Some(dev) = devices.into_iter().find(|d| d.to_string() == req_in) {
                        input_device = Some(dev);
                    } else {
                        warnings.push(format!(
                            "requested input device '{req_in}' was not found; falling back to default"
                        ));
                    }
                }
                Err(err) => {
                    warnings.push(format!(
                        "failed to enumerate input devices: {err}; falling back to default"
                    ));
                }
            }
        }

        let input_device = match input_device.or_else(|| self.host.default_input_device()) {
            Some(dev) => dev,
            None => {
                self.passthrough_extra_sinks.clear();
                return PassthroughOpenResult {
                    active: false,
                    active_input_device: None,
                    active_output_devices: Vec::new(),
                    warnings,
                    error: Some("no usable audio input device available".to_string()),
                };
            }
        };

        let active_input_name = input_device.to_string();
        let supported_cfg = match input_device.default_input_config() {
            Ok(cfg) => cfg,
            Err(err) => {
                self.passthrough_extra_sinks.clear();
                return PassthroughOpenResult {
                    active: false,
                    active_input_device: None,
                    active_output_devices: Vec::new(),
                    warnings,
                    error: Some(format!(
                        "failed to query default input config for '{active_input_name}': {err}"
                    )),
                };
            }
        };

        let sample_format = supported_cfg.sample_format();
        let channels = supported_cfg.channels();
        let sample_rate = supported_cfg.sample_rate();
        let mut stream_cfg: cpal::StreamConfig = supported_cfg.into();
        let requested_frames = config
            .buffer_frames
            .map(|f| f.clamp(MIN_BUFFER_FRAMES, MAX_BUFFER_FRAMES));
        if let Some(frames) = requested_frames {
            stream_cfg.buffer_size = cpal::BufferSize::Fixed(frames);
        }

        let ring_frames = requested_frames
            .map(|f| (f as usize) * 4)
            .unwrap_or(DEFAULT_PASSTHROUGH_RING_FRAMES)
            .max(1024);
        let max_buffered_frames = requested_frames
            .map(|f| (f as usize) * 2)
            .unwrap_or(DEFAULT_PASSTHROUGH_MAX_BUFFERED_FRAMES)
            .max(512);

        let mut rings = Vec::with_capacity(target_names.len());
        let mut pending_players = Vec::with_capacity(target_names.len());

        for name in &target_names {
            let sink = self
                .playback_sinks
                .iter()
                .chain(self.passthrough_extra_sinks.iter())
                .find(|(n, _)| n == name)
                .map(|(_, s)| s);
            let Some(sink) = sink else {
                continue;
            };
            let ring = Arc::new(SpscAudioRing::new(
                usize::from(channels),
                ring_frames,
                max_buffered_frames,
            ));
            let stopped = Arc::new(AtomicBool::new(false));
            let source = PassthroughSource::new(
                Arc::clone(&ring),
                channels,
                sample_rate,
                Arc::clone(&stopped),
                Arc::clone(&self.passthrough_muted),
                Arc::clone(&self.passthrough_gain_bits),
            );
            let player = Player::connect_new(sink.mixer());
            player.append(source);
            rings.push(ring);
            pending_players.push((player, stopped));
        }

        let build_stream = |cfg: cpal::StreamConfig, rings_clone: Vec<Arc<SpscAudioRing>>| {
            let ch = usize::from(channels);
            let err_arc = Arc::clone(&self.passthrough_async_error);
            match sample_format {
                cpal::SampleFormat::F32 => Self::build_typed_input_stream::<f32>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::I16 => Self::build_typed_input_stream::<i16>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::U16 => Self::build_typed_input_stream::<u16>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::I32 => Self::build_typed_input_stream::<i32>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::I24 => Self::build_typed_input_stream::<cpal::I24>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::U24 => Self::build_typed_input_stream::<cpal::U24>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::I8 => Self::build_typed_input_stream::<i8>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::U8 => Self::build_typed_input_stream::<u8>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                cpal::SampleFormat::F64 => Self::build_typed_input_stream::<f64>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                ),
                _ => Err("unsupported input sample format".to_string()),
            }
        };

        let stream_res = match build_stream(stream_cfg, rings.clone()) {
            Ok(s) => Ok(s),
            Err(err) if requested_frames.is_some() => {
                warnings.push(format!(
                    "fixed input buffer failed on '{active_input_name}': {err}; using default buffer"
                ));
                stream_cfg.buffer_size = cpal::BufferSize::Default;
                build_stream(stream_cfg, rings)
            }
            Err(err) => Err(err),
        };

        let stream = match stream_res {
            Ok(s) => s,
            Err(err) => {
                for (player, stopped) in pending_players {
                    stopped.store(true, Ordering::Release);
                    player.stop();
                }
                self.passthrough_extra_sinks.clear();
                return PassthroughOpenResult {
                    active: false,
                    active_input_device: None,
                    active_output_devices: Vec::new(),
                    warnings,
                    error: Some(format!(
                        "failed to build input stream on '{active_input_name}': {err}"
                    )),
                };
            }
        };

        if let Err(err) = stream.play() {
            for (player, stopped) in pending_players {
                stopped.store(true, Ordering::Release);
                player.stop();
            }
            self.passthrough_extra_sinks.clear();
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings,
                error: Some(format!(
                    "failed to start input stream on '{active_input_name}': {err}"
                )),
            };
        }

        self.passthrough_players = pending_players;
        self.passthrough_stream = Some(stream);

        PassthroughOpenResult {
            active: true,
            active_input_device: Some(active_input_name),
            active_output_devices: target_names,
            warnings,
            error: None,
        }
    }

    fn update_passthrough_controls(&mut self, muted: bool, volume: f32) {
        self.passthrough_muted.store(muted, Ordering::Release);
        let gain = clamp_volume(volume);
        self.passthrough_gain_bits
            .store(gain.to_bits(), Ordering::Relaxed);
    }

    fn take_passthrough_async_error(&mut self) -> Option<String> {
        self.passthrough_async_error
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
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
        input_devices: Vec<String>,
        fail_list_devices: bool,
        fail_open_devices: Vec<String>,
        fail_paths: Vec<PathBuf>,
        open_calls: Vec<OutputConfigRequest>,
        created_players: Vec<(PathBuf, FakePlayer)>,
        passthrough_active: bool,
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
            let guard = self.controls.lock().unwrap();
            if guard.fail_list_devices {
                Err("simulated device enumeration failure".to_string())
            } else {
                Ok(guard.devices.clone())
            }
        }

        fn list_input_devices(&self) -> Result<Vec<String>, String> {
            let guard = self.controls.lock().unwrap();
            if guard.fail_list_devices {
                Err("simulated input enumeration failure".to_string())
            } else {
                Ok(guard.input_devices.clone())
            }
        }

        fn open_outputs(&mut self, request: &OutputConfigRequest) -> OutputOpenResult {
            let mut guard = self.controls.lock().unwrap();
            guard.open_calls.push(request.clone());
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
                return Err("no active audio output device".to_string());
            }

            let mut guard = self.controls.lock().unwrap();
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

        fn configure_passthrough(
            &mut self,
            config: &InputPassthroughConfig,
        ) -> PassthroughOpenResult {
            let mut guard = self.controls.lock().unwrap();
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
                .clone()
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
}
