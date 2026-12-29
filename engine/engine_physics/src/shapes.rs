//! Turns colliders into shapes of Rapier.

use std::collections::HashMap;

use engine_scene::{
    glam::Vec3,
    mesh::PrimitiveMesh,
    physics::{Collider, ColliderShape},
};
use rapier3d::{geometry::SharedShape, math::Pose};

/// Rapier cannot work with shapes without a size.
const MIN_SIZE: f32 = 1e-4;

/// Meshes without a volume get one behind their surface, so that fast objects do
/// not pass through them.
const FLAT_MESH_THICKNESS: f32 = 0.1;

/// Shapes that take time to build are shared between objects.
#[derive(Default)]
pub struct ShapeCache(HashMap<(PrimitiveMesh, [u32; 3]), (SharedShape, Pose)>);

impl ShapeCache {
    /// The shape of a collider and where it is relative to the object.
    pub fn shape(&mut self, collider: &Collider) -> (SharedShape, Pose) {
        let shape = match collider.shape {
            ColliderShape::Box { half_size } => {
                let half = half_size.max(Vec3::splat(MIN_SIZE));
                SharedShape::cuboid(half.x, half.y, half.z)
            }
            ColliderShape::Sphere { radius } => SharedShape::ball(radius.max(MIN_SIZE)),
            ColliderShape::Capsule {
                axis,
                half_length,
                radius,
            } => {
                let end = axis * half_length;
                SharedShape::capsule(-end, end, radius.max(MIN_SIZE))
            }
            ColliderShape::Mesh { mesh, scale } => return self.mesh(mesh, scale),
        };
        (shape, Pose::from_translation(collider.center))
    }

    fn mesh(&mut self, mesh: PrimitiveMesh, scale: Vec3) -> (SharedShape, Pose) {
        let key = (mesh, scale.to_array().map(f32::to_bits));
        self.0
            .entry(key)
            .or_insert_with(|| mesh_shape(mesh, scale))
            .clone()
    }
}

/// Simple shapes are much faster than triangles, so they are used where they are
/// exactly the same.
fn mesh_shape(mesh: PrimitiveMesh, scale: Vec3) -> (SharedShape, Pose) {
    let size = scale.abs().max(Vec3::splat(MIN_SIZE));
    let is_round = (size.x - size.z).abs() < 1e-4 * size.x;
    let is_uniform = is_round && (size.x - size.y).abs() < 1e-4 * size.x;
    let half = FLAT_MESH_THICKNESS * 0.5;
    let shape = match mesh {
        PrimitiveMesh::Cube => SharedShape::cuboid(size.x * 0.5, size.y * 0.5, size.z * 0.5),
        PrimitiveMesh::Sphere if is_uniform => SharedShape::ball(size.x * 0.5),
        PrimitiveMesh::Capsule if is_uniform => SharedShape::capsule_y(size.y * 0.5, size.x * 0.5),
        PrimitiveMesh::Cylinder if is_round => SharedShape::cylinder(size.y, size.x * 0.5),
        PrimitiveMesh::Plane => {
            let pose = Pose::from_translation(Vec3::NEG_Y * half * scale.y.signum());
            return (SharedShape::cuboid(size.x * 5.0, half, size.z * 5.0), pose);
        }
        PrimitiveMesh::Quad => {
            let pose = Pose::from_translation(Vec3::Z * half * scale.z.signum());
            return (SharedShape::cuboid(size.x * 0.5, size.y * 0.5, half), pose);
        }
        PrimitiveMesh::Sphere | PrimitiveMesh::Capsule | PrimitiveMesh::Cylinder => {
            let vertices = &mesh.data().vertices;
            let points: Vec<_> = vertices.iter().map(|v| v.position * scale).collect();
            SharedShape::convex_hull(&points).unwrap_or_else(|| {
                // Only when the object is almost flat.
                let (min, max) = mesh.data().bounds();
                let half = (max - min) * 0.5 * size;
                SharedShape::cuboid(half.x, half.y, half.z)
            })
        }
    };
    (shape, Pose::identity())
}
