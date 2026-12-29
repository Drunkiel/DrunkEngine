//! Built-in meshes.

use std::{f32::consts::PI, sync::LazyLock};

use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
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

    pub fn data(self) -> &'static MeshData {
        static MESHES: LazyLock<[MeshData; 6]> = LazyLock::new(|| {
            [
                cube(),
                capsule(0.0),
                capsule(0.5),
                cylinder(),
                quad(
                    vec3(0.0, 1.0, 0.0),
                    vec3(5.0, 0.0, 0.0),
                    vec3(0.0, 0.0, 5.0),
                ),
                quad(
                    vec3(0.0, 0.0, -1.0),
                    vec3(0.5, 0.0, 0.0),
                    vec3(0.0, 0.5, 0.0),
                ),
            ]
        });
        // The variants are numbered in the order of `ALL` and `MESHES`.
        &MESHES[self as usize]
    }

    /// The corners of a box around the mesh of an object.
    pub fn bounding_box(self, transform: Mat4) -> [Vec3; 8] {
        let (min, max) = self.data().bounds();
        std::array::from_fn(|i| {
            let side = |bit: usize| if i & bit == 0 { 0.0 } else { 1.0 };
            let corner = min + (max - min) * vec3(side(1), side(2), side(4));
            transform.transform_point3(corner)
        })
    }

    /// The center and radius of a sphere around the mesh of an object.
    pub fn bounding_sphere(self, transform: Mat4) -> (Vec3, f32) {
        // All meshes are centered.
        let extent = match self {
            Self::Cube => vec3(0.5, 0.5, 0.5),
            Self::Sphere => vec3(0.5, 0.0, 0.0),
            Self::Capsule => vec3(0.0, 1.0, 0.0),
            Self::Cylinder => vec3(0.5, 1.0, 0.0),
            Self::Plane => vec3(5.0, 0.0, 5.0),
            Self::Quad => vec3(0.5, 0.5, 0.0),
        };
        let scale = [transform.x_axis, transform.y_axis, transform.z_axis]
            .map(|axis| axis.truncate().length_squared())
            .into_iter()
            .fold(0.0, f32::max)
            .sqrt();
        (transform.w_axis.truncate(), extent.length() * scale)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
}

/// Triangles. `(b - a) × (c - a)` points outwards for every triangle `a b c`.
#[derive(Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    /// Smallest box around the mesh, as its lowest and highest corner.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.vertices.iter().fold(
            (Vec3::INFINITY, Vec3::NEG_INFINITY),
            |(min, max), vertex| (min.min(vertex.position), max.max(vertex.position)),
        )
    }

    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> {
        self.indices
            .as_chunks()
            .0
            .iter()
            .map(|triangle: &[u32; 3]| triangle.map(|i| self.vertices[i as usize].position))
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

/// `right` and `up` are half the size of the face.
fn add_face(mesh: &mut MeshData, center: Vec3, normal: Vec3, right: Vec3, up: Vec3) {
    mesh.add_grid(1, 1, |u, v| Vertex {
        position: center + right * (u * 2.0 - 1.0) + up * (v * 2.0 - 1.0),
        normal,
    });
}

fn cube() -> MeshData {
    let mut mesh = MeshData::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for normal in [axis, -axis] {
            // Any two vectors along the face will do.
            let right = vec3(axis.y, axis.z, axis.x) * 0.5;
            let up = vec3(axis.z, axis.x, axis.y) * 0.5;
            add_face(&mut mesh, normal * 0.5, normal, right, up);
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
    let point = |u: f32, latitude: f32, offset: f32| {
        let normal = around(u) * latitude.cos() + Vec3::Y * latitude.sin();
        Vertex {
            position: normal * 0.5 + Vec3::Y * offset,
            normal,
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
    });
    for normal in [Vec3::Y, Vec3::NEG_Y] {
        mesh.add_grid(SEGMENTS, 1, |u, v| Vertex {
            position: around(u) * 0.5 * v + normal,
            normal,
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
            let (center, radius) = mesh.bounding_sphere(transform);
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
