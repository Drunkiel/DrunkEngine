use std::{error::Error, fmt};

use engine_scene::{
    ComponentBuilder, ComponentRegistry, SceneComponent, bevy_ecs::schedule::Schedule,
};

/// Adds components and systems to games. The editor and `game_player` each have a list of
/// plugins, which must be the same.
pub trait GamePlugin {
    fn register(&self, registrar: &mut GameRegistrar<'_>) -> Result<(), RegistryError>;
}

/// What a [`GamePlugin`] can add.
pub struct GameRegistrar<'a> {
    pub components: &'a mut ComponentRegistry,
    pub schedule: &'a mut Schedule,
}

impl GameRegistrar<'_> {
    /// Adds a type of component. It appears in the Inspector and is saved with
    /// scenes.
    ///
    /// `id` is written to scene files, so it must be unique and stable; use a
    /// prefix, e.g. `"my_plugin.health"`. `name` is shown to the user.
    ///
    /// Scripts can use the public fields of the component. Methods are made available
    /// with [`ComponentBuilder::function`].
    pub fn register_component<T: SceneComponent>(
        &mut self,
        id: &'static str,
        name: &str,
    ) -> Result<ComponentBuilder<'_, T>, RegistryError> {
        self.components
            .register(id, name)
            .ok_or_else(|| RegistryError::DuplicateId(id.to_owned()))
    }

    /// The systems that run once per frame while the game is playing.
    pub fn schedule(&mut self) -> &mut Schedule {
        self.schedule
    }
}

/// The components of the engine with the functions that scripts can call.
pub fn engine_components() -> ComponentRegistry {
    let mut components = ComponentRegistry::with_engine_components();
    engine_animation::register_functions(&mut components);
    engine_audio::register_functions(&mut components);
    engine_physics::register_functions(&mut components);
    components
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RegistryError {
    DuplicateId(String),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId(id) => write!(f, "the id `{id}` is already registered"),
        }
    }
}

impl Error for RegistryError {}
