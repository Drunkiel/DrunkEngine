//! Inverse kinematics: bends bones after the animation until hands, feet and heads are where
//! they should be.
//!
//! What it changes is taken back before the next frame, so that it neither adds up nor gets
//! into the way of scripts.

mod solver;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use bevy_ecs::{
    component::Component, entity::Entity, hierarchy::ChildOf, resource::Resource, world::World,
};
use engine_scene::{
    GameObject, ObjectId, ObjectReference, Scene,
    animation::Animator,
    assets::Assets,
    components::Transform,
    engine_assets::animation::HumanBone,
    glam::{Quat, Vec3},
    ik::{ChainIK, FootIK, LookAtIK, TwoBoneIK},
    is_active,
};

use crate::{Animators, binding::find_object};
use solver::{Limb, bend_chain, bend_limb, limit_direction};

/// The character counts as in the air if nothing is this much of a step below it.
const AIR: f32 = 0.5;

/// A question for the ground below a foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundQuery {
    /// What belongs to this object is not ground.
    pub character: Entity,
    pub origin: Vec3,
    pub direction: Vec3,
    pub max_distance: f32,
    /// One bit for every layer.
    pub layers: u32,
}

/// Answers with the closest point and the direction away from the ground.
pub type FindGround<'a> = &'a mut dyn FnMut(&mut World, GroundQuery) -> Option<(Vec3, Vec3)>;

/// What a script wants in one frame, see `OnAnimatorIK`.
#[derive(Clone, Debug, Default)]
pub struct IkGoals {
    /// Of both feet and both hands, each with a weight.
    pub positions: [(Vec3, f32); 4],
    pub rotations: [(Quat, f32); 4],
    /// Points for the knees and elbows.
    pub hints: [(Vec3, f32); 4],
    pub look_at: Vec3,
    pub look_weights: LookWeights,
    pub bones: Vec<(HumanBone, Quat)>,
}

