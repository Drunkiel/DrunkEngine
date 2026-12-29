use std::rc::Rc;

use ash::vk;

use crate::{RendererError, device::Device, error::VkResultExt, surface::Surface};

/// Render pass that clears the window image and prepares it for presentation.
pub(crate) struct RenderPass {
    pub raw: vk::RenderPass,
    device: Rc<Device>,
}

impl RenderPass {
    pub fn new(device: Rc<Device>, format: vk::Format) -> Result<Rc<Self>, RendererError> {
        let attachments = [vk::AttachmentDescription::default()
            .format(format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::PRESENT_SRC_KHR)];
        let color_refs = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let subpasses = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color_refs)];
        // The layout transition must wait until the acquired image is available.
        let dependencies = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];
        let info = vk::RenderPassCreateInfo::default()
            .attachments(&attachments)
            .subpasses(&subpasses)
            .dependencies(&dependencies);
        // SAFETY: the create info only points to data that outlives the call.
        let raw = unsafe { device.raw.create_render_pass(&info, None) }
            .context("create the render pass")?;
        Ok(Rc::new(Self { raw, device }))
    }
}

impl Drop for RenderPass {
    fn drop(&mut self) {
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        unsafe { self.device.raw.destroy_render_pass(self.raw, None) };
    }
}

pub(crate) struct Swapchain {
    pub raw: vk::SwapchainKHR,
    pub extent: vk::Extent2D,
    pub images: Vec<SwapchainImage>,
    device: Rc<Device>,
    _surface: Rc<Surface>,
    _render_pass: Rc<RenderPass>,
}

pub(crate) struct SwapchainImage {
    pub framebuffer: vk::Framebuffer,
    /// Belongs to the image rather than the frame: presentation may still be
    /// waiting on it when the next frame starts.
    pub render_finished: vk::Semaphore,
    view: vk::ImageView,
}

/// Picks a non-sRGB format if possible, because egui blends in gamma space.
pub(crate) fn choose_format(
    device: &Device,
    surface: &Surface,
) -> Result<vk::SurfaceFormatKHR, RendererError> {
    // SAFETY: the device was selected for this surface.
    let formats = unsafe {
        surface
            .loader
            .get_physical_device_surface_formats(device.physical, surface.raw)
    }
    .context("query surface formats")?;
    formats
        .iter()
        .find(|f| {
            matches!(
                f.format,
                vk::Format::B8G8R8A8_UNORM | vk::Format::R8G8B8A8_UNORM
            ) && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
        })
        .or(formats.first())
        .copied()
        .ok_or(RendererError::NoSuitableDevice)
}

pub(crate) fn is_srgb(format: vk::Format) -> bool {
    matches!(
        format,
        vk::Format::B8G8R8A8_SRGB | vk::Format::R8G8B8A8_SRGB | vk::Format::A8B8G8R8_SRGB_PACK32
    )
}

impl Swapchain {
    /// Returns `None` if the window has no area, e.g. while minimised.
    /// The GPU must no longer be using `old`.
    pub fn new(
        device: Rc<Device>,
        surface: Rc<Surface>,
        render_pass: Rc<RenderPass>,
        format: vk::SurfaceFormatKHR,
        window_size: [u32; 2],
        vertical_sync: bool,
        old: Option<&Self>,
    ) -> Result<Option<Self>, RendererError> {
        // SAFETY: the device was selected for this surface.
        let capabilities = unsafe {
            surface
                .loader
                .get_physical_device_surface_capabilities(device.physical, surface.raw)
        }
        .context("query surface capabilities")?;
        let extent = choose_extent(&capabilities, window_size);
        if extent.width == 0 || extent.height == 0 {
            return Ok(None);
        }

        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface.raw)
            .min_image_count(choose_image_count(&capabilities))
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(capabilities.current_transform)
            .composite_alpha(choose_composite_alpha(
                capabilities.supported_composite_alpha,
            ))
            .present_mode(choose_present_mode(&device, &surface, vertical_sync)?)
            .clipped(true)
            .old_swapchain(old.map_or(vk::SwapchainKHR::null(), |s| s.raw));
        // SAFETY: all values come from the capabilities queried above.
        let raw = unsafe { device.swapchain_loader.create_swapchain(&info, None) }
            .context("create the swapchain")?;

