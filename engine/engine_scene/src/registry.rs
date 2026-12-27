use std::{collections::BTreeMap, marker::PhantomData};

use bevy_ecs::{
    change_detection::DetectChangesMut,
    component::{Component, Mutable},
    entity::Entity,
    world::World,
};
use bevy_reflect::{
    FromReflect, GetTypeRegistration, PartialReflect, Reflect, TypeRegistry, Typed,
    serde::{TypedReflectDeserializer, TypedReflectSerializer},
};
use serde::de::DeserializeSeed;
use serde_json::Value;

use crate::{
    components::{Camera, DirectionalLight, MeshRenderer, Transform},
    interop::{ComponentField, ComponentFunction, ComponentMethod, fields_of},
};

/// Requirements for a component that can be saved and shown in the Inspector.
///
/// Derive `Component` and `Reflect`, implement `Default` and add
/// `#[reflect(Default)]`. Fields that are missing in a scene file then get their
/// default value.
pub trait SceneComponent:
    Component<Mutability = Mutable> + Reflect + FromReflect + GetTypeRegistration + Typed + Default
{
}

impl<T> SceneComponent for T where
    T: Component<Mutability = Mutable>
        + Reflect
        + FromReflect
        + GetTypeRegistration
        + Typed
        + Default
{
}

/// Changes a component and returns whether it is different now.
type EditFn<'a> = dyn FnMut(&mut dyn Reflect) -> bool + 'a;

/// Gives access to a type of component without knowing the type.
pub struct ComponentInfo {
    id: &'static str,
    name: String,
    insert_default: fn(&mut World, Entity),
    remove: fn(&mut World, Entity),
    get: fn(&World, Entity) -> Option<&dyn Reflect>,
    edit: fn(&mut World, Entity, &mut EditFn<'_>) -> bool,
    load: fn(&mut World, Entity, &Value, &TypeRegistry) -> Result<(), String>,
    type_name: &'static str,
    fields: Vec<ComponentField>,
    functions: Vec<ComponentFunction>,
}

impl ComponentInfo {
    /// `id` is written to scene files, so it must be unique and stable; plugins
    /// should add a prefix, e.g. `"my_plugin.health"`. `name` is shown to the user.
    pub fn new<T: SceneComponent>(id: &'static str, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            type_name: T::type_info().type_path_table().ident().unwrap_or(id),
            fields: fields_of::<T>(),
            functions: Vec::new(),
            insert_default: |world, entity| {
                if let Ok(mut entity) = world.get_entity_mut(entity) {
                    entity.insert(T::default());
                }
            },
            remove: |world, entity| {
                if let Ok(mut entity) = world.get_entity_mut(entity) {
                    entity.remove::<T>();
                }
            },
            get: |world, entity| world.get::<T>(entity).map(|c| c as &dyn Reflect),
            edit: |world, entity, edit| {
                let Some(mut component) = world.get_mut::<T>(entity) else {
                    return false;
                };
                // Mark the component as changed only if it was.
                let changed = edit(component.bypass_change_detection());
                if changed {
                    component.set_changed();
                }
                changed
            },
            load: |world, entity, value, types| {
                let registration = T::get_type_registration();
                let data = TypedReflectDeserializer::new(&registration, types)
                    .deserialize(value)
                    .map_err(|error| error.to_string())?;
                let component = T::from_reflect(data.as_ref())
                    .ok_or_else(|| "the values do not fit the component".to_owned())?;
                if let Ok(mut entity) = world.get_entity_mut(entity) {
                    entity.insert(component);
                }
                Ok(())
            },
        }
    }

