use engine_scene::{
    ComponentBuilder, ComponentRegistry, SceneComponent, bevy_ecs::schedule::Schedule,
};

use crate::{
    EditorWindow, RegistryError, SettingsPage, SettingsRegistry, WindowDescriptor, WindowRegistry,
};

/// Adds tools to the editor.
///
/// This is not an engine plugin: engine plugins (importers, components,
/// runtime systems) will get their own interface when the engine has something
/// for them to extend.
pub trait EditorExtension {
    fn name(&self) -> &str;

    /// Called once, before the editor window appears.
    fn register(&self, registrar: &mut EditorRegistrar<'_>) -> Result<(), RegistryError>;
}

/// What an extension can add. Kept separate from the registries so that new
/// extension points do not change the [`EditorExtension`] signature.
pub struct EditorRegistrar<'a> {
    pub(crate) windows: &'a mut WindowRegistry,
    pub(crate) settings: &'a mut SettingsRegistry,
    pub(crate) components: &'a mut ComponentRegistry,
    pub(crate) schedule: &'a mut Schedule,
}

impl EditorRegistrar<'_> {
    /// `factory` runs every time an instance of the window is opened.
    pub fn register_window<W, F>(
        &mut self,
        descriptor: WindowDescriptor,
        factory: F,
    ) -> Result<(), RegistryError>
    where
        W: EditorWindow + 'static,
        F: Fn() -> W + 'static,
    {
        self.windows.register(descriptor, factory)
    }

    /// Adds a page to the Project Settings window.
    pub fn register_settings(&mut self, page: SettingsPage) -> Result<(), RegistryError> {
        self.settings.register(page)
    }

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
