use std::fs::File;
use std::io::BufReader;
use std::num::NonZero;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::Sample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use crate::model::{InputPassthroughConfig, MAX_BUFFER_FRAMES, MIN_BUFFER_FRAMES, clamp_volume};

use super::passthrough::{PassthroughSource, SpscAudioRing};
use super::protocol::{AudioBackend, OutputConfigRequest, OutputOpenResult, PassthroughOpenResult};

const DEFAULT_PASSTHROUGH_RING_FRAMES: usize = 4096;
const DEFAULT_PASSTHROUGH_MAX_BUFFERED_FRAMES: usize = 2048;
const KEEP_ALIVE_AMPLITUDE: f32 = 0.0005;

pub(crate) struct KeepAliveSource {
    channels: NonZero<u16>,
    sample_rate: NonZero<u32>,
    frames_per_half_cycle: u32,
    frame_in_half_cycle: u32,
    channel_in_frame: u16,
    sign: f32,
}

impl KeepAliveSource {
    pub(crate) fn new(channels: NonZero<u16>, sample_rate: NonZero<u32>) -> Self {
        Self {
            channels,
            sample_rate,
            frames_per_half_cycle: (sample_rate.get() / 40).max(1),
            frame_in_half_cycle: 0,
            channel_in_frame: 0,
            sign: 1.0,
        }
    }
}

impl Iterator for KeepAliveSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.sign * KEEP_ALIVE_AMPLITUDE;
        self.channel_in_frame += 1;
        if self.channel_in_frame >= self.channels.get() {
            self.channel_in_frame = 0;
            self.frame_in_half_cycle += 1;
            if self.frame_in_half_cycle >= self.frames_per_half_cycle {
                self.frame_in_half_cycle = 0;
                self.sign = -self.sign;
            }
        }
        Some(sample)
    }
}

impl Source for KeepAliveSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        self.channels
    }

    fn sample_rate(&self) -> NonZero<u32> {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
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
                    if let Some(message) = classify_input_stream_error(&err)
                        && let Ok(mut guard) = async_error.lock()
                    {
                        *guard = Some(message);
                    }
                },
                None,
            )
            .map_err(|err| err.to_string())
    }
}

pub(crate) fn classify_input_stream_error(err: &cpal::Error) -> Option<String> {
    match err.kind() {
        // Non-fatal notifications where cpal keeps the capture stream alive
        // (e.g. transient WASAPI DATA_DISCONTINUITY xruns).
        cpal::ErrorKind::Xrun
        | cpal::ErrorKind::DeviceChanged
        | cpal::ErrorKind::RealtimeDenied => None,
        _ => Some(format!("input passthrough stream error: {err}")),
    }
}

