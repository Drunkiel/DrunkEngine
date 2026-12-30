//! Meshes: triangles with everything that is needed to draw them, and those of the engine.

use std::{
    f32::consts::PI,
    ops::Range,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, vec2, vec3};

/// The asset that contains the meshes of the engine.
pub const BUILTIN_MESHES: crate::AssetId = 3;

/// The meshes of the engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PrimitiveMesh {
    /// One meter wide.
    #[default]
    Cube,
    /// One meter in diameter.
    Sphere,
    /// Two meters high, one meter in diameter.
    Capsule,
    /// Two meters high, one meter in diameter.
    Cylinder,
    /// Ten by ten meters, facing up.
    Plane,
    /// One by one meter, facing backwards.
    Quad,
}

impl PrimitiveMesh {
    pub const ALL: [Self; 6] = [
        Self::Cube,
        Self::Sphere,
        Self::Capsule,
        Self::Cylinder,
        Self::Plane,
        Self::Quad,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cube => "Cube",
            Self::Sphere => "Sphere",
            Self::Capsule => "Capsule",
            Self::Cylinder => "Cylinder",
            Self::Plane => "Plane",
            Self::Quad => "Quad",
        }
    }

    /// Its number within [`BUILTIN_MESHES`].
    pub fn id(self) -> u32 {
        self as u32
    }

    pub fn from_id(id: u32) -> Option<Self> {
        Self::ALL.get(id as usize).copied()
    }

    pub fn asset(self) -> &'static Arc<MeshAsset> {
        static MESHES: LazyLock<[Arc<MeshAsset>; 6]> = LazyLock::new(|| {
            PrimitiveMesh::ALL.map(|mesh| Arc::new(MeshAsset::new(mesh.name().into(), mesh.make())))
        });
        &MESHES[self as usize]
    }

    pub fn data(self) -> &'static MeshData {
        &self.asset().data
    }

    fn make(self) -> MeshData {
        let mut mesh = match self {
            Self::Cube => cube(),
            Self::Sphere => capsule(0.0),
            Self::Capsule => capsule(0.5),
            Self::Cylinder => cylinder(),
            Self::Plane => quad(Vec3::Y, vec3(5.0, 0.0, 0.0), vec3(0.0, 0.0, 5.0)),
            Self::Quad => quad(Vec3::NEG_Z, vec3(0.5, 0.0, 0.0), vec3(0.0, 0.5, 0.0)),
        };
        let end = mesh.indices.len() as u32;
        mesh.sub_meshes.push(0..end);
        mesh.update_bounds();
        mesh
    }
}

/// A mesh with a name. It never changes: when its file does, the library makes a new one.
#[derive(Debug)]
pub struct MeshAsset {
    /// Different for every mesh that was ever made. For caches.
    pub version: u64,
    pub name: String,
    pub data: MeshData,
}

impl MeshAsset {
    pub fn new(name: String, data: MeshData) -> Self {
        static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);
        Self {
            version: NEXT_VERSION.fetch_add(1, Ordering::Relaxed),
            name,
            data,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    /// From (0, 0) at the top left of an image to (1, 1).
    pub uv: Vec2,
}

/// The bones that move a vertex.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SkinVertex {
    /// Positions in [`MeshSkin::bind_poses`].
    pub bones: [u16; 4],
    /// Add up to 1.
    pub weights: [f32; 4],
}

/// Connects a mesh with bones.
#[derive(Clone, Debug, Default)]
pub struct MeshSkin {
    /// One for each vertex of the mesh.
    pub vertices: Vec<SkinVertex>,
    /// For each bone, from the space of the mesh to that of the bone.
    pub bind_poses: Vec<Mat4>,
    /// For each bone, a sphere around the vertices that it moves, in its own space.
    /// `None` if it moves none.
    pub bone_spheres: Vec<Option<Sphere>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sphere {
    pub center: Vec3,
    pub radius: f32,
}

impl Sphere {
    /// A sphere that contains this one after moving it with a matrix.
    pub fn transformed(self, transform: Mat4) -> Self {
        let scale = [transform.x_axis, transform.y_axis, transform.z_axis]
            .map(|axis| axis.truncate().length_squared())
            .into_iter()
            .fold(0.0, f32::max)
            .sqrt();
        Self {
            center: transform.transform_point3(self.center),
            radius: self.radius * scale,
        }
    }

