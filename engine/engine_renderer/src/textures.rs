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
    memory::{Image, ImageOptions},
    uploads::Uploads,
};

/// Textures that were not used for this many frames are removed.
pub(crate) const MAX_UNUSED_FRAMES: u64 = 600;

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

impl SpriteTextures {
    pub fn new(device: Rc<Device>) -> Result<Self, RendererError> {
        // Null handles are destroyed without an effect if a step fails.
        let mut textures = Self {
            textures: HashMap::new(),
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
        self.frame += 1;
        let frame = self.frame;
        self.textures.retain(|key, texture| {
            // Every new letter makes a new image, so old ones would pile up.
            let limit = match key {
                Key::Image(_) => MAX_UNUSED_FRAMES,
                Key::Glyphs(_) => 1,
            };
            frame - texture.last_used <= limit
        });
    }

    pub fn get(
        &mut self,
        source: &SpriteTexture,
        uploads: &mut Uploads,
    ) -> Result<vk::DescriptorSet, RendererError> {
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
        let texture = self.create(&pixels, filter, uploads)?;
        let set = texture.set;
        self.textures.insert(key, texture);
        Ok(set)
    }

    fn create(
        &self,
        pixels: &Pixels,
        filter: Filter,
        uploads: &mut Uploads,
    ) -> Result<Texture, RendererError> {
        let options = ImageOptions::sampled(pixels.size, FORMAT);
        let image = Rc::new(Image::new(self.device.clone(), options)?);
        uploads.image(image.clone(), &pixels.rgba, vec![pixels.size], Vec::new())?;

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

        Ok(texture)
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
