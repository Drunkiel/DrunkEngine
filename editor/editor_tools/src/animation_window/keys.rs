//! The keys of a clip: finding, moving, copying and removing them.

use egui::Color32;
use engine_editor::{
    engine_assets::animation::{
        AnimationClip, ClipEvent, Curve, Keyframe, OBJECT, Property, SAME_TIME, ValueKey,
    },
    theme,
};
use serde_json::Value;

use crate::{reflect_ui::readable, script_ui};

/// A key by the place of its track in the clip, and its own in the track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyRef {
    Curve(usize, usize),
    Value(usize, usize),
    Event(usize),
}

/// A row of the window: a property, one of its parts, or both.
#[derive(Clone, Debug)]
pub struct Row {
    /// Stays the same when keys change.
    pub id: String,
    pub title: String,
    pub hint: String,
    pub color: Option<Color32>,
    /// Whether rows with the parts can follow.
    pub has_parts: bool,
    pub is_part: bool,
    /// The tracks in this row, as references to their first key.
    pub tracks: Vec<KeyRef>,
}

/// The properties of a clip. Those with several parts, such as a position, have a row for all
/// of them, and one for each if it is not collapsed.
pub fn rows(clip: &AnimationClip, collapsed: &[String]) -> Vec<Row> {
    let curves = clip.curves.iter().enumerate();
    let curves = curves.map(|(index, track)| (&track.target, KeyRef::Curve(index, 0)));
    let values = clip.values.iter().enumerate();
    let values = values.map(|(index, track)| (&track.target, KeyRef::Value(index, 0)));
    let mut tracks: Vec<(&Property, KeyRef)> = curves.chain(values).collect();
    // Parts have the order x, y, z and r, g, b, a.
    let order = |target: &Property| {
        let part = target.split().1.unwrap_or("");
        "xyzrgba".find(part).unwrap_or(0)
    };
    tracks.sort_by_key(|(target, _)| {
        let (name, _) = target.split();
        (
            &target.path,
            &target.component,
            name.to_owned(),
            order(target),
        )
    });
    let mut rows: Vec<Row> = Vec::new();
    let mut index = 0;
    while index < tracks.len() {
        let (target, _) = tracks[index];
        let (name, part) = target.split();
        let is_same = |other: &Property| {
            other.path == target.path
                && other.component == target.component
                && other.split().0 == name
                && other.split().1.is_some() == part.is_some()
        };
        let count = tracks[index..]
            .iter()
            .take_while(|(other, _)| part.is_some() && is_same(other))
            .count()
            .max(1);
        let group = &tracks[index..index + count];
        let object = target.path.rsplit('/').next().unwrap_or("");
        let object = if object.is_empty() {
            String::new()
        } else {
            format!("{object} : ")
        };
        let id = format!("{}/{}/{name}", target.path, target.component);
        let hint = format!(
            "{}\n{}",
            if target.path.is_empty() {
                "The object with the Animator"
            } else {
                &target.path
            },
            component_title(target)
        );
        if count == 1 {
            let title = match part {
                Some(part) => format!("{object}{} {}", title_of(name), part.to_uppercase()),
                None => format!("{object}{}", title_of(name)),
            };
            rows.push(Row {
                id: format!("{id}.{}", part.unwrap_or("")),
                title,
                hint,
                color: None,
                has_parts: false,
                is_part: false,
                tracks: vec![group[0].1],
            });
        } else {
            let is_collapsed = collapsed.contains(&id);
            rows.push(Row {
                id: id.clone(),
                title: format!("{object}{}", title_of(name)),
                hint: hint.clone(),
                color: None,
                has_parts: true,
                is_part: false,
                tracks: group.iter().map(|(_, track)| *track).collect(),
            });
            if !is_collapsed {
                for (target, track) in group {
                    let part = target.split().1.unwrap_or("");
                    rows.push(Row {
                        id: format!("{id}.{part}"),
                        title: part.to_uppercase(),
                        hint: hint.clone(),
                        color: Some(part_color(part)),
                        has_parts: false,
                        is_part: true,
                        tracks: vec![*track],
                    });
                }
            }
        }
        index += count;
    }
    rows
}

