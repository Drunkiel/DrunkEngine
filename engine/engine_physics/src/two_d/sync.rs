//! Keeps the bodies and colliders like the components of the world.

use engine_scene::{
    GameObject, StructureChanges,
    bevy_ecs::{
        entity::Entity,
        hierarchy::{ChildOf, Children},
        world::World,
    },
    components::Transform,
    glam::{Mat4, Vec2},
    physics::COLLIDERS,
    physics_2d::{
        BoxCollider2D, COLLIDERS_2D, CapsuleCollider2D, CircleCollider2D, Collider2D,
        ColliderShape2D, CollisionDetectionMode2D, Placement2D, Rigidbody2D,
        RigidbodyInterpolation2D, RigidbodyType2D,
    },
    scripts_of,
};
use rapier2d::{
    dynamics::{
        CoefficientCombineRule, LockedAxes, MassProperties, RigidBodyBuilder, RigidBodyHandle,
        RigidBodyType,
    },
    geometry::{ActiveCollisionTypes, ColliderBuilder, ColliderHandle, SharedShape},
    math::{Pose, Rot2},
    pipeline::ActiveEvents,
};

use super::{
    ObjectState, Physics2D,
    bodies::{Body, index, is_same_rotation},
    events::entity as entity_of,
};
use crate::{Messages, bodies::TOLERANCE, sync::Since};

/// Rapier cannot work with shapes without a size.
const MIN_SIZE: f32 = 1e-4;

crate::sync::queries! {
    rigidbody: Rigidbody2D,
    box_collider: BoxCollider2D,
    circle_collider: CircleCollider2D,
    capsule_collider: CapsuleCollider2D,
}

/// The body that a collider belongs to.
#[derive(Clone, Copy)]
struct Owner {
    handle: RigidBodyHandle,
    /// Where the object of the body is in the scene. The body itself can be
    /// somewhere else because of interpolation.
    pose: Pose,
    depth: u32,
}

/// What an object gets from the objects above it.
#[derive(Clone, Copy)]
struct Above {
    matrix: Mat4,
    is_active: bool,
    owner: Option<Owner>,
}

impl Physics2D {
    /// Reads what has changed since the last time.
    pub fn sync(&mut self, world: &mut World) {
        let since = Since {
            last: self.last_sync,
            now: world.change_tick(),
        };
        self.sync_count += 1;
        self.sync_structure(world);

        for entity in self.queries.components(world, &since) {
            let state = self.objects.get(&entity);
            if state.is_some_and(|state| state.sync == self.sync_count) {
                continue;
            }
            let has_new_body = world.get::<Rigidbody2D>(entity).is_some()
                && state.is_none_or(|state| state.body.is_none());
            let above = self.above(world, entity);
            // A new body also gets the colliders below it.
            self.read_object(world, entity, above, has_new_body);
        }
        // Scenes without 2D physics should not pay for it.
        if !self.objects.is_empty() {
            let mut moved = Vec::new();
            since.collect(&mut self.queries.transform, world, &mut moved);
            for entity in moved {
                let above = self.above(world, entity);
                self.move_object(world, entity, above);
            }
        }
        self.finish_sync(world);
        self.last_sync = since.now;
        world.increment_change_tick();
    }

    /// Reads only objects that were created, removed, or moved in the hierarchy.
    /// Costs nothing if there are none.
    pub fn sync_structure(&mut self, world: &mut World) {
        let changes = match world.get_resource_mut::<StructureChanges>() {
            Some(mut changes) if !changes.is_empty(self.structure) => changes.take(self.structure),
            _ => return,
        };
        self.sync_count += 1;
        self.read_objects(world, changes);
    }

    pub fn read_objects(&mut self, world: &World, entities: Vec<Entity>) {
        for entity in entities {
            if world.get::<GameObject>(entity).is_none() {
                self.forget(entity);
            } else if self
                .objects
                .get(&entity)
                .is_none_or(|state| state.sync != self.sync_count)
            {
                let above = self.above(world, entity);
                self.read_object(world, entity, above, true);
            }
        }
        self.finish_sync(world);
    }

