//! Finds the object under a point of a view.

use glam::{Mat4, Vec2, Vec3};

use crate::{ObjectId, Scene, components::MeshRenderer};

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    /// The ray through a point of a view. `position` goes from (0, 0) in the top
    /// left corner to (1, 1) in the bottom right corner.
    pub fn through_view(view: Mat4, projection: Mat4, position: Vec2) -> Self {
        let inverse = (projection * view).inverse();
        let (x, y) = (position.x * 2.0 - 1.0, 1.0 - position.y * 2.0);
        let near = inverse.project_point3(Vec3::new(x, y, 0.0));
        let far = inverse.project_point3(Vec3::new(x, y, 1.0));
        Self {
            origin: near,
            direction: (far - near).normalize_or(Vec3::Z),
        }
    }

    pub fn at(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    /// Distance to the plane through `point`, if it lies ahead.
    pub fn hit_plane(&self, point: Vec3, normal: Vec3) -> Option<f32> {
        let slope = self.direction.dot(normal);
        if slope.abs() < 1e-6 {
            return None;
        }
        let distance = (point - self.origin).dot(normal) / slope;
        (distance >= 0.0).then_some(distance)
    }

    /// Distance to the front or back of a triangle (Möller–Trumbore).
    fn hit_triangle(&self, [a, b, c]: [Vec3; 3]) -> Option<f32> {
        let (ab, ac) = (b - a, c - a);
        let p = self.direction.cross(ac);
        let determinant = ab.dot(p);
        if determinant.abs() < 1e-12 {
            return None;
        }
        let to_origin = self.origin - a;
        let u = to_origin.dot(p) / determinant;
        let q = to_origin.cross(ab);
        let v = self.direction.dot(q) / determinant;
        if u < 0.0 || v < 0.0 || u + v > 1.0 {
            return None;
        }
        let distance = ac.dot(q) / determinant;
        (distance >= 0.0).then_some(distance)
    }
}

/// The closest visible object that the ray hits.
pub fn pick(scene: &Scene, ray: Ray) -> Option<ObjectId> {
    let world = scene.world();
    let mut closest: Option<(f32, ObjectId)> = None;
    scene.visit_active(|entity, matrix| {
        let Some(renderer) = world.get::<MeshRenderer>(entity) else {
            return;
        };
        for triangle in renderer.mesh.data().triangles() {
            let triangle = triangle.map(|corner| matrix.transform_point3(corner));
            if let Some(distance) = ray.hit_triangle(triangle)
                && closest.is_none_or(|(other, _)| distance < other)
                && let Some(id) = scene.id_of(entity)
            {
                closest = Some((distance, id));
            }
        }
    });
    closest.map(|(_, id)| id)
}
