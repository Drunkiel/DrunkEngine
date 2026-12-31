//! Lets animations move objects with a Rigidbody.

use engine_scene::{
    bevy_ecs::{entity::Entity, world::World},
    glam::{EulerRot, Quat, Vec2, Vec3},
};

use crate::{functions, two_d};

/// A movement in the world that takes some time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Movement {
    pub position: Vec3,
    /// Comes before the rotation of the object.
    pub rotation: Quat,
    /// Otherwise gravity decides about the height.
    pub moves_height: bool,
    /// In seconds.
    pub delta: f32,
}

impl Movement {
    /// Moves the Rigidbody of an object. Dynamic ones get a velocity, so that they do not go
    /// through others. Returns `false` if there is none.
    pub fn apply_to_body(&self, world: &mut World, entity: Entity) -> bool {
        functions::apply_movement(world, entity, self) || two_d::apply_movement(world, entity, self)
    }

    pub(crate) fn velocity(&self) -> Option<Vec3> {
        let velocity = self.position / self.delta;
        velocity.is_finite().then_some(velocity)
    }

    /// The position and angle on the plane of 2D physics.
    pub(crate) fn on_plane(&self) -> (Vec2, f32) {
        let (angle, ..) = self.rotation.to_euler(EulerRot::ZYX);
        (self.position.truncate(), angle)
    }
}
