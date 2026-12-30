//! Components for sounds. `engine_audio` plays them.

use bevy_ecs::component::Component;
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use engine_assets::AssetId;

pub const AUDIO_SOURCE: &str = "engine.audio_source";
pub const AUDIO_LISTENER: &str = "engine.audio_listener";

/// A field of a component that refers to a sound. 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct AudioClipReference(pub AssetId);

/// How a sound becomes quieter with the distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum AudioRolloff {
    /// As in reality: half as loud at twice the minimum distance.
    #[default]
    Logarithmic,
    /// Silent at the maximum distance.
    Linear,
}

/// Attribute of text fields with the name of a group in the Audio Mixer.
#[derive(Clone, Copy, Debug, Reflect)]
pub struct MixerGroupName;

/// Plays a sound at the place of its object.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct AudioSource {
    pub enabled: bool,
    pub clip: AudioClipReference,
    /// The group in the Audio Mixer that it goes into.
    #[reflect(@MixerGroupName)]
    pub output: String,
    /// Starts the clip when the object becomes active.
    pub play_on_awake: bool,
    /// Starts the clip again at its end.
    pub looping: bool,
    pub mute: bool,
    #[reflect(@0.0..=1.0_f32)]
    pub volume: f32,
    /// How fast and high the sound is. 1 is as in the file.
    #[reflect(@0.0..=3.0_f32)]
    pub pitch: f32,
    /// -1 is left and 1 is right. Only for the part that is not in 3D.
    #[reflect(@-1.0..=1.0_f32)]
    pub stereo_pan: f32,
    /// 0 sounds the same everywhere, and 1 comes from the place of the object.
    #[reflect(@0.0..=1.0_f32)]
    pub spatial_blend: f32,
    /// In 3D: the sound does not get louder when it is nearer than this.
    #[reflect(@0.0..=10_000.0_f32)]
    pub min_distance: f32,
    /// In 3D: the sound does not get quieter when it is further away than this.
    #[reflect(@0.0..=100_000.0_f32)]
    pub max_distance: f32,
    pub rolloff: AudioRolloff,
}

impl Default for AudioSource {
    fn default() -> Self {
        Self {
            enabled: true,
            clip: AudioClipReference::default(),
            output: "Master".to_owned(),
            play_on_awake: true,
            looping: false,
            mute: false,
            volume: 1.0,
            pitch: 1.0,
            stereo_pan: 0.0,
            spatial_blend: 0.0,
            min_distance: 1.0,
            max_distance: 500.0,
            rolloff: AudioRolloff::Logarithmic,
        }
    }
}

/// Where sounds are heard. Without one, that is the camera of the game.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct AudioListener {
    pub enabled: bool,
}

impl Default for AudioListener {
    fn default() -> Self {
        Self { enabled: true }
    }
}
