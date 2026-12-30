//! Animator controllers: which clips an object plays, and when.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{ClipReference, next_version};
use crate::AssetId;

/// The contents of a `.controller` file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControllerData {
    pub parameters: Vec<Parameter>,
    /// The first one is the base. Later ones change what the ones before have done.
    pub layers: Vec<Layer>,
}

impl Default for ControllerData {
    fn default() -> Self {
        Self {
            parameters: Vec::new(),
            layers: vec![Layer {
                name: "Base Layer".to_owned(),
                ..Default::default()
            }],
        }
    }
}

impl ControllerData {
    /// A controller that only plays one clip.
    pub fn with_clip(name: &str, clip: ClipReference) -> Self {
        let mut data = Self::default();
        data.layers[0].add_state(name, Motion::Clip(clip), [260.0, 60.0]);
        data
    }

    pub fn parameter(&self, name: &str) -> Option<usize> {
        self.parameters.iter().position(|p| p.name == name)
    }

    /// Every clip that the controller can play, each once.
    pub fn clips(&self) -> Vec<ClipReference> {
        let mut clips = Vec::new();
        for state in self.layers.iter().flat_map(|layer| &layer.states) {
            for clip in state.motion.clips() {
                if !clip.is_none() && !clips.contains(&clip) {
                    clips.push(clip);
                }
            }
        }
        clips
    }

    /// Uses another clip wherever a clip is played.
    pub fn replace_clip(&mut self, old: ClipReference, new: ClipReference) {
        for state in self.layers.iter_mut().flat_map(|layer| &mut layer.states) {
            match &mut state.motion {
                Motion::Clip(clip) if *clip == old => *clip = new,
                Motion::BlendTree(tree) => {
                    let children = tree.children.iter_mut();
                    for child in children.filter(|child| child.clip == old) {
                        child.clip = new;
                    }
                }
                _ => {}
            }
        }
    }

