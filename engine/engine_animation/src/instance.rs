//! One Animator in a running game: its parameters, and what each layer does.

use std::{collections::HashMap, sync::Arc};

use bevy_ecs::{entity::Entity, world::World};
use engine_scene::{
    ComponentRegistry, ObjectId,
    animation::Animator,
    engine_assets::{
        AssetLibrary,
        animation::{
            Avatar, BlendTree, ClipReference, ControllerAsset, Interruption, Layer, LayerBlending,
            MachineId, Motion, ParameterKind, State, StateId, TOP, Transition, TransitionSource,
            TransitionTarget,
        },
    },
    glam::{Quat, Vec3},
};

use crate::{
    animators::EventMessage,
    binding::{Binding, BoundClip, ScriptValue},
    ik::IkGoals,
    pose::{Combine, Mask, Pose, Values},
    prepare::prepare,
    root::RootMotion,
};

/// States without a clip take this many seconds.
const EMPTY_LENGTH: f32 = 1.0;

/// State machines inside of each other, and ways between them, are followed this often.
const MAX_MACHINES: usize = 32;

/// How far before its start a state begins, so that an exit time there counts.
const BEFORE_START: f64 = 1e-6;

/// A number for the name of a parameter or state, for scripts. The same as
/// `Animator.StringToHash`.
pub fn name_hash(name: &str) -> i32 {
    let hash = name.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    hash.cast_signed()
}

/// A state that is being played.
#[derive(Clone, Copy)]
struct Playing {
    state: StateId,
    /// How often its motion was played: 1.5 is the middle of the second time.
    time: f64,
    /// `time` one frame ago.
    previous: f64,
    /// Whether it has not been advanced yet.
    is_new: bool,
    /// Whether the last frame was its first one.
    is_first: bool,
}

impl Playing {
    fn new(state: StateId, time: f32) -> Self {
        let time = f64::from(time);
        Self {
            state,
            time,
            previous: time,
            is_new: true,
            is_first: false,
        }
    }

    /// Whether an exit time was reached in the last frame. Those below 1 count again every
    /// time that the motion is played.
    fn has_passed(&self, exit: f32) -> bool {
        let exit = f64::from(exit);
        let (mut from, to) = if self.previous <= self.time {
            (self.previous, self.time)
        } else {
            (self.time, self.previous)
        };
        if self.is_first {
            from -= BEFORE_START;
        }
        if exit < 1.0 {
            (to - exit).floor() > (from - exit).floor()
        } else {
            from < exit && to >= exit
        }
    }
}

struct Change {
    next: Playing,
    elapsed: f32,
    /// In seconds.
    duration: f32,
    interruption: Interruption,
    /// Its place in the list of the layer. `None` if a script has started it.
    index: Option<usize>,
    /// What was shown when this took the place of another change, which was not finished.
    frozen: Option<Pose>,
}

