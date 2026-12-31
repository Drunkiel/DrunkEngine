//! Connects the tracks of clips to the objects of a scene.

use std::{collections::HashMap, sync::Arc};

use bevy_ecs::{entity::Entity, hierarchy::Children, world::World};
use engine_scene::{
    ComponentRegistry, GameObject, ObjectId,
    animation::{FieldValue, find_below, read_number, write_number},
    bevy_reflect::{GetPath, ParsedPath, PartialReflect, Reflect},
    components::Transform,
    engine_assets::animation::{ClipAsset, OBJECT, Property, ValueTrack},
    glam::{Quat, Vec3},
    scripts_of,
};
use serde_json::{Value, json};

use crate::{
    animators::ScriptDefaults,
    pose::{Mask, Other, Pose, Values},
    prepare::Prepared,
    root::RootTrack,
};

const TRANSFORM: &str = "engine.transform";

/// A new value for the field of a script.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptValue {
    pub object: ObjectId,
    pub class: String,
    pub field: String,
    pub value: Value,
}

/// Slots of the values of a Transform.
#[derive(Default)]
struct TransformTarget {
    position: [Option<usize>; 3],
    rotation: Option<usize>,
    scale: [Option<usize>; 3],
    /// The angles at the start. The same rotation can have different ones.
    angles: Vec3,
}

/// Changes one field of a component.
struct FieldTarget {
    entity: Entity,
    /// Its place in the registry.
    component: usize,
    path: ParsedPath,
    slot: usize,
}

struct ScriptTarget {
    object: ObjectId,
    class: String,
    field: String,
    /// What the field was at the start. Clips may change only a part of it.
    value: Value,
    /// Parts of the value with their slots. An empty name stands for the whole value.
    numbers: Vec<(String, usize)>,
    other: Option<usize>,
    last: Option<Value>,
}

/// Everything that a set of clips changes. Each value has a slot in [`Values`].
pub struct Binding {
    root: Entity,
    registry: Arc<ComponentRegistry>,
    /// As they were when the binding was made.
    pub defaults: Values,
    /// The path of the object of each slot.
    paths: [Vec<String>; 3],
    transforms: Vec<(Entity, TransformTarget)>,
    transform_index: HashMap<Entity, usize>,
    numbers: Vec<FieldTarget>,
    others: Vec<FieldTarget>,
    actives: Vec<(Entity, usize)>,
    scripts: Vec<ScriptTarget>,
    /// Slots of fields that were found already.
    known: HashMap<(Entity, String, String), usize>,
}

/// A clip whose tracks know their slots.
pub struct BoundClip {
    pub asset: Arc<ClipAsset>,
    /// How the clip moves the whole object.
    pub root: Option<Arc<RootTrack>>,
    /// Curves and their slots.
    curves: Vec<(usize, usize)>,
    /// The curves for the three angles, the angles without them, and the slot.
    angles: Vec<([Option<usize>; 3], Vec3, usize)>,
    /// Tracks, their slots and the values of their keys.
    others: Vec<(usize, usize, Vec<Arc<Other>>)>,
    bones: Vec<BoneSlots>,
}

struct BoneSlots {
    track: usize,
    position: [usize; 3],
    rotation: usize,
    scale: [usize; 3],
}

impl Binding {
    pub fn new(root: Entity, registry: Arc<ComponentRegistry>) -> Self {
        Self {
            root,
            registry,
            defaults: Values::default(),
            paths: Default::default(),
            transforms: Vec::new(),
            transform_index: HashMap::new(),
            numbers: Vec::new(),
            others: Vec::new(),
            actives: Vec::new(),
            scripts: Vec::new(),
            known: HashMap::new(),
        }
    }

