//! Images of sprites and letters on the GPU.

use std::{collections::HashMap, rc::Rc};

use ash::vk;
use engine_scene::{
    engine_assets::{Filter, Pixels},
    sprites::SpriteTexture,
};

use crate::{
    RendererError,
    device::Device,
    error::VkResultExt,
    memory::{Buffer, Image},
};

/// Textures that were not used for this many frames are removed.
const MAX_UNUSED_FRAMES: u64 = 600;

/// Colors are stored as the shader writes them, so that sprites blend like in image
/// editors.
const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

/// Images never change, so their version is enough to find them.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Image(u64),
    Glyphs(u64),
}

/// Loads textures when they are first needed.
pub(crate) struct SpriteTextures {
    textures: HashMap<Key, Texture>,
    /// Copies that are not recorded yet.
    uploads: Vec<Upload>,
    /// The GPU may be reading these in the current frame.
    recorded: Vec<Upload>,
    frame: u64,
    layout: vk::DescriptorSetLayout,
    /// For [`Filter::Point`] and [`Filter::Bilinear`].
    samplers: [vk::Sampler; 2],
    device: Rc<Device>,
}

struct Texture {
    set: vk::DescriptorSet,
    pool: vk::DescriptorPool,
    last_used: u64,
    _image: Rc<Image>,
    device: Rc<Device>,
}

struct Upload {
    pixels: Buffer,
    image: Rc<Image>,
    size: [u32; 2],
}

