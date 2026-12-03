use std::fs::File;
use std::io::BufReader;
use std::num::NonZero;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::Sample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::mixer::{Mixer, MixerSource, mixer};
use rodio::source::UniformSourceIterator;
use rodio::{Decoder, Player, Source};

use crate::model::{InputPassthroughConfig, MAX_BUFFER_FRAMES, MIN_BUFFER_FRAMES, clamp_volume};

use super::passthrough::{PassthroughSource, SpscAudioRing};
use super::protocol::{AudioBackend, OutputConfigRequest, OutputOpenResult, PassthroughOpenResult};

mod pcm_cache;

use pcm_cache::PcmCache;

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

type AudioWaker = Arc<dyn Fn() + Send + Sync>;

struct PassthroughInput {
    stream: cpal::Stream,
    error: Arc<Mutex<Option<String>>>,
}

struct OutputStream {
    stream: cpal::Stream,
    mixer: Mixer,
    active: bool,
    buffer_duration: Duration,
    callback_tail_ns: Arc<AtomicU64>,
    fatal_error: Arc<Mutex<Option<String>>>,
}

impl OutputStream {
    fn build(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        sample_format: cpal::SampleFormat,
        label: &str,
        error_waker: Option<&AudioWaker>,
    ) -> Result<Self, String> {
        let channels = NonZero::new(config.channels).ok_or("output reports 0 channels")?;
        let sample_rate = NonZero::new(config.sample_rate).ok_or("output reports 0 Hz")?;
        let (mixer, source) = mixer(channels, sample_rate);
        let callback_tail_ns = Arc::new(AtomicU64::new(0));
        let fatal_error = Arc::new(Mutex::new(None));
        let on_error = {
            let fatal_error = Arc::clone(&fatal_error);
            let wake = error_waker.cloned();
            let label = label.to_string();
            move |err: cpal::Error| {
                if is_nonfatal_stream_error(&err) {
                    return;
                }
                let message = format!("audio output stream error on '{label}': {err}");
                if wake.is_none() {
                    eprintln!("{message}");
                }
                let mut failure = fatal_error.lock().unwrap_or_else(|err| err.into_inner());
                if failure.is_none() {
                    *failure = Some(message);
                    drop(failure);
                    if let Some(wake) = &wake {
                        wake();
                    }
                }
            }
        };

        macro_rules! build_stream {
            ($($format:ident => $sample:ty),+ $(,)?) => {
                match sample_format {
                    $(cpal::SampleFormat::$format => Self::build_typed_stream::<$sample>(
                        device, config, source, Arc::clone(&callback_tail_ns), on_error,
                    ),)+
                    _ => return Err(format!("unsupported output sample format {sample_format}")),
                }
            };
        }

        let stream = build_stream!(
            F32 => f32, F64 => f64,
            I8 => i8, I16 => i16, I24 => cpal::I24, I32 => i32, I64 => i64,
            U8 => u8, U16 => u16, U24 => cpal::U24, U32 => u32, U64 => u64,
        )
        .map_err(|err| format!("failed to build output stream: {err}"))?;

        let cpal::BufferSize::Fixed(requested_frames) = config.buffer_size else {
            unreachable!("output streams use a fixed buffer request");
        };
        let buffer_frames = stream.buffer_size().unwrap_or(requested_frames);
        let buffer_duration =
            Duration::from_secs_f64(f64::from(buffer_frames) / f64::from(config.sample_rate));

        Ok(Self {
            stream,
            mixer,
            active: false,
            buffer_duration,
            callback_tail_ns,
            fatal_error,
        })
    }

    fn build_typed_stream<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        mut source: MixerSource,
        callback_tail_ns: Arc<AtomicU64>,
        on_error: impl FnMut(cpal::Error) + Send + 'static,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        T: cpal::SizedSample + cpal::FromSample<f32>,
    {
        let channels = usize::from(config.channels);
        let sample_rate = f64::from(config.sample_rate);
        device.build_output_stream(
            config,
            move |data: &mut [T], info| {
                // Store the estimated time to hear the end of this buffer before
                // pulling samples can make Player::empty report completion.
                let stamp = info.timestamp();
                let buffer_time =
                    Duration::from_secs_f64((data.len() / channels) as f64 / sample_rate);
                let tail = stamp
                    .playback
                    .duration_since(stamp.callback)
                    .saturating_add(buffer_time);
                callback_tail_ns.store(
                    u64::try_from(tail.as_nanos()).unwrap_or(u64::MAX),
                    Ordering::Relaxed,
                );

                for sample in data {
                    *sample = source.next().map(T::from_sample).unwrap_or(T::EQUILIBRIUM);
                }
            },
            on_error,
            None,
        )
    }

    fn set_active(&mut self, active: bool) -> Result<(), String> {
        if self.active != active {
            let result = if active {
                self.stream.play()
            } else {
                self.stream.pause()
            };
            let action = if active { "start" } else { "pause" };
            result.map_err(|err| format!("failed to {action} output stream: {err}"))?;
            self.active = active;
        }
        Ok(())
    }

    fn drain_time(&self) -> Duration {
        // Allow at least two buffers when the platform cannot estimate playback latency.
        Duration::from_nanos(self.callback_tail_ns.load(Ordering::Relaxed))
            .max(self.buffer_duration * 2)
    }
}

