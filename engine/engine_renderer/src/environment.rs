//! Pictures of the sky for backgrounds and reflections.

use std::{
    rc::Rc,
    sync::mpsc::{Receiver, channel},
    thread,
};

use ash::vk;
use engine_scene::{
    glam::Vec3,
    sky::{Environment, Panorama, SkyView},
};

use crate::{
    RendererError,
    device::Device,
    error::VkResultExt,
    memory::{Image, ImageOptions},
    textures::MAX_UNUSED_FRAMES,
    uploads::Uploads,
};

/// Three numbers without a sign that share an exponent. Every device can filter them.
const FORMAT: vk::Format = vk::Format::E5B9G9R9_UFLOAT_PACK32;
const MAX_PANORAMA_SIDE: u32 = 4096;

/// A sky on the GPU.
pub(crate) struct GpuSky {
    sky: SkyView,
    last_used: u64,
    pub irradiance: [Vec3; 9],
    pub reflections: Rc<Image>,
    /// A single pixel without an image.
    pub panorama: Rc<Image>,
    pub has_panorama: bool,
    /// The image is read on another thread. Until then the colors are used.
    loading: Option<Receiver<Option<(Panorama, Environment)>>>,
}

/// The skies of all viewports.
pub(crate) struct Skies {
    skies: Vec<GpuSky>,
    empty: Rc<Image>,
    pub sampler: vk::Sampler,
    frame: u64,
    device: Rc<Device>,
}

impl Skies {
    pub fn new(device: Rc<Device>, uploads: &mut Uploads) -> Result<Self, RendererError> {
        let empty = create_image(&device, &[Panorama::single(Vec3::ZERO)], uploads)?;
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
            .max_lod(vk::LOD_CLAMP_NONE)
            // The left and right side of a panorama are next to each other.
            .address_mode_u(vk::SamplerAddressMode::REPEAT)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        // SAFETY: no optional features are used.
        let sampler =
            unsafe { device.raw.create_sampler(&info, None) }.context("create a sampler")?;
        Ok(Self {
            skies: Vec::new(),
            empty,
            sampler,
            frame: 0,
            device,
        })
    }

    pub fn is_loading(&self) -> bool {
        self.skies.iter().any(|sky| sky.loading.is_some())
    }

    /// Call before a frame, when the GPU has finished the last one.
    pub fn begin(&mut self, uploads: &mut Uploads) -> Result<(), RendererError> {
        self.frame += 1;
        let frame = self.frame;
        self.skies.retain(|sky| {
            // Changing a color makes a new sky in every frame.
            let limit = if sky.has_panorama {
                MAX_UNUSED_FRAMES
            } else {
                2
            };
            frame - sky.last_used <= limit
        });
        for sky in &mut self.skies {
            let Some(result) = sky
                .loading
                .as_ref()
                .and_then(|loading| loading.try_recv().ok())
            else {
                continue;
            };
            sky.loading = None;
            if let Some((panorama, environment)) = result {
                let device = &self.device;
                sky.reflections = create_image(device, &environment.reflections, uploads)?;
                sky.panorama = create_image(device, &[panorama], uploads)?;
                sky.irradiance = environment.irradiance;
                sky.has_panorama = true;
            }
        }
        Ok(())
    }