    fn above(&self, world: &World, entity: Entity) -> Above {
        let mut above = Above {
            matrix: Mat4::IDENTITY,
            is_active: true,
            owner: None,
        };
        let Some(parent) = world.get::<ChildOf>(entity).map(ChildOf::parent) else {
            return above;
        };
        above.matrix = Transform::world_matrix(world, parent);
        let mut depth = 0;
        let mut current = Some(parent);
        while let Some(entity) = current {
            let object = world.get::<GameObject>(entity);
            above.is_active &= object.is_some_and(|object| object.active);
            if let Some(handle) = self.objects.get(&entity).and_then(|state| state.body) {
                depth += 1;
                if above.owner.is_none() {
                    above.owner = Some(Owner {
                        handle,
                        pose: pose(&Placement2D::new(Transform::world_matrix(world, entity))),
                        depth: 0,
                    });
                }
            }
            current = world.get::<ChildOf>(entity).map(ChildOf::parent);
        }
        if let Some(owner) = &mut above.owner {
            owner.depth = depth;
        }
        above
    }

    /// Makes the body and colliders of an object like its components.
    fn read_object(&mut self, world: &World, entity: Entity, above: Above, with_children: bool) {
        let Some(object) = world.get::<GameObject>(entity) else {
            return;
        };
        let matrix = above.matrix * local_matrix(world, entity);
        let is_active = above.is_active && object.active;
        let placement = Placement2D::new(matrix);
        let (pose, scale) = (pose(&placement), placement.scale);

        let mut state = self.objects.remove(&entity).unwrap_or_else(|| ObjectState {
            id: object.id(),
            body: None,
            colliders: [None; COLLIDERS_2D.len()],
            messages: Messages::NONE,
            scale,
            sync: 0,
        });
        state.sync = self.sync_count;
        state.scale = scale;

        let depth = above.owner.map_or(0, |owner| owner.depth);
        let rigidbody = world.get::<Rigidbody2D>(entity).filter(|_| is_active);
        self.read_body(world, entity, &mut state, rigidbody, pose, depth);
        let owner = match state.body {
            Some(handle) => Some(Owner {
                handle,
                pose,
                depth: depth + 1,
            }),
            None => above.owner,
        };
        let data: [_; COLLIDERS_2D.len()] = std::array::from_fn(|kind| {
            Collider2D::read(world, entity, kind, scale).filter(|_| is_active)
        });
        let is_used = state.body.is_some() || data.iter().any(Option::is_some);
        if is_used {
            state.messages = self.messages_of(world, entity);
        }
        let events = self.events_for(&state, above.owner);
        for (kind, data) in data.into_iter().enumerate() {
            // Continues after the numbers of the 3D colliders.
            let number = (COLLIDERS.len() + kind) as u128;
            let user_data = u128::from(entity.to_bits()) | number << 64;
            self.read_collider(
                &mut state.colliders[kind],
                data,
                (object.layer, events, user_data),
                pose,
                owner,
            );
        }
        if is_used {
            self.objects.insert(entity, state);
        }
        if with_children && let Some(children) = world.get::<Children>(entity) {
            let above = Above {
                matrix,
                is_active,
                owner,
            };
            for child in children {
                self.read_object(world, *child, above, true);
            }
        }
    }