fn title_of(name: &str) -> String {
    match name {
        "active" => "Is Active".to_owned(),
        name => readable(name),
    }
}

fn component_title(target: &Property) -> String {
    match target.script() {
        Some(class) => script_ui::title(class),
        None if target.component == OBJECT => "Object".to_owned(),
        None => {
            let name = target.component.rsplit('.').next().unwrap_or("");
            readable(name)
        }
    }
}

/// The color of a curve.
pub fn part_color(part: &str) -> Color32 {
    match part {
        "x" | "r" => theme::AXIS_X,
        "y" | "g" => theme::AXIS_Y,
        "z" | "b" => theme::AXIS_Z,
        "a" => theme::TEXT,
        _ => theme::ACCENT,
    }
}

pub fn time_of(clip: &AnimationClip, key: KeyRef) -> Option<f32> {
    match key {
        KeyRef::Curve(track, key) => Some(clip.curves.get(track)?.curve.keys().get(key)?.time),
        KeyRef::Value(track, key) => Some(clip.values.get(track)?.keys.get(key)?.time),
        KeyRef::Event(index) => Some(clip.events.get(index)?.time),
    }
}

fn keys_of_track(clip: &AnimationClip, track: KeyRef) -> Vec<KeyRef> {
    match track {
        KeyRef::Curve(track, _) => {
            let count = clip.curves.get(track).map_or(0, |t| t.curve.keys().len());
            (0..count).map(|key| KeyRef::Curve(track, key)).collect()
        }
        KeyRef::Value(track, _) => {
            let count = clip.values.get(track).map_or(0, |t| t.keys.len());
            (0..count).map(|key| KeyRef::Value(track, key)).collect()
        }
        KeyRef::Event(_) => (0..clip.events.len()).map(KeyRef::Event).collect(),
    }
}

pub fn keys_of_row(clip: &AnimationClip, row: &Row) -> Vec<KeyRef> {
    let tracks = row.tracks.iter();
    tracks
        .flat_map(|track| keys_of_track(clip, *track))
        .collect()
}

pub fn all_keys(clip: &AnimationClip) -> Vec<KeyRef> {
    let curves = (0..clip.curves.len()).map(|track| KeyRef::Curve(track, 0));
    let values = (0..clip.values.len()).map(|track| KeyRef::Value(track, 0));
    let tracks = curves.chain(values).chain([KeyRef::Event(0)]);
    tracks
        .flat_map(|track| keys_of_track(clip, track))
        .collect()
}

/// The times at which there is any key, sorted.
pub fn key_times(clip: &AnimationClip) -> Vec<f32> {
    let keys = all_keys(clip).into_iter();
    let mut times: Vec<f32> = keys.filter_map(|key| time_of(clip, key)).collect();
    times.sort_by(f32::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < SAME_TIME);
    times
}

/// Forgets keys that do not exist any more, for example after Undo.
pub fn remove_missing(selected: &mut Vec<KeyRef>, clip: &AnimationClip) {
    selected.retain(|key| time_of(clip, *key).is_some());
}

