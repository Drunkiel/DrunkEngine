//! Turns what a file contains into meshes that can be drawn.

use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3};

use super::{ModelNormals, ModelSettings};
use crate::mesh::{MeshData, MeshSkin, SkinVertex, Vertex};

/// A mesh as in a file, in the coordinates of the engine.
#[derive(Default)]
pub struct RawMesh {
    pub positions: Vec<Vec3>,
    /// Empty if the file has none.
    pub normals: Vec<Vec3>,
    /// Empty if the file has none.
    pub uvs: Vec<Vec2>,
    /// Empty without bones.
    pub skin: Vec<SkinVertex>,
    pub bind_poses: Vec<Mat4>,
    /// Triangles for each part of the mesh.
    pub parts: Vec<Vec<u32>>,
}

impl RawMesh {
    pub fn build(self, scale: f32, settings: &ModelSettings) -> MeshData {
        let count = self.positions.len();
        let has_normals = self.normals.len() == count;
        let normals = if has_normals && settings.normals == ModelNormals::Import {
            None
        } else {
            Some(self.calculate_normals(settings.smoothing_angle))
        };
        let has_skin = self.skin.len() == count && !self.bind_poses.is_empty();

        // Vertices that are the same in every way are stored once.
        let mut known: HashMap<[u8; size_of::<Vertex>() + size_of::<SkinVertex>()], u32> =
            HashMap::new();
        let mut vertices = Vec::new();
        let mut skin = Vec::new();
        let mut indices = Vec::new();
        let mut sub_meshes = Vec::new();
        let mut corner = 0;
        for part in &self.parts {
            let start = indices.len() as u32;
            for index in part.as_chunks::<3>().0.iter().flatten() {
                let at = *index as usize;
                let normal = match &normals {
                    Some(normals) => normals[corner],
                    None => self.normals[at].normalize_or(Vec3::Y),
                };
                corner += 1;
                let vertex = Vertex {
                    position: self.positions[at] * scale,
                    normal,
                    uv: self.uvs.get(at).copied().unwrap_or_default(),
                };
                let skin_vertex = if has_skin {
                    self.skin[at]
                } else {
                    SkinVertex::default()
                };
                let mut key = [0; size_of::<Vertex>() + size_of::<SkinVertex>()];
                key[..size_of::<Vertex>()].copy_from_slice(bytemuck::bytes_of(&vertex));
                key[size_of::<Vertex>()..].copy_from_slice(bytemuck::bytes_of(&skin_vertex));
                let index = *known.entry(key).or_insert_with(|| {
                    vertices.push(vertex);
                    skin.push(skin_vertex);
                    vertices.len() as u32 - 1
                });
                indices.push(index);
            }
            sub_meshes.push(start..indices.len() as u32);
        }
        let skin = has_skin.then(|| MeshSkin {
            vertices: skin,
            bind_poses: self
                .bind_poses
                .iter()
                .map(|pose| scaled(*pose, scale))
                .collect(),
            bone_spheres: Vec::new(),
        });
        MeshData::new(vertices, indices, sub_meshes, skin)
    }

    /// A normal for every corner of every triangle. Triangles that share a point are
    /// smooth if the angle between them is not too large.
    fn calculate_normals(&self, angle: f32) -> Vec<Vec3> {
        let limit = angle.clamp(0.0, 180.0).to_radians().cos() - 1e-4;
        let triangles = || self.parts.iter().flat_map(|part| part.as_chunks::<3>().0);
        // The length is twice the area, so that large triangles count more.
        let faces: Vec<Vec3> = triangles()
            .map(|triangle| {
                let [a, b, c] = triangle.map(|i| self.positions[i as usize]);
                (b - a).cross(c - a)
            })
            .collect();
        let units: Vec<Vec3> = faces.iter().map(|f| f.normalize_or_zero()).collect();
        let key = |index: u32| {
            // Adding zero turns -0 into 0.
            let position = self.positions[index as usize] + Vec3::ZERO;
            position.to_array().map(f32::to_bits)
        };
        let mut around: HashMap<[u32; 3], Vec<(u32, u8)>> = HashMap::new();
        for (face, triangle) in triangles().enumerate() {
            for (corner, index) in (0..).zip(triangle) {
                let faces = around.entry(key(*index)).or_default();
                faces.push((face as u32, corner));
            }
        }
        // The angle at a corner counts too, so that it does not matter how a face with
        // more corners was divided.
        let angle_at = |triangle: &[u32; 3], corner: usize| {
            let point = |i: usize| self.positions[triangle[(corner + i) % 3] as usize];
            let (to_b, to_c) = (point(1) - point(0), point(2) - point(0));
            to_b.angle_between(to_c)
        };
        let weighted: Vec<[Vec3; 3]> = triangles()
            .zip(&faces)
            .map(|(triangle, face)| {
                std::array::from_fn(|corner| {
                    let angle = angle_at(triangle, corner);
                    if angle.is_finite() {
                        *face * angle
                    } else {
                        Vec3::ZERO
                    }
                })
            })
            .collect();
        let mut normals = Vec::with_capacity(faces.len() * 3);
        for (face, triangle) in triangles().enumerate() {
            for index in triangle {
                let sum: Vec3 = around[&key(*index)]
                    .iter()
                    .map(|(other, corner)| (*other as usize, usize::from(*corner)))
                    .filter(|(other, _)| units[face].dot(units[*other]) >= limit)
                    .map(|(other, corner)| weighted[other][corner])
                    .sum();
                normals.push(sum.normalize_or(units[face]).normalize_or(Vec3::Y));
            }
        }
        normals
    }
}

/// The bind pose for a mesh and bones whose lengths were multiplied.
fn scaled(mut pose: Mat4, scale: f32) -> Mat4 {
    pose.w_axis.x *= scale;
    pose.w_axis.y *= scale;
    pose.w_axis.z *= scale;
    pose
}

/// Keeps the four bones with the largest weights.
pub fn strongest_bones(weights: impl Iterator<Item = (u16, f32)>) -> SkinVertex {
    let mut weights: Vec<_> = weights.filter(|(_, weight)| *weight > 0.0).collect();
    weights.sort_by(|a, b| b.1.total_cmp(&a.1));
    weights.truncate(4);
    let sum: f32 = weights.iter().map(|(_, weight)| weight).sum();
    let mut result = SkinVertex::default();
    if weights.is_empty() {
        // Follows the first bone, because every vertex needs one.
        result.weights[0] = 1.0;
    }
    for (index, (bone, weight)) in weights.into_iter().enumerate() {
        result.bones[index] = bone;
        result.weights[index] = weight / sum;
    }
    result
}
