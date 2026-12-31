//! Functions of the Animator that scripts can call.

use bevy_ecs::{entity::Entity, world::World};
use engine_scene::{
    ComponentBuilder, ComponentRegistry, GameObject,
    animation::{ANIMATOR, Animator},
    assets::Assets,
    components::Transform,
    engine_assets::animation::HumanBone,
    glam::{Quat, Vec3},
};

use crate::{
    Animators, Ik, StateInfo,
    ik::{IkGoals, LookWeights},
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

type Builder<'a> = ComponentBuilder<'a, Animator>;

/// Something about the Animator, or the default if it has no controller.
fn get<R: Default>(world: &mut World, entity: Entity, read: impl FnOnce(&Instance) -> R) -> R {
    Animators::with(world, entity, |_, instance| read(instance)).unwrap_or_default()
}

fn edit_goals(world: &mut World, entity: Entity, edit: impl FnOnce(&mut IkGoals)) {
    Animators::with(world, entity, |_, instance| edit(&mut instance.goals));
}

fn register_root_motion(animator: Builder<'_>) -> Builder<'_> {
    animator
        .world_function("get_delta_position", [], |world: &mut World, e: Entity| {
            let motion = get(world, e, |instance| instance.motion);
            let scale = Transform::world_matrix(world, e)
                .to_scale_rotation_translation()
                .0;
            Transform::world_rotation(world, e) * (motion.position * scale)
        })
        .world_function("get_delta_rotation", [], |world: &mut World, e: Entity| {
            let motion = get(world, e, |instance| instance.motion);
            let rotation = Transform::world_rotation(world, e);
            (rotation * motion.rotation * rotation.inverse()).normalize()
        })
        .world_function("get_delta_time", [], |world: &mut World, e: Entity| {
            get(world, e, |instance| instance.delta)
        })
        .world_function("get_has_root_motion", [], |world: &mut World, e: Entity| {
            get(world, e, |instance| instance.has_motion)
        })
        .world_function(
            "apply_builtin_root_motion",
            [],
            |world: &mut World, e: Entity| {
                Animators::with(world, e, |_, instance| instance.wants_motion = true);
            },
        )
}

fn is_person(world: &World, entity: Entity) -> bool {
    let avatar = world
        .get::<Animator>(entity)
        .map(|animator| animator.avatar.0);
    let assets = world.get_resource::<Assets>();
    avatar
        .zip(assets)
        .is_some_and(|(avatar, assets)| assets.avatar(avatar).is_some())
}

/// The bone with a number of `HumanBodyBones`.
fn bone(world: &mut World, entity: Entity, bone: i32) -> Option<Entity> {
    let bone = HumanBone::from_index(usize::try_from(bone).ok()?)?;
    Ik::bone(world, entity, bone)
}

/// Goals are numbers of `AvatarIKGoal` and `AvatarIKHint`, which have the same order.
fn register_ik(animator: Builder<'_>) -> Builder<'_> {
    fn part<T>(list: &mut [T; 4], goal: i32) -> Option<&mut T> {
        list.get_mut(usize::try_from(goal).ok()?)
    }
    macro_rules! goals {
        ($animator:expr; $($name:literal $weight_name:literal $argument:literal
            $list:ident: $type:ty;)*) => {
            $animator$(
                .world_function($name, ["goal", $argument],
                    |world: &mut World, e: Entity, goal: i32, value: $type| {
                        edit_goals(world, e, |goals| {
                            if let Some(entry) = part(&mut goals.$list, goal) {
                                entry.0 = value;
                            }
                        });
                    })
                .world_function($weight_name, ["goal", "value"],
                    |world: &mut World, e: Entity, goal: i32, value: f32| {
                        edit_goals(world, e, |goals| {
                            if let Some(entry) = part(&mut goals.$list, goal) {
                                entry.1 = value.clamp(0.0, 1.0);
                            }
                        });
                    })
            )*
        };
    }
    let animator = goals! { animator;
        "set_ik_goal_position" "set_ik_goal_position_weight" "goal_position" positions: Vec3;
        "set_ik_goal_rotation" "set_ik_goal_rotation_weight" "goal_rotation" rotations: Quat;
        "set_ik_hint" "set_ik_hint_weight" "hint_position" hints: Vec3;
    };
    animator
        .world_function(
            "set_look_at_position",
            ["look_at_position"],
            |world: &mut World, e: Entity, position: Vec3| {
                edit_goals(world, e, |goals| goals.look_at = position);
            },
        )
        .world_function(
            "set_look_at_weights",
            ["weight", "body_weight", "head_weight"],
            |world: &mut World, e: Entity, all: f32, body: f32, head: f32| {
                edit_goals(world, e, |goals| {
                    let old = goals.look_weights;
                    goals.look_weights = LookWeights {
                        all,
                        body,
                        head,
                        ..old
                    };
                });
            },
        )
        .world_function(
            "set_look_at_limits",
            ["eyes_weight", "clamp_weight"],
            |world: &mut World, e: Entity, eyes: f32, clamp: f32| {
                edit_goals(world, e, |goals| {
                    goals.look_weights.eyes = eyes;
                    goals.look_weights.clamp = clamp;
                });
            },
        )
        .world_function(
            "set_bone_rotation",
            ["bone", "rotation"],
            |world: &mut World, e: Entity, bone: i32, rotation: Quat| {
                let bone = usize::try_from(bone).ok().and_then(HumanBone::from_index);
                if let Some(bone) = bone {
                    edit_goals(world, e, |goals| goals.bones.push((bone, rotation)));
                }
            },
        )
        .world_function("get_is_human", [], |world: &mut World, e: Entity| {
            is_person(world, e)
        })
        .world_function(
            "get_bone_object",
            ["bone"],
            |world: &mut World, e: Entity, index: i32| {
                let bone = bone(world, e, index);
                let object = bone.and_then(|bone| world.get::<GameObject>(bone));
                object.map_or(0, |object| object.id().raw())
            },
        )
        .world_function("get_human_scale", [], |world: &mut World, e: Entity| {
            let avatar = world.get::<Animator>(e).map(|animator| animator.avatar.0);
            let avatar = avatar.and_then(|a| world.get_resource::<Assets>()?.avatar(a));
            avatar.map_or(1.0, |avatar| avatar.height)
        })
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
    let animator = register_root_motion(animator);
    register_ik(animator)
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
