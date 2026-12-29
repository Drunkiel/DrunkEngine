//! Draws scenes into textures that the user interface shows.

use std::{collections::HashMap, io::Cursor, mem::offset_of, ops::Range, rc::Rc};

use ash::vk;
use bytemuck::{Pod, Zeroable};
use egui::TextureId;
use egui_ash_renderer::{allocator::DefaultAllocator, vulkan};
use engine_scene::{
    components::Color,
    glam::{Mat4, Vec4},
    mesh::{PrimitiveMesh, Vertex},
    render::{Frustum, LineVertex, RenderView},
    sprites::SpriteVertex,
};

use crate::{
    RenderStats, RendererError, ViewportFrame,
    device::Device,
    error::VkResultExt,
    memory::{Buffer, Image},
    textures::SpriteTextures,
};

type UiRenderer = egui_ash_renderer::Renderer<DefaultAllocator>;

/// The shaders write sRGB values, so that lines blend like the user interface.
const COLOR_FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
/// The user interface expects linear values when it reads a texture.
const SAMPLED_FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;
/// Every device supports four samples for the formats used here.
const SAMPLES: vk::SampleCountFlags = vk::SampleCountFlags::TYPE_4;

/// Same layout as `View` in the shader.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct ViewUniform {
    view_projection: Mat4,
    camera_position: Vec4,
    light_direction: Vec4,
    light_color: Vec4,
    ambient: Vec4,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Instance {
    transform: Mat4,
    color: Vec4,
}

/// Pipelines and meshes shared by all viewports of a window, and the viewports.
pub(crate) struct ScenePass {
    viewports: HashMap<u64, Viewport>,
    meshes: Meshes,
    mesh_pipeline: vk::Pipeline,
    line_pipeline: vk::Pipeline,
    sprite_pipeline: vk::Pipeline,
    overlay_pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,
    /// For pipelines that use the textures of sprites.
    sprite_layout: vk::PipelineLayout,
    sprite_textures: SpriteTextures,
    view_layout: vk::DescriptorSetLayout,
    texture_layout: vk::DescriptorSetLayout,
    sampler: vk::Sampler,
    render_pass: vk::RenderPass,
    depth_format: vk::Format,
    device: Rc<Device>,
}

