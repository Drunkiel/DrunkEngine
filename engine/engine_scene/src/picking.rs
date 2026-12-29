//! Finds the object under a point of a view.

use std::cmp::Reverse;

use bevy_ecs::entity::Entity;
use glam::{Mat4, Vec2, Vec3};

use crate::{
    ObjectId, Scene,
    assets::{Assets, SortingLayers},
    components::MeshRenderer,
    sprites::{SpriteRenderer, outlines, rect_corners},
    ui::{Canvas, Image, RenderMode, Text, canvas_of, layout_canvas},
};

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

    /// Whether the ray comes close enough to a point.
    fn hits_sphere(&self, center: Vec3, radius: f32) -> bool {
        let to_center = center - self.origin;
        let along = to_center.dot(self.direction).max(0.0);
        (to_center - self.direction * along).length_squared() <= radius * radius
    }

    pub(crate) fn hit_quad(&self, [a, b, c, d]: [Vec3; 4]) -> Option<f32> {
        self.hit_triangle([a, b, c])
            .or_else(|| self.hit_triangle([a, c, d]))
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

/// How far a sprite or an element of a user interface is in front: its layer and order,
/// how close it is, and its place within its canvas.
type Priority = (usize, i32, Reverse<u32>, usize);

/// The visible object in front at a ray. As in pictures, the layers of sprites are more
/// important than their distance. `screen` is the size of the screen in pixels; canvases
/// for it are shown with one unit per pixel.
pub fn pick(scene: &Scene, ray: Ray, screen: Vec2) -> Option<ObjectId> {
    let world = scene.world();
    let layers = world.resource::<SortingLayers>();
    let assets = world.resource::<Assets>();
    let mut closest: Option<(f32, ObjectId)> = None;
    let mut flat: Vec<(Priority, f32, Entity)> = Vec::new();
    // Distances are not negative, so their bits have the same order.
    let nearness = |distance: f32| Reverse(distance.to_bits());
    scene.visit_active(|entity, matrix| {
        if let Some(renderer) = world.get::<SpriteRenderer>(entity)
            && let Some(sprite) = renderer.sprite.get(assets)
            && let Some(distance) = ray.hit_quad(rect_corners(matrix, renderer.bounds(&sprite)))
        {
            let rank = layers.rank(&renderer.sorting_layer);
            let priority = (rank, renderer.order_in_layer, nearness(distance), 0);
            flat.push((priority, distance, entity));
        }
        if let Some(canvas) = world.get::<Canvas>(entity)
            && scene.id_of(entity).and_then(|id| canvas_of(scene, id)) == scene.id_of(entity)
        {
            let rank = match canvas.render_mode {
                RenderMode::ScreenSpace => usize::MAX,
                RenderMode::WorldSpace => layers.rank(&canvas.sorting_layer),
            };
            let layout = layout_canvas(scene, entity, matrix, screen);
            for (index, element) in layout.elements.iter().enumerate() {
                let is_visible = world.get::<Image>(element.entity).is_some()
                    || world.get::<Text>(element.entity).is_some();
                if is_visible && let Some(distance) = ray.hit_quad(element.corners()) {
                    let point = ray.at(distance).extend(1.0);
                    let planes = &layout.clips[element.clip];
                    if planes.iter().all(|plane| plane.dot(point) >= 0.0) {
                        // Elements of a canvas are in front of each other in their order,
                        // even if they are turned.
                        let priority = (rank, canvas.order_in_layer, nearness(0.0), index);
                        flat.push((priority, distance, element.entity));
                    }
                }
            }
        }
        let Some(renderer) = world.get::<MeshRenderer>(entity) else {
            return;
        };
        // Most objects are somewhere else, and need no closer look.
        let (center, radius) = renderer.mesh.bounding_sphere(matrix);
        if !ray.hits_sphere(center, radius) {
            return;
        }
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
    // Sprites do not hide meshes that are in front of them.
    let limit = closest.map_or(f32::INFINITY, |(distance, _)| distance);
    flat.iter()
        .filter(|(_, distance, _)| *distance <= limit)
        .max_by_key(|(priority, ..)| *priority)
        .and_then(|(.., entity)| scene.id_of(*entity))
        .or(closest.map(|(_, id)| id))
}

/// The visible objects in a rectangle of a view. `min` and `max` go from (0, 0) in the
/// top left corner to (1, 1) in the bottom right corner.
///
/// Objects that fill the whole rectangle are left out, so that objects on a large
/// ground can be selected without the ground. `screen` is as in [`pick`].
pub fn pick_rect(
    scene: &Scene,
    view_projection: Mat4,
    min: Vec2,
    max: Vec2,
    screen: Vec2,
) -> Vec<ObjectId> {
    let world = scene.world();
    let is_touched = |corners: &[Vec3]| {
        let (mut low, mut high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for corner in corners {
            let clip = view_projection * corner.extend(1.0);
            // Points behind the camera are not on the screen. The rest of the object
            // still counts.
            if clip.w > 1e-4 {
                let point = Vec2::new(clip.x / clip.w + 1.0, 1.0 - clip.y / clip.w) * 0.5;
                (low, high) = (low.min(point), high.max(point));
            }
        }
        let touches = low.cmple(max).all() && high.cmpge(min).all();
        let fills = low.cmplt(min).all() && high.cmpgt(max).all();
        touches && !fills
    };
    let mut result = Vec::new();
    let mut flat = Vec::new();
    scene.visit_active(|entity, matrix| {
        let Some(id) = scene.id_of(entity) else {
            return;
        };
        if let Some(renderer) = world.get::<MeshRenderer>(entity)
            && is_touched(&renderer.mesh.bounding_box(matrix))
        {
            result.push(id);
        }
        if world.get::<SpriteRenderer>(entity).is_some()
            || world.get::<Image>(entity).is_some()
            || world.get::<Text>(entity).is_some()
        {
            flat.push(id);
        }
    });
    let outlines = outlines(scene, &flat, screen);
    let touched = outlines
        .iter()
        .filter(|(_, corners)| is_touched(corners))
        .map(|(id, _)| *id);
    result.extend(touched);
    result
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::{vec2, vec3};

    use super::*;
    use crate::{
        ComponentRegistry,
        components::{Camera, Transform},
        mesh::PrimitiveMesh,
        templates::{ObjectTemplate, UiTemplate},
    };

    #[test]
    fn a_rectangle_selects_what_it_touches() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let mut create = |mesh, x: f32, z: f32| {
            let id = ObjectTemplate::Mesh(mesh).create(&mut scene, None);
            scene.edit_component(id, |t: &mut Transform| t.position = vec3(x, 0.0, z));
            id
        };
        let wall = create(PrimitiveMesh::Quad, 0.0, 20.0);
        let left = create(PrimitiveMesh::Cube, -2.0, 10.0);
        let right = create(PrimitiveMesh::Cube, 2.0, 10.0);
        let _behind = create(PrimitiveMesh::Cube, 0.0, -10.0);
        // Much larger than the view.
        scene.edit_component(wall, |t: &mut Transform| t.scale = Vec3::splat(100.0));
        let view = Camera::default().projection(1.0);
        let pick = |min, max| pick_rect(&scene, view, min, max, Vec2::ONE);
        assert_eq!(pick(vec2(0.1, 0.4), vec2(0.45, 0.6)), [left]);
        assert_eq!(pick(vec2(0.1, 0.4), vec2(0.9, 0.6)), [left, right]);
        assert_eq!(pick(vec2(0.45, 0.1), vec2(0.55, 0.2)), []);
    }

    #[test]
    fn sprites_and_elements_can_be_picked() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let mut create = |template: ObjectTemplate, z: f32| {
            let id = template.create(&mut scene, None);
            scene.edit_component(id, |t: &mut Transform| t.position.z = z);
            id
        };
        let square = ObjectTemplate::Sprite(engine_assets::BuiltinSprite::Square);
        let near = create(square, 5.0);
        let far = create(square, 6.0);
        let cube = create(ObjectTemplate::Mesh(PrimitiveMesh::Cube), 8.0);
        let ray = |x, y| Ray {
            origin: vec3(x, y, 0.0),
            direction: Vec3::Z,
        };
        let screen = vec2(200.0, 100.0);
        assert_eq!(pick(&scene, ray(0.1, 0.0), screen), Some(near));
        scene.edit_component(far, |s: &mut SpriteRenderer| s.order_in_layer = 1);
        assert_eq!(pick(&scene, ray(0.1, 0.0), screen), Some(far));
        // The mesh hides the sprite, whatever its order is.
        scene.edit_component(cube, |t: &mut Transform| t.position.z = 3.0);
        assert_eq!(pick(&scene, ray(0.1, 0.0), screen), Some(cube));

        let button = ObjectTemplate::Ui(UiTemplate::Button).create(&mut scene, None);
        let text = scene.descendants(Some(button))[1];
        scene.edit_component(button, |t: &mut Transform| t.position.z = 1000.0);
        assert_eq!(pick(&scene, ray(100.0, 50.0), screen), Some(text));
        scene.set_active(text, false);
        assert_eq!(pick(&scene, ray(100.0, 50.0), screen), Some(button));
        assert_eq!(pick(&scene, ray(100.0, 80.0), screen), None);
        let corners = outlines(&scene, &[button, near], screen);
        assert_eq!(corners[0].1[0], vec3(20.0, 35.0, 0.0));
        assert_eq!(corners[1].1[2], vec3(0.5, 0.5, 5.0));
    }
}
