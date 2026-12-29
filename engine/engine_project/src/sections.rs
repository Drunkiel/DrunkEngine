//! Settings of the engine itself.
//!
//! Time and input are used while the game is playing. The other systems do not exist
//! yet. The values are stored so that
//! projects have them when the systems are added; until then nothing reads them.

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
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            vertical_sync: true,
            frame_rate_limit: 0,
            anti_aliasing: AntiAliasing::Off,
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
    /// Pairs of layers whose objects do not collide with each other.
    pub ignored_layers: Vec<[u8; 2]>,
}

impl PhysicsSettings {
    pub fn layers_collide(&self, a: u8, b: u8) -> bool {
        !self.ignored_layers.contains(&[a.min(b), a.max(b)])
    }

    pub fn set_layers_collide(&mut self, a: u8, b: u8, collide: bool) {
        let pair = [a.min(b), a.max(b)];
        self.ignored_layers.retain(|ignored| *ignored != pair);
        if !collide {
            self.ignored_layers.push(pair);
            self.ignored_layers.sort_unstable();
        }
    }
}

impl Default for PhysicsSettings {
    fn default() -> Self {
        Self {
            gravity: [0.0, -9.81, 0.0],
            solver_iterations: 4,
            ignored_layers: Vec::new(),
        }
    }
}

impl SettingsSection for PhysicsSettings {
    const ID: &'static str = "physics";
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
