use bevy_ecs::{component::Component, entity::Entity, hierarchy::ChildOf, world::World};
use std::collections::HashMap;

use bevy_reflect::{
    PartialReflect, Reflect, ReflectMut, TypeInfo, enums::VariantInfo, std_traits::ReflectDefault,
};
use serde::{Deserialize, Serialize};

/// Identifies a game object within its scene. Unlike an `Entity` it stays the
/// same when the scene is saved, loaded or restored by undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub(crate) u64);

impl ObjectId {
    /// For ids that were stored outside of the scene.
    pub fn from_raw(id: u64) -> Self {
        Self(id)
    }

    pub fn raw(self) -> u64 {
        self.0
    }
}

/// Marks an entity as a game object. Only [`Scene`](crate::Scene) creates it.
#[derive(Component, Clone, Debug)]
pub struct GameObject {
    pub(crate) id: ObjectId,
    pub name: String,
    /// Inactive objects and everything below them are not drawn.
    pub active: bool,
    /// From 0 to 31. Decides which objects collide with each other.
    pub layer: u8,
}

/// The highest layer that an object can have.
pub const MAX_LAYER: u8 = 31;

/// A field of a component that refers to a game object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub struct ObjectReference(u64);

impl ObjectReference {
    pub fn new(id: Option<ObjectId>) -> Self {
        Self(id.map_or(0, ObjectId::raw))
    }

    /// The object may not exist any more.
    pub fn get(self) -> Option<ObjectId> {
        (self.0 != 0).then_some(ObjectId(self.0))
    }
}

/// Attribute of [`ObjectReference`] fields: the id of the component that the
/// object must have.
#[derive(Clone, Copy, Debug, Reflect)]
pub struct RequiredComponent(pub &'static str);

/// Whether values of a type can contain an [`ObjectReference`].
pub(crate) fn has_references(info: &TypeInfo) -> bool {
    let is_reference = |info: Option<&'static TypeInfo>| info.is_some_and(has_references);
    if info.is::<ObjectReference>() {
        return true;
    }
    match info {
        TypeInfo::Struct(info) => info.iter().any(|field| is_reference(field.type_info())),
        TypeInfo::TupleStruct(info) => info.iter().any(|field| is_reference(field.type_info())),
        TypeInfo::List(info) => is_reference(info.item_info()),
        TypeInfo::Enum(info) => info.iter().any(|variant| match variant {
            VariantInfo::Struct(info) => info.iter().any(|field| is_reference(field.type_info())),
            VariantInfo::Tuple(info) => info.iter().any(|field| is_reference(field.type_info())),
            VariantInfo::Unit(_) => false,
        }),
        _ => false,
    }
}

/// Makes references to copied objects refer to the copies. Returns whether there were any.
pub(crate) fn replace_references(
    value: &mut dyn PartialReflect,
    new_ids: &HashMap<ObjectId, ObjectId>,
) -> bool {
    map_references(value, &|id| Some(new_ids.get(&id).copied().unwrap_or(id)))
}

/// Replaces all objects that are referred to. `None` stands for no object. Returns whether
/// that changed anything.
pub(crate) fn map_references(
    value: &mut dyn PartialReflect,
    map: &dyn Fn(ObjectId) -> Option<ObjectId>,
) -> bool {
    if let Some(reference) = value.try_downcast_mut::<ObjectReference>() {
        let new = ObjectReference::new(reference.get().and_then(map));
        return std::mem::replace(reference, new) != new;
    }
    let mut changed = false;
    let mut replace = |value: Option<&mut dyn PartialReflect>| {
        changed |= value.is_some_and(|value| map_references(value, map));
    };
    match value.reflect_mut() {
        ReflectMut::Struct(value) => {
            (0..value.field_len()).for_each(|index| replace(value.field_at_mut(index)));
        }
        ReflectMut::TupleStruct(value) => {
            (0..value.field_len()).for_each(|index| replace(value.field_mut(index)));
        }
        ReflectMut::List(value) => {
            (0..value.len()).for_each(|index| replace(value.get_mut(index)));
        }
        ReflectMut::Enum(value) => {
            (0..value.field_len()).for_each(|index| replace(value.field_at_mut(index)));
        }
        _ => {}
    }
    changed
}

impl GameObject {
    pub fn id(&self) -> ObjectId {
        self.id
    }
}

/// Whether an object and all its parents are active.
pub fn is_active(world: &World, entity: Entity) -> bool {
    let mut current = Some(entity);
    while let Some(entity) = current {
        if !world.get::<GameObject>(entity).is_some_and(|o| o.active) {
            return false;
        }
        current = world.get::<ChildOf>(entity).map(ChildOf::parent);
    }
    true
}
