//! Adds the sounds that are playing together.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use engine_project::sections::MixerSettings;
use engine_scene::engine_assets::{AudioClipAsset, AudioData};

use crate::bus::{self, Bus};

/// Identifies a sound that is playing. Every one gets another id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VoiceId(u64);

/// How a sound is played. Can change while it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceSettings {
    /// For the left and the right ear.
    pub volume: [f32; 2],
    /// How much a sound with two channels is played as if it had one, from 0 to 1.
    pub mono: f32,
    /// 2 is twice as fast and high.
    pub pitch: f32,
    pub looping: bool,
    /// The place of the group that it goes into. See [`Mixer::group`].
    pub group: usize,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            volume: [1.0; 2],
            mono: 0.0,
            pitch: 1.0,
            looping: false,
            group: 0,
        }
    }
}

#[derive(Debug)]
struct Voice {
    id: VoiceId,
    clip: Arc<AudioClipAsset>,
    settings: VoiceSettings,
    /// What was used last. Sudden changes of the volume could be heard.
    volume: [f32; 2],
    /// In samples of the clip.
    position: f64,
    is_paused: bool,
    is_finished: bool,
    /// Belongs to the editor, and plays also while the game is paused.
    is_preview: bool,
}

/// All sounds that are playing.
#[derive(Debug)]
pub struct Mixer {
    voices: Vec<Voice>,
    groups: MixerSettings,
    buses: Vec<Bus>,
    /// For sounds that nobody hears. Its memory is used again.
    silent: Vec<[f32; 2]>,
    next_id: u64,
    /// For everything, from 0 to 1.
    pub volume: f32,
    used_volume: f32,
    /// Stops the sounds of the game where they are.
    pub is_paused: bool,
}

impl Default for Mixer {
    fn default() -> Self {
        let groups = MixerSettings::default();
        let mut buses = Vec::new();
        bus::update(&mut buses, &groups);
        Self {
            voices: Vec::new(),
            groups,
            buses,
            silent: Vec::new(),
            next_id: 1,
            volume: 1.0,
            used_volume: 1.0,
            is_paused: false,
        }
    }
}

impl Mixer {
    /// Starts a sound. It begins once its file is decoded.
    pub fn play(&mut self, clip: Arc<AudioClipAsset>, settings: VoiceSettings) -> VoiceId {
        self.start(clip, settings, false)
    }

    /// Starts a sound that does not belong to the game.
    pub fn play_preview(&mut self, clip: Arc<AudioClipAsset>) -> VoiceId {
        self.start(clip, VoiceSettings::default(), true)
    }

    fn start(
        &mut self,
        clip: Arc<AudioClipAsset>,
        settings: VoiceSettings,
        is_preview: bool,
    ) -> VoiceId {
        clip.load();
        let id = VoiceId(self.next_id);
        self.next_id += 1;
        self.voices.push(Voice {
            id,
            clip,
            settings,
            volume: settings.volume,
            position: 0.0,
            is_paused: false,
            is_finished: false,
            is_preview,
        });
        id
    }

    fn voice(&mut self, id: VoiceId) -> Option<&mut Voice> {
        self.voices.iter_mut().find(|voice| voice.id == id)
    }

    pub fn stop(&mut self, id: VoiceId) {
        self.voices.retain(|voice| voice.id != id);
    }

    /// Ends all sounds of the game.
    pub fn stop_game(&mut self) {
        self.voices.retain(|voice| voice.is_preview);
        self.is_paused = false;
        // Also their echoes.
        self.buses.clear();
        bus::update(&mut self.buses, &self.groups);
    }

    /// Changes the groups that sounds go through.
    pub fn set_groups(&mut self, groups: &MixerSettings) {
        if self.groups != *groups {
            self.groups = groups.clone();
            bus::update(&mut self.buses, groups);
        }
    }

    /// The place of a group. The first one if there is none with this name.
    pub fn group(&self, name: &str) -> usize {
        let mut buses = self.buses.iter();
        buses.position(|bus| bus.name == name).unwrap_or(0)
    }

    /// The highest samples of every group lately.
    pub fn levels(&self) -> Vec<[f32; 2]> {
        self.buses.iter().map(|bus| bus.level).collect()
    }

    pub fn set_settings(&mut self, id: VoiceId, settings: VoiceSettings) {
        if let Some(voice) = self.voice(id) {
            voice.settings = settings;
        }
    }

    pub fn set_paused(&mut self, id: VoiceId, is_paused: bool) {
        if let Some(voice) = self.voice(id) {
            voice.is_paused = is_paused;
        }
    }

    /// Whether a sound has not ended yet. True for one that is paused.
    pub fn is_active(&self, id: VoiceId) -> bool {
        let mut voices = self.voices.iter();
        voices.any(|voice| voice.id == id && !voice.is_finished)
    }

    /// Where a sound is, in seconds.
    pub fn time(&self, id: VoiceId) -> Option<f32> {
        let voice = self.voices.iter().find(|voice| voice.id == id)?;
        let data = voice.clip.loaded()?.ok()?;
        Some((voice.position / f64::from(data.rate)) as f32)
    }

