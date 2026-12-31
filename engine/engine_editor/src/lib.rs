//! Extensible editor window system.
//!
//! - [`EditorWindow`] is implemented by every tool.
//! - [`WindowRegistry`] knows which kinds of windows exist.
//! - [`WindowManager`] owns the open instances and their docking layout.
//! - [`SceneEditor`] holds the open scene, the selection and undo steps.
//! - [`SettingsPage`] is a page of the Project Settings window.
//! - [`EditorExtension`] is how a crate adds its windows, pages,
//!   components and systems to the editor.
//! - [`theme`] defines how the editor looks.
//!
//! Tools never touch the manager directly. They get an [`EditorContext`], and
//! requests such as "open another window" are queued and applied after the
//! current frame has been drawn.

mod animation_session;
mod building;
mod context;
mod editor;
mod extension;
mod manager;
mod object_icons;
mod object_menu;
mod prefab_stage;
mod preferences;
mod presets;
mod project_dialog;
mod registry;
mod scene_editor;
mod settings;
pub mod theme;
mod window;

pub use animation_session::{AnimationSession, sprite_value};
pub use building::GameBuild;
pub use context::{EditorCommand, EditorContext, EditorEvent};
pub use editor::Editor;
pub use extension::{EditorExtension, EditorRegistrar};
pub use manager::{DetachedHost, WindowError, WindowManager};
pub use object_icons::{component_icon, object_icon};
pub use object_menu::object_menu;
pub use registry::WindowRegistry;
pub use scene_editor::{PlayState, SceneEditor};
pub use settings::{SettingsPage, SettingsRegistry};
pub use window::{EditorWindow, HostId, Placement, WindowDescriptor, WindowInstanceId};

/// Re-exported so that extensions can use exactly the versions the editor uses.
pub use egui;
pub use engine_animation;
pub use engine_build;
pub use engine_game;
pub use engine_game::{GamePlugin, GameRegistrar, PhysicsStats, RegistryError};
pub use engine_project;
pub use engine_scene;
pub use engine_scene::engine_assets;
pub use engine_scripting;
pub use engine_scripting::engine_input;