/// Moves keys in time, and those of curves also in their value. Keys that are hit are
/// replaced. Returns where the moved keys are then.
pub fn shift(clip: &mut AnimationClip, keys: &[KeyRef], time: f32, value: f32) -> Vec<KeyRef> {
    let mut moved = Vec::new();
    for (index, track) in clip.curves.iter_mut().enumerate() {
        let is_moved = |key: usize| keys.contains(&KeyRef::Curve(index, key));
        let mut times = Vec::new();
        let old: Vec<Keyframe> = track.curve.keys().to_vec();
        if !(0..old.len()).any(is_moved) {
            continue;
        }
        let mut stay = Vec::new();
        let mut new = Vec::new();
        for (key, mut frame) in old.into_iter().enumerate() {
            if is_moved(key) {
                frame.time = (frame.time + time).max(0.0);
                frame.value += value;
                times.push(frame.time);
                new.push(frame);
            } else {
                stay.push(frame);
            }
        }
        // The last one of several at the same time counts.
        stay.extend(new);
        track.curve = Curve::from(stay);
        moved.extend(
            times
                .iter()
                .filter_map(|time| Some(KeyRef::Curve(index, track.curve.find(*time)?))),
        );
    }
    for (index, track) in clip.values.iter_mut().enumerate() {
        let is_moved = |key: usize| keys.contains(&KeyRef::Value(index, key));
        if !(0..track.keys.len()).any(is_moved) {
            continue;
        }
        let old = std::mem::take(&mut track.keys);
        let (new, stay): (Vec<_>, Vec<_>) = old
            .into_iter()
            .enumerate()
            .partition(|(key, _)| is_moved(*key));
        track.keys = stay.into_iter().map(|(_, key)| key).collect();
        let mut times = Vec::new();
        for (_, key) in new {
            let time = (key.time + time).max(0.0);
            track.set(time, key.value);
            times.push(time);
        }
        moved.extend(times.iter().filter_map(|time| {
            let key = track
                .keys
                .iter()
                .position(|key| (key.time - time).abs() <= SAME_TIME)?;
            Some(KeyRef::Value(index, key))
        }));
    }
    let mut events: Vec<(ClipEvent, bool)> = std::mem::take(&mut clip.events)
        .into_iter()
        .enumerate()
        .map(|(index, mut event)| {
            let is_moved = keys.contains(&KeyRef::Event(index));
            if is_moved {
                event.time = (event.time + time).max(0.0);
            }
            (event, is_moved)
        })
        .collect();
    events.sort_by(|a, b| a.0.time.total_cmp(&b.0.time));
    for (index, (event, is_moved)) in events.into_iter().enumerate() {
        clip.events.push(event);
        if is_moved {
            moved.push(KeyRef::Event(index));
        }
    }
    moved.sort();
    moved.dedup();
    moved
}

/// Removes keys, and tracks that have none left.
pub fn delete(clip: &mut AnimationClip, keys: &[KeyRef]) {
    let mut keys = keys.to_vec();
    keys.sort();
    for key in keys.into_iter().rev() {
        match key {
            KeyRef::Curve(track, key) => clip.curves[track].curve.remove(key),
            KeyRef::Value(track, key) => {
                clip.values[track].keys.remove(key);
            }
            KeyRef::Event(index) => {
                clip.events.remove(index);
            }
        }
    }
    clip.curves.retain(|track| !track.curve.keys().is_empty());
    clip.values.retain(|track| !track.keys.is_empty());
}

pub fn remove_row(clip: &mut AnimationClip, row: &Row) {
    let keys = keys_of_row(clip, row);
    delete(clip, &keys);
}

/// Adds keys to a row that do not change its values.
pub fn insert(clip: &mut AnimationClip, row: &Row, time: f32) {
    for track in &row.tracks {
        match *track {
            KeyRef::Curve(track, _) => {
                clip.curves[track].curve.insert_on_curve(time);
            }
            KeyRef::Value(track, _) => {
                let track = &mut clip.values[track];
                if let Some(index) = track.index_at(time) {
                    let value = track.keys[index].value.clone();
                    track.set(time, value);
                }
            }
            KeyRef::Event(_) => {}
        }
    }
}

/// Copied keys. Times are relative to the first one.
#[derive(Clone, Debug, Default)]
pub struct Clipboard {
    curves: Vec<(Property, Keyframe)>,
    values: Vec<(Property, ValueKey)>,
    events: Vec<ClipEvent>,
}

impl Clipboard {
    pub fn new(clip: &AnimationClip, keys: &[KeyRef]) -> Self {
        let times = keys.iter().filter_map(|key| time_of(clip, *key));
        let start = times.fold(f32::INFINITY, f32::min);
        let mut copied = Self::default();
        for key in keys {
            match *key {
                KeyRef::Curve(track, key) => {
                    let track = &clip.curves[track];
                    let mut frame = track.curve.keys()[key];
                    frame.time -= start;
                    copied.curves.push((track.target.clone(), frame));
                }
                KeyRef::Value(track, key) => {
                    let track = &clip.values[track];
                    let mut frame = track.keys[key].clone();
                    frame.time -= start;
                    copied.values.push((track.target.clone(), frame));
                }
                KeyRef::Event(index) => {
                    let mut event = clip.events[index].clone();
                    event.time -= start;
                    copied.events.push(event);
                }
            }
        }
        copied
    }