    /// Renames a parameter everywhere it is used.
    pub fn rename_parameter(&mut self, index: usize, name: &str) {
        let Some(parameter) = self.parameters.get_mut(index) else {
            return;
        };
        let old = std::mem::replace(&mut parameter.name, name.to_owned());
        let rename = |used: &mut String| {
            if *used == old {
                name.clone_into(used);
            }
        };
        for layer in &mut self.layers {
            for state in &mut layer.states {
                rename(&mut state.speed_parameter);
                if let Motion::BlendTree(tree) = &mut state.motion {
                    rename(&mut tree.x);
                    rename(&mut tree.y);
                }
            }
            for transition in &mut layer.transitions {
                for condition in &mut transition.conditions {
                    rename(&mut condition.parameter);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterKind {
    #[default]
    Float,
    Int,
    Bool,
    /// On until a transition has used it.
    Trigger,
}

/// A value that scripts set and transitions use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parameter {
    pub name: String,
    pub kind: ParameterKind,
    /// The value at the start. 1 for on.
    pub default: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerBlending {
    /// Takes the place of what earlier layers do.
    #[default]
    Override,
    /// Is added to what earlier layers do: how the clip differs from its first frame.
    Additive,
}

/// Identifies a state within its layer.
pub type StateId = u32;

/// States and the ways between them. One state is active at a time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub name: String,
    /// From 0 to 1. The first layer always counts fully.
    pub weight: f32,
    pub blending: LayerBlending,
    /// The paths of the objects that the layer changes, with everything below them. All
    /// if it is empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mask: Vec<String>,
    /// 0 for none.
    pub default_state: StateId,
    pub states: Vec<State>,
    /// Earlier ones are tried first.
    pub transitions: Vec<Transition>,
    /// Where the nodes that every layer has are in the Animator window.
    pub entry_position: [f32; 2],
    pub any_position: [f32; 2],
    pub exit_position: [f32; 2],
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            name: "New Layer".to_owned(),
            weight: 1.0,
            blending: LayerBlending::Override,
            mask: Vec::new(),
            default_state: 0,
            states: Vec::new(),
            transitions: Vec::new(),
            entry_position: [20.0, 60.0],
            any_position: [20.0, 0.0],
            exit_position: [520.0, 60.0],
        }
    }
}

impl Layer {
    pub fn state(&self, id: StateId) -> Option<&State> {
        self.states.iter().find(|state| state.id == id)
    }

    pub fn state_mut(&mut self, id: StateId) -> Option<&mut State> {
        self.states.iter_mut().find(|state| state.id == id)
    }

    /// Adds a state with a name that no other one has. The first one is the default.
    pub fn add_state(&mut self, name: &str, motion: Motion, position: [f32; 2]) -> StateId {
        let id = self.states.iter().map(|state| state.id).max().unwrap_or(0) + 1;
        let name = self.unused_name(name, id);
        self.states.push(State {
            id,
            name,
            motion,
            position,
            ..Default::default()
        });
        if self.state(self.default_state).is_none() {
            self.default_state = id;
        }
        id
    }

    /// `name`, or `name 1` and so on if another state than `id` has it.
    pub fn unused_name(&self, name: &str, id: StateId) -> String {
        let is_used = |name: &str| self.states.iter().any(|s| s.id != id && s.name == name);
        if !is_used(name) {
            return name.to_owned();
        }
        let mut names = (1..).map(|number| format!("{name} {number}"));
        names.find(|name| !is_used(name)).unwrap_or_default()
    }

    /// Removes a state and the transitions from and to it.
    pub fn remove_state(&mut self, id: StateId) {
        self.states.retain(|state| state.id != id);
        self.transitions.retain(|transition| {
            transition.from != TransitionSource::State(id)
                && transition.to != TransitionTarget::State(id)
        });
        if self.default_state == id {
            self.default_state = self.states.first().map_or(0, |state| state.id);
        }
    }
}

/// Something that a layer can do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub id: StateId,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tag: String,
    pub motion: Motion,
    pub speed: f32,
    /// A parameter that multiplies the speed. Empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub speed_parameter: String,
    /// Values that only other states change go back to what they were at the start.
    pub write_defaults: bool,
    /// Where it is in the Animator window.
    pub position: [f32; 2],
}

impl Default for State {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            tag: String::new(),
            motion: Motion::None,
            speed: 1.0,
            speed_parameter: String::new(),
            write_defaults: true,
            position: [0.0; 2],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    #[default]
    None,
    Clip(ClipReference),
    BlendTree(BlendTree),
}

impl Motion {
    pub fn clips(&self) -> impl Iterator<Item = ClipReference> {
        let (single, tree) = match self {
            Self::None => (None, None),
            Self::Clip(clip) => (Some(*clip), None),
            Self::BlendTree(tree) => (None, Some(tree)),
        };
        let children = tree.into_iter().flat_map(|tree| &tree.children);
        single.into_iter().chain(children.map(|child| child.clip))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeKind {
    /// Depends on one parameter.
    #[default]
    OneD,
    /// Depends on two parameters, for example the speed forwards and to the side.
    TwoD,
}

/// Mixes clips according to parameters, for example walking and running to the speed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlendTree {
    pub kind: TreeKind,
    /// The parameter for the only, or the first, axis.
    pub x: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub y: String,
    pub children: Vec<BlendChild>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlendChild {
    pub clip: ClipReference,
    /// The values of the parameters for which only this clip is played.
    pub position: [f32; 2],
    pub speed: f32,
}

impl Default for BlendChild {
    fn default() -> Self {
        Self {
            clip: ClipReference::default(),
            position: [0.0; 2],
            speed: 1.0,
        }
    }
}

impl BlendTree {
    /// How much each child counts, 1 altogether.
    pub fn weights(&self, x: f32, y: f32) -> Vec<f32> {
        let mut weights = vec![0.0; self.children.len()];
        match self.kind {
            TreeKind::OneD => {
                let mut order: Vec<usize> = (0..self.children.len()).collect();
                let at = |index: usize| self.children[index].position[0];
                order.sort_by(|a, b| at(*a).total_cmp(&at(*b)));
                let next = order.partition_point(|index| at(*index) <= x);
                let before = next.checked_sub(1).map(|i| order[i]);
                match (before, order.get(next)) {
                    (Some(a), Some(b)) => {
                        let part = (x - at(a)) / (at(*b) - at(a));
                        weights[a] = 1.0 - part;
                        weights[*b] = part;
                    }
                    (Some(only), None) => weights[only] = 1.0,
                    (None, Some(only)) => weights[*only] = 1.0,
                    (None, None) => {}
                }
            }
            TreeKind::TwoD => {
                // The influence of each clip ends where that of another one is complete.
                for (index, weight) in weights.iter_mut().enumerate() {
                    let [px, py] = self.children[index].position;
                    *weight = 1.0;
                    for (other, child) in self.children.iter().enumerate() {
                        let [dx, dy] = [child.position[0] - px, child.position[1] - py];
                        let length = dx * dx + dy * dy;
                        if length > 0.0 {
                            let part = ((x - px) * dx + (y - py) * dy) / length;
                            *weight = weight.min((1.0 - part).clamp(0.0, 1.0));
                        } else if other < index {
                            // Of several at the same place, the first one counts.
                            *weight = 0.0;
                        }
                    }
                }
                let sum: f32 = weights.iter().sum();
                if sum > 0.0 {
                    weights.iter_mut().for_each(|weight| *weight /= sum);
                }
            }
        }
        weights
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionSource {
    /// Decides which state is the first one, in place of the default.
    Entry,
    Any,
    State(StateId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionTarget {
    /// Starts the layer again.
    Exit,
    State(StateId),
}

/// Which transitions can take the place of one that is not finished.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interruption {
    #[default]
    None,
    /// Those of the state that is left.
    Current,
    /// Those of the state that comes next.
    Next,
    CurrentThenNext,
    NextThenCurrent,
}

/// A way from one state to another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transition {
    pub from: TransitionSource,
    pub to: TransitionTarget,
    /// All of them have to be true.
    pub conditions: Vec<Condition>,
    /// Waits until the clip has reached `exit_time`.
    pub has_exit_time: bool,
    /// 1 is the end of the clip, 2 its end after it was repeated once.
    pub exit_time: f32,
    /// Whether the duration is in seconds, and not a part of the clip.
    pub fixed_duration: bool,
    pub duration: f32,
    /// Where in the next clip it begins, from 0 to 1.
    pub offset: f32,
    pub interruption: Interruption,
    /// Only from any state: also starts the active state again.
    pub to_self: bool,
    /// Never used, for trying things out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mute: bool,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            from: TransitionSource::Any,
            to: TransitionTarget::Exit,
            conditions: Vec::new(),
            has_exit_time: true,
            exit_time: 0.75,
            fixed_duration: true,
            duration: 0.25,
            offset: 0.0,
            interruption: Interruption::None,
            // Otherwise a switch that stays on would start the state again in every frame.
            to_self: false,
            mute: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionMode {
    /// For Bool and Trigger.
    #[default]
    If,
    IfNot,
    Greater,
    Less,
    Equals,
    NotEqual,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Condition {
    pub parameter: String,
    pub mode: ConditionMode,
    pub threshold: f32,
}

impl Condition {
    pub fn is_met(&self, value: f32) -> bool {
        match self.mode {
            ConditionMode::If => value != 0.0,
            ConditionMode::IfNot => value == 0.0,
            ConditionMode::Greater => value > self.threshold,
            ConditionMode::Less => value < self.threshold,
            ConditionMode::Equals => value == self.threshold,
            ConditionMode::NotEqual => value != self.threshold,
        }
    }
}

/// A file with an animator controller.
#[derive(Clone, Debug)]
pub struct ControllerAsset {
    pub id: AssetId,
    /// That of the file, without its extension.
    pub name: String,
    pub path: PathBuf,
    /// Different whenever the contents may be.
    pub version: u64,
    pub data: ControllerData,
}

impl ControllerAsset {
    pub(crate) fn new(id: AssetId, name: String, path: PathBuf, data: ControllerData) -> Self {
        Self {
            id,
            name,
            path,
            version: next_version(),
            data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(kind: TreeKind, positions: &[[f32; 2]]) -> BlendTree {
        BlendTree {
            kind,
            children: positions
                .iter()
                .map(|position| BlendChild {
                    position: *position,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn blend_trees_mix_the_closest_clips() {
        let line = tree(TreeKind::OneD, &[[6.0, 0.0], [0.0, 0.0], [2.0, 0.0]]);
        assert_eq!(line.weights(-1.0, 0.0), [0.0, 1.0, 0.0]);
        assert_eq!(line.weights(1.0, 0.0), [0.0, 0.5, 0.5]);
        assert_eq!(line.weights(5.0, 0.0), [0.75, 0.0, 0.25]);
        assert_eq!(line.weights(9.0, 0.0), [1.0, 0.0, 0.0]);

        let corners = [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [0.0, -1.0], [0.0, 0.0]];
        let plane = tree(TreeKind::TwoD, &corners);
        assert_eq!(plane.weights(0.0, 1.0), [0.0, 1.0, 0.0, 0.0, 0.0]);
        assert_eq!(plane.weights(0.0, 0.5), [0.5, 0.5, 0.0, 0.0, 0.0]);
        let weights = plane.weights(0.4, 0.3);
        assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(weights[2] > weights[1] && weights[3] == 0.0);
        assert!(tree(TreeKind::TwoD, &[]).weights(0.0, 0.0).is_empty());
    }

    #[test]
    fn controllers_stay_consistent() {
        let clip = ClipReference { asset: 1, clip: 2 };
        let mut data = ControllerData::with_clip("Idle", clip);
        let layer = &mut data.layers[0];
        let run = layer.add_state("Idle", Motion::None, [0.0; 2]);
        assert_eq!(layer.state(run).unwrap().name, "Idle 1");
        layer.transitions.push(Transition {
            from: TransitionSource::State(1),
            to: TransitionTarget::State(run),
            conditions: vec![Condition {
                parameter: "Speed".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        });
        data.parameters.push(Parameter {
            name: "Speed".to_owned(),
            ..Default::default()
        });
        data.rename_parameter(0, "Pace");
        let text = serde_json::to_string(&data).unwrap();
        assert_eq!(serde_json::from_str::<ControllerData>(&text).unwrap(), data);
        let layer = &mut data.layers[0];
        assert_eq!(layer.transitions[0].conditions[0].parameter, "Pace");
        layer.remove_state(1);
        assert_eq!((layer.default_state, layer.transitions.len()), (run, 0));
        assert_eq!(data.clips(), []);
    }
}
