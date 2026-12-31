//! How each kind of thing in a scene is drawn.

use std::{io::Cursor, mem::offset_of};

use ash::vk;
use engine_scene::{
    engine_assets::SurfaceMode,
    mesh::{SkinVertex, Vertex},
    render::LineVertex,
    sprites::SpriteVertex,
};

use crate::{RendererError, error::VkResultExt, scene_pass::SAMPLES, uniforms::Instance};

/// Which sides of triangles are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sides {
    Both,
    Front,
    /// The front in objects with a negative scale, which turns triangles around.
    MirroredFront,
}

/// Meshes need a pipeline for every combination of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MeshKind {
    pub has_bones: bool,
    pub surface: SurfaceMode,
    pub sides: Sides,
}

impl MeshKind {
    const COUNT: usize = 18;

    /// Transparent ones come last.
    pub fn index(self) -> usize {
        self.surface as usize * 6 + self.sides as usize * 2 + usize::from(self.has_bones)
    }

    fn all() -> [Self; Self::COUNT] {
        std::array::from_fn(|index| Self {
            surface: [
                SurfaceMode::Opaque,
                SurfaceMode::Cutout,
                SurfaceMode::Transparent,
            ][index / 6],
            sides: [Sides::Both, Sides::Front, Sides::MirroredFront][index / 2 % 3],
            has_bones: index % 2 == 1,
        })
    }
}

/// The position of a pipeline for shadows in [`Pipelines::shadows`].
pub(crate) fn shadow_index(has_holes: bool, has_bones: bool) -> usize {
    usize::from(has_holes) * 2 + usize::from(has_bones)
}

/// All pipelines are null until they are created.
#[derive(Default)]
pub(crate) struct Pipelines {
    /// In the order of [`MeshKind::index`].
    pub meshes: Vec<vk::Pipeline>,
    pub shadows: Vec<vk::Pipeline>,
    pub sky: vk::Pipeline,
    pub lines: vk::Pipeline,
    pub sprites: vk::Pipeline,
    pub overlays: vk::Pipeline,
}

pub(crate) struct Layouts {
    /// Only with the view.
    pub view: vk::PipelineLayout,
    pub materials: vk::PipelineLayout,
    pub sprites: vk::PipelineLayout,
}

impl Pipelines {
    pub fn new(
        device: &ash::Device,
        layouts: &Layouts,
        render_pass: vk::RenderPass,
        shadow_pass: vk::RenderPass,
    ) -> Result<Self, RendererError> {
        let code = include_bytes!(concat!(env!("OUT_DIR"), "/scene.spv"));
        let code = ash::util::read_spv(&mut Cursor::new(code)).map_err(RendererError::Shader)?;
        let module_info = vk::ShaderModuleCreateInfo::default().code(&code);
        // SAFETY: the code was generated and validated by the build script.
        let module = unsafe { device.create_shader_module(&module_info, None) }
            .context("create a shader module")?;
        let mut builder = Builder {
            device,
            module,
            created: Vec::new(),
        };
        let result = builder.create_all(layouts, render_pass, shadow_pass);
        // SAFETY: pipelines do not need the module once they have been created.
        unsafe { device.destroy_shader_module(module, None) };
        if result.is_err() {
            for pipeline in builder.created {
                // SAFETY: the pipeline was just created and is not used.
                unsafe { device.destroy_pipeline(pipeline, None) };
            }
        }
        result
    }

    /// # Safety
    /// The GPU must not use the pipelines any more.
    pub unsafe fn destroy(&self, device: &ash::Device) {
        let single = [self.sky, self.lines, self.sprites, self.overlays];
        for pipeline in self.meshes.iter().chain(&self.shadows).chain(&single) {
            // SAFETY: guaranteed by the caller. Null handles have no effect.
            unsafe { device.destroy_pipeline(*pipeline, None) };
        }
    }
}

/// What differs between pipelines.
struct Options<'a> {
    vertex: &'a std::ffi::CStr,
    fragment: Option<&'a std::ffi::CStr>,
    input: Input<'a>,
    topology: vk::PrimitiveTopology,
    cull_mode: vk::CullModeFlags,
    /// Moves shadows away from the light, against noise on lit surfaces.
    has_depth_bias: bool,
    samples: vk::SampleCountFlags,
    depth: vk::PipelineDepthStencilStateCreateInfo<'a>,
    /// `None` without a picture.
    blend: Option<vk::PipelineColorBlendAttachmentState>,
    layout: vk::PipelineLayout,
    render_pass: vk::RenderPass,
}

