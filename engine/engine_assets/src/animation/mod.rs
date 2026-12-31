//! Animation clips: how values of objects change over time.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AssetId;

mod controller;
mod curve;
mod humanoid;

pub use controller::{
    BlendChild, BlendTree, Condition, ConditionMode, ControllerAsset, ControllerData, Interruption,
    Layer, LayerBlending, MachineId, Motion, Parameter, ParameterKind, State, StateId,
    StateMachine, TOP, Transition, TransitionSource, TransitionTarget, TreeKind,
};
pub use curve::{Curve, Keyframe, Tangents};
pub(crate) use humanoid::avatar_of;
pub use humanoid::{
    AnimationType, Avatar, AvatarNode, AvatarPose, AvatarSettings, HUMAN_BONES, HumanBone,
    MissingBones, map_bones, misplaced_bones,
};

/// The component of a [`Property`] that belongs to the object itself, such as `active`.
pub const OBJECT: &str = "object";
/// A script is this followed by the name of its class.
pub const SCRIPT_PREFIX: &str = "script:";

/// Clips made from sprites show this many of them per second.
pub const SPRITE_FRAME_RATE: f32 = 12.0;

/// Refers to a clip in a file of its own, or in a model.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(default)]
pub struct ClipReference {
    /// 0 for none.
    pub asset: AssetId,
    /// The clip within a model. 0 for a file with one clip.
    pub clip: u32,
}

impl ClipReference {
    pub fn is_none(self) -> bool {
        self.asset == 0
    }
}

/// What a track changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Property {
    /// The names of the objects from the one with the Animator to the changed one,
    /// separated by `/`. Empty for the object with the Animator.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// The id of a component, [`OBJECT`], or [`SCRIPT_PREFIX`] with the name of a class.
    pub component: String,
    /// For example `position.x`, `color.r` or `sprite`.
    pub property: String,
}

impl Property {
    pub fn new(path: &str, component: &str, property: &str) -> Self {
        Self {
            path: path.to_owned(),
            component: component.to_owned(),
            property: property.to_owned(),
        }
    }

    /// The class, if this is a field of a script.
    pub fn script(&self) -> Option<&str> {
        self.component.strip_prefix(SCRIPT_PREFIX)
    }

    /// The property without its last part, which is then the second one: `position` and `x`.
    pub fn split(&self) -> (&str, Option<&str>) {
        match self.property.rsplit_once('.') {
            Some((name, part)) => (name, Some(part)),
            None => (&self.property, None),
        }
    }
}

/// A number that changes over time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CurveTrack {
    #[serde(flatten)]
    pub target: Property,
    #[serde(rename = "keys")]
    pub curve: Curve,
}

/// Something that cannot be between two values, such as a sprite or a text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValueTrack {
    #[serde(flatten)]
    pub target: Property,
    /// Sorted by time.
    pub keys: Vec<ValueKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueKey {
    pub time: f32,
    /// As in a scene file.
    pub value: Value,
}

impl ValueTrack {
    /// The position of the key that counts at a time.
    pub fn index_at(&self, time: f32) -> Option<usize> {
        let next = self.keys.partition_point(|key| key.time <= time);
        // Before the first key, that one counts.
        (!self.keys.is_empty()).then(|| next.saturating_sub(1))
    }

    /// Replaces the key at the same time.
    pub fn set(&mut self, time: f32, value: Value) {
        let index = self.keys.partition_point(|key| key.time < time - SAME_TIME);
        match self.keys.get_mut(index) {
            Some(key) if (key.time - time).abs() <= SAME_TIME => key.value = value,
            _ => self.keys.insert(index, ValueKey { time, value }),
        }
    }
}

/// Keys closer to each other than this many seconds are at the same time.
pub const SAME_TIME: f32 = 1e-4;

/// Calls a method of the scripts on the object with the Animator.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipEvent {
    pub time: f32,
    /// The name of the method.
    pub function: String,
    #[serde(skip_serializing_if = "is_default")]
    pub number: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub integer: i32,
    #[serde(skip_serializing_if = "is_default")]
    pub text: String,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// The movement of an object of a model, without curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoneTrack {
    pub path: String,
    pub positions: Keys<Vec3>,
    pub rotations: Keys<Quat>,
    pub scales: Keys<Vec3>,
}

impl BoneTrack {
    /// Whether anything is different at two times.
    pub fn is_moving(&self) -> bool {
        [
            self.positions.times.len(),
            self.rotations.times.len(),
            self.scales.times.len(),
        ]
        .iter()
        .any(|count| *count > 1)
    }
}

/// Values at certain times, with straight lines between them. Empty if there are none.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys<T> {
    pub times: Vec<f32>,
    pub values: Vec<T>,
}