    /// A sphere around the center of a box that contains all points.
    fn around(points: impl Iterator<Item = Vec3> + Clone) -> Option<Self> {
        let (min, max) = bounds_of(points.clone())?;
        let center = (min + max) * 0.5;
        let radius = points.map(|point| point.distance_squared(center));
        Some(Self {
            center,
            radius: radius.fold(0.0, f32::max).sqrt(),
        })
    }
}

fn bounds_of(points: impl Iterator<Item = Vec3>) -> Option<(Vec3, Vec3)> {
    points.fold(None, |bounds, point| {
        let (min, max) = bounds.unwrap_or((point, point));
        Some((min.min(point), max.max(point)))
    })
}

/// Triangles. `(b - a) × (c - a)` points outwards for every triangle `a b c`.
#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Parts of `indices` that can have different materials. Together they are all of it.
    pub sub_meshes: Vec<Range<u32>>,
    pub skin: Option<MeshSkin>,
    bounds: (Vec3, Vec3),
    sphere: Sphere,
}

impl MeshData {
    pub fn new(
        vertices: Vec<Vertex>,
        indices: Vec<u32>,
        sub_meshes: Vec<Range<u32>>,
        skin: Option<MeshSkin>,
    ) -> Self {
        let mut mesh = Self {
            vertices,
            indices,
            sub_meshes,
            skin,
            ..Self::default()
        };
        mesh.update_bounds();
        mesh
    }

    /// Smallest box around the mesh, as its lowest and highest corner.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.bounds
    }

    /// A sphere around the mesh, without movements of bones.
    pub fn sphere(&self) -> Sphere {
        self.sphere
    }

    /// The corners of a box around the mesh of an object.
    pub fn bounding_box(&self, transform: Mat4) -> [Vec3; 8] {
        let (min, max) = self.bounds;
        std::array::from_fn(|i| {
            let side = |bit: usize| if i & bit == 0 { 0.0 } else { 1.0 };
            let corner = min + (max - min) * vec3(side(1), side(2), side(4));
            transform.transform_point3(corner)
        })
    }

    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> {
        self.triangle_indices()
            .map(|triangle| triangle.map(|i| self.vertices[i as usize].position))
    }

    pub fn triangle_indices(&self) -> impl Iterator<Item = [u32; 3]> {
        self.indices.as_chunks().0.iter().copied()
    }

    fn update_bounds(&mut self) {
        let points = self.vertices.iter().map(|vertex| vertex.position);
        self.bounds = bounds_of(points.clone()).unwrap_or_default();
        self.sphere = Sphere::around(points).unwrap_or_default();
        let Some(skin) = &mut self.skin else {
            return;
        };
        let mut points = vec![Vec::new(); skin.bind_poses.len()];
        for (vertex, skin_vertex) in self.vertices.iter().zip(&skin.vertices) {
            for (bone, weight) in skin_vertex.bones.into_iter().zip(skin_vertex.weights) {
                if weight > 0.0
                    && let Some(points) = points.get_mut(usize::from(bone))
                {
                    let pose = skin.bind_poses[usize::from(bone)];
                    points.push(pose.transform_point3(vertex.position));
                }
            }
        }
        skin.bone_spheres = points
            .iter()
            .map(|points| Sphere::around(points.iter().copied()))
            .collect();
    }

    /// Adds a grid of `columns` by `rows` quads.
    fn add_grid(&mut self, columns: u32, rows: u32, vertex: impl Fn(f32, f32) -> Vertex) {
        let first = self.vertices.len() as u32;
        for row in 0..=rows {
            for column in 0..=columns {
                self.vertices.push(vertex(
                    column as f32 / columns as f32,
                    row as f32 / rows as f32,
                ));
            }
        }
        for row in 0..rows {
            for column in 0..columns {
                let a = first + row * (columns + 1) + column;
                let b = a + columns + 1;
                self.add_triangle(a, a + 1, b);
                self.add_triangle(a + 1, b + 1, b);
            }
        }
    }

    /// Orders the corners so that the front faces along the normals.
    fn add_triangle(&mut self, a: u32, b: u32, c: u32) {
        let [va, vb, vc] = [a, b, c].map(|i| self.vertices[i as usize]);
        let face = (vb.position - va.position).cross(vc.position - va.position);
        // Triangles at the poles of a sphere have no area.
        if face.length_squared() < 1e-12 {
            return;
        }
        let outwards = va.normal + vb.normal + vc.normal;
        if face.dot(outwards) >= 0.0 {
            self.indices.extend([a, b, c]);
        } else {
            self.indices.extend([a, c, b]);
        }
    }
}

fn quad(normal: Vec3, right: Vec3, up: Vec3) -> MeshData {
    let mut mesh = MeshData::default();
    add_face(&mut mesh, Vec3::ZERO, normal, right, up);
    mesh
}

