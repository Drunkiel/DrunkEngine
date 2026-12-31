//! Components that bend chains of bones until they reach something, after the animations of
//! the frame. They work with every skeleton.

use bevy_ecs::component::Component;
use bevy_reflect::{Reflect, std_traits::ReflectDefault};

use crate::object::ObjectReference;

pub const TWO_BONE_IK: &str = "engine.two_bone_ik";
pub const LOOK_AT_IK: &str = "engine.look_at_ik";
pub const CHAIN_IK: &str = "engine.chain_ik";
pub const FOOT_IK: &str = "engine.foot_ik";

/// A set of layers, one bit for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub struct LayerMask(pub i32);

impl LayerMask {
    pub const EVERYTHING: Self = Self(-1);

    pub fn bits(self) -> u32 {
        self.0.cast_unsigned()
    }
}

impl Default for LayerMask {
    fn default() -> Self {
        Self::EVERYTHING
    }
}

/// Bends an arm or a leg until its end is where the target is.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct TwoBoneIK {
    pub enabled: bool,
    #[reflect(@0.0..=1.0_f32)]
    pub weight: f32,
    /// The hand or the foot.
    pub tip: ObjectReference,
    /// The elbow or the knee. Without one, the object above the tip.
    pub middle: ObjectReference,
    /// The upper arm or the thigh. Without one, the object above the middle.
    pub root: ObjectReference,
    pub target: ObjectReference,
    /// The elbow or the knee points to it. Without one, it keeps the direction that it has in
    /// the animation.
    pub hint: ObjectReference,
    #[reflect(@0.0..=1.0_f32)]
    pub position_weight: f32,
    /// How much the tip turns like the target.
    #[reflect(@0.0..=1.0_f32)]
    pub rotation_weight: f32,
    #[reflect(@0.0..=1.0_f32)]
    pub hint_weight: f32,
}

impl Default for TwoBoneIK {
    fn default() -> Self {
        Self {
            enabled: true,
            weight: 1.0,
            tip: ObjectReference::default(),
            middle: ObjectReference::default(),
            root: ObjectReference::default(),
            target: ObjectReference::default(),
            hint: ObjectReference::default(),
            position_weight: 1.0,
            rotation_weight: 0.0,
            hint_weight: 1.0,
        }
    }
}

/// Turns a head, an eye or a gun to a target. What looks forward without an animation, in the
/// direction of the object with this component, points to the target.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct LookAtIK {
    pub enabled: bool,
    #[reflect(@0.0..=1.0_f32)]
    pub weight: f32,
    pub bone: ObjectReference,
    pub target: ObjectReference,
    /// How many bones turn: 2 are the bone and the one above it, such as head and neck.
    #[reflect(@1..=8_i32)]
    pub chain_length: i32,
    /// In degrees. Targets to the side and behind are followed only this far.
    #[reflect(@0.0..=180.0_f32)]
    pub max_angle: f32,
}

impl Default for LookAtIK {
    fn default() -> Self {
        Self {
            enabled: true,
            weight: 1.0,
            bone: ObjectReference::default(),
            target: ObjectReference::default(),
            chain_length: 2,
            max_angle: 80.0,
        }
    }
}

/// Bends a tail, a tentacle or a rope of any number of bones until its end is where the target
/// is.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct ChainIK {
    pub enabled: bool,
    #[reflect(@0.0..=1.0_f32)]
    pub weight: f32,
    /// The last bone.
    pub tip: ObjectReference,
    pub target: ObjectReference,
    /// How many bones above the tip bend.
    #[reflect(@1..=64_i32)]
    pub chain_length: i32,
    /// How much the tip turns like the target.
    #[reflect(@0.0..=1.0_f32)]
    pub rotation_weight: f32,
    /// More are more exact and take longer.
    #[reflect(@1..=50_i32)]
    pub iterations: i32,
    /// This close is good enough.
    #[reflect(@0.0..=1.0_f32)]
    pub tolerance: f32,
}

impl Default for ChainIK {
    fn default() -> Self {
        Self {
            enabled: true,
            weight: 1.0,
            tip: ObjectReference::default(),
            target: ObjectReference::default(),
            chain_length: 4,
            rotation_weight: 0.0,
            iterations: 10,
            tolerance: 0.001,
        }
    }
}

/// Puts the feet of a character on stairs and slopes. Colliders of the character itself are
/// not in the way.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct FootIK {
    pub enabled: bool,
    #[reflect(@0.0..=1.0_f32)]
    pub weight: f32,
    /// Without one, that of the avatar of the Animator. The same for the others.
    pub left_foot: ObjectReference,
    pub right_foot: ObjectReference,
    pub hips: ObjectReference,
    /// What feet can stand on.
    pub ground_layers: LayerMask,
    /// How much higher or lower than the character the ground of a foot can be.
    #[reflect(@0.0..=5.0_f32)]
    pub step_height: f32,
    /// Lets the feet follow slopes.
    pub rotate_feet: bool,
    /// Lowers the whole body until the lower foot reaches the ground.
    pub lower_hips: bool,
    /// Higher values follow the ground faster. 0 follows it at once.
    #[reflect(@0.0..=100.0_f32)]
    pub speed: f32,
}

impl Default for FootIK {
    fn default() -> Self {
        Self {
            enabled: true,
            weight: 1.0,
            left_foot: ObjectReference::default(),
            right_foot: ObjectReference::default(),
            hips: ObjectReference::default(),
            ground_layers: LayerMask::EVERYTHING,
            step_height: 0.5,
            rotate_feet: true,
            lower_hips: true,
            speed: 15.0,
        }
    }
}
