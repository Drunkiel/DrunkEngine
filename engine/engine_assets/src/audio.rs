//! Sounds: files that are decoded when they are used for the first time.

use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use engine_project::storage;
use symphonia::core::{
    codecs::audio::AudioDecoderOptions,
    errors::Error,
    formats::{TrackType, probe::Hint},
    io::MediaSourceStream,
};

use crate::AssetId;

/// The samples of a sound.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioData {
    /// 1 or 2. Of files with more, the first two are used.
    pub channels: usize,
    /// Samples per second.
    pub rate: u32,
    /// Those of all channels for each moment, one after another.
    pub samples: Vec<i16>,
}

impl AudioData {
    /// Reads a whole file.
    fn read(path: &Path) -> Result<Self, String> {
        let file = storage::read(path).map_err(|error| error.to_string())?;
        let stream = MediaSourceStream::new(Box::new(Cursor::new(file)), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension() {
            hint.with_extension(&extension.to_string_lossy());
        }
        let mut format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(|error| error.to_string())?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or("there is no sound in it")?;
        let id = track.id;
        let parameters = track.codec_params.as_ref();
        let parameters = parameters
            .and_then(|parameters| parameters.audio())
            .ok_or("the kind of sound is unknown")?;
        let mut decoder = symphonia::default::get_codecs()
            .make_audio_decoder(parameters, &AudioDecoderOptions::default())
            .map_err(|error| error.to_string())?;

        let mut data = Self {
            channels: 0,
            rate: 0,
            samples: Vec::new(),
        };
        let mut part: Vec<i16> = Vec::new();
        loop {
            let packet = match format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) | Err(Error::ResetRequired) => break,
                // What was read before a damaged end can still be used.
                Err(_) if !data.samples.is_empty() => break,
                Err(error) => return Err(error.to_string()),
            };
            if packet.track_id != id {
                continue;
            }
            let decoded = match decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
                Err(error) => return Err(error.to_string()),
            };
            let count = decoded.spec().channels().count();
            if count == 0 {
                continue;
            }
            data.rate = decoded.spec().rate();
            data.channels = count.min(2);
            decoded.copy_to_vec_interleaved(&mut part);
            let kept = part
                .chunks_exact(count)
                .flat_map(|frame| &frame[..data.channels]);
            data.samples.extend(kept);
        }
        if data.samples.is_empty() || data.rate == 0 {
            return Err("there is no sound in it".to_owned());
        }
        data.samples.shrink_to_fit();
        Ok(data)
    }

    /// The number of moments with samples.
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }

    /// In seconds.
    pub fn length(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }
}

/// A file with a sound.
#[derive(Debug)]
pub struct AudioClipAsset {
    pub id: AssetId,
    pub name: String,
    pub path: PathBuf,
    is_loading: AtomicBool,
    data: OnceLock<Result<AudioData, String>>,
}

impl AudioClipAsset {
    pub fn new(id: AssetId, name: String, path: PathBuf) -> Self {
        Self {
            id,
            name,
            path,
            is_loading: AtomicBool::new(false),
            data: OnceLock::new(),
        }
    }

    /// A sound that is not in a file.
    pub fn from_data(id: AssetId, name: &str, data: AudioData) -> Self {
        let clip = Self::new(id, name.to_owned(), PathBuf::new());
        let _ = clip.data.set(Ok(data));
        clip
    }

    /// The samples. Waits until the file is decoded.
    pub fn data(&self) -> Result<&AudioData, &str> {
        let read = || {
            let result = AudioData::read(&self.path);
            if let Err(error) = &result {
                log::error!("could not read {}: {error}", self.path.display());
            }
            result
        };
        self.data.get_or_init(read).as_ref().map_err(String::as_str)
    }

    /// The samples if they are there already. Never waits.
    pub fn loaded(&self) -> Option<Result<&AudioData, &str>> {
        let data = self.data.get()?;
        Some(data.as_ref().map_err(String::as_str))
    }

    /// Starts to decode the file in a thread, so that the game does not stop.
    pub fn load(self: &Arc<Self>) {
        if self.data.get().is_none() && !self.is_loading.swap(true, Ordering::Relaxed) {
            let clip = self.clone();
            std::thread::spawn(move || {
                let _ = clip.data();
            });
        }
    }
}