struct OutputSink {
    device: cpal::Device,
    config: cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    name: String,
    keep_alive: bool,
    error_waker: Option<AudioWaker>,
    stream: Mutex<Option<OutputStream>>,
}

impl OutputSink {
    fn build(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        sample_format: cpal::SampleFormat,
        label: &str,
        keep_alive: bool,
        error_waker: Option<&AudioWaker>,
    ) -> Result<Self, String> {
        let mut sink = Self {
            device: device.clone(),
            config,
            sample_format,
            name: label.to_string(),
            keep_alive,
            error_waker: error_waker.cloned(),
            stream: Mutex::new(None),
        };
        let mut stream = sink.open_stream()?;
        if keep_alive {
            stream.set_active(true)?;
        }
        *sink.stream.get_mut().unwrap_or_else(|err| err.into_inner()) = Some(stream);
        Ok(sink)
    }

    fn open_stream(&self) -> Result<OutputStream, String> {
        let stream = OutputStream::build(
            &self.device,
            self.config,
            self.sample_format,
            &self.name,
            self.error_waker.as_ref(),
        )?;
        if self.keep_alive {
            stream.mixer.add(KeepAliveSource::new(
                NonZero::new(self.config.channels).expect("stream channels were validated"),
                NonZero::new(self.config.sample_rate).expect("stream sample rate was validated"),
            ));
        }
        Ok(stream)
    }

    fn set_active(&self, active: bool) -> Result<(), String> {
        let mut stream = self.stream.lock().unwrap_or_else(|err| err.into_inner());
        if active && stream.is_none() {
            let mut opened = self.open_stream()?;
            opened.set_active(true)?;
            *stream = Some(opened);
            return Ok(());
        }

        let Some(current) = stream.as_mut() else {
            return Ok(());
        };
        if current.active == active {
            return Ok(());
        }

        let result = current.set_active(active);
        if cfg!(target_os = "windows") && !active {
            // WASAPI can keep signalling the render event after Stop, even
            // when no data callbacks run. Retire the drained stream so its
            // thread exits, then reopen it from the same config on demand.
            *stream = None;
        }
        result
    }

    fn mixer(&self) -> Mixer {
        self.stream
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .as_ref()
            .expect("output stream was activated before connecting a player")
            .mixer
            .clone()
    }

    fn take_fatal_error(&self) -> Option<String> {
        let mut stream = self.stream.lock().unwrap_or_else(|err| err.into_inner());
        let error = stream
            .as_ref()?
            .fatal_error
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take();
        if error.is_some() {
            *stream = None;
        }
        error
    }

    fn drain_time(&self) -> Duration {
        self.stream
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .as_ref()
            .filter(|stream| stream.active)
            .map_or(Duration::ZERO, OutputStream::drain_time)
    }
}

fn default_output_buffer_frames(sample_rate: u32) -> u32 {
    // Match rodio's previous policy of a power of two nearest to 50 ms.
    let frames = (sample_rate / 20).max(1);
    let upper = frames.next_power_of_two();
    let lower = upper / 2;
    if frames - lower <= upper - frames {
        lower
    } else {
        upper
    }
}

pub struct CpalRodioBackend {
    host: cpal::Host,
    pcm_cache: Mutex<PcmCache>,
    playback_sinks: Vec<(String, OutputSink)>,
    passthrough_extra_sinks: Vec<(String, OutputSink)>,
    passthrough_output_names: Vec<String>,
    output_error_waker: Option<AudioWaker>,
    passthrough_stream: Option<PassthroughInput>,
    passthrough_players: Vec<(Player, Arc<AtomicBool>)>,
    passthrough_muted: Arc<AtomicBool>,
    passthrough_gain_bits: Arc<AtomicU32>,
    passthrough_error_waker: Option<AudioWaker>,
}

impl CpalRodioBackend {
    pub fn new() -> Self {
        Self {
            host: cpal::default_host(),
            pcm_cache: Mutex::new(PcmCache::default()),
            playback_sinks: Vec::new(),
            passthrough_extra_sinks: Vec::new(),
            passthrough_output_names: Vec::new(),
            output_error_waker: None,
            passthrough_stream: None,
            passthrough_players: Vec::new(),
            passthrough_muted: Arc::new(AtomicBool::new(false)),
            passthrough_gain_bits: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            passthrough_error_waker: None,
        }
    }

    fn start_playback_inner(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
        completion: Option<&AudioWaker>,
    ) -> Result<Vec<Player>, String> {
        if self.playback_sinks.is_empty() {
            return Err("no active audio output device".to_string());
        }

        self.set_playback_sinks_active(true)?;
        let vol = clamp_volume(volume);
        let pcm = self
            .pcm_cache
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .get_or_decode(path, |path, max_samples| {
                let decoder = open_audio_decoder(path)?;
                Ok(try_decode_shared_pcm(decoder, max_samples))
            })?;

        let mut players: Vec<Player> = Vec::with_capacity(self.playback_sinks.len());
        for (_, sink) in &self.playback_sinks {
            let player = Player::connect_new(&sink.mixer());
            player.set_volume(vol);
            if let Some(data) = &pcm {
                append_playback_source(
                    &player,
                    SharedPcmSource::new(data.clone(), looped),
                    completion,
                );
            } else if let Err(err) = append_streaming(&player, path, looped, completion) {
                for player in players {
                    player.stop();
                }
                return Err(err);
            }
            players.push(player);
        }
        Ok(players)
    }

