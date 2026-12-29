//! Physics of the running game.
//!
//! [`Physics`] is a resource in the world of a [`Scene`](engine_scene::Scene). It
//! reads the components of [`engine_scene::physics`], simulates them with Rapier,
//! and moves the objects. Rapier is not visible outside of this crate.
//!
//! The work grows with the number of objects that move, not with the size of the
//! scene: only changed components are read, sleeping objects are not simulated, and
//! only objects that have moved are written.

mod bodies;
mod config;
mod events;
mod functions;
mod joints;
mod physics;
mod queries;
mod shapes;
mod sync;

pub use config::PhysicsConfig;
pub use events::{CollisionMessage, MessageKind, Messages};
pub use functions::register_functions;
pub use physics::Physics;
pub use queries::{QueryOptions, RayHit};