    /// Adds slots for what the clip changes. Tracks of objects and components that do not
    /// exist are left out.
    pub fn bind(&mut self, world: &World, clip: Prepared) -> BoundClip {
        let Prepared { asset, root } = clip;
        let mut bound = BoundClip {
            root,
            curves: Vec::new(),
            angles: Vec::new(),
            others: Vec::new(),
            bones: Vec::new(),
            asset: asset.clone(),
        };
        let clip = &asset.clip;
        let mut angles: HashMap<Entity, [Option<usize>; 3]> = HashMap::new();
        for (index, track) in clip.curves.iter().enumerate() {
            let target = &track.target;
            let Some(entity) = find_below(world, self.root, &target.path) else {
                continue;
            };
            if target.component == TRANSFORM
                && let ("rotation", Some(axis)) = target.split()
            {
                if let Some(axis) = axis_index(axis) {
                    angles.entry(entity).or_default()[axis] = Some(index);
                }
                continue;
            }
            if let Some(slot) = self.number_slot(world, entity, target) {
                bound.curves.push((index, slot));
            }
        }
        for (entity, curves) in angles {
            if let Some(transform) = world.get::<Transform>(entity).copied() {
                let path = curves.iter().flatten().next();
                let path = path.map_or("", |index| &clip.curves[*index].target.path);
                let slot = self.rotation_slot(entity, path, &transform);
                bound.angles.push((curves, transform.rotation, slot));
            }
        }
        for (index, track) in clip.values.iter().enumerate() {
            if let Some((slot, keys)) = self.bind_values(world, track) {
                bound.others.push((index, slot, keys));
            }
        }
        for (index, track) in clip.bones.iter().enumerate() {
            let Some(entity) = find_object(world, self.root, &track.path) else {
                continue;
            };
            let Some(transform) = world.get::<Transform>(entity).copied() else {
                continue;
            };
            let slots = BoneSlots {
                track: index,
                position: [0, 1, 2]
                    .map(|axis| self.axis_slot(entity, &track.path, &transform, false, axis)),
                rotation: self.rotation_slot(entity, &track.path, &transform),
                scale: [0, 1, 2]
                    .map(|axis| self.axis_slot(entity, &track.path, &transform, true, axis)),
            };
            bound.bones.push(slots);
        }
        bound
    }

    fn transform_target(&mut self, entity: Entity) -> &mut TransformTarget {
        let index = *self.transform_index.entry(entity).or_insert_with(|| {
            self.transforms.push((entity, TransformTarget::default()));
            self.transforms.len() - 1
        });
        &mut self.transforms[index].1
    }

    fn rotation_slot(&mut self, entity: Entity, path: &str, transform: &Transform) -> usize {
        if let Some(slot) = self.transform_target(entity).rotation {
            return slot;
        }
        let slot = self.defaults.rotations.len();
        self.defaults.rotations.push(transform.quaternion());
        self.paths[1].push(path.to_owned());
        let target = self.transform_target(entity);
        target.rotation = Some(slot);
        target.angles = transform.rotation;
        slot
    }

    /// The slot for a part of the position or scale.
    fn axis_slot(
        &mut self,
        entity: Entity,
        path: &str,
        transform: &Transform,
        is_scale: bool,
        axis: usize,
    ) -> usize {
        let next = self.defaults.numbers.len();
        let target = self.transform_target(entity);
        let (slots, value) = if is_scale {
            (&mut target.scale, transform.scale)
        } else {
            (&mut target.position, transform.position)
        };
        if let Some(slot) = slots[axis] {
            return slot;
        }
        slots[axis] = Some(next);
        self.add_number(path, value.to_array()[axis])
    }

    fn add_number(&mut self, path: &str, value: f32) -> usize {
        self.defaults.numbers.push(value);
        self.paths[0].push(path.to_owned());
        self.defaults.numbers.len() - 1
    }