    fn open_device_sink(
        &self,
        device: cpal::Device,
        buffer_frames: Option<u32>,
        warnings: &mut Vec<String>,
        label: &str,
        keep_alive: bool,
    ) -> Result<OutputSink, String> {
        let supported = device
            .default_output_config()
            .map_err(|err| format!("failed to get output config: {err}"))?;
        let sample_format = supported.sample_format();
        let mut config = supported.config();
        if let Some(frames) = buffer_frames.map(|f| f.clamp(MIN_BUFFER_FRAMES, MAX_BUFFER_FRAMES)) {
            config.buffer_size = cpal::BufferSize::Fixed(frames);
            match OutputSink::build(
                &device, config, sample_format, label, keep_alive, self.output_error_waker.as_ref()
            ) {
                Ok(sink) => return Ok(sink),
                Err(err) => warnings.push(format!(
                    "fixed buffer ({frames} frames) failed on '{label}': {err}; using default buffer"
                )),
            }
        }

        config.buffer_size =
            cpal::BufferSize::Fixed(default_output_buffer_frames(config.sample_rate));
        OutputSink::build(
            &device,
            config,
            sample_format,
            label,
            keep_alive,
            self.output_error_waker.as_ref(),
        )
    }

    fn stop_passthrough_internal(&mut self) {
        for (player, stopped) in self.passthrough_players.drain(..) {
            stopped.store(true, Ordering::Release);
            player.stop();
        }
        self.passthrough_stream = None;
        self.passthrough_extra_sinks.clear();
        self.passthrough_output_names.clear();
    }

    fn open_named_output_device(
        &self,
        name: &str,
        buffer_frames: Option<u32>,
        warnings: &mut Vec<String>,
        keep_alive: bool,
    ) -> Result<OutputSink, String> {
        let devices = self
            .host
            .output_devices()
            .map_err(|err| format!("failed to enumerate output devices: {err}"))?;
        let device = devices
            .into_iter()
            .find(|d| d.to_string() == name)
            .ok_or_else(|| format!("output device '{name}' was not found"))?;
        self.open_device_sink(device, buffer_frames, warnings, name, keep_alive)
    }

    fn set_playback_sinks_active(&self, active: bool) -> Result<(), String> {
        let mut first_error = None;
        for (name, sink) in &self.playback_sinks {
            if !active && self.passthrough_output_names.contains(name) {
                continue;
            }
            if let Err(err) = sink.set_active(active) {
                first_error.get_or_insert_with(|| format!("{err} on '{name}'"));
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    fn build_typed_input_stream<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        channels: usize,
        rings: Vec<Arc<SpscAudioRing>>,
        async_error: Arc<Mutex<Option<String>>>,
        error_waker: Option<AudioWaker>,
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
                        && guard.is_none()
                    {
                        *guard = Some(message);
                        drop(guard);
                        if let Some(wake) = &error_waker {
                            wake();
                        }
                    }
                },
                None,
            )
            .map_err(|err| err.to_string())
    }
}

fn is_nonfatal_stream_error(err: &cpal::Error) -> bool {
    // CPAL keeps the stream alive for these notifications.
    matches!(
        err.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied
    )
}

pub(crate) fn classify_input_stream_error(err: &cpal::Error) -> Option<String> {
    (!is_nonfatal_stream_error(err)).then(|| format!("input passthrough stream error: {err}"))
}

// 4 MiB per decoded clip. Larger clips use a bounded streaming decoder.
const MAX_CACHED_CLIP_SAMPLES: usize = 1024 * 1024;

#[derive(Clone)]
pub(crate) struct SharedPcmData {
    samples: Arc<[f32]>,
    channels: NonZero<u16>,
    sample_rate: NonZero<u32>,
    duration: Duration,
}

pub(crate) enum SharedDecodeOutcome {
    Decoded(SharedPcmData),
    ExceededLimit,
}

pub(crate) struct SharedPcmSource {
    data: SharedPcmData,
    pos: usize,
    looped: bool,
}

impl SharedPcmSource {
    pub(crate) fn new(data: SharedPcmData, looped: bool) -> Self {
        Self {
            data,
            pos: 0,
            looped,
        }
    }
}

impl Iterator for SharedPcmSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if self.data.samples.is_empty() {
            return None;
        }
        if self.pos >= self.data.samples.len() {
            if self.looped {
                self.pos = 0;
            } else {
                return None;
            }
        }
        let sample = self.data.samples[self.pos];
        self.pos += 1;
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.data.samples.is_empty() {
            (0, Some(0))
        } else if self.looped {
            (0, None)
        } else {
            let rem = self.data.samples.len().saturating_sub(self.pos);
            (rem, Some(rem))
        }
    }
}

impl Source for SharedPcmSource {
    fn current_span_len(&self) -> Option<usize> {
        if self.data.samples.is_empty() || (!self.looped && self.pos >= self.data.samples.len()) {
            Some(0)
        } else {
            None
        }
    }

    fn channels(&self) -> NonZero<u16> {
        self.data.channels
    }

