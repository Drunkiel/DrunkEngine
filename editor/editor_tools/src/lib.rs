//! Tools shipped with the editor. They use only the public extension API, so
//! they double as a check that the API is sufficient for third-party tools.

mod asset_fields;
mod console;
mod event_ui;
mod external;
mod frame_stats;
mod game_view;
mod grid_copies;
mod hierarchy;
mod input_actions;
mod input_ui;
mod inspector;
mod project_browser;
mod project_settings;
mod rect_ui;
mod reflect_ui;
mod renaming;
mod scene_view;
mod script_ui;
mod settings_pages;
mod shared;
mod shortcuts;
mod sprite_editor;
mod texture_ui;
mod thumbnails;

use engine_editor::{EditorExtension, EditorRegistrar, Placement, RegistryError, WindowDescriptor};

pub const SCENE_ID: &str = "engine.scene";
pub const GAME_ID: &str = "engine.game";
pub const HIERARCHY_ID: &str = "engine.hierarchy";
pub const INSPECTOR_ID: &str = "engine.inspector";
pub const PROJECT_ID: &str = "engine.project";
pub const CONSOLE_ID: &str = "engine.console";
pub const FRAME_STATS_ID: &str = "engine.frame_stats";
pub const PROJECT_SETTINGS_ID: &str = "engine.project_settings";
pub const GRID_COPIES_ID: &str = "engine.grid_copies";
pub const SPRITE_EDITOR_ID: &str = "engine.sprite_editor";
pub const INPUT_ACTIONS_ID: &str = "engine.input_actions";

pub struct BuiltinTools;

impl EditorExtension for BuiltinTools {
    fn name(&self) -> &str {
        "Built-in tools"
    }

    fn register(&self, registrar: &mut EditorRegistrar<'_>) -> Result<(), RegistryError> {
        registrar.register_window(
            WindowDescriptor::new(SCENE_ID, "Scene")
                .without_margin()
                .open_by_default(),
            scene_view::SceneView::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(GAME_ID, "Game")
                .without_margin()
                .show_on_play()
                .open_by_default(),
            game_view::GameView::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(HIERARCHY_ID, "Hierarchy")
                .placement(Placement::Left)
                .open_by_default(),
            hierarchy::Hierarchy::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(INSPECTOR_ID, "Inspector")
                .placement(Placement::Right)
                .open_by_default(),
            inspector::Inspector::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(PROJECT_ID, "Project")
                .placement(Placement::Bottom)
                .open_by_default(),
            project_browser::ProjectBrowser::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(CONSOLE_ID, "Console")
                .placement(Placement::Bottom)
                .open_by_default(),
            console::Console::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(FRAME_STATS_ID, "Frame Stats").placement(Placement::Right),
            frame_stats::FrameStatsWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(SPRITE_EDITOR_ID, "Sprite Editor").without_margin(),
            sprite_editor::SpriteEditor::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(INPUT_ACTIONS_ID, "Input Actions").without_margin(),
            input_actions::InputActionsWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(GRID_COPIES_ID, "Duplicate as Grid")
                .menu("Edit")
                .placement(Placement::Floating),
            grid_copies::GridCopies::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(PROJECT_SETTINGS_ID, "Project Settings")
                .menu("Edit")
                .placement(Placement::Floating),
            project_settings::ProjectSettingsWindow::default,
        )?;
        settings_pages::register(registrar)
    }
}