impl Change {
    fn progress(&self) -> f32 {
        if self.duration > 0.0 {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

struct LayerState {
    weight: f32,
    current: Option<Playing>,
    change: Option<Change>,
    /// The result of the last frame.
    pose: Pose,
    /// `None` if the layer changes everything.
    mask: Option<Mask>,
}

/// A state for scripts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct StateInfo {
    pub full_path_hash: i32,
    pub name_hash: i32,
    pub tag_hash: i32,
    /// How often its motion was played.
    pub normalized_time: f32,
    /// In seconds, with the speed of the state.
    pub length: f32,
    pub speed: f32,
    pub speed_multiplier: f32,
    pub is_looping: i32,
}

/// What a layer does, for the Animator window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerStatus {
    pub weight: f32,
    pub current: Option<StateStatus>,
    /// The next state, and how far the transition to it is.
    pub next: Option<(StateStatus, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StateStatus {
    pub state: StateId,
    pub time: f32,
}

/// What an instance was made for, besides its controller.
#[derive(Clone, Default)]
pub struct Setup {
    pub avatar: Option<Arc<Avatar>>,
    /// Whether clips move the object from where it is, instead of putting it somewhere.
    pub applies_motion: bool,
}

impl Setup {
    pub fn new(assets: &AssetLibrary, animator: &Animator) -> Self {
        Self {
            avatar: assets.avatar(animator.avatar.0),
            applies_motion: animator.apply_root_motion,
        }
    }

    fn is_same(&self, other: &Self) -> bool {
        let version = |setup: &Self| setup.avatar.as_ref().map(|avatar| avatar.version);
        version(self) == version(other) && self.applies_motion == other.applies_motion
    }
}

pub struct Instance {
    pub controller: Arc<ControllerAsset>,
    pub setup: Setup,
    /// How the last frame moved the whole object, in its own axes.
    pub motion: RootMotion,
    /// Whether any clip can move the object, and the height of it now.
    pub has_motion: bool,
    pub moves_height: bool,
    /// How long the last frame took, in seconds.
    pub delta: f32,
    /// What scripts want in this frame.
    pub goals: IkGoals,
    pub wants_motion: bool,
    parameters: Vec<f32>,
    layers: Vec<LayerState>,
    binding: Binding,
    clips: HashMap<ClipReference, BoundClip>,
    /// The result of the last frame.
    output: Values,
}

impl Instance {
    pub fn new(
        world: &World,
        root: Entity,
        registry: Arc<ComponentRegistry>,
        assets: &AssetLibrary,
        controller: Arc<ControllerAsset>,
        setup: Setup,
    ) -> Self {
        let data = &controller.data;
        let mut binding = Binding::new(root, registry);
        let mut clips = HashMap::new();
        for reference in data.clips() {
            if let Some(clip) = assets.clip(reference) {
                let avatar = setup.avatar.as_ref();
                let clip = prepare(world, root, assets, clip, avatar, setup.applies_motion);
                clips.insert(reference, binding.bind(world, clip));
            }
        }
        let layers = data.layers.iter().map(|layer| LayerState {
            weight: layer.weight,
            current: None,
            change: None,
            pose: Pose::default(),
            mask: (!layer.mask.is_empty()).then(|| binding.mask(&layer.mask)),
        });
        Self {
            parameters: data.parameters.iter().map(|p| p.default).collect(),
            layers: layers.collect(),
            output: binding.defaults.clone(),
            controller: controller.clone(),
            setup,
            motion: RootMotion::default(),
            has_motion: clips.values().any(|clip: &BoundClip| clip.root.is_some()),
            moves_height: false,
            delta: 0.0,
            goals: IkGoals::default(),
            wants_motion: false,
            binding,
            clips,
        }
    }

    /// Goes on with a controller that was changed while the game is running.
    pub fn keep_state_of(&mut self, old: &Self) {
        let old_data = &old.controller.data;
        for (parameter, value) in self
            .controller
            .data
            .parameters
            .iter()
            .zip(&mut self.parameters)
        {
            if let Some(index) = old_data.parameter(&parameter.name) {
                *value = old.parameters[index];
            }
        }
        for (index, layer) in self.controller.data.layers.iter().enumerate() {
            if let Some(old) = old.layers.get(index) {
                let current = old.change.as_ref().map(|change| change.next);
                let current = current.or(old.current);
                self.layers[index].current = current.filter(|p| layer.state(p.state).is_some());
            }
        }
    }

    /// Gives the objects the values that they had before the animation.
    pub fn restore(&mut self, world: &mut World) {
        self.binding.restore(world);
    }

    /// Whether clips or the controller are different from those in the project.
    pub fn is_outdated(
        &self,
        assets: &AssetLibrary,
        controller: &ControllerAsset,
        setup: &Setup,
    ) -> bool {
        self.controller.version != controller.version
            || !self.setup.is_same(setup)
            || self.clips.iter().any(|(reference, clip)| {
                let current = assets.clip(*reference);
                current.is_none_or(|current| current.version != clip.asset.version)
            })
    }

    // Parameters

    pub fn find_parameter(&self, matches: impl Fn(&str) -> bool) -> Option<usize> {
        let parameters = &self.controller.data.parameters;
        parameters.iter().position(|p| matches(&p.name))
    }

    pub fn parameter(&self, index: usize) -> f32 {
        self.parameters[index]
    }

    pub fn set_parameter(&mut self, index: usize, value: f32) {
        self.parameters[index] = match self.controller.data.parameters[index].kind {
            ParameterKind::Float => value,
            ParameterKind::Int => value.round(),
            ParameterKind::Bool | ParameterKind::Trigger => f32::from(u8::from(value != 0.0)),
        };
    }

    fn value_of(&self, name: &str) -> Option<f32> {
        let index = self.find_parameter(|parameter| parameter == name)?;
        Some(self.parameters[index])
    }

    // Layers

    pub fn layer_weight(&self, layer: usize) -> Option<f32> {
        Some(self.layers.get(layer)?.weight)
    }

    pub fn set_layer_weight(&mut self, layer: usize, weight: f32) {
        if let Some(layer) = self.layers.get_mut(layer) {
            layer.weight = weight.clamp(0.0, 1.0);
        }
    }

    pub fn is_in_transition(&self, layer: usize) -> bool {
        self.layers
            .get(layer)
            .is_some_and(|layer| layer.change.is_some())
    }

    pub fn status(&self) -> Vec<LayerStatus> {
        let status = |playing: &Playing| StateStatus {
            state: playing.state,
            time: playing.time as f32,
        };
        let layers = self.layers.iter().map(|layer| LayerStatus {
            weight: layer.weight,
            current: layer.current.as_ref().map(status),
            next: layer
                .change
                .as_ref()
                .map(|change| (status(&change.next), change.progress())),
        });
        layers.collect()
    }

    /// The current state, or the next one during a transition.
    pub fn state_info(&self, layer: usize, next: bool) -> Option<StateInfo> {
        let state = self.layers.get(layer)?;
        let playing = if next {
            state.change.as_ref()?.next
        } else {
            state.current?
        };
        let data = self.controller.data.layers.get(layer)?;
        let state = data.state(playing.state)?;
        let multiplier = self.speed_multiplier(state);
        let speed = (state.speed * multiplier).abs();
        let length = self.motion_length(state);
        Some(StateInfo {
            full_path_hash: name_hash(&data.full_name(state)),
            name_hash: name_hash(&state.name),
            tag_hash: name_hash(&state.tag),
            normalized_time: playing.time as f32,
            length: if speed > 0.0 { length / speed } else { length },
            speed: state.speed,
            speed_multiplier: multiplier,
            is_looping: i32::from(self.is_looping(state)),
        })
    }

    /// The layer and the state with a name such as `Run`, `Combat.Attack` or
    /// `Base Layer.Combat.Attack`. A negative
    /// `layer` stands for the first one with such a state.
    pub fn find_state(&self, layer: i32, hash: i32) -> Option<(usize, StateId)> {
        let layers = self.controller.data.layers.iter().enumerate();
        layers
            .filter(|(index, _)| usize::try_from(layer).is_err() || layer as usize == *index)
            .find_map(|(index, data)| {
                let state = data.states.iter().find(|state| {
                    if name_hash(&state.name) == hash {
                        return true;
                    }
                    // Without the first names, too.
                    let name = data.full_name(state);
                    let mut rest = Some(name.as_str());
                    while let Some(name) = rest {
                        if name_hash(name) == hash {
                            return true;
                        }
                        rest = name.split_once('.').map(|(_, rest)| rest);
                    }
                    false
                })?;
                Some((index, state.id))
            })
    }

    /// Shows a state at once. Without a time, one that is active already goes on.
    pub fn play(&mut self, layer: usize, state: StateId, time: Option<f32>) {
        let Some(target) = self.layers.get_mut(layer) else {
            return;
        };
        let is_active =
            target.change.is_none() && target.current.is_some_and(|current| current.state == state);
        if is_active && time.is_none() {
            return;
        }
        target.change = None;
        target.current = Some(Playing::new(state, time.unwrap_or(0.0)));
    }

    /// Changes to a state. `duration` is in seconds, or a part of the current motion.
    pub fn cross_fade(
        &mut self,
        layer: usize,
        state: StateId,
        duration: f32,
        is_fixed: bool,
        offset: f32,
    ) {
        let transition = Transition {
            fixed_duration: is_fixed,
            duration,
            offset,
            ..Transition::default()
        };
        self.start_change(layer, state, &transition, None);
    }

    // Every frame

    /// `delta` is in seconds, with the speed of the Animator.
    pub fn update(&mut self, delta: f32, object: ObjectId, events: &mut Vec<EventMessage>) {
        let controller = self.controller.clone();
        for (index, layer) in controller.data.layers.iter().enumerate() {
            if self.layers[index].current.is_none() {
                self.layers[index].current = self.first_state(layer);
            }
            self.advance(index, layer, delta);
            if index == 0 {
                self.find_motion(layer);
            }
            self.collect_events(index, layer, object, events);
            self.finish_change(index);
            self.use_transitions(index, layer);
        }
        self.evaluate(&controller.data.layers);
    }

    pub fn write(&mut self, world: &mut World, scripts: &mut Vec<ScriptValue>) {
        self.binding.write(world, &self.output, scripts);
    }

    /// Where a layer begins.
    fn first_state(&mut self, layer: &Layer) -> Option<Playing> {
        let state = self.enter(layer, TOP, 0)?;
        Some(Playing::new(state, 0.0))
    }

    /// The first of the transitions from an entry or a state machine whose conditions are met.
    fn choose(&mut self, layer: &Layer, source: TransitionSource) -> Option<TransitionTarget> {
        let mut transitions = layer.transitions.iter();
        let chosen = transitions.find(|t| t.from == source && !t.mute && self.are_met(t))?;
        self.use_triggers(chosen);
        Some(chosen.to)
    }

    /// The state with which a state machine begins. `depth` ends circles.
    fn enter(&mut self, layer: &Layer, machine: MachineId, depth: usize) -> Option<StateId> {
        if depth > MAX_MACHINES {
            return None;
        }
        let entry = TransitionSource::entry_of(machine);
        let chosen = match self.choose(layer, entry) {
            Some(TransitionTarget::State(state)) => layer.state(state).map(|state| state.id),
            Some(TransitionTarget::Machine(inner)) => self.enter(layer, inner, depth + 1),
            _ => None,
        };
        chosen
            .or_else(|| layer.state(layer.default_of(machine)).map(|state| state.id))
            .or_else(|| {
                // It contains only other state machines.
                let inner = layer.machines.iter().find(|m| m.parent == machine)?;
                self.enter(layer, inner.id, depth + 1)
            })
    }

    /// The state that follows when a state machine is left through its exit.
    fn leave(&mut self, layer: &Layer, machine: MachineId, depth: usize) -> Option<StateId> {
        if machine == TOP || depth > MAX_MACHINES {
            return self.enter(layer, TOP, depth);
        }
        let parent = layer.machine(machine).map_or(TOP, |machine| machine.parent);
        match self.choose(layer, TransitionSource::Machine(machine)) {
            Some(TransitionTarget::State(state)) => layer.state(state).map(|state| state.id),
            Some(TransitionTarget::Machine(other)) => self.enter(layer, other, depth + 1),
            Some(TransitionTarget::Exit) => self.leave(layer, parent, depth + 1),
            None => self.enter(layer, parent, depth + 1),
        }
    }

    fn advance(&mut self, index: usize, layer: &Layer, delta: f32) {
        let step = |playing: Playing| {
            let Some(state) = layer.state(playing.state) else {
                return playing;
            };
            let speed = state.speed * self.speed_multiplier(state);
            let part = delta * speed / self.motion_length(state);
            Playing {
                time: playing.time + f64::from(part),
                previous: playing.time,
                is_new: false,
                is_first: playing.is_new,
                ..playing
            }
        };
        let state = &self.layers[index];
        let current = state.current.map(step);
        let next = state.change.as_ref().map(|change| step(change.next));
        let state = &mut self.layers[index];
        state.current = current;
        if let (Some(change), Some(next)) = (&mut state.change, next) {
            change.next = next;
            change.elapsed += delta.abs();
        }
    }

    /// How the clips of the first layer move the whole object in this frame.
    fn find_motion(&mut self, layer: &Layer) {
        self.motion = RootMotion::default();
        self.moves_height = false;
        if !self.has_motion {
            return;
        }
        let state = &self.layers[0];
        let progress = state.change.as_ref().map_or(0.0, Change::progress);
        let next = state.change.as_ref().map(|change| (change.next, progress));
        let current = state.current.map(|current| (current, 1.0 - progress));
        let mut position = Vec3::ZERO;
        let mut rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
        let mut rest = 1.0;
        let mut moves_height = false;
        for (playing, weight) in current.into_iter().chain(next) {
            let Some(state) = layer.state(playing.state).filter(|_| weight > 0.0) else {
                continue;
            };
            for (clip, part, _) in self.clips_of(state) {
                let Some(root) = &clip.root else {
                    continue;
                };
                let weight = weight * part;
                let motion = root.between(playing.previous, playing.time);
                position += motion.position * weight;
                let sign = if motion.rotation.w < 0.0 { -1.0 } else { 1.0 };
                rotation += motion.rotation * (sign * weight);
                rest -= weight;
                moves_height |= root.moves_height;
            }
        }
        let rotation = rotation + Quat::IDENTITY * f32::max(rest, 0.0);
        self.moves_height = moves_height;
        self.motion = RootMotion {
            position,
            rotation: if rotation.length_squared() > 1e-8 {
                rotation.normalize()
            } else {
                Quat::IDENTITY
            },
        };
    }

    fn finish_change(&mut self, index: usize) {
        let state = &mut self.layers[index];
        if state
            .change
            .as_ref()
            .is_some_and(|change| change.progress() >= 1.0)
            && let Some(change) = state.change.take()
        {
            state.current = Some(change.next);
        }
    }

    fn use_transitions(&mut self, index: usize, layer: &Layer) {
        let state = &self.layers[index];
        let Some(current) = state.current else {
            return;
        };
        let any = TransitionSource::Any;
        let own = TransitionSource::State(current.state);
        let candidates: Vec<(TransitionSource, Playing)> = match &state.change {
            None => vec![(any, current), (own, current)],
            Some(change) => {
                let from_current = [(any, current), (own, current)];
                let next = TransitionSource::State(change.next.state);
                let from_next = [(any, change.next), (next, change.next)];
                match change.interruption {
                    Interruption::None => return,
                    Interruption::Current => from_current.to_vec(),
                    Interruption::Next => from_next.to_vec(),
                    Interruption::CurrentThenNext => [from_current, from_next].concat(),
                    Interruption::NextThenCurrent => [from_next, from_current].concat(),
                }
            }
        };
        let active_target = state.change.as_ref().map(|change| change.next.state);
        let active = state.change.as_ref().and_then(|change| change.index);
        for (source, playing) in candidates {
            for (number, transition) in layer.transitions.iter().enumerate() {
                if transition.from != source {
                    continue;
                }
                // Only those that would have been chosen before it can take its place.
                if active == Some(number) {
                    break;
                }
                let can_happen = transition.has_exit_time || !transition.conditions.is_empty();
                if transition.mute
                    || !can_happen
                    || (transition.has_exit_time && !playing.has_passed(transition.exit_time))
                    || !self.are_met(transition)
                {
                    continue;
                }
                let target = match transition.to {
                    TransitionTarget::State(target) => layer.state(target).map(|state| state.id),
                    TransitionTarget::Machine(machine) => self.enter(layer, machine, 0),
                    TransitionTarget::Exit => {
                        let state = layer.state(playing.state);
                        let machine = state.map_or(TOP, |state| state.machine);
                        self.leave(layer, machine, 0)
                    }
                };
                let Some(target) = target else {
                    continue;
                };
                let is_self = source == any
                    && !transition.to_self
                    && (target == playing.state || active_target == Some(target));
                // Otherwise the transition that is under way would start again and again.
                let is_same = active_target == Some(target) && source != any;
                if is_self || is_same {
                    continue;
                }
                self.use_triggers(transition);
                self.start_change(index, target, transition, Some(number));
                return;
            }
        }
    }

    fn start_change(
        &mut self,
        index: usize,
        state: StateId,
        transition: &Transition,
        number: Option<usize>,
    ) {
        let controller = self.controller.clone();
        let Some(layer) = controller.data.layers.get(index) else {
            return;
        };
        let current = self.layers[index].current;
        let length = current
            .and_then(|current| layer.state(current.state))
            .map_or(EMPTY_LENGTH, |state| {
                let speed = (state.speed * self.speed_multiplier(state)).abs();
                self.motion_length(state) / if speed > 0.0 { speed } else { 1.0 }
            });
        let duration = if transition.fixed_duration {
            transition.duration
        } else {
            transition.duration * length
        };
        let next = Playing::new(state, transition.offset);
        let target = &mut self.layers[index];
        if duration <= 0.0 || current.is_none() {
            target.change = None;
            target.current = Some(next);
            return;
        }
        let frozen = target.change.take().map(|_| target.pose.clone());
        target.change = Some(Change {
            next,
            elapsed: 0.0,
            duration,
            interruption: transition.interruption,
            index: number,
            frozen,
        });
    }

    fn are_met(&self, transition: &Transition) -> bool {
        transition.conditions.iter().all(|condition| {
            let value = self.value_of(&condition.parameter);
            value.is_some_and(|value| condition.is_met(value))
        })
    }

    fn use_triggers(&mut self, transition: &Transition) {
        for condition in &transition.conditions {
            if let Some(index) = self.find_parameter(|name| name == condition.parameter)
                && self.controller.data.parameters[index].kind == ParameterKind::Trigger
            {
                self.parameters[index] = 0.0;
            }
        }
    }

    // Motions

    fn speed_multiplier(&self, state: &State) -> f32 {
        self.value_of(&state.speed_parameter).unwrap_or(1.0)
    }

    fn tree_weights(&self, tree: &BlendTree) -> Vec<f32> {
        let value = |name: &str| self.value_of(name).unwrap_or(0.0);
        tree.weights(value(&tree.x), value(&tree.y))
    }

    /// The clips of a state that count now: how much, and their speed.
    fn clips_of<'a>(&'a self, state: &State) -> Vec<(&'a BoundClip, f32, f32)> {
        match &state.motion {
            Motion::None => Vec::new(),
            Motion::Clip(clip) => {
                let clip = self.clips.get(clip);
                clip.into_iter().map(|clip| (clip, 1.0, 1.0)).collect()
            }
            Motion::BlendTree(tree) => {
                let children = tree.children.iter().zip(self.tree_weights(tree));
                let clips = children.filter_map(|(child, weight)| {
                    let clip = self.clips.get(&child.clip).filter(|_| weight > 0.0)?;
                    Some((clip, weight, child.speed))
                });
                clips.collect()
            }
        }
    }

    /// In seconds at normal speed. Clips in a blend tree all take the same time.
    fn motion_length(&self, state: &State) -> f32 {
        let clips = self.clips_of(state);
        let sum: f32 = clips.iter().map(|(_, weight, _)| weight).sum();
        if sum <= 0.0 {
            return EMPTY_LENGTH;
        }
        let lengths = clips.iter().map(|(clip, weight, speed)| {
            let speed = if *speed == 0.0 { 1.0 } else { speed.abs() };
            clip.asset.length / speed * weight
        });
        (lengths.sum::<f32>() / sum).max(1e-3)
    }

    fn is_looping(&self, state: &State) -> bool {
        let mut clips = self.clips_of(state).into_iter();
        clips.any(|(clip, _, _)| clip.asset.clip.loop_time)
    }

    fn add_state(&self, layer: &Layer, playing: Playing, weight: f32, pose: &mut Pose) {
        let Some(state) = layer.state(playing.state).filter(|_| weight > 0.0) else {
            return;
        };
        let additive = layer.blending == LayerBlending::Additive;
        for (clip, part, _) in self.clips_of(state) {
            let time = clip_time(clip, playing.time);
            clip.sample(time as f32, weight * part, additive, pose);
        }
    }

    fn evaluate(&mut self, layers: &[Layer]) {
        let previous = self.output.clone();
        for (index, layer) in layers.iter().enumerate() {
            let mut pose = std::mem::take(&mut self.layers[index].pose);
            pose.clear(&self.binding.defaults);
            let state = &self.layers[index];
            let mut writes_defaults = true;
            if let Some(current) = state.current {
                let progress = state.change.as_ref().map_or(0.0, Change::progress);
                match state
                    .change
                    .as_ref()
                    .and_then(|change| change.frozen.as_ref())
                {
                    Some(frozen) => pose.add_pose(frozen, 1.0 - progress),
                    None => self.add_state(layer, current, 1.0 - progress, &mut pose),
                }
                if let Some(change) = &state.change {
                    self.add_state(layer, change.next, progress, &mut pose);
                }
                let counting = state.change.as_ref().filter(|_| progress > 0.5);
                let counting = counting.map_or(current, |change| change.next);
                writes_defaults = layer
                    .state(counting.state)
                    .is_none_or(|state| state.write_defaults);
            }
            let combine = match layer.blending {
                _ if index == 0 && writes_defaults => Combine::Base(&self.binding.defaults),
                _ if index == 0 => Combine::Base(&previous),
                LayerBlending::Override => Combine::Override(state.weight),
                LayerBlending::Additive => Combine::Additive(state.weight),
            };
            pose.apply(combine, state.mask.as_ref(), &mut self.output);
            self.layers[index].pose = pose;
        }
    }

    /// The events between the last frame and this one.
    fn collect_events(
        &self,
        index: usize,
        layer: &Layer,
        object: ObjectId,
        events: &mut Vec<EventMessage>,
    ) {
        let state = &self.layers[index];
        let next = state.change.as_ref().map(|change| change.next);
        for playing in state.current.into_iter().chain(next) {
            let Some(data) = layer.state(playing.state) else {
                continue;
            };
            for (clip, _, _) in self.clips_of(data) {
                let length = f64::from(clip.asset.length);
                let is_looping = clip.asset.clip.loop_time;
                for event in &clip.asset.clip.events {
                    let at = f64::from(event.time) / length.max(1e-6);
                    let (from, to) = (playing.previous, playing.time);
                    // How often the event was passed.
                    let count = if is_looping {
                        // The end and the start of a clip that repeats are the same.
                        let at = if at >= 1.0 { 1.0 - 1e-9 } else { at };
                        ((to - at).ceil() - (from - at).ceil()).clamp(0.0, 100.0) as usize
                    } else {
                        usize::from(from <= at.min(1.0) && to > at.min(1.0))
                    };
                    for _ in 0..count {
                        events.push(EventMessage {
                            object,
                            event: event.clone(),
                        });
                    }
                }
            }
        }
    }
}

/// The time in a clip in seconds.
fn clip_time(clip: &BoundClip, played: f64) -> f64 {
    let part = if clip.asset.clip.loop_time {
        played.rem_euclid(1.0)
    } else {
        played.clamp(0.0, 1.0)
    };
    part * f64::from(clip.asset.length)
}
