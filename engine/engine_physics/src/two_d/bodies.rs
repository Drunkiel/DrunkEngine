//! Bodies, and how their poses get to the transforms of objects.

use engine_scene::{
    bevy_ecs::{
        change_detection::DetectChangesMut, entity::Entity, hierarchy::ChildOf, world::World,
    },
    components::Transform,
    glam::{Mat4, Quat, Vec2, Vec3},
};
use rapier2d::{
    dynamics::RigidBodyHandle,
    math::{Pose, Rot2},
};

use super::Physics2D;
use crate::bodies::TOLERANCE;

/// The position of a body in the last two steps.
pub struct Body {
    pub entity: Entity,
    pub previous: Pose,
    pub current: Pose,
    /// Where the object was placed last.
    pub shown: Pose,
    /// The rotation of the object without its angle, if it has another one, for example
    /// because it is turned around.
    pub tilt: Option<Quat>,
    pub interpolate: bool,
    /// The number of bodies above it in the hierarchy.
    pub depth: u32,
    /// The last step in which the body was awake.
    pub step: u64,
    /// In the list of moving bodies.
    pub is_moving: bool,
    /// Did not move in the last step.
    pub is_settled: bool,
}

impl Body {
    pub fn new(entity: Entity, pose: Pose, depth: u32) -> Self {
        Self {
            entity,
            previous: pose,
            current: pose,
            shown: pose,
            tilt: None,
            interpolate: true,
            depth,
            step: 0,
            is_moving: false,
            is_settled: false,
        }
    }

    /// Follows an object that something else has moved, without a movement in between.
    /// Returns `false` if it is where physics has put it.
    ///
    /// What is shown is behind the body. Therefore only the changed coordinates are
    /// taken from the object. An object that is moved sideways in every frame keeps
    /// falling.
    pub fn follow(&mut self, pose: Pose) -> bool {
        let mut has_moved = false;
        for axis in 0..2 {
            let value = pose.translation[axis];
            // Numbers are less exact far away from the origin.
            let tolerance = TOLERANCE + value.abs() * 1e-6;
            if (value - self.shown.translation[axis]).abs() > tolerance {
                self.previous.translation[axis] = value;
                self.current.translation[axis] = value;
                has_moved = true;
            }
        }
        if !is_same_rotation(self.shown.rotation, pose.rotation) {
            self.previous.rotation = pose.rotation;
            self.current.rotation = pose.rotation;
            has_moved = true;
        }
        self.shown = pose;
        has_moved
    }

    /// Remembers the rotation of the object that is not its angle.
    pub fn set_tilt(&mut self, world: &World) {
        let angle = Quat::from_rotation_z(self.shown.rotation.angle());
        let tilt = angle.inverse() * Transform::world_rotation(world, self.entity);
        self.tilt = (tilt.w.abs() < 1.0 - 1e-6).then_some(tilt);
    }
}

pub fn is_same_rotation(a: Rot2, b: Rot2) -> bool {
    (a.re - b.re).abs() < TOLERANCE && (a.im - b.im).abs() < TOLERANCE
}

/// Where the body with this handle is in [`Physics2D::bodies`].
pub fn index(handle: RigidBodyHandle) -> usize {
    handle.into_raw_parts().0 as usize
}

/// Where a body arrives at the end of the next step. It pushes others on the way.
pub struct Target {
    pub handle: RigidBodyHandle,
    pub position: Option<Vec2>,
    pub rotation: Option<Rot2>,
}

/// What a body had before it was moved to a [`Target`].
pub struct Restore {
    handle: RigidBodyHandle,
    /// For bodies that nothing can stop. Large turns are not exact otherwise.
    arrival: Option<Pose>,
    velocity: Option<Vec2>,
    angular_velocity: Option<f32>,
    gravity_scale: f32,
    damping: f32,
    angular_damping: f32,
}

impl Physics2D {
    /// Later targets replace earlier ones.
    pub fn move_to(
        &mut self,
        handle: RigidBodyHandle,
        position: Option<Vec2>,
        rotation: Option<Rot2>,
    ) {
        if let Some(target) = self
            .targets
            .iter_mut()
            .find(|target| target.handle == handle)
        {
            target.position = position.or(target.position);
            target.rotation = rotation.or(target.rotation);
        } else {
            self.targets.push(Target {
                handle,
                position,
                rotation,
            });
        }
    }

    /// Gives bodies the velocity that takes them to their targets in one step.
    pub fn start_moves(&mut self) -> Vec<Restore> {
        let per_second = 1.0 / self.fixed_delta;
        let targets = std::mem::take(&mut self.targets);
        targets
            .into_iter()
            .filter_map(|target| {
                let body = self.world.bodies.get_mut(target.handle)?;
                let pose = *body.position();
                let restore = Restore {
                    handle: target.handle,
                    arrival: target
                        .position
                        .filter(|_| body.is_kinematic())
                        .map(|position| {
                            Pose::from_parts(position, target.rotation.unwrap_or(pose.rotation))
                        }),
                    velocity: target.position.map(|_| body.linvel()),
                    angular_velocity: target.rotation.map(|_| body.angvel()),
                    gravity_scale: body.gravity_scale(),
                    damping: body.linear_damping(),
                    angular_damping: body.angular_damping(),
                };
                if let Some(rotation) = target.rotation {
                    body.set_angvel(pose.rotation.angle_between(&rotation) * per_second, true);
                    body.set_angular_damping(0.0);
                }
                if let Some(position) = target.position {
                    // The velocity is that of the center of mass, which moves around the
                    // position if the body turns.
                    let center = body.center_of_mass() - pose.translation;
                    let turned = target.rotation.map_or(center, |rotation| {
                        rotation * pose.rotation.inverse() * center
                    });
                    let distance = position + turned - pose.translation - center;
                    body.set_linvel(distance * per_second, true);
                    body.set_gravity_scale(0.0, true);
                    body.set_linear_damping(0.0);
                }
                Some(restore)
            })
            .collect()
    }