    fn sample_rate(&self) -> NonZero<u32> {
        self.data.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        if self.looped && !self.data.samples.is_empty() {
            None
        } else {
            Some(self.data.duration)
        }
    }
}

pub(crate) fn try_decode_shared_pcm<S: Source>(
    source: S,
    max_samples: usize,
) -> SharedDecodeOutcome {
    let channels = source.channels();
    let sample_rate = source.sample_rate();
    let mut samples = Vec::new();
    for sample in UniformSourceIterator::new(source, channels, sample_rate) {
        if samples.len() >= max_samples {
            return SharedDecodeOutcome::ExceededLimit;
        }
        samples.push(sample);
    }

    let total_frames = samples.len() as u128 / u128::from(channels.get());
    let duration = if total_frames == 0 {
        Duration::ZERO
    } else {
        let nanos = (total_frames * 1_000_000_000) / u128::from(sample_rate.get());
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    };

    SharedDecodeOutcome::Decoded(SharedPcmData {
        samples: Arc::from(samples),
        channels,
        sample_rate,
        duration,
    })
}

fn open_audio_file(path: &Path) -> Result<(File, u64), String> {
    let meta = std::fs::metadata(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            format!("audio file '{}' does not exist", path.display())
        } else {
            format!("failed to inspect audio file '{}': {err}", path.display())
        }
    })?;
    if !meta.is_file() {
        return Err(format!("audio path '{}' is not a file", path.display()));
    }
    if meta.len() == 0 {
        return Err(format!(
            "audio file '{}' is empty (0 bytes)",
            path.display()
        ));
    }
    let file = File::open(path)
        .map_err(|err| format!("failed to open audio file '{}': {err}", path.display()))?;
    let len = file
        .metadata()
        .map_err(|err| format!("failed to inspect audio file '{}': {err}", path.display()))?
        .len();
    Ok((file, len))
}

fn audio_decoder_builder(
    path: &Path,
) -> Result<rodio::decoder::DecoderBuilder<BufReader<File>>, String> {
    let (file, len) = open_audio_file(path)?;
    Ok(Decoder::builder()
        .with_data(BufReader::new(file))
        .with_byte_len(len)
        .with_seekable(true))
}

pub(crate) fn open_audio_decoder(path: &Path) -> Result<Decoder<BufReader<File>>, String> {
    audio_decoder_builder(path)?
        .build()
        .map_err(|err| format!("failed to decode audio file '{}': {err}", path.display()))
}

struct NotifyOnDrop<S> {
    source: S,
    on_completion: AudioWaker,
}

impl<S> Drop for NotifyOnDrop<S> {
    fn drop(&mut self) {
        // When Rodio advances its queue normally, its outer Done adapter has
        // already decremented the Player's source count before this drop.
        (self.on_completion)();
    }
}

impl<S: Source> Iterator for NotifyOnDrop<S> {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        self.source.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.source.size_hint()
    }
}

impl<S: Source> Source for NotifyOnDrop<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }

    fn channels(&self) -> NonZero<u16> {
        self.source.channels()
    }

    fn sample_rate(&self) -> NonZero<u32> {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.source.try_seek(pos)
    }
}

fn append_playback_source(
    player: &Player,
    source: impl Source + Send + 'static,
    completion: Option<&AudioWaker>,
) {
    if let Some(wake) = completion {
        player.append(NotifyOnDrop {
            source,
            on_completion: Arc::clone(wake),
        });
    } else {
        player.append(source);
    }
}

