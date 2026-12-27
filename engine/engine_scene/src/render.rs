//! What a view of a scene looks like, as plain data for the renderer.

use bevy_ecs::entity::Entity;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

use crate::{
    Scene,
    components::{Camera, Color, DirectionalLight, MeshRenderer},
    mesh::PrimitiveMesh,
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
    /// Pairs of points, each pair being one line.
    pub lines: Vec<LineVertex>,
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

const AMBIENT: Vec3 = Vec3::new(0.09, 0.1, 0.12);

/// Collects the visible meshes and the light of a scene.
pub fn collect(scene: &Scene) -> (Vec<MeshInstance>, RenderLight) {
    let world = scene.world();
    let mut meshes = Vec::new();
    let mut light = None;
    scene.visit_active(|entity, matrix| {
        if let Some(renderer) = world.get::<MeshRenderer>(entity) {
            meshes.push(MeshInstance {
                mesh: renderer.mesh,
                transform: matrix,
                color: renderer.color,
            });
        }
        if light.is_none()
            && let Some(component) = world.get::<DirectionalLight>(entity)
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
    (meshes, light)
}

/// The view of the camera used by the game, or `None` if there is no active one.
pub fn game_view(scene: &Scene, aspect_ratio: f32) -> Option<RenderView> {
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
    let (meshes, light) = collect(scene);
    Some(RenderView {
        view: view_matrix(matrix),
        projection: camera.projection(aspect_ratio),
        background: camera.background,
        light,
        meshes,
        lines: Vec::new(),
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
