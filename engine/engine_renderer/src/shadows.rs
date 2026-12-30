//! Shadow maps: pictures of the distance to the light, from its direction. Several of them
//! cover parts of the view that become larger with the distance to the camera.

use std::rc::Rc;

use ash::vk;
use engine_scene::{
    glam::{Mat4, Vec2, Vec3, Vec4, vec3},
    mesh::Sphere,
};

use crate::{
    RendererError,
    device::Device,
    error::VkResultExt,
    memory::{Image, ImageOptions},
    uniforms::CASCADES,
};

/// The part of the view that a shadow map covers.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Cascade {
    /// From the world to the shadow map.
    pub matrix: Mat4,
    /// The distance to the camera where it ends.
    pub end: f32,
    /// The size of a pixel in the world.
    pub pixel: f32,
    axes: [Vec3; 3],
    center: Vec3,
    radius: f32,
}

impl Cascade {
    /// Whether an object can throw a shadow into this part.
    pub fn is_touched_by(&self, sphere: Sphere) -> bool {
        let place = self.in_light_space(sphere.center);
        let distance = (place - self.center).truncate().abs().max_element();
        distance <= self.radius + sphere.radius
            && place.z - sphere.radius <= self.center.z + self.radius
    }

    fn in_light_space(&self, point: Vec3) -> Vec3 {
        let [x, y, z] = self.axes;
        vec3(point.dot(x), point.dot(y), point.dot(z))
    }
}

/// Divides the view up to `distance`. `casters` are the objects that have shadows.
pub(crate) fn divide(
    view: Mat4,
    projection: Mat4,
    light: Vec3,
    distance: f32,
    resolution: u32,
    casters: impl Iterator<Item = Sphere> + Clone,
) -> [Cascade; CASCADES] {
    let to_view = projection.inverse();
    let to_world = view.inverse();
    let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, y)| {
        let at = |z| to_view.project_point3(vec3(x, y, z));
        (at(0.0), at(1.0))
    });
    let (near, far) = (corners[0].0.z, corners[0].1.z);
    let last = distance.min(far).max(near + 0.01);

    let forward = light.normalize_or(Vec3::NEG_Y);
    let hint = if forward.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = hint.cross(forward).normalize();
    let axes = [right, forward.cross(right), forward];

    let mut start = near;
    std::array::from_fn(|index| {
        let part = (index + 1) as f32 / CASCADES as f32;
        // Between even steps, and steps that grow like things shrink with the distance.
        let first = near.max(last * 0.005);
        let growing = first * (last / first).powf(part);
        let end = growing + (near + (last - near) * part - growing) * 0.2;
        let points = corners
            .iter()
            .flat_map(|(a, b)| [start, end].map(|depth| a.lerp(*b, (depth - near) / (far - near))));
        let points: Vec<Vec3> = points.collect();
        start = end;

        // A sphere has the same size from all sides, so that the edges of shadows do not
        // move when the camera turns.
        let center = points.iter().sum::<Vec3>() / points.len() as f32;
        let radius = points
            .iter()
            .map(|p| p.distance(center))
            .fold(0.0, f32::max);
        let radius = (radius * 16.0).ceil() / 16.0;
        let pixel = radius * 2.0 / resolution as f32;
        let mut cascade = Cascade {
            end,
            pixel,
            axes,
            radius,
            ..Cascade::default()
        };
        let center = cascade.in_light_space(to_world.transform_point3(center));
        // For the same reason it moves by whole pixels.
        let snapped: Vec2 = (center.truncate() / pixel).round() * pixel;
        cascade.center = snapped.extend(center.z);

        // Objects between the light and this part throw shadows into it.
        let closest = casters
            .clone()
            .filter(|caster| cascade.is_touched_by(*caster))
            .map(|caster| cascade.in_light_space(caster.center).z - caster.radius)
            .fold(center.z - radius, f32::min);
        let depth = center.z + radius - closest;
        let to_light = Mat4::from_cols(
            vec3(axes[0].x, axes[1].x, axes[2].x).extend(0.0),
            vec3(axes[0].y, axes[1].y, axes[2].y).extend(0.0),
            vec3(axes[0].z, axes[1].z, axes[2].z).extend(0.0),
            Vec4::W,
        );
        let to_map = Mat4::from_scale(vec3(1.0 / radius, 1.0 / radius, 1.0 / depth))
            * Mat4::from_translation(-snapped.extend(closest));
        cascade.matrix = to_map * to_light;
        cascade
    })
}

/// The shadow maps, which all viewports use one after the other.
pub(crate) struct ShadowMaps {
    pub resolution: u32,
    /// All maps for the shader.
    pub image: Image,
    pub render_pass: vk::RenderPass,
    framebuffers: [vk::Framebuffer; CASCADES],
    views: [vk::ImageView; CASCADES],
    /// Whether the image was ever drawn to. It must be before the shader reads it.
    pub is_ready: bool,
    device: Rc<Device>,
}

