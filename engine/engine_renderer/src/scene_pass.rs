//! Draws scenes into textures that the user interface shows.

use std::collections::HashMap;
use std::{ops::Range, rc::Rc};

use ash::vk;
use egui::TextureId;
use egui_ash_renderer::{allocator::DefaultAllocator, vulkan};
use engine_scene::{
    engine_assets::SurfaceMode,
    glam::{Vec4, Vec4Swizzles, uvec4, vec4},
    render::{Frustum, LightKind, MeshInstance, RenderView, SceneContents},
    sprites::SpriteTexture,
};

use crate::{
    RenderStats, RendererError, ViewportFrame,
    device::Device,
    environment::Skies,
    error::VkResultExt,
    materials::MaterialTextures,
    memory::{Buffer, Image, ImageOptions},
    meshes::Meshes,
    pipelines::{Layouts, MeshKind, Pipelines, Sides, shadow_index},
    shadows::{Cascade, ShadowMaps, divide},
    textures::SpriteTextures,
    uniforms::{CASCADES, Instance, LightUniform, MaterialUniform, ViewUniform},
    uploads::Uploads,
};

type UiRenderer = egui_ash_renderer::Renderer<DefaultAllocator>;

/// The shaders write sRGB values, so that lines blend like the user interface.
const COLOR_FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
/// The user interface expects linear values when it reads a texture.
const SAMPLED_FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;
/// Every device supports four samples for the formats used here.
pub(crate) const SAMPLES: vk::SampleCountFlags = vk::SampleCountFlags::TYPE_4;

/// The size of the shadow maps while no light has shadows.
const NO_SHADOWS: u32 = 1;

