//! Physics in two dimensions, for [`engine_scene::physics_2d`].
//!
//! Works like the simulation for 3D and has the same order: `sync` reads the scene,
//! `bodies` moves the objects, `events` sends messages. The code is separate, because
//! the types of `rapier2d` and `rapier3d` have nothing in common for the compiler, and
//! because the behaviour follows that of Unity, which differs between the two.

mod bodies;
mod events;
mod functions;
mod queries;
mod sync;

use std::collections::BTreeMap;

use engine_project::sections::Physics2DSettings;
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
    glam::Vec2,
    physics_2d::{COLLIDERS_2D, Collider2D},
};
use rapier2d::{
    dynamics::RigidBodyHandle,
    geometry::{ColliderHandle, Group, InteractionGroups, InteractionTestMode},
    pipeline::PhysicsWorld,
};

use crate::{
    CollisionMessage, Messages,
    config::{LayerMasks, layer_masks},
};
use bodies::{Body, Target};
use events::{Collector, Pair};
pub(crate) use functions::apply_movement;
pub use functions::register_functions;
pub use queries::{QueryOptions2D, QueryShape2D};
use sync::Queries;

#[derive(Clone, Debug, PartialEq)]
pub struct Physics2DConfig {
    pub gravity: Vec2,
    pub solver_iterations: usize,
    layer_masks: LayerMasks,
}

impl Physics2DConfig {
    pub fn new(settings: &Physics2DSettings) -> Self {
        Self {
            gravity: Vec2::from_array(settings.gravity.map(|value| value as f32)),
            solver_iterations: settings.solver_iterations.max(1) as usize,
            layer_masks: layer_masks(&settings.ignored_layers),
        }
    }

    fn groups(&self, layer: u8) -> InteractionGroups {
        let layer = usize::from(layer).min(self.layer_masks.len() - 1);
        InteractionGroups::new(
            Group::from_bits_retain(1 << layer),
            Group::from_bits_retain(self.layer_masks[layer]),
            InteractionTestMode::And,
        )
    }
}

impl Default for Physics2DConfig {
    fn default() -> Self {
        Self::new(&Physics2DSettings::default())
    }
}

/// What physics knows about an object.
struct ObjectState {
    id: ObjectId,
    body: Option<RigidBodyHandle>,
    /// With what they were made from.
    colliders: [Option<(ColliderHandle, Collider2D)>; COLLIDERS_2D.len()],
    /// What the scripts of the object want to know.
    messages: Messages,
    /// The scale that the shapes were made for.
    scale: Vec2,
    /// The last synchronization that read the whole object.
    sync: u64,
}

/// The 2D simulation of a running game. Used like [`Physics`](crate::Physics).
#[derive(Resource)]
pub struct Physics2D {
    config: Physics2DConfig,
    fixed_delta: f32,
    // Boxed, because functions take the resource out of the world for a moment.
    world: Box<PhysicsWorld>,
    objects: EntityHashMap<ObjectState>,

    /// By the index of their handles.
    bodies: Vec<Option<Body>>,
    /// Indices of bodies whose objects have to be moved.
    moving: Vec<u32>,
    /// Indices of bodies below other bodies, parents first.
    nested: Vec<u32>,
    /// Where scripts want bodies to be after the next step.
    targets: Vec<Target>,

    listeners: BTreeMap<String, Messages>,
    collector: Collector,
    touching: BTreeMap<Pair, bool>,
    messages: Vec<CollisionMessage>,

    structure: ChangeReader,
    queries: Queries,
    last_sync: Tick,
    sync_count: u64,
    step_count: u64,
    /// Bodies whose colliders have changed.
    changed_mass: Vec<RigidBodyHandle>,
    /// Bodies were added or removed, or are below others now.
    depth_changed: bool,
}

impl Physics2D {
    /// Starts to simulate the objects of a world. `listeners` are the classes of
    /// scripts that receive messages.
    pub fn start(
        world: &mut World,
        config: Physics2DConfig,
        fixed_delta: f32,
        listeners: BTreeMap<String, Messages>,
    ) {
        Self::stop(world);
        let structure = StructureChanges::start(world);
        let mut simulation = Box::new(PhysicsWorld::new());
        simulation.gravity = config.gravity;
        simulation.integration_parameters.dt = fixed_delta;
        simulation.integration_parameters.num_solver_iterations = config.solver_iterations;
        let mut physics = Self {
            config,
            fixed_delta,
            world: simulation,
            objects: EntityHashMap::default(),
            bodies: Vec::new(),
            moving: Vec::new(),
            nested: Vec::new(),
            targets: Vec::new(),
            listeners: Messages::only_2d(listeners),
            collector: Collector::default(),
            touching: BTreeMap::new(),
            messages: Vec::new(),
            structure,
            queries: Queries::new(world),
            last_sync: world.change_tick(),
            sync_count: 0,
            step_count: 0,
            changed_mass: Vec::new(),
            depth_changed: false,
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
    pub fn configure(&mut self, config: Physics2DConfig, fixed_delta: f32) {
        self.fixed_delta = fixed_delta;
        self.world.integration_parameters.dt = fixed_delta;
        if self.config == config {
            return;
        }
        self.world.gravity = config.gravity;
        self.world.integration_parameters.num_solver_iterations = config.solver_iterations;
        let has_other_layers = self.config.layer_masks != config.layer_masks;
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
            if physics.objects.is_empty() && physics.touching.is_empty() {
                return Vec::new();
            }
            physics.step_count += 1;
            let targets = physics.start_moves();
            physics.world.step_with_events(&(), &physics.collector);
            physics.finish_moves(targets);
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

    pub fn gravity(&self) -> Vec2 {
        self.world.gravity
    }

    /// Stays until the settings change or the game ends.
    pub fn set_gravity(&mut self, gravity: Vec2) {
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
    fn current(world: &mut World) -> Option<Mut<'_, Self>> {
        let reader = world.get_resource::<Self>()?.structure;
        let changes = world.get_resource::<StructureChanges>();
        if changes.is_some_and(|changes| !changes.is_empty(reader)) {
            Self::scope(world, |world, physics| physics.sync_structure(world));
        }
        world.get_resource_mut()
    }

    /// Calls `run` with the simulation, if the game is running.
    fn scope<R>(world: &mut World, run: impl FnOnce(&mut World, &mut Self) -> R) -> Option<R> {
        world.try_resource_scope(|world, mut physics| run(world, &mut physics))
    }
}
