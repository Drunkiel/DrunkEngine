//! Bodies, and how their poses get to the transforms of objects.

use engine_scene::{
    bevy_ecs::{
        change_detection::DetectChangesMut, entity::Entity, hierarchy::ChildOf, world::World,
    },
    components::Transform,
    glam::{Mat4, Quat},
};
use rapier3d::{dynamics::RigidBodyHandle, math::Pose};

use crate::physics::Physics;

/// The position of a body in the last two steps.
pub struct Body {
    pub entity: Entity,
    pub previous: Pose,
    pub current: Pose,
    /// Where the object was placed last.
    pub shown: Pose,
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
    /// Follows an object that something else has moved, without a movement in between.
    /// Returns `false` if it is where physics has put it.
    ///
    /// What is shown is behind the body. Therefore only the changed coordinates are
    /// taken from the object. An object that is moved sideways in every frame keeps
    /// falling.
    pub fn follow(&mut self, pose: Pose) -> bool {
        let mut has_moved = false;
        for axis in 0..3 {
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
}

/// Differences below this come from rounding.
pub const TOLERANCE: f32 = 1e-5;

pub fn is_same_rotation(a: Quat, b: Quat) -> bool {
    // Both signs stand for the same rotation.
    a.abs_diff_eq(b, TOLERANCE) || a.abs_diff_eq(-b, TOLERANCE)
}

/// Where the body with this handle is in [`Physics::bodies`].
pub fn index(handle: RigidBodyHandle) -> usize {
    handle.into_raw_parts().0 as usize
}

impl Physics {
    /// Reads the poses after a step.
    pub(crate) fn read_poses(&mut self) {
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
    pub(crate) fn write_poses(&mut self, world: &mut World, fraction: Option<f32>) {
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
    inverse: Mat4,
    inverse_rotation: Quat,
}

impl ParentCache {
    fn write(&mut self, world: &mut World, body: &mut Body, fraction: Option<f32>) {
        let (mut position, mut rotation) = (body.current.translation, body.current.rotation);
        if let Some(fraction) = fraction.filter(|_| body.interpolate) {
            position = body.previous.translation.lerp(position, fraction);
            rotation = body.previous.rotation.lerp(rotation, fraction);
        }
        body.shown = Pose::from_parts(position, rotation);
        if let Some(parent) = world.get::<ChildOf>(body.entity).map(ChildOf::parent) {
            if self.entity != Some(parent) {
                let matrix = Transform::world_matrix(world, parent);
                self.entity = Some(parent);
                self.inverse = matrix.inverse();
                self.inverse_rotation = Transform::world_rotation(world, parent).inverse();
            }
            // A parent with a scale of zero has no inverse.
            if !self.inverse.is_finite() {
                return;
            }
            position = self.inverse.transform_point3(position);
            rotation = self.inverse_rotation * rotation;
        }
        if let Some(mut transform) = world.get_mut::<Transform>(body.entity) {
            // Changes that are detected are those of others.
            let transform = transform.bypass_change_detection();
            transform.position = position;
            transform.set_quaternion(rotation);
        }
    }
}
