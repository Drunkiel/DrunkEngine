//! The values of all animated fields of one Animator at one time.

use std::sync::Arc;

use engine_scene::{bevy_reflect::PartialReflect, glam::Quat};
use serde_json::Value;

/// A value that is not a number, such as a sprite.
pub struct Other {
    pub json: Value,
    /// In the type of the field. `None` for fields of scripts.
    pub parsed: Option<Box<dyn PartialReflect>>,
}

/// One value for every slot of a [`Binding`](crate::binding::Binding).
#[derive(Clone, Default)]
pub struct Values {
    pub numbers: Vec<f32>,
    pub rotations: Vec<Quat>,
    pub others: Vec<Arc<Other>>,
}

/// The sum of what several clips say, and how much each value counts so far. Clips do not
/// have a value for every slot.
#[derive(Clone, Default)]
pub struct Pose {
    pub numbers: Vec<(f32, f32)>,
    /// Quaternions can be added if they are normalized afterwards.
    rotations: Vec<(Quat, f32)>,
    others: Vec<Mixed>,
}

/// The value that counts most, how much that is, and how much there is altogether.
#[derive(Clone, Default)]
struct Mixed {
    value: Option<Arc<Other>>,
    largest: f32,
    sum: f32,
}

/// How a layer changes the values of those before it.
#[derive(Clone, Copy)]
pub enum Combine<'a> {
    /// The first layer. Slots without a value get one from here.
    Base(&'a Values),
    Override(f32),
    Additive(f32),
}

/// The slots that a layer may change.
#[derive(Clone, Default)]
pub struct Mask {
    pub numbers: Vec<bool>,
    pub rotations: Vec<bool>,
    pub others: Vec<bool>,
}

impl Pose {
    /// Removes all values. `values` tells how many slots there are.
    pub fn clear(&mut self, values: &Values) {
        self.numbers.clear();
        self.numbers.resize(values.numbers.len(), (0.0, 0.0));
        self.rotations.clear();
        let nothing = (Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), 0.0);
        self.rotations.resize(values.rotations.len(), nothing);
        self.others.clear();
        self.others.resize_with(values.others.len(), Mixed::default);
    }

    pub fn add_number(&mut self, slot: usize, value: f32, weight: f32) {
        let (sum, weights) = &mut self.numbers[slot];
        *sum += value * weight;
        *weights += weight;
    }

    pub fn add_rotation(&mut self, slot: usize, value: Quat, weight: f32) {
        let (sum, weights) = &mut self.rotations[slot];
        // Both signs stand for the same rotation. Those that are close can be added.
        let sign = if sum.dot(value) < 0.0 { -1.0 } else { 1.0 };
        *sum += value * (weight * sign);
        *weights += weight;
    }

    pub fn add_other(&mut self, slot: usize, value: &Arc<Other>, weight: f32) {
        let mixed = &mut self.others[slot];
        mixed.sum += weight;
        if weight > mixed.largest {
            mixed.largest = weight;
            mixed.value = Some(value.clone());
        }
    }

    /// Adds everything in another pose.
    pub fn add_pose(&mut self, pose: &Self, weight: f32) {
        for (slot, (sum, weights)) in pose.numbers.iter().enumerate() {
            let (total, all) = &mut self.numbers[slot];
            *total += sum * weight;
            *all += weights * weight;
        }
        for (slot, (sum, weights)) in pose.rotations.iter().enumerate() {
            if *weights > 0.0 {
                self.add_rotation(slot, sum.normalize(), weights * weight);
            }
        }
        for (slot, mixed) in pose.others.iter().enumerate() {
            if let Some(value) = &mixed.value {
                self.add_other(slot, value, mixed.sum * weight);
            }
        }
    }

    pub fn apply(&self, combine: Combine<'_>, mask: Option<&Mask>, values: &mut Values) {
        let is_masked = |list: fn(&Mask) -> &Vec<bool>, slot: usize| {
            mask.is_some_and(|mask| !list(mask).get(slot).copied().unwrap_or(false))
        };
        for (slot, (sum, weight)) in self.numbers.iter().enumerate() {
            let value = &mut values.numbers[slot];
            match combine {
                Combine::Base(fill) => {
                    *value = sum + fill.numbers[slot] * (1.0 - weight);
                }
                _ if *weight <= 0.0 || is_masked(|m| &m.numbers, slot) => {}
                Combine::Override(layer) => {
                    *value += (sum / weight - *value) * (weight * layer).min(1.0);
                }
                Combine::Additive(layer) => *value += sum * layer,
            }
        }
        for (slot, (sum, weight)) in self.rotations.iter().enumerate() {
            let value = &mut values.rotations[slot];
            let weight = weight.min(1.0);
            let is_nothing = weight <= 0.0 || sum.length_squared() < 1e-12;
            match combine {
                Combine::Base(fill) => {
                    *value = if is_nothing {
                        fill.rotations[slot]
                    } else if weight > 0.9999 {
                        sum.normalize()
                    } else {
                        fill.rotations[slot].slerp(sum.normalize(), weight)
                    };
                }
                _ if is_nothing || is_masked(|m| &m.rotations, slot) => {}
                Combine::Override(layer) => {
                    *value = value.slerp(sum.normalize(), (weight * layer).min(1.0));
                }
                Combine::Additive(layer) => {
                    let part = Quat::IDENTITY.slerp(sum.normalize(), (weight * layer).min(1.0));
                    *value *= part;
                }
            }
        }
        for (slot, mixed) in self.others.iter().enumerate() {
            let value = &mut values.others[slot];
            match (combine, &mixed.value) {
                (Combine::Base(_), Some(new)) if mixed.largest >= 1.0 - mixed.sum => {
                    value.clone_from(new);
                }
                (Combine::Base(fill), _) => value.clone_from(&fill.others[slot]),
                (Combine::Override(layer) | Combine::Additive(layer), Some(new))
                    if mixed.sum * layer >= 0.5 && !is_masked(|m| &m.others, slot) =>
                {
                    value.clone_from(new);
                }
                _ => {}
            }
        }
    }
}
