//! Turns colliders into shapes of Rapier.

use std::collections::HashMap;

use engine_scene::{
    assets::MeshReference,
    engine_assets::AssetLibrary,
    glam::Vec3,
    mesh::{BUILTIN_MESHES, PrimitiveMesh},
    physics::{Collider, ColliderShape},
};
use rapier3d::{
    geometry::{SharedShape, TriMeshFlags},
    math::Pose,
};

/// Rapier cannot work with shapes without a size.
const MIN_SIZE: f32 = 1e-4;

/// Meshes without a volume get one behind their surface, so that fast objects do
/// not pass through them.
const FLAT_MESH_THICKNESS: f32 = 0.1;

type Key = (MeshReference, bool, [u32; 3]);

/// Shapes that take time to build are shared between objects.
#[derive(Default)]
pub struct ShapeCache(HashMap<Key, (SharedShape, Pose)>);

impl ShapeCache {
    /// The shape of a collider and where it is relative to the object. `is_moving` is
    /// for objects that physics moves, whose shapes need a volume.
    pub fn shape(
        &mut self,
        collider: &Collider,
        is_moving: bool,
        assets: &AssetLibrary,
    ) -> (SharedShape, Pose) {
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
            ColliderShape::Mesh {
                mesh,
                convex,
                scale,
            } => {
                let convex = convex || is_moving;
                let key = (mesh, convex, scale.to_array().map(f32::to_bits));
                return self
                    .0
                    .entry(key)
                    .or_insert_with(|| mesh_shape(mesh, convex, scale, assets))
                    .clone();
            }
        };
        (shape, Pose::from_translation(collider.center))
    }
}

fn mesh_shape(
    mesh: MeshReference,
    convex: bool,
    scale: Vec3,
    assets: &AssetLibrary,
) -> (SharedShape, Pose) {
    if mesh.asset == BUILTIN_MESHES
        && let Some(mesh) = PrimitiveMesh::from_id(mesh.mesh)
    {
        return primitive_shape(mesh, scale);
    }
    let shape = mesh.get(assets).and_then(|mesh| {
        let data = &mesh.data;
        let vertices = data.vertices.iter().map(|v| v.position * scale);
        if convex {
            return Some(convex_shape(&vertices.collect::<Vec<_>>()));
        }
        let mut indices: Vec<[u32; 3]> = data.triangle_indices().collect();
        if scale.x * scale.y * scale.z < 0.0 {
            // A mirrored mesh is turned inside out.
            indices.iter_mut().for_each(|triangle| triangle.swap(1, 2));
        }
        // Joins triangles, so that objects do not get caught on edges inside of a surface.
        let flags = TriMeshFlags::FIX_INTERNAL_EDGES;
        SharedShape::trimesh_with_flags(vertices.collect(), indices, flags)
            .inspect_err(|error| log::error!("no collider for the mesh {}: {error}", mesh.name))
            .ok()
    });
    // Without a mesh, something that is too small to touch.
    let shape = shape.unwrap_or_else(|| SharedShape::ball(MIN_SIZE));
    (shape, Pose::identity())
}

fn convex_shape(points: &[Vec3]) -> SharedShape {
    SharedShape::convex_hull(points).unwrap_or_else(|| {
        // Only when the object is almost flat.
        let start = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let (min, max) = points
            .iter()
            .fold(start, |(min, max), p| (min.min(*p), max.max(*p)));
        let half = ((max - min) * 0.5).max(Vec3::splat(MIN_SIZE));
        SharedShape::cuboid(half.x, half.y, half.z)
    })
}

/// Simple shapes are much faster than triangles, so they are used where they are
/// exactly the same.
fn primitive_shape(mesh: PrimitiveMesh, scale: Vec3) -> (SharedShape, Pose) {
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
            convex_shape(&points)
        }
    };
    (shape, Pose::identity())
}
