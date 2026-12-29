//! What a view of a scene looks like, as plain data for the renderer.

use bevy_ecs::{entity::Entity, hierarchy::ChildOf, world::World};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::{
    Scene,
    components::{Camera, Color, DirectionalLight, MeshRenderer},
    mesh::PrimitiveMesh,
    sprites::{ScreenCanvases, SpriteCollector, SpriteGeometry, SpriteRenderer},
    ui::Canvas,
};

/// Everything needed to draw one picture.
#[derive(Clone, Debug)]
pub struct RenderView {
    /// From world space to the space of the camera.
    pub view: Mat4,
    /// To clip space with depth from 0 to 1.
    pub projection: Mat4,
    pub background: Color,
    pub light: RenderLight,
    pub meshes: Vec<MeshInstance>,
    /// Sprites and user interfaces, in front of the meshes behind them.
    pub sprites: SpriteGeometry,
    /// Pairs of points, each pair being one line.
    pub lines: Vec<LineVertex>,
    /// This many of the points at the start of `lines` belong to lines behind sprites.
    pub background_lines: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct MeshInstance {
    pub mesh: PrimitiveMesh,
    pub transform: Mat4,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LineVertex {
    pub position: Vec3,
    /// sRGB color and opacity.
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLight {
    /// Direction the light travels in.
    pub direction: Vec3,
    /// Linear color multiplied by the intensity.
    pub color: Vec3,
    /// Light that reaches every surface, so that shadows are not black.
    pub ambient: Vec3,
}

/// The part of the world that a view shows.
pub struct Frustum([Vec4; 6]);

impl Frustum {
    pub fn new(view_projection: Mat4) -> Self {
        let [x, y, z, w] = [0, 1, 2, 3].map(|row| view_projection.row(row));
        let planes = [w + x, w - x, w + y, w - y, z, w - z];
        Self(planes.map(|plane| plane / plane.truncate().length().max(f32::MIN_POSITIVE)))
    }

    /// `false` only if no part of the sphere can be seen.
    pub fn contains_sphere(&self, center: Vec3, radius: f32) -> bool {
        self.0
            .iter()
            .all(|plane| plane.dot(center.extend(1.0)) >= -radius)
    }
}

const AMBIENT: Vec3 = Vec3::new(0.09, 0.1, 0.12);

/// What is visible in a scene.
pub struct SceneContents {
    pub meshes: Vec<MeshInstance>,
    pub light: RenderLight,
    pub sprites: SpriteGeometry,
}

/// From where a scene is seen.
#[derive(Clone, Copy, Debug)]
pub struct ViewPoint {
    pub view: Mat4,
    pub projection: Mat4,
    /// The size of the picture in pixels.
    pub size: Vec2,
}

/// Collects the active objects of a scene that are visible from a point.
pub fn collect(scene: &Scene, from: ViewPoint, canvases: ScreenCanvases) -> SceneContents {
    let world = scene.world();
    let mut meshes = Vec::new();
    let mut light = None;
    let mut sprites = SpriteCollector::new(world, from);
    scene.visit_active(|entity, matrix| {
        // Faster than looking for the entity again for every component.
        let Ok(object) = world.get_entity(entity) else {
            return;
        };
        if let Some(renderer) = object.get::<SpriteRenderer>() {
            sprites.add_sprite(renderer, matrix);
        }
        if let Some(canvas) = object.get::<Canvas>()
            && !is_below_canvas(world, entity)
        {
            sprites.add_canvas(entity, canvas, matrix);
        }
        if let Some(renderer) = object.get::<MeshRenderer>() {
            meshes.push(MeshInstance {
                mesh: renderer.mesh,
                transform: matrix,
                color: renderer.color,
            });
        }
        if light.is_none()
            && let Some(component) = object.get::<DirectionalLight>()
        {
            light = Some(RenderLight {
                direction: forward(matrix),
                color: component.color.to_linear() * component.intensity.max(0.0),
                ambient: AMBIENT,
            });
        }
    });
    let light = light.unwrap_or(RenderLight {
        direction: Vec3::NEG_Y,
        color: Vec3::ZERO,
        ambient: AMBIENT,
    });
    SceneContents {
        meshes,
        light,
        sprites: sprites.finish(scene, canvases),
    }
}

/// Canvases below others are drawn as a part of them.
pub(crate) fn is_below_canvas(world: &World, entity: Entity) -> bool {
    let parent = |entity: &Entity| world.get::<ChildOf>(*entity).map(ChildOf::parent);
    std::iter::successors(parent(&entity), parent)
        .any(|entity| world.get::<Canvas>(entity).is_some())
}

/// From where the game is seen, with the camera, or `None` if there is no active one.
/// `screen` is the size of the picture in pixels.
pub fn game_camera(scene: &Scene, screen: Vec2) -> Option<(&Camera, ViewPoint)> {
    let world = scene.world();
    let mut best: Option<(&Camera, Mat4)> = None;
    scene.visit_active(|entity: Entity, matrix| {
        if let Some(camera) = world.get::<Camera>(entity)
            && best.is_none_or(|(other, _)| camera.priority > other.priority)
        {
            best = Some((camera, matrix));
        }
    });
    let (camera, matrix) = best?;
    let point = ViewPoint {
        view: view_matrix(matrix),
        projection: camera.projection(screen.x / screen.y.max(1.0)),
        size: screen,
    };
    Some((camera, point))
}

/// The view of the camera used by the game, or `None` if there is no active one.
/// `screen` is the size of the picture in pixels.
pub fn game_view(scene: &Scene, screen: Vec2) -> Option<RenderView> {
    let (camera, point) = game_camera(scene, screen)?;
    let contents = collect(scene, point, ScreenCanvases::Overlay(screen));
    Some(RenderView {
        view: point.view,
        projection: point.projection,
        background: camera.background,
        light: contents.light,
        meshes: contents.meshes,
        sprites: contents.sprites,
        lines: Vec::new(),
        background_lines: 0,
    })
}

/// View matrix of a camera with this world matrix. Its scale has no effect.
fn view_matrix(camera: Mat4) -> Mat4 {
    let (_, rotation, position) = camera.to_scale_rotation_translation();
    Mat4::from_rotation_translation(rotation, position).inverse()
}

/// The Z axis of a matrix, or the Z axis of the world if it has no length.
fn forward(matrix: Mat4) -> Vec3 {
    matrix.transform_vector3(Vec3::Z).normalize_or(Vec3::Z)
}

#[cfg(test)]
mod tests {
    use glam::vec3;

    use super::*;

    #[test]
    fn frustum_contains_what_the_camera_sees() {
        let projection = Camera::default().projection(1.0);
        // Looks along Z from the origin, with a vertical angle of 60 degrees.
        let frustum = Frustum::new(projection);
        for (center, radius, expected) in [
            (vec3(0.0, 0.0, 10.0), 0.5, true),
            (vec3(0.0, 0.0, -10.0), 0.5, false),
            (vec3(0.0, 5.0, 10.0), 0.5, true),
            (vec3(0.0, 7.0, 10.0), 0.5, false),
            (vec3(0.0, 7.0, 10.0), 2.0, true),
            (vec3(-20.0, 0.0, 10.0), 1.0, false),
            (vec3(0.0, 0.0, 1100.0), 1.0, false),
        ] {
            assert_eq!(
                frustum.contains_sphere(center, radius),
                expected,
                "{center}"
            );
        }
    }
}
