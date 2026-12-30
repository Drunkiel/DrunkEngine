//! Shows the shapes of colliders and where joints are.

use std::f32::consts::{PI, TAU};

use engine_editor::engine_scene::{
    ObjectId, Scene,
    assets::{Assets, MeshReference},
    engine_assets::AssetLibrary,
    glam::{Mat4, Quat, Vec3, vec3},
    mesh::{BUILTIN_MESHES, PrimitiveMesh},
    physics::{COLLIDERS, Collider, ColliderShape, HingeJoint, SpringJoint},
    physics_2d::{COLLIDERS_2D, Collider2D, ColliderShape2D, Placement2D},
    render::LineVertex,
};

const COLLIDER: [f32; 4] = [0.57, 0.96, 0.55, 1.0];
const JOINT: [f32; 4] = [0.96, 0.62, 0.2, 1.0];
const CIRCLE_POINTS: usize = 32;

/// Of larger models, only a box around them is drawn.
const MAX_OUTLINED_TRIANGLES: usize = 5000;

/// Pairs of corners that differ in one bit.
const BOX_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

/// Outlines the colliders and joints of an object, and the colliders below it.
pub fn add_physics(lines: &mut Vec<LineVertex>, scene: &Scene, id: ObjectId) {
    for object in scene.descendants(Some(id)) {
        let Some(entity) = scene.entity(object) else {
            continue;
        };
        let matrix = scene.world_matrix(object);
        add_colliders_2d(lines, scene, object, matrix);
        let (scale, rotation, position) = matrix.to_scale_rotation_translation();
        for kind in 0..COLLIDERS.len() {
            if let Some(collider) = Collider::read(scene.world(), entity, kind, scale) {
                let center = position + rotation * collider.center;
                let mut outline = Outline {
                    lines,
                    to_world: Mat4::from_rotation_translation(rotation, center),
                    color: COLLIDER,
                };
                match collider.shape {
                    ColliderShape::Mesh { mesh, scale, .. } => {
                        outline.mesh(mesh, scale, scene.world().resource::<Assets>());
                    }
                    shape => outline.shape(shape),
                }
            }
        }
    }
    add_joints(lines, scene, id);
}

fn add_colliders_2d(lines: &mut Vec<LineVertex>, scene: &Scene, id: ObjectId, matrix: Mat4) {
    let Some(entity) = scene.entity(id) else {
        return;
    };
    let placement = Placement2D::new(matrix);
    for kind in 0..COLLIDERS_2D.len() {
        let Some(collider) = Collider2D::read(scene.world(), entity, kind, placement.scale) else {
            continue;
        };
        let rotation = placement.rotation();
        // Physics does not look at the Z axis, but the outline belongs to the object.
        let position = placement.position.extend(matrix.w_axis.z);
        let center = position + rotation * collider.offset.extend(0.0);
        let mut outline = Outline {
            lines,
            to_world: Mat4::from_rotation_translation(rotation, center),
            color: COLLIDER,
        };
        outline.shape_2d(collider.shape);
    }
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
            // Drawn by `mesh`, which needs the assets.
            ColliderShape::Mesh { .. } => {}
        }
    }

    fn shape_2d(&mut self, shape: ColliderShape2D) {
        match shape {
            ColliderShape2D::Box { half_size: half } => {
                let corners = [
                    vec3(-half.x, -half.y, 0.0),
                    vec3(half.x, -half.y, 0.0),
                    vec3(half.x, half.y, 0.0),
                    vec3(-half.x, half.y, 0.0),
                ];
                for i in 0..4 {
                    self.line(corners[i], corners[(i + 1) % 4]);
                }
            }
            ColliderShape2D::Circle { radius } => {
                self.arc(Vec3::ZERO, Vec3::X * radius, Vec3::Z, TAU);
            }
            ColliderShape2D::Capsule { end, radius } => {
                let end = end.extend(0.0);
                // To the right of the direction from one end to the other.
                let side = end.normalize_or(Vec3::Y).cross(Vec3::Z) * radius;
                self.arc(end, side, Vec3::Z, PI);
                self.arc(-end, -side, Vec3::Z, PI);
                for side in [side, -side] {
                    self.line(end + side, -end + side);
                }
            }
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

    fn mesh(&mut self, mesh: MeshReference, scale: Vec3, assets: &AssetLibrary) {
        let old = self.to_world;
        self.to_world = old * Mat4::from_scale(scale);
        let primitive = (mesh.asset == BUILTIN_MESHES).then_some(mesh.mesh);
        if let Some(primitive) = primitive.and_then(PrimitiveMesh::from_id) {
            self.primitive(primitive);
        } else if let Some(mesh) = mesh.get(assets) {
            let triangles = mesh.data.indices.len() / 3;
            if triangles <= MAX_OUTLINED_TRIANGLES {
                for [a, b, c] in mesh.data.triangles() {
                    self.line(a, b);
                    self.line(b, c);
                    self.line(c, a);
                }
            } else {
                let corners = mesh.data.bounding_box(Mat4::IDENTITY);
                for (from, to) in BOX_EDGES {
                    self.line(corners[from], corners[to]);
                }
            }
        }
        self.to_world = old;
    }

    fn primitive(&mut self, mesh: PrimitiveMesh) {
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
    }
}