    fn read_body(
        &mut self,
        world: &World,
        entity: Entity,
        state: &mut ObjectState,
        rigidbody: Option<&Rigidbody2D>,
        pose: Pose,
        depth: u32,
    ) {
        let Some(rigidbody) = rigidbody else {
            if let Some(handle) = state.body.take() {
                // Also removes its colliders. Those of objects below it are read again.
                self.world.remove_body(handle);
                self.remove_body_state(handle);
            }
            return;
        };
        let body_type = match rigidbody.body_type {
            RigidbodyType2D::Dynamic => RigidBodyType::Dynamic,
            RigidbodyType2D::Kinematic => RigidBodyType::KinematicVelocityBased,
            RigidbodyType2D::Static => RigidBodyType::Fixed,
        };
        let handle = match state.body {
            Some(handle) => handle,
            None => {
                let builder = RigidBodyBuilder::new(body_type)
                    .pose(pose)
                    .user_data(u128::from(entity.to_bits()));
                let handle = self.world.insert_body(builder);
                state.body = Some(handle);
                self.depth_changed = true;
                self.changed_mass.push(handle);
                let slot = index(handle);
                if self.bodies.len() <= slot {
                    self.bodies.resize_with(slot + 1, || None);
                }
                let mut body = Body::new(entity, pose, depth);
                body.set_tilt(world);
                self.bodies[slot] = Some(body);
                handle
            }
        };
        if let Some(Some(body)) = self.bodies.get_mut(index(handle)) {
            body.interpolate = rigidbody.interpolation == RigidbodyInterpolation2D::Interpolate;
            if body.depth != depth {
                body.depth = depth;
                self.depth_changed = true;
            }
        }
        if let Some(body) = self.world.bodies.get_mut(handle) {
            if body.body_type() != body_type {
                body.set_body_type(body_type, true);
                if body_type == RigidBodyType::Fixed {
                    body.set_linvel(Vec2::ZERO, false);
                    body.set_angvel(0.0, false);
                }
            }
            body.set_linear_damping(rigidbody.drag.max(0.0));
            body.set_angular_damping(rigidbody.angular_drag.max(0.0));
            body.set_gravity_scale(rigidbody.gravity_scale, true);
            body.enable_ccd(rigidbody.collision_detection == CollisionDetectionMode2D::Continuous);
            let mut locked = LockedAxes::empty();
            for (is_locked, axis) in [
                (
                    rigidbody.freeze_position_x,
                    LockedAxes::TRANSLATION_LOCKED_X,
                ),
                (
                    rigidbody.freeze_position_y,
                    LockedAxes::TRANSLATION_LOCKED_Y,
                ),
                (rigidbody.freeze_rotation, LockedAxes::ROTATION_LOCKED),
            ] {
                locked.set(axis, is_locked);
            }
            if body.locked_axes() != locked {
                body.set_locked_axes(locked, true);
            }
            let mass = rigidbody.mass.max(1e-4);
            if (body.mass() - mass).abs() > mass * 1e-4 {
                self.changed_mass.push(handle);
            }
        }
    }

    fn remove_body_state(&mut self, handle: RigidBodyHandle) {
        let slot = index(handle);
        if let Some(body) = self.bodies.get_mut(slot).and_then(Option::take)
            && body.is_moving
        {
            // Another body may get the same index.
            self.moving.retain(|index| *index as usize != slot);
        }
        self.depth_changed = true;
    }

    fn read_collider(
        &mut self,
        slot: &mut Option<(ColliderHandle, Collider2D)>,
        data: Option<Collider2D>,
        (layer, events, user_data): (u8, ActiveEvents, u128),
        pose: Pose,
        owner: Option<Owner>,
    ) {
        // Colliders disappear together with their body.
        let existing = slot.take().and_then(|(handle, old)| {
            Some((handle, old, self.world.colliders.get(handle)?.parent()))
        });
        let parent = owner.map(|owner| owner.handle);
        let existing = match (existing, &data) {
            (Some((handle, old, old_parent)), Some(_)) if old_parent == parent => {
                Some((handle, old))
            }
            (Some((handle, _, old_parent)), _) => {
                self.remove_collider(handle, old_parent);
                None
            }
            (None, _) => None,
        };
        let Some(data) = data else {
            return;
        };
        let position = collider_pose(&data, pose, owner);
        let groups = self.config.groups(layer);
        let types = collision_types(data.is_trigger);

        let handle = match existing {
            Some((handle, old)) => {
                if let Some(collider) = self.world.colliders.get_mut(handle) {
                    // Contacts start again with another shape. An object that is only
                    // mirrored often has the same.
                    let has_changed = old.shape != data.shape || old.is_trigger != data.is_trigger;
                    if has_changed {
                        collider.set_shape(shape(&data));
                        collider.set_sensor(data.is_trigger);
                        collider.set_active_collision_types(types);
                    }
                    let old_position = *collider
                        .position_wrt_parent()
                        .unwrap_or(collider.position());
                    let has_moved = !is_same(&old_position, &position);
                    if has_moved {
                        if parent.is_some() {
                            collider.set_position_wrt_parent(position);
                        } else {
                            collider.set_position(position);
                        }
                    }
                    if has_changed || has_moved {
                        self.changed_mass.extend(parent);
                    }
                    collider.set_friction(data.friction);
                    collider.set_restitution(data.bounciness);
                    if collider.collision_groups() != groups {
                        collider.set_collision_groups(groups);
                    }
                    collider.set_active_events(events);
                }
                handle
            }
            None => {
                self.changed_mass.extend(parent);
                let builder = ColliderBuilder::new(shape(&data))
                    .position(position)
                    .sensor(data.is_trigger)
                    .friction(data.friction)
                    .friction_combine_rule(CoefficientCombineRule::GeometricMean)
                    .restitution(data.bounciness)
                    .restitution_combine_rule(CoefficientCombineRule::Max)
                    .collision_groups(groups)
                    .active_events(events)
                    .active_collision_types(types)
                    // The mass is that of the Rigidbody.
                    .mass(0.0)
                    .user_data(user_data);
                self.world.insert_collider(builder, parent)
            }
        };
        self.update_bounds(handle);
        *slot = Some((handle, data));
    }

