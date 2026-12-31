//! Runs a game: what happens in a frame, which scene is open and what the player does. The
//! editor and finished games use the same code, so that a game behaves the same in both.
//!
//! - [`Game`] advances a scene with scripts, physics, animations and sounds.
//! - [`FrameClock`] decides when the next frame is due.
//! - [`GamePlugin`] adds components and systems in Rust, for the editor and for games.
//! - [`InputReader`] turns events of a window into the input of the game.
//! - [`splash`] draws the logos that are seen while a game starts.

mod animation;
mod clock;
mod game;
mod input;
mod plugin;
mod settings;
pub mod splash;

pub use clock::FrameClock;
pub use game::{FrameOutcome, Game, PhysicsStats};
pub use input::{InputReader, WindowInput, key_name};
pub use plugin::{GamePlugin, GameRegistrar, RegistryError, engine_components};
pub use settings::GameSettings;
