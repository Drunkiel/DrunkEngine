use std::{collections::HashMap, sync::Arc};

use bevy_ecs::{entity::Entity, resource::Resource, world::World};
use engine_scene::{
    ComponentRegistry, GameObject, ObjectId, Scene,
    animation::{Animator, AnimatorUpdateMode},
    assets::Assets,
    engine_assets::animation::ClipEvent,
    is_active,
};
use serde_json::Value;

use crate::{ScriptValue, instance::Instance};

/// Calls a method of the scripts on an object.
#[derive(Clone, Debug, PartialEq)]
pub struct EventMessage {
    pub object: ObjectId,
    pub event: ClipEvent,
}

/// What scripts have to know after a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimationOutput {
    pub values: Vec<ScriptValue>,
    pub events: Vec<EventMessage>,
}

/// The values that fields of scripts have in the code, by class and field. Scenes only
/// contain the others.
#[derive(Resource, Clone, Debug, Default)]
pub struct ScriptDefaults(pub HashMap<String, HashMap<String, Value>>);

impl ScriptDefaults {
    pub fn get(&self, class: &str, field: &str) -> Option<Value> {
        self.0.get(class)?.get(field).cloned()
    }
}

/// The Animators of the running game.
#[derive(Resource)]
pub struct Animators {
    registry: Arc<ComponentRegistry>,
    instances: HashMap<Entity, Instance>,
}

impl Animators {
    /// Call when the game starts.
    pub fn start(scene: &mut Scene, defaults: ScriptDefaults) {
        let registry = scene.registry().clone();
        let world = scene.world_mut();
        world.insert_resource(defaults);
        world.insert_resource(Self {
            registry,
            instances: HashMap::new(),
        });
    }

    /// Call when the game ends.
    pub fn stop(world: &mut World) {
        world.remove_resource::<Self>();
        world.remove_resource::<ScriptDefaults>();
    }

    /// Advances the Animators after Update of scripts, except for those that belong to
    /// physics. `unscaled_delta` is without the time scale. Both are in seconds.
    pub fn update(world: &mut World, delta: f32, unscaled_delta: f32) -> AnimationOutput {
        Self::advance(world, |mode| match mode {
            AnimatorUpdateMode::Normal => Some(delta),
            AnimatorUpdateMode::UnscaledTime => Some(unscaled_delta),
            AnimatorUpdateMode::Physics => None,
        })
    }

    /// Advances the Animators that belong to physics. Call before every step.
    pub fn fixed_update(world: &mut World, delta: f32) -> AnimationOutput {
        Self::advance(world, |mode| {
            (mode == AnimatorUpdateMode::Physics).then_some(delta)
        })
    }

    fn advance(
        world: &mut World,
        delta_of: impl Fn(AnimatorUpdateMode) -> Option<f32>,
    ) -> AnimationOutput {
        let mut output = AnimationOutput::default();
        if !world.contains_resource::<Self>() {
            return output;
        }
        let animators: Vec<_> = world
            .query::<(Entity, &Animator, &GameObject)>()
            .iter(world)
            .filter_map(|(entity, animator, object)| {
                Some((
                    entity,
                    *animator,
                    object.id(),
                    delta_of(animator.update_mode)?,
                ))
            })
            .collect();
        for (entity, animator, object, delta) in animators {
            if !is_active(world, entity) {
                // It starts again when it becomes active.
                if let Some(mut animators) = world.get_resource_mut::<Self>() {
                    animators.instances.remove(&entity);
                }
                continue;
            }
            if !animator.enabled {
                continue;
            }
            Self::with(world, entity, |world, instance| {
                instance.update(delta * animator.speed, object, &mut output.events);
                instance.write(world, &mut output.values);
            });
        }
        if let Some(mut animators) = world.remove_resource::<Self>() {
            animators
                .instances
                .retain(|entity, _| world.get::<Animator>(*entity).is_some());
            world.insert_resource(animators);
        }
        output
    }

    /// Calls `run` with the instance of an Animator, which is made if necessary. `None` if
    /// the game is not running, or without a controller.
    pub(crate) fn with<R>(
        world: &mut World,
        entity: Entity,
        run: impl FnOnce(&mut World, &mut Instance) -> R,
    ) -> Option<R> {
        let animator = *world.get::<Animator>(entity)?;
        let assets = world.resource::<Assets>().clone();
        let controller = assets.controller(animator.controller.0);
        let mut animators = world.get_resource_mut::<Self>()?;
        let registry = animators.registry.clone();
        let old = animators.instances.remove(&entity);
        // Stays as it is if the file cannot be read any more.
        let controller = controller?.clone();
        let mut instance = match old {
            Some(old)
                if old.controller.id == controller.id && !old.is_outdated(&assets, &controller) =>
            {
                old
            }
            Some(mut old) => {
                old.restore(world);
                let mut new = Instance::new(world, entity, registry, &assets, controller);
                if new.controller.id == old.controller.id {
                    new.keep_state_of(&old);
                }
                new
            }
            None => Instance::new(world, entity, registry, &assets, controller),
        };
        let result = run(world, &mut instance);
        world
            .get_resource_mut::<Self>()?
            .instances
            .insert(entity, instance);
        Some(result)
    }

    /// Looks up the objects of an Animator again, after objects were added or renamed.
    pub(crate) fn rebind(world: &mut World, entity: Entity) {
        let Some(mut animators) = world.get_resource_mut::<Self>() else {
            return;
        };
        if let Some(mut old) = animators.instances.remove(&entity) {
            old.restore(world);
            Self::with(world, entity, |_, new| {
                if new.controller.id == old.controller.id {
                    new.keep_state_of(&old);
                }
            });
        }
    }

    /// The instance of an object, for looking at it.
    pub(crate) fn get(world: &World, entity: Entity) -> Option<&Instance> {
        world.get_resource::<Self>()?.instances.get(&entity)
    }

    /// What each layer of an Animator does now, and the values of its parameters. `None`
    /// while the game is stopped.
    pub fn status(world: &World, entity: Entity) -> Option<(Vec<crate::LayerStatus>, Vec<f32>)> {
        let instance = Self::get(world, entity)?;
        let count = instance.controller.data.parameters.len();
        let parameters = (0..count).map(|index| instance.parameter(index));
        Some((instance.status(), parameters.collect()))
    }

    /// Changes a parameter from outside of the game, by its position.
    pub fn set_parameter(world: &mut World, entity: Entity, index: usize, value: f32) {
        Self::with(world, entity, |_, instance| {
            if index < instance.controller.data.parameters.len() {
                instance.set_parameter(index, value);
            }
        });
    }
}