#[derive(Clone, Copy)]
struct Input<'a> {
    bindings: &'a [vk::VertexInputBindingDescription],
    attributes: &'a [vk::VertexInputAttributeDescription],
}

struct Builder<'a> {
    device: &'a ash::Device,
    module: vk::ShaderModule,
    created: Vec<vk::Pipeline>,
}

impl Builder<'_> {
    fn create_all(
        &mut self,
        layouts: &Layouts,
        render_pass: vk::RenderPass,
        shadow_pass: vk::RenderPass,
    ) -> Result<Pipelines, RendererError> {
        let binding = |binding, stride: usize, input_rate| vk::VertexInputBindingDescription {
            binding,
            stride: stride as u32,
            input_rate,
        };
        let attribute =
            |location, binding, format, offset: usize| vk::VertexInputAttributeDescription {
                location,
                binding,
                format,
                offset: offset as u32,
            };
        let vec2 = vk::Format::R32G32_SFLOAT;
        let vec3 = vk::Format::R32G32B32_SFLOAT;
        let vec4 = vk::Format::R32G32B32A32_SFLOAT;
        let per_vertex = vk::VertexInputRate::VERTEX;

        let mesh_bindings = [
            binding(0, size_of::<Vertex>(), per_vertex),
            binding(1, size_of::<Instance>(), vk::VertexInputRate::INSTANCE),
            // Only with bones.
            binding(2, size_of::<SkinVertex>(), per_vertex),
        ];
        let mesh_attributes = [
            attribute(0, 0, vec3, offset_of!(Vertex, position)),
            attribute(1, 0, vec3, offset_of!(Vertex, normal)),
            attribute(2, 0, vec2, offset_of!(Vertex, uv)),
            // The columns of the matrix.
            attribute(3, 1, vec4, 0),
            attribute(4, 1, vec4, 16),
            attribute(5, 1, vec4, 32),
            attribute(6, 1, vec4, 48),
            attribute(7, 1, vec4, offset_of!(Instance, color)),
            attribute(
                8,
                1,
                vk::Format::R32G32B32A32_UINT,
                offset_of!(Instance, numbers),
            ),
            // Only with bones.
            attribute(
                9,
                2,
                vk::Format::R16G16B16A16_UINT,
                offset_of!(SkinVertex, bones),
            ),
            attribute(10, 2, vec4, offset_of!(SkinVertex, weights)),
        ];
        let mesh_input = |has_bones: bool| Input {
            bindings: &mesh_bindings[..if has_bones { 3 } else { 2 }],
            attributes: &mesh_attributes[..if has_bones { 11 } else { 9 }],
        };
        let line_bindings = [binding(0, size_of::<LineVertex>(), per_vertex)];
        let line_attributes = [
            attribute(0, 0, vec3, offset_of!(LineVertex, position)),
            attribute(1, 0, vec4, offset_of!(LineVertex, color)),
        ];
        let sprite_bindings = [binding(0, size_of::<SpriteVertex>(), per_vertex)];
        let sprite_attributes = [
            attribute(0, 0, vec3, offset_of!(SpriteVertex, position)),
            attribute(1, 0, vec2, offset_of!(SpriteVertex, uv)),
            attribute(
                2,
                0,
                vk::Format::R8G8B8A8_UNORM,
                offset_of!(SpriteVertex, color),
            ),
            attribute(3, 0, vec2, offset_of!(SpriteVertex, mask_uv)),
        ];

        let solid = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS);
        // Hidden behind meshes, but does not hide anything.
        let tested = solid
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL);
        let opaque = vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let transparent = opaque
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            // The picture itself stays opaque.
            .src_alpha_blend_factor(vk::BlendFactor::ZERO)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE)
            .alpha_blend_op(vk::BlendOp::ADD);
        // The colors of sprites are multiplied by their alpha already.
        let multiplied = transparent.src_color_blend_factor(vk::BlendFactor::ONE);

        let base = || Options {
            vertex: c"line_vertex",
            fragment: Some(c"line_fragment"),
            input: Input {
                bindings: &line_bindings,
                attributes: &line_attributes,
            },
            topology: vk::PrimitiveTopology::TRIANGLE_LIST,
            cull_mode: vk::CullModeFlags::NONE,
            has_depth_bias: false,
            samples: SAMPLES,
            depth: tested,
            blend: Some(transparent),
            layout: layouts.view,
            render_pass,
        };

        let mut meshes = Vec::with_capacity(MeshKind::COUNT);
        for kind in MeshKind::all() {
            let is_transparent = kind.surface == SurfaceMode::Transparent;
            meshes.push(self.create(&Options {
                vertex: if kind.has_bones {
                    c"skinned_vertex"
                } else {
                    c"mesh_vertex"
                },
                fragment: Some(match kind.surface {
                    SurfaceMode::Opaque => c"opaque_fragment",
                    SurfaceMode::Cutout => c"cutout_fragment",
                    SurfaceMode::Transparent => c"transparent_fragment",
                }),
                input: mesh_input(kind.has_bones),
                cull_mode: match kind.sides {
                    Sides::Both => vk::CullModeFlags::NONE,
                    Sides::Front => vk::CullModeFlags::BACK,
                    Sides::MirroredFront => vk::CullModeFlags::FRONT,
                },
                depth: if is_transparent { tested } else { solid },
                blend: Some(if is_transparent { transparent } else { opaque }),
                layout: layouts.materials,
                ..base()
            })?);
        }
        let mut shadows = Vec::with_capacity(4);
        for index in 0..4 {
            let (has_holes, has_bones) = (index / 2 == 1, index % 2 == 1);
            shadows.push(self.create(&Options {
                vertex: if has_bones {
                    c"skinned_shadow_vertex"
                } else {
                    c"shadow_vertex"
                },
                fragment: has_holes.then_some(c"shadow_fragment"),
                input: mesh_input(has_bones),
                has_depth_bias: true,
                samples: vk::SampleCountFlags::TYPE_1,
                depth: solid,
                blend: None,
                layout: layouts.materials,
                render_pass: shadow_pass,
                ..base()
            })?);
        }
        let sprite_input = Input {
            bindings: &sprite_bindings,
            attributes: &sprite_attributes,
        };
        Ok(Pipelines {
            meshes,
            shadows,
            sky: self.create(&Options {
                vertex: c"sky_vertex",
                fragment: Some(c"sky_fragment"),
                input: Input {
                    bindings: &[],
                    attributes: &[],
                },
                blend: Some(opaque),
                ..base()
            })?,
            lines: self.create(&Options {
                topology: vk::PrimitiveTopology::LINE_LIST,
                ..base()
            })?,
            sprites: self.create(&Options {
                vertex: c"sprite_vertex",
                fragment: Some(c"sprite_fragment"),
                input: sprite_input,
                blend: Some(multiplied),
                layout: layouts.sprites,
                ..base()
            })?,
            overlays: self.create(&Options {
                vertex: c"overlay_vertex",
                fragment: Some(c"sprite_fragment"),
                input: sprite_input,
                depth: vk::PipelineDepthStencilStateCreateInfo::default(),
                blend: Some(multiplied),
                layout: layouts.sprites,
                ..base()
            })?,
        })
    }

    fn create(&mut self, options: &Options<'_>) -> Result<vk::Pipeline, RendererError> {
        let stage = |stage, name| {
            vk::PipelineShaderStageCreateInfo::default()
                .stage(stage)
                .module(self.module)
                .name(name)
        };
        let mut stages = vec![stage(vk::ShaderStageFlags::VERTEX, options.vertex)];
        let fragment = options.fragment;
        stages.extend(fragment.map(|name| stage(vk::ShaderStageFlags::FRAGMENT, name)));
        let input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(options.input.bindings)
            .vertex_attribute_descriptions(options.input.attributes);
        let assembly =
            vk::PipelineInputAssemblyStateCreateInfo::default().topology(options.topology);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(options.cull_mode)
            .front_face(vk::FrontFace::CLOCKWISE)
            .depth_bias_enable(options.has_depth_bias)
            .depth_bias_constant_factor(2.0)
            .depth_bias_slope_factor(1.5)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(options.samples);
        let attachments: Vec<_> = options.blend.into_iter().collect();
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .depth_stencil_state(&options.depth)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(options.layout)
            .render_pass(options.render_pass)
            .subpass(0);
        let cache = vk::PipelineCache::null();
        // SAFETY: the states above match the shader and the render pass.
        let result = unsafe { self.device.create_graphics_pipelines(cache, &[info], None) };
        match result {
            Ok(pipelines) => {
                self.created.push(pipelines[0]);
                Ok(pipelines[0])
            }
            Err((_, error)) => Err(error).context("create a pipeline for scenes"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipelines_are_where_they_are_looked_for() {
        for (index, kind) in MeshKind::all().into_iter().enumerate() {
            assert_eq!(kind.index(), index);
        }
    }
}