    /// Adds the keys to the same properties, beginning at a time, and returns where they are.
    pub fn paste(&self, clip: &mut AnimationClip, time: f32) -> Vec<KeyRef> {
        for (target, key) in &self.curves {
            let curve = clip.curve_mut(target);
            curve.edit(|keys| {
                keys.push(Keyframe {
                    time: key.time + time,
                    ..*key
                });
            });
        }
        for (target, key) in &self.values {
            let value: Value = key.value.clone();
            clip.value_track_mut(target).set(key.time + time, value);
        }
        for event in &self.events {
            clip.events.push(ClipEvent {
                time: event.time + time,
                ..event.clone()
            });
        }
        clip.events.sort_by(|a, b| a.time.total_cmp(&b.time));
        let is_pasted = |key: &KeyRef| {
            let Some(at) = time_of(clip, *key) else {
                return false;
            };
            let is_at = |other: f32| (other + time - at).abs() <= SAME_TIME;
            match key {
                KeyRef::Curve(track, _) => {
                    let target = &clip.curves[*track].target;
                    self.curves
                        .iter()
                        .any(|(t, k)| t == target && is_at(k.time))
                }
                KeyRef::Value(track, _) => {
                    let target = &clip.values[*track].target;
                    self.values
                        .iter()
                        .any(|(t, k)| t == target && is_at(k.time))
                }
                KeyRef::Event(_) => self.events.iter().any(|event| is_at(event.time)),
            }
        };
        all_keys(clip).into_iter().filter(is_pasted).collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn clip() -> AnimationClip {
        let mut clip = AnimationClip::default();
        for (part, value) in [("z", 3.0), ("x", 1.0), ("y", 2.0)] {
            let target = Property::new("Arm", "engine.transform", &format!("position.{part}"));
            let curve = clip.curve_mut(&target);
            curve.set(0.0, value);
            curve.set(1.0, value + 1.0);
        }
        let target = Property::new("", "engine.sprite_renderer", "sprite");
        let track = clip.value_track_mut(&target);
        track.set(0.0, json!(1));
        track.set(1.0, json!(2));
        clip.events.push(ClipEvent {
            time: 0.5,
            ..Default::default()
        });
        clip
    }

    #[test]
    fn parts_of_a_property_are_in_order() {
        let clip = clip();
        let titles: Vec<_> = rows(&clip, &[]).into_iter().map(|row| row.title).collect();
        assert_eq!(titles, ["Sprite", "Arm : Position", "X", "Y", "Z"]);
        let position = rows(&clip, &[]).remove(1);
        assert_eq!(keys_of_row(&clip, &position).len(), 6);
        assert_eq!(rows(&clip, &[position.id]).len(), 2);
        assert_eq!(key_times(&clip), [0.0, 0.5, 1.0]);
    }

    #[test]
    fn keys_are_moved_copied_and_removed() {
        let mut clip = clip();
        // X is the second curve. Its first key goes beyond the last one.
        let keys = [KeyRef::Curve(1, 0), KeyRef::Value(0, 1), KeyRef::Event(0)];
        let moved = shift(&mut clip, &keys, 1.5, 10.0);
        assert_eq!(
            moved,
            [KeyRef::Curve(1, 1), KeyRef::Value(0, 1), KeyRef::Event(0)]
        );
        let x = &clip.curves[1].curve;
        assert_eq!((x.keys()[0].value, x.at(1.5)), (2.0, 11.0));
        assert_eq!(clip.values[0].keys[1].time, 2.5);

        let copied = Clipboard::new(&clip, &moved);
        let pasted = copied.paste(&mut clip, 4.0);
        assert_eq!(pasted.len(), 3);
        // The first copied key was at 1.5.
        assert_eq!(clip.curves[1].curve.at(4.0), 11.0);
        assert_eq!(clip.values[0].keys[2].time, 5.0);
        assert_eq!(clip.events[1].time, 4.5);

        delete(&mut clip, &[KeyRef::Curve(0, 0), KeyRef::Curve(0, 1)]);
        assert_eq!(clip.curves.len(), 2);
        let row = rows(&clip, &[]).remove(0);
        remove_row(&mut clip, &row);
        assert!(clip.values.is_empty());
    }
}
