//! What animations need from a scene: the Animator component, and access to single values of
//! components by their path.

use std::collections::HashMap;

use bevy_ecs::{component::Component, entity::Entity, hierarchy::Children, world::World};
use bevy_reflect::{
    GetPath, PartialReflect, Reflect, ReflectRef, TypeInfo,
    enums::{DynamicEnum, DynamicVariant, VariantInfo},
    std_traits::ReflectDefault,
};
use engine_assets::animation::{OBJECT, SCRIPT_PREFIX};
use serde_json::Value;

use crate::{
    ComponentRegistry, GameObject, ObjectId, Scene,
    assets::{
        AvatarReference, ControllerReference, FontReference, ImageReference, InputActionsReference,
        MaterialReference, MeshReference, SpriteReference,
    },
    audio::AudioClipReference,
    ik::LayerMask,
    object::ObjectReference,
};

pub const ANIMATOR: &str = "engine.animator";

/// When the values of an Animator change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum AnimatorUpdateMode {
    /// In every frame.
    #[default]
    Normal,
    /// In every step of physics.
    Physics,
    /// In every frame, also while the time of the game stands still.
    UnscaledTime,
}

/// Plays the animations of a controller on this object and those below it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct Animator {
    /// Stops where it is while this is off.
    pub enabled: bool,
    pub controller: ControllerReference,
    /// The person that the bones below this object are. With it, animations of other persons
    /// can be played.
    pub avatar: AvatarReference,
    /// Lets animations move the object, or its Rigidbody.
    pub apply_root_motion: bool,
    pub speed: f32,
    pub update_mode: AnimatorUpdateMode,
}

impl Default for Animator {
    fn default() -> Self {
        Self {
            enabled: true,
            controller: ControllerReference::default(),
            avatar: AvatarReference::default(),
            apply_root_motion: false,
            speed: 1.0,
            update_mode: AnimatorUpdateMode::Normal,
        }
    }
}

/// What kind of value a field has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// Can have any value between two others.
    Number,
    Integer,
    Bool,
    /// The names of the choices. The value is the number of one.
    Choice(Vec<&'static str>),
    /// Not a number.
    Other(OtherKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherKind {
    Text,
    Sprite,
    Material,
    Mesh,
    Image,
    Font,
}

/// A value in a component that can change over time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimatedField {
    /// Such as `position.x` or `materials[0]`.
    pub path: String,
    pub kind: FieldKind,
}

/// The value of an [`AnimatedField`].
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    /// 0 and 1 for switches, and the number of the choice for enums.
    Number(f32),
    /// As in a scene file.
    Other(Value),
}

/// The values of a component that can be animated, in the order of its fields.
pub fn animated_fields(component: &dyn PartialReflect) -> Vec<AnimatedField> {
    let mut fields = Vec::new();
    collect(component, &mut String::new(), &mut fields);
    fields
}

fn kind_of(value: &dyn PartialReflect) -> Option<FieldKind> {
    let info = value.get_represented_type_info()?;
    macro_rules! find {
        ($($type:ty => $kind:expr),* $(,)?) => {$(
            if info.is::<$type>() {
                return Some($kind);
            }
        )*};
    }
    find! {
        f32 => FieldKind::Number, f64 => FieldKind::Number,
        i32 => FieldKind::Integer, u32 => FieldKind::Integer, u8 => FieldKind::Integer,
        i8 => FieldKind::Integer, i16 => FieldKind::Integer, u16 => FieldKind::Integer,
        bool => FieldKind::Bool,
        String => FieldKind::Other(OtherKind::Text),
        SpriteReference => FieldKind::Other(OtherKind::Sprite),
        MaterialReference => FieldKind::Other(OtherKind::Material),
        MeshReference => FieldKind::Other(OtherKind::Mesh),
        ImageReference => FieldKind::Other(OtherKind::Image),
        FontReference => FieldKind::Other(OtherKind::Font),
    }
    let TypeInfo::Enum(info) = info else {
        return None;
    };
    let is_simple = info.iter().all(|v| matches!(v, VariantInfo::Unit(_)));
    is_simple.then(|| FieldKind::Choice(info.iter().map(VariantInfo::name).collect()))
}

