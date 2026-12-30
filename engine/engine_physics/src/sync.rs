//! Keeps the bodies and colliders like the components of the world.

use engine_scene::{
    GameObject, ObjectId, StructureChanges,
    assets::Assets,
    bevy_ecs::{
        change_detection::{DetectChanges, Ref, Tick},
        component::Component,
        entity::Entity,
        hierarchy::{ChildOf, Children},
        query::QueryState,
        world::World,
    },
    components::Transform,
    glam::{Mat4, Vec3},
    physics::{
        BoxCollider, COLLIDERS, CapsuleCollider, Collider, CollisionDetectionMode, FixedJoint,
        HingeJoint, MeshCollider, Rigidbody, RigidbodyInterpolation, SphereCollider, SpringJoint,
    },
    scripts_of,
};
use rapier3d::{
    dynamics::{LockedAxes, MassProperties, RigidBodyBuilder, RigidBodyHandle, RigidBodyType},
    geometry::{ActiveCollisionTypes, ColliderBuilder, ColliderHandle, SharedShape},
    math::Pose,
    pipeline::ActiveEvents,
};

use crate::{
    Messages,
    bodies::{Body, TOLERANCE, index, is_same_rotation},
    events::entity as entity_of,
    physics::{ObjectState, Physics},
};

/// Declares `Queries` for these components.
macro_rules! queries {
    ($($field:ident: $component:ty),* $(,)?) => {
        /// Finds changed components.
        pub struct Queries {
            transform: $crate::sync::ComponentQuery<engine_scene::components::Transform>,
            $($field: $crate::sync::ComponentQuery<$component>,)*
        }

        impl Queries {
            pub fn new(world: &mut engine_scene::bevy_ecs::world::World) -> Self {
                Self {
                    transform: world.query(),
                    $($field: world.query(),)*
                }
            }

            /// Entities with a changed physics component.
            fn components(
                &mut self,
                world: &engine_scene::bevy_ecs::world::World,
                since: &$crate::sync::Since,
            ) -> Vec<engine_scene::bevy_ecs::entity::Entity> {
                let mut result = Vec::new();
                $(since.collect(&mut self.$field, world, &mut result);)*
                result
            }
        }
    };
}
pub(crate) use queries;