    pub fn set_time(&mut self, id: VoiceId, time: f32) {
        if let Some(voice) = self.voice(id)
            && let Ok(data) = voice.clip.data()
        {
            let last = data.frames().saturating_sub(1) as f64;
            voice.position = (f64::from(time) * f64::from(data.rate)).clamp(0.0, last);
        }
    }

    pub fn has_voices(&self) -> bool {
        !self.voices.is_empty()
    }

    /// Forgets the sounds that have ended. Not done while mixing, because freeing memory
    /// could take too long there.
    pub fn remove_finished(&mut self) {
        self.voices.retain(|voice| !voice.is_finished);
    }

    /// Writes the next samples for the left and the right ear, `rate` of them per second.
    pub fn mix(&mut self, output: &mut [[f32; 2]], rate: u32) {
        output.fill([0.0; 2]);
        if output.is_empty() {
            return;
        }
        let is_paused = self.is_paused;
        for bus in &mut self.buses {
            bus.begin(output.len());
        }
        let mut silent = std::mem::take(&mut self.silent);
        for voice in &mut self.voices {
            if voice.is_paused || voice.is_finished || (is_paused && !voice.is_preview) {
                continue;
            }
            match voice.clip.loaded() {
                None => {}
                Some(Err(_)) => voice.is_finished = true,
                Some(Ok(_)) if voice.is_preview => voice.mix(output, rate),
                Some(Ok(_)) => {
                    let group = voice.settings.group.min(self.buses.len() - 1);
                    let bus = &mut self.buses[group];
                    if bus.takes_sounds {
                        voice.mix(&mut bus.samples, rate);
                    } else {
                        // Goes on, so that it is in time when it can be heard again.
                        silent.resize(output.len(), [0.0; 2]);
                        voice.mix(&mut silent, rate);
                    }
                }
            }
        }
        self.silent = silent;
        self.mix_groups(output, rate);
        let step = (self.volume - self.used_volume) / output.len() as f32;
        for [left, right] in output {
            self.used_volume += step;
            *left = (*left * self.used_volume).clamp(-1.0, 1.0);
            *right = (*right * self.used_volume).clamp(-1.0, 1.0);
        }
        self.used_volume = self.volume;
    }

    /// Sends every group to its parent, and the first one to the speakers.
    fn mix_groups(&mut self, output: &mut [[f32; 2]], rate: u32) {
        for index in (0..self.buses.len()).rev() {
            let bus = &mut self.buses[index];
            if self.is_paused {
                bus.level = [0.0; 2];
                continue;
            }
            bus.process(rate);
            let samples = std::mem::take(&mut bus.samples);
            let target = match bus.parent {
                Some(parent) => self.buses[parent].samples.as_mut_slice(),
                None => &mut *output,
            };
            for (target, sample) in target.iter_mut().zip(&samples) {
                target[0] += sample[0];
                target[1] += sample[1];
            }
            // Its memory is used again.
            self.buses[index].samples = samples;
        }
    }
}

impl Voice {
    fn mix(&mut self, output: &mut [[f32; 2]], rate: u32) {
        let clip = self.clip.clone();
        let Some(Ok(data)) = clip.loaded() else {
            return;
        };
        let frames = data.frames();
        let step =
            f64::from(self.settings.pitch.max(0.0)) * f64::from(data.rate) / f64::from(rate.max(1));
        let count = output.len() as f32;
        let change = [0, 1].map(|ear| (self.settings.volume[ear] - self.volume[ear]) / count);
        let mono = self.settings.mono.clamp(0.0, 1.0);
        for sample in output {
            if self.position >= frames as f64 {
                if !self.settings.looping {
                    self.is_finished = true;
                    return;
                }
                self.position %= frames as f64;
            }
            let index = self.position as usize;
            let part = (self.position - index as f64) as f32;
            let next = match index + 1 {
                next if next < frames => next,
                _ if self.settings.looping => 0,
                _ => index,
            };
            let (a, b) = (frame(data, index), frame(data, next));
            let ears = [0, 1].map(|ear| a[ear] + (b[ear] - a[ear]) * part);
            let middle = (ears[0] + ears[1]) / 2.0;
            for ear in 0..2 {
                self.volume[ear] += change[ear];
                sample[ear] += (ears[ear] + (middle - ears[ear]) * mono) * self.volume[ear];
            }
            self.position += step;
        }
        self.volume = self.settings.volume;
    }
}

fn frame(data: &AudioData, index: usize) -> [f32; 2] {
    let sample = |index: usize| f32::from(data.samples[index]) / 32768.0;
    if data.channels == 1 {
        [sample(index); 2]
    } else {
        [sample(index * 2), sample(index * 2 + 1)]
    }
}

/// A mixer that the game changes while another thread plays it.
#[derive(Clone, Debug, Default)]
pub struct SharedMixer(Arc<Mutex<Mixer>>);

impl SharedMixer {
    pub fn lock(&self) -> MutexGuard<'_, Mixer> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
