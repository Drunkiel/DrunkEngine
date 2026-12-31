//! Settings of the engine itself.
//!
//! They are used while the game is playing, except for anti-aliasing and tags, which nothing
//! reads yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::SettingsSection;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowMode {
    #[default]
    Windowed,
    /// A window without borders that covers the screen.
    Borderless,
    ExclusiveFullscreen,
}

/// Identity of the game and how its window opens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerSettings {
    pub company_name: String,
    pub product_name: String,
    pub version: String,
    pub window_mode: WindowMode,
    pub window_width: u32,
    pub window_height: u32,
    pub resizable: bool,
    pub run_in_background: bool,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            company_name: "DefaultCompany".to_owned(),
            product_name: "New Game".to_owned(),
            version: "0.1.0".to_owned(),
            window_mode: WindowMode::Windowed,
            window_width: 1920,
            window_height: 1080,
            resizable: true,
            run_in_background: false,
        }
    }
}

impl SettingsSection for PlayerSettings {
    const ID: &'static str = "player";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimeSettings {
    /// Seconds between two calls of FixedUpdate, and that the Step button advances
    /// the game.
    pub fixed_timestep: f64,
    /// Longest time in seconds that one frame may simulate.
    pub maximum_timestep: f64,
    pub time_scale: f64,
}

impl Default for TimeSettings {
    fn default() -> Self {
        Self {
            fixed_timestep: 0.02,
            maximum_timestep: 0.1,
            time_scale: 1.0,
        }
    }
}

impl SettingsSection for TimeSettings {
    const ID: &'static str = "time";
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiAliasing {
    #[default]
    Off,
    Msaa2x,
    Msaa4x,
    Msaa8x,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphicsSettings {
    pub vertical_sync: bool,
    /// Frames per second; 0 means no limit.
    pub frame_rate_limit: u32,
    pub anti_aliasing: AntiAliasing,
    pub shadows: ShadowDetail,
    /// How far from the camera there are shadows, in meters.
    pub shadow_distance: f32,
}

/// How exact shadows are. Better ones need more time and memory of the graphics card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowDetail {
    Off,
    Low,
    #[default]
    Medium,
    High,
}

impl ShadowDetail {
    /// The width of a shadow map in pixels, or `None` without shadows.
    pub fn resolution(self) -> Option<u32> {
        match self {
            Self::Off => None,
            Self::Low => Some(1024),
            Self::Medium => Some(2048),
            Self::High => Some(4096),
        }
    }
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            vertical_sync: true,
            frame_rate_limit: 0,
            anti_aliasing: AntiAliasing::Off,
            shadows: ShadowDetail::Medium,
            shadow_distance: 80.0,
        }
    }
}

impl SettingsSection for GraphicsSettings {
    const ID: &'static str = "graphics";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicsSettings {
    /// Meters per second squared; Y points up.
    pub gravity: [f64; 3],
    /// More are more exact, for example in high stacks, but take more time.
    pub solver_iterations: u32,
    pub ignored_layers: IgnoredLayers,
}

/// Pairs of layers whose objects do not collide with each other.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IgnoredLayers(Vec<[u8; 2]>);

impl IgnoredLayers {
    pub fn collide(&self, a: u8, b: u8) -> bool {
        !self.0.contains(&[a.min(b), a.max(b)])
    }

    pub fn set_collide(&mut self, a: u8, b: u8, collide: bool) {
        let pair = [a.min(b), a.max(b)];
        self.0.retain(|ignored| *ignored != pair);
        if !collide {
            self.0.push(pair);
            self.0.sort_unstable();
        }
    }
}

impl Default for PhysicsSettings {
    fn default() -> Self {
        Self {
            gravity: [0.0, -9.81, 0.0],
            solver_iterations: 4,
            ignored_layers: IgnoredLayers::default(),
        }
    }
}

impl SettingsSection for PhysicsSettings {
    const ID: &'static str = "physics";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Physics2DSettings {
    /// Meters per second squared; Y points up.
    pub gravity: [f64; 2],
    /// More are more exact, for example in high stacks, but take more time.
    pub solver_iterations: u32,
    pub ignored_layers: IgnoredLayers,
}

impl Default for Physics2DSettings {
    fn default() -> Self {
        Self {
            gravity: [0.0, -9.81],
            solver_iterations: 4,
            ignored_layers: IgnoredLayers::default(),
        }
    }
}