fn append_streaming(
    player: &Player,
    path: &Path,
    looped: bool,
    completion: Option<&AudioWaker>,
) -> Result<(), String> {
    let builder = audio_decoder_builder(path)?;
    let decode_error = |err| format!("failed to decode audio file '{}': {err}", path.display());
    if looped {
        append_playback_source(
            player,
            builder.build_looped().map_err(decode_error)?,
            completion,
        );
    } else {
        append_playback_source(player, builder.build().map_err(decode_error)?, completion);
    }
    Ok(())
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

        let mut primary_opened: Option<(String, OutputSink)> = None;
        let mut last_error: Option<String> = None;

        if let Some(req_name) = requested_primary {
            match self.open_named_output_device(
                req_name,
                request.buffer_frames,
                &mut warnings,
                request.keep_alive,
            ) {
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
                match self.open_device_sink(
                    default_device,
                    request.buffer_frames,
                    &mut warnings,
                    &default_name,
                    request.keep_alive,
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
                match self.open_device_sink(
                    device,
                    request.buffer_frames,
                    &mut warnings,
                    &device_name,
                    request.keep_alive,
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
            match self.open_named_output_device(
                trimmed,
                request.buffer_frames,
                &mut warnings,
                request.keep_alive,
            ) {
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

    fn set_output_error_waker(&mut self, wake: AudioWaker) {
        self.output_error_waker = Some(wake);
    }

    fn take_output_stream_errors(&mut self) -> Vec<(String, String)> {
        self.playback_sinks
            .iter()
            .chain(&self.passthrough_extra_sinks)
            .filter_map(|(name, sink)| sink.take_fatal_error().map(|err| (name.clone(), err)))
            .collect()
    }

    fn set_output_streams_active(&mut self, active: bool) -> Result<(), String> {
        self.set_playback_sinks_active(active)
    }

    fn output_drain_time(&self) -> Duration {
        self.playback_sinks
            .iter()
            .filter(|(name, _)| !self.passthrough_output_names.contains(name))
            .map(|(_, sink)| sink.drain_time())
            .max()
            .unwrap_or_default()
    }

    fn start_playback(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
    ) -> Result<Vec<Self::Player>, String> {
        self.start_playback_inner(path, volume, looped, None)
    }

    fn start_playback_with_completion(
        &self,
        path: &Path,
        volume: f32,
        looped: bool,
        on_completion: AudioWaker,
    ) -> Result<(Vec<Self::Player>, bool), String> {
        self.start_playback_inner(path, volume, looped, Some(&on_completion))
            .map(|players| (players, true))
    }

    fn set_passthrough_error_waker(&mut self, wake: AudioWaker) -> bool {
        self.passthrough_error_waker = Some(wake);
        true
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
                    match self.open_named_output_device(trimmed, None, &mut warnings, false) {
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

        target_names.retain(|name| {
            let sink = self
                .playback_sinks
                .iter()
                .chain(self.passthrough_extra_sinks.iter())
                .find(|(n, _)| n == name)
                .map(|(_, s)| s);
            let Some(sink) = sink else {
                return false;
            };
            if let Err(err) = sink.set_active(true) {
                warnings.push(format!("passthrough target '{name}' skipped: {err}"));
                return false;
            }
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
            let player = Player::connect_new(&sink.mixer());
            player.append(source);
            rings.push(ring);
            pending_players.push((player, stopped));
            true
        });

        self.passthrough_extra_sinks
            .retain(|(name, _)| target_names.contains(name));
        if target_names.is_empty() {
            return PassthroughOpenResult {
                active: false,
                active_input_device: None,
                active_output_devices: Vec::new(),
                warnings,
                error: Some("no usable output device available for passthrough".to_string()),
            };
        }

        let build_stream = |cfg: cpal::StreamConfig,
                            rings_clone: Vec<Arc<SpscAudioRing>>|
         -> Result<PassthroughInput, String> {
            let ch = usize::from(channels);
            let error = Arc::new(Mutex::new(None));
            let err_arc = Arc::clone(&error);
            let wake = self.passthrough_error_waker.clone();
            let stream = match sample_format {
                cpal::SampleFormat::F32 => Self::build_typed_input_stream::<f32>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::I16 => Self::build_typed_input_stream::<i16>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::U16 => Self::build_typed_input_stream::<u16>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::I32 => Self::build_typed_input_stream::<i32>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::I24 => Self::build_typed_input_stream::<cpal::I24>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::U24 => Self::build_typed_input_stream::<cpal::U24>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::I8 => Self::build_typed_input_stream::<i8>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::U8 => Self::build_typed_input_stream::<u8>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                cpal::SampleFormat::F64 => Self::build_typed_input_stream::<f64>(
                    &input_device,
                    cfg,
                    ch,
                    rings_clone,
                    err_arc,
                    wake,
                ),
                _ => Err("unsupported input sample format".to_string()),
            }?;
            Ok(PassthroughInput { stream, error })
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

        if let Err(err) = stream.stream.play() {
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
        self.passthrough_output_names.clone_from(&target_names);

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
        self.passthrough_stream
            .as_ref()?
            .error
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

    fn pcm_wav_bytes(samples: &[i16], channels: u16, sample_rate: u32) -> Vec<u8> {
        let data_bytes = (samples.len() * 2) as u32;
        let riff_size = 36 + data_bytes;
        let byte_rate = sample_rate * u32::from(channels) * 2;
        let block_align = channels * 2;
        let mut buf = Vec::with_capacity((44 + data_bytes) as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&channels.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&byte_rate.to_le_bytes());
        buf.extend_from_slice(&block_align.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        for &s in samples {
            buf.extend_from_slice(&s.to_le_bytes());
        }
        buf
    }

    struct MultiSpanTestSource {
        spans: Vec<(std::num::NonZero<u16>, std::num::NonZero<u32>, Vec<f32>)>,
        span_idx: usize,
        pos: usize,
    }

    impl Iterator for MultiSpanTestSource {
        type Item = f32;

        fn next(&mut self) -> Option<Self::Item> {
            while self.span_idx < self.spans.len() {
                let samples = &self.spans[self.span_idx].2;
                if self.pos < samples.len() {
                    let s = samples[self.pos];
                    self.pos += 1;
                    if self.pos >= samples.len() {
                        self.span_idx += 1;
                        self.pos = 0;
                    }
                    return Some(s);
                }
                self.span_idx += 1;
                self.pos = 0;
            }
            None
        }
    }

    impl rodio::Source for MultiSpanTestSource {
        fn current_span_len(&self) -> Option<usize> {
            self.spans
                .get(self.span_idx)
                .map(|(_, _, s)| s.len().saturating_sub(self.pos))
                .or(Some(0))
        }

        fn channels(&self) -> std::num::NonZero<u16> {
            self.spans
                .get(self.span_idx)
                .or_else(|| self.spans.last())
                .map(|(ch, _, _)| *ch)
                .unwrap_or_else(|| std::num::NonZero::new(1).unwrap())
        }

        fn sample_rate(&self) -> std::num::NonZero<u32> {
            self.spans
                .get(self.span_idx)
                .or_else(|| self.spans.last())
                .map(|(_, sr, _)| *sr)
                .unwrap_or_else(|| std::num::NonZero::new(44_100).unwrap())
        }

        fn total_duration(&self) -> Option<std::time::Duration> {
            None
        }
    }

    #[test]
    fn shared_pcm_decodes_real_wav_once_and_shares_arc_across_sources() {
        use std::num::NonZero;
        use std::sync::Arc;
        use std::time::Duration;

        use rodio::Source;

        use super::{
            MAX_CACHED_CLIP_SAMPLES, SharedDecodeOutcome, SharedPcmSource, try_decode_shared_pcm,
        };

        let dir = TempDirGuard::new("shared-wav");
        let wav_path = dir.path.join("tone.wav");
        let raw_samples: Vec<i16> = (0..16).map(|i| (i - 8) * 1000).collect();
        fs::write(&wav_path, pcm_wav_bytes(&raw_samples, 2, 48_000)).unwrap();

        let decoder = open_audio_decoder(&wav_path).expect("valid wav should decode");
        let pcm = match try_decode_shared_pcm(decoder, MAX_CACHED_CLIP_SAMPLES) {
            SharedDecodeOutcome::Decoded(pcm) => pcm,
            SharedDecodeOutcome::ExceededLimit => panic!("small wav should not exceed limit"),
        };

        assert_eq!(pcm.channels, NonZero::new(2).unwrap());
        assert_eq!(pcm.sample_rate, NonZero::new(48_000).unwrap());
        assert_eq!(pcm.samples.len(), 16);

        let initial_refs = Arc::strong_count(&pcm.samples);
        let src1 = SharedPcmSource::new(pcm.clone(), false);
        let src2 = SharedPcmSource::new(pcm.clone(), false);
        assert_eq!(Arc::strong_count(&pcm.samples), initial_refs + 2);

        assert_eq!(src1.channels(), pcm.channels);
        assert_eq!(src1.sample_rate(), pcm.sample_rate);
        assert_eq!(src2.channels(), pcm.channels);
        assert_eq!(src2.sample_rate(), pcm.sample_rate);
        assert_eq!(src1.total_duration(), src2.total_duration());
        // 16 stereo samples = 8 frames at 48_000 Hz = 166_666 ns.
        assert_eq!(src1.total_duration(), Some(Duration::from_nanos(166_666)));

        let out1: Vec<f32> = src1.collect();
        let out2: Vec<f32> = src2.collect();
        assert_eq!(out1, out2);
        assert_eq!(out1.len(), 16);
    }

    #[test]
    fn shared_pcm_source_loops_and_terminates_cleanly_when_empty() {
        use std::num::NonZero;
        use std::sync::Arc;
        use std::time::Duration;

        use rodio::Source;

        use super::{SharedPcmData, SharedPcmSource};

        let data = SharedPcmData {
            samples: Arc::from([0.25f32, -0.5, 0.75]),
            channels: NonZero::new(1).unwrap(),
            sample_rate: NonZero::new(44_100).unwrap(),
            duration: Duration::from_nanos(68_027),
        };
        let mut looped = SharedPcmSource::new(data, true);
        assert_eq!(looped.total_duration(), None);
        assert_eq!(looped.current_span_len(), None);
        let collected: Vec<f32> = (&mut looped).take(8).collect();
        assert_eq!(
            collected,
            vec![0.25, -0.5, 0.75, 0.25, -0.5, 0.75, 0.25, -0.5]
        );

        let empty_data = SharedPcmData {
            samples: Arc::from([]),
            channels: NonZero::new(2).unwrap(),
            sample_rate: NonZero::new(48_000).unwrap(),
            duration: Duration::ZERO,
        };
        for is_looped in [false, true] {
            let mut empty_src = SharedPcmSource::new(empty_data.clone(), is_looped);
            assert_eq!(empty_src.current_span_len(), Some(0));
            assert_eq!(empty_src.total_duration(), Some(Duration::ZERO));
            assert_eq!(empty_src.size_hint(), (0, Some(0)));
            assert_eq!(empty_src.next(), None);
        }
    }

    #[test]
    fn try_decode_shared_pcm_enforces_max_samples_limit_and_handles_format_changes() {
        use std::num::NonZero;

        use super::{SharedDecodeOutcome, SharedPcmSource, try_decode_shared_pcm};

        let ch1 = NonZero::new(1).unwrap();
        let ch2 = NonZero::new(2).unwrap();
        let sr1 = NonZero::new(44_100).unwrap();
        let sr2 = NonZero::new(22_050).unwrap();

        let exact_src = MultiSpanTestSource {
            spans: vec![(ch1, sr1, vec![0.1, 0.2, 0.3, 0.4])],
            span_idx: 0,
            pos: 0,
        };
        match try_decode_shared_pcm(exact_src, 4) {
            SharedDecodeOutcome::Decoded(pcm) => assert_eq!(pcm.samples.len(), 4),
            SharedDecodeOutcome::ExceededLimit => panic!("len == max_samples should succeed"),
        }

        let over_src = MultiSpanTestSource {
            spans: vec![(ch1, sr1, vec![0.1, 0.2, 0.3, 0.4, 0.5])],
            span_idx: 0,
            pos: 0,
        };
        assert!(matches!(
            try_decode_shared_pcm(over_src, 4),
            SharedDecodeOutcome::ExceededLimit
        ));

        let dir = TempDirGuard::new("limit-wav");
        let wav_path = dir.path.join("eight.wav");
        fs::write(&wav_path, minimal_pcm_wav_bytes()).unwrap();
        let wav_decoder = open_audio_decoder(&wav_path).unwrap();
        assert!(matches!(
            try_decode_shared_pcm(wav_decoder, 7),
            SharedDecodeOutcome::ExceededLimit
        ));

        // Multi-span source whose second span switches channels and sample rate.
        let multi_span = MultiSpanTestSource {
            spans: vec![
                (ch1, sr1, vec![0.25, 0.5]),
                (ch2, sr2, vec![-0.25, -0.25, 0.75, 0.75]),
            ],
            span_idx: 0,
            pos: 0,
        };
        let pcm = match try_decode_shared_pcm(multi_span, 64) {
            SharedDecodeOutcome::Decoded(pcm) => pcm,
            SharedDecodeOutcome::ExceededLimit => panic!("resampled multi-span should fit"),
        };
        assert_eq!(pcm.channels, ch1);
        assert_eq!(pcm.sample_rate, sr1);
        assert!(pcm.samples.len() > 2);
        let played: Vec<f32> = SharedPcmSource::new(pcm, false).collect();
        assert!(!played.is_empty());
    }

    fn decode_for_cache(
        path: &std::path::Path,
        max: usize,
    ) -> Result<super::SharedDecodeOutcome, String> {
        Ok(super::try_decode_shared_pcm(open_audio_decoder(path)?, max))
    }

    #[test]
    fn pcm_cache_hits_without_reopening_and_evicts_the_least_recent_clip() {
        let dir = TempDirGuard::new("pcm-cache-lru");
        let paths = ["a.wav", "b.wav", "c.wav"].map(|name| dir.path.join(name));
        for path in &paths {
            fs::write(path, pcm_wav_bytes(&[1000; 4], 1, 48_000)).unwrap();
        }
        let [a, b, c] = &paths;
        let mut cache = super::PcmCache::new(4, 2 * 4 * size_of::<f32>(), 8);
        cache.get_or_decode(a, decode_for_cache).unwrap().unwrap();
        cache.get_or_decode(b, decode_for_cache).unwrap().unwrap();
        cache
            .get_or_decode(a, |_, _| panic!("hit reopened the file"))
            .unwrap()
            .unwrap();
        cache.get_or_decode(c, decode_for_cache).unwrap().unwrap();
        cache
            .get_or_decode(a, |_, _| panic!("recent entry was evicted"))
            .unwrap()
            .unwrap();

        let mut decoded = false;
        cache
            .get_or_decode(b, |path, max| {
                decoded = true;
                decode_for_cache(path, max)
            })
            .unwrap()
            .unwrap();
        assert!(
            decoded,
            "least recently used entry should have been evicted"
        );
    }

    #[test]
    fn pcm_cache_invalidates_modified_files_and_budgets_playing_old_versions() {
        use std::fs::{FileTimes, OpenOptions};
        use std::time::Duration;

        let dir = TempDirGuard::new("pcm-cache-modified");
        let path = dir.path.join("mutable.wav");
        let mut cache = super::PcmCache::new(4, 4 * size_of::<f32>(), 8);
        fs::write(&path, pcm_wav_bytes(&[1000; 4], 1, 48_000)).unwrap();
        let old_mtime = fs::metadata(&path).unwrap().modified().unwrap();
        let playing = cache
            .get_or_decode(&path, decode_for_cache)
            .unwrap()
            .unwrap();

        fs::write(&path, pcm_wav_bytes(&[-1000; 4], 1, 48_000)).unwrap();
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(old_mtime + Duration::from_secs(10)))
            .unwrap();
        let mut decoded = false;
        assert!(
            cache
                .get_or_decode(&path, |path, max| {
                    decoded = true;
                    decode_for_cache(path, max)
                })
                .unwrap()
                .is_none()
        );
        assert!(
            decoded,
            "modified file should be decoded even when its length is unchanged"
        );
        assert!(playing.samples.iter().all(|sample| *sample > 0.0));
        drop(playing);
        let latest = cache
            .get_or_decode(&path, decode_for_cache)
            .unwrap()
            .unwrap();
        assert!(latest.samples.iter().all(|sample| *sample < 0.0));
    }

    #[test]
    fn pcm_cache_rejects_samples_when_file_changes_during_decode() {
        let dir = TempDirGuard::new("pcm-cache-decode-race");
        let path = dir.path.join("mutable.wav");
        fs::write(&path, pcm_wav_bytes(&[1000; 4], 1, 48_000)).unwrap();
        let mut cache = super::PcmCache::new(8, 8 * size_of::<f32>(), 8);
        assert!(
            cache
                .get_or_decode(&path, |path, max| {
                    let pcm = decode_for_cache(path, max)?;
                    fs::write(path, pcm_wav_bytes(&[-1000; 8], 1, 48_000)).unwrap();
                    Ok(pcm)
                })
                .unwrap()
                .is_none()
        );
        let latest = cache
            .get_or_decode(&path, decode_for_cache)
            .unwrap()
            .unwrap();
        assert_eq!(latest.samples.len(), 8);
        assert!(latest.samples.iter().all(|sample| *sample < 0.0));
    }

    #[test]
    fn oversized_files_keep_streaming_without_repeated_cache_probe() {
        let dir = TempDirGuard::new("pcm-cache-large-bypass");
        let path = dir.path.join("long.wav");
        fs::write(&path, pcm_wav_bytes(&[1000; 8], 1, 48_000)).unwrap();
        let mut cache = super::PcmCache::new(4, 8 * size_of::<f32>(), 8);
        assert!(
            cache
                .get_or_decode(&path, decode_for_cache)
                .unwrap()
                .is_none()
        );
        assert!(
            cache
                .get_or_decode(&path, |_, _| panic!("repeated oversized decoder probe"))
                .unwrap()
                .is_none()
        );

        let (mixer, mut output) =
            rodio::mixer::mixer(1.try_into().unwrap(), 48_000.try_into().unwrap());
        let player = rodio::Player::connect_new(&mixer);
        super::append_streaming(&player, &path, true, None).unwrap();
        let non_silent = (0..64)
            .filter_map(|_| output.next())
            .filter(|sample| sample.abs() > 0.001)
            .count();
        assert!(
            non_silent > 8,
            "oversized source should decode past the first loop"
        );
        assert!(!player.empty());
    }

    #[test]
    fn rodio_completion_notification_follows_player_empty_and_respects_loops() {
        use std::sync::{Arc, mpsc};

        let dir = TempDirGuard::new("completion-rodio");
        let path = dir.path.join("clip.wav");
        fs::write(&path, pcm_wav_bytes(&[1500; 8], 1, 48_000)).unwrap();
        let super::SharedDecodeOutcome::Decoded(data) = decode_for_cache(&path, 16).unwrap() else {
            panic!("expected an eight-sample clip");
        };
        let (mixer, mut output) = rodio::mixer::mixer(data.channels, data.sample_rate);
        for looped in [false, true] {
            let player = Arc::new(rodio::Player::connect_new(&mixer));
            let weak_player = Arc::downgrade(&player);
            let (tx, rx) = mpsc::channel();
            let wake: super::AudioWaker = Arc::new(move || {
                tx.send(weak_player.upgrade().is_some_and(|player| player.empty()))
                    .unwrap();
            });
            super::append_playback_source(
                &player,
                super::SharedPcmSource::new(data.clone(), looped),
                Some(&wake),
            );
            for _ in 0..128 {
                let _ = output.next();
            }

            if looped {
                assert!(rx.try_recv().is_err(), "a loop iteration is not completion");
                player.stop();
                for _ in 0..512 {
                    let _ = output.next();
                }
            }
            assert!(
                rx.try_recv().unwrap(),
                "completion must observe an empty player"
            );
            assert!(rx.try_recv().is_err(), "a source sends only one completion");
        }
    }

    #[test]
    fn shared_pcm_plays_concurrently_on_multiple_in_memory_mixers() {
        use std::num::NonZero;

        use rodio::Player;
        use rodio::mixer::mixer;

        use super::{SharedDecodeOutcome, SharedPcmSource, try_decode_shared_pcm};

        let dir = TempDirGuard::new("multi-mixer");
        let wav_path = dir.path.join("stereo.wav");
        let raw_samples: Vec<i16> = (0..64).map(|i| ((i % 16) - 8) * 1500).collect();
        fs::write(&wav_path, pcm_wav_bytes(&raw_samples, 2, 48_000)).unwrap();

        let decoder = open_audio_decoder(&wav_path).unwrap();
        let pcm = match try_decode_shared_pcm(decoder, 1024) {
            SharedDecodeOutcome::Decoded(pcm) => pcm,
            SharedDecodeOutcome::ExceededLimit => panic!("expected decoded"),
        };

        let channels = NonZero::new(2).unwrap();
        let sample_rate = NonZero::new(48_000).unwrap();
        let (mixer_a, mut out_a) = mixer(channels, sample_rate);
        let (mixer_b, mut out_b) = mixer(channels, sample_rate);

        let player_a = Player::connect_new(&mixer_a);
        let player_b = Player::connect_new(&mixer_b);
        player_a.append(SharedPcmSource::new(pcm.clone(), false));
        player_b.append(SharedPcmSource::new(pcm.clone(), false));

        // Pull samples until both players report empty (bounded to avoid infinite loop on regression).
        let max_pulls = pcm.samples.len() + 1024;
        let mut buf_a = Vec::with_capacity(pcm.samples.len() + 16);
        let mut buf_b = Vec::with_capacity(pcm.samples.len() + 16);
        for _ in 0..max_pulls {
            if player_a.empty() && player_b.empty() {
                break;
            }
            buf_a.push(out_a.next().unwrap_or(0.0));
            buf_b.push(out_b.next().unwrap_or(0.0));
        }

        assert_eq!(buf_a, buf_b);
        assert!(buf_a.iter().any(|&s| s.abs() > 0.0));
        assert!(player_a.empty());
        assert!(player_b.empty());
    }
}
