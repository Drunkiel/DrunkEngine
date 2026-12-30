//! Functions of the Animator that scripts can call.

use bevy_ecs::{entity::Entity, world::World};
use engine_scene::{
    ComponentRegistry,
    animation::{ANIMATOR, Animator},
};

use crate::{
    Animators, StateInfo,
    instance::{Instance, name_hash},
};

/// A parameter is given by its name, or by the hash of it.
trait ParameterName {
    fn matches(&self, name: &str) -> bool;
    fn describe(&self) -> String;
}

impl ParameterName for String {
    fn matches(&self, name: &str) -> bool {
        self == name
    }

    fn describe(&self) -> String {
        format!("`{self}`")
    }
}

impl ParameterName for i32 {
    fn matches(&self, name: &str) -> bool {
        *self == name_hash(name)
    }

    fn describe(&self) -> String {
        format!("with the hash {self}")
    }
}

fn read(world: &mut World, entity: Entity, name: &impl ParameterName) -> f32 {
    with_parameter(world, entity, name, |instance, index| {
        instance.parameter(index)
    })
    .unwrap_or(0.0)
}

fn write(world: &mut World, entity: Entity, name: &impl ParameterName, value: f32) {
    with_parameter(world, entity, name, |instance, index| {
        instance.set_parameter(index, value);
    });
}

fn with_parameter<R>(
    world: &mut World,
    entity: Entity,
    name: &impl ParameterName,
    run: impl FnOnce(&mut Instance, usize) -> R,
) -> Option<R> {
    let result = Animators::with(world, entity, |_, instance| {
        let index = instance.find_parameter(|other| name.matches(other));
        match index {
            Some(index) => Some(run(instance, index)),
            None => {
                let controller = &instance.controller.name;
                log::warn!(
                    "the animator controller `{controller}` has no parameter {}",
                    name.describe()
                );
                None
            }
        }
    });
    result.flatten()
}

fn layer_index(layer: i32) -> usize {
    usize::try_from(layer).unwrap_or(usize::MAX)
}

/// Makes the functions of Animators known to scripts.
pub fn register_functions(registry: &mut ComponentRegistry) {
    let Some(mut animator) = registry.extend::<Animator>(ANIMATOR) else {
        return;
    };
    // Once for names, and once for their hashes.
    macro_rules! parameters {
        ($($name:ty),*) => {$(
            animator = animator
                .world_function("get_float", ["name"], |world: &mut World, e: Entity, name: $name| {
                    read(world, e, &name)
                })
                .world_function("set_float", ["name", "value"],
                    |world: &mut World, e: Entity, name: $name, value: f32| {
                        write(world, e, &name, value);
                    })
                .world_function("get_integer", ["name"],
                    |world: &mut World, e: Entity, name: $name| read(world, e, &name) as i32)
                .world_function("set_integer", ["name", "value"],
                    |world: &mut World, e: Entity, name: $name, value: i32| {
                        write(world, e, &name, value as f32);
                    })
                .world_function("get_bool", ["name"],
                    |world: &mut World, e: Entity, name: $name| read(world, e, &name) != 0.0)
                .world_function("set_bool", ["name", "value"],
                    |world: &mut World, e: Entity, name: $name, value: bool| {
                        write(world, e, &name, f32::from(u8::from(value)));
                    })
                .world_function("set_trigger", ["name"],
                    |world: &mut World, e: Entity, name: $name| write(world, e, &name, 1.0))
                .world_function("reset_trigger", ["name"],
                    |world: &mut World, e: Entity, name: $name| write(world, e, &name, 0.0));
        )*};
    }
    parameters!(String, i32);
    animator
        .world_function("rebind", [], |world: &mut World, entity: Entity| {
            Animators::rebind(world, entity);
        })
        .world_function(
            "is_in_transition",
            ["layer_index"],
            |world: &mut World, entity: Entity, layer: i32| {
                let result = Animators::with(world, entity, |_, instance| {
                    instance.is_in_transition(layer_index(layer))
                });
                result.unwrap_or(false)
            },
        )
        .world_function(
            "get_layer_weight",
            ["layer_index"],
            |world: &mut World, entity: Entity, layer: i32| {
                let result = Animators::with(world, entity, |_, instance| {
                    instance.layer_weight(layer_index(layer))
                });
                result.flatten().unwrap_or(0.0)
            },
        )
        .world_function(
            "set_layer_weight",
            ["layer_index", "weight"],
            |world: &mut World, entity: Entity, layer: i32, weight: f32| {
                Animators::with(world, entity, |_, instance| {
                    instance.set_layer_weight(layer_index(layer), weight);
                });
            },
        )
        .world_function(
            "get_layer_index",
            ["layer_name"],
            |world: &mut World, entity: Entity, name: String| {
                let result = Animators::with(world, entity, |_, instance| {
                    let mut layers = instance.controller.data.layers.iter();
                    layers.position(|layer| layer.name == name)
                });
                result.flatten().map_or(-1, |index| index as i32)
            },
        )
        .world_function(
            "get_layer_name",
            ["layer_index"],
            |world: &mut World, entity: Entity, layer: i32| {
                let result = Animators::with(world, entity, |_, instance| {
                    let layer = instance.controller.data.layers.get(layer_index(layer));
                    layer.map(|layer| layer.name.clone())
                });
                result.flatten().unwrap_or_default()
            },
        );
}

/// How a script changes to a state.
#[derive(Clone, Copy, Debug)]
pub enum StateChange {
    /// At once, at this time, where 1 is the end of the motion. `None` for the start, or to
    /// go on if the state is active already.
    Play(Option<f32>),
    CrossFade {
        duration: f32,
        /// Whether the duration is in seconds, and not a part of the current motion.
        is_fixed: bool,
        /// Where in the next motion it begins, from 0 to 1.
        offset: f32,
    },
}

impl Animators {
    /// Changes to a state with this hash of its name. A negative `layer` stands for the
    /// first layer that has such a state. Returns whether there is one.
    pub fn change_state(
        world: &mut World,
        entity: Entity,
        layer: i32,
        hash: i32,
        change: StateChange,
    ) -> bool {
        let result = Self::with(world, entity, |_, instance| {
            let Some((layer, state)) = instance.find_state(layer, hash) else {
                return false;
            };
            match change {
                StateChange::Play(time) => instance.play(layer, state, time),
                StateChange::CrossFade {
                    duration,
                    is_fixed,
                    offset,
                } => instance.cross_fade(layer, state, duration, is_fixed, offset),
            }
            true
        });
        result.unwrap_or(false)
    }

    pub fn has_state(world: &mut World, entity: Entity, layer: i32, hash: i32) -> bool {
        let result = Self::with(world, entity, |_, instance| {
            instance.find_state(layer, hash).is_some()
        });
        result.unwrap_or(false)
    }

    /// The current state of a layer, or the next one during a transition.
    pub fn state_info(
        world: &mut World,
        entity: Entity,
        layer: i32,
        next: bool,
    ) -> Option<StateInfo> {
        Self::with(world, entity, |_, instance| {
            instance.state_info(layer_index(layer), next)
        })
        .flatten()
    }
}