impl<T> Default for Keys<T> {
    fn default() -> Self {
        Self {
            times: Vec::new(),
            values: Vec::new(),
        }
    }
}

impl<T: Copy> Keys<T> {
    pub fn push(&mut self, time: f32, value: T) {
        self.times.push(time);
        self.values.push(value);
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The values around a time, and how far it is from the first to the second.
    pub fn around(&self, time: f32) -> Option<(T, T, f32)> {
        let next = self.times.partition_point(|key| *key <= time);
        if next == 0 {
            let first = *self.values.first()?;
            return Some((first, first, 0.0));
        }
        let before = *self.values.get(next - 1)?;
        let Some(after) = self.values.get(next) else {
            return Some((before, before, 0.0));
        };
        let (start, end) = (self.times[next - 1], self.times[next]);
        Some((before, *after, (time - start) / (end - start)))
    }
}

impl Keys<Vec3> {
    pub fn at(&self, time: f32) -> Option<Vec3> {
        self.around(time).map(|(a, b, part)| a.lerp(b, part))
    }
}

impl Keys<Quat> {
    pub fn at(&self, time: f32) -> Option<Quat> {
        self.around(time).map(|(a, b, part)| a.slerp(b, part))
    }
}

/// Which movements of a character stay in its pose. The others move the object with the
/// Animator, or are left out if that does not use them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RootSettings {
    pub keep_rotation: bool,
    /// Up and down.
    pub keep_height: bool,
    /// On the ground.
    pub keep_position: bool,
}

impl Default for RootSettings {
    fn default() -> Self {
        // Hips always turn and bob a little, which should not move the whole object.
        Self {
            keep_rotation: true,
            keep_height: true,
            keep_position: false,
        }
    }
}

/// How values change over time. The contents of an `.anim` file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationClip {
    /// How many frames of the time line are one second. Values also change between them.
    pub frame_rate: f32,
    /// Starts again at the end.
    pub loop_time: bool,
    /// The model whose bones the paths belong to, if it is a person or has a root. 0 for none.
    #[serde(skip_serializing_if = "is_default")]
    pub model: AssetId,
    #[serde(skip_serializing_if = "is_default")]
    pub root: RootSettings,
    pub curves: Vec<CurveTrack>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<ValueTrack>,
    /// Sorted by time.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ClipEvent>,
    /// Only in clips of models.
    #[serde(skip)]
    pub bones: Vec<BoneTrack>,
}

impl Default for AnimationClip {
    fn default() -> Self {
        Self {
            frame_rate: 60.0,
            loop_time: false,
            model: 0,
            root: RootSettings::default(),
            curves: Vec::new(),
            values: Vec::new(),
            events: Vec::new(),
            bones: Vec::new(),
        }
    }
}

impl AnimationClip {
    pub fn is_empty(&self) -> bool {
        self.curves.is_empty()
            && self.values.is_empty()
            && self.bones.is_empty()
            && self.events.is_empty()
    }

    /// In seconds. The last sprite or text of a clip is shown for one frame.
    pub fn length(&self) -> f32 {
        let curves = self.curves.iter().filter_map(|track| track.curve.end());
        let frame = 1.0 / self.frame_rate.max(1.0);
        let values = self
            .values
            .iter()
            .filter_map(|track| Some(track.keys.last()?.time + frame));
        let bones = self.bones.iter().flat_map(|track| {
            [
                track.positions.times.last(),
                track.rotations.times.last(),
                track.scales.times.last(),
            ]
        });
        let events = self.events.iter().map(|event| event.time);
        curves
            .chain(values)
            .chain(bones.flatten().copied())
            .chain(events)
            .fold(0.0, f32::max)
    }

    /// Where in the clip the time since its start is.
    pub fn local_time(&self, time: f32) -> f32 {
        let length = self.length();
        if length <= 0.0 {
            0.0
        } else if self.loop_time {
            time.rem_euclid(length)
        } else {
            time.clamp(0.0, length)
        }
    }

    /// The curve of a property, which is added if there is none.
    pub fn curve_mut(&mut self, target: &Property) -> &mut Curve {
        let index = self.curves.iter().position(|track| track.target == *target);
        let index = index.unwrap_or_else(|| {
            self.curves.push(CurveTrack {
                target: target.clone(),
                curve: Curve::default(),
            });
            self.curves.len() - 1
        });
        &mut self.curves[index].curve
    }

    /// Like [`curve_mut`](Self::curve_mut), for things that are not numbers.
    pub fn value_track_mut(&mut self, target: &Property) -> &mut ValueTrack {
        let index = self.values.iter().position(|track| track.target == *target);
        let index = index.unwrap_or_else(|| {
            self.values.push(ValueTrack {
                target: target.clone(),
                keys: Vec::new(),
            });
            self.values.len() - 1
        });
        &mut self.values[index]
    }