        // From here on `Drop` cleans up if a later step fails.
        let mut swapchain = Self {
            raw,
            extent,
            images: Vec::new(),
            device,
            _surface: surface,
            _render_pass: render_pass,
        };
        // SAFETY: the swapchain was just created.
        let images = unsafe { swapchain.device.swapchain_loader.get_swapchain_images(raw) }
            .context("get swapchain images")?;
        for image in images {
            swapchain.add_image(image, format.format)?;
        }
        Ok(Some(swapchain))
    }

    fn add_image(&mut self, image: vk::Image, format: vk::Format) -> Result<(), RendererError> {
        let device = &self.device.raw;
        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            );
        // SAFETY: `image` belongs to this swapchain and has this format.
        let view = unsafe { device.create_image_view(&view_info, None) }
            .context("create a swapchain image view")?;
        // Store each handle at once, so that `Drop` sees it if the next step
        // fails. Destroying a null handle is a no-op.
        self.images.push(SwapchainImage {
            framebuffer: vk::Framebuffer::null(),
            render_finished: vk::Semaphore::null(),
            view,
        });
        let slot = self.images.len() - 1;

        let attachments = [view];
        let framebuffer_info = vk::FramebufferCreateInfo::default()
            .render_pass(self._render_pass.raw)
            .attachments(&attachments)
            .width(self.extent.width)
            .height(self.extent.height)
            .layers(1);
        // SAFETY: the view matches the render pass format and the extent.
        self.images[slot].framebuffer =
            unsafe { device.create_framebuffer(&framebuffer_info, None) }
                .context("create a framebuffer")?;
        // SAFETY: no preconditions beyond a valid device.
        self.images[slot].render_finished =
            unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }
                .context("create a semaphore")?;
        Ok(())
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        // SAFETY: the renderer waits for the GPU before replacing or dropping
        // the swapchain. Images are owned by the swapchain itself.
        unsafe {
            for image in &self.images {
                self.device
                    .raw
                    .destroy_semaphore(image.render_finished, None);
                self.device.raw.destroy_framebuffer(image.framebuffer, None);
                self.device.raw.destroy_image_view(image.view, None);
            }
            self.device
                .swapchain_loader
                .destroy_swapchain(self.raw, None);
        }
    }
}

fn choose_present_mode(
    device: &Device,
    surface: &Surface,
    vertical_sync: bool,
) -> Result<vk::PresentModeKHR, RendererError> {
    let preferred: &[_] = match (vertical_sync, surface.is_wayland) {
        // MAILBOX does not wait for the screen either, but has to make copies on some
        // systems.
        (false, _) => &[vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX],
        // MAILBOX does not tear and never blocks. The compositor already limits how
        // often a window is asked to redraw.
        (true, true) => &[vk::PresentModeKHR::MAILBOX],
        (true, false) => &[],
    };
    // SAFETY: the device can draw to this surface.
    let modes = unsafe {
        surface
            .loader
            .get_physical_device_surface_present_modes(device.physical, surface.raw)
    }
    .context("query present modes")?;
    // FIFO waits for the screen and is the only mode that every driver has to support.
    let mode = preferred.iter().find(|mode| modes.contains(mode));
    Ok(mode.copied().unwrap_or(vk::PresentModeKHR::FIFO))
}

fn choose_extent(
    capabilities: &vk::SurfaceCapabilitiesKHR,
    [width, height]: [u32; 2],
) -> vk::Extent2D {
    // `u32::MAX` means that the swapchain decides the size (e.g. on Wayland).
    if capabilities.current_extent.width != u32::MAX {
        return capabilities.current_extent;
    }
    if width == 0 || height == 0 {
        return vk::Extent2D { width, height };
    }
    let (min, max) = (capabilities.min_image_extent, capabilities.max_image_extent);
    vk::Extent2D {
        width: width.max(min.width).min(max.width),
        height: height.max(min.height).min(max.height),
    }
}

fn choose_image_count(capabilities: &vk::SurfaceCapabilitiesKHR) -> u32 {
    // One more than the minimum avoids waiting on the driver.
    let count = capabilities.min_image_count + 1;
    match capabilities.max_image_count {
        0 => count, // no limit
        max => count.min(max),
    }
}

fn choose_composite_alpha(supported: vk::CompositeAlphaFlagsKHR) -> vk::CompositeAlphaFlagsKHR {
    [
        vk::CompositeAlphaFlagsKHR::OPAQUE,
        vk::CompositeAlphaFlagsKHR::INHERIT,
        vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
    ]
    .into_iter()
    .find(|mode| supported.contains(*mode))
    .unwrap_or(vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capabilities(current: u32) -> vk::SurfaceCapabilitiesKHR {
        let size = |side| vk::Extent2D {
            width: side,
            height: side,
        };
        vk::SurfaceCapabilitiesKHR {
            min_image_count: 2,
            current_extent: size(current),
            min_image_extent: size(100),
            max_image_extent: size(1000),
            ..Default::default()
        }
    }

    #[test]
    fn extent_follows_the_surface_or_the_window() {
        assert_eq!(choose_extent(&capabilities(300), [500, 500]).width, 300);

        let free = capabilities(u32::MAX);
        assert_eq!(choose_extent(&free, [500, 600]).height, 600);
        assert_eq!(choose_extent(&free, [50, 5000]).width, 100);
        assert_eq!(choose_extent(&free, [50, 5000]).height, 1000);
        assert_eq!(choose_extent(&free, [0, 500]).width, 0);
    }

    #[test]
    fn image_count_respects_the_limit() {
        let mut capabilities = capabilities(300);
        assert_eq!(choose_image_count(&capabilities), 3);
        capabilities.max_image_count = 2;
        assert_eq!(choose_image_count(&capabilities), 2);
    }
}