    /// The position of a sky for [`get`](Self::get).
    pub fn load(&mut self, sky: &SkyView, uploads: &mut Uploads) -> Result<usize, RendererError> {
        // The shader applies the rotation, the brightness and the intensities.
        let version = |sky: &SkyView| sky.panorama.as_ref().map(|image| image.version);
        let is_same = |known: &GpuSky| {
            version(&known.sky) == version(sky)
                && (version(sky).is_some() || known.sky.colors == sky.colors)
        };
        if let Some(index) = self.skies.iter().position(is_same) {
            self.skies[index].last_used = self.frame;
            return Ok(index);
        }
        let environment = Environment::new(sky, None);
        let loading = sky.panorama.clone().map(|image| {
            let (sender, receiver) = channel();
            let sky = sky.clone();
            let max_side = MAX_PANORAMA_SIDE.min(self.device.max_texture_side);
            thread::spawn(move || {
                let result = image.load_linear(max_side).map(|pixels| {
                    let colors = pixels.colors.into_iter().map(Vec3::from);
                    let panorama = Panorama {
                        size: pixels.size,
                        colors: colors.collect(),
                    };
                    let environment = Environment::new(&sky, Some(&panorama));
                    (panorama, environment)
                });
                let result = result
                    .inspect_err(|e| log::error!("could not load the image {}: {e}", image.name));
                // Fails only when the window was closed.
                let _ = sender.send(result.ok());
            });
            receiver
        });
        self.skies.push(GpuSky {
            sky: sky.clone(),
            last_used: self.frame,
            irradiance: environment.irradiance,
            reflections: create_image(&self.device, &environment.reflections, uploads)?,
            panorama: self.empty.clone(),
            has_panorama: false,
            loading,
        });
        Ok(self.skies.len() - 1)
    }

    pub fn get(&self, index: usize) -> &GpuSky {
        &self.skies[index]
    }
}

impl Drop for Skies {
    fn drop(&mut self) {
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        unsafe { self.device.raw.destroy_sampler(self.sampler, None) };
    }
}

fn create_image(
    device: &Rc<Device>,
    levels: &[Panorama],
    uploads: &mut Uploads,
) -> Result<Rc<Image>, RendererError> {
    let mut options = ImageOptions::sampled(levels[0].size, FORMAT);
    options.levels = levels.len() as u32;
    let image = Rc::new(Image::new(device.clone(), options)?);
    let pixels = levels.iter().flat_map(|level| &level.colors);
    let data: Vec<u32> = pixels.map(|color| pack(*color)).collect();
    let sizes = levels.iter().map(|level| level.size).collect();
    uploads.image(
        image.clone(),
        bytemuck::cast_slice(&data),
        sizes,
        Vec::new(),
    )?;
    Ok(image)
}

/// Converts a color to [`FORMAT`], as the Vulkan specification describes it.
fn pack(color: Vec3) -> u32 {
    const BITS: i32 = 9;
    const BIAS: i32 = 15;
    const LARGEST: f32 = 65408.0;
    let limited = |value: f32| if value > 0.0 { value.min(LARGEST) } else { 0.0 };
    let color = color.to_array().map(limited);
    let largest = color.into_iter().fold(0.0, f32::max);
    let step = |exponent: i32| 2.0_f32.powi(exponent - BIAS - BITS);
    let mut exponent = if largest > 0.0 {
        (largest.log2().floor() as i32).max(-BIAS - 1) + 1 + BIAS
    } else {
        0
    };
    if (largest / step(exponent)).round() >= 512.0 {
        exponent += 1;
    }
    let [r, g, b] = color.map(|value| ((value / step(exponent)).round() as u32).min(511));
    r | (g << 9) | (b << 18) | ((exponent as u32) << 27)
}

#[cfg(test)]
mod tests {
    use engine_scene::glam::vec3;

    use super::*;

    #[test]
    fn colors_survive_packing() {
        for color in [
            Vec3::ZERO,
            Vec3::ONE,
            vec3(0.1, 0.5, 0.02),
            vec3(1000.0, 20.0, 0.0),
            vec3(0.999_9, 0.001, 0.3),
        ] {
            let packed = pack(color);
            let step = 2.0_f32.powi((packed >> 27) as i32 - 24);
            let unpacked = vec3(
                (packed & 511) as f32,
                (packed >> 9 & 511) as f32,
                (packed >> 18 & 511) as f32,
            ) * step;
            let error = (unpacked - color).abs().max_element();
            assert!(error <= color.max_element() / 500.0, "{color} {unpacked}");
        }
        assert_eq!(pack(vec3(f32::NAN, -1.0, 0.0)), 0);
    }
}
