//! Functions of 2D physics components that scripts can call.

use engine_scene::{
    ComponentRegistry,
    bevy_ecs::{entity::Entity, world::World},
    glam::Vec2,
    physics_2d::{RIGIDBODY_2D, Rigidbody2D},
};
use rapier2d::{dynamics::RigidBody, math::Rot2};

use crate::root_motion::Movement;

use super::Physics2D;

/// `ForceMode2D.Impulse` in C#: a sudden push, instead of a force that acts during the
/// next step.
const IMPULSE: i32 = 1;

/// Makes the functions of 2D physics components known to scripts.
pub fn register_functions(registry: &mut ComponentRegistry) {
    let Some(rigidbody) = registry.extend::<Rigidbody2D>(RIGIDBODY_2D) else {
        return;
    };
    rigidbody
        .world_function("get_velocity", [], |world: &mut World, entity: Entity| {
            read(world, entity, RigidBody::linvel)
        })
        .world_function(
            "set_velocity",
            ["velocity"],
            |world: &mut World, entity: Entity, velocity: Vec2| {
                edit(world, entity, |body, _| {
                    if velocity.is_finite() && !body.is_fixed() {
                        body.set_linvel(velocity, true);
                    }
                });
            },
        )
        // Angles are in degrees, as everywhere in the 2D physics of Unity.
        .world_function(
            "get_angular_velocity",
            [],
            |world: &mut World, entity: Entity| {
                read(world, entity, |body| body.angvel().to_degrees())
            },
        )
        .world_function(
            "set_angular_velocity",
            ["velocity"],
            |world: &mut World, entity: Entity, velocity: f32| {
                edit(world, entity, |body, _| {
                    if velocity.is_finite() && !body.is_fixed() {
                        body.set_angvel(velocity.to_radians(), true);
                    }
                });
            },
        )
        .world_function(
            "get_point_velocity",
            ["world_point"],
            |world: &mut World, entity: Entity, point: Vec2| {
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
        .world_function("move_rotation", ["angle"], move_rotation)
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

fn duration(mode: i32, delta: f32) -> f32 {
    if mode == IMPULSE { 1.0 } else { delta }
}

fn add_force(world: &mut World, entity: Entity, force: Vec2, mode: i32) {
    edit(world, entity, |body, delta| {
        if force.is_finite() {
            body.apply_impulse(force * duration(mode, delta), true);
        }
    });
}

fn add_torque(world: &mut World, entity: Entity, torque: f32, mode: i32) {
    edit(world, entity, |body, delta| {
        if torque.is_finite() {
            body.apply_torque_impulse(torque * duration(mode, delta), true);
        }
    });
}

fn add_force_at_position(
    world: &mut World,
    entity: Entity,
    force: Vec2,
    position: Vec2,
    mode: i32,
) {
    edit(world, entity, |body, delta| {
        if force.is_finite() && position.is_finite() {
            body.apply_impulse_at_point(force * duration(mode, delta), position, true);
        }
    });
}

fn move_position(world: &mut World, entity: Entity, position: Vec2) {
    if position.is_finite() {
        move_body(world, entity, Some(position), None);
    }
}

/// `angle` is in degrees.
fn move_rotation(world: &mut World, entity: Entity, angle: f32) {
    if angle.is_finite() {
        move_body(world, entity, None, Some(Rot2::new(angle.to_radians())));
    }
}

/// Returns `false` if the object has no Rigidbody2D.
pub(crate) fn apply_movement(world: &mut World, entity: Entity, movement: &Movement) -> bool {
    let (position, angle) = movement.on_plane();
    let mut new = None;
    edit(world, entity, |body, _| {
        let pose = if body.is_kinematic() {
            *body.next_position()
        } else {
            *body.position()
        };
        let rotation = Rot2::new(pose.rotation.angle() + angle);
        if body.is_dynamic() {
            if let Some(velocity) = movement.velocity() {
                let y = if movement.moves_height {
                    velocity.y
                } else {
                    body.linvel().y
                };
                body.set_linvel(Vec2::new(velocity.x, y), true);
            }
            new = Some((None, rotation));
        } else {
            new = Some((Some(pose.translation + position), rotation));
        }
    });
    if let Some((position, rotation)) = new {
        let rotation = (angle.abs() > 1e-6).then_some(rotation);
        if position.is_some() || rotation.is_some() {
            move_body(world, entity, position, rotation);
        }
    }
    new.is_some()
}

fn move_body(world: &mut World, entity: Entity, position: Option<Vec2>, rotation: Option<Rot2>) {
    if let Some(mut physics) = Physics2D::current(world)
        && let Some(handle) = physics.objects.get(&entity).and_then(|state| state.body)
        && let Some(body) = physics.world.bodies.get(handle)
        && !body.is_fixed()
    {
        physics.move_to(handle, position, rotation);
    }
}

/// `edit` also gets the duration of a step.
fn edit(world: &mut World, entity: Entity, edit: impl FnOnce(&mut RigidBody, f32)) {
    if let Some(mut physics) = Physics2D::current(world) {
        let physics = &mut *physics;
        let handle = physics.objects.get(&entity).and_then(|state| state.body);
        if let Some(body) = handle.and_then(|handle| physics.world.bodies.get_mut(handle)) {
            edit(body, physics.fixed_delta);
        }
    }
}

fn read<R: Default>(world: &mut World, entity: Entity, read: impl FnOnce(&RigidBody) -> R) -> R {
    Physics2D::current(world)
        .and_then(|physics| {
            let handle = physics.objects.get(&entity)?.body?;
            physics.world.bodies.get(handle).map(read)
        })
        .unwrap_or_default()
}