impl ScenePass {
    pub fn new(device: Rc<Device>) -> Result<Self, RendererError> {
        let depth_format = choose_depth_format(&device)?;
        // Start with null handles so that `Drop` cleans up if a step fails.
        // Destroying a null handle is a no-op.
        let mut pass = Self {
            viewports: HashMap::new(),
            meshes: Meshes::new(device.clone())?,
            mesh_pipeline: vk::Pipeline::null(),
            line_pipeline: vk::Pipeline::null(),
            sprite_pipeline: vk::Pipeline::null(),
            overlay_pipeline: vk::Pipeline::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            sprite_layout: vk::PipelineLayout::null(),
            sprite_textures: SpriteTextures::new(device.clone())?,
            view_layout: vk::DescriptorSetLayout::null(),
            texture_layout: vk::DescriptorSetLayout::null(),
            sampler: vk::Sampler::null(),
            render_pass: vk::RenderPass::null(),
            depth_format,
            device,
        };
        let device = &pass.device.raw;
        pass.render_pass = create_render_pass(device, depth_format)?;
        pass.texture_layout =
            vulkan::create_vulkan_descriptor_set_layout(device).map_err(RendererError::Ui)?;

        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        // SAFETY: no optional features are used.
        pass.sampler =
            unsafe { device.create_sampler(&sampler_info, None) }.context("create a sampler")?;

        let bindings = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)];
        let layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        // SAFETY: the create info only points to data that outlives the call.
        pass.view_layout = unsafe { device.create_descriptor_set_layout(&layout_info, None) }
            .context("create a descriptor set layout")?;

        let set_layouts = [pass.view_layout];
        let layout_info = vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts);
        // SAFETY: as above.
        pass.pipeline_layout = unsafe { device.create_pipeline_layout(&layout_info, None) }
            .context("create a pipeline layout")?;

        let set_layouts = [pass.view_layout, pass.sprite_textures.layout()];
        let layout_info = vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts);
        // SAFETY: as above.
        pass.sprite_layout = unsafe { device.create_pipeline_layout(&layout_info, None) }
            .context("create a pipeline layout")?;

        [
            pass.mesh_pipeline,
            pass.line_pipeline,
            pass.sprite_pipeline,
            pass.overlay_pipeline,
        ] = create_pipelines(
            device,
            pass.pipeline_layout,
            pass.sprite_layout,
            pass.render_pass,
        )?;
        Ok(pass)
    }

    /// Updates the viewports to match `frames` and removes all others.
    /// The GPU must not be using them.
    pub fn prepare(
        &mut self,
        ui: &mut UiRenderer,
        frames: &[ViewportFrame],
    ) -> Result<(), RendererError> {
        self.viewports.retain(|id, viewport| {
            let used = frames.iter().any(|frame| frame.id == *id);
            if !used {
                ui.remove_user_texture(viewport.texture);
            }
            used
        });
        self.sprite_textures.begin();
        for frame in frames {
            let max = self.device.max_texture_side;
            let extent = vk::Extent2D {
                width: frame.size[0].clamp(1, max),
                height: frame.size[1].clamp(1, max),
            };
            let matches = self
                .viewports
                .get(&frame.id)
                .is_some_and(|viewport| viewport.extent == extent);
            if !matches {
                let viewport = Viewport::new(self, ui, extent)?;
                if let Some(old) = self.viewports.insert(frame.id, viewport) {
                    ui.remove_user_texture(old.texture);
                }
            }
            if let Some(viewport) = self.viewports.get_mut(&frame.id) {
                viewport.upload(&frame.view, &mut self.sprite_textures)?;
            }
        }
        Ok(())
    }

    pub fn stats(&self) -> RenderStats {
        let mut stats = RenderStats::default();
        for viewport in self.viewports.values() {
            stats.objects += viewport.sprite_objects;
            let indices: u32 = viewport.sprite_draws.iter().map(|d| d.index_count).sum();
            stats.triangles += u64::from(indices / 3);
        }
        for draw in self.viewports.values().flat_map(|viewport| &viewport.draws) {
            stats.objects += draw.count;
            let triangles = draw.mesh.data().indices.len() / 3;
            stats.triangles += u64::from(draw.count) * triangles as u64;
        }
        stats
    }

    /// The texture with the picture of a viewport.
    pub fn texture(&self, id: u64) -> Option<TextureId> {
        self.viewports.get(&id).map(|viewport| viewport.texture)
    }

    /// Records drawing all viewports. Must be called outside of a render pass.
    pub fn record(&mut self, commands: vk::CommandBuffer) {
        self.sprite_textures.record_uploads(commands);
        for viewport in self.viewports.values() {
            self.record_viewport(commands, viewport);
        }
    }

    fn record_viewport(&self, commands: vk::CommandBuffer, viewport: &Viewport) {
        let device = &self.device.raw;
        let [r, g, b] = viewport.background;
        // One for each attachment of the render pass; the last one is not cleared.
        let clear_values = [
            vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [r, g, b, 1.0],
                },
            },
            vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue {
                    depth: 1.0,
                    stencil: 0,
                },
            },
        ];
        let area = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: viewport.extent,
        };
        let pass_info = vk::RenderPassBeginInfo::default()
            .render_pass(self.render_pass)
            .framebuffer(viewport.framebuffer)
            .render_area(area)
            .clear_values(&clear_values);
        let size = vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: viewport.extent.width as f32,
            height: viewport.extent.height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        // SAFETY: the command buffer is recording outside of a render pass. All
        // resources live until the next `prepare`, which happens only after the GPU
        // has finished this frame. The draws stay within the uploaded data.
        unsafe {
            device.cmd_begin_render_pass(commands, &pass_info, vk::SubpassContents::INLINE);
            device.cmd_set_viewport(commands, 0, &[size]);
            device.cmd_set_scissor(commands, 0, &[area]);
            device.cmd_bind_descriptor_sets(
                commands,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout,
                0,
                &[viewport.view_set],
                &[],
            );

            device.cmd_bind_pipeline(
                commands,
                vk::PipelineBindPoint::GRAPHICS,
                self.mesh_pipeline,
            );
            let buffers = [self.meshes.vertices.raw, viewport.instances.raw];
            device.cmd_bind_vertex_buffers(commands, 0, &buffers, &[0, 0]);
            device.cmd_bind_index_buffer(
                commands,
                self.meshes.indices.raw,
                0,
                vk::IndexType::UINT32,
            );
            for draw in &viewport.draws {
                let mesh = &self.meshes.ranges[&draw.mesh];
                device.cmd_draw_indexed(
                    commands,
                    mesh.index_count,
                    draw.count,
                    mesh.first_index,
                    mesh.first_vertex,
                    draw.first_instance,
                );
            }

            let background = viewport.background_lines;
            self.record_lines(commands, viewport, 0..background);
            self.record_sprites(commands, viewport, false);
            self.record_lines(commands, viewport, background..viewport.line_vertices);
            self.record_sprites(commands, viewport, true);
            device.cmd_end_render_pass(commands);
        }
    }

    /// # Safety
    /// As for the draws in `record_viewport`, from where this is called.
    unsafe fn record_lines(
        &self,
        commands: vk::CommandBuffer,
        viewport: &Viewport,
        vertices: Range<u32>,
    ) {
        if vertices.is_empty() {
            return;
        }
        let device = &self.device.raw;
        let point = vk::PipelineBindPoint::GRAPHICS;
        // SAFETY: guaranteed by the caller.
        unsafe {
            device.cmd_bind_pipeline(commands, point, self.line_pipeline);
            device.cmd_bind_vertex_buffers(commands, 0, &[viewport.lines.raw], &[0]);
            device.cmd_draw(commands, vertices.len() as u32, 1, vertices.start, 0);
        }
    }

    /// # Safety
    /// As for the draws in `record_viewport`, from where this is called.
    unsafe fn record_sprites(
        &self,
        commands: vk::CommandBuffer,
        viewport: &Viewport,
        is_overlay: bool,
    ) {
        let device = &self.device.raw;
        let mut draws = viewport
            .sprite_draws
            .iter()
            .filter(|draw| draw.is_overlay == is_overlay)
            .peekable();
        if draws.peek().is_none() {
            return;
        }
        let pipeline = if is_overlay {
            self.overlay_pipeline
        } else {
            self.sprite_pipeline
        };
        let point = vk::PipelineBindPoint::GRAPHICS;
        // SAFETY: guaranteed by the caller. Both layouts have the same first set, so it
        // stays bound for the pipelines that follow.
        unsafe {
            device.cmd_bind_pipeline(commands, point, pipeline);
            let vertices = [viewport.sprite_vertices.raw];
            device.cmd_bind_vertex_buffers(commands, 0, &vertices, &[0]);
            let indices = viewport.sprite_indices.raw;
            device.cmd_bind_index_buffer(commands, indices, 0, vk::IndexType::UINT32);
            for draw in draws {
                let sets = [viewport.view_set, draw.texture];
                device.cmd_bind_descriptor_sets(commands, point, self.sprite_layout, 0, &sets, &[]);
                device.cmd_draw_indexed(commands, draw.index_count, 1, draw.first_index, 0, 0);
            }
            device.cmd_bind_descriptor_sets(
                commands,
                point,
                self.pipeline_layout,
                0,
                &[viewport.view_set],
                &[],
            );
        }
    }
}