    fn remove_collider(&mut self, handle: ColliderHandle, parent: Option<RigidBodyHandle>) {
        self.world.remove_collider(handle);
        self.changed_mass.extend(parent);
    }

    /// Makes the new place of a collider known to queries before the next step.
    fn update_bounds(&mut self, handle: ColliderHandle) {
        if let Some(collider) = self.world.colliders.get(handle) {
            let bounds = collider.compute_aabb();
            let parameters = &self.world.integration_parameters;
            self.world.broad_phase.set_aabb(parameters, handle, bounds);
        }
    }

    /// Only colliders that a script listens to create events.
    fn events_for(&self, state: &ObjectState, owner: Option<Owner>) -> ActiveEvents {
        let of_owner = owner
            .filter(|_| state.body.is_none())
            .and_then(|owner| self.world.bodies.get(owner.handle))
            .and_then(|body| self.objects.get(&entity_of(body.user_data)))
            .map_or(Messages::NONE, |state| state.messages);
        if state.messages == Messages::NONE && of_owner == Messages::NONE {
            ActiveEvents::empty()
        } else {
            ActiveEvents::COLLISION_EVENTS
        }
    }

    fn messages_of(&self, world: &World, entity: Entity) -> Messages {
        scripts_of(world, entity)
            .iter()
            .filter_map(|script| self.listeners.get(&script.class))
            .fold(Messages::NONE, |all, messages| all | *messages)
    }

    /// Follows a changed transform of an object or one above it.
    fn move_object(&mut self, world: &World, entity: Entity, above: Above) {
        let matrix = above.matrix * local_matrix(world, entity);
        let mut owner = above.owner;
        if let Some(state) = self.objects.get(&entity) {
            let placement = Placement2D::new(matrix);
            let (pose, scale) = (pose(&placement), placement.scale);
            // Objects that were just read are where they should be, but their bodies
            // are not: those only get a position when they are created.
            let is_scaled = !state.scale.abs_diff_eq(scale, TOLERANCE);
            if let Some(handle) = state.body {
                self.move_body(world, handle, pose);
                owner = Some(Owner {
                    handle,
                    pose,
                    depth: above.owner.map_or(0, |owner| owner.depth) + 1,
                });
            }
            if is_scaled {
                self.read_object(world, entity, above, false);
            } else {
                self.move_colliders(entity, pose, owner);
            }
        }
        if let Some(children) = world.get::<Children>(entity) {
            let above = Above {
                matrix,
                is_active: true,
                owner,
            };
            for child in children {
                self.move_object(world, *child, above);
            }
        }
    }

    fn move_body(&mut self, world: &World, handle: RigidBodyHandle, pose: Pose) {
        let Some(Some(state)) = self.bodies.get_mut(index(handle)) else {
            return;
        };
        let has_moved = state.follow(pose);
        state.set_tilt(world);
        if !has_moved {
            return;
        }
        let pose = state.current;
        if let Some(body) = self.world.bodies.get_mut(handle) {
            if body.is_kinematic() {
                // Pushes what is in the way during the next step.
                self.move_to(handle, Some(pose.translation), Some(pose.rotation));
            } else {
                body.set_position(pose, true);
            }
        }
    }

    /// Colliders of a body move with it, unless their object was moved relative to
    /// the body.
    fn move_colliders(&mut self, entity: Entity, pose: Pose, owner: Option<Owner>) {
        let Some(colliders) = self.objects.get(&entity).map(|state| state.colliders) else {
            return;
        };
        for (handle, data) in colliders.into_iter().flatten() {
            let position = collider_pose(&data, pose, owner);
            let Some(collider) = self.world.colliders.get_mut(handle) else {
                continue;
            };
            let old = collider
                .position_wrt_parent()
                .unwrap_or(collider.position());
            if is_same(old, &position) {
                continue;
            }
            if let Some(owner) = owner {
                collider.set_position_wrt_parent(position);
                self.changed_mass.push(owner.handle);
            } else {
                collider.set_position(position);
                self.update_bounds(handle);
            }
        }
    }

