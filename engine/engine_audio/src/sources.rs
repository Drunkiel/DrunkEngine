//! The Audio Sources of the running game.

use std::collections::HashMap;

use bevy_ecs::{entity::Entity, resource::Resource, world::World};
use engine_project::sections::{Echo, MixerGroup, MixerSettings, Reverb};
use engine_scene::{
    GameObject, Scene,
    assets::Assets,
    audio::{AudioClipReference, AudioListener, AudioRolloff, AudioSource},
    components::{Camera, Transform},
    glam::{Mat4, Vec3},
    is_active,
};

use crate::{SharedMixer, VoiceId, VoiceSettings};

/// How much of a sound the other ear hears if it comes from one side.
const OTHER_EAR: f32 = 0.2;

#[derive(Debug, Default)]
struct Playing {
    /// The clip of the Audio Source.
    main: Option<VoiceId>,
    is_paused: bool,
    /// Those of `PlayOneShot`, with their own volume.
    shots: Vec<(VoiceId, f32)>,
}

/// The sounds of the running game.
#[derive(Resource, Debug)]
pub struct Audio {
    mixer: SharedMixer,
    /// Audio Sources that are active and enabled.
    sources: HashMap<Entity, Playing>,
    /// That of the project.
    volume: f32,
    /// `AudioListener.volume` in scripts.
    pub listener_volume: f32,
    /// `AudioListener.pause` in scripts.
    pub is_paused: bool,
    /// Those of the project.
    groups: MixerSettings,
    /// What scripts have changed in the groups.
    changes: Vec<(String, MixerValue, f32)>,
}

/// What scripts can change in a group of the mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerValue {
    /// In decibels.
    Volume,
    Mute,
    /// In Hz, or 0 for none.
    LowPass,
    HighPass,
    /// From 0 to 1.
    Echo,
    Reverb,
}

impl MixerValue {
    pub const ALL: [Self; 6] = [
        Self::Volume,
        Self::Mute,
        Self::LowPass,
        Self::HighPass,
        Self::Echo,
        Self::Reverb,
    ];

    fn read(self, group: &MixerGroup) -> f32 {
        let effects = &group.effects;
        match self {
            Self::Volume => group.volume,
            Self::Mute => f32::from(u8::from(group.mute)),
            Self::LowPass => effects.low_pass.unwrap_or(0.0),
            Self::HighPass => effects.high_pass.unwrap_or(0.0),
            Self::Echo => effects.echo.map_or(0.0, |echo| echo.amount),
            Self::Reverb => effects.reverb.map_or(0.0, |reverb| reverb.amount),
        }
    }

    fn write(self, group: &mut MixerGroup, value: f32) {
        let effects = &mut group.effects;
        let is_on = value > 0.0;
        match self {
            Self::Volume => group.volume = value,
            Self::Mute => group.mute = is_on,
            Self::LowPass => effects.low_pass = is_on.then_some(value),
            Self::HighPass => effects.high_pass = is_on.then_some(value),
            Self::Echo => {
                let old = effects.echo.unwrap_or_default();
                effects.echo = is_on.then_some(Echo {
                    amount: value,
                    ..old
                });
            }
            Self::Reverb => {
                let old = effects.reverb.unwrap_or_default();
                effects.reverb = is_on.then_some(Reverb {
                    amount: value,
                    ..old
                });
            }
        }
    }
}

impl Audio {
    /// Sets the groups of the project.
    pub fn set_groups(&mut self, groups: &MixerSettings) {
        if self.groups != *groups {
            self.groups = groups.clone();
        }
    }

    /// The groups with the changes of scripts.
    fn changed_groups(&self) -> MixerSettings {
        let mut result = self.groups.clone();
        for (name, kind, value) in &self.changes {
            if let Some(group) = result.groups.iter_mut().find(|group| group.name == *name) {
                kind.write(group, *value);
            }
        }
        result
    }

    /// A value of a group, or 0 if there is none with this name.
    pub fn group_value(&self, name: &str, kind: MixerValue) -> f32 {
        let groups = self.changed_groups().groups;
        let group = groups.iter().find(|group| group.name == name);
        group.map_or(0.0, |group| kind.read(group))
    }

    /// Changes a value of a group until the game stops.
    pub fn set_group_value(&mut self, name: &str, kind: MixerValue, value: f32) {
        if !self.groups.groups.iter().any(|group| group.name == name) {
            log::warn!("the Audio Mixer has no group `{name}`");
            return;
        }
        let is_same = |(other, other_kind, _): &&mut (String, MixerValue, f32)| {
            other == name && *other_kind == kind
        };
        match self.changes.iter_mut().find(is_same) {
            Some(change) => change.2 = value,
            None => self.changes.push((name.to_owned(), kind, value)),
        }
    }

