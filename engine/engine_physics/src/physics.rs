use std::collections::BTreeMap;

use engine_scene::{
    ChangeReader, GameObject, ObjectId, StructureChanges,
    bevy_ecs::{
        change_detection::{Mut, Tick},
        entity::{Entity, hash_map::EntityHashMap},
        hierarchy::ChildOf,
        query::{With, Without},
        resource::Resource,
        world::World,
    },
    glam::Vec3,
    physics::COLLIDERS,
};
use rapier3d::{
    dynamics::{RigidBodyBuilder, RigidBodyHandle},
    geometry::ColliderHandle,
    pipeline::PhysicsWorld,
};

use crate::{
    CollisionMessage, Messages, PhysicsConfig,
    bodies::Body,
    events::{Collector, Pair},
    joints::Joint,
    shapes::ShapeCache,
    sync::Queries,
};

/// What physics knows about an object.
pub(crate) struct ObjectState {
    pub id: ObjectId,
    pub body: Option<RigidBodyHandle>,
    pub colliders: [Option<ColliderHandle>; COLLIDERS.len()],
    pub joints: Vec<Joint>,
    /// What the scripts of the object want to know.
    pub messages: Messages,
    /// The scale that the shapes were made for.
    pub scale: Vec3,
    /// The last synchronization that read the whole object.
    pub sync: u64,
}

/// The simulation of a running game. Exists only while the game runs.
///
/// Every fixed step of the game calls [`step`](Self::step), and every frame ends
/// with [`show`](Self::show).
#[derive(Resource)]
pub struct Physics {
    pub(crate) config: PhysicsConfig,
    pub(crate) fixed_delta: f32,
    // Boxed, because functions take the resource out of the world for a moment.
    pub(crate) world: Box<PhysicsWorld>,
    pub(crate) objects: EntityHashMap<ObjectState>,
    pub(crate) entities: BTreeMap<ObjectId, Entity>,
    pub(crate) shapes: ShapeCache,

    /// By the index of their handles.
    pub(crate) bodies: Vec<Option<Body>>,
    /// Indices of bodies whose objects have to be moved.
    pub(crate) moving: Vec<u32>,
    /// Indices of bodies below other bodies, parents first.
    pub(crate) nested: Vec<u32>,
    /// Joints that are not connected to a body are attached to this one.
    pub(crate) fixed_body: RigidBodyHandle,
    pub(crate) jointed: Vec<Entity>,

    pub(crate) listeners: BTreeMap<String, Messages>,
    pub(crate) collector: Collector,
    pub(crate) touching: BTreeMap<Pair, bool>,
    pub(crate) messages: Vec<CollisionMessage>,

    pub(crate) structure: ChangeReader,
    pub(crate) queries: Queries,
    pub(crate) last_sync: Tick,
    pub(crate) sync_count: u64,
    pub(crate) step_count: u64,
    /// Bodies whose colliders have changed.
    pub(crate) changed_mass: Vec<RigidBodyHandle>,
    /// Bodies or joints were added or removed.
    pub(crate) links_changed: bool,
}

impl Physics {
    /// Starts to simulate the objects of a world. `listeners` are the classes of
    /// scripts that receive messages.
    pub fn start(
        world: &mut World,
        config: PhysicsConfig,
        fixed_delta: f32,
        listeners: BTreeMap<String, Messages>,
    ) {
        Self::stop(world);
        let structure = StructureChanges::start(world);
        let mut simulation = Box::new(PhysicsWorld::new());
        let fixed_body = simulation.insert_body(RigidBodyBuilder::fixed());
        simulation.gravity = config.gravity;
        simulation.integration_parameters.dt = fixed_delta;
        simulation.integration_parameters.num_solver_iterations = config.solver_iterations;
        let mut physics = Self {
            config,
            fixed_delta,
            world: simulation,
            objects: EntityHashMap::default(),
            entities: BTreeMap::new(),
            shapes: ShapeCache::default(),
            bodies: Vec::new(),
            moving: Vec::new(),
            nested: Vec::new(),
            fixed_body,
            jointed: Vec::new(),
            listeners: Messages::only_3d(listeners),
            collector: Collector::default(),
            touching: BTreeMap::new(),
            messages: Vec::new(),
            structure,
            queries: Queries::new(world),
            last_sync: world.change_tick(),
            sync_count: 0,
            step_count: 0,
            changed_mass: Vec::new(),
            links_changed: false,
        };
        let roots: Vec<_> = world
            .query_filtered::<Entity, (With<GameObject>, Without<ChildOf>)>()
            .iter(world)
            .collect();
        physics.read_objects(world, roots);
        world.insert_resource(physics);
        // Changes from now on are newer than what was just read.
        world.increment_change_tick();
    }

