//! Physics of the running game.
//!
//! There are two independent simulations: [`Physics`] for 3D, and [`Physics2D`].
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
mod root_motion;
mod shapes;
mod sync;
mod two_d;

pub use config::PhysicsConfig;
pub use events::{CollisionMessage, MessageKind, Messages};
pub use physics::Physics;
pub use queries::{QueryOptions, RayHit};
pub use root_motion::Movement;
pub use two_d::{Physics2D, Physics2DConfig, QueryOptions2D, QueryShape2D};

use engine_scene::ComponentRegistry;

/// Makes the functions of physics components known to scripts.
pub fn register_functions(registry: &mut ComponentRegistry) {
    functions::register_functions(registry);
    two_d::register_functions(registry);
}
