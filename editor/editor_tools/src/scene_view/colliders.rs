//! Shows the shapes of colliders and where joints are.

use std::f32::consts::{PI, TAU};

use engine_editor::engine_scene::{
    ObjectId, Scene,
    glam::{Mat4, Quat, Vec3, vec3},
    mesh::PrimitiveMesh,
    physics::{COLLIDERS, Collider, ColliderShape, HingeJoint, SpringJoint},
    render::LineVertex,
};

const COLLIDER: [f32; 4] = [0.57, 0.96, 0.55, 1.0];
const JOINT: [f32; 4] = [0.96, 0.62, 0.2, 1.0];
const CIRCLE_POINTS: usize = 32;

/// Outlines the colliders and joints of an object, and the colliders below it.
pub fn add_physics(lines: &mut Vec<LineVertex>, scene: &Scene, id: ObjectId) {
    for object in scene.descendants(Some(id)) {
        let Some(entity) = scene.entity(object) else {
            continue;
        };
        let (scale, rotation, position) =
            scene.world_matrix(object).to_scale_rotation_translation();
        for kind in 0..COLLIDERS.len() {
            if let Some(collider) = Collider::read(scene.world(), entity, kind, scale) {
                let center = position + rotation * collider.center;
                let mut outline = Outline {
                    lines,
                    to_world: Mat4::from_rotation_translation(rotation, center),
                    color: COLLIDER,
                };
                outline.shape(collider.shape);
            }
        }
    }
    add_joints(lines, scene, id);
}

fn add_joints(lines: &mut Vec<LineVertex>, scene: &Scene, id: ObjectId) {
    let matrix = scene.world_matrix(id);
    let mut outline = Outline {
        lines,
        to_world: Mat4::IDENTITY,
        color: JOINT,
    };
    if let Some(hinge) = scene.component::<HingeJoint>(id) {
        let anchor = matrix.transform_point3(hinge.anchor);
        let (_, rotation, _) = matrix.to_scale_rotation_translation();
        let axis = rotation * hinge.axis.normalize_or(Vec3::Y);
        outline.line(anchor - axis, anchor + axis);
        outline.circle(anchor, axis, 0.15);
    }
    if let Some(spring) = scene.component::<SpringJoint>(id) {
        let anchor = matrix.transform_point3(spring.anchor);
        let other = match spring.connected_body.get() {
            Some(body) => {
                let (_, rotation, position) =
                    scene.world_matrix(body).to_scale_rotation_translation();
                position + rotation * spring.connected_anchor
            }
            None => spring.connected_anchor,
        };
        outline.line(anchor, other);
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            outline.line(other - axis * 0.1, other + axis * 0.1);
        }
    }
}

struct Outline<'a> {
    lines: &'a mut Vec<LineVertex>,
    to_world: Mat4,
    color: [f32; 4],
}

impl Outline<'_> {
    fn line(&mut self, from: Vec3, to: Vec3) {
        self.lines.extend([from, to].map(|position| LineVertex {
            position: self.to_world.transform_point3(position),
            color: self.color,
        }));
    }

    fn shape(&mut self, shape: ColliderShape) {
        match shape {
            ColliderShape::Box { half_size } => self.cuboid(half_size),
            ColliderShape::Sphere { radius } => {
                for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                    self.circle(Vec3::ZERO, axis, radius);
                }
            }
            ColliderShape::Capsule {
                axis,
                half_length,
                radius,
            } => self.capsule(axis, half_length, radius),
            ColliderShape::Mesh { mesh, scale } => self.mesh(mesh, scale),
        }
    }

    fn cuboid(&mut self, half_size: Vec3) {
        for i in 0..8 {
            let corner = |i: usize| {
                let side = |bit: usize| if i & bit == 0 { -1.0 } else { 1.0 };
                vec3(side(1), side(2), side(4)) * half_size
            };
            for bit in [1, 2, 4] {
                if i & bit == 0 {
                    self.line(corner(i), corner(i | bit));
                }
            }
        }
    }

    fn circle(&mut self, center: Vec3, axis: Vec3, radius: f32) {
        self.arc(center, axis.any_orthonormal_vector() * radius, axis, TAU);
    }

    /// Turns `start` around `axis`.
    fn arc(&mut self, center: Vec3, start: Vec3, axis: Vec3, angle: f32) {
        let steps = (CIRCLE_POINTS as f32 * angle / TAU).ceil() as usize;
        let point = |step: usize| {
            let turned = angle * step as f32 / steps as f32;
            center + Quat::from_axis_angle(axis, turned) * start
        };
        for step in 0..steps {
            self.line(point(step), point(step + 1));
        }
    }

    fn capsule(&mut self, axis: Vec3, half_length: f32, radius: f32) {
        let end = axis * half_length;
        self.circle(end, axis, radius);
        self.circle(-end, axis, radius);
        let side = axis.any_orthonormal_vector();
        for side in [side, axis.cross(side)] {
            // Over the end along the axis.
            let around = side.cross(axis);
            self.arc(end, side * radius, around, PI);
            self.arc(-end, -side * radius, around, PI);
            for side in [side, -side] {
                self.line(end + side * radius, -end + side * radius);
            }
        }
    }

    fn mesh(&mut self, mesh: PrimitiveMesh, scale: Vec3) {
        let old = self.to_world;
        self.to_world = old * Mat4::from_scale(scale);
        match mesh {
            PrimitiveMesh::Cube => self.cuboid(Vec3::splat(0.5)),
            PrimitiveMesh::Sphere => self.shape(ColliderShape::Sphere { radius: 0.5 }),
            PrimitiveMesh::Capsule => self.capsule(Vec3::Y, 0.5, 0.5),
            PrimitiveMesh::Cylinder => {
                self.circle(Vec3::Y, Vec3::Y, 0.5);
                self.circle(Vec3::NEG_Y, Vec3::Y, 0.5);
                for side in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
                    self.line(side * 0.5 + Vec3::Y, side * 0.5 - Vec3::Y);
                }
            }
            PrimitiveMesh::Plane => self.cuboid(vec3(5.0, 0.0, 5.0)),
            PrimitiveMesh::Quad => self.cuboid(vec3(0.5, 0.5, 0.0)),
        }
        self.to_world = old;
    }
}