pub(crate) type ComponentQuery<T> = QueryState<(Entity, Ref<'static, T>)>;

queries! {
    rigidbody: Rigidbody,
    box_collider: BoxCollider,
    sphere_collider: SphereCollider,
    capsule_collider: CapsuleCollider,
    mesh_collider: MeshCollider,
    fixed_joint: FixedJoint,
    hinge_joint: HingeJoint,
    spring_joint: SpringJoint,
}

/// The time since the last synchronization.
pub(crate) struct Since {
    pub last: Tick,
    pub now: Tick,
}

impl Since {
    pub fn collect<T: Component>(
        &self,
        query: &mut ComponentQuery<T>,
        world: &World,
        result: &mut Vec<Entity>,
    ) {
        result.extend(query.iter(world).filter_map(|(entity, component)| {
            component
                .last_changed()
                .is_newer_than(self.last, self.now)
                .then_some(entity)
        }));
    }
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

impl Physics {
    /// Reads what has changed since the last time.
    pub(crate) fn sync(&mut self, world: &mut World) {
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
            let has_new_body = world.get::<Rigidbody>(entity).is_some()
                && state.is_none_or(|state| state.body.is_none());
            let above = self.above(world, entity);
            // A new body also gets the colliders below it.
            self.read_object(world, entity, above, has_new_body);
        }
        let mut moved = Vec::new();
        since.collect(&mut self.queries.transform, world, &mut moved);
        for entity in moved {
            let above = self.above(world, entity);
            self.move_object(world, entity, above);
        }
        self.finish_sync(world);
        self.last_sync = since.now;
        world.increment_change_tick();
    }

    /// Reads only objects that were created, removed, or moved in the hierarchy.
    /// Costs nothing if there are none.
    pub(crate) fn sync_structure(&mut self, world: &mut World) {
        let changes = match world.get_resource_mut::<StructureChanges>() {
            Some(mut changes) if !changes.is_empty(self.structure) => changes.take(self.structure),
            _ => return,
        };
        self.sync_count += 1;
        self.read_objects(world, changes);
    }

    pub(crate) fn read_objects(&mut self, world: &World, entities: Vec<Entity>) {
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
                        pose: pose(Transform::world_matrix(world, entity)).0,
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

    /// Makes the body, colliders and joints of an object like its components.
    fn read_object(&mut self, world: &World, entity: Entity, above: Above, with_children: bool) {
        let Some(object) = world.get::<GameObject>(entity) else {
            return;
        };
        let matrix = above.matrix * local_matrix(world, entity);
        let is_active = above.is_active && object.active;
        let (pose, scale) = pose(matrix);

        let mut state = self.objects.remove(&entity).unwrap_or_else(|| ObjectState {
            id: object.id(),
            body: None,
            colliders: [None; COLLIDERS.len()],
            joints: Vec::new(),
            messages: Messages::NONE,
            scale,
            sync: 0,
        });
        state.sync = self.sync_count;
        state.scale = scale;
        state.messages = self.messages_of(world, entity);

        let depth = above.owner.map_or(0, |owner| owner.depth);
        let rigidbody = world.get::<Rigidbody>(entity).filter(|_| is_active);
        self.read_body(entity, &mut state, rigidbody, pose, depth);
        let owner = match state.body {
            Some(handle) => Some(Owner {
                handle,
                pose,
                depth: depth + 1,
            }),
            None => above.owner,
        };
        for kind in 0..COLLIDERS.len() {
            let data = is_active
                .then(|| Collider::read(world, entity, kind, scale))
                .flatten();
            let user_data = u128::from(entity.to_bits()) | (kind as u128) << 64;
            let data = data.map(|data| (self.shape(world, &data, owner), data));
            self.read_collider(&mut state, kind, data, object.layer, pose, owner, user_data);
        }
        self.read_joints(world, entity, &mut state);

        let is_used = state.body.is_some()
            || state.colliders.iter().any(Option::is_some)
            || !state.joints.is_empty();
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
        entity: Entity,
        state: &mut ObjectState,
        rigidbody: Option<&Rigidbody>,
        pose: Pose,
        depth: u32,
    ) {
        let Some(rigidbody) = rigidbody else {
            if let Some(handle) = state.body.take() {
                // Also removes its colliders. Those of objects below it are read again.
                self.world.remove_body(handle);
                self.remove_body_state(handle, state.id);
            }
            return;
        };
        let handle = match state.body {
            Some(handle) => handle,
            None => {
                let builder = RigidBodyBuilder::dynamic()
                    .pose(pose)
                    .user_data(u128::from(entity.to_bits()));
                let handle = self.world.insert_body(builder);
                state.body = Some(handle);
                self.entities.insert(state.id, entity);
                self.links_changed = true;
                self.changed_mass.push(handle);
                let slot = index(handle);
                if self.bodies.len() <= slot {
                    self.bodies.resize_with(slot + 1, || None);
                }
                self.bodies[slot] = Some(Body {
                    entity,
                    previous: pose,
                    current: pose,
                    shown: pose,
                    interpolate: true,
                    depth: 0,
                    step: 0,
                    is_moving: false,
                    is_settled: false,
                });
                handle
            }
        };
        if let Some(Some(body)) = self.bodies.get_mut(index(handle)) {
            body.interpolate = rigidbody.interpolation == RigidbodyInterpolation::Interpolate;
            if body.depth != depth {
                body.depth = depth;
                self.links_changed = true;
            }
        }
        if let Some(body) = self.world.bodies.get_mut(handle) {
            let body_type = if rigidbody.is_kinematic {
                RigidBodyType::KinematicPositionBased
            } else {
                RigidBodyType::Dynamic
            };
            if body.body_type() != body_type {
                body.set_body_type(body_type, true);
            }
            body.set_linear_damping(rigidbody.drag.max(0.0));
            body.set_angular_damping(rigidbody.angular_drag.max(0.0));
            let gravity = if rigidbody.use_gravity { 1.0 } else { 0.0 };
            body.set_gravity_scale(gravity, true);
            body.enable_ccd(rigidbody.collision_detection == CollisionDetectionMode::Continuous);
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
                (
                    rigidbody.freeze_position_z,
                    LockedAxes::TRANSLATION_LOCKED_Z,
                ),
                (rigidbody.freeze_rotation_x, LockedAxes::ROTATION_LOCKED_X),
                (rigidbody.freeze_rotation_y, LockedAxes::ROTATION_LOCKED_Y),
                (rigidbody.freeze_rotation_z, LockedAxes::ROTATION_LOCKED_Z),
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

    fn remove_body_state(&mut self, handle: RigidBodyHandle, id: ObjectId) {
        self.entities.remove(&id);
        let slot = index(handle);
        if let Some(body) = self.bodies.get_mut(slot).and_then(Option::take)
            && body.is_moving
        {
            // Another body may get the same index.
            self.moving.retain(|index| *index as usize != slot);
        }
        self.links_changed = true;
    }

    fn shape(
        &mut self,
        world: &World,
        collider: &Collider,
        owner: Option<Owner>,
    ) -> (SharedShape, Pose) {
        let body = owner.and_then(|owner| self.world.bodies.get(owner.handle));
        let is_moving = body.is_some_and(|body| body.is_dynamic());
        self.shapes
            .shape(collider, is_moving, world.resource::<Assets>())
    }

    #[allow(clippy::too_many_arguments, reason = "only called above")]
    fn read_collider(
        &mut self,
        state: &mut ObjectState,
        kind: usize,
        data: Option<((SharedShape, Pose), Collider)>,
        layer: u8,
        pose: Pose,
        owner: Option<Owner>,
        user_data: u128,
    ) {
        // Colliders disappear together with their body.
        let existing = state.colliders[kind]
            .and_then(|handle| Some((handle, self.world.colliders.get(handle)?.parent())));
        let parent = owner.map(|owner| owner.handle);
        let existing = match (existing, &data) {
            (Some((handle, old_parent)), Some(_)) if old_parent == parent => Some(handle),
            (Some((handle, old_parent)), _) => {
                self.remove_collider(handle, old_parent);
                None
            }
            (None, _) => None,
        };
        state.colliders[kind] = None;
        let Some(((shape, offset), data)) = data else {
            return;
        };
        if let Some(parent) = parent {
            self.changed_mass.push(parent);
        }
        let world_pose = pose * offset;
        let position = owner.map_or(world_pose, |owner| owner.pose.inv_mul(&world_pose));
        let groups = self.config.groups(layer);
        let events = self.events_for(state.messages, owner);

        let handle = match existing {
            Some(handle) => {
                if let Some(collider) = self.world.colliders.get_mut(handle) {
                    collider.set_shape(shape);
                    if parent.is_some() {
                        collider.set_position_wrt_parent(position);
                    } else {
                        collider.set_position(position);
                    }
                    collider.set_sensor(data.is_trigger);
                    collider.set_friction(data.friction);
                    collider.set_restitution(data.bounciness);
                    collider.set_collision_groups(groups);
                    collider.set_active_events(events);
                    collider.set_active_collision_types(collision_types(data.is_trigger));
                }
                handle
            }
            None => {
                let builder = ColliderBuilder::new(shape)
                    .position(position)
                    .sensor(data.is_trigger)
                    .friction(data.friction)
                    .restitution(data.bounciness)
                    .collision_groups(groups)
                    .active_events(events)
                    .active_collision_types(collision_types(data.is_trigger))
                    // The mass is that of the Rigidbody.
                    .mass(0.0)
                    .user_data(user_data);
                self.world.insert_collider(builder, parent)
            }
        };
        self.update_bounds(handle);
        state.colliders[kind] = Some(handle);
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
    fn events_for(&self, messages: Messages, owner: Option<Owner>) -> ActiveEvents {
        let of_owner = owner
            .and_then(|owner| self.world.bodies.get(owner.handle))
            .and_then(|body| self.objects.get(&entity_of(body.user_data)))
            .map_or(Messages::NONE, |state| state.messages);
        if messages == Messages::NONE && of_owner == Messages::NONE {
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
        let (pose, scale) = pose(matrix);
        let mut owner = above.owner;
        if let Some(state) = self.objects.get(&entity) {
            // Objects that were just read are where they should be, but their bodies
            // are not: those only get a position when they are created.
            let is_scaled = !state.scale.abs_diff_eq(scale, TOLERANCE);
            if let Some(handle) = state.body {
                self.move_body(handle, pose);
                owner = Some(Owner {
                    handle,
                    pose,
                    depth: above.owner.map_or(0, |owner| owner.depth) + 1,
                });
            }
            if is_scaled {
                self.read_object(world, entity, above, false);
            } else {
                self.move_colliders(world, entity, pose, scale, owner);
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

    fn move_body(&mut self, handle: RigidBodyHandle, pose: Pose) {
        let Some(Some(state)) = self.bodies.get_mut(index(handle)) else {
            return;
        };
        if !state.follow(pose) {
            return;
        }
        let pose = state.current;
        if let Some(body) = self.world.bodies.get_mut(handle) {
            if body.is_kinematic() {
                // Pushes what is in the way during the next step.
                body.set_next_kinematic_position(pose);
            } else {
                body.set_position(pose, true);
            }
        }
    }

    /// Colliders of a body move with it, unless their object was moved relative to
    /// the body.
    fn move_colliders(
        &mut self,
        world: &World,
        entity: Entity,
        pose: Pose,
        scale: Vec3,
        owner: Option<Owner>,
    ) {
        let Some(handles) = self.objects.get(&entity).map(|state| state.colliders) else {
            return;
        };
        for (kind, handle) in handles.into_iter().enumerate() {
            let Some(handle) = handle else { continue };
            let Some(data) = Collider::read(world, entity, kind, scale) else {
                continue;
            };
            let world_pose = pose * self.shape(world, &data, owner).1;
            let position = owner.map_or(world_pose, |owner| owner.pose.inv_mul(&world_pose));
            let Some(collider) = self.world.colliders.get(handle) else {
                continue;
            };
            let old = collider
                .position_wrt_parent()
                .unwrap_or(collider.position());
            if is_same(old, &position) {
                continue;
            }
            if let Some(collider) = self.world.colliders.get_mut(handle) {
                if let Some(owner) = owner {
                    collider.set_position_wrt_parent(position);
                    self.changed_mass.push(owner.handle);
                } else {
                    collider.set_position(position);
                }
            }
            if owner.is_none() {
                self.update_bounds(handle);
            }
        }
    }

    /// Removes an object that does not exist any more.
    fn forget(&mut self, entity: Entity) {
        let Some(state) = self.objects.remove(&entity) else {
            return;
        };
        for handle in state.colliders.into_iter().flatten() {
            if let Some(collider) = self.world.colliders.get(handle) {
                let parent = collider.parent();
                self.remove_collider(handle, parent);
            }
        }
        if let Some(handle) = state.body {
            self.world.remove_body(handle);
            self.remove_body_state(handle, state.id);
        }
        if !state.joints.is_empty() {
            self.jointed.retain(|jointed| *jointed != entity);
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
        if self.links_changed {
            self.links_changed = false;
            self.nested.clear();
            for (index, body) in self.bodies.iter().enumerate() {
                if body.as_ref().is_some_and(|body| body.depth > 0) {
                    self.nested.push(index as u32);
                }
            }
            let depth = |index: &u32| self.bodies[*index as usize].as_ref().map(|b| b.depth);
            self.nested.sort_by_key(depth);
            self.connect_joints();
        }
    }

    /// Distributes the mass of a Rigidbody over the volume of its colliders.
    fn update_mass(&mut self, world: &World, handle: RigidBodyHandle) {
        let Some(body) = self.world.bodies.get(handle) else {
            return;
        };
        let entity = entity_of(body.user_data);
        let Some(rigidbody) = world.get::<Rigidbody>(entity) else {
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
            // Without colliders it behaves like a ball with a radius of one meter.
            sum = MassProperties::new(Vec3::ZERO, mass, Vec3::splat(0.4 * mass));
        }
        if let Some(body) = self.world.bodies.get_mut(handle) {
            body.set_additional_mass_properties(sum, true);
            body.recompute_mass_properties_from_colliders(&self.world.colliders);
        }
    }

    /// Applies the settings to all colliders.
    pub(crate) fn update_layers(&mut self) {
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

/// The position and rotation, and the scale.
fn pose(matrix: Mat4) -> (Pose, Vec3) {
    let (scale, rotation, position) = matrix.to_scale_rotation_translation();
    if rotation.is_finite() {
        (Pose::from_parts(position, rotation.normalize()), scale)
    } else {
        // An object with a scale of zero has no rotation.
        (Pose::from_translation(position), scale)
    }
}

fn is_same(a: &Pose, b: &Pose) -> bool {
    a.translation.abs_diff_eq(b.translation, TOLERANCE) && is_same_rotation(a.rotation, b.rotation)
}