impl SettingsSection for Physics2DSettings {
    const ID: &'static str = "physics_2d";
}

/// Turns keys into a value from -1 to 1. Keys have the names of `KeyCode` in C#.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputAxis {
    pub name: String,
    pub negative_key: String,
    pub positive_key: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputSettings {
    pub axes: Vec<InputAxis>,
}

impl Default for InputSettings {
    fn default() -> Self {
        let axis = |name: &str, negative: &str, positive: &str| InputAxis {
            name: name.to_owned(),
            negative_key: negative.to_owned(),
            positive_key: positive.to_owned(),
        };
        Self {
            axes: vec![
                axis("Horizontal", "A", "D"),
                axis("Vertical", "S", "W"),
                axis("Jump", "", "Space"),
            ],
        }
    }
}

impl SettingsSection for InputSettings {
    const ID: &'static str = "input";
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerMode {
    Mono,
    #[default]
    Stereo,
    Surround51,
    Surround71,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// From 0 to 1.
    pub master_volume: f64,
    pub speaker_mode: SpeakerMode,
    /// Samples per second.
    pub sample_rate: u32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            speaker_mode: SpeakerMode::Stereo,
            sample_rate: 48_000,
        }
    }
}

impl SettingsSection for AudioSettings {
    const ID: &'static str = "audio";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TagsAndLayers {
    pub tags: Vec<String>,
    /// The position in the list is the number of the layer.
    pub layers: Vec<String>,
    /// Sprites in later layers are in front. Objects refer to them by name.
    pub sorting_layers: Vec<String>,
}

impl TagsAndLayers {
    /// Layers have to fit in a 32-bit mask.
    pub const MAX_LAYERS: usize = 32;
}

impl Default for TagsAndLayers {
    fn default() -> Self {
        Self {
            tags: vec!["Player".to_owned(), "MainCamera".to_owned()],
            layers: vec!["Default".to_owned(), "UI".to_owned()],
            sorting_layers: vec!["Default".to_owned()],
        }
    }
}

impl SettingsSection for TagsAndLayers {
    const ID: &'static str = "tags_and_layers";
}

/// A scene that is part of the finished game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildScene {
    /// Below `Assets`, with `/` and its extension.
    pub path: String,
    #[serde(default = "is_true")]
    pub enabled: bool,
}

fn is_true() -> bool {
    true
}

impl BuildScene {
    /// The name that scripts use.
    pub fn name(&self) -> &str {
        let file = self.path.rsplit('/').next().unwrap_or_default();
        file.rsplit_once('.').map_or(file, |(name, _)| name)
    }
}

/// How the project becomes a game that runs without the editor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildSettings {
    /// The game starts with the first one that is enabled.
    pub scenes: Vec<BuildScene>,
    /// Where the game is put. Relative to the folder of the project.
    pub output_folder: String,
    /// Faster to build, and shows where errors in scripts are. The game itself is slower.
    pub development: bool,
    /// Whether .NET is part of the game. Otherwise players have to install it.
    pub include_dotnet: bool,
}

impl Default for BuildSettings {
    fn default() -> Self {
        Self {
            scenes: Vec::new(),
            output_folder: "Builds".to_owned(),
            development: false,
            include_dotnet: true,
        }
    }
}

impl BuildSettings {
    /// The scenes that the game contains. Their places are the numbers that scripts use.
    pub fn enabled_scenes(&self) -> Vec<BuildScene> {
        let scenes = self.scenes.iter().filter(|scene| scene.enabled);
        scenes.cloned().collect()
    }
}

impl SettingsSection for BuildSettings {
    const ID: &'static str = "build";
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogoPosition {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl LogoPosition {
    /// In the order of rows.
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    /// From 0 at the left and top to 1 at the right and bottom.
    pub fn fractions(self) -> [f32; 2] {
        let place = Self::ALL.iter().position(|other| *other == self);
        let place = place.unwrap_or_default();
        [(place % 3) as f32 / 2.0, (place / 3) as f32 / 2.0]
    }
}

/// What is seen while the game starts: the logo of the game and that of the engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplashSettings {
    pub enabled: bool,
    /// Red, green and blue from 0 to 1.
    pub background: [f32; 3],
    /// Seconds, without the time for the fades.
    pub duration: f32,
    /// Seconds for appearing, and also for disappearing.
    pub fade: f32,
    /// With any key, once the game is loaded.
    pub can_skip: bool,
    pub show_logo: bool,
    /// The id of an image. The name of the game is shown without one.
    pub logo: u64,
    pub logo_position: LogoPosition,
    /// The height as a part of that of the window.
    pub logo_size: f32,
    pub show_engine_logo: bool,
    pub engine_logo_position: LogoPosition,
    pub engine_logo_size: f32,
}

impl Default for SplashSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            background: [0.07, 0.075, 0.09],
            duration: 2.0,
            fade: 0.5,
            can_skip: true,
            show_logo: true,
            logo: 0,
            logo_position: LogoPosition::Center,
            logo_size: 0.35,
            show_engine_logo: true,
            engine_logo_position: LogoPosition::BottomRight,
            engine_logo_size: 0.09,
        }
    }
}