impl Drop for ScenePass {
    fn drop(&mut self) {
        let device = &self.device.raw;
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        unsafe {
            device.destroy_pipeline(self.mesh_pipeline, None);
            device.destroy_pipeline(self.line_pipeline, None);
            device.destroy_pipeline(self.sprite_pipeline, None);
            device.destroy_pipeline(self.overlay_pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
            device.destroy_pipeline_layout(self.sprite_layout, None);
            device.destroy_descriptor_set_layout(self.view_layout, None);
            device.destroy_descriptor_set_layout(self.texture_layout, None);
            device.destroy_sampler(self.sampler, None);
            device.destroy_render_pass(self.render_pass, None);
        }
    }
}

struct MeshRange {
    first_index: u32,
    index_count: u32,
    first_vertex: i32,
}

/// All built-in meshes in one pair of buffers.
struct Meshes {
    vertices: Buffer,
    indices: Buffer,
    ranges: HashMap<PrimitiveMesh, MeshRange>,
}

impl Meshes {
    fn new(device: Rc<Device>) -> Result<Self, RendererError> {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut ranges = HashMap::new();
        for mesh in PrimitiveMesh::ALL {
            let data = mesh.data();
            ranges.insert(
                mesh,
                MeshRange {
                    first_index: indices.len() as u32,
                    index_count: data.indices.len() as u32,
                    first_vertex: vertices.len() as i32,
                },
            );
            vertices.extend(&data.vertices);
            indices.extend(&data.indices);
        }
        let upload = |usage, bytes: &[u8]| {
            let mut buffer = Buffer::new(device.clone(), usage, bytes.len())?;
            buffer.write(usage, bytes)?;
            Ok::<_, RendererError>(buffer)
        };
        Ok(Self {
            vertices: upload(
                vk::BufferUsageFlags::VERTEX_BUFFER,
                bytemuck::cast_slice(&vertices),
            )?,
            indices: upload(
                vk::BufferUsageFlags::INDEX_BUFFER,
                bytemuck::cast_slice(&indices),
            )?,
            ranges,
        })
    }
}

/// Instances that use the same mesh.
struct Draw {
    mesh: PrimitiveMesh,
    first_instance: u32,
    count: u32,
}

/// Triangles of sprites with the same texture.
struct SpriteDraw {
    texture: vk::DescriptorSet,
    is_overlay: bool,
    first_index: u32,
    index_count: u32,
}

/// A picture of a scene and the data to draw it.
struct Viewport {
    extent: vk::Extent2D,
    texture: TextureId,
    framebuffer: vk::Framebuffer,
    view_set: vk::DescriptorSet,
    view_pool: vk::DescriptorPool,
    texture_pool: vk::DescriptorPool,
    view_buffer: Buffer,
    instances: Buffer,
    lines: Buffer,
    sprite_vertices: Buffer,
    sprite_indices: Buffer,
    sprite_draws: Vec<SpriteDraw>,
    sprite_objects: u32,
    background: [f32; 3],
    draws: Vec<Draw>,
    line_vertices: u32,
    /// The first ones, which are drawn before sprites.
    background_lines: u32,
    /// Multisampled color and depth, and the finished picture.
    images: [Image; 3],
    device: Rc<Device>,
}

impl Viewport {
    fn new(
        pass: &ScenePass,
        ui: &mut UiRenderer,
        extent: vk::Extent2D,
    ) -> Result<Self, RendererError> {
        let image = |format, samples, usage, aspect, sampled| {
            Image::new(
                pass.device.clone(),
                extent,
                format,
                samples,
                usage,
                aspect,
                sampled,
            )
        };
        let images = [
            image(
                COLOR_FORMAT,
                SAMPLES,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT,
                vk::ImageAspectFlags::COLOR,
                None,
            )?,
            image(
                pass.depth_format,
                SAMPLES,
                vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
                    | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT,
                vk::ImageAspectFlags::DEPTH,
                None,
            )?,
            image(
                COLOR_FORMAT,
                vk::SampleCountFlags::TYPE_1,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
                vk::ImageAspectFlags::COLOR,
                Some(SAMPLED_FORMAT),
            )?,
        ];
        let buffer = |usage, size| Buffer::new(pass.device.clone(), usage, size);
        let mut viewport = Self {
            extent,
            texture: TextureId::default(),
            framebuffer: vk::Framebuffer::null(),
            view_set: vk::DescriptorSet::null(),
            view_pool: vk::DescriptorPool::null(),
            texture_pool: vk::DescriptorPool::null(),
            view_buffer: buffer(
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                size_of::<ViewUniform>(),
            )?,
            instances: buffer(vk::BufferUsageFlags::VERTEX_BUFFER, 0)?,
            lines: buffer(vk::BufferUsageFlags::VERTEX_BUFFER, 0)?,
            sprite_vertices: buffer(vk::BufferUsageFlags::VERTEX_BUFFER, 0)?,
            sprite_indices: buffer(vk::BufferUsageFlags::INDEX_BUFFER, 0)?,
            sprite_draws: Vec::new(),
            sprite_objects: 0,
            background: [0.0; 3],
            draws: Vec::new(),
            line_vertices: 0,
            background_lines: 0,
            images,
            device: pass.device.clone(),
        };
        let device = &pass.device.raw;

        let attachments = [0, 1, 2].map(|i: usize| viewport.images[i].view);
        let framebuffer_info = vk::FramebufferCreateInfo::default()
            .render_pass(pass.render_pass)
            .attachments(&attachments)
            .width(extent.width)
            .height(extent.height)
            .layers(1);
        // SAFETY: the images have the formats, sample counts and order of the pass.
        viewport.framebuffer = unsafe { device.create_framebuffer(&framebuffer_info, None) }
            .context("create a framebuffer")?;

        let sizes = [vk::DescriptorPoolSize {
            ty: vk::DescriptorType::UNIFORM_BUFFER,
            descriptor_count: 1,
        }];
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .pool_sizes(&sizes)
            .max_sets(1);
        // SAFETY: the create info only points to data that outlives the call.
        viewport.view_pool = unsafe { device.create_descriptor_pool(&pool_info, None) }
            .context("create a descriptor pool")?;
        let set_layouts = [pass.view_layout];
        let set_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(viewport.view_pool)
            .set_layouts(&set_layouts);
        // SAFETY: the pool has room for this one set; exactly one is returned.
        viewport.view_set = unsafe { device.allocate_descriptor_sets(&set_info) }
            .context("allocate a descriptor set")?[0];
        let buffer_info = [vk::DescriptorBufferInfo {
            buffer: viewport.view_buffer.raw,
            offset: 0,
            range: vk::WHOLE_SIZE,
        }];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(viewport.view_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .buffer_info(&buffer_info);
        // SAFETY: the set is not in use yet. The buffer never grows, so its handle
        // stays valid.
        unsafe { device.update_descriptor_sets(&[write], &[]) };

        viewport.texture_pool =
            vulkan::create_vulkan_descriptor_pool(device, 1).map_err(RendererError::Ui)?;
        let texture_set = vulkan::create_vulkan_descriptor_set(
            device,
            pass.texture_layout,
            viewport.texture_pool,
            viewport.images[2].sampled_view,
            pass.sampler,
        )
        .map_err(RendererError::Ui)?;
        viewport.texture = ui.add_user_texture(texture_set);
        Ok(viewport)
    }

    fn upload(
        &mut self,
        view: &RenderView,
        textures: &mut SpriteTextures,
    ) -> Result<(), RendererError> {
        let uniform = ViewUniform {
            view_projection: view.projection * view.view,
            camera_position: view.view.inverse().w_axis,
            light_direction: view.light.direction.extend(0.0),
            light_color: view.light.color.extend(0.0),
            ambient: view.light.ambient.extend(0.0),
        };
        self.view_buffer
            .write(vk::BufferUsageFlags::UNIFORM_BUFFER, &[uniform])?;

        let frustum = Frustum::new(uniform.view_projection);
        let mut instances = Vec::with_capacity(view.meshes.len());
        // Many objects have the same color, and the conversion takes time.
        let mut color = Color::WHITE;
        let mut linear = color.to_linear();
        self.draws.clear();
        for mesh in PrimitiveMesh::ALL {
            let first_instance = instances.len() as u32;
            for instance in view.meshes.iter().filter(|instance| instance.mesh == mesh) {
                let (center, radius) = mesh.bounding_sphere(instance.transform);
                if !frustum.contains_sphere(center, radius) {
                    continue;
                }
                if instance.color != color {
                    color = instance.color;
                    linear = color.to_linear();
                }
                instances.push(Instance {
                    transform: instance.transform,
                    color: linear.extend(1.0),
                });
            }
            let count = instances.len() as u32 - first_instance;
            if count > 0 {
                self.draws.push(Draw {
                    mesh,
                    first_instance,
                    count,
                });
            }
        }
        self.instances
            .write(vk::BufferUsageFlags::VERTEX_BUFFER, &instances)?;
        self.lines
            .write(vk::BufferUsageFlags::VERTEX_BUFFER, &view.lines)?;
        self.line_vertices = view.lines.len() as u32;
        self.background_lines = view.background_lines.min(view.lines.len()) as u32;
        let sprites = &view.sprites;
        self.sprite_vertices
            .write(vk::BufferUsageFlags::VERTEX_BUFFER, &sprites.vertices)?;
        self.sprite_indices
            .write(vk::BufferUsageFlags::INDEX_BUFFER, &sprites.indices)?;
        self.sprite_objects = sprites.objects;
        self.sprite_draws.clear();
        for batch in &sprites.batches {
            self.sprite_draws.push(SpriteDraw {
                texture: textures.get(&batch.texture)?,
                is_overlay: batch.is_overlay,
                first_index: batch.first_index,
                index_count: batch.index_count,
            });
        }
        let background = view.background;
        self.background = [background.r, background.g, background.b];
        Ok(())
    }
}

impl Drop for Viewport {
    fn drop(&mut self) {
        let device = &self.device.raw;
        // SAFETY: viewports are only dropped while the GPU does not use them.
        // Destroying the pools frees their sets.
        unsafe {
            device.destroy_framebuffer(self.framebuffer, None);
            device.destroy_descriptor_pool(self.view_pool, None);
            device.destroy_descriptor_pool(self.texture_pool, None);
        }
    }
}

fn choose_depth_format(device: &Device) -> Result<vk::Format, RendererError> {
    // The first two have the same precision for this use, and every device
    // supports at least one of them.
    [vk::Format::D32_SFLOAT, vk::Format::X8_D24_UNORM_PACK32]
        .into_iter()
        .find(|format| {
            // SAFETY: the physical device belongs to this instance.
            let properties = unsafe {
                device
                    .instance
                    .raw
                    .get_physical_device_format_properties(device.physical, *format)
            };
            properties
                .optimal_tiling_features
                .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
        })
        .ok_or(RendererError::NoSuitableDevice)
}

fn create_render_pass(
    device: &ash::Device,
    depth_format: vk::Format,
) -> Result<vk::RenderPass, RendererError> {
    let multisampled = |format| {
        vk::AttachmentDescription::default()
            .format(format)
            .samples(SAMPLES)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
    };
    let attachments = [
        multisampled(COLOR_FORMAT).final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
        multisampled(depth_format).final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL),
        vk::AttachmentDescription::default()
            .format(COLOR_FORMAT)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
    ];
    let reference = |attachment, layout| {
        vk::AttachmentReference::default()
            .attachment(attachment)
            .layout(layout)
    };
    let color = [reference(0, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let depth = reference(1, vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    let resolve = [reference(2, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color)
        .depth_stencil_attachment(&depth)
        .resolve_attachments(&resolve)];
    // The user interface samples the picture later in the same frame.
    let dependencies = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            )
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            ),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    let info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(&subpasses)
        .dependencies(&dependencies);
    // SAFETY: the create info only points to data that outlives the call.
    unsafe { device.create_render_pass(&info, None) }.context("create a render pass")
}

/// Returns the pipelines for meshes, lines, sprites and overlays.
fn create_pipelines(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    sprite_layout: vk::PipelineLayout,
    render_pass: vk::RenderPass,
) -> Result<[vk::Pipeline; 4], RendererError> {
    let code = include_bytes!(concat!(env!("OUT_DIR"), "/scene.spv"));
    let code = ash::util::read_spv(&mut Cursor::new(code)).map_err(RendererError::Shader)?;
    let module_info = vk::ShaderModuleCreateInfo::default().code(&code);
    // SAFETY: the code was generated and validated by the build script.
    let module = unsafe { device.create_shader_module(&module_info, None) }
        .context("create a shader module")?;

    let attribute =
        |location, binding, format, offset: usize| vk::VertexInputAttributeDescription {
            location,
            binding,
            format,
            offset: offset as u32,
        };
    let vec3 = vk::Format::R32G32B32_SFLOAT;
    let vec4 = vk::Format::R32G32B32A32_SFLOAT;
    let mesh_bindings = [
        vk::VertexInputBindingDescription {
            binding: 0,
            stride: size_of::<Vertex>() as u32,
            input_rate: vk::VertexInputRate::VERTEX,
        },
        vk::VertexInputBindingDescription {
            binding: 1,
            stride: size_of::<Instance>() as u32,
            input_rate: vk::VertexInputRate::INSTANCE,
        },
    ];
    let mesh_attributes = [
        attribute(0, 0, vec3, offset_of!(Vertex, position)),
        attribute(1, 0, vec3, offset_of!(Vertex, normal)),
        // The columns of the matrix.
        attribute(2, 1, vec4, 0),
        attribute(3, 1, vec4, 16),
        attribute(4, 1, vec4, 32),
        attribute(5, 1, vec4, 48),
        attribute(6, 1, vec4, offset_of!(Instance, color)),
    ];
    let line_bindings = [vk::VertexInputBindingDescription {
        binding: 0,
        stride: size_of::<LineVertex>() as u32,
        input_rate: vk::VertexInputRate::VERTEX,
    }];
    let line_attributes = [
        attribute(0, 0, vec3, offset_of!(LineVertex, position)),
        attribute(1, 0, vec4, offset_of!(LineVertex, color)),
    ];
    let sprite_bindings = [vk::VertexInputBindingDescription {
        binding: 0,
        stride: size_of::<SpriteVertex>() as u32,
        input_rate: vk::VertexInputRate::VERTEX,
    }];
    let sprite_attributes = [
        attribute(0, 0, vec3, offset_of!(SpriteVertex, position)),
        attribute(
            1,
            0,
            vk::Format::R32G32_SFLOAT,
            offset_of!(SpriteVertex, uv),
        ),
        attribute(
            2,
            0,
            vk::Format::R8G8B8A8_UNORM,
            offset_of!(SpriteVertex, color),
        ),
    ];

    let stage = |stage, name| {
        vk::PipelineShaderStageCreateInfo::default()
            .stage(stage)
            .module(module)
            .name(name)
    };
    let mesh_stages = [
        stage(vk::ShaderStageFlags::VERTEX, c"mesh_vertex"),
        stage(vk::ShaderStageFlags::FRAGMENT, c"mesh_fragment"),
    ];
    let line_stages = [
        stage(vk::ShaderStageFlags::VERTEX, c"line_vertex"),
        stage(vk::ShaderStageFlags::FRAGMENT, c"line_fragment"),
    ];
    let sprite_stages = [
        stage(vk::ShaderStageFlags::VERTEX, c"sprite_vertex"),
        stage(vk::ShaderStageFlags::FRAGMENT, c"sprite_fragment"),
    ];
    let overlay_stages = [
        stage(vk::ShaderStageFlags::VERTEX, c"overlay_vertex"),
        stage(vk::ShaderStageFlags::FRAGMENT, c"sprite_fragment"),
    ];
    let sprite_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&sprite_bindings)
        .vertex_attribute_descriptions(&sprite_attributes);
    let mesh_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&mesh_bindings)
        .vertex_attribute_descriptions(&mesh_attributes);
    let line_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&line_bindings)
        .vertex_attribute_descriptions(&line_attributes);
    let triangles = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let lines = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::LINE_LIST);

    let viewport_state = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        // The shader handles surfaces seen from behind.
        .cull_mode(vk::CullModeFlags::NONE)
        .line_width(1.0);
    let multisample =
        vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(SAMPLES);
    let mesh_depth = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(true)
        .depth_compare_op(vk::CompareOp::LESS);
    let line_depth = mesh_depth
        .depth_write_enable(false)
        .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL);
    let overlay_depth = vk::PipelineDepthStencilStateCreateInfo::default();
    let opaque = [vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::RGBA)];
    let transparent = [vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::RGBA)
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        // The picture itself stays opaque.
        .src_alpha_blend_factor(vk::BlendFactor::ZERO)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE)
        .alpha_blend_op(vk::BlendOp::ADD)];
    // The colors of sprites are multiplied by their alpha already.
    let multiplied = [transparent[0].src_color_blend_factor(vk::BlendFactor::ONE)];
    let sprite_blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&multiplied);
    let mesh_blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&opaque);
    let line_blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&transparent);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

    let common = vk::GraphicsPipelineCreateInfo::default()
        .viewport_state(&viewport_state)
        .rasterization_state(&rasterization)
        .multisample_state(&multisample)
        .dynamic_state(&dynamic)
        .layout(layout)
        .render_pass(render_pass)
        .subpass(0);
    let infos = [
        common
            .stages(&mesh_stages)
            .vertex_input_state(&mesh_input)
            .input_assembly_state(&triangles)
            .depth_stencil_state(&mesh_depth)
            .color_blend_state(&mesh_blend),
        common
            .stages(&line_stages)
            .vertex_input_state(&line_input)
            .input_assembly_state(&lines)
            .depth_stencil_state(&line_depth)
            .color_blend_state(&line_blend),
        common
            .stages(&sprite_stages)
            .vertex_input_state(&sprite_input)
            .input_assembly_state(&triangles)
            .depth_stencil_state(&line_depth)
            .color_blend_state(&sprite_blend)
            .layout(sprite_layout),
        common
            .stages(&overlay_stages)
            .vertex_input_state(&sprite_input)
            .input_assembly_state(&triangles)
            .depth_stencil_state(&overlay_depth)
            .color_blend_state(&sprite_blend)
            .layout(sprite_layout),
    ];
    // SAFETY: the states above match the shader and the render pass.
    let result =
        unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &infos, None) };
    // SAFETY: pipelines do not need the module once they have been created.
    unsafe { device.destroy_shader_module(module, None) };
    match result {
        Ok(pipelines) => Ok(std::array::from_fn(|index| pipelines[index])),
        Err((pipelines, error)) => {
            for pipeline in pipelines {
                // SAFETY: the pipeline is null or was just created and is not used.
                unsafe { device.destroy_pipeline(pipeline, None) };
            }
            Err(error).context("create the scene pipelines")
        }
    }
}