    /// The same clip with curves in place of the tracks that only models have. Angles
    /// are those of a Transform.
    pub fn with_curves(&self, angles: impl Fn(Quat) -> Vec3) -> Self {
        const TRANSFORM: &str = "engine.transform";
        let mut clip = Self {
            bones: Vec::new(),
            ..self.clone()
        };
        let axes = ["x", "y", "z"];
        for track in &self.bones {
            for (name, keys) in [("position", &track.positions), ("scale", &track.scales)] {
                for (index, axis) in axes.iter().enumerate() {
                    let values = keys.values.iter().map(|value| value.to_array()[index]);
                    let target = Property::new(&track.path, TRANSFORM, &format!("{name}.{axis}"));
                    clip.add_line(target, keys.times.iter().copied().zip(values));
                }
            }
            // Without jumps from 180 to -180.
            let mut previous = Vec3::ZERO;
            let rotations = track.rotations.values.iter().map(|rotation| {
                let turns = angles(*rotation) - previous;
                previous += turns - (turns / 360.0).round() * 360.0;
                previous
            });
            let rotations: Vec<_> = rotations.collect();
            for (index, axis) in axes.iter().enumerate() {
                let values = rotations.iter().map(|value| value.to_array()[index]);
                let target = Property::new(&track.path, TRANSFORM, &format!("rotation.{axis}"));
                clip.add_line(target, track.rotations.times.iter().copied().zip(values));
            }
        }
        clip
    }

    fn add_line(&mut self, target: Property, points: impl Iterator<Item = (f32, f32)>) {
        let curve = Curve::line(points);
        if !curve.keys().is_empty() {
            self.curves.push(CurveTrack { target, curve });
        }
    }
}

/// A clip with its name.
#[derive(Clone, Debug)]
pub struct ClipAsset {
    /// That of the file without its extension, or the one in the model.
    pub name: String,
    /// `None` for clips in models, which cannot be changed.
    pub path: Option<PathBuf>,
    /// Different whenever the contents may be.
    pub version: u64,
    /// See [`AnimationClip::length`].
    pub length: f32,
    pub clip: AnimationClip,
}

impl ClipAsset {
    pub(crate) fn new(name: String, path: Option<PathBuf>, clip: AnimationClip) -> Self {
        Self {
            name,
            path,
            version: next_version(),
            length: clip.length(),
            clip,
        }
    }
}

/// A number that was never used before in this process.
pub(crate) fn next_version() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use glam::EulerRot;
    use serde_json::json;

    use super::*;

    #[test]
    fn clips_are_read_as_they_were_written() {
        let mut clip = AnimationClip {
            loop_time: true,
            frame_rate: 10.0,
            ..Default::default()
        };
        let x = Property::new("Body/Arm", "engine.transform", "position.x");
        clip.curve_mut(&x).set(0.0, 1.0);
        clip.curve_mut(&x).set(0.5, 3.0);
        let sprite = Property::new("", "engine.sprite_renderer", "sprite");
        let track = clip.value_track_mut(&sprite);
        track.set(0.7, json!({"texture": 7, "sprite": 1}));
        track.set(0.0, json!({"texture": 7, "sprite": 0}));
        clip.events.push(ClipEvent {
            time: 0.2,
            function: "Step".to_owned(),
            ..Default::default()
        });
        let text = serde_json::to_string(&clip).unwrap();
        let read: AnimationClip = serde_json::from_str(&text).unwrap();
        assert_eq!(read, clip);
        assert_eq!(read.curves.len(), 1);
        // The last sprite is visible for a frame.
        assert!((read.length() - 0.8).abs() < 1e-5);
        assert!((read.local_time(0.9) - 0.1).abs() < 1e-5);
        assert_eq!(read.values[0].index_at(0.69), Some(0));
        assert_eq!(read.values[0].index_at(0.7), Some(1));
    }

    #[test]
    fn rotations_of_models_become_curves_without_jumps() {
        let mut track = BoneTrack {
            path: "Wheel".to_owned(),
            ..Default::default()
        };
        for step in 0..=8 {
            let angle = (step as f32 * 90.0).to_radians();
            track
                .rotations
                .push(step as f32, Quat::from_rotation_y(angle));
        }
        let clip = AnimationClip {
            bones: vec![track],
            ..Default::default()
        };
        let clip = clip.with_curves(|rotation| {
            let (y, x, z) = rotation.to_euler(EulerRot::YXZ);
            glam::vec3(x, y, z) * 1f32.to_radians().recip()
        });
        let y = clip
            .curves
            .iter()
            .find(|t| t.target.property == "rotation.y");
        let curve = &y.unwrap().curve;
        assert!((curve.at(8.0) - 720.0).abs() < 0.01, "{}", curve.at(8.0));
        assert!((curve.at(2.5) - 225.0).abs() < 0.01);
    }
}
