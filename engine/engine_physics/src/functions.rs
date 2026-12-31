//! Functions of physics components that scripts can call.

use engine_scene::{
    ComponentRegistry,
    bevy_ecs::{entity::Entity, world::World},
    glam::{Quat, Vec3},
    physics::{RIGIDBODY, Rigidbody},
};
use rapier3d::{dynamics::RigidBody, math::Pose};

use crate::{physics::Physics, root_motion::Movement};

/// Makes the functions of 3D physics components known to scripts.
pub fn register_functions(registry: &mut ComponentRegistry) {
    let Some(rigidbody) = registry.extend::<Rigidbody>(RIGIDBODY) else {
        return;
    };
    rigidbody
        .world_function("get_velocity", [], |world: &mut World, entity: Entity| {
            read(world, entity, RigidBody::linvel)
        })
        .world_function("set_velocity", ["velocity"], set_velocity)
        .world_function(
            "get_angular_velocity",
            [],
            |world: &mut World, entity: Entity| read(world, entity, |body| body.angvel()),
        )
        .world_function("set_angular_velocity", ["velocity"], set_angular_velocity)
        .world_function(
            "get_point_velocity",
            ["world_point"],
            |world: &mut World, entity: Entity, point: Vec3| {
                read(world, entity, |body| body.velocity_at_point(point))
            },
        )
        .world_function(
            "get_center_of_mass",
            [],
            |world: &mut World, entity: Entity| read(world, entity, RigidBody::center_of_mass),
        )
        .world_function("add_force", ["force", "mode"], add_force)
        .world_function("add_torque", ["torque", "mode"], add_torque)
        .world_function(
            "add_force_at_position",
            ["force", "position", "mode"],
            add_force_at_position,
        )
        .world_function("move_position", ["position"], move_position)
        .world_function("move_rotation", ["rotation"], move_rotation)
        .world_function("sleep", [], |world: &mut World, entity: Entity| {
            edit(world, entity, |body, _| body.sleep());
        })
        .world_function("wake_up", [], |world: &mut World, entity: Entity| {
            edit(world, entity, |body, _| body.wake_up(true));
        })
        .world_function("is_sleeping", [], |world: &mut World, entity: Entity| {
            read(world, entity, RigidBody::is_sleeping)
        });
}

/// What `AddForce` does with the vector. The numbers are those of `ForceMode` in C#.
#[derive(Clone, Copy)]
enum ForceMode {
    /// A force that acts during the next step.
    Force,
    /// A sudden push that depends on the mass.
    Impulse,
    /// Changes the velocity directly.
    VelocityChange,
    /// Like a force, but does not depend on the mass.
    Acceleration,
}

impl ForceMode {
    fn new(mode: i32) -> Self {
        match mode {
            1 => Self::Impulse,
            2 => Self::VelocityChange,
            5 => Self::Acceleration,
            _ => Self::Force,
        }
    }

    /// Turns the vector into an impulse, or into a velocity if the result is `true`.
    fn apply(self, vector: Vec3, delta: f32) -> (Vec3, bool) {
        match self {
            Self::Force => (vector * delta, false),
            Self::Impulse => (vector, false),
            Self::VelocityChange => (vector, true),
            Self::Acceleration => (vector * delta, true),
        }
    }
}

fn set_velocity(world: &mut World, entity: Entity, velocity: Vec3) {
    edit(world, entity, |body, _| {
        if velocity.is_finite() {
            body.set_linvel(velocity, true);
        }
    });
}

fn set_angular_velocity(world: &mut World, entity: Entity, velocity: Vec3) {
    edit(world, entity, |body, _| {
        if velocity.is_finite() {
            body.set_angvel(velocity, true);
        }
    });
}

fn add_force(world: &mut World, entity: Entity, force: Vec3, mode: i32) {
    edit(world, entity, |body, delta| {
        let (vector, is_velocity) = ForceMode::new(mode).apply(force, delta);
        if !vector.is_finite() || !body.is_dynamic() {
        } else if is_velocity {
            body.set_linvel(body.linvel() + vector, true);
        } else {
            body.apply_impulse(vector, true);
        }
    });
}