fn collect(value: &dyn PartialReflect, path: &mut String, fields: &mut Vec<AnimatedField>) {
    if let Some(kind) = kind_of(value) {
        let path = path.clone();
        fields.push(AnimatedField { path, kind });
        return;
    }
    let is_reference = value.get_represented_type_info().is_none_or(|info| {
        info.is::<ObjectReference>()
            || info.is::<InputActionsReference>()
            || info.is::<ControllerReference>()
            || info.is::<AvatarReference>()
            || info.is::<LayerMask>()
            || info.is::<AudioClipReference>()
    });
    if is_reference {
        return;
    }
    let length = path.len();
    match value.reflect_ref() {
        ReflectRef::Struct(value) => {
            for index in 0..value.field_len() {
                let (Some(name), Some(field)) = (value.name_at(index), value.field_at(index))
                else {
                    continue;
                };
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(name);
                collect(field, path, fields);
                path.truncate(length);
            }
        }
        // Lists have different lengths, so only the materials of objects are supported.
        ReflectRef::List(list) => {
            for (index, item) in list.iter().enumerate() {
                if item.try_downcast_ref::<MaterialReference>().is_some() {
                    path.push_str(&format!("[{index}]"));
                    collect(item, path, fields);
                    path.truncate(length);
                }
            }
        }
        _ => {}
    }
}

/// `None` if the value is not a number, a switch or a simple enum.
pub fn read_number(value: &dyn PartialReflect) -> Option<f32> {
    macro_rules! read {
        ($($type:ty)*) => {$(
            if let Some(value) = value.try_downcast_ref::<$type>() {
                return Some(*value as f32);
            }
        )*};
    }
    read!(f32 f64 i32 u32 u8 i8 i16 u16);
    if let Some(value) = value.try_downcast_ref::<bool>() {
        return Some(f32::from(u8::from(*value)));
    }
    match value.reflect_ref() {
        ReflectRef::Enum(value) => Some(value.variant_index() as f32),
        _ => None,
    }
}

/// Changes a value to the closest one that it can have. Returns whether it is different now.
pub fn write_number(target: &mut dyn PartialReflect, number: f32) -> bool {
    macro_rules! write_number {
        ($($type:ty: $value:expr),* $(,)?) => {$(
            if let Some(target) = target.try_downcast_mut::<$type>() {
                let value = $value as $type;
                return std::mem::replace(target, value) != value;
            }
        )*};
    }
    write_number! {
        f32: number, f64: number,
        i32: number.round(), u32: number.round(), u8: number.round(),
        i8: number.round(), i16: number.round(), u16: number.round(),
    }
    if let Some(target) = target.try_downcast_mut::<bool>() {
        let value = number >= 0.5;
        return std::mem::replace(target, value) != value;
    }
    let (Some(TypeInfo::Enum(info)), ReflectRef::Enum(current)) =
        (target.get_represented_type_info(), target.reflect_ref())
    else {
        return false;
    };
    let index = number.round().max(0.0) as usize;
    let current = current.variant_index();
    let Some(variant) = info.variant_at(index).filter(|_| index != current) else {
        return false;
    };
    let value = DynamicEnum::new(variant.name(), DynamicVariant::Unit);
    target.try_apply(&value).is_ok()
}

impl ComponentRegistry {
    pub fn read_value(&self, value: &dyn PartialReflect) -> Option<FieldValue> {
        match read_number(value) {
            Some(number) => Some(FieldValue::Number(number)),
            None => self.save(value).ok().map(FieldValue::Other),
        }
    }

    /// Reads a value from a file, for a field like `target`. Use `try_apply` to change the
    /// field to it.
    pub fn parse_value(
        &self,
        target: &dyn PartialReflect,
        value: &Value,
    ) -> Option<Box<dyn PartialReflect>> {
        self.parse_as(target.get_represented_type_info()?, value)
    }
}

/// The object below another one with a path of names, as in
/// [`Property::path`](engine_assets::animation::Property::path).
pub fn find_below(world: &World, root: Entity, path: &str) -> Option<Entity> {
    let mut current = root;
    // Names can contain `/`, so the longest one that fits counts.
    let mut rest = path;
    while !rest.is_empty() {
        let children = world.get::<Children>(current)?;
        let (child, length) = children
            .iter()
            .filter_map(|child| {
                let name = &world.get::<GameObject>(*child)?.name;
                let after = rest.strip_prefix(name.as_str())?;
                (after.is_empty() || after.starts_with('/')).then_some((child, name.len()))
            })
            // Of several with the same name, the first one.
            .rev()
            .max_by_key(|(_, length)| *length)?;
        current = *child;
        rest = rest[length..].strip_prefix('/').unwrap_or("");
    }
    Some(current)
}

