use std::rc::Rc;

use ash::{khr, vk};

use crate::{RendererError, error::VkResultExt, instance::Instance, surface::Surface};

/// Logical device with one queue used for both graphics and presentation.
pub(crate) struct Device {
    pub raw: ash::Device,
    pub physical: vk::PhysicalDevice,
    pub queue_family: u32,
    pub queue: vk::Queue,
    pub swapchain_loader: khr::swapchain::Device,
    pub max_texture_side: u32,
    /// How much sharper textures can be that are seen from the side. 1 if the device does
    /// not support it.
    pub max_anisotropy: f32,
    pub memory_properties: vk::PhysicalDeviceMemoryProperties,
    pub instance: Rc<Instance>,
}

struct Candidate {
    physical: vk::PhysicalDevice,
    queue_family: u32,
    properties: vk::PhysicalDeviceProperties,
}

impl Device {
    pub fn new(instance: Rc<Instance>, surface: &Surface) -> Result<Rc<Self>, RendererError> {
        let chosen = choose_physical_device(&instance, surface)?;
        let name = chosen
            .properties
            .device_name_as_c_str()
            .map_or_else(|_| "unknown".into(), |name| name.to_string_lossy());
        log::info!("using GPU: {name}");

        // SAFETY: the physical device was enumerated from this instance.
        let supported = unsafe { instance.raw.get_physical_device_features(chosen.physical) };
        let has_anisotropy = supported.sampler_anisotropy == vk::TRUE;
        let features = vk::PhysicalDeviceFeatures::default().sampler_anisotropy(has_anisotropy);
        let priorities = [1.0];
        let queue_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(chosen.queue_family)
            .queue_priorities(&priorities)];
        let extensions = [khr::swapchain::NAME.as_ptr()];
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_infos)
            .enabled_extension_names(&extensions)
            .enabled_features(&features);
        // SAFETY: the queue family, extension and features were checked during selection,
        // and the create info only points to data that outlives the call.
        let raw = unsafe { instance.raw.create_device(chosen.physical, &info, None) }
            .context("create the Vulkan device")?;
        // SAFETY: the device was created with one queue in this family.
        let queue = unsafe { raw.get_device_queue(chosen.queue_family, 0) };

        Ok(Rc::new(Self {
            swapchain_loader: khr::swapchain::Device::new(&instance.raw, &raw),
            raw,
            physical: chosen.physical,
            queue_family: chosen.queue_family,
            queue,
            // SAFETY: the physical device was enumerated from this instance.
            memory_properties: unsafe {
                instance
                    .raw
                    .get_physical_device_memory_properties(chosen.physical)
            },
            max_texture_side: chosen.properties.limits.max_image_dimension2_d,
            max_anisotropy: if has_anisotropy {
                chosen.properties.limits.max_sampler_anisotropy.min(8.0)
            } else {
                1.0
            },
            instance,
        }))
    }

    /// The device was selected for the first window. Fails if it cannot draw to
    /// this one as well.
    pub fn check_surface(&self, surface: &Surface) -> Result<(), RendererError> {
        // SAFETY: the queue family belongs to this device, and the surface comes
        // from the same instance.
        let supported = unsafe {
            surface.loader.get_physical_device_surface_support(
                self.physical,
                self.queue_family,
                surface.raw,
            )
        }
        .context("query presentation support")?;
        if supported {
            Ok(())
        } else {
            Err(RendererError::NoSuitableDevice)
        }
    }

    pub fn wait_idle(&self) -> Result<(), RendererError> {
        // SAFETY: the queue is only used from this thread.
        unsafe { self.raw.device_wait_idle() }.context("wait for the GPU")
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: child objects keep an `Rc` to the device, so none are left.
        unsafe { self.raw.destroy_device(None) };
    }
}

fn choose_physical_device(
    instance: &Instance,
    surface: &Surface,
) -> Result<Candidate, RendererError> {
    // SAFETY: the instance is valid.
    let devices =
        unsafe { instance.raw.enumerate_physical_devices() }.context("list Vulkan devices")?;
    let mut best: Option<(u32, Candidate)> = None;
    for physical in devices {
        let Some(candidate) = check_device(instance, surface, physical)? else {
            continue;
        };
        let score = score(candidate.properties.device_type);
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
        .ok_or(RendererError::NoSuitableDevice)
}

fn score(device_type: vk::PhysicalDeviceType) -> u32 {
    match device_type {
        vk::PhysicalDeviceType::DISCRETE_GPU => 3,
        vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
        vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
        _ => 0,
    }
}

/// Returns `None` if the device cannot draw to the surface.
fn check_device(
    instance: &Instance,
    surface: &Surface,
    physical: vk::PhysicalDevice,
) -> Result<Option<Candidate>, RendererError> {
    // SAFETY: `physical` was enumerated from this instance.
    let extensions = unsafe { instance.raw.enumerate_device_extension_properties(physical) }
        .context("list Vulkan device extensions")?;
    if !extensions
        .iter()
        .any(|e| e.extension_name_as_c_str() == Ok(khr::swapchain::NAME))
    {
        return Ok(None);
    }

    // SAFETY: as above.
    let families = unsafe {
        instance
            .raw
            .get_physical_device_queue_family_properties(physical)
    };
    for (index, family) in (0u32..).zip(&families) {
        if !family.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
            continue;
        }
        // SAFETY: `index` is a valid family and the surface comes from the same instance.
        let can_present = unsafe {
            surface
                .loader
                .get_physical_device_surface_support(physical, index, surface.raw)
        }
        .context("query presentation support")?;
        if can_present {
            return Ok(Some(Candidate {
                physical,
                queue_family: index,
                // SAFETY: `physical` was enumerated from this instance.
                properties: unsafe { instance.raw.get_physical_device_properties(physical) },
            }));
        }
    }
    Ok(None)
}
