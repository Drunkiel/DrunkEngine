//! Scenes made of game objects with components.
//!
//! The storage is `bevy_ecs`: a game object is an entity, a component is a
//! `bevy_ecs` component, and game logic runs in `bevy_ecs` systems. [`Scene`]
//! adds what an editor needs on top: a hierarchy with a fixed order, object ids
//! that survive saving, and access to components by name through the
//! [`ComponentRegistry`].
//!
//! Coordinates are the same as in Unity: left-handed, Y points up, Z forward.
//! One unit is one meter.

pub mod animation;
pub mod assets;
pub mod audio;
mod changes;
pub mod components;
pub mod ik;
pub mod input;
pub mod interop;
pub mod meshes;
pub mod models;
mod object;
pub mod physics;
pub mod physics_2d;
pub mod picking;
pub mod prefabs;
mod presets;
mod registry;
pub mod render;
mod scene;
mod scripts;
pub mod sky;
mod snapshot;
pub mod sprites;
pub mod templates;
pub mod ui;

pub use bevy_ecs;
pub use bevy_reflect;
pub use changes::{ChangeReader, StructureChanges};
pub use engine_assets;
pub use engine_assets::mesh;
pub use glam;
pub use object::{GameObject, MAX_LAYER, ObjectId, ObjectReference, RequiredComponent, is_active};
pub use presets::PresetUse;
pub use registry::{ComponentBuilder, ComponentInfo, ComponentRegistry, SceneComponent};
pub use scene::{ObjectCopy, Scene};
pub use scripts::{ScriptData, object_reference, referenced_object, scripts_of};
pub use snapshot::{ObjectData, SceneFile, SceneSnapshot, SnapshotCache};