/// Everything that the viewports of a window share, and the viewports.
pub(crate) struct ScenePass {
    viewports: HashMap<u64, Viewport>,
    uploads: Uploads,
    meshes: Meshes,
    materials: MaterialTextures,
    skies: Skies,
    sprite_textures: SpriteTextures,
    shadow_maps: ShadowMaps,
    shadow_sampler: vk::Sampler,
    pipelines: Pipelines,
    layouts: Layouts,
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
        let mut uploads = Uploads::new(device.clone());
        // Start with null handles so that `Drop` cleans up if a step fails.
        // Destroying a null handle is a no-op.
        let mut pass = Self {
            viewports: HashMap::new(),
            meshes: Meshes::new(device.clone()),
            materials: MaterialTextures::new(device.clone(), &mut uploads)?,
            skies: Skies::new(device.clone(), &mut uploads)?,
            sprite_textures: SpriteTextures::new(device.clone())?,
            shadow_maps: ShadowMaps::new(device.clone(), depth_format, NO_SHADOWS)?,
            uploads,
            shadow_sampler: vk::Sampler::null(),
            pipelines: Pipelines::default(),
            layouts: Layouts {
                view: vk::PipelineLayout::null(),
                materials: vk::PipelineLayout::null(),
                sprites: vk::PipelineLayout::null(),
            },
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
        let filter = if can_filter(&pass.device, depth_format) {
            vk::Filter::LINEAR
        } else {
            vk::Filter::NEAREST
        };
        // Reports how much of what is around a point is closer to the light. Outside of
        // the map there are no shadows.
        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(filter)
            .min_filter(filter)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_BORDER)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_BORDER)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_BORDER)
            .border_color(vk::BorderColor::FLOAT_OPAQUE_WHITE)
            .compare_enable(true)
            .compare_op(vk::CompareOp::LESS_OR_EQUAL);
        // SAFETY: as above.
        pass.shadow_sampler =
            unsafe { device.create_sampler(&sampler_info, None) }.context("create a sampler")?;

        pass.view_layout = create_view_layout(device)?;
        let create_layout = |sets: &[vk::DescriptorSetLayout]| {
            let info = vk::PipelineLayoutCreateInfo::default().set_layouts(sets);
            // SAFETY: the create info only points to data that outlives the call.
            unsafe { device.create_pipeline_layout(&info, None) }
                .context("create a pipeline layout")
        };
        pass.layouts.view = create_layout(&[pass.view_layout])?;
        pass.layouts.materials = create_layout(&[pass.view_layout, pass.materials.layout()])?;
        let texture = pass.sprite_textures.layout();
        pass.layouts.sprites = create_layout(&[pass.view_layout, texture, texture])?;
        pass.pipelines = Pipelines::new(
            device,
            &pass.layouts,
            pass.render_pass,
            pass.shadow_maps.render_pass,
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
        self.uploads.begin();
        self.meshes.begin();
        self.materials.begin(&mut self.uploads)?;
        self.skies.begin(&mut self.uploads)?;
        self.sprite_textures.begin();
        let shadows = frames
            .iter()
            .filter_map(|frame| frame.view.contents.shadows);
        if let Some(resolution) = shadows.map(|shadows| shadows.quality.resolution).max() {
            let resolution = resolution.clamp(16, self.device.max_texture_side);
            if self.shadow_maps.resolution != resolution {
                // All of these are compatible, so the pipelines stay valid.
                self.shadow_maps =
                    ShadowMaps::new(self.device.clone(), self.depth_format, resolution)?;
            }
        }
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
            if let Some(mut viewport) = self.viewports.remove(&frame.id) {
                let result = viewport.upload(&frame.view, self);
                self.viewports.insert(frame.id, viewport);
                result?;
            }
        }
        Ok(())
    }

    pub fn stats(&self) -> RenderStats {
        let mut stats = RenderStats::default();
        for viewport in self.viewports.values() {
            stats.objects += viewport.sprite_objects + viewport.objects;
            let sprites = viewport
                .sprite_draws
                .iter()
                .map(|d| u64::from(d.index_count));
            let meshes = viewport.draws.iter().chain(&viewport.transparent_draws);
            let meshes = meshes.map(|d| u64::from(d.index_count) * u64::from(d.count));
            stats.triangles += sprites.chain(meshes).sum::<u64>() / 3;
        }
        stats
    }

    /// Whether images are being loaded, so that the pictures will change.
    pub fn is_loading(&self) -> bool {
        self.materials.is_loading() || self.skies.is_loading()
    }

    /// The texture with the picture of a viewport.
    pub fn texture(&self, id: u64) -> Option<TextureId> {
        self.viewports.get(&id).map(|viewport| viewport.texture)
    }

    /// Records drawing all viewports. Must be called outside of a render pass.
    pub fn record(&mut self, commands: vk::CommandBuffer) {
        self.uploads.record(commands);
        for viewport in self.viewports.values() {
            let has_shadows = !viewport.shadow_draws.iter().all(Vec::is_empty);
            if viewport.uses_shadows || has_shadows || !self.shadow_maps.is_ready {
                self.record_shadows(commands, viewport);
                self.shadow_maps.is_ready = true;
            }
            self.record_viewport(commands, viewport);
        }
    }

    fn record_shadows(&self, commands: vk::CommandBuffer, viewport: &Viewport) {
        for (layer, draws) in viewport.shadow_draws.iter().enumerate() {
            // SAFETY: the command buffer is recording outside of a render pass. All
            // resources live until the GPU has finished this frame.
            unsafe {
                self.shadow_maps.record(commands, layer, || {
                    self.record_meshes(commands, viewport, draws, &self.pipelines.shadows);
                });
            }
        }
    }

    /// # Safety
    /// As for the draws in `record_viewport`, from where this is called.
    unsafe fn record_meshes(
        &self,
        commands: vk::CommandBuffer,
        viewport: &Viewport,
        draws: &[Draw],
        pipelines: &[vk::Pipeline],
    ) {
        let device = &self.device.raw;
        let point = vk::PipelineBindPoint::GRAPHICS;
        let layout = self.layouts.materials;
        let mut last: Option<&Draw> = None;
        for draw in draws {
            // SAFETY: guaranteed by the caller.
            unsafe {
                if last.is_none() {
                    let sets = [viewport.view_set];
                    device.cmd_bind_descriptor_sets(commands, point, layout, 0, &sets, &[]);
                }
                if last.is_none_or(|last| last.pipeline != draw.pipeline) {
                    device.cmd_bind_pipeline(commands, point, pipelines[draw.pipeline]);
                }
                if last.is_none_or(|last| last.material != draw.material) {
                    let sets = [draw.material];
                    device.cmd_bind_descriptor_sets(commands, point, layout, 1, &sets, &[]);
                }
                let mesh = &draw.mesh;
                if last.is_none_or(|last| last.mesh != *mesh) {
                    let buffers = [mesh.buffer, viewport.instances.raw, mesh.buffer];
                    let offsets = [mesh.vertices, 0, mesh.skin.unwrap_or(0)];
                    let count = if mesh.skin.is_some() { 3 } else { 2 };
                    let (buffers, offsets) = (&buffers[..count], &offsets[..count]);
                    device.cmd_bind_vertex_buffers(commands, 0, buffers, offsets);
                    let kind = vk::IndexType::UINT32;
                    device.cmd_bind_index_buffer(commands, mesh.buffer, mesh.indices, kind);
                }
                device.cmd_draw_indexed(
                    commands,
                    draw.index_count,
                    draw.count,
                    draw.first_index,
                    0,
                    draw.first_instance,
                );
            }
            last = Some(draw);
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
            let point = vk::PipelineBindPoint::GRAPHICS;
            self.record_meshes(commands, viewport, &viewport.draws, &self.pipelines.meshes);
            let sets = [viewport.view_set];
            device.cmd_bind_descriptor_sets(commands, point, self.layouts.view, 0, &sets, &[]);
            if viewport.shows_sky {
                device.cmd_bind_pipeline(commands, point, self.pipelines.sky);
                device.cmd_draw(commands, 3, 1, 0, 0);
            }
            let background = viewport.background_lines;
            self.record_lines(commands, viewport, 0..background);
            let transparent = &viewport.transparent_draws;
            self.record_meshes(commands, viewport, transparent, &self.pipelines.meshes);
            device.cmd_bind_descriptor_sets(commands, point, self.layouts.view, 0, &sets, &[]);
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
            device.cmd_bind_pipeline(commands, point, self.pipelines.lines);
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
            self.pipelines.overlays
        } else {
            self.pipelines.sprites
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
                let sets = [viewport.view_set, draw.texture, draw.mask];
                device.cmd_bind_descriptor_sets(
                    commands,
                    point,
                    self.layouts.sprites,
                    0,
                    &sets,
                    &[],
                );
                device.cmd_draw_indexed(commands, draw.index_count, 1, draw.first_index, 0, 0);
            }
            device.cmd_bind_descriptor_sets(
                commands,
                point,
                self.layouts.view,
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
            self.pipelines.destroy(device);
            device.destroy_pipeline_layout(self.layouts.view, None);
            device.destroy_pipeline_layout(self.layouts.materials, None);
            device.destroy_pipeline_layout(self.layouts.sprites, None);
            device.destroy_descriptor_set_layout(self.view_layout, None);
            device.destroy_descriptor_set_layout(self.texture_layout, None);
            device.destroy_sampler(self.sampler, None);
            device.destroy_sampler(self.shadow_sampler, None);
            device.destroy_render_pass(self.render_pass, None);
        }
    }
}

