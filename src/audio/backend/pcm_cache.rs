use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use super::{MAX_CACHED_CLIP_SAMPLES, SharedDecodeOutcome, SharedPcmData};

const MAX_RESIDENT_PCM_BYTES: usize = 24 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: SystemTime,
}

impl FileStamp {
    fn read(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        if !metadata.is_file() {
            return None;
        }
        Some(Self {
            len: metadata.len(),
            modified: metadata.modified().ok()?,
        })
    }
}

enum Clip {
    Pcm(SharedPcmData),
    TooLarge,
}

impl Clip {
    fn bytes(&self) -> usize {
        match self {
            Self::Pcm(data) => pcm_bytes(data),
            Self::TooLarge => 0,
        }
    }

    fn is_playing(&self) -> bool {
        match self {
            Self::Pcm(data) => Arc::strong_count(&data.samples) > 1,
            Self::TooLarge => false,
        }
    }
}

fn pcm_bytes(data: &SharedPcmData) -> usize {
    std::mem::size_of_val(&*data.samples)
}

struct CacheEntry {
    path: PathBuf,
    stamp: FileStamp,
    clip: Clip,
}

pub(super) struct PcmCache {
    entries: VecDeque<CacheEntry>,
    // Invalidated versions cannot be replayed, but still count toward the
    // budget while existing players hold them.
    retired: Vec<SharedPcmData>,
    resident_bytes: usize,
    max_samples: usize,
    max_bytes: usize,
    max_entries: usize,
}

impl Default for PcmCache {
    fn default() -> Self {
        Self::new(
            MAX_CACHED_CLIP_SAMPLES,
            MAX_RESIDENT_PCM_BYTES,
            MAX_CACHE_ENTRIES,
        )
    }
}

impl PcmCache {
    pub(super) fn new(max_samples: usize, max_bytes: usize, max_entries: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            retired: Vec::new(),
            resident_bytes: 0,
            max_samples,
            max_bytes,
            max_entries,
        }
    }

    pub(super) fn get_or_decode(
        &mut self,
        path: &Path,
        decode: impl FnOnce(&Path, usize) -> Result<SharedDecodeOutcome, String>,
    ) -> Result<Option<SharedPcmData>, String> {
        let stamp = FileStamp::read(path);
        if let Some(index) = self.entries.iter().position(|entry| entry.path == path) {
            let entry = self.entries.remove(index).expect("cache entry was found");
            if stamp == Some(entry.stamp) {
                let pcm = match &entry.clip {
                    Clip::Pcm(data) => Some(data.clone()),
                    Clip::TooLarge => None,
                };
                self.entries.push_back(entry);
                return Ok(pcm);
            }

            if entry.clip.is_playing() {
                let Clip::Pcm(data) = entry.clip else {
                    unreachable!("a streaming marker cannot be playing as cached PCM");
                };
                self.retired.push(data);
            } else {
                self.resident_bytes -= entry.clip.bytes();
            }
        }

        let Some(stamp) = stamp else {
            return Ok(None);
        };
        self.retired.retain(|data| {
            let playing = Arc::strong_count(&data.samples) > 1;
            if !playing {
                self.resident_bytes -= pcm_bytes(data);
            }
            playing
        });

        let clip = match decode(path, self.max_samples)? {
            SharedDecodeOutcome::Decoded(data) => Clip::Pcm(data),
            SharedDecodeOutcome::ExceededLimit => Clip::TooLarge,
        };
        // A file that changed while decoding must be opened afresh to play.
        let bytes = clip.bytes();
        if Some(stamp) != FileStamp::read(path) || !self.make_room(bytes) {
            return Ok(None);
        }

        let pcm = match &clip {
            Clip::Pcm(data) => Some(data.clone()),
            Clip::TooLarge => None,
        };
        self.resident_bytes += bytes;
        self.entries.push_back(CacheEntry {
            path: path.to_path_buf(),
            stamp,
            clip,
        });
        Ok(pcm)
    }

    fn make_room(&mut self, bytes: usize) -> bool {
        if bytes > self.max_bytes {
            return false;
        }
        while self.resident_bytes > self.max_bytes - bytes
            || self.entries.len() + self.retired.len() >= self.max_entries
        {
            let Some(index) = self
                .entries
                .iter()
                .position(|entry| !entry.clip.is_playing())
            else {
                return false;
            };
            let entry = self.entries.remove(index).expect("cache entry was found");
            self.resident_bytes -= entry.clip.bytes();
        }
        true
    }
}