impl ShadowMaps {
    pub fn new(
        device: Rc<Device>,
        format: vk::Format,
        resolution: u32,
    ) -> Result<Self, RendererError> {
        let resolution = resolution.clamp(1, device.max_texture_side);
        let image = Image::new(
            device.clone(),
            ImageOptions {
                usage: vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
                aspect: vk::ImageAspectFlags::DEPTH,
                layers: CASCADES as u32,
                ..ImageOptions::sampled([resolution; 2], format)
            },
        )?;
        // Null handles are destroyed without an effect if a step fails.
        let mut maps = Self {
            resolution,
            image,
            render_pass: vk::RenderPass::null(),
            framebuffers: [vk::Framebuffer::null(); CASCADES],
            views: [vk::ImageView::null(); CASCADES],
            is_ready: false,
            device,
        };
        let device = &maps.device.raw;
        maps.render_pass = create_render_pass(device, format)?;
        for layer in 0..CASCADES {
            let info = vk::ImageViewCreateInfo::default()
                .image(maps.image.raw)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format)
                .subresource_range(
                    vk::ImageSubresourceRange::default()
                        .aspect_mask(vk::ImageAspectFlags::DEPTH)
                        .level_count(1)
                        .base_array_layer(layer as u32)
                        .layer_count(1),
                );
            // SAFETY: the image has this format and layer.
            maps.views[layer] =
                unsafe { device.create_image_view(&info, None) }.context("create an image view")?;
            let attachments = [maps.views[layer]];
            let info = vk::FramebufferCreateInfo::default()
                .render_pass(maps.render_pass)
                .attachments(&attachments)
                .width(resolution)
                .height(resolution)
                .layers(1);
            // SAFETY: the view fits the render pass.
            maps.framebuffers[layer] = unsafe { device.create_framebuffer(&info, None) }
                .context("create a framebuffer")?;
        }
        Ok(maps)
    }

    /// Records drawing to one of the maps. `draw` records what is in it.
    ///
    /// # Safety
    /// The command buffer must be recording outside of a render pass. What `draw` uses
    /// must live until the GPU has finished.
    pub unsafe fn record(&self, commands: vk::CommandBuffer, layer: usize, draw: impl FnOnce()) {
        let device = &self.device.raw;
        let area = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: vk::Extent2D {
                width: self.resolution,
                height: self.resolution,
            },
        };
        let clear_values = [vk::ClearValue {
            depth_stencil: vk::ClearDepthStencilValue {
                depth: 1.0,
                stencil: 0,
            },
        }];
        let info = vk::RenderPassBeginInfo::default()
            .render_pass(self.render_pass)
            .framebuffer(self.framebuffers[layer])
            .render_area(area)
            .clear_values(&clear_values);
        let size = vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: self.resolution as f32,
            height: self.resolution as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        // SAFETY: guaranteed by the caller.
        unsafe {
            device.cmd_begin_render_pass(commands, &info, vk::SubpassContents::INLINE);
            device.cmd_set_viewport(commands, 0, &[size]);
            device.cmd_set_scissor(commands, 0, &[area]);
            draw();
            device.cmd_end_render_pass(commands);
        }
    }
}

impl Drop for ShadowMaps {
    fn drop(&mut self) {
        let device = &self.device.raw;
        // SAFETY: shadow maps are only dropped while the GPU does not use them.
        unsafe {
            for (framebuffer, view) in self.framebuffers.into_iter().zip(self.views) {
                device.destroy_framebuffer(framebuffer, None);
                device.destroy_image_view(view, None);
            }
            device.destroy_render_pass(self.render_pass, None);
        }
    }
}

fn create_render_pass(
    device: &ash::Device,
    format: vk::Format,
) -> Result<vk::RenderPass, RendererError> {
    let attachments = [vk::AttachmentDescription::default()
        .format(format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL)];
    let depth = vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .depth_stencil_attachment(&depth)];
    // The viewport before may still be reading the maps, and this one reads them next.
    let tests =
        vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
    let dependencies = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .dst_stage_mask(tests)
            .src_access_mask(vk::AccessFlags::SHADER_READ)
            .dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(tests)
            .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    let info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(&subpasses)
        .dependencies(&dependencies);
    // SAFETY: the create info only points to data that outlives the call.
    unsafe { device.create_render_pass(&info, None) }.context("create a render pass")
}

#[cfg(test)]
mod tests {
    use engine_scene::components::Camera;

    use super::*;

    #[test]
    fn shadow_maps_contain_the_view_and_what_is_above_it() {
        let camera = vec3(5.0, 3.0, -2.0);
        let view = Mat4::from_translation(-camera);
        let projection = Camera::default().projection(1.6);
        let light = vec3(0.3, -1.0, 0.5).normalize();
        // Far above, between the light and the view.
        let bird = Sphere {
            center: camera + Vec3::Z * 10.0 - light * 200.0,
            radius: 1.0,
        };
        let away = Sphere {
            center: vec3(500.0, 0.0, 0.0),
            radius: 1.0,
        };
        let casters = [bird, away].into_iter();
        let cascades = divide(view, projection, light, 60.0, 1024, casters);
        assert!(cascades.is_sorted_by(|a, b| a.end < b.end && a.pixel < b.pixel));
        assert!((cascades[3].end - 60.0).abs() < 1e-3);
        let mut start = 0.3;
        for cascade in cascades {
            for depth in [start, cascade.end] {
                for (x, y) in [(-1.0, -1.0), (1.0, 1.0), (0.0, 0.0)] {
                    let height = depth * 30_f32.to_radians().tan();
                    let point = camera + vec3(x * height * 1.6, y * height, depth);
                    let place = cascade.matrix.transform_point3(point);
                    assert!(place.truncate().abs().max_element() <= 1.01, "{place}");
                    assert!(place.z > -0.01 && place.z < 1.01, "{place}");
                }
            }
            assert!(!cascade.is_touched_by(away));
            start = cascade.end;
        }
        let touched = cascades.iter().find(|c| c.is_touched_by(bird)).unwrap();
        let place = touched.matrix.transform_point3(bird.center);
        assert!((0.0..0.1).contains(&place.z), "{place}");
    }
}
