use engine_game::{GamePlugin, GameRegistrar};

use crate::{
    EditorWindow, RegistryError, SettingsPage, SettingsRegistry, WindowDescriptor, WindowRegistry,
};

/// Adds tools to the editor.
///
/// This is not part of finished games. Components and systems belong in a [`GamePlugin`], which
/// an extension adds with [`EditorRegistrar::register_plugin`].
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
    pub(crate) game: GameRegistrar<'a>,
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

    /// Adds components and systems. Finished games only have them if the plugin is also in the
    /// list of `game_player`.
    pub fn register_plugin(&mut self, plugin: &dyn GamePlugin) -> Result<(), RegistryError> {
        plugin.register(&mut self.game)
    }
}
