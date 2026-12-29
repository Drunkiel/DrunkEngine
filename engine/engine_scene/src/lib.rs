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

pub mod assets;
mod changes;
pub mod components;
pub mod input;
pub mod interop;
pub mod mesh;
mod object;
pub mod physics;
pub mod picking;
mod registry;
pub mod render;
mod scene;
mod scripts;
mod snapshot;
pub mod sprites;
pub mod templates;
pub mod ui;

pub use bevy_ecs;
pub use bevy_reflect;
pub use changes::StructureChanges;
pub use engine_assets;
pub use glam;
pub use object::{GameObject, MAX_LAYER, ObjectId, ObjectReference, RequiredComponent};
pub use registry::{ComponentBuilder, ComponentInfo, ComponentRegistry, SceneComponent};
pub use scene::{ObjectCopy, Scene};
pub use scripts::{ScriptData, object_reference, referenced_object, scripts_of};
pub use snapshot::{ObjectData, SceneSnapshot, SnapshotCache};