pub(crate) fn open_audio_decoder(path: &Path) -> Result<Decoder<BufReader<File>>, String> {
    if !path.exists() {
        return Err(format!("audio file '{}' does not exist", path.display()));
    }
    if !path.is_file() {
        return Err(format!("audio path '{}' is not a file", path.display()));
    }
    let meta = std::fs::metadata(path)
        .map_err(|err| format!("failed to inspect audio file '{}': {err}", path.display()))?;
    if meta.len() == 0 {
        return Err(format!(
            "audio file '{}' is empty (0 bytes)",
            path.display()
        ));
    }
    let file = File::open(path)
        .map_err(|err| format!("failed to open audio file '{}': {err}", path.display()))?;
    Decoder::try_from(file)
        .map_err(|err| format!("failed to decode audio file '{}': {err}", path.display()))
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

    fn default_output_device_name(&self) -> Option<String> {
        self.host.default_output_device().map(|d| d.to_string())
    }

    fn default_input_device_name(&self) -> Option<String> {
        self.host.default_input_device().map(|d| d.to_string())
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

        if request.keep_alive {
            for (_, sink) in &self.playback_sinks {
                let cfg = sink.config();
                sink.mixer()
                    .add(KeepAliveSource::new(cfg.channel_count(), cfg.sample_rate()));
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
        let mut players: Vec<Player> = Vec::with_capacity(self.playback_sinks.len());
        for (_, sink) in &self.playback_sinks {
            let decoder = match open_audio_decoder(path) {
                Ok(decoder) => decoder,
                Err(err) => {
                    for player in players {
                        player.stop();
                    }
                    return Err(err);
                }
            };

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
        if channels == 0 {
            self.passthrough_extra_sinks.clear();
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings,
                error: Some(format!(
                    "input device '{active_input_name}' reported 0 channels"
                )),
            };
        }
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::open_audio_decoder;

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "soundboard-kb-backend-{prefix}-{}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp backend test dir");
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn minimal_pcm_wav_bytes() -> Vec<u8> {
        let num_samples: u32 = 8;
        let data_bytes: u32 = num_samples * 2;
        let riff_size: u32 = 36 + data_bytes;
        let mut buf = Vec::with_capacity((44 + data_bytes) as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&1u16.to_le_bytes()); // mono
        buf.extend_from_slice(&44100u32.to_le_bytes());
        buf.extend_from_slice(&(44100u32 * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        buf.resize(44 + data_bytes as usize, 0);
        buf
    }

    #[test]
    fn open_audio_decoder_rejects_missing_dir_empty_and_corrupt_and_accepts_valid_wav() {
        let dir = TempDirGuard::new("decoder");

        let missing = dir.path.join("missing.wav");
        let err = open_audio_decoder(&missing)
            .err()
            .expect("missing file should fail");
        assert!(err.contains("does not exist"), "unexpected err: {err}");

        let err = open_audio_decoder(&dir.path)
            .err()
            .expect("directory should fail");
        assert!(err.contains("not a file"), "unexpected err: {err}");

        let empty = dir.path.join("empty.wav");
        fs::write(&empty, b"").unwrap();
        let err = open_audio_decoder(&empty)
            .err()
            .expect("0-byte file should fail");
        assert!(err.contains("empty (0 bytes)"), "unexpected err: {err}");

        let corrupt = dir.path.join("corrupt.wav");
        fs::write(&corrupt, b"not an audio file at all").unwrap();
        let err = open_audio_decoder(&corrupt)
            .err()
            .expect("corrupt file should fail");
        assert!(err.contains("failed to decode"), "unexpected err: {err}");

        let valid = dir.path.join("valid.wav");
        fs::write(&valid, minimal_pcm_wav_bytes()).unwrap();
        assert!(open_audio_decoder(&valid).is_ok());
    }

    #[test]
    fn keep_alive_source_emits_bounded_nonzero_alternating_signal() {
        use std::num::NonZero;

        use rodio::Source;

        use super::{KEEP_ALIVE_AMPLITUDE, KeepAliveSource};

        let channels = NonZero::new(2).unwrap();
        let sample_rate = NonZero::new(48_000).unwrap();
        let mut src = KeepAliveSource::new(channels, sample_rate);

        assert_eq!(src.channels(), channels);
        assert_eq!(src.sample_rate(), sample_rate);
        assert_eq!(src.current_span_len(), None);
        assert_eq!(src.total_duration(), None);

        // One full cycle at 20 Hz / 48 kHz = 2400 frames = 4800 interleaved stereo samples.
        let half_cycle_samples = 1200 * 2;
        let samples: Vec<f32> = (&mut src).take(half_cycle_samples * 2).collect();
        assert_eq!(samples.len(), half_cycle_samples * 2);

        for &s in &samples[..half_cycle_samples] {
            assert!((s - KEEP_ALIVE_AMPLITUDE).abs() < f32::EPSILON);
            assert!(s.abs() > 0.0 && s.abs() <= KEEP_ALIVE_AMPLITUDE);
        }
        for &s in &samples[half_cycle_samples..] {
            assert!((s + KEEP_ALIVE_AMPLITUDE).abs() < f32::EPSILON);
            assert!(s.abs() > 0.0 && s.abs() <= KEEP_ALIVE_AMPLITUDE);
        }
    }

    #[test]
    fn classify_input_stream_error_ignores_non_fatal_notifications_and_keeps_fatal() {
        use super::classify_input_stream_error;

        for kind in [
            cpal::ErrorKind::Xrun,
            cpal::ErrorKind::DeviceChanged,
            cpal::ErrorKind::RealtimeDenied,
        ] {
            let err = cpal::Error::with_message(kind, "transient");
            assert_eq!(
                classify_input_stream_error(&err),
                None,
                "expected {kind:?} to be non-fatal"
            );
        }

        for kind in [
            cpal::ErrorKind::DeviceNotAvailable,
            cpal::ErrorKind::StreamInvalidated,
        ] {
            let err = cpal::Error::with_message(kind, "fatal");
            let msg =
                classify_input_stream_error(&err).expect("expected fatal error to produce message");
            assert!(
                msg.starts_with("input passthrough stream error: "),
                "unexpected message: {msg}"
            );
        }
    }
}