    pub fn stop(world: &mut World) {
        if let Some(physics) = world.remove_resource::<Self>() {
            StructureChanges::stop(world, physics.structure);
        }
    }

    /// Settings can change while the game runs.
    pub fn configure(&mut self, config: PhysicsConfig, fixed_delta: f32) {
        self.fixed_delta = fixed_delta;
        self.world.integration_parameters.dt = fixed_delta;
        if self.config == config {
            return;
        }
        self.world.gravity = config.gravity;
        self.world.integration_parameters.num_solver_iterations = config.solver_iterations;
        let has_other_layers = self.config.has_other_layers(&config);
        self.config = config;
        if has_other_layers {
            self.update_layers();
        }
    }

    /// Reads what has changed in the world, and simulates one fixed step. The
    /// objects are moved if `write_objects` is set; [`show`](Self::show) does it too.
    pub fn step(world: &mut World, write_objects: bool) -> Vec<CollisionMessage> {
        Self::scope(world, |world, physics| {
            physics.sync(world);
            physics.step_count += 1;
            physics.world.step_with_events(&(), &physics.collector);
            physics.read_poses();
            if write_objects {
                physics.write_poses(world, None);
            }
            physics.collect_messages();
            std::mem::take(&mut physics.messages)
        })
        .unwrap_or_default()
    }

    /// Shows interpolated objects between the last two steps. `fraction` is how much
    /// of the time until the next step has passed.
    pub fn show(world: &mut World, fraction: f32) {
        Self::scope(world, |world, physics| {
            // Otherwise positions that scripts have set would be lost.
            physics.sync(world);
            physics.write_poses(world, Some(fraction));
        });
    }

    /// Moves objects to where the last step has left them, for scripts that run
    /// before the next one.
    pub fn hide_interpolation(world: &mut World) {
        Self::scope(world, |world, physics| {
            physics.sync(world);
            physics.write_poses(world, None);
        });
    }

    /// Reads what has changed in the world. Otherwise this happens in every step.
    pub fn sync_transforms(world: &mut World) {
        Self::scope(world, |world, physics| physics.sync(world));
    }

    pub fn gravity(&self) -> Vec3 {
        self.world.gravity
    }

    /// Stays until the settings change or the game ends.
    pub fn set_gravity(&mut self, gravity: Vec3) {
        if gravity.is_finite() && gravity != self.world.gravity {
            self.world.gravity = gravity;
            self.world.wake_up_all(true);
        }
    }

    /// The number of bodies that are not asleep.
    pub fn active_bodies(&self) -> usize {
        self.world.islands.num_active_bodies()
    }

    /// The simulation with all objects that exist now, if the game is running. Much
    /// faster than [`scope`](Self::scope), because the resource stays in the world.
    pub(crate) fn current(world: &mut World) -> Option<Mut<'_, Self>> {
        let reader = world.get_resource::<Self>()?.structure;
        let changes = world.get_resource::<StructureChanges>();
        if changes.is_some_and(|changes| !changes.is_empty(reader)) {
            Self::scope(world, |world, physics| physics.sync_structure(world));
        }
        world.get_resource_mut()
    }

    /// Calls `run` with the simulation, if the game is running.
    pub(crate) fn scope<R>(
        world: &mut World,
        run: impl FnOnce(&mut World, &mut Self) -> R,
    ) -> Option<R> {
        world.try_resource_scope(|world, mut physics| run(world, &mut physics))
    }
}
