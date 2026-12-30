//! Shows how far lights reach.

use std::f32::consts::TAU;

use engine_editor::engine_scene::{
    ObjectId, Scene,
    components::{PointLight, SpotLight},
    glam::{Quat, Vec3},
    render::LineVertex,
};

const COLOR: [f32; 4] = [0.95, 0.85, 0.4, 1.0];
const CIRCLE_POINTS: usize = 48;

/// Outlines the reach of the light of an object, if it has one.
pub fn add_light(lines: &mut Vec<LineVertex>, scene: &Scene, id: ObjectId) {
    let (_, rotation, position) = scene.world_matrix(id).to_scale_rotation_translation();
    if let Some(light) = scene.component::<PointLight>(id) {
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            add_circle(lines, position, axis, light.range);
        }
    }
    if let Some(light) = scene.component::<SpotLight>(id) {
        let forward = rotation * Vec3::Z;
        let half_angle = (light.spot_angle * 0.5).clamp(0.5, 89.0).to_radians();
        let center = position + forward * light.range * half_angle.cos();
        let radius = light.range * half_angle.sin();
        add_circle(lines, center, forward, radius);
        for side in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y] {
            add_line(lines, position, center + rotation * side * radius);
        }
    }
}

fn add_circle(lines: &mut Vec<LineVertex>, center: Vec3, axis: Vec3, radius: f32) {
    let start = axis.any_orthonormal_vector() * radius;
    let point = |index: usize| {
        let angle = index as f32 / CIRCLE_POINTS as f32 * TAU;
        center + Quat::from_axis_angle(axis, angle) * start
    };
    for index in 0..CIRCLE_POINTS {
        add_line(lines, point(index), point(index + 1));
    }
}

fn add_line(lines: &mut Vec<LineVertex>, from: Vec3, to: Vec3) {
    lines.extend([from, to].map(|position| LineVertex {
        position,
        color: COLOR,
    }));
}
