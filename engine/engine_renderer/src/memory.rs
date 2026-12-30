//! Buffers and images, each with memory of its own.
//!
//! Vulkan allows only a few thousand allocations. That is plenty for hundreds of images.
//! Meshes share large buffers, see `meshes.rs`.

use std::{rc::Rc, slice};

use ash::vk;
use bytemuck::Pod;

use crate::{RendererError, device::Device, error::VkResultExt};

/// A buffer that the CPU writes and the GPU reads.
pub(crate) struct Buffer {
    pub raw: vk::Buffer,
    memory: vk::DeviceMemory,
    mapped: *mut u8,
    capacity: usize,
    device: Rc<Device>,
}

impl Buffer {
    pub fn new(
        device: Rc<Device>,
        usage: vk::BufferUsageFlags,
        capacity: usize,
    ) -> Result<Self, RendererError> {
        let capacity = capacity.max(256);
        let info = vk::BufferCreateInfo::default()
            .size(capacity as vk::DeviceSize)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: the size is not zero.
        let raw = unsafe { device.raw.create_buffer(&info, None) }.context("create a buffer")?;
        // From here on `Drop` cleans up; destroying null handles is a no-op.
        let mut buffer = Self {
            raw,
            memory: vk::DeviceMemory::null(),
            mapped: std::ptr::null_mut(),
            capacity,
            device,
        };
        let device = &buffer.device;
        // SAFETY: the buffer was just created.
        let requirements = unsafe { device.raw.get_buffer_memory_requirements(raw) };
        buffer.memory = allocate(
            device,
            requirements,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        // SAFETY: the memory was allocated for this buffer, is host visible and
        // is not mapped yet.
        unsafe {
            device
                .raw
                .bind_buffer_memory(raw, buffer.memory, 0)
                .context("bind buffer memory")?;
            buffer.mapped = device
                .raw
                .map_memory(
                    buffer.memory,
                    0,
                    vk::WHOLE_SIZE,
                    vk::MemoryMapFlags::empty(),
                )
                .context("map buffer memory")?
                .cast();
        }
        Ok(buffer)
    }

    /// Replaces the contents. Creates a larger buffer if they do not fit.
    /// The GPU must not be using the buffer.
    pub fn write<T: Pod>(
        &mut self,
        usage: vk::BufferUsageFlags,
        data: &[T],
    ) -> Result<(), RendererError> {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        if bytes.len() > self.capacity {
            *self = Self::new(self.device.clone(), usage, bytes.len().next_power_of_two())?;
        }
        // SAFETY: the memory is mapped for as long as the buffer exists, holds at
        // least `capacity` bytes, and nothing else accesses it at the moment.
        unsafe { slice::from_raw_parts_mut(self.mapped, bytes.len()) }.copy_from_slice(bytes);
        Ok(())
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        // Freeing memory also unmaps it.
        unsafe {
            self.device.raw.destroy_buffer(self.raw, None);
            self.device.raw.free_memory(self.memory, None);
        }
    }
}

/// A buffer in the memory of the GPU. The CPU cannot access it.
pub(crate) struct DeviceBuffer {
    pub raw: vk::Buffer,
    memory: vk::DeviceMemory,
    device: Rc<Device>,
}

impl DeviceBuffer {
    pub fn new(
        device: Rc<Device>,
        usage: vk::BufferUsageFlags,
        size: vk::DeviceSize,
    ) -> Result<Self, RendererError> {
        let info = vk::BufferCreateInfo::default()
            .size(size.max(256))
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: the size is not zero.
        let raw = unsafe { device.raw.create_buffer(&info, None) }.context("create a buffer")?;
        let mut buffer = Self {
            raw,
            memory: vk::DeviceMemory::null(),
            device,
        };
        let device = &buffer.device;
        // SAFETY: the buffer was just created.
        let requirements = unsafe { device.raw.get_buffer_memory_requirements(raw) };
        buffer.memory = allocate(device, requirements, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        // SAFETY: the memory was allocated for this buffer.
        unsafe { device.raw.bind_buffer_memory(raw, buffer.memory, 0) }
            .context("bind buffer memory")?;
        Ok(buffer)
    }
}

impl Drop for DeviceBuffer {
    fn drop(&mut self) {
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        unsafe {
            self.device.raw.destroy_buffer(self.raw, None);
            self.device.raw.free_memory(self.memory, None);
        }
    }
}

/// What an [`Image`] is like.
#[derive(Clone, Copy)]
pub(crate) struct ImageOptions {
    pub extent: vk::Extent2D,
    pub format: vk::Format,
    pub samples: vk::SampleCountFlags,
    pub usage: vk::ImageUsageFlags,
    pub aspect: vk::ImageAspectFlags,
    /// Another format for reading the image.
    pub sampled_format: Option<vk::Format>,
    pub levels: u32,
    pub layers: u32,
}

impl ImageOptions {
    /// An image with colors that shaders read.
    pub fn sampled(size: [u32; 2], format: vk::Format) -> Self {
        Self {
            extent: vk::Extent2D {
                width: size[0],
                height: size[1],
            },
            format,
            samples: vk::SampleCountFlags::TYPE_1,
            usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            aspect: vk::ImageAspectFlags::COLOR,
            sampled_format: None,
            levels: 1,
            layers: 1,
        }
    }
}

/// An image on the GPU with a view of all of it.
pub(crate) struct Image {
    pub view: vk::ImageView,
    /// A view for reading the image in another format. Null if not requested.
    pub sampled_view: vk::ImageView,
    pub raw: vk::Image,
    memory: vk::DeviceMemory,
    device: Rc<Device>,
}

impl Image {
    pub fn new(device: Rc<Device>, options: ImageOptions) -> Result<Self, RendererError> {
        let ImageOptions {
            extent,
            format,
            samples,
            usage,
            aspect,
            sampled_format,
            levels,
            layers,
        } = options;
        let flags = match sampled_format {
            Some(_) => vk::ImageCreateFlags::MUTABLE_FORMAT,
            None => vk::ImageCreateFlags::empty(),
        };
        let info = vk::ImageCreateInfo::default()
            .flags(flags)
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(extent.into())
            .mip_levels(levels)
            .array_layers(layers)
            .samples(samples)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        // SAFETY: the callers use formats, sample counts and sizes that the device
        // supports.
        let raw = unsafe { device.raw.create_image(&info, None) }.context("create an image")?;
        let mut image = Self {
            view: vk::ImageView::null(),
            sampled_view: vk::ImageView::null(),
            raw,
            memory: vk::DeviceMemory::null(),
            device,
        };
        let device = &image.device;
        // SAFETY: the image was just created.
        let requirements = unsafe { device.raw.get_image_memory_requirements(raw) };
        image.memory = allocate(device, requirements, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        // SAFETY: the memory was allocated for this image.
        unsafe { device.raw.bind_image_memory(raw, image.memory, 0) }
            .context("bind image memory")?;

        let view_info = vk::ImageViewCreateInfo::default()
            .image(raw)
            .view_type(if layers > 1 {
                vk::ImageViewType::TYPE_2D_ARRAY
            } else {
                vk::ImageViewType::TYPE_2D
            })
            .format(format)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(aspect)
                    .level_count(levels)
                    .layer_count(layers),
            );
        // SAFETY: the image has this format and is bound to memory.
        image.view = unsafe { device.raw.create_image_view(&view_info, None) }
            .context("create an image view")?;
        if let Some(format) = sampled_format {
            let view_info = view_info.format(format);
            // SAFETY: the image allows views of other formats with the same size.
            image.sampled_view = unsafe { device.raw.create_image_view(&view_info, None) }
                .context("create an image view")?;
        }
        Ok(image)
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        unsafe {
            self.device.raw.destroy_image_view(self.sampled_view, None);
            self.device.raw.destroy_image_view(self.view, None);
            self.device.raw.destroy_image(self.raw, None);
            self.device.raw.free_memory(self.memory, None);
        }
    }
}

fn allocate(
    device: &Device,
    requirements: vk::MemoryRequirements,
    properties: vk::MemoryPropertyFlags,
) -> Result<vk::DeviceMemory, RendererError> {
    let types = device.memory_properties.memory_types_as_slice();
    let index = (0u32..)
        .zip(types)
        .find(|(index, memory_type)| {
            requirements.memory_type_bits & (1 << index) != 0
                && memory_type.property_flags.contains(properties)
        })
        .map(|(index, _)| index)
        // Vulkan guarantees both kinds of memory for the resources used here.
        .ok_or(RendererError::NoSuitableDevice)?;
    let info = vk::MemoryAllocateInfo::default()
        .allocation_size(requirements.size)
        .memory_type_index(index);
    // SAFETY: the memory type was checked above.
    unsafe { device.raw.allocate_memory(&info, None) }.context("allocate GPU memory")
}