    /// Removes an object that does not exist any more.
    fn forget(&mut self, entity: Entity) {
        let Some(state) = self.objects.remove(&entity) else {
            return;
        };
        for (handle, _) in state.colliders.into_iter().flatten() {
            if let Some(collider) = self.world.colliders.get(handle) {
                let parent = collider.parent();
                self.remove_collider(handle, parent);
            }
        }
        if let Some(handle) = state.body {
            self.world.remove_body(handle);
            self.remove_body_state(handle);
        }
    }

    /// Does what has to wait until all objects are read.
    fn finish_sync(&mut self, world: &World) {
        if !self.changed_mass.is_empty() {
            let mut handles = std::mem::take(&mut self.changed_mass);
            handles.sort_unstable_by_key(|handle| index(*handle));
            handles.dedup();
            for handle in handles {
                self.update_mass(world, handle);
            }
        }
        if self.depth_changed {
            self.depth_changed = false;
            self.nested.clear();
            for (index, body) in self.bodies.iter().enumerate() {
                if body.as_ref().is_some_and(|body| body.depth > 0) {
                    self.nested.push(index as u32);
                }
            }
            let depth = |index: &u32| self.bodies[*index as usize].as_ref().map(|b| b.depth);
            self.nested.sort_by_key(depth);
        }
    }

    /// Distributes the mass of a Rigidbody over the area of its colliders.
    fn update_mass(&mut self, world: &World, handle: RigidBodyHandle) {
        let Some(body) = self.world.bodies.get(handle) else {
            return;
        };
        let entity = entity_of(body.user_data);
        let Some(rigidbody) = world.get::<Rigidbody2D>(entity) else {
            return;
        };
        let mass = rigidbody.mass.max(1e-4);
        let mut sum = MassProperties::default();
        for collider in body.colliders() {
            if let Some(collider) = self.world.colliders.get(*collider)
                && !collider.is_sensor()
                && let Some(position) = collider.position_wrt_parent()
            {
                sum += collider.shape().mass_properties(1.0).transform_by(position);
            }
        }
        if sum.mass() > 0.0 {
            sum.set_mass(mass, true);
        } else {
            // Without colliders it behaves like a disc with a radius of one meter.
            sum = MassProperties::new(Vec2::ZERO, mass, 0.5 * mass);
        }
        if let Some(body) = self.world.bodies.get_mut(handle) {
            body.set_additional_mass_properties(sum, true);
            body.recompute_mass_properties_from_colliders(&self.world.colliders);
        }
    }

    /// Applies the settings to all colliders.
    pub fn update_layers(&mut self) {
        for (_, collider) in self.world.colliders.iter_mut() {
            let layer = collider
                .collision_groups()
                .memberships
                .bits()
                .trailing_zeros();
            collider.set_collision_groups(self.config.groups(layer as u8));
        }
    }
}

fn shape(collider: &Collider2D) -> SharedShape {
    match collider.shape {
        ColliderShape2D::Box { half_size } => {
            let half = half_size.max(Vec2::splat(MIN_SIZE));
            SharedShape::cuboid(half.x, half.y)
        }
        ColliderShape2D::Circle { radius } => SharedShape::ball(radius.max(MIN_SIZE)),
        ColliderShape2D::Capsule { end, radius } => {
            SharedShape::capsule(-end, end, radius.max(MIN_SIZE))
        }
    }
}

/// Relative to the body, or in the world without one.
fn collider_pose(collider: &Collider2D, object: Pose, owner: Option<Owner>) -> Pose {
    let pose = object * Pose::from_translation(collider.offset);
    owner.map_or(pose, |owner| owner.pose.inv_mul(&pose))
}

/// Triggers also find objects that physics does not move.
fn collision_types(is_trigger: bool) -> ActiveCollisionTypes {
    let mut types = ActiveCollisionTypes::default();
    if is_trigger {
        types |= ActiveCollisionTypes::KINEMATIC_FIXED | ActiveCollisionTypes::KINEMATIC_KINEMATIC;
    }
    types
}

fn local_matrix(world: &World, entity: Entity) -> Mat4 {
    world
        .get::<Transform>(entity)
        .map_or(Mat4::IDENTITY, Transform::matrix)
}

fn pose(placement: &Placement2D) -> Pose {
    Pose::from_parts(placement.position, Rot2::new(placement.angle))
}

fn is_same(a: &Pose, b: &Pose) -> bool {
    a.translation.abs_diff_eq(b.translation, TOLERANCE) && is_same_rotation(a.rotation, b.rotation)
}