impl SpriteTextures {
    pub fn new(device: Rc<Device>) -> Result<Self, RendererError> {
        // Null handles are destroyed without an effect if a step fails.
        let mut textures = Self {
            textures: HashMap::new(),
            uploads: Vec::new(),
            recorded: Vec::new(),
            frame: 0,
            layout: vk::DescriptorSetLayout::null(),
            samplers: [vk::Sampler::null(); 2],
            device,
        };
        let device = &textures.device.raw;
        let binding = |binding, kind| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(kind)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        };
        let bindings = [
            binding(0, vk::DescriptorType::SAMPLED_IMAGE),
            binding(1, vk::DescriptorType::SAMPLER),
        ];
        let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        // SAFETY: the create info only points to data that outlives the call.
        textures.layout = unsafe { device.create_descriptor_set_layout(&info, None) }
            .context("create a descriptor set layout")?;
        for (index, filter) in [vk::Filter::NEAREST, vk::Filter::LINEAR]
            .into_iter()
            .enumerate()
        {
            let info = vk::SamplerCreateInfo::default()
                .mag_filter(filter)
                .min_filter(filter)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
            // SAFETY: no optional features are used.
            textures.samplers[index] =
                unsafe { device.create_sampler(&info, None) }.context("create a sampler")?;
        }
        Ok(textures)
    }

    /// The layout of the descriptor sets that [`get`](Self::get) returns.
    pub fn layout(&self) -> vk::DescriptorSetLayout {
        self.layout
    }

    /// Call before a frame, when the GPU has finished the last one.
    pub fn begin(&mut self) {
        self.recorded.clear();
        self.frame += 1;
        let frame = self.frame;
        let uploads = &self.uploads;
        self.textures.retain(|key, texture| {
            // Every new letter makes a new image, so old ones would pile up.
            let limit = match key {
                Key::Image(_) => MAX_UNUSED_FRAMES,
                Key::Glyphs(_) => 1,
            };
            let is_waiting = || {
                uploads
                    .iter()
                    .any(|upload| Rc::ptr_eq(&upload.image, &texture._image))
            };
            frame - texture.last_used <= limit || is_waiting()
        });
    }

    pub fn get(&mut self, source: &SpriteTexture) -> Result<vk::DescriptorSet, RendererError> {
        let key = match source {
            SpriteTexture::Image(image) => Key::Image(image.version),
            SpriteTexture::Glyphs(image) => Key::Glyphs(image.version),
        };
        if let Some(texture) = self.textures.get_mut(&key) {
            texture.last_used = self.frame;
            return Ok(texture.set);
        }
        let (pixels, filter) = match source {
            SpriteTexture::Image(image) => {
                let pixels = image.load(self.device.max_texture_side);
                let pixels = pixels.unwrap_or_else(|error| {
                    // Reported once, because the empty texture is kept like others.
                    log::error!("could not load the image {}: {error}", image.name);
                    Pixels {
                        size: [1, 1],
                        rgba: vec![0; 4],
                    }
                });
                (multiplied(pixels), image.settings.filter)
            }
            SpriteTexture::Glyphs(image) => {
                let rgba = image.coverage.iter().flat_map(|alpha| [*alpha; 4]);
                let pixels = Pixels {
                    size: [image.side; 2],
                    rgba: rgba.collect(),
                };
                (pixels, Filter::Bilinear)
            }
        };
        let texture = self.create(&pixels, filter)?;
        let set = texture.set;
        self.textures.insert(key, texture);
        Ok(set)
    }

    fn create(&mut self, pixels: &Pixels, filter: Filter) -> Result<Texture, RendererError> {
        let usage = vk::BufferUsageFlags::TRANSFER_SRC;
        let mut buffer = Buffer::new(self.device.clone(), usage, pixels.rgba.len())?;
        buffer.write(usage, &pixels.rgba)?;
        let image = Rc::new(Image::new(
            self.device.clone(),
            vk::Extent2D {
                width: pixels.size[0],
                height: pixels.size[1],
            },
            FORMAT,
            vk::SampleCountFlags::TYPE_1,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            vk::ImageAspectFlags::COLOR,
            None,
        )?);

        let device = &self.device.raw;
        let sizes = [
            vk::DescriptorType::SAMPLED_IMAGE,
            vk::DescriptorType::SAMPLER,
        ]
        .map(|ty| vk::DescriptorPoolSize {
            ty,
            descriptor_count: 1,
        });
        let info = vk::DescriptorPoolCreateInfo::default()
            .pool_sizes(&sizes)
            .max_sets(1);
        // SAFETY: the create info only points to data that outlives the call.
        let pool = unsafe { device.create_descriptor_pool(&info, None) }
            .context("create a descriptor pool")?;
        let mut texture = Texture {
            set: vk::DescriptorSet::null(),
            pool,
            last_used: self.frame,
            _image: image.clone(),
            device: self.device.clone(),
        };
        let layouts = [self.layout];
        let info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        // SAFETY: the pool has room for this one set; exactly one is returned.
        texture.set = unsafe { device.allocate_descriptor_sets(&info) }
            .context("allocate a descriptor set")?[0];
        let image_info = [vk::DescriptorImageInfo::default()
            .image_view(image.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let sampler = match filter {
            Filter::Point => self.samplers[0],
            Filter::Bilinear => self.samplers[1],
        };
        let sampler_info = [vk::DescriptorImageInfo::default().sampler(sampler)];
        let write = |binding, kind| {
            vk::WriteDescriptorSet::default()
                .dst_set(texture.set)
                .dst_binding(binding)
                .descriptor_type(kind)
        };
        let writes = [
            write(0, vk::DescriptorType::SAMPLED_IMAGE).image_info(&image_info),
            write(1, vk::DescriptorType::SAMPLER).image_info(&sampler_info),
        ];
        // SAFETY: the set is not in use yet. The texture keeps the image alive, and the
        // samplers live longer than all textures.
        unsafe { device.update_descriptor_sets(&writes, &[]) };

        self.uploads.push(Upload {
            pixels: buffer,
            image,
            size: pixels.size,
        });
        Ok(texture)
    }

    /// Records copying new textures. Must be called outside of a render pass and before
    /// they are used. The commands must be submitted.
    pub fn record_uploads(&mut self, commands: vk::CommandBuffer) {
        let device = &self.device.raw;
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(1)
            .layer_count(1);
        for upload in &self.uploads {
            let barrier = vk::ImageMemoryBarrier::default()
                .image(upload.image.raw)
                .subresource_range(range)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED);
            let to_target = barrier
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
            let to_shader = barrier
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ);
            let region = vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: upload.size[0],
                    height: upload.size[1],
                    depth: 1,
                });
            // SAFETY: the command buffer is recording outside of a render pass. The
            // buffer holds all pixels of the image, and both live until the GPU has
            // finished the frame.
            unsafe {
                device.cmd_pipeline_barrier(
                    commands,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[to_target],
                );
                device.cmd_copy_buffer_to_image(
                    commands,
                    upload.pixels.raw,
                    upload.image.raw,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[region],
                );
                device.cmd_pipeline_barrier(
                    commands,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[to_shader],
                );
            }
        }
        self.recorded.append(&mut self.uploads);
    }
}

impl Drop for SpriteTextures {
    fn drop(&mut self) {
        let device = &self.device.raw;
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        unsafe {
            for sampler in self.samplers {
                device.destroy_sampler(sampler, None);
            }
            device.destroy_descriptor_set_layout(self.layout, None);
        }
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        // SAFETY: textures are only dropped while the GPU does not use them. Destroying
        // the pool frees its set.
        unsafe { self.device.raw.destroy_descriptor_pool(self.pool, None) };
    }
}

/// Multiplies colors by their alpha. Otherwise a filter would mix in the colors of
/// pixels that are invisible.
fn multiplied(mut pixels: Pixels) -> Pixels {
    for pixel in pixels.rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_multiplied_by_alpha() {
        let pixels = multiplied(Pixels {
            size: [3, 1],
            rgba: vec![255, 100, 0, 255, 255, 100, 0, 0, 200, 100, 0, 128],
        });
        assert_eq!(pixels.rgba, [255, 100, 0, 255, 0, 0, 0, 0, 100, 50, 0, 128]);
    }
}