impl IkGoals {
    pub fn is_used(&self) -> bool {
        let mut weights = self.positions.iter().chain(&self.hints).map(|goal| goal.1);
        weights.any(|weight| weight > 0.0)
            || self.rotations.iter().any(|goal| goal.1 > 0.0)
            || self.look_weights.all > 0.0
            || !self.bones.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LookWeights {
    pub all: f32,
    pub body: f32,
    pub head: f32,
    pub eyes: f32,
    /// 0 allows every direction, 1 only straight ahead.
    pub clamp: f32,
}

/// Tip, middle and root of the limbs, in the order of `AvatarIKGoal` in C#.
const LIMBS: [[HumanBone; 3]; 4] = {
    use HumanBone::*;
    [
        [LeftFoot, LeftLowerLeg, LeftUpperLeg],
        [RightFoot, RightLowerLeg, RightUpperLeg],
        [LeftHand, LeftLowerArm, LeftUpperArm],
        [RightHand, RightLowerArm, RightUpperArm],
    ]
};

#[derive(Clone, Copy, Default)]
struct Foot {
    offset: f32,
    normal: Vec3,
}

#[derive(Default)]
struct Feet {
    feet: [Foot; 2],
    hips: f32,
}

/// What inverse kinematics has to remember in a running game.
#[derive(Resource, Default)]
pub struct Ik {
    /// Before and after the last frame.
    changed: Vec<(Entity, Transform, Transform)>,
    /// For every [`LookAtIK`], its bone and which way that looked at the start, in its own
    /// axes.
    forwards: HashMap<Entity, (Entity, Vec3)>,
    feet: HashMap<Entity, Feet>,
    /// Those that components refer to.
    objects: HashMap<ObjectId, Entity>,
    /// Bones by Animator, version of the avatar and bone.
    bones: HashMap<(Entity, u64, HumanBone), Entity>,
}

impl Ik {
    /// Gives the bones the rotations of the animation again. Call at the start of a frame.
    pub fn restore(world: &mut World) {
        let Some(mut ik) = world.get_resource_mut::<Self>() else {
            return;
        };
        for (entity, before, after) in std::mem::take(&mut ik.changed) {
            // Something else may have changed it in the meantime.
            if let Some(mut transform) = world.get_mut::<Transform>(entity)
                && *transform == after
            {
                *transform = before;
            }
        }
    }

    /// Remembers which way the bones of new components look. Call before the animations.
    pub fn prepare(scene: &mut Scene) {
        Self::find_objects(scene);
        let world = scene.world_mut();
        let all: Vec<_> = all::<LookAtIK>(world);
        let Some(ik) = world.get_resource::<Self>() else {
            return;
        };
        let is_known = |entity: &Entity, bone| {
            let known = ik.forwards.get(entity);
            known.is_some_and(|(known, _)| Some(*known) == bone)
        };
        let new: Vec<_> = all
            .into_iter()
            .filter_map(|(entity, look)| {
                let bone = find(world, look.bone);
                if is_known(&entity, bone) {
                    return None;
                }
                let bone = bone?;
                let forward = Transform::world_rotation(world, entity) * Vec3::Z;
                let rotation = Transform::world_rotation(world, bone);
                Some((entity, (bone, rotation.inverse() * forward)))
            })
            .collect();
        if let Some(mut ik) = world.get_resource_mut::<Self>() {
            ik.forwards.extend(new);
        }
    }

    fn find_objects(scene: &mut Scene) {
        let world = scene.world();
        let mut ids: Vec<ObjectId> = Vec::new();
        ids.extend(references::<TwoBoneIK>(world));
        ids.extend(references::<LookAtIK>(world));
        ids.extend(references::<ChainIK>(world));
        ids.extend(references::<FootIK>(world));
        let objects = ids.into_iter();
        let objects = objects
            .filter_map(|id| Some((id, scene.entity(id)?)))
            .collect();
        if let Some(mut ik) = scene.world_mut().get_resource_mut::<Self>() {
            ik.objects = objects;
        }
    }

    /// The object of a bone of the person that an Animator moves.
    pub fn bone(world: &mut World, animator: Entity, bone: HumanBone) -> Option<Entity> {
        let avatar = world.get::<Animator>(animator)?.avatar.0;
        let avatar = world.get_resource::<Assets>()?.avatar(avatar)?;
        let key = (animator, avatar.version, bone);
        if let Some(ik) = world.get_resource::<Self>()
            && let Some(found) = ik.bones.get(&key)
            && world.get::<GameObject>(*found).is_some()
        {
            return Some(*found);
        }
        let found = find_object(world, animator, &avatar.node(bone)?.path)?;
        if let Some(mut ik) = world.get_resource_mut::<Self>() {
            ik.bones.insert(key, found);
        }
        Some(found)
    }

    /// Bends all bones. Call after the animations, once in every frame. `delta` is in
    /// seconds.
    pub fn solve(scene: &mut Scene, delta: f32, find_ground: FindGround) {
        // Scripts may have chosen other targets.
        Self::find_objects(scene);
        let world = scene.world_mut();
        if !world.contains_resource::<Self>() {
            return;
        }
        let mut changes = Changes::default();
        // From the body to the hands, because each moves what comes after it.
        for (entity, feet) in all::<FootIK>(world) {
            place_feet(world, &mut changes, entity, &feet, delta, find_ground);
        }
        let goals = Animators::take_goals(world);
        for (entity, goals) in &goals {
            for (bone, rotation) in &goals.bones {
                if let Some(bone) = Self::bone(world, *entity, *bone) {
                    changes.edit(world, bone, |t| t.set_quaternion(*rotation));
                }
            }
            look_like_goals(world, &mut changes, *entity, goals);
        }
        for (entity, look) in all::<LookAtIK>(world) {
            look_at(world, &mut changes, entity, &look);
        }
        for (_, chain) in all::<ChainIK>(world) {
            solve_chain(world, &mut changes, &chain);
        }
        for (entity, goals) in &goals {
            reach_goals(world, &mut changes, *entity, goals);
        }
        for (entity, limb) in all::<TwoBoneIK>(world) {
            solve_limb(world, &mut changes, entity, &limb);
        }
        let changed = changes.0.into_iter().filter_map(|(entity, before)| {
            let after = *world.get::<Transform>(entity)?;
            Some((entity, before, after))
        });
        let changed = changed.collect();
        if let Some(mut ik) = world.get_resource_mut::<Self>() {
            ik.changed = changed;
        }
    }
}

/// A component that can be switched off.
trait Solver: Component + Clone {
    fn is_on(&self) -> bool;
    fn references(&self) -> Vec<ObjectReference>;
}

macro_rules! solvers {
    ($($type:ty { $($reference:ident),* })*) => {$(
        impl Solver for $type {
            fn is_on(&self) -> bool {
                self.enabled && self.weight > 0.0
            }

            fn references(&self) -> Vec<ObjectReference> {
                vec![$(self.$reference),*]
            }
        }
    )*};
}

solvers! {
    TwoBoneIK { tip, middle, root, target, hint }
    LookAtIK { bone, target }
    ChainIK { tip, target }
    FootIK { left_foot, right_foot, hips }
}

fn references<T: Solver>(world: &World) -> Vec<ObjectId> {
    let components = all::<T>(world).into_iter();
    components
        .flat_map(|(_, component)| component.references())
        .filter_map(ObjectReference::get)
        .collect()
}

/// All active components of a type, always in the same order.
fn all<T: Solver>(world: &World) -> Vec<(Entity, T)> {
    // Queries that do not change the world only see types that were used before.
    let Some(mut query) = world.try_query::<(Entity, &GameObject, &T)>() else {
        return Vec::new();
    };
    let mut found: Vec<_> = query
        .iter(world)
        .filter(|(entity, _, component)| component.is_on() && is_active(world, *entity))
        .map(|(entity, object, component)| (object.id(), entity, component.clone()))
        .collect();
    found.sort_by_key(|(id, ..)| *id);
    let found = found.into_iter();
    found
        .map(|(_, entity, component)| (entity, component))
        .collect()
}

fn find(world: &World, reference: ObjectReference) -> Option<Entity> {
    let found = *world.get_resource::<Ik>()?.objects.get(&reference.get()?)?;
    world.get::<GameObject>(found).map(|_| found)
}

fn parent(world: &World, entity: Entity) -> Option<Entity> {
    Some(world.get::<ChildOf>(entity)?.parent())
}

fn position(world: &World, entity: Entity) -> Vec3 {
    Transform::world_matrix(world, entity).w_axis.truncate()
}

/// The transforms before the first change of a frame.
#[derive(Default)]
struct Changes(HashMap<Entity, Transform>);

impl Changes {
    fn edit(&mut self, world: &mut World, entity: Entity, edit: impl FnOnce(&mut Transform)) {
        if let Some(mut transform) = world.get_mut::<Transform>(entity) {
            self.0.entry(entity).or_insert(*transform);
            edit(&mut transform);
        }
    }

    fn set_rotation(&mut self, world: &mut World, entity: Entity, rotation: Quat) {
        if !rotation.is_finite() {
            return;
        }
        let above = parent(world, entity).map(|parent| Transform::world_rotation(world, parent));
        let above = above.unwrap_or(Quat::IDENTITY);
        self.edit(world, entity, |transform| {
            transform.set_quaternion(above.inverse() * rotation);
        });
    }

    /// Turns an object around itself, along the axes of the world.
    fn turn(&mut self, world: &mut World, entity: Entity, turn: Quat) {
        let rotation = Transform::world_rotation(world, entity);
        self.set_rotation(world, entity, turn * rotation);
    }

    fn set_position(&mut self, world: &mut World, entity: Entity, position: Vec3) {
        if !position.is_finite() {
            return;
        }
        let above = parent(world, entity).map(|parent| Transform::world_matrix(world, parent));
        let local = above.map_or(position, |m| m.inverse().transform_point3(position));
        self.edit(world, entity, |transform| transform.position = local);
    }
}

/// Where the end of an arm or a leg goes.
struct Reach {
    bones: [Entity; 3],
    target: Vec3,
    /// The rotation of the tip afterwards.
    rotation: Quat,
    hint: Option<(Vec3, f32)>,
    bend: Vec3,
}

fn reach(world: &mut World, changes: &mut Changes, reach: &Reach) {
    let [tip, middle, root] = reach.bones;
    let limb = Limb {
        root: position(world, root),
        middle: position(world, middle),
        tip: position(world, tip),
    };
    let Some((upper, lower)) = bend_limb(limb, reach.target, reach.hint, reach.bend) else {
        return;
    };
    let middle_rotation = Transform::world_rotation(world, middle);
    changes.turn(world, root, upper);
    changes.set_rotation(world, middle, lower * middle_rotation);
    changes.set_rotation(world, tip, reach.rotation);
}

/// The Animator that moves an object.
fn animator_above(world: &World, entity: Entity) -> Option<Entity> {
    let above = std::iter::successors(Some(entity), |entity| parent(world, *entity));
    let mut above = above.filter(|entity| world.get::<Animator>(*entity).is_some());
    above.next()
}

/// Knees bend forwards, and elbows backwards.
fn bend_of(world: &mut World, character: Entity, tip: Entity) -> Vec3 {
    let forward = Transform::world_rotation(world, character) * Vec3::Z;
    let animator = animator_above(world, tip);
    let is_hand = animator.is_some_and(|animator| {
        [HumanBone::LeftHand, HumanBone::RightHand]
            .iter()
            .any(|hand| Ik::bone(world, animator, *hand) == Some(tip))
    });
    if is_hand { -forward } else { forward }
}

fn solve_limb(world: &mut World, changes: &mut Changes, entity: Entity, ik: &TwoBoneIK) {
    let Some((tip, target)) = find(world, ik.tip).zip(find(world, ik.target)) else {
        return;
    };
    let middle = find(world, ik.middle).or_else(|| parent(world, tip));
    let root = middle.and_then(|middle| find(world, ik.root).or_else(|| parent(world, middle)));
    let Some((middle, root)) = middle.zip(root) else {
        return;
    };
    let old = position(world, tip);
    let old_rotation = Transform::world_rotation(world, tip);
    let target_rotation = Transform::world_rotation(world, target);
    let weight = |weight: f32| (weight * ik.weight).clamp(0.0, 1.0);
    let hint = find(world, ik.hint);
    let bend = bend_of(world, entity, tip);
    let goal = Reach {
        bones: [tip, middle, root],
        target: old.lerp(position(world, target), weight(ik.position_weight)),
        rotation: old_rotation.slerp(target_rotation, weight(ik.rotation_weight)),
        hint: hint.map(|hint| (position(world, hint), weight(ik.hint_weight))),
        bend,
    };
    reach(world, changes, &goal);
}

fn reach_goals(world: &mut World, changes: &mut Changes, animator: Entity, goals: &IkGoals) {
    for (index, bones) in LIMBS.into_iter().enumerate() {
        let (target, weight) = goals.positions[index];
        let (target_rotation, rotation_weight) = goals.rotations[index];
        let (hint, hint_weight) = goals.hints[index];
        if weight <= 0.0 && rotation_weight <= 0.0 && hint_weight <= 0.0 {
            continue;
        }
        let bones = bones.map(|bone| Ik::bone(world, animator, bone));
        let [Some(tip), Some(middle), Some(root)] = bones else {
            continue;
        };
        let old_rotation = Transform::world_rotation(world, tip);
        let bend = bend_of(world, animator, tip);
        let goal = Reach {
            bones: [tip, middle, root],
            target: position(world, tip).lerp(target, weight.clamp(0.0, 1.0)),
            rotation: old_rotation.slerp(target_rotation, rotation_weight.clamp(0.0, 1.0)),
            hint: (hint_weight > 0.0).then_some((hint, hint_weight)),
            bend,
        };
        reach(world, changes, &goal);
    }
}

fn solve_chain(world: &mut World, changes: &mut Changes, ik: &ChainIK) {
    let Some((tip, target)) = find(world, ik.tip).zip(find(world, ik.target)) else {
        return;
    };
    let length = usize::try_from(ik.chain_length).unwrap_or(0) + 1;
    let above = std::iter::successors(Some(tip), |entity| parent(world, *entity));
    let mut bones: Vec<Entity> = above.take(length).collect();
    bones.reverse();
    let mut points: Vec<Vec3> = bones.iter().map(|bone| position(world, *bone)).collect();
    let weight = ik.weight.clamp(0.0, 1.0);
    let target_position = position(world, tip).lerp(position(world, target), weight);
    let old_rotation = Transform::world_rotation(world, tip);
    let target_rotation = Transform::world_rotation(world, target);
    let iterations = usize::try_from(ik.iterations).unwrap_or(1);
    bend_chain(&mut points, target_position, iterations, ik.tolerance);
    for (index, pair) in bones.windows(2).enumerate() {
        let from = position(world, pair[1]) - position(world, pair[0]);
        let to = points[index + 1] - points[index];
        if let Some((from, to)) = from.try_normalize().zip(to.try_normalize()) {
            changes.turn(world, pair[0], Quat::from_rotation_arc(from, to));
        }
    }
    let part = (ik.rotation_weight * weight).clamp(0.0, 1.0);
    if part > 0.0 {
        changes.set_rotation(world, tip, old_rotation.slerp(target_rotation, part));
    }
}

/// Turns the last of some bones to a point, and those before it with it. `forward` is the
/// direction in which the last one looks, in its own axes.
fn turn_to(
    world: &mut World,
    changes: &mut Changes,
    bones: &[Entity],
    forward: Vec3,
    target: Vec3,
    weight: f32,
    (ahead, max_angle): (Vec3, f32),
) {
    let Some(last) = bones.last() else {
        return;
    };
    let start = Transform::world_rotation(world, *last) * forward;
    let mut wanted: Option<Vec3> = None;
    for (index, bone) in bones.iter().enumerate() {
        let current = Transform::world_rotation(world, *last) * forward;
        let Some(direction) = (target - position(world, *last)).try_normalize() else {
            return;
        };
        let limited = limit_direction(direction, ahead, max_angle);
        let full = Quat::from_rotation_arc(start.normalize(), limited);
        let goal = Quat::IDENTITY.slerp(full, weight.clamp(0.0, 1.0)) * start.normalize();
        let goal = *wanted.insert(goal);
        let turn = Quat::from_rotation_arc(current.normalize(), goal);
        let part = 1.0 / (bones.len() - index) as f32;
        changes.turn(world, *bone, Quat::IDENTITY.slerp(turn, part));
    }
}

fn look_at(world: &mut World, changes: &mut Changes, entity: Entity, ik: &LookAtIK) {
    let Some((bone, target)) = find(world, ik.bone).zip(find(world, ik.target)) else {
        return;
    };
    let known = world.resource::<Ik>().forwards.get(&entity).copied();
    let Some((_, forward)) = known.filter(|(known, _)| *known == bone) else {
        return;
    };
    let count = usize::try_from(ik.chain_length).unwrap_or(1).max(1);
    let above = std::iter::successors(Some(bone), |entity| parent(world, *entity));
    let mut bones: Vec<_> = above
        .take(count)
        .take_while(|bone| *bone != entity)
        .collect();
    bones.reverse();
    let ahead = Transform::world_rotation(world, entity) * Vec3::Z;
    let limit = (ahead, ik.max_angle.to_radians());
    let target = position(world, target);
    turn_to(world, changes, &bones, forward, target, ik.weight, limit);
}

fn look_like_goals(world: &mut World, changes: &mut Changes, animator: Entity, goals: &IkGoals) {
    use HumanBone::*;
    let weights = goals.look_weights;
    if weights.all <= 0.0 {
        return;
    }
    let avatar = world.get::<Animator>(animator).map(|a| a.avatar.0);
    let avatar = avatar.and_then(|avatar| world.get_resource::<Assets>()?.avatar(avatar));
    let Some(avatar) = avatar else {
        return;
    };
    let ahead = Transform::world_rotation(world, animator) * avatar.body * Vec3::Z;
    let limit = (
        ahead,
        (1.0 - weights.clamp.clamp(0.0, 1.0)) * std::f32::consts::PI,
    );
    let groups: [(&[HumanBone], f32); 4] = [
        (&[Spine, Chest, UpperChest], weights.body),
        (&[Neck, Head], weights.head),
        (&[LeftEye], weights.eyes),
        (&[RightEye], weights.eyes),
    ];
    for (bones, weight) in groups {
        let bones: Vec<_> = bones
            .iter()
            .filter_map(|bone| Some((*bone, Ik::bone(world, animator, *bone)?)))
            .collect();
        let Some((last, _)) = bones.last() else {
            continue;
        };
        let Some(node) = avatar.bones[*last as usize] else {
            continue;
        };
        // In a T-pose everybody looks ahead.
        let forward = avatar.rotation(node).inverse() * avatar.body * Vec3::Z;
        let bones: Vec<_> = bones.iter().map(|(_, entity)| *entity).collect();
        let weight = weight * weights.all;
        if weight > 0.0 {
            let target = goals.look_at;
            turn_to(world, changes, &bones, forward, target, weight, limit);
        }
    }
}

fn place_feet(
    world: &mut World,
    changes: &mut Changes,
    entity: Entity,
    ik: &FootIK,
    delta: f32,
    find_ground: FindGround,
) {
    use HumanBone::*;
    let animator = if world.get::<Animator>(entity).is_some() {
        Some(entity)
    } else {
        animator_above(world, entity)
    };
    let bone = |world: &mut World, reference: ObjectReference, bone: HumanBone| {
        find(world, reference).or_else(|| Ik::bone(world, animator?, bone))
    };
    let feet = [(ik.left_foot, LeftFoot), (ik.right_foot, RightFoot)];
    let [Some(left), Some(right)] = feet.map(|(foot, name)| bone(world, foot, name)) else {
        return;
    };
    let hips = bone(world, ik.hips, Hips);
    let base = position(world, entity);
    let step = ik.step_height.max(0.0);
    let mut ground_at = |world: &mut World, point: Vec3| {
        let query = GroundQuery {
            character: entity,
            origin: Vec3::new(point.x, base.y + step, point.z),
            direction: Vec3::NEG_Y,
            max_distance: step * 2.0,
            layers: ik.ground_layers.bits(),
        };
        let (point, normal) = find_ground(world, query)?;
        Some((point.y - base.y, normal))
    };
    let places = [left, right].map(|foot| position(world, foot));
    let grounds = places.map(|place| ground_at(world, place));
    let middle = ground_at(world, base);
    let highest = grounds.iter().chain([&middle]).flatten();
    let highest = highest.map(|ground| ground.0).fold(f32::MIN, f32::max);
    let is_standing = highest > -step * AIR;

    let part = if ik.speed > 0.0 {
        1.0 - (-ik.speed * delta).exp()
    } else {
        1.0
    };
    let mut ik_state = world.resource_mut::<Ik>();
    let state = ik_state.feet.entry(entity).or_insert_with(|| Feet {
        feet: [Foot {
            offset: 0.0,
            normal: Vec3::Y,
        }; 2],
        hips: 0.0,
    });
    for (foot, ground) in state.feet.iter_mut().zip(grounds) {
        let (offset, normal) = ground.filter(|_| is_standing).unwrap_or((0.0, Vec3::Y));
        foot.offset += (offset - foot.offset) * part;
        foot.normal = foot.normal.lerp(normal, part).normalize_or(Vec3::Y);
    }
    let lowest = state.feet[0].offset.min(state.feet[1].offset).min(0.0);
    let lowest = if ik.lower_hips { lowest } else { 0.0 };
    state.hips += (lowest - state.hips) * part;
    let (feet, lowered) = (state.feet, state.hips);

    let weight = ik.weight.clamp(0.0, 1.0);
    let rotations = [left, right].map(|foot| Transform::world_rotation(world, foot));
    if let Some(hips) = hips.filter(|_| lowered.abs() > 1e-5) {
        let place = position(world, hips) + Vec3::Y * lowered * weight;
        changes.set_position(world, hips, place);
    }
    let forward = Transform::world_rotation(world, entity) * Vec3::Z;
    for (index, tip) in [left, right].into_iter().enumerate() {
        let foot = feet[index];
        let is_flat = foot.normal.y > 0.99999;
        if foot.offset.abs() < 1e-5 && lowered.abs() < 1e-5 && is_flat {
            continue;
        }
        let Some(middle) = parent(world, tip) else {
            continue;
        };
        let Some(root) = parent(world, middle) else {
            continue;
        };
        let slope = if ik.rotate_feet {
            Quat::from_rotation_arc(Vec3::Y, foot.normal)
        } else {
            Quat::IDENTITY
        };
        let goal = Reach {
            bones: [tip, middle, root],
            target: places[index] + Vec3::Y * foot.offset * weight,
            rotation: Quat::IDENTITY.slerp(slope, weight) * rotations[index],
            hint: None,
            bend: forward,
        };
        reach(world, changes, &goal);
    }
}
