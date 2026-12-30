use serde::{Deserialize, Serialize};

use super::SAME_TIME;

/// How a curve goes through a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tangents {
    /// Smooth, but never higher or lower than the keys around.
    #[default]
    Auto,
    /// Smooth, with the slope of the key.
    Free,
    /// Smooth and horizontal.
    Flat,
    /// With a different slope before and after the key.
    Broken,
    /// Straight lines to the keys around.
    Linear,
    /// The value stays the same until the next key.
    Constant,
}

/// A value at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub time: f32,
    pub value: f32,
    #[serde(default, skip_serializing_if = "is_auto")]
    pub tangents: Tangents,
    /// The slope before the key, in units per second. The curve calculates it, unless the
    /// tangents are free or broken.
    #[serde(default, rename = "in", skip_serializing_if = "is_zero")]
    pub slope_in: f32,
    /// The slope after the key.
    #[serde(default, rename = "out", skip_serializing_if = "is_zero")]
    pub slope_out: f32,
}

fn is_auto(tangents: &Tangents) -> bool {
    *tangents == Tangents::Auto
}

fn is_zero(slope: &f32) -> bool {
    *slope == 0.0
}

/// A number that changes over time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<Keyframe>", into = "Vec<Keyframe>")]
pub struct Curve {
    /// Sorted by time, with one key at a time.
    keys: Vec<Keyframe>,
}

impl From<Vec<Keyframe>> for Curve {
    /// The keys can be in any order. Of several at the same time, the last one counts.
    fn from(mut keys: Vec<Keyframe>) -> Self {
        keys.retain(|key| key.time.is_finite() && key.value.is_finite());
        keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        keys.dedup_by(|later, earlier| {
            let is_same = later.time - earlier.time <= SAME_TIME;
            if is_same {
                *earlier = *later;
            }
            is_same
        });
        let mut curve = Self { keys };
        curve.update_slopes();
        curve
    }
}

impl From<Curve> for Vec<Keyframe> {
    fn from(curve: Curve) -> Self {
        curve.keys
    }
}

impl Curve {
    pub fn keys(&self) -> &[Keyframe] {
        &self.keys
    }

    /// Straight lines through points that are sorted by time. Leaves out those that change
    /// nothing.
    pub fn line(points: impl Iterator<Item = (f32, f32)>) -> Self {
        const TOLERANCE: f32 = 1e-5;
        let mut keys: Vec<Keyframe> = Vec::new();
        for (time, value) in points {
            let key = Keyframe {
                time,
                value,
                tangents: Tangents::Linear,
                ..Default::default()
            };
            if let [.., a, b] = keys.as_slice() {
                let part = (b.time - a.time) / (time - a.time).max(SAME_TIME);
                let expected = a.value + (value - a.value) * part;
                if (expected - b.value).abs() <= TOLERANCE {
                    keys.pop();
                }
            }
            keys.push(key);
        }
        keys.into()
    }

    /// The time of the last key.
    pub fn end(&self) -> Option<f32> {
        self.keys.last().map(|key| key.time)
    }

    /// Before the first key and after the last one, the value stays the same. 0 without
    /// keys.
    pub fn at(&self, time: f32) -> f32 {
        let next = self.keys.partition_point(|key| key.time <= time);
        let Some(a) = next.checked_sub(1).map(|index| &self.keys[index]) else {
            return self.keys.first().map_or(0.0, |key| key.value);
        };
        let Some(b) = self.keys.get(next) else {
            return a.value;
        };
        if a.tangents == Tangents::Constant {
            return a.value;
        }
        let length = b.time - a.time;
        let t = (time - a.time) / length;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * a.value
            + (t3 - 2.0 * t2 + t) * length * a.slope_out
            + (3.0 * t2 - 2.0 * t3) * b.value
            + (t3 - t2) * length * b.slope_in
    }

    /// The position of the key at a time.
    pub fn find(&self, time: f32) -> Option<usize> {
        let index = self.keys.partition_point(|key| key.time < time - SAME_TIME);
        let key = self.keys.get(index)?;
        ((key.time - time).abs() <= SAME_TIME).then_some(index)
    }

