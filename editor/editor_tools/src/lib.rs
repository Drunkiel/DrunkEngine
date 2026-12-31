//! Tools shipped with the editor. They use only the public extension API, so
//! they double as a check that the API is sufficient for third-party tools.

mod animation_window;
mod animator_window;
mod asset_fields;
mod audio_mixer;
mod audio_ui;
mod avatar_window;
mod build_settings;
mod console;
mod event_ui;
mod external;
mod font_ui;
mod frame_stats;
mod game_view;
mod grid_copies;
mod hierarchy;
mod input_actions;
mod input_ui;
mod inspector;
mod material_ui;
mod model_ui;
mod prefab_ui;
mod preset_ui;
mod preview;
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
mod splash_ui;
mod sprite_editor;
mod texture_ui;
mod thumbnails;

use engine_editor::{
    EditorExtension, EditorRegistrar, Placement, RegistryError, WindowDescriptor, theme::icons,
};

pub const SCENE_ID: &str = "engine.scene";
pub const GAME_ID: &str = "engine.game";
pub const HIERARCHY_ID: &str = "engine.hierarchy";
pub const INSPECTOR_ID: &str = "engine.inspector";
pub const PROJECT_ID: &str = "engine.project";
pub const CONSOLE_ID: &str = "engine.console";
pub const MESSAGE_ID: &str = "engine.message";
pub const AUDIO_MIXER_ID: &str = "engine.audio_mixer";
pub const FRAME_STATS_ID: &str = "engine.frame_stats";
pub const BUILD_SETTINGS_ID: &str = "engine.build_settings";
pub const PROJECT_SETTINGS_ID: &str = "engine.project_settings";
pub const GRID_COPIES_ID: &str = "engine.grid_copies";
pub const SPRITE_EDITOR_ID: &str = "engine.sprite_editor";
pub const ANIMATION_ID: &str = "engine.animation";
pub const ANIMATOR_ID: &str = "engine.animator";
pub const AVATAR_ID: &str = "engine.avatar";
pub const INPUT_ACTIONS_ID: &str = "engine.input_actions";

pub struct BuiltinTools;

impl EditorExtension for BuiltinTools {
    fn name(&self) -> &str {
        "Built-in tools"
    }

    fn register(&self, registrar: &mut EditorRegistrar<'_>) -> Result<(), RegistryError> {
        let selected = console::SelectedMessage::default();
        registrar.register_window(
            WindowDescriptor::new(SCENE_ID, "Scene")
                .icon(icons::GRID)
                .without_margin()
                .open_by_default(),
            scene_view::SceneView::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(GAME_ID, "Game")
                .icon(icons::GAME)
                .without_margin()
                .show_on_play()
                .open_by_default(),
            game_view::GameView::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(HIERARCHY_ID, "Hierarchy")
                .icon(icons::HIERARCHY)
                .placement(Placement::Left)
                .open_by_default(),
            hierarchy::Hierarchy::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(INSPECTOR_ID, "Inspector")
                .icon(icons::INSPECTOR)
                .placement(Placement::Right)
                .open_by_default(),
            inspector::Inspector::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(PROJECT_ID, "Project")
                .icon(icons::FOLDER)
                .placement(Placement::Bottom)
                .open_by_default(),
            project_browser::ProjectBrowser::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(CONSOLE_ID, "Console")
                .icon(icons::CONSOLE)
                .placement(Placement::Bottom)
                .open_by_default(),
            {
                let selected = selected.clone();
                move || console::Console::new(selected.clone())
            },
        )?;
        registrar.register_window(
            WindowDescriptor::new(MESSAGE_ID, "Message Details")
                .icon(icons::CONSOLE)
                .placement(Placement::Floating),
            move || console::MessageWindow::new(selected.clone()),
        )?;
        registrar.register_window(
            WindowDescriptor::new(AUDIO_MIXER_ID, "Audio Mixer")
                .icon(icons::SOUND)
                .placement(Placement::Bottom),
            audio_mixer::AudioMixerWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(FRAME_STATS_ID, "Frame Stats")
                .icon(icons::STATS)
                .placement(Placement::Right),
            frame_stats::FrameStatsWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(SPRITE_EDITOR_ID, "Sprite Editor")
                .icon(icons::CROP)
                .without_margin(),
            sprite_editor::SpriteEditor::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(ANIMATION_ID, "Animation")
                .icon(icons::CLIP)
                .without_margin()
                .placement(Placement::Bottom),
            animation_window::AnimationWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(ANIMATOR_ID, "Animator")
                .icon(icons::ANIMATOR)
                .without_margin(),
            animator_window::AnimatorWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(AVATAR_ID, "Avatar")
                .icon(icons::BONES)
                .without_margin(),
            avatar_window::AvatarWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(INPUT_ACTIONS_ID, "Input Actions")
                .icon(icons::INPUT)
                .without_margin(),
            input_actions::InputActionsWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(GRID_COPIES_ID, "Duplicate as Grid")
                .icon(icons::LAYOUT)
                .menu("Edit")
                .placement(Placement::Floating),
            grid_copies::GridCopies::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(PROJECT_SETTINGS_ID, "Project Settings")
                .icon(icons::SETTINGS)
                .menu("Edit")
                .placement(Placement::Floating),
            project_settings::ProjectSettingsWindow::default,
        )?;
        registrar.register_window(
            WindowDescriptor::new(BUILD_SETTINGS_ID, "Build Settings")
                .icon(icons::MODEL)
                .menu("File")
                .placement(Placement::Floating),
            build_settings::BuildSettingsWindow::default,
        )?;
        settings_pages::register(registrar)
    }
}