impl SettingsSection for SplashSettings {
    const ID: &'static str = "splash";
}

/// A preset for new components of a kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DefaultPreset {
    /// Only for objects whose name contains this. Upper and lower case are the same. Empty
    /// for all.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub filter: String,
    /// The id of the asset.
    pub preset: u64,
}

/// The presets that take the place of the usual values of new components.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetSettings {
    /// By what the presets are for. The first one whose filter fits is used.
    pub defaults: BTreeMap<String, Vec<DefaultPreset>>,
}

impl PresetSettings {
    /// The preset for an object with a name, and whether its filter chose it.
    pub fn find(&self, target: &str, name: &str) -> Option<(u64, bool)> {
        let name = name.to_lowercase();
        let mut presets = self.defaults.get(target)?.iter();
        let found = presets.find(|preset| name.contains(&preset.filter.to_lowercase()))?;
        Some((found.preset, !found.filter.is_empty()))
    }
}

impl SettingsSection for PresetSettings {
    const ID: &'static str = "presets";
}

/// The groups that sounds go through on their way to the speakers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerSettings {
    /// The first one is the last on the way of all sounds. Others come after their parents.
    pub groups: Vec<MixerGroup>,
}

/// One of the [`MixerSettings`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerGroup {
    pub name: String,
    /// The group that this one goes into. The first group if there is none with this name.
    pub parent: String,
    /// In decibels: 0 changes nothing, and 6 is twice as strong.
    pub volume: f32,
    pub mute: bool,
    /// Only groups with this can be heard, if there are any.
    pub solo: bool,
    pub effects: MixerEffects,
}

/// What a group does to its sounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerEffects {
    /// Removes high tones above this frequency, as if behind a wall.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_pass: Option<f32>,
    /// Removes low tones below this frequency, as in a telephone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub high_pass: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub echo: Option<Echo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverb: Option<Reverb>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Echo {
    /// In seconds, up to 2.
    pub delay: f32,
    /// How loud every repetition is compared to the one before, from 0 to 0.95.
    pub decay: f32,
    /// How loud the echo is, from 0 to 1.
    pub amount: f32,
}

impl Default for Echo {
    fn default() -> Self {
        Self {
            delay: 0.3,
            decay: 0.4,
            amount: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reverb {
    /// How large the room is, from 0 to 1.
    pub size: f32,
    /// How loud the room is, from 0 to 1.
    pub amount: f32,
}

impl Default for Reverb {
    fn default() -> Self {
        Self {
            size: 0.6,
            amount: 0.35,
        }
    }
}

/// The name of the first group.
pub const MASTER_GROUP: &str = "Master";

impl Default for MixerGroup {
    fn default() -> Self {
        Self {
            name: "New Group".to_owned(),
            parent: MASTER_GROUP.to_owned(),
            volume: 0.0,
            mute: false,
            solo: false,
            effects: MixerEffects::default(),
        }
    }
}

impl Default for MixerSettings {
    fn default() -> Self {
        let group = |name: &str| MixerGroup {
            name: name.to_owned(),
            ..Default::default()
        };
        Self {
            groups: vec![group(MASTER_GROUP), group("Music"), group("Effects")],
        }
    }
}

impl MixerSettings {
    /// The place of the group that another one goes into. `None` for the first one.
    pub fn parent_of(&self, index: usize) -> Option<usize> {
        let parent = &self.groups.get(index)?.parent;
        // Only groups before it, so that there are no circles.
        let mut before = self.groups[..index].iter();
        (index > 0).then(|| before.position(|group| group.name == *parent).unwrap_or(0))
    }
}

impl SettingsSection for MixerSettings {
    const ID: &'static str = "audio_mixer";
}