    fn number_slot(&mut self, world: &World, entity: Entity, target: &Property) -> Option<usize> {
        if target.component == TRANSFORM
            && let (name @ ("position" | "scale"), Some(axis)) = target.split()
        {
            let transform = world.get::<Transform>(entity).copied()?;
            let axis = axis_index(axis)?;
            let is_scale = name == "scale";
            return Some(self.axis_slot(entity, &target.path, &transform, is_scale, axis));
        }
        let key = (entity, target.component.clone(), target.property.clone());
        if let Some(slot) = self.known.get(&key) {
            return Some(*slot);
        }
        let slot = if target.component == OBJECT {
            let object = world.get::<GameObject>(entity)?;
            let slot = self.add_number(&target.path, f32::from(u8::from(object.active)));
            self.actives.push((entity, slot));
            slot
        } else if let Some(class) = target.script() {
            let (field, part) = target.split();
            let index = self.script_target(world, entity, class, field)?;
            let part = part.unwrap_or("");
            let value = part_of(&self.scripts[index].value, part)?;
            let slot = self.add_number(&target.path, value);
            self.scripts[index].numbers.push((part.to_owned(), slot));
            slot
        } else {
            let (component, path) = self.find_field(target)?;
            let value = self.registry.at(component)?.get(world, entity)?;
            let value = read_number(path_value(value, &path)?)?;
            let slot = self.add_number(&target.path, value);
            self.numbers.push(FieldTarget {
                entity,
                component,
                path,
                slot,
            });
            slot
        };
        self.known.insert(key, slot);
        Some(slot)
    }

    fn find_field(&self, target: &Property) -> Option<(usize, ParsedPath)> {
        let component = self.registry.index_of(&target.component)?;
        Some((component, ParsedPath::parse(&target.property).ok()?))
    }

    /// The place of a script in the list of those that clips change.
    fn script_target(
        &mut self,
        world: &World,
        entity: Entity,
        class: &str,
        field: &str,
    ) -> Option<usize> {
        let object = world.get::<GameObject>(entity)?.id();
        let is_same = |target: &ScriptTarget| {
            target.object == object && target.class == class && target.field == field
        };
        if let Some(index) = self.scripts.iter().position(is_same) {
            return Some(index);
        }
        let mut scripts = scripts_of(world, entity).iter();
        let script = scripts.find(|script| script.class == class)?;
        let value = match script.values.get(field) {
            Some(value) => value.clone(),
            None => world.get_resource::<ScriptDefaults>()?.get(class, field)?,
        };
        self.scripts.push(ScriptTarget {
            object,
            class: class.to_owned(),
            field: field.to_owned(),
            value,
            numbers: Vec::new(),
            other: None,
            last: None,
        });
        Some(self.scripts.len() - 1)
    }

    fn bind_values(
        &mut self,
        world: &World,
        track: &ValueTrack,
    ) -> Option<(usize, Vec<Arc<Other>>)> {
        let target = &track.target;
        let entity = find_below(world, self.root, &target.path)?;
        let key = (entity, target.component.clone(), target.property.clone());
        if let Some(class) = target.script() {
            let slot = match self.known.get(&key) {
                Some(slot) => *slot,
                None => {
                    let index = self.script_target(world, entity, class, &target.property)?;
                    let json = self.scripts[index].value.clone();
                    let slot = self.add_other(&target.path, Other { json, parsed: None });
                    self.scripts[index].other = Some(slot);
                    self.known.insert(key, slot);
                    slot
                }
            };
            let keys = track.keys.iter().map(|key| {
                let json = key.value.clone();
                Arc::new(Other { json, parsed: None })
            });
            return Some((slot, keys.collect()));
        }

        let (component, path) = self.find_field(target)?;
        let registry = self.registry.clone();
        let current = registry.at(component)?.get(world, entity)?;
        let current = path_value(current, &path)?;
        let parse = |json: Value| {
            let parsed = Some(registry.parse_value(current, &json)?);
            Some(Other { json, parsed })
        };
        let slot = match self.known.get(&key) {
            Some(slot) => *slot,
            None => {
                let FieldValue::Other(json) = registry.read_value(current)? else {
                    return None;
                };
                let slot = self.add_other(&target.path, parse(json)?);
                self.others.push(FieldTarget {
                    entity,
                    component,
                    path,
                    slot,
                });
                self.known.insert(key, slot);
                slot
            }
        };
        let keys = track.keys.iter().map(|key| {
            // Something that does not fit any more changes nothing.
            let value = parse(key.value.clone());
            value.map_or_else(|| self.defaults.others[slot].clone(), Arc::new)
        });
        Some((slot, keys.collect()))
    }