/// `right` and `up` are half the size of the face, as seen from the front.
fn add_face(mesh: &mut MeshData, center: Vec3, normal: Vec3, right: Vec3, up: Vec3) {
    mesh.add_grid(1, 1, |u, v| Vertex {
        position: center + right * (u * 2.0 - 1.0) + up * (v * 2.0 - 1.0),
        normal,
        uv: vec2(u, 1.0 - v),
    });
}

fn cube() -> MeshData {
    let mut mesh = MeshData::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        let up = if axis == Vec3::Y { Vec3::Z } else { Vec3::Y };
        for normal in [axis, -axis] {
            let right = normal.cross(up);
            add_face(&mut mesh, normal * 0.5, normal, right * 0.5, up * 0.5);
        }
    }
    mesh
}

/// Two half spheres, moved apart by `offset` in each direction, and the side
/// between them. Without an offset this is a sphere.
fn capsule(offset: f32) -> MeshData {
    const SEGMENTS: u32 = 48;
    const RINGS: u32 = 24;
    let mut mesh = MeshData::default();
    // The length of a line from the center to a pole along the surface.
    let length = PI * 0.25 + offset;
    let point = |u: f32, latitude: f32, offset: f32| {
        let normal = around(u) * latitude.cos() + Vec3::Y * latitude.sin();
        Vertex {
            position: normal * 0.5 + Vec3::Y * offset,
            normal,
            uv: vec2(u, 0.5 - (latitude * 0.5 + offset) / length * 0.5),
        }
    };
    mesh.add_grid(SEGMENTS, RINGS / 2, |u, v| point(u, v * PI / 2.0, offset));
    mesh.add_grid(SEGMENTS, RINGS / 2, |u, v| point(u, -v * PI / 2.0, -offset));
    if offset > 0.0 {
        mesh.add_grid(SEGMENTS, 1, |u, v| point(u, 0.0, offset * (v * 2.0 - 1.0)));
    }
    mesh
}

fn cylinder() -> MeshData {
    const SEGMENTS: u32 = 48;
    let mut mesh = MeshData::default();
    mesh.add_grid(SEGMENTS, 1, |u, v| Vertex {
        position: around(u) * 0.5 + Vec3::Y * (v * 2.0 - 1.0),
        normal: around(u),
        uv: vec2(u, 1.0 - v),
    });
    for normal in [Vec3::Y, Vec3::NEG_Y] {
        mesh.add_grid(SEGMENTS, 1, |u, v| {
            let point = around(u) * 0.5 * v;
            Vertex {
                position: point + normal,
                normal,
                uv: vec2(0.5 + point.x, 0.5 - point.z * normal.y),
            }
        });
    }
    mesh
}

/// Point on a circle around the Y axis; `turn` is from 0 to 1.
fn around(turn: f32) -> Vec3 {
    let (sin, cos) = (turn * 2.0 * PI).sin_cos();
    vec3(cos, 0.0, sin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounding_spheres_contain_the_meshes() {
        let transform = Mat4::from_scale_rotation_translation(
            vec3(1.0, 3.0, 0.5),
            glam::Quat::from_rotation_x(0.7),
            vec3(4.0, 5.0, 6.0),
        );
        for mesh in PrimitiveMesh::ALL {
            let Sphere { center, radius } = mesh.data().sphere().transformed(transform);
            for vertex in &mesh.data().vertices {
                let point = transform.transform_point3(vertex.position);
                assert!(point.distance(center) <= radius + 1e-4, "{mesh:?}");
            }
        }
    }

    #[test]
    fn sizes_are_as_documented() {
        let half = |mesh: PrimitiveMesh| {
            let (min, max) = mesh.data().bounds();
            assert!((min + max).length() < 1e-4, "{mesh:?} is not centered");
            max
        };
        let sizes = [
            vec3(0.5, 0.5, 0.5),
            vec3(0.5, 0.5, 0.5),
            vec3(0.5, 1.0, 0.5),
            vec3(0.5, 1.0, 0.5),
            vec3(5.0, 0.0, 5.0),
            vec3(0.5, 0.5, 0.0),
        ];
        for (mesh, size) in PrimitiveMesh::ALL.into_iter().zip(sizes) {
            assert!(half(mesh).abs_diff_eq(size, 1e-3), "{mesh:?}");
        }
    }

    #[test]
    fn closed_meshes_face_outwards() {
        for mesh in &PrimitiveMesh::ALL[..4] {
            for [a, b, c] in mesh.data().triangles() {
                let normal = (b - a).cross(c - a);
                assert!(normal.dot(a + b + c) > 0.0, "{mesh:?}");
            }
        }
    }
}
