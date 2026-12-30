//! The images of materials in the memory of the GPU.

use std::{
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use ash::vk;
use engine_scene::{
    engine_assets::{Filter, Pixels, TextureAsset},
    render::RenderMaterial,
};

use crate::{
    RendererError,
    device::Device,
    error::VkResultExt,
    memory::{Image, ImageOptions},
    textures::MAX_UNUSED_FRAMES,
    uploads::{Uploads, smaller_sizes},
};

/// The number of maps that a material has.
const MAPS: usize = 6;
/// The maps with colors, which are stored as sRGB: color and emission.
const COLOR_MAPS: [usize; 2] = [0, 5];
const NORMAL_MAP: usize = 3;

/// More would only make each of them slower.
const MAX_THREADS: usize = 4;

/// The version of an image, and whether it contains colors.
type Key = (u64, bool);

struct Texture {
    /// `None` until the image is loaded, or if that failed.
    image: Option<Rc<Image>>,
    last_used: u64,
}

struct MaterialSet {
    set: vk::DescriptorSet,
    pool: vk::DescriptorPool,
    last_used: u64,
    /// Used by the set.
    _images: [Rc<Image>; MAPS],
    device: Rc<Device>,
}

/// Loads images on other threads. Materials are drawn without them until they are ready.
pub(crate) struct MaterialTextures {
    textures: HashMap<Key, Texture>,
    /// By the images that were ready, and whether they are smooth.
    sets: HashMap<([Option<Key>; MAPS], bool), MaterialSet>,
    waiting: VecDeque<(Key, Arc<TextureAsset>)>,
    threads: usize,
    sender: Sender<(Key, Result<Pixels, String>)>,
    receiver: Receiver<(Key, Result<Pixels, String>)>,
    white: Rc<Image>,
    /// A normal map without any details.
    flat: Rc<Image>,
    layout: vk::DescriptorSetLayout,
    /// For [`Filter::Point`] and [`Filter::Bilinear`].
    samplers: [vk::Sampler; 2],
    frame: u64,
    device: Rc<Device>,
}

impl MaterialTextures {
    pub fn new(device: Rc<Device>, uploads: &mut Uploads) -> Result<Self, RendererError> {
        let mut single_color = |color: [u8; 4]| {
            let options = ImageOptions::sampled([1, 1], vk::Format::R8G8B8A8_UNORM);
            let image = Rc::new(Image::new(device.clone(), options)?);
            uploads.image(image.clone(), &color, vec![[1, 1]], Vec::new())?;
            Ok::<_, RendererError>(image)
        };
        let (sender, receiver) = channel();
        // Null handles are destroyed without an effect if a step fails.
        let mut textures = Self {
            textures: HashMap::new(),
            sets: HashMap::new(),
            waiting: VecDeque::new(),
            threads: 0,
            sender,
            receiver,
            white: single_color([255; 4])?,
            flat: single_color([128, 128, 255, 255])?,
            layout: vk::DescriptorSetLayout::null(),
            samplers: [vk::Sampler::null(); 2],
            frame: 0,
            device,
        };
        let device = &textures.device.raw;
        let bindings: [_; MAPS + 1] = std::array::from_fn(|index| {
            let kind = if index < MAPS {
                vk::DescriptorType::SAMPLED_IMAGE
            } else {
                vk::DescriptorType::SAMPLER
            };
            vk::DescriptorSetLayoutBinding::default()
                .binding(index as u32)
                .descriptor_type(kind)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        });
        let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        // SAFETY: the create info only points to data that outlives the call.
        textures.layout = unsafe { device.create_descriptor_set_layout(&info, None) }
            .context("create a descriptor set layout")?;
        let max_anisotropy = textures.device.max_anisotropy;
        for (index, filter) in [vk::Filter::NEAREST, vk::Filter::LINEAR]
            .into_iter()
            .enumerate()
        {
            let is_smooth = filter == vk::Filter::LINEAR;
            let info = vk::SamplerCreateInfo::default()
                .mag_filter(filter)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .max_lod(vk::LOD_CLAMP_NONE)
                .anisotropy_enable(is_smooth && max_anisotropy > 1.0)
                .max_anisotropy(max_anisotropy)
                .address_mode_u(vk::SamplerAddressMode::REPEAT)
                .address_mode_v(vk::SamplerAddressMode::REPEAT)
                .address_mode_w(vk::SamplerAddressMode::REPEAT);
            // SAFETY: anisotropy is used only if it was enabled for the device.
            textures.samplers[index] =
                unsafe { device.create_sampler(&info, None) }.context("create a sampler")?;
        }
        Ok(textures)
    }

    /// The layout of the descriptor sets that [`get`](Self::get) returns.
    pub fn layout(&self) -> vk::DescriptorSetLayout {
        self.layout
    }

    /// Whether images are being loaded, so that the picture will change.
    pub fn is_loading(&self) -> bool {
        self.threads > 0 || !self.waiting.is_empty()
    }

    /// Call before a frame, when the GPU has finished the last one.
    pub fn begin(&mut self, uploads: &mut Uploads) -> Result<(), RendererError> {
        self.frame += 1;
        let frame = self.frame;
        self.sets
            .retain(|_, set| frame - set.last_used <= MAX_UNUSED_FRAMES);
        let is_used = |last_used: u64| frame - last_used <= MAX_UNUSED_FRAMES;
        self.textures
            .retain(|_, texture| is_used(texture.last_used));
        while let Ok((key, pixels)) = self.receiver.try_recv() {
            self.threads -= 1;
            let Some(texture) = self.textures.get_mut(&key) else {
                continue;
            };
            match pixels {
                Ok(pixels) => {
                    texture.image = Some(create_image(&self.device, &pixels, key.1, uploads)?);
                }
                // Reported once, because the empty texture is kept like others.
                Err(error) => log::error!("could not load an image: {error}"),
            }
        }
        while self.threads < MAX_THREADS
            && let Some((key, asset)) = self.waiting.pop_front()
        {
            self.threads += 1;
            let sender = self.sender.clone();
            let max_side = self.device.max_texture_side;
            thread::spawn(move || {
                let pixels = asset.load(max_side);
                let pixels = pixels.map_err(|error| format!("{}: {error}", asset.name));
                // Fails only when the window was closed.
                let _ = sender.send((key, pixels));
            });
        }
        Ok(())
    }

    /// The images of a material. Those that are not loaded yet are left out.
    pub fn get(&mut self, material: &RenderMaterial) -> Result<vk::DescriptorSet, RendererError> {
        let mut keys = [None; MAPS];
        for (map, asset) in material.textures.iter().enumerate() {
            let Some(asset) = asset else {
                continue;
            };
            let key = (asset.version, COLOR_MAPS.contains(&map));
            let texture = self.textures.entry(key).or_insert_with(|| {
                self.waiting.push_back((key, asset.clone()));
                Texture {
                    image: None,
                    last_used: 0,
                }
            });
            texture.last_used = self.frame;
            keys[map] = texture.image.is_some().then_some(key);
        }
        let first = material.textures.iter().flatten().next();
        let is_smooth = first.is_none_or(|asset| asset.settings.filter == Filter::Bilinear);
        if let Some(set) = self.sets.get_mut(&(keys, is_smooth)) {
            set.last_used = self.frame;
            return Ok(set.set);
        }
        let images = std::array::from_fn(|map| {
            let texture = keys[map].and_then(|key| self.textures.get(&key));
            let default = if map == NORMAL_MAP {
                &self.flat
            } else {
                &self.white
            };
            texture
                .and_then(|texture| texture.image.as_ref())
                .unwrap_or(default)
                .clone()
        });
        let set = self.create_set(images, self.samplers[usize::from(is_smooth)])?;
        let raw = set.set;
        self.sets.insert((keys, is_smooth), set);
        Ok(raw)
    }

    fn create_set(
        &self,
        images: [Rc<Image>; MAPS],
        sampler: vk::Sampler,
    ) -> Result<MaterialSet, RendererError> {
        let device = &self.device.raw;
        let sizes = [
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::SAMPLED_IMAGE,
                descriptor_count: MAPS as u32,
            },
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::SAMPLER,
                descriptor_count: 1,
            },
        ];
        let info = vk::DescriptorPoolCreateInfo::default()
            .pool_sizes(&sizes)
            .max_sets(1);
        // SAFETY: the create info only points to data that outlives the call.
        let pool = unsafe { device.create_descriptor_pool(&info, None) }
            .context("create a descriptor pool")?;
        let mut set = MaterialSet {
            set: vk::DescriptorSet::null(),
            pool,
            last_used: self.frame,
            _images: images,
            device: self.device.clone(),
        };
        let layouts = [self.layout];
        let info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        // SAFETY: the pool has room for this one set; exactly one is returned.
        set.set = unsafe { device.allocate_descriptor_sets(&info) }
            .context("allocate a descriptor set")?[0];
        let image_infos = set._images.each_ref().map(|image| {
            [vk::DescriptorImageInfo::default()
                .image_view(image.view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)]
        });
        let sampler_info = [vk::DescriptorImageInfo::default().sampler(sampler)];
        let mut writes: Vec<_> = (0..)
            .zip(&image_infos)
            .map(|(binding, info)| {
                vk::WriteDescriptorSet::default()
                    .dst_set(set.set)
                    .dst_binding(binding)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(info)
            })
            .collect();
        writes.push(
            vk::WriteDescriptorSet::default()
                .dst_set(set.set)
                .dst_binding(MAPS as u32)
                .descriptor_type(vk::DescriptorType::SAMPLER)
                .image_info(&sampler_info),
        );
        // SAFETY: the set is not in use yet. It keeps the images alive, and the samplers
        // live longer than all sets.
        unsafe { device.update_descriptor_sets(&writes, &[]) };
        Ok(set)
    }
}

fn create_image(
    device: &Rc<Device>,
    pixels: &Pixels,
    has_colors: bool,
    uploads: &mut Uploads,
) -> Result<Rc<Image>, RendererError> {
    // Every device can filter these and copy them to smaller levels.
    let format = if has_colors {
        vk::Format::R8G8B8A8_SRGB
    } else {
        vk::Format::R8G8B8A8_UNORM
    };
    let smaller = smaller_sizes(pixels.size);
    let mut options = ImageOptions::sampled(pixels.size, format);
    options.levels += smaller.len() as u32;
    options.usage |= vk::ImageUsageFlags::TRANSFER_SRC;
    let image = Rc::new(Image::new(device.clone(), options)?);
    uploads.image(image.clone(), &pixels.rgba, vec![pixels.size], smaller)?;
    Ok(image)
}

impl Drop for MaterialTextures {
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

impl Drop for MaterialSet {
    fn drop(&mut self) {
        // SAFETY: sets are only dropped while the GPU does not use them. Destroying the
        // pool frees the set.
        unsafe { self.device.raw.destroy_descriptor_pool(self.pool, None) };
    }
}