/// Where a mesh is on the GPU.
#[derive(Clone, Copy, PartialEq, Eq)]
struct MeshPlace {
    buffer: vk::Buffer,
    vertices: vk::DeviceSize,
    indices: vk::DeviceSize,
    skin: Option<vk::DeviceSize>,
}

/// Instances of the same part of a mesh that are drawn in the same way.
struct Draw {
    /// The position of its pipeline.
    pipeline: usize,
    material: vk::DescriptorSet,
    mesh: MeshPlace,
    first_index: u32,
    index_count: u32,
    first_instance: u32,
    count: u32,
}

/// What has to be the same for instances to be drawn together, in the order in which
/// changes take the most time: pipeline, images, mesh and part of the mesh.
type DrawKey = (usize, usize, u32, u32);

/// Triangles of sprites with the same textures.
struct SpriteDraw {
    texture: vk::DescriptorSet,
    /// The texture itself if there is no mask.
    mask: vk::DescriptorSet,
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
    /// Materials, lights and bones.
    tables: [Buffer; 3],
    instances: Buffer,
    lines: Buffer,
    sprite_vertices: Buffer,
    sprite_indices: Buffer,
    sprite_draws: Vec<SpriteDraw>,
    sprite_objects: u32,
    background: [f32; 3],
    shows_sky: bool,
    uses_shadows: bool,
    /// The number of visible objects with meshes.
    objects: u32,
    draws: Vec<Draw>,
    transparent_draws: Vec<Draw>,
    shadow_draws: [Vec<Draw>; CASCADES],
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
        let image = |format, samples, usage, aspect, sampled_format| {
            let options = ImageOptions {
                samples,
                usage,
                aspect,
                sampled_format,
                ..ImageOptions::sampled([extent.width, extent.height], format)
            };
            Image::new(pass.device.clone(), options)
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
            tables: [
                buffer(TABLE_USAGE, 0)?,
                buffer(TABLE_USAGE, 0)?,
                buffer(TABLE_USAGE, 0)?,
            ],
            instances: buffer(vk::BufferUsageFlags::VERTEX_BUFFER, 0)?,
            lines: buffer(vk::BufferUsageFlags::VERTEX_BUFFER, 0)?,
            sprite_vertices: buffer(vk::BufferUsageFlags::VERTEX_BUFFER, 0)?,
            sprite_indices: buffer(vk::BufferUsageFlags::INDEX_BUFFER, 0)?,
            sprite_draws: Vec::new(),
            sprite_objects: 0,
            background: [0.0; 3],
            shows_sky: false,
            uses_shadows: false,
            objects: 0,
            draws: Vec::new(),
            transparent_draws: Vec::new(),
            shadow_draws: Default::default(),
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

        let sizes = VIEW_BINDINGS.map(|(ty, _)| vk::DescriptorPoolSize {
            ty,
            descriptor_count: 1,
        });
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

    fn upload(&mut self, view: &RenderView, pass: &mut ScenePass) -> Result<(), RendererError> {
        let contents = &view.contents;
        let view_projection = view.projection * view.view;
        let to_world = view.view.inverse();
        let has_perspective = view.projection.w_axis.w == 0.0;

        // Directional lights reach everything. The others count only where they can be seen.
        let frustum = Frustum::new(view_projection);
        let lights = contents.lights.iter().filter(|light| match light.kind {
            LightKind::Directional => true,
            LightKind::Point { range } | LightKind::Spot { range, .. } => {
                frustum.contains_sphere(light.position, range)
            }
        });
        let lights: Vec<LightUniform> = lights.map(LightUniform::from).collect();
        let shadows = contents.shadows.zip(contents.lights.first());
        let cascades = shadows.map(|(shadows, light)| {
            let casters = contents.instances.iter().filter(|i| i.cast_shadows);
            divide(
                view.view,
                view.projection,
                light.direction,
                shadows.quality.distance,
                pass.shadow_maps.resolution,
                casters.map(|instance| instance.sphere),
            )
        });
        self.uses_shadows = cascades.is_some();

        let sky = pass.skies.load(&contents.sky, &mut pass.uploads)?;
        let sky = pass.skies.get(sky);
        let of_cascades = |value: fn(&Cascade) -> f32| {
            cascades.map_or(Vec4::ZERO, |all| Vec4::from(all.each_ref().map(value)))
        };
        let sun = contents.lights.first();
        let uniform = ViewUniform {
            view_projection,
            inverse: view_projection.inverse(),
            camera: if has_perspective {
                to_world.w_axis
            } else {
                -to_world.z_axis
            },
            depth: view.view.row(2),
            irradiance: sky.irradiance.map(|color| color.extend(0.0)),
            sky_colors: contents.sky.colors.map(|color| color.extend(0.0)),
            sky: vec4(
                contents.sky.rotation,
                contents.sky.brightness,
                contents.sky.ambient_intensity,
                contents.sky.reflection_intensity,
            ),
            cascades: cascades.unwrap_or_default().map(|cascade| cascade.matrix),
            cascade_ends: of_cascades(|cascade| cascade.end),
            cascade_pixels: of_cascades(|cascade| cascade.pixel),
            shadow_strength: contents.shadows.map_or(0.0, |shadows| shadows.strength),
            light_count: lights.len() as u32,
            has_panorama: u32::from(sky.has_panorama),
            has_sun: u32::from(sun.is_some_and(|sun| sun.kind == LightKind::Directional)),
        };
        self.view_buffer
            .write(vk::BufferUsageFlags::UNIFORM_BUFFER, &[uniform])?;
        self.shows_sky = view.show_sky && contents.has_sky;

        let materials: Vec<_> = contents
            .materials
            .iter()
            .map(MaterialUniform::from)
            .collect();
        self.tables[0].write(TABLE_USAGE, &materials)?;
        self.tables[1].write(TABLE_USAGE, &lights)?;
        self.tables[2].write(TABLE_USAGE, &contents.bones)?;
        let images = [
            pass.shadow_maps.image.view,
            sky.reflections.view,
            sky.panorama.view,
        ];
        self.write_view_set(images, [pass.shadow_sampler, pass.skies.sampler]);

        self.collect_draws(view, &frustum, cascades.as_ref(), pass)?;
        self.lines
            .write(vk::BufferUsageFlags::VERTEX_BUFFER, &view.lines)?;
        self.line_vertices = view.lines.len() as u32;
        self.background_lines = view.background_lines.min(view.lines.len()) as u32;
        let sprites = &contents.sprites;
        self.sprite_vertices
            .write(vk::BufferUsageFlags::VERTEX_BUFFER, &sprites.vertices)?;
        self.sprite_indices
            .write(vk::BufferUsageFlags::INDEX_BUFFER, &sprites.indices)?;
        self.sprite_objects = sprites.objects;
        self.sprite_draws.clear();
        for batch in &sprites.batches {
            let mut get = |texture| pass.sprite_textures.get(texture, &mut pass.uploads);
            let texture = get(&batch.texture)?;
            let mask = match &batch.mask {
                Some(mask) => get(&SpriteTexture::Image(mask.clone()))?,
                None => texture,
            };
            self.sprite_draws.push(SpriteDraw {
                texture,
                mask,
                is_overlay: batch.is_overlay,
                first_index: batch.first_index,
                index_count: batch.index_count,
            });
        }
        let background = view.background;
        self.background = [background.r, background.g, background.b];
        Ok(())
    }

    /// The buffers can have been replaced by larger ones, so this happens for every frame.
    fn write_view_set(&self, images: [vk::ImageView; 3], samplers: [vk::Sampler; 2]) {
        let buffer = |buffer: &Buffer| {
            [vk::DescriptorBufferInfo {
                buffer: buffer.raw,
                offset: 0,
                range: vk::WHOLE_SIZE,
            }]
        };
        let [materials, lights, bones] = self.tables.each_ref().map(buffer);
        let buffers = [buffer(&self.view_buffer), materials, lights, bones];
        let image = |view, image_layout| {
            [vk::DescriptorImageInfo::default()
                .image_view(view)
                .image_layout(image_layout)]
        };
        let sampler = |sampler| [vk::DescriptorImageInfo::default().sampler(sampler)];
        let read_only = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let [shadow_maps, reflections, panorama] = images;
        // In the order of the bindings after the buffers.
        let images = [
            image(
                shadow_maps,
                vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
            ),
            sampler(samplers[0]),
            image(reflections, read_only),
            image(panorama, read_only),
            sampler(samplers[1]),
        ];
        let writes: [_; VIEW_BINDINGS.len()] = std::array::from_fn(|index| {
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.view_set)
                .dst_binding(index as u32)
                .descriptor_type(VIEW_BINDINGS[index].0);
            match buffers.get(index) {
                Some(buffer) => write.buffer_info(buffer),
                None => write.image_info(&images[index - buffers.len()]),
            }
        });
        // SAFETY: the GPU has finished the last frame, so it does not use the set. All
        // resources live until the next frame.
        unsafe { self.device.raw.update_descriptor_sets(&writes, &[]) };
    }