    fn add_other(&mut self, path: &str, value: Other) -> usize {
        self.defaults.others.push(Arc::new(value));
        self.paths[2].push(path.to_owned());
        self.defaults.others.len() - 1
    }

    /// The slots of objects at these paths and below them.
    pub fn mask(&self, paths: &[String]) -> Mask {
        let is_included = |path: &String| {
            paths.iter().any(|start| {
                path.strip_prefix(start.as_str()).is_some_and(|rest| {
                    start.is_empty() || rest.is_empty() || rest.starts_with('/')
                })
            })
        };
        let [numbers, rotations, others] =
            [0, 1, 2].map(|kind| self.paths[kind].iter().map(is_included).collect());
        Mask {
            numbers,
            rotations,
            others,
        }
    }

    /// Gives the objects their values. Those of scripts are added to `scripts` if they have
    /// changed.
    pub fn write(&mut self, world: &mut World, values: &Values, scripts: &mut Vec<ScriptValue>) {
        for (entity, target) in &self.transforms {
            let Some(mut transform) = world.get_mut::<Transform>(*entity) else {
                continue;
            };
            let mut new = *transform;
            let number = |slot: Option<usize>, old: f32| slot.map_or(old, |s| values.numbers[s]);
            for axis in 0..3 {
                new.position[axis] = number(target.position[axis], new.position[axis]);
                new.scale[axis] = number(target.scale[axis], new.scale[axis]);
            }
            if let Some(slot) = target.rotation {
                new.set_quaternion(values.rotations[slot]);
            }
            if new != *transform {
                *transform = new;
            }
        }
        for target in &self.numbers {
            let number = values.numbers[target.slot];
            self.edit(world, target, |value| write_number(value, number));
        }
        for target in &self.others {
            let Some(new) = &values.others[target.slot].parsed else {
                continue;
            };
            self.edit(world, target, |value| {
                value.reflect_partial_eq(&**new) != Some(true) && value.try_apply(&**new).is_ok()
            });
        }
        for (entity, slot) in &self.actives {
            let active = values.numbers[*slot] >= 0.5;
            if let Some(mut object) = world.get_mut::<GameObject>(*entity)
                && object.active != active
            {
                object.active = active;
                engine_scene::StructureChanges::add(world, *entity);
            }
        }
        for target in &mut self.scripts {
            let mut value = target.value.clone();
            for (part, slot) in &target.numbers {
                set_part(&mut value, part, values.numbers[*slot]);
            }
            if let Some(slot) = target.other {
                value.clone_from(&values.others[slot].json);
            }
            if target.last.as_ref() != Some(&value) {
                target.last = Some(value.clone());
                scripts.push(ScriptValue {
                    object: target.object,
                    class: target.class.clone(),
                    field: target.field.clone(),
                    value,
                });
            }
        }
    }

    /// Gives the objects the values that they had when the binding was made. Those of scripts
    /// are not changed.
    pub fn restore(&mut self, world: &mut World) {
        let values = self.defaults.clone();
        self.write(world, &values, &mut Vec::new());
        for (entity, target) in &self.transforms {
            if target.rotation.is_some()
                && let Some(mut transform) = world.get_mut::<Transform>(*entity)
            {
                transform.rotation = target.angles;
            }
        }
    }

    fn edit(
        &self,
        world: &mut World,
        target: &FieldTarget,
        mut edit: impl FnMut(&mut dyn PartialReflect) -> bool,
    ) {
        if let Some(info) = self.registry.at(target.component) {
            info.edit(world, target.entity, &mut |component| {
                let value = component.reflect_path_mut(&target.path);
                value.is_ok_and(&mut edit)
            });
        }
    }
}

