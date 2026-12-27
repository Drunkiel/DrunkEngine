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

pub mod components;
pub mod interop;
pub mod mesh;
mod object;
pub mod picking;
mod registry;
pub mod render;
mod scene;
mod scripts;
mod snapshot;
pub mod templates;

pub use bevy_ecs;
pub use bevy_reflect;
pub use glam;
pub use object::{GameObject, ObjectId};
pub use registry::{ComponentBuilder, ComponentInfo, ComponentRegistry, SceneComponent};
pub use scene::Scene;
pub use scripts::{ScriptData, object_reference, referenced_object};
pub use snapshot::{ObjectData, SceneSnapshot};