    /// Finds out what is visible, and what can be drawn together.
    fn collect_draws(
        &mut self,
        view: &RenderView,
        frustum: &Frustum,
        cascades: Option<&[Cascade; CASCADES]>,
        pass: &mut ScenePass,
    ) -> Result<(), RendererError> {
        let contents = &view.contents;
        for mesh in &contents.meshes {
            pass.meshes.load(mesh, &mut pass.uploads)?;
        }
        // Materials with the same images can be drawn together.
        let mut sets: Vec<vk::DescriptorSet> = Vec::new();
        let mut set_of_material = Vec::with_capacity(contents.materials.len());
        for material in &contents.materials {
            let set = pass.materials.get(material)?;
            let known = sets.iter().position(|other| *other == set);
            set_of_material.push(known.unwrap_or_else(|| {
                sets.push(set);
                sets.len() - 1
            }));
        }
        let mut writer = InstanceWriter {
            contents,
            meshes: &pass.meshes,
            sets: &sets,
            instances: Vec::with_capacity(contents.instances.len()),
            color: engine_scene::components::Color::WHITE,
            linear: Vec4::ONE,
        };

        let mut solid: Vec<(DrawKey, &MeshInstance)> = Vec::new();
        let mut transparent: Vec<(f32, DrawKey, &MeshInstance)> = Vec::new();
        self.objects = 0;
        for instance in &contents.instances {
            let sphere = instance.sphere;
            if !frustum.contains_sphere(sphere.center, sphere.radius) {
                continue;
            }
            self.objects += u32::from(instance.sub_mesh == 0);
            let material = &contents.materials[instance.material as usize].material.data;
            let kind = MeshKind {
                has_bones: instance.first_bone.is_some(),
                surface: material.surface,
                sides: if material.double_sided {
                    Sides::Both
                } else if instance.first_bone.is_none() && is_mirrored(instance) {
                    Sides::MirroredFront
                } else {
                    Sides::Front
                },
            };
            let set = set_of_material[instance.material as usize];
            let key = (kind.index(), set, instance.mesh, instance.sub_mesh);
            if material.surface == SurfaceMode::Transparent {
                let distance = view.view.transform_point3(sphere.center).z;
                transparent.push((distance, key, instance));
            } else {
                solid.push((key, instance));
            }
        }
        solid.sort_by_key(|(key, _)| *key);
        self.draws = writer.add(solid.into_iter(), 0);
        // Those further away first, because the others are blended with them.
        transparent.sort_by(|a, b| b.0.total_cmp(&a.0));
        let transparent = transparent
            .into_iter()
            .map(|(_, key, instance)| (key, instance));
        self.transparent_draws = writer.add(transparent, 0);

        for layer in 0..CASCADES {
            let mut casters: Vec<(DrawKey, &MeshInstance)> = Vec::new();
            let instances = contents.instances.iter().filter(|i| i.cast_shadows);
            for instance in instances.filter(|_| cascades.is_some()) {
                let material = &contents.materials[instance.material as usize].material.data;
                let is_touched = cascades.is_some_and(|c| c[layer].is_touched_by(instance.sphere));
                if !is_touched || material.surface == SurfaceMode::Transparent {
                    continue;
                }
                let has_holes = material.surface == SurfaceMode::Cutout;
                let pipeline = shadow_index(has_holes, instance.first_bone.is_some());
                // Images matter only for holes.
                let set = if has_holes {
                    set_of_material[instance.material as usize]
                } else {
                    0
                };
                casters.push(((pipeline, set, instance.mesh, instance.sub_mesh), instance));
            }
            casters.sort_by_key(|(key, _)| *key);
            self.shadow_draws[layer] = writer.add(casters.into_iter(), layer as u32);
        }
        let instances = writer.instances;
        self.instances
            .write(vk::BufferUsageFlags::VERTEX_BUFFER, &instances)
    }
}