/// The path from an object to one below it, for [`find_below`].
pub fn path_below(scene: &Scene, root: ObjectId, id: ObjectId) -> Option<String> {
    let mut names = Vec::new();
    let mut current = id;
    while current != root {
        names.push(scene.object(current)?.name.as_str());
        current = scene.parent(current)?;
    }
    names.reverse();
    Some(names.join("/"))
}

/// All values of some objects that can be animated.
#[derive(Clone, Debug, Default)]
pub struct Capture(HashMap<(ObjectId, String), Vec<(AnimatedField, FieldValue)>>);

/// A value that is different in two [`Capture`]s.
#[derive(Clone, Debug, PartialEq)]
pub struct CapturedChange {
    pub object: ObjectId,
    /// As in [`Property`](engine_assets::animation::Property).
    pub component: String,
    pub field: AnimatedField,
    pub old: FieldValue,
    pub new: FieldValue,
}

impl Capture {
    /// Reads the values of an object and everything below it.
    pub fn new(scene: &Scene, root: ObjectId) -> Self {
        let mut values = HashMap::new();
        for id in scene.descendants(Some(root)) {
            for (component, fields) in animated_values(scene, id) {
                values.insert((id, component), fields);
            }
        }
        Self(values)
    }

    /// What has changed since then. Components that were added or removed do not count.
    pub fn changes(&self, scene: &Scene) -> Vec<CapturedChange> {
        let mut objects: Vec<ObjectId> = self.0.keys().map(|(id, _)| *id).collect();
        objects.sort();
        objects.dedup();
        let mut changes = Vec::new();
        for object in objects {
            for (component, fields) in animated_values(scene, object) {
                let Some(old) = self.0.get(&(object, component.clone())) else {
                    continue;
                };
                for (field, new) in fields {
                    let old = old.iter().find(|(other, _)| *other == field);
                    if let Some((_, old)) = old
                        && *old != new
                    {
                        changes.push(CapturedChange {
                            object,
                            component: component.clone(),
                            field,
                            old: old.clone(),
                            new,
                        });
                    }
                }
            }
        }
        changes
    }
}

/// The values of an object that can be animated, for each of its components.
pub fn animated_values(
    scene: &Scene,
    id: ObjectId,
) -> Vec<(String, Vec<(AnimatedField, FieldValue)>)> {
    let Some(object) = scene.object(id) else {
        return Vec::new();
    };
    let active = AnimatedField {
        path: "active".to_owned(),
        kind: FieldKind::Bool,
    };
    let is_active = FieldValue::Number(f32::from(u8::from(object.active)));
    let mut result = vec![(OBJECT.to_owned(), vec![(active, is_active)])];
    for component in scene.components(id) {
        let Some(value) = scene.reflected(id, component) else {
            continue;
        };
        let fields = animated_fields(value.as_partial_reflect());
        let fields: Vec<_> = fields
            .into_iter()
            .filter_map(|field| {
                let value = value.reflect_path(field.path.as_str()).ok()?;
                let value = scene.registry().read_value(value)?;
                Some((field, value))
            })
            .collect();
        if !fields.is_empty() {
            result.push((component.to_owned(), fields));
        }
    }
    for script in scene.scripts(id) {
        let mut fields = Vec::new();
        for (name, value) in &script.values {
            script_values(name, value, &mut fields);
        }
        if !fields.is_empty() {
            result.push((format!("{SCRIPT_PREFIX}{}", script.class), fields));
        }
    }
    result
}

/// The parts of a field of a script that can be animated.
pub fn script_values(name: &str, value: &Value, fields: &mut Vec<(AnimatedField, FieldValue)>) {
    let mut add = |path: String, kind: FieldKind, value: FieldValue| {
        fields.push((AnimatedField { path, kind }, value));
    };
    let number = |value: &Value| Some(FieldValue::Number(value.as_f64()? as f32));
    match value {
        Value::Bool(value) => {
            let value = FieldValue::Number(f32::from(u8::from(*value)));
            add(name.to_owned(), FieldKind::Bool, value);
        }
        Value::Number(_) => {
            if let Some(value) = number(value) {
                add(name.to_owned(), FieldKind::Number, value);
            }
        }
        Value::Array(list) => {
            for (axis, value) in ["x", "y", "z"].iter().zip(list) {
                if let Some(value) = number(value) {
                    add(format!("{name}.{axis}"), FieldKind::Number, value);
                }
            }
        }
        Value::Object(parts) if parts.contains_key("sprite") => {
            let value = FieldValue::Other(value.clone());
            add(name.to_owned(), FieldKind::Other(OtherKind::Sprite), value);
        }
        Value::Object(parts) if parts.contains_key("r") => {
            for channel in ["r", "g", "b", "a"] {
                if let Some(value) = parts.get(channel).and_then(number) {
                    add(format!("{name}.{channel}"), FieldKind::Number, value);
                }
            }
        }
        _ => {}
    }
}