    /// Changes the key at a time, or adds one. Returns its position.
    pub fn set(&mut self, time: f32, value: f32) -> usize {
        let index = match self.find(time) {
            Some(index) => {
                self.keys[index].value = value;
                index
            }
            None => {
                let index = self.keys.partition_point(|key| key.time < time);
                // Between two keys of the same kind, so is the new one.
                let around = [index.checked_sub(1), Some(index)];
                let around = around.map(|i| self.keys.get(i?).map(|key| key.tangents));
                let tangents = match around {
                    [Some(a), Some(b)] if a == b => a,
                    [Some(a), None] | [None, Some(a)] => a,
                    _ => Tangents::Auto,
                };
                let tangents = match tangents {
                    Tangents::Free | Tangents::Broken | Tangents::Flat => Tangents::Auto,
                    other => other,
                };
                let key = Keyframe {
                    time,
                    value,
                    tangents,
                    ..Default::default()
                };
                self.keys.insert(index, key);
                index
            }
        };
        self.update_slopes();
        index
    }

    /// Adds a key on the curve, which keeps its shape as far as possible.
    pub fn insert_on_curve(&mut self, time: f32) -> usize {
        let value = self.at(time);
        self.set(time, value)
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.keys.len() {
            self.keys.remove(index);
            self.update_slopes();
        }
    }

    /// Changes keys in any way.
    pub fn edit(&mut self, edit: impl FnOnce(&mut Vec<Keyframe>)) {
        edit(&mut self.keys);
        *self = std::mem::take(&mut self.keys).into();
    }

    fn update_slopes(&mut self) {
        let slope = |a: &Keyframe, b: &Keyframe| (b.value - a.value) / (b.time - a.time);
        for index in 0..self.keys.len() {
            let key = self.keys[index];
            let before = index.checked_sub(1).map(|i| slope(&self.keys[i], &key));
            let after = self.keys.get(index + 1).map(|next| slope(&key, next));
            let (slope_in, slope_out) = match key.tangents {
                Tangents::Free => (key.slope_in, key.slope_in),
                Tangents::Broken => (key.slope_in, key.slope_out),
                Tangents::Flat | Tangents::Constant => (0.0, 0.0),
                Tangents::Linear => (before.unwrap_or(0.0), after.unwrap_or(0.0)),
                Tangents::Auto => {
                    let slope = match (before, after) {
                        (Some(a), Some(b)) if a * b > 0.0 => {
                            let (previous, next) = (&self.keys[index - 1], &self.keys[index + 1]);
                            let mean = (next.value - previous.value) / (next.time - previous.time);
                            // Steeper ones would go beyond the keys around.
                            let limit = 3.0 * a.abs().min(b.abs());
                            mean.clamp(-limit, limit)
                        }
                        _ => 0.0,
                    };
                    (slope, slope)
                }
            };
            let key = &mut self.keys[index];
            (key.slope_in, key.slope_out) = (slope_in, slope_out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_go_through_their_keys() {
        let mut curve = Curve::default();
        assert_eq!(curve.at(1.0), 0.0);
        curve.set(1.0, 10.0);
        curve.set(0.0, 0.0);
        curve.set(2.0, 10.0);
        assert_eq!(
            [-1.0, 0.0, 1.0, 2.0, 5.0].map(|t| curve.at(t)),
            [0.0, 0.0, 10.0, 10.0, 10.0]
        );
        assert_eq!(curve.at(0.5), 5.0);
        // It does not go beyond the keys.
        for step in 0..200 {
            let value = curve.at(step as f32 * 0.01);
            assert!((0.0..=10.0).contains(&value), "{value}");
        }
        assert_eq!(curve.set(1.0, 5.0), 1);
        assert_eq!(curve.keys().len(), 3);
        curve.edit(|keys| {
            keys[0].tangents = Tangents::Constant;
            keys[1].tangents = Tangents::Linear;
        });
        assert_eq!(curve.at(0.99), 0.0);
        curve.edit(|keys| keys[1].time = 3.0);
        assert_eq!(curve.keys()[1].value, 10.0);
    }

    #[test]
    fn lines_leave_out_keys_that_change_nothing() {
        let points = [(0.0, 1.0), (1.0, 2.0), (2.0, 3.0), (3.0, 3.0), (4.0, 3.0)];
        let curve = Curve::line(points.into_iter());
        assert_eq!(curve.keys().len(), 3);
        assert_eq!(curve.at(1.5), 2.5);
        assert_eq!(curve.at(3.5), 3.0);
    }
}
