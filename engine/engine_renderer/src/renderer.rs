use std::{rc::Rc, sync::Arc};

use ash::vk;
use egui::{ClippedPrimitive, TextureId, TexturesDelta, epaint::Primitive};
use egui_ash_renderer::{Options, RenderMode, allocator::DefaultAllocator};
use engine_scene::render::RenderView;

use crate::{
    RendererError, SurfaceTarget,
    device::Device,
    error::VkResultExt,
    frame::FrameResources,
    instance::Instance,
    scene_pass::ScenePass,
    surface::Surface,
    swapchain::{RenderPass, Swapchain, SwapchainImage, choose_format, is_srgb},
};

const CLEAR_COLOR: [f32; 4] = [0.02, 0.02, 0.02, 1.0];

/// Tessellated egui output for one frame.
pub struct UiFrame {
    pub textures_delta: TexturesDelta,
    pub primitives: Vec<ClippedPrimitive>,
    pub pixels_per_point: f32,
    /// Pictures of scenes that the user interface contains.
    pub viewports: Vec<ViewportFrame>,
}

/// A picture of a scene, drawn before the user interface.
pub struct ViewportFrame {
    /// Must stay the same between frames and be unique within a window.
    pub id: u64,
    /// In physical pixels.
    pub size: [u32; 2],
    pub view: RenderView,
}

impl ViewportFrame {
    const FIRST_TEXTURE: u64 = 1 << 32;