impl Scene {
    /// Changes one animated value. Fields of scripts are not supported. Returns whether it
    /// is different now.
    pub fn set_animated_value(
        &mut self,
        id: ObjectId,
        component: &str,
        path: &str,
        value: &FieldValue,
    ) -> bool {
        if component == OBJECT {
            let FieldValue::Number(number) = value else {
                return false;
            };
            let active = *number >= 0.5;
            let changes = self
                .object(id)
                .is_some_and(|object| object.active != active);
            if changes {
                self.set_active(id, active);
            }
            return changes;
        }
        let registry = self.registry().clone();
        let mut changed = false;
        self.edit_reflected(id, component, |component| {
            let Ok(target) = component.reflect_path_mut(path) else {
                return false;
            };
            changed = match value {
                FieldValue::Number(number) => write_number(target, *number),
                FieldValue::Other(json) => registry
                    .parse_value(target, json)
                    .is_some_and(|value| target.try_apply(&*value).is_ok()),
            };
            changed
        });
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::templates::ObjectTemplate;

    #[test]
    fn values_are_found_by_their_path() {
        let registry = Arc::new(ComponentRegistry::with_engine_components());
        let mut scene = Scene::new(registry.clone());
        let id = scene.create("Object", None);
        for component in [
            "engine.sprite_renderer",
            "engine.camera",
            "engine.mesh_renderer",
        ] {
            scene.add_component(id, component);
        }
        let find = |scene: &Scene, component: &str, path: &str| {
            let component = scene.reflected(id, component).unwrap();
            let fields = animated_fields(component.as_partial_reflect());
            fields.into_iter().find(|field| field.path == path)
        };
        let position = find(&scene, "engine.transform", "position.y").unwrap();
        assert_eq!(position.kind, FieldKind::Number);
        assert_eq!(
            find(&scene, "engine.sprite_renderer", "sprite")
                .unwrap()
                .kind,
            FieldKind::Other(OtherKind::Sprite)
        );
        assert!(find(&scene, "engine.sprite_renderer", "color.a").is_some());
        assert!(matches!(
            find(&scene, "engine.camera", "background_kind").map(|field| field.kind),
            None | Some(FieldKind::Choice(_))
        ));

        scene.edit_reflected(id, "engine.sprite_renderer", |component| {
            let flip = component.path_mut::<bool>("flip_x").unwrap();
            assert!(write_number(flip, 1.0));
            assert!(!write_number(flip, 0.7));
            let sprite = component.reflect_path_mut("sprite").unwrap();
            let value = json!({"texture": 9, "sprite": 3});
            let value = registry.parse_value(sprite, &value).unwrap();
            sprite.try_apply(&*value).unwrap();
            true
        });
        let sprite = scene.reflected(id, "engine.sprite_renderer").unwrap();
        let sprite = sprite.reflect_path("sprite").unwrap();
        assert_eq!(
            registry.read_value(sprite),
            Some(FieldValue::Other(json!({"texture": 9, "sprite": 3})))
        );
    }

    #[test]
    fn objects_are_found_by_their_path() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let root = ObjectTemplate::Empty.create(&mut scene, None);
        let mut create = |name: &str, parent| scene.create(name, Some(parent));
        let arm = create("Arm", root);
        let part = create("Arm/Part", root);
        let hand = create("Hand", part);
        create("Hand", part);
        let entity = scene.entity(root).unwrap();
        let find = |path: &str| {
            find_below(scene.world(), entity, path).and_then(|entity| scene.id_of(entity))
        };
        assert_eq!(find(""), Some(root));
        assert_eq!(find("Arm"), Some(arm));
        assert_eq!(find("Arm/Part/Hand"), Some(hand));
        assert_eq!(find("Leg"), None);
        assert_eq!(path_below(&scene, root, hand).unwrap(), "Arm/Part/Hand");
        assert_eq!(path_below(&scene, hand, root), None);
    }
}
