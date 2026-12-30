//! Copies data to the memory of the GPU.

use std::rc::Rc;

use ash::vk;

use crate::{
    RendererError,
    device::Device,
    memory::{Buffer, DeviceBuffer, Image},
};

/// Collects copies, which one command buffer then makes before anything is drawn.
pub(crate) struct Uploads {
    waiting: Vec<Upload>,
    /// The GPU may be reading these in the current frame.
    recorded: Vec<Upload>,
    device: Rc<Device>,
}

struct Upload {
    data: Buffer,
    target: Target,
}

enum Target {
    Image {
        image: Rc<Image>,
        /// The sizes of the levels in the data, one after the other.
        sizes: Vec<[u32; 2]>,
        /// Smaller levels that are made from the first one.
        generated: Vec<[u32; 2]>,
    },
    Buffer {
        buffer: Rc<DeviceBuffer>,
        offset: vk::DeviceSize,
        size: vk::DeviceSize,
    },
}

/// The sizes of all smaller versions of an image, without the image itself.
pub(crate) fn smaller_sizes(mut size: [u32; 2]) -> Vec<[u32; 2]> {
    let mut sizes = Vec::new();
    while size != [1, 1] {
        size = size.map(|side| (side / 2).max(1));
        sizes.push(size);
    }
    sizes
}

impl Uploads {
    pub fn new(device: Rc<Device>) -> Self {
        Self {
            waiting: Vec::new(),
            recorded: Vec::new(),
            device,
        }
    }

    /// Call before a frame, when the GPU has finished the last one.
    pub fn begin(&mut self) {
        self.recorded.clear();
    }

    /// Fills an image that nothing uses yet. `data` holds levels with these sizes, four
    /// bytes for each pixel. The levels in `generated` follow from the first one.
    pub fn image(
        &mut self,
        image: Rc<Image>,
        data: &[u8],
        sizes: Vec<[u32; 2]>,
        generated: Vec<[u32; 2]>,
    ) -> Result<(), RendererError> {
        self.add(
            data,
            Target::Image {
                image,
                sizes,
                generated,
            },
        )
    }

    /// Fills a part of a buffer that nothing uses yet.
    pub fn buffer(
        &mut self,
        buffer: Rc<DeviceBuffer>,
        offset: vk::DeviceSize,
        data: &[u8],
    ) -> Result<(), RendererError> {
        let size = data.len() as vk::DeviceSize;
        self.add(
            data,
            Target::Buffer {
                buffer,
                offset,
                size,
            },
        )
    }

    fn add(&mut self, bytes: &[u8], target: Target) -> Result<(), RendererError> {
        let usage = vk::BufferUsageFlags::TRANSFER_SRC;
        let mut data = Buffer::new(self.device.clone(), usage, bytes.len())?;
        data.write(usage, bytes)?;
        self.waiting.push(Upload { data, target });
        Ok(())
    }

    /// Records the copies. Must be called outside of a render pass and before the targets
    /// are used. The commands must be submitted.
    pub fn record(&mut self, commands: vk::CommandBuffer) {
        let mut has_buffers = false;
        for upload in &self.waiting {
            match &upload.target {
                Target::Image {
                    image,
                    sizes,
                    generated,
                } => self.record_image(commands, upload.data.raw, image, sizes, generated),
                Target::Buffer {
                    buffer,
                    offset,
                    size,
                } => {
                    has_buffers = true;
                    let region = vk::BufferCopy::default().dst_offset(*offset).size(*size);
                    // SAFETY: the command buffer is recording outside of a render pass.
                    // Both buffers are large enough, and live until the GPU has finished.
                    unsafe {
                        let source = upload.data.raw;
                        let device = &self.device.raw;
                        device.cmd_copy_buffer(commands, source, buffer.raw, &[region]);
                    }
                }
            }
        }
        if has_buffers {
            let barrier = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(
                    vk::AccessFlags::VERTEX_ATTRIBUTE_READ | vk::AccessFlags::INDEX_READ,
                );
            // SAFETY: the command buffer is recording outside of a render pass.
            unsafe {
                self.device.raw.cmd_pipeline_barrier(
                    commands,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::VERTEX_INPUT,
                    vk::DependencyFlags::empty(),
                    &[barrier],
                    &[],
                    &[],
                );
            }
        }
        self.recorded.append(&mut self.waiting);
    }