    /// The texture to use in the user interface for the viewport with this id.
    /// It is replaced by the real one when the frame is drawn.
    pub fn texture(id: u64) -> TextureId {
        TextureId::User(Self::FIRST_TEXTURE + id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderOutcome {
    Presented,
    /// The window changed while drawing; draw again.
    Retry,
    /// The window has no visible area, so nothing was drawn.
    Hidden,
}

/// How much the scenes of a frame contain, without what is outside of their pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub objects: u32,
    pub triangles: u64,
}

/// Draws to one window. Renderers made with [`Renderer::for_window`] share the
/// Vulkan device, but own everything that belongs to their window.
///
/// Only one frame is in flight at a time. This keeps texture updates simple:
/// after waiting for the previous frame, the GPU uses no resources at all.
pub struct Renderer {
    // Fields are dropped in this order. `ui` does not hold an `Rc` to the
    // device, so it must come before `device`.
    ui: egui_ash_renderer::Renderer<DefaultAllocator>,
    /// Created when the first scene is shown.
    scenes: Option<ScenePass>,
    swapchain: Option<Swapchain>,
    frame: FrameResources,
    render_pass: Rc<RenderPass>,
    surface: Rc<Surface>,
    device: Rc<Device>,

    format: vk::SurfaceFormatKHR,
    window_size: [u32; 2],
    vertical_sync: bool,
    swapchain_outdated: bool,
    /// Textures used by the last submitted frame but not needed any more.
    textures_to_free: Vec<TextureId>,
}

impl Renderer {
    /// `window_size` is in physical pixels.
    pub fn new(
        target: Arc<dyn SurfaceTarget>,
        window_size: [u32; 2],
    ) -> Result<Self, RendererError> {
        let display = target
            .display_handle()
            .map_err(RendererError::WindowHandle)?
            .as_raw();
        let instance = Instance::new(display)?;
        let surface = Surface::new(instance.clone(), target)?;
        let device = Device::new(instance, &surface)?;
        Self::with_device(device, surface, window_size)
    }

    /// Creates a renderer for another window on the same device.
    pub fn for_window(
        &self,
        target: Arc<dyn SurfaceTarget>,
        window_size: [u32; 2],
    ) -> Result<Self, RendererError> {
        let surface = Surface::new(self.device.instance.clone(), target)?;
        self.device.check_surface(&surface)?;
        Self::with_device(self.device.clone(), surface, window_size)
    }

    fn with_device(
        device: Rc<Device>,
        surface: Rc<Surface>,
        window_size: [u32; 2],
    ) -> Result<Self, RendererError> {
        let format = choose_format(&device, &surface)?;
        let render_pass = RenderPass::new(device.clone(), format.format)?;
        let frame = FrameResources::new(device.clone())?;
        let ui = egui_ash_renderer::Renderer::with_default_allocator(
            &device.instance.raw,
            device.physical,
            device.raw.clone(),
            RenderMode::RenderPass(render_pass.raw),
            Options {
                in_flight_frames: 1,
                srgb_framebuffer: is_srgb(format.format),
                ..Default::default()
            },
        )
        .map_err(RendererError::Ui)?;

        Ok(Self {
            ui,
            scenes: None,
            swapchain: None,
            frame,
            render_pass,
            surface,
            device,
            format,
            window_size,
            vertical_sync: true,
            swapchain_outdated: true,
            textures_to_free: Vec::new(),
        })
    }

    /// Largest texture width and height the GPU supports.
    pub fn max_texture_side(&self) -> u32 {
        self.device.max_texture_side
    }

    /// Call when the window size, in physical pixels, changes.
    pub fn resize(&mut self, window_size: [u32; 2]) {
        self.window_size = window_size;
        self.swapchain_outdated = true;
    }

    /// Without vertical synchronization, frames do not wait for the screen and may tear.
    pub fn set_vertical_sync(&mut self, enabled: bool) {
        if self.vertical_sync != enabled {
            self.vertical_sync = enabled;
            self.swapchain_outdated = true;
        }
    }

    /// Whether images for scenes are being loaded. Draw again soon to show them.
    pub fn is_loading(&self) -> bool {
        self.scenes.as_ref().is_some_and(ScenePass::is_loading)
    }

    /// The scenes of the last frame.
    pub fn stats(&self) -> RenderStats {
        self.scenes
            .as_ref()
            .map_or_else(RenderStats::default, ScenePass::stats)
    }

    /// `before_present` runs right before the frame is handed to the window
    /// system, and only if it is.
    pub fn render(
        &mut self,
        mut ui: UiFrame,
        before_present: impl FnOnce(),
    ) -> Result<RenderOutcome, RendererError> {
        self.frame.wait()?;
        // Must happen even if nothing is drawn: egui sends each update only once.
        self.update_textures(ui.textures_delta)?;
        self.prepare_scenes(&ui.viewports, &mut ui.primitives)?;

        if self.swapchain_outdated {
            self.recreate_swapchain()?;
        }
        let Some(swapchain) = &self.swapchain else {
            return Ok(RenderOutcome::Hidden);
        };

        // SAFETY: the previous frame has finished, so the semaphore is unused.
        let acquired = unsafe {
            self.device.swapchain_loader.acquire_next_image(
                swapchain.raw,
                u64::MAX,
                self.frame.image_available,
                vk::Fence::null(),
            )
        };
        let (image_index, suboptimal) = match acquired {
            Ok(acquired) => acquired,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.swapchain_outdated = true;
                return Ok(RenderOutcome::Retry);
            }
            Err(error) => return Err(error).context("acquire a swapchain image"),
        };
        let image = &swapchain.images[image_index as usize];

        begin_commands(&self.device, &self.frame)?;
        if let Some(scenes) = &mut self.scenes {
            scenes.record(self.frame.command_buffer);
        }
        begin_ui_pass(
            &self.device,
            &self.frame,
            &self.render_pass,
            image,
            swapchain.extent,
        );
        self.ui
            .cmd_draw(
                self.frame.command_buffer,
                swapchain.extent,
                ui.pixels_per_point,
                &ui.primitives,
            )
            .map_err(RendererError::Ui)?;
        end_commands_and_submit(&self.device, &self.frame, image)?;

        let wait_semaphores = [image.render_finished];
        let swapchains = [swapchain.raw];
        let image_indices = [image_index];
        let present_info = vk::PresentInfoKHR::default()
            .wait_semaphores(&wait_semaphores)
            .swapchains(&swapchains)
            .image_indices(&image_indices);
        before_present();
        // SAFETY: the image was acquired above and `render_finished` will be
        // signalled by the work just submitted.
        let presented = unsafe {
            self.device
                .swapchain_loader
                .queue_present(self.device.queue, &present_info)
        };
        match presented {
            Ok(present_suboptimal) => {
                self.swapchain_outdated = suboptimal || present_suboptimal;
                Ok(RenderOutcome::Presented)
            }
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.swapchain_outdated = true;
                Ok(RenderOutcome::Retry)
            }
            Err(error) => Err(error).context("present a swapchain image"),
        }
    }