impl BoundClip {
    /// Adds the values at a time in seconds. `additive` gives how they differ from those at
    /// the start of the clip.
    pub fn sample(&self, time: f32, weight: f32, additive: bool, pose: &mut Pose) {
        let clip = &self.asset.clip;
        for (track, slot) in &self.curves {
            let curve = &clip.curves[*track].curve;
            let start = if additive { curve.at(0.0) } else { 0.0 };
            pose.add_number(*slot, curve.at(time) - start, weight);
        }
        for (curves, without, slot) in &self.angles {
            let at = |time: f32| {
                let mut rotation = *without;
                for (axis, curve) in curves.iter().enumerate() {
                    if let Some(curve) = curve {
                        rotation[axis] = clip.curves[*curve].curve.at(time);
                    }
                }
                let transform = Transform {
                    rotation,
                    ..Transform::default()
                };
                transform.quaternion()
            };
            pose.add_rotation(*slot, difference(at, time, additive), weight);
        }
        for (track, slot, keys) in &self.others {
            let index = clip.values[*track].index_at(time);
            if let Some(value) = index.and_then(|index| keys.get(index)) {
                pose.add_other(*slot, value, weight);
            }
        }
        for slots in &self.bones {
            let track = &clip.bones[slots.track];
            for (keys, slots, nothing) in [
                (&track.positions, slots.position, Vec3::ZERO),
                (&track.scales, slots.scale, Vec3::ZERO),
            ] {
                if let Some(value) = keys.at(time) {
                    let start = keys.at(0.0).filter(|_| additive).unwrap_or(nothing);
                    for (slot, value) in slots.iter().zip((value - start).to_array()) {
                        pose.add_number(*slot, value, weight);
                    }
                }
            }
            if !track.rotations.is_empty() {
                let at = |time| track.rotations.at(time).unwrap_or(Quat::IDENTITY);
                pose.add_rotation(slots.rotation, difference(at, time, additive), weight);
            }
        }
    }
}

fn difference(at: impl Fn(f32) -> Quat, time: f32, additive: bool) -> Quat {
    if additive {
        at(0.0).inverse() * at(time)
    } else {
        at(time)
    }
}

fn path_value<'a>(value: &'a dyn Reflect, path: &ParsedPath) -> Option<&'a dyn PartialReflect> {
    value.reflect_path(path).ok()
}

fn axis_index(axis: &str) -> Option<usize> {
    ["x", "y", "z"].iter().position(|name| *name == axis)
}

/// The object at a path, or one with the same name.
pub fn find_object(world: &World, root: Entity, path: &str) -> Option<Entity> {
    find_below(world, root, path).or_else(|| find_by_name(world, root, path))
}

/// The first object below `root` with the last name of the path. For clips of models whose
/// bones are the same, but not at the same place.
fn find_by_name(world: &World, root: Entity, path: &str) -> Option<Entity> {
    let name = path.rsplit('/').next().filter(|name| !name.is_empty())?;
    let mut open = vec![root];
    while let Some(entity) = open.pop() {
        if entity != root
            && world
                .get::<GameObject>(entity)
                .is_some_and(|object| object.name == name)
        {
            return Some(entity);
        }
        if let Some(children) = world.get::<Children>(entity) {
            open.extend(children.iter().rev());
        }
    }
    None
}

// Values of scripts, which are JSON: vectors are lists, colors have the names of the channels.

fn part_of(value: &Value, part: &str) -> Option<f32> {
    let found = match (value, axis_index(part)) {
        (Value::Bool(value), _) if part.is_empty() => return Some(f32::from(u8::from(*value))),
        (Value::Array(list), Some(axis)) => list.get(axis)?,
        (Value::Object(parts), _) => parts.get(part)?,
        (value, _) if part.is_empty() => value,
        _ => return None,
    };
    found.as_f64().map(|number| number as f32)
}

fn set_part(value: &mut Value, part: &str, number: f32) {
    let target = match (&mut *value, axis_index(part)) {
        (Value::Array(list), Some(axis)) => list.get_mut(axis),
        (Value::Object(parts), _) => parts.get_mut(part),
        _ => Some(value),
    };
    let Some(target) = target else {
        return;
    };
    *target = match target {
        Value::Bool(_) => json!(number >= 0.5),
        Value::Number(old) if part.is_empty() && !old.is_f64() => json!(number.round() as i64),
        _ => json!(number),
    };
}
