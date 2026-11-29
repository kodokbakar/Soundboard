use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use rodio::Source;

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
