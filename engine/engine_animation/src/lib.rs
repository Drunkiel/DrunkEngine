//! Plays animations: the clips of `.anim` files and models, on their own for the editor or
//! through the controllers of [`Animator`](engine_scene::animation::Animator) components.
//!
//! A clip changes values of components by their path, so the same clips work for 3D objects,
//! sprites, user interfaces and fields of scripts. [`Animators`] runs the controllers of a
//! game, and [`ClipPreview`] shows one clip at one time.

mod animators;
mod binding;
mod functions;
mod ik;
mod instance;
mod pose;
mod prepare;
mod preview;
mod retarget;
mod root;

pub use animators::{AnimationOutput, Animators, EventMessage, ObjectMotion, ScriptDefaults};
pub use binding::ScriptValue;
pub use functions::{StateChange, register_functions};
pub use ik::{FindGround, GroundQuery, Ik};
pub use instance::{LayerStatus, StateInfo, StateStatus, name_hash};
pub use preview::ClipPreview;
pub use root::RootMotion;

#[cfg(test)]
mod humanoid_tests;
#[cfg(test)]
mod tests;