fn add_torque(world: &mut World, entity: Entity, torque: Vec3, mode: i32) {
    edit(world, entity, |body, delta| {
        let (vector, is_velocity) = ForceMode::new(mode).apply(torque, delta);
        if !vector.is_finite() || !body.is_dynamic() {
        } else if is_velocity {
            body.set_angvel(body.angvel() + vector, true);
        } else {
            body.apply_torque_impulse(vector, true);
        }
    });
}

fn add_force_at_position(
    world: &mut World,
    entity: Entity,
    force: Vec3,
    position: Vec3,
    mode: i32,
) {
    edit(world, entity, |body, delta| {
        let (mut vector, is_velocity) = ForceMode::new(mode).apply(force, delta);
        if is_velocity {
            vector *= body.mass();
        }
        if vector.is_finite() && position.is_finite() && body.is_dynamic() {
            body.apply_impulse_at_point(vector, position, true);
        }
    });
}

fn move_position(world: &mut World, entity: Entity, position: Vec3) {
    move_body(world, entity, |pose| Pose {
        translation: position,
        ..pose
    });
}

fn move_rotation(world: &mut World, entity: Entity, rotation: Quat) {
    move_body(world, entity, |pose| Pose {
        rotation: rotation.normalize(),
        ..pose
    });
}

/// Returns `false` if the object has no Rigidbody.
pub(crate) fn apply_movement(world: &mut World, entity: Entity, movement: &Movement) -> bool {
    let is_turning = movement.rotation != Quat::IDENTITY;
    let mut is_dynamic = false;
    let mut exists = false;
    edit(world, entity, |body, _| {
        exists = true;
        is_dynamic = body.is_dynamic();
        if is_dynamic && let Some(mut velocity) = movement.velocity() {
            if !movement.moves_height {
                velocity.y = body.linvel().y;
            }
            // Those that stand still may sleep.
            if velocity != body.linvel() {
                body.set_linvel(velocity, true);
            }
        }
    });
    if exists && (is_turning || (!is_dynamic && movement.position != Vec3::ZERO)) {
        move_body(world, entity, |pose| Pose {
            translation: if is_dynamic {
                pose.translation
            } else {
                pose.translation + movement.position
            },
            rotation: (movement.rotation * pose.rotation).normalize(),
            ..pose
        });
    }
    exists
}

/// Kinematic bodies arrive at the end of the next step and push others out of the
/// way. Others are there at once.
fn move_body(world: &mut World, entity: Entity, change: impl FnOnce(Pose) -> Pose) {
    edit(world, entity, |body, _| {
        let is_kinematic = body.is_kinematic();
        let old = if is_kinematic {
            *body.next_position()
        } else {
            *body.position()
        };
        let new = change(old);
        if !new.is_finite() {
        } else if is_kinematic {
            body.set_next_kinematic_position(new);
        } else {
            body.set_position(new, true);
        }
    });
}

/// `edit` also gets the duration of a step.
fn edit(world: &mut World, entity: Entity, edit: impl FnOnce(&mut RigidBody, f32)) {
    if let Some(mut physics) = Physics::current(world) {
        let physics = &mut *physics;
        let handle = physics.objects.get(&entity).and_then(|state| state.body);
        if let Some(body) = handle.and_then(|handle| physics.world.bodies.get_mut(handle)) {
            edit(body, physics.fixed_delta);
        }
    }
}

fn read<R: Default>(world: &mut World, entity: Entity, read: impl FnOnce(&RigidBody) -> R) -> R {
    Physics::current(world)
        .and_then(|physics| {
            let handle = physics.objects.get(&entity)?.body?;
            physics.world.bodies.get(handle).map(read)
        })
        .unwrap_or_default()
}
