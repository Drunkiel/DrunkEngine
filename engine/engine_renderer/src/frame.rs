use std::rc::Rc;

use ash::vk;

use crate::{RendererError, device::Device, error::VkResultExt};

/// Command buffer and synchronisation objects reused by every frame.
pub(crate) struct FrameResources {
    pub command_pool: vk::CommandPool,
    pub command_buffer: vk::CommandBuffer,
    pub image_available: vk::Semaphore,
    /// Signalled when the GPU has finished the last submitted frame.
    pub finished: vk::Fence,
    device: Rc<Device>,
}

impl FrameResources {
    pub fn new(device: Rc<Device>) -> Result<Self, RendererError> {
        // Start with null handles so that `Drop` cleans up if a step fails.
        // Destroying a null handle is a no-op.
        let mut frame = Self {
            command_pool: vk::CommandPool::null(),
            command_buffer: vk::CommandBuffer::null(),
            image_available: vk::Semaphore::null(),
            finished: vk::Fence::null(),
            device,
        };
        let device = &frame.device.raw;

        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(frame.device.queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        // SAFETY: the queue family belongs to this device.
        frame.command_pool = unsafe { device.create_command_pool(&pool_info, None) }
            .context("create a command pool")?;

        let buffer_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(frame.command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: the pool was just created; exactly one buffer is returned.
        frame.command_buffer = unsafe { device.allocate_command_buffers(&buffer_info) }
            .context("allocate a command buffer")?[0];

        // SAFETY: no preconditions beyond a valid device.
        frame.image_available =
            unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }
                .context("create a semaphore")?;

        // Signalled from the start, because the first frame has nothing to wait for.
        let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        // SAFETY: as above.
        frame.finished =
            unsafe { device.create_fence(&fence_info, None) }.context("create a fence")?;
        Ok(frame)
    }

    /// Blocks until the GPU has finished the last submitted frame.
    pub fn wait(&self) -> Result<(), RendererError> {
        // SAFETY: the fence belongs to this device.
        unsafe {
            self.device
                .raw
                .wait_for_fences(&[self.finished], true, u64::MAX)
        }
        .context("wait for the previous frame")
    }
}

impl Drop for FrameResources {
    fn drop(&mut self) {
        // SAFETY: the renderer waits for the GPU before dropping its resources.
        // Destroying the pool also frees the command buffer.
        unsafe {
            self.device.raw.destroy_fence(self.finished, None);
            self.device
                .raw
                .destroy_semaphore(self.image_available, None);
            self.device
                .raw
                .destroy_command_pool(self.command_pool, None);
        }
    }
}