    /// The previous frame must have finished.
    fn prepare_scenes(
        &mut self,
        viewports: &[ViewportFrame],
        primitives: &mut [ClippedPrimitive],
    ) -> Result<(), RendererError> {
        let scenes = match &mut self.scenes {
            Some(scenes) => scenes,
            None if viewports.is_empty() => return Ok(()),
            scenes => scenes.insert(ScenePass::new(self.device.clone())?),
        };
        scenes.prepare(&mut self.ui, viewports)?;
        for primitive in primitives {
            if let Primitive::Mesh(mesh) = &mut primitive.primitive
                && let TextureId::User(id) = mesh.texture_id
                && let Some(id) = id.checked_sub(ViewportFrame::FIRST_TEXTURE)
                && let Some(texture) = scenes.texture(id)
            {
                mesh.texture_id = texture;
            }
        }
        Ok(())
    }

    /// The previous frame must have finished.
    fn update_textures(&mut self, mut delta: TexturesDelta) -> Result<(), RendererError> {
        for id in self.textures_to_free.drain(..) {
            self.ui.free_texture(id).map_err(RendererError::Ui)?;
        }
        for (id, updates) in delta.set.drain() {
            for update in updates {
                self.ui
                    .set_texture(self.device.queue, self.frame.command_pool, id, &update)
                    .map_err(RendererError::Ui)?;
            }
        }
        // The frame drawn next may still use these.
        self.textures_to_free.extend(delta.free.drain());
        Ok(())
    }

    fn recreate_swapchain(&mut self) -> Result<(), RendererError> {
        self.device.wait_idle()?;
        self.swapchain = Swapchain::new(
            self.device.clone(),
            self.surface.clone(),
            self.render_pass.clone(),
            self.format,
            self.window_size,
            self.vertical_sync,
            self.swapchain.as_ref(),
        )?;
        // Without a swapchain, keep trying until the window has an area again.
        self.swapchain_outdated = self.swapchain.is_none();
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if let Err(error) = self.device.wait_idle() {
            log::error!("{error}");
        }
    }
}

fn begin_commands(device: &Device, frame: &FrameResources) -> Result<(), RendererError> {
    let begin_info =
        vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: the previous frame has finished, so the buffer is not in use. Its
    // pool allows resetting it, which `begin` does implicitly.
    unsafe {
        device
            .raw
            .begin_command_buffer(frame.command_buffer, &begin_info)
    }
    .context("begin a command buffer")
}

fn begin_ui_pass(
    device: &Device,
    frame: &FrameResources,
    render_pass: &RenderPass,
    image: &SwapchainImage,
    extent: vk::Extent2D,
) {
    let clear_values = [vk::ClearValue {
        color: vk::ClearColorValue {
            float32: CLEAR_COLOR,
        },
    }];
    let pass_info = vk::RenderPassBeginInfo::default()
        .render_pass(render_pass.raw)
        .framebuffer(image.framebuffer)
        .render_area(vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent,
        })
        .clear_values(&clear_values);
    // SAFETY: the buffer is recording and the framebuffer matches the pass.
    unsafe {
        device.raw.cmd_begin_render_pass(
            frame.command_buffer,
            &pass_info,
            vk::SubpassContents::INLINE,
        );
    }
}

fn end_commands_and_submit(
    device: &Device,
    frame: &FrameResources,
    image: &SwapchainImage,
) -> Result<(), RendererError> {
    // SAFETY: the buffer is recording inside the render pass.
    unsafe {
        device.raw.cmd_end_render_pass(frame.command_buffer);
        device.raw.end_command_buffer(frame.command_buffer)
    }
    .context("record a command buffer")?;

    let wait_semaphores = [frame.image_available];
    let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
    let command_buffers = [frame.command_buffer];
    let signal_semaphores = [image.render_finished];
    let submits = [vk::SubmitInfo::default()
        .wait_semaphores(&wait_semaphores)
        .wait_dst_stage_mask(&wait_stages)
        .command_buffers(&command_buffers)
        .signal_semaphores(&signal_semaphores)];
    // SAFETY: the fence is signalled and not in use by the GPU. It is only
    // reset here, right before a submission that signals it again.
    unsafe {
        device
            .raw
            .reset_fences(&[frame.finished])
            .context("reset a fence")?;
        device
            .raw
            .queue_submit(device.queue, &submits, frame.finished)
    }
    .context("submit a frame")
}
