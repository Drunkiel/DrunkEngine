//! Meshes in the memory of the GPU.

use std::{collections::HashMap, rc::Rc, sync::Arc};

use ash::vk;
use engine_scene::mesh::MeshAsset;

use crate::{
    RendererError, device::Device, memory::DeviceBuffer, textures::MAX_UNUSED_FRAMES,
    uploads::Uploads,
};

/// Meshes share buffers of this size, because the number of allocations is limited. Larger
/// meshes have one of their own.
const PAGE_SIZE: vk::DeviceSize = 16 << 20;

const USAGE: vk::BufferUsageFlags = vk::BufferUsageFlags::from_raw(
    vk::BufferUsageFlags::VERTEX_BUFFER.as_raw()
        | vk::BufferUsageFlags::INDEX_BUFFER.as_raw()
        | vk::BufferUsageFlags::TRANSFER_DST.as_raw(),
);

/// Where a mesh is. Its buffer exists for as long as one of its meshes does.
pub(crate) struct GpuMesh {
    pub buffer: Rc<DeviceBuffer>,
    pub vertices: vk::DeviceSize,
    pub indices: vk::DeviceSize,
    /// The bones of the vertices.
    pub skin: Option<vk::DeviceSize>,
    last_used: u64,
}

/// Loads meshes when they are first drawn.
pub(crate) struct Meshes {
    meshes: HashMap<u64, GpuMesh>,
    /// The buffer that new meshes are added to, and how much of it is full.
    page: Option<(Rc<DeviceBuffer>, vk::DeviceSize)>,
    frame: u64,
    device: Rc<Device>,
}

impl Meshes {
    pub fn new(device: Rc<Device>) -> Self {
        Self {
            meshes: HashMap::new(),
            page: None,
            frame: 0,
            device,
        }
    }

    /// Call before a frame, when the GPU has finished the last one.
    pub fn begin(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.meshes
            .retain(|_, mesh| frame - mesh.last_used <= MAX_UNUSED_FRAMES);
    }

    pub fn load(
        &mut self,
        mesh: &Arc<MeshAsset>,
        uploads: &mut Uploads,
    ) -> Result<(), RendererError> {
        if let Some(known) = self.meshes.get_mut(&mesh.version) {
            known.last_used = self.frame;
            return Ok(());
        }
        let data = &mesh.data;
        let vertices: &[u8] = bytemuck::cast_slice(&data.vertices);
        let indices: &[u8] = bytemuck::cast_slice(&data.indices);
        let skin: &[u8] = data
            .skin
            .as_ref()
            .map_or(&[], |skin| bytemuck::cast_slice(&skin.vertices));
        let size = (vertices.len() + indices.len() + skin.len()) as vk::DeviceSize;
        let (buffer, start) = self.reserve(size)?;
        let mut offset = start;
        let mut add = |bytes: &[u8]| {
            let place = offset;
            if !bytes.is_empty() {
                uploads.buffer(buffer.clone(), place, bytes)?;
            }
            // All parts consist of values with four bytes.
            offset += bytes.len() as vk::DeviceSize;
            Ok::<_, RendererError>(place)
        };
        let gpu_mesh = GpuMesh {
            vertices: add(vertices)?,
            indices: add(indices)?,
            skin: data.skin.as_ref().map(|_| add(skin)).transpose()?,
            last_used: self.frame,
            buffer: buffer.clone(),
        };
        self.meshes.insert(mesh.version, gpu_mesh);
        Ok(())
    }

    /// A mesh that was loaded in this frame.
    pub fn get(&self, version: u64) -> Option<&GpuMesh> {
        self.meshes.get(&version)
    }

    fn reserve(
        &mut self,
        size: vk::DeviceSize,
    ) -> Result<(Rc<DeviceBuffer>, vk::DeviceSize), RendererError> {
        if let Some((page, used)) = &mut self.page
            && *used + size <= PAGE_SIZE
        {
            let start = *used;
            *used += size;
            return Ok((page.clone(), start));
        }
        let buffer = |size| {
            Ok(Rc::new(DeviceBuffer::new(
                self.device.clone(),
                USAGE,
                size,
            )?))
        };
        if size > PAGE_SIZE / 2 {
            return Ok((buffer(size)?, 0));
        }
        let page = buffer(PAGE_SIZE)?;
        self.page = Some((page.clone(), size));
        Ok((page, 0))
    }
}
