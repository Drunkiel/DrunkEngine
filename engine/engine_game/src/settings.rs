use engine_project::{
    ProjectSettings,
    sections::{
        AudioSettings, BuildScene, BuildSettings, GraphicsSettings, InputSettings, MixerSettings,
        Physics2DSettings, PhysicsSettings, PlayerSettings, PresetSettings, TagsAndLayers,
        TimeSettings,
    },
};

/// Settings of the project that a running game uses.
#[derive(Clone, Debug)]
pub struct GameSettings {
    pub player: PlayerSettings,
    pub time: TimeSettings,
    pub input: InputSettings,
    pub physics: PhysicsSettings,
    pub physics_2d: Physics2DSettings,
    pub graphics: GraphicsSettings,
    pub audio: AudioSettings,
    pub mixer: MixerSettings,
    /// The names of the layers, in the order of their numbers.
    pub layers: Vec<String>,
    pub sorting_layers: Vec<String>,
    pub presets: PresetSettings,
    /// Those that scripts can open.
    pub scenes: Vec<BuildScene>,
}

impl Default for GameSettings {
    fn default() -> Self {
        let layers = TagsAndLayers::default();
        Self {
            player: PlayerSettings::default(),
            time: TimeSettings::default(),
            input: InputSettings::default(),
            physics: PhysicsSettings::default(),
            physics_2d: Physics2DSettings::default(),
            graphics: GraphicsSettings::default(),
            audio: AudioSettings::default(),
            mixer: MixerSettings::default(),
            layers: layers.layers,
            sorting_layers: layers.sorting_layers,
            presets: PresetSettings::default(),
            scenes: Vec::new(),
        }
    }
}

impl GameSettings {
    /// Uses defaults for what cannot be read.
    pub fn read(settings: &mut ProjectSettings) -> Self {
        let layers: TagsAndLayers = settings.get().unwrap_or_default();
        let build: BuildSettings = settings.get().unwrap_or_default();
        Self {
            player: settings.get().unwrap_or_default(),
            time: settings.get().unwrap_or_default(),
            input: settings.get().unwrap_or_default(),
            physics: settings.get().unwrap_or_default(),
            physics_2d: settings.get().unwrap_or_default(),
            graphics: settings.get().unwrap_or_default(),
            audio: settings.get().unwrap_or_default(),
            mixer: settings.get().unwrap_or_default(),
            layers: layers.layers,
            sorting_layers: layers.sorting_layers,
            presets: settings.get().unwrap_or_default(),
            scenes: build.enabled_scenes(),
        }
    }
}