    pub fn finish_moves(&mut self, moves: Vec<Restore>) {
        for restore in moves {
            if let Some(body) = self.world.bodies.get_mut(restore.handle) {
                if let Some(mut pose) = restore.arrival {
                    if restore.angular_velocity.is_none() {
                        pose.rotation = body.position().rotation;
                    }
                    body.set_position(pose, true);
                }
                if let Some(velocity) = restore.velocity {
                    body.set_linvel(velocity, true);
                }
                if let Some(velocity) = restore.angular_velocity {
                    body.set_angvel(velocity, true);
                }
                body.set_gravity_scale(restore.gravity_scale, true);
                body.set_linear_damping(restore.damping);
                body.set_angular_damping(restore.angular_damping);
            }
        }
    }

    /// Reads the poses after a step.
    pub fn read_poses(&mut self) {
        let step = self.step_count;
        for handle in self.world.islands.active_bodies() {
            let Some(rigid_body) = self.world.bodies.get(handle) else {
                continue;
            };
            let Some(Some(body)) = self.bodies.get_mut(index(handle)) else {
                continue;
            };
            body.step = step;
            body.previous = body.current;
            body.current = *rigid_body.position();
            if !body.is_moving && body.previous != body.current {
                body.is_moving = true;
                body.is_settled = false;
                self.moving.push(index(handle) as u32);
            }
        }
        let bodies = &mut self.bodies;
        self.moving.retain(|index| {
            let Some(Some(body)) = bodies.get_mut(*index as usize) else {
                return false;
            };
            if body.step != step {
                // Has fallen asleep.
                body.previous = body.current;
            }
            // Bodies stay for one more step, which shows the end of the movement.
            // They can be awake for longer.
            let was_settled =
                std::mem::replace(&mut body.is_settled, body.previous == body.current);
            body.is_moving = !(was_settled && body.is_settled);
            body.is_moving
        });
    }

    /// Moves the objects of the bodies that have moved. `fraction` is how much of
    /// the time until the next step has passed; `None` shows the last step.
    pub fn write_poses(&mut self, world: &mut World, fraction: Option<f32>) {
        if self.moving.is_empty() {
            return;
        }
        let mut parent = ParentCache::default();
        for index in &self.moving {
            if let Some(Some(body)) = self.bodies.get_mut(*index as usize)
                && body.depth == 0
            {
                parent.write(world, body, fraction);
            }
        }
        // Moving a body also moves the objects below it, but bodies are only moved by
        // physics. They have to be placed again, after those above them.
        for index in &self.nested {
            if let Some(Some(body)) = self.bodies.get_mut(*index as usize) {
                parent.entity = None;
                parent.write(world, body, fraction);
            }
        }
    }
}

/// Many bodies often have the same parent.
#[derive(Default)]
struct ParentCache {
    entity: Option<Entity>,
    matrix: Mat4,
    inverse: Mat4,
    inverse_rotation: Quat,
}

impl ParentCache {
    fn write(&mut self, world: &mut World, body: &mut Body, fraction: Option<f32>) {
        let mut pose = body.current;
        if let Some(fraction) = fraction.filter(|_| body.interpolate) {
            let previous = &body.previous;
            pose.translation = previous.translation.lerp(pose.translation, fraction);
            if previous.rotation != pose.rotation {
                pose.rotation = previous.rotation.slerp(&pose.rotation, fraction);
            }
        }
        // Otherwise the angles that the user has entered would change a little.
        let has_turned = body.depth > 0 || body.shown.rotation != pose.rotation;
        body.shown = pose;
        let position = pose.translation;
        let angle = pose.rotation.angle();
        let rotation = || Quat::from_rotation_z(angle) * body.tilt.unwrap_or(Quat::IDENTITY);

        let parent = world.get::<ChildOf>(body.entity).map(ChildOf::parent);
        if let Some(parent) = parent
            && self.entity != Some(parent)
        {
            self.matrix = Transform::world_matrix(world, parent);
            self.entity = Some(parent);
            self.inverse = self.matrix.inverse();
            self.inverse_rotation = Transform::world_rotation(world, parent).inverse();
        }
        let Some(mut transform) = world.get_mut::<Transform>(body.entity) else {
            return;
        };
        // Changes that are detected are those of others.
        let transform = transform.bypass_change_detection();
        if parent.is_some() {
            // A parent with a scale of zero has no inverse.
            if !self.inverse.is_finite() {
                return;
            }
            let depth = self.matrix.transform_point3(transform.position).z;
            transform.position = self.inverse.transform_point3(position.extend(depth));
            if has_turned {
                transform.set_quaternion(self.inverse_rotation * rotation());
            }
        } else {
            transform.position.x = position.x;
            transform.position.y = position.y;
            if !has_turned {
            } else if body.tilt.is_none() {
                // Without noise like 89.99999, as everywhere else.
                let angle = (angle.to_degrees() * 1e4).round() / 1e4;
                transform.rotation = Vec3::new(0.0, 0.0, angle);
            } else {
                transform.set_quaternion(rotation());
            }
        }
    }
}