    fn record_image(
        &self,
        commands: vk::CommandBuffer,
        data: vk::Buffer,
        image: &Image,
        sizes: &[[u32; 2]],
        generated: &[[u32; 2]],
    ) {
        let count = (sizes.len() + generated.len()) as u32;
        let layers = |level: u32| {
            vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .mip_level(level)
                .layer_count(1)
        };
        let mut offset = 0;
        let regions: Vec<_> = (0..)
            .zip(sizes)
            .map(|(level, [width, height])| {
                let region = vk::BufferImageCopy::default()
                    .buffer_offset(offset)
                    .image_subresource(layers(level))
                    .image_extent(vk::Extent3D {
                        width: *width,
                        height: *height,
                        depth: 1,
                    });
                offset += u64::from(*width) * u64::from(*height) * 4;
                region
            })
            .collect();
        let target = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let source = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
        let shader = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        let change = |levels, from, to| self.record_barrier(commands, image, levels, from, to);

        change((0, count), vk::ImageLayout::UNDEFINED, target);
        // SAFETY: the command buffer is recording outside of a render pass. The buffer holds
        // all pixels of these levels, and both live until the GPU has finished the frame.
        unsafe {
            let device = &self.device.raw;
            device.cmd_copy_buffer_to_image(commands, data, image.raw, target, &regions);
        }
        let first = sizes.len() as u32;
        let mut previous = sizes.last().copied().unwrap_or([1, 1]);
        for (level, size) in (first..).zip(generated) {
            change((level - 1, 1), target, source);
            let corner = |[width, height]: [u32; 2]| vk::Offset3D {
                x: width as i32,
                y: height as i32,
                z: 1,
            };
            let blit = vk::ImageBlit::default()
                .src_subresource(layers(level - 1))
                .src_offsets([vk::Offset3D::default(), corner(previous)])
                .dst_subresource(layers(level))
                .dst_offsets([vk::Offset3D::default(), corner(*size)]);
            // SAFETY: as above. The formats that use this support filtered copies.
            unsafe {
                self.device.raw.cmd_blit_image(
                    commands,
                    image.raw,
                    source,
                    image.raw,
                    target,
                    &[blit],
                    vk::Filter::LINEAR,
                );
            }
            change((level - 1, 1), source, shader);
            previous = *size;
        }
        if generated.is_empty() {
            change((0, count), target, shader);
        } else {
            change((count - 1, 1), target, shader);
        }
    }

    /// Changes the layout of some levels, given by the first one and their number.
    fn record_barrier(
        &self,
        commands: vk::CommandBuffer,
        image: &Image,
        (first, count): (u32, u32),
        from: vk::ImageLayout,
        to: vk::ImageLayout,
    ) {
        let use_of = |layout| match layout {
            vk::ImageLayout::TRANSFER_DST_OPTIMAL => (
                vk::AccessFlags::TRANSFER_WRITE,
                vk::PipelineStageFlags::TRANSFER,
            ),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
                vk::AccessFlags::TRANSFER_READ,
                vk::PipelineStageFlags::TRANSFER,
            ),
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => (
                vk::AccessFlags::SHADER_READ,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
            ),
            _ => (
                vk::AccessFlags::empty(),
                vk::PipelineStageFlags::TOP_OF_PIPE,
            ),
        };
        let ((old_access, old_stage), (new_access, new_stage)) = (use_of(from), use_of(to));
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(first)
            .level_count(count)
            .layer_count(1);
        let barrier = vk::ImageMemoryBarrier::default()
            .image(image.raw)
            .subresource_range(range)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .old_layout(from)
            .new_layout(to)
            .src_access_mask(old_access)
            .dst_access_mask(new_access);
        // SAFETY: the command buffer is recording outside of a render pass, and the image
        // has these levels.
        unsafe {
            self.device.raw.cmd_pipeline_barrier(
                commands,
                old_stage,
                new_stage,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_images_end_with_one_pixel() {
        assert_eq!(smaller_sizes([8, 3]), [[4, 1], [2, 1], [1, 1]]);
        assert!(smaller_sizes([1, 1]).is_empty());
    }
}
