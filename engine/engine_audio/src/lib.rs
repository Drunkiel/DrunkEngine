//! Plays the sounds of a scene.
//!
//! [`Audio`] is a resource of the world while the game is running. It starts and changes
//! voices in a [`Mixer`] according to the Audio Sources of the scene. [`AudioOutput`] sends
//! what the mixer makes to the speakers.

mod bus;
mod functions;
mod mixer;
mod output;
mod sources;
#[cfg(test)]
mod tests;

pub use functions::register_functions;
pub use mixer::{Mixer, SharedMixer, VoiceId, VoiceSettings};
pub use output::{AudioOutput, OutputSettings};
pub use sources::{Audio, MixerValue};
