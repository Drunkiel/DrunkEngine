//! Connects animations with scripts and physics.

use engine_animation::{AnimationOutput, Animators, GroundQuery, Ik, ObjectMotion};
use engine_physics::{Movement, Physics, QueryOptions, RayHit};
use engine_scene::{
    GameObject, ObjectId, Scene,
    bevy_ecs::{
        entity::Entity,
        hierarchy::{ChildOf, Children},
        world::World,
    },
    components::Transform,
    glam::{Mat4, Quat, Vec3},
    physics::{CapsuleCollider, Rigidbody},
};
use engine_scripting::{AnimatorMessage, Scripting};

/// Lets the Animators move their objects, and scripts change the poses.
pub fn finish(scene: &mut Scene, scripting: &mut Scripting, output: &AnimationOutput) {
    let updated = || output.updated.iter().map(|(_, object)| *object);
    let asked = scripting.animator_listeners(scene, updated(), AnimatorMessage::Move);
    for motion in &output.motions {
        if motion.is_applied && !asked.contains(&motion.object) {
            apply(scene, motion);
        }
    }
    scripting.send_animator_message(scene, &asked, AnimatorMessage::Move);
    for motion in &output.motions {
        if asked.contains(&motion.object) && Animators::wants_motion(scene.world(), motion.entity) {
            apply(scene, motion);
        }
    }
    let asked = scripting.animator_listeners(scene, updated(), AnimatorMessage::Ik);
    scripting.send_animator_message(scene, &asked, AnimatorMessage::Ik);
}

fn apply(scene: &mut Scene, motion: &ObjectMotion) {
    let movement = Movement {
        position: motion.position,
        rotation: motion.rotation,
        moves_height: motion.moves_height,
        delta: motion.delta,
    };
    if motion.delta == 0.0 || movement.apply_to_body(scene.world_mut(), motion.entity) {
        return;
    }
    let old = scene.world_matrix(motion.object);
    let (scale, rotation, position) = old.to_scale_rotation_translation();
    let above = scene.parent(motion.object);
    let above = above.map_or(Mat4::IDENTITY, |parent| scene.world_matrix(parent));
    let new = Mat4::from_scale_rotation_translation(
        scale,
        (motion.rotation * rotation).normalize(),
        position + motion.position,
    );
    let local = Transform::from_matrix(above.inverse() * new);
    let is_turning = motion.rotation != Quat::IDENTITY;
    scene.edit_component(motion.object, |transform: &mut Transform| {
        // Not rounded, because many small steps would add up to a wrong distance.
        transform.position = (above.inverse() * new).w_axis.truncate();
        if is_turning {
            transform.rotation = local.rotation;
        }
    });
}

/// Bends the bones that have to reach something. `delta` is in seconds.
pub fn solve_ik(scene: &mut Scene, delta: f32) {
    Ik::solve(scene, delta, &mut find_ground);
}

fn find_ground(world: &mut World, query: GroundQuery) -> Option<(Vec3, Vec3)> {
    let options = QueryOptions {
        layers: query.layers,
        include_triggers: false,
    };
    let hits = Physics::raycast_all(
        world,
        query.origin,
        query.direction,
        query.max_distance,
        options,
    );
    // The character often has a collider around its feet.
    let body = body_of(world, query.character);
    let is_ground = |hit: &RayHit| !contains(world, body, ObjectId::from_raw(hit.object));
    let hit = hits.into_iter().find(is_ground)?;
    Some((hit.point, hit.normal))
}

/// The object with everything that belongs to a character: the closest one with a Rigidbody,
/// or with a capsule around it.
fn body_of(world: &World, character: Entity) -> Entity {
    let above = |entity: &Entity| world.get::<ChildOf>(*entity).map(ChildOf::parent);
    let above: Vec<Entity> = std::iter::successors(Some(character), above).collect();
    let find = |has: fn(&World, Entity) -> bool| {
        let mut above = above.iter().copied();
        above.find(|entity| has(world, *entity))
    };
    find(|world, entity| world.get::<Rigidbody>(entity).is_some())
        .or_else(|| find(|world, entity| world.get::<CapsuleCollider>(entity).is_some()))
        .unwrap_or(character)
}

fn contains(world: &World, root: Entity, id: ObjectId) -> bool {
    let mut open = vec![root];
    while let Some(entity) = open.pop() {
        if world
            .get::<GameObject>(entity)
            .is_some_and(|o| o.id() == id)
        {
            return true;
        }
        if let Some(children) = world.get::<Children>(entity) {
            open.extend(children.iter());
        }
    }
    false
}
