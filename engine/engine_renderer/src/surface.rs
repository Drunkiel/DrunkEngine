use std::{rc::Rc, sync::Arc};

use ash::{khr, vk};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle};

use crate::{RendererError, error::VkResultExt, instance::Instance};

/// A window the renderer can draw to.
pub trait SurfaceTarget: HasDisplayHandle + HasWindowHandle {}

impl<T: HasDisplayHandle + HasWindowHandle> SurfaceTarget for T {}

pub(crate) struct Surface {
    pub loader: khr::surface::Instance,
    pub raw: vk::SurfaceKHR,
    /// On Wayland, FIFO presentation blocks for as long as the window is hidden.
    pub is_wayland: bool,
    _instance: Rc<Instance>,
    // The window must outlive the surface.
    _target: Arc<dyn SurfaceTarget>,
}

impl Surface {
    pub fn new(
        instance: Rc<Instance>,
        target: Arc<dyn SurfaceTarget>,
    ) -> Result<Rc<Self>, RendererError> {
        let display = target
            .display_handle()
            .map_err(RendererError::WindowHandle)?
            .as_raw();
        let window = target
            .window_handle()
            .map_err(RendererError::WindowHandle)?
            .as_raw();
        // SAFETY: the instance has the extensions required for this display,
        // and `target` keeps the handles valid until the surface is destroyed.
        let raw = unsafe {
            ash_window::create_surface(&instance.entry, &instance.raw, display, window, None)
        }
        .context("create the window surface")?;
        Ok(Rc::new(Self {
            loader: khr::surface::Instance::new(&instance.entry, &instance.raw),
            raw,
            is_wayland: matches!(display, RawDisplayHandle::Wayland(_)),
            _instance: instance,
            _target: target,
        }))
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: swapchains keep an `Rc` to the surface, so none are left.
        unsafe { self.loader.destroy_surface(self.raw, None) };
    }
}
