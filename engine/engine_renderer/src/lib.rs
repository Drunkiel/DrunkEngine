//! Vulkan renderer.
//!
//! This is the only crate that talks to Vulkan. It draws the editor UI, and scenes
//! into textures that the UI shows.
//!
//! Vulkan objects are wrapped in small types that destroy them on drop. Child
//! objects hold an `Rc` to their parent, so parents always outlive children.

mod device;
mod environment;
mod error;
mod frame;
mod instance;
mod materials;
mod memory;
mod meshes;
mod pipelines;
mod renderer;
mod scene_pass;
mod shadows;
mod surface;
mod swapchain;
mod textures;
mod uniforms;
mod uploads;

pub use error::RendererError;
pub use renderer::{RenderOutcome, RenderStats, Renderer, UiFrame, ViewportFrame};
pub use surface::SurfaceTarget;