/// Whether the scale turns triangles around.
fn is_mirrored(instance: &MeshInstance) -> bool {
    let [x, y, z] = [
        instance.transform.x_axis,
        instance.transform.y_axis,
        instance.transform.z_axis,
    ]
    .map(|axis| axis.xyz());
    x.cross(y).dot(z) < 0.0
}

/// Writes instances one after the other, so that a draw can use several of them.
struct InstanceWriter<'a> {
    contents: &'a SceneContents,
    meshes: &'a Meshes,
    sets: &'a [vk::DescriptorSet],
    instances: Vec<Instance>,
    /// Many objects have the same color, and the conversion takes time.
    color: engine_scene::components::Color,
    linear: Vec4,
}

impl<'a> InstanceWriter<'a> {
    fn add(
        &mut self,
        sorted: impl Iterator<Item = (DrawKey, &'a MeshInstance)>,
        layer: u32,
    ) -> Vec<Draw> {
        let mut draws: Vec<Draw> = Vec::new();
        let mut last = None;
        for (key, instance) in sorted {
            if last != Some(key) {
                let (pipeline, set, mesh, sub_mesh) = key;
                let mesh = &self.contents.meshes[mesh as usize];
                let Some(place) = self.meshes.get(mesh.version) else {
                    continue;
                };
                let range = &mesh.data.sub_meshes[sub_mesh as usize];
                draws.push(Draw {
                    pipeline,
                    material: self.sets[set],
                    mesh: MeshPlace {
                        buffer: place.buffer.raw,
                        vertices: place.vertices,
                        indices: place.indices,
                        skin: place.skin.filter(|_| instance.first_bone.is_some()),
                    },
                    first_index: range.start,
                    index_count: range.len() as u32,
                    first_instance: self.instances.len() as u32,
                    count: 0,
                });
                last = Some(key);
            }
            if instance.color != self.color {
                self.color = instance.color;
                self.linear = instance.color.to_linear().extend(instance.color.a);
            }
            self.instances.push(Instance {
                transform: instance.transform,
                color: self.linear,
                numbers: uvec4(
                    instance.material,
                    instance.first_bone.unwrap_or(0),
                    u32::from(instance.receive_shadows),
                    layer,
                ),
            });
            if let Some(draw) = draws.last_mut() {
                draw.count += 1;
            }
        }
        draws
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

const TABLE_USAGE: vk::BufferUsageFlags = vk::BufferUsageFlags::STORAGE_BUFFER;

const BOTH_STAGES: vk::ShaderStageFlags = vk::ShaderStageFlags::from_raw(
    vk::ShaderStageFlags::VERTEX.as_raw() | vk::ShaderStageFlags::FRAGMENT.as_raw(),
);

/// The bindings of group 0 in the shader, and where they are used.
const VIEW_BINDINGS: [(vk::DescriptorType, vk::ShaderStageFlags); 9] = [
    (vk::DescriptorType::UNIFORM_BUFFER, BOTH_STAGES),
    (vk::DescriptorType::STORAGE_BUFFER, BOTH_STAGES),
    (
        vk::DescriptorType::STORAGE_BUFFER,
        vk::ShaderStageFlags::FRAGMENT,
    ),
    (
        vk::DescriptorType::STORAGE_BUFFER,
        vk::ShaderStageFlags::VERTEX,
    ),
    (
        vk::DescriptorType::SAMPLED_IMAGE,
        vk::ShaderStageFlags::FRAGMENT,
    ),
    (vk::DescriptorType::SAMPLER, vk::ShaderStageFlags::FRAGMENT),
    (
        vk::DescriptorType::SAMPLED_IMAGE,
        vk::ShaderStageFlags::FRAGMENT,
    ),
    (
        vk::DescriptorType::SAMPLED_IMAGE,
        vk::ShaderStageFlags::FRAGMENT,
    ),
    (vk::DescriptorType::SAMPLER, vk::ShaderStageFlags::FRAGMENT),
];

fn create_view_layout(device: &ash::Device) -> Result<vk::DescriptorSetLayout, RendererError> {
    let bindings: [_; VIEW_BINDINGS.len()] = std::array::from_fn(|index| {
        let (kind, stages) = VIEW_BINDINGS[index];
        vk::DescriptorSetLayoutBinding::default()
            .binding(index as u32)
            .descriptor_type(kind)
            .descriptor_count(1)
            .stage_flags(stages)
    });
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
    // SAFETY: the create info only points to data that outlives the call.
    unsafe { device.create_descriptor_set_layout(&info, None) }
        .context("create a descriptor set layout")
}

fn can_filter(device: &Device, format: vk::Format) -> bool {
    // SAFETY: the physical device belongs to this instance.
    let properties = unsafe {
        device
            .instance
            .raw
            .get_physical_device_format_properties(device.physical, format)
    };
    properties
        .optimal_tiling_features
        .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR)
}