    pub fn id(&self) -> &'static str {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name of the struct.
    pub fn type_name(&self) -> &'static str {
        self.type_name
    }

    /// The fields that scripts can use.
    pub fn fields(&self) -> &[ComponentField] {
        &self.fields
    }

    /// The functions that scripts can call.
    pub fn functions(&self) -> &[ComponentFunction] {
        &self.functions
    }

    pub(crate) fn insert_default(&self, world: &mut World, entity: Entity) {
        (self.insert_default)(world, entity);
    }

    pub(crate) fn remove(&self, world: &mut World, entity: Entity) {
        (self.remove)(world, entity);
    }

    pub(crate) fn get<'w>(&self, world: &'w World, entity: Entity) -> Option<&'w dyn Reflect> {
        (self.get)(world, entity)
    }

    /// `edit` returns whether it changed the component. So does this function.
    pub(crate) fn edit(
        &self,
        world: &mut World,
        entity: Entity,
        edit: &mut dyn FnMut(&mut dyn Reflect) -> bool,
    ) -> bool {
        (self.edit)(world, entity, edit)
    }
}

/// Adds to a component that was just registered.
pub struct ComponentBuilder<'a, T> {
    info: &'a mut ComponentInfo,
    component: PhantomData<T>,
}

impl<T: SceneComponent> ComponentBuilder<'_, T> {
    /// Lets scripts call a method of the component. `name` is in `snake_case`, and
    /// `parameters` are the names of the parameters after `self`.
    ///
    /// Up to four parameters are supported. Their types and that of the result have
    /// to implement [`InteropValue`](crate::interop::InteropValue).
    pub fn function<F, M>(self, name: &'static str, parameters: F::Names, function: F) -> Self
    where
        F: ComponentMethod<T, M>,
    {
        self.info.functions.push(ComponentFunction::new::<T, F, M>(
            name, parameters, function,
        ));
        self
    }
}

/// The types of components that scenes can contain, in registration order.
#[derive(Default)]
pub struct ComponentRegistry {
    components: Vec<ComponentInfo>,
    by_id: BTreeMap<&'static str, usize>,
    types: TypeRegistry,
}

impl ComponentRegistry {
    pub fn with_engine_components() -> Self {
        fn add<T: SceneComponent>(registry: &mut ComponentRegistry, id: &'static str, name: &str) {
            let added = registry.register::<T>(id, name).is_some();
            debug_assert!(added, "duplicate component id");
        }
        let mut registry = Self::default();
        add::<Transform>(&mut registry, "engine.transform", "Transform");
        add::<MeshRenderer>(&mut registry, "engine.mesh_renderer", "Mesh Renderer");
        add::<Camera>(&mut registry, "engine.camera", "Camera");
        add::<DirectionalLight>(
            &mut registry,
            "engine.directional_light",
            "Directional Light",
        );
        registry
    }

    /// Returns `None` and changes nothing if the id is already in use.
    #[must_use]
    pub fn register<T: SceneComponent>(
        &mut self,
        id: &'static str,
        name: &str,
    ) -> Option<ComponentBuilder<'_, T>> {
        if self.by_id.contains_key(id) {
            return None;
        }
        self.types.register::<T>();
        self.by_id.insert(id, self.components.len());
        self.components.push(ComponentInfo::new::<T>(id, name));
        let info = self.components.last_mut()?;
        Some(ComponentBuilder {
            info,
            component: PhantomData,
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = &ComponentInfo> {
        self.components.iter()
    }

    pub fn get(&self, id: &str) -> Option<&ComponentInfo> {
        self.by_id.get(id).map(|index| &self.components[*index])
    }

    /// The position in [`iter`](Self::iter), which does not change.
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    pub fn at(&self, index: usize) -> Option<&ComponentInfo> {
        self.components.get(index)
    }

    pub(crate) fn save(&self, component: &dyn PartialReflect) -> Result<Value, serde_json::Error> {
        // Through text, because converting f32 directly turns 0.1 into
        // 0.10000000149011612.
        let text = serde_json::to_string(&TypedReflectSerializer::new(component, &self.types))?;
        serde_json::from_str(&text)
    }

    pub(crate) fn load(
        &self,
        info: &ComponentInfo,
        world: &mut World,
        entity: Entity,
        value: &Value,
    ) -> Result<(), String> {
        (info.load)(world, entity, value, &self.types)
    }
}