    /// Call when the game starts.
    pub fn start(world: &mut World, mixer: SharedMixer, volume: f32, groups: MixerSettings) {
        mixer.lock().stop_game();
        world.insert_resource(Self {
            mixer,
            sources: HashMap::new(),
            volume,
            listener_volume: 1.0,
            is_paused: false,
            groups,
            changes: Vec::new(),
        });
    }

    /// Call when the game ends.
    pub fn stop(world: &mut World) {
        if let Some(audio) = world.remove_resource::<Self>() {
            let mut mixer = audio.mixer.lock();
            mixer.stop_game();
            mixer.volume = 1.0;
        }
    }

    /// Ends all sounds of the objects, for example because another scene is opened. What scripts
    /// have changed stays.
    pub fn stop_sounds(world: &mut World) {
        if let Some(mut audio) = world.get_resource_mut::<Self>() {
            audio.sources.clear();
            audio.mixer.lock().stop_game();
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    /// Starts and stops sounds, and moves them with their objects. Call after all scripts.
    pub fn update(scene: &mut Scene) {
        let world = scene.world_mut();
        let sources: Vec<_> = world
            .query_filtered::<(Entity, &AudioSource), bevy_ecs::query::With<GameObject>>()
            .iter(world)
            .map(|(entity, source)| (entity, source.clone()))
            .collect();
        let active: HashMap<_, _> = sources
            .into_iter()
            .filter(|(entity, source)| source.enabled && is_active(world, *entity))
            .collect();
        for (entity, source) in &active {
            let is_new = world
                .get_resource::<Self>()
                .is_some_and(|audio| !audio.sources.contains_key(entity));
            if is_new && source.play_on_awake {
                Self::play(world, *entity);
            }
        }
        let ears = ears(world);
        let Some(mut audio) = world.remove_resource::<Self>() else {
            return;
        };
        {
            let mut mixer = audio.mixer.lock();
            mixer.volume = (audio.volume * audio.listener_volume).clamp(0.0, 1.0);
            mixer.is_paused = audio.is_paused;
            mixer.set_groups(&audio.changed_groups());
            audio.sources.retain(|entity, playing| {
                playing.main = playing.main.filter(|voice| mixer.is_active(*voice));
                playing.shots.retain(|(voice, _)| mixer.is_active(*voice));
                let Some(source) = active.get(entity) else {
                    let voices = playing.shots.iter().map(|(voice, _)| *voice);
                    for voice in voices.chain(playing.main) {
                        mixer.stop(voice);
                    }
                    return false;
                };
                let settings = VoiceSettings {
                    group: mixer.group(&source.output),
                    ..settings(source, Transform::world_matrix(world, *entity), ears)
                };
                if let Some(voice) = playing.main {
                    mixer.set_settings(voice, settings);
                }
                for (voice, volume) in &playing.shots {
                    mixer.set_settings(*voice, one_shot(settings, *volume));
                }
                true
            });
        }
        world.insert_resource(audio);
    }

    /// Plays the clip of an Audio Source from the start, or goes on if it is paused.
    pub fn play(world: &mut World, entity: Entity) {
        Self::with(world, entity, |audio, source, settings, clip| {
            let mut mixer = audio.mixer.lock();
            let playing = audio.sources.entry(entity).or_default();
            if let Some(voice) = playing.main.take() {
                if playing.is_paused && mixer.is_active(voice) {
                    mixer.set_paused(voice, false);
                    (playing.main, playing.is_paused) = (Some(voice), false);
                    return;
                }
                mixer.stop(voice);
            }
            playing.is_paused = false;
            playing.main = clip(source.clip).map(|clip| mixer.play(clip, settings));
        });
    }

    /// Plays another clip on top of what an Audio Source is playing.
    pub fn play_one_shot(
        world: &mut World,
        entity: Entity,
        reference: AudioClipReference,
        volume: f32,
    ) {
        Self::with(world, entity, |audio, _, settings, clip| {
            if let Some(clip) = clip(reference) {
                let voice = audio.mixer.lock().play(clip, one_shot(settings, volume));
                let playing = audio.sources.entry(entity).or_default();
                playing.shots.push((voice, volume));
            }
        });
    }

    fn with(
        world: &mut World,
        entity: Entity,
        run: impl FnOnce(
            &mut Self,
            &AudioSource,
            VoiceSettings,
            &dyn Fn(
                AudioClipReference,
            )
                -> Option<std::sync::Arc<engine_scene::engine_assets::AudioClipAsset>>,
        ),
    ) {
        let Some(source) = world.get::<AudioSource>(entity).cloned() else {
            return;
        };
        if !source.enabled || !is_active(world, entity) {
            log::warn!("cannot play an Audio Source that is not active");
            return;
        }
        let assets = world.resource::<Assets>().clone();
        let clip = |reference: AudioClipReference| assets.audio(reference.0).cloned();
        let settings = settings(&source, Transform::world_matrix(world, entity), ears(world));
        if let Some(mut audio) = world.get_resource_mut::<Self>() {
            let settings = VoiceSettings {
                group: audio.mixer.lock().group(&source.output),
                ..settings
            };
            run(&mut audio, &source, settings, &clip);
        }
    }

    /// Ends all sounds of an Audio Source.
    pub fn stop_source(&mut self, entity: Entity) {
        if let Some(playing) = self.sources.get_mut(&entity) {
            let mut mixer = self.mixer.lock();
            let shots = playing.shots.drain(..).map(|(voice, _)| voice);
            for voice in shots.chain(playing.main.take()) {
                mixer.stop(voice);
            }
            playing.is_paused = false;
        }
    }

    /// Stops the clip where it is, or lets it go on.
    pub fn set_source_paused(&mut self, entity: Entity, is_paused: bool) {
        if let Some(playing) = self.sources.get_mut(&entity)
            && let Some(voice) = playing.main
        {
            playing.is_paused = is_paused;
            self.mixer.lock().set_paused(voice, is_paused);
        }
    }

    /// False while it is paused.
    pub fn is_playing(&self, entity: Entity) -> bool {
        self.sources.get(&entity).is_some_and(|playing| {
            let mixer = self.mixer.lock();
            let is_main = !playing.is_paused && playing.main.is_some_and(|v| mixer.is_active(v));
            is_main
                || playing
                    .shots
                    .iter()
                    .any(|(voice, _)| mixer.is_active(*voice))
        })
    }

    /// Where the clip of an Audio Source is, in seconds.
    pub fn time(&self, entity: Entity) -> f32 {
        let voice = self.sources.get(&entity).and_then(|playing| playing.main);
        let time = voice.and_then(|voice| self.mixer.lock().time(voice));
        time.unwrap_or(0.0)
    }

    pub fn set_time(&mut self, entity: Entity, time: f32) {
        if let Some(voice) = self.sources.get(&entity).and_then(|playing| playing.main) {
            self.mixer.lock().set_time(voice, time);
        }
    }
}

/// Where sounds are heard: the Audio Listener, or the camera of the game without one.
fn ears(world: &mut World) -> Option<Mat4> {
    let mut listeners = world.query::<(Entity, &AudioListener)>();
    let listeners: Vec<_> = listeners
        .iter(world)
        .filter(|(_, listener)| listener.enabled)
        .map(|(entity, _)| entity)
        .collect();
    let mut found = listeners
        .into_iter()
        .find(|entity| is_active(world, *entity));
    if found.is_none() {
        let mut cameras: Vec<_> = world
            .query::<(Entity, &Camera)>()
            .iter(world)
            .map(|(entity, camera)| (entity, camera.priority))
            .collect();
        cameras.retain(|(entity, _)| is_active(world, *entity));
        found = cameras
            .into_iter()
            .max_by_key(|(_, priority)| *priority)
            .map(|(entity, _)| entity);
    }
    found.map(|entity| Transform::world_matrix(world, entity))
}

fn one_shot(settings: VoiceSettings, volume: f32) -> VoiceSettings {
    VoiceSettings {
        volume: settings.volume.map(|ear| ear * volume.max(0.0)),
        looping: false,
        ..settings
    }
}

/// How an Audio Source sounds at its place.
pub(crate) fn settings(source: &AudioSource, place: Mat4, ears: Option<Mat4>) -> VoiceSettings {
    let volume = if source.mute {
        0.0
    } else {
        source.volume.clamp(0.0, 1.0)
    };
    let blend = source.spatial_blend.clamp(0.0, 1.0);
    let mut side = source.stereo_pan.clamp(-1.0, 1.0) * (1.0 - blend);
    let mut loudness = 1.0;
    if blend > 0.0
        && let Some(ears) = ears
    {
        let offset = place.w_axis.truncate() - ears.w_axis.truncate();
        let distance = offset.length();
        let right = ears.x_axis.truncate().normalize_or_zero();
        // Without a jump when the sound goes through the listener.
        let near = (distance / source.min_distance.max(0.01)).min(1.0);
        side += offset.normalize_or(Vec3::ZERO).dot(right) * near * blend;
        loudness = 1.0 - blend + attenuation(source, distance) * blend;
    }
    let ear = |away: f32| 1.0 - away.clamp(0.0, 1.0) * (1.0 - OTHER_EAR * blend);
    VoiceSettings {
        volume: [ear(side), ear(-side)].map(|ear| ear * volume * loudness),
        mono: blend,
        pitch: source.pitch.clamp(0.0, 3.0),
        looping: source.looping,
        group: 0,
    }
}

/// How loud a sound is at a distance, from 0 to 1.
fn attenuation(source: &AudioSource, distance: f32) -> f32 {
    let min = source.min_distance.max(0.01);
    let max = source.max_distance.max(min + 0.01);
    match source.rolloff {
        AudioRolloff::Logarithmic => min / distance.clamp(min, max),
        AudioRolloff::Linear => 1.0 - ((distance - min) / (max - min)).clamp(0.0, 1.0),
    }
}
