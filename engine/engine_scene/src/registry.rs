use std::{any::TypeId, collections::BTreeMap, marker::PhantomData};

use bevy_ecs::{
    change_detection::DetectChangesMut,
    component::{Component, Mutable},
    entity::Entity,
    world::World,
};
use bevy_reflect::{
    FromReflect, GetTypeRegistration, PartialReflect, Reflect, TypeInfo, TypeRegistry, Typed,
    serde::{TypedReflectDeserializer, TypedReflectSerializer},
};
use serde::de::DeserializeSeed;
use serde_json::Value;

use crate::{
    animation::{ANIMATOR, Animator},
    audio::{AUDIO_LISTENER, AUDIO_SOURCE, AudioListener, AudioSource},
    components::{
        Camera, DirectionalLight, MeshRenderer, PointLight, SkinnedMeshRenderer, Sky, SpotLight,
        Transform,
    },
    ik::{CHAIN_IK, ChainIK, FOOT_IK, FootIK, LOOK_AT_IK, LookAtIK, TWO_BONE_IK, TwoBoneIK},
    input::{EVENT_SYSTEM, EventSystem, PLAYER_INPUT, PlayerInput},
    interop::{ComponentField, ComponentFunction, ComponentMethod, WorldFunction, fields_of},
    object::{ObjectId, has_references, map_references},
    physics::{
        BoxCollider, CapsuleCollider, FixedJoint, HingeJoint, MeshCollider, RIGIDBODY, Rigidbody,
        SphereCollider, SpringJoint,
    },
    physics_2d::{
        BoxCollider2D, COLLIDERS_2D, CapsuleCollider2D, CircleCollider2D, RIGIDBODY_2D, Rigidbody2D,
    },
    sprites::SpriteRenderer,
    ui::{
        AspectRatioFitter, BUTTON, Button, CANVAS, Canvas, CanvasScaler, ContentSizeFitter,
        DROPDOWN, Dropdown, GridLayoutGroup, HorizontalLayoutGroup, INPUT_FIELD, Image, InputField,
        LayoutElement, Mask, Outline, RECT_TRANSFORM, RectMask2D, RectTransform, SCROLL_RECT,
        SCROLLBAR, SLIDER, SafeArea, ScrollRect, Scrollbar, Shadow, Slider, TEXT, TOGGLE, Text,
        Toggle, VerticalLayoutGroup,
    },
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

/// Reads the data of a component.
type ParseFn = fn(&Value, &TypeRegistry) -> Result<Box<dyn Reflect>, String>;

/// Gives access to a type of component without knowing the type.
pub struct ComponentInfo {
    id: &'static str,
    name: String,
    insert_default: fn(&mut World, Entity),
    remove: fn(&mut World, Entity),
    get: fn(&World, Entity) -> Option<&dyn Reflect>,
    edit: fn(&mut World, Entity, &mut EditFn<'_>) -> bool,
    load: fn(&mut World, Entity, &Value, &TypeRegistry) -> Result<(), String>,
    parse: ParseFn,
    default: fn() -> Box<dyn PartialReflect>,
    type_name: &'static str,
    type_id: TypeId,
    fields: Vec<ComponentField>,
    functions: Vec<ComponentFunction>,
    group: Option<&'static str>,
    requires: Vec<&'static str>,
    has_references: bool,
}

impl ComponentInfo {
    /// `id` is written to scene files, so it must be unique and stable; plugins
    /// should add a prefix, e.g. `"my_plugin.health"`. `name` is shown to the user.
    pub fn new<T: SceneComponent>(id: &'static str, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            type_name: T::type_info().type_path_table().ident().unwrap_or(id),
            type_id: TypeId::of::<T>(),
            fields: fields_of::<T>(),
            functions: Vec::new(),
            group: None,
            requires: Vec::new(),
            has_references: has_references(T::type_info()),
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
                let component = parse::<T>(value, types)?;
                if let Ok(mut entity) = world.get_entity_mut(entity) {
                    entity.insert(component);
                }
                Ok(())
            },
            parse: |value, types| Ok(Box::new(parse::<T>(value, types)?)),
            default: || Box::new(T::default()),
        }
    }

    /// The values of a new component.
    pub(crate) fn default_value(&self) -> Box<dyn PartialReflect> {
        (self.default)()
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

    /// The class that scripts can use for all components of the group.
    pub fn group(&self) -> Option<&'static str> {
        self.group
    }

    /// Ids of components that are added together with this one.
    pub fn requires(&self) -> &[&'static str] {
        &self.requires
    }

    /// Whether the component can refer to game objects.
    pub(crate) fn has_references(&self) -> bool {
        self.has_references
    }

    pub(crate) fn insert_default(&self, world: &mut World, entity: Entity) {
        (self.insert_default)(world, entity);
    }

    pub(crate) fn remove(&self, world: &mut World, entity: Entity) {
        (self.remove)(world, entity);
    }

    pub fn get<'w>(&self, world: &'w World, entity: Entity) -> Option<&'w dyn Reflect> {
        (self.get)(world, entity)
    }

    /// `edit` returns whether it changed the component. So does this function.
    pub fn edit(
        &self,
        world: &mut World,
        entity: Entity,
        edit: &mut dyn FnMut(&mut dyn Reflect) -> bool,
    ) -> bool {
        (self.edit)(world, entity, edit)
    }
}

fn parse<T: SceneComponent>(value: &Value, types: &TypeRegistry) -> Result<T, String> {
    let registration = T::get_type_registration();
    let data = TypedReflectDeserializer::new(&registration, types)
        .deserialize(value)
        .map_err(|error| error.to_string())?;
    T::from_reflect(data.as_ref()).ok_or_else(|| "the values do not fit the component".to_owned())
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

impl<T> ComponentBuilder<'_, T> {
    /// Like [`function`](Self::function), for a function that works on the world.
    /// It is only called for objects with the component.
    pub fn world_function<F, M>(self, name: &'static str, parameters: F::Names, function: F) -> Self
    where
        F: WorldFunction<M>,
    {
        self.info
            .functions
            .push(ComponentFunction::in_world::<F, M>(
                name, parameters, function,
            ));
        self
    }

    /// `name` is a class in `physics.cs`, `physics_2d.cs` or `ui.cs` that is the base of several components.
    fn group(self, name: &'static str) -> Self {
        self.info.group = Some(name);
        self
    }

    /// Adding this component also adds the one with this id.
    pub fn requires(self, id: &'static str) -> Self {
        self.info.requires.push(id);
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
        fn add<'a, T: SceneComponent>(
            registry: &'a mut ComponentRegistry,
            id: &'static str,
            name: &str,
        ) -> Option<ComponentBuilder<'a, T>> {
            let builder = registry.register::<T>(id, name);
            debug_assert!(builder.is_some(), "duplicate component id");
            builder
        }
        fn add_ui(registry: &mut ComponentRegistry) {
            add::<RectTransform>(registry, RECT_TRANSFORM, "Rect Transform");
            macro_rules! add_elements {
                ($($type:ty, $id:expr, $name:literal;)*) => {$(
                    add::<$type>(registry, $id, $name)
                        .map(|builder| builder.requires(RECT_TRANSFORM));
                )*};
            }
            add::<Canvas>(registry, CANVAS, "Canvas")
                .map(|builder| builder.requires(RECT_TRANSFORM));
            add_elements! {
                CanvasScaler, "engine.canvas_scaler", "Canvas Scaler";
                Image, "engine.image", "Image";
                Text, TEXT, "Text";
                RectMask2D, "engine.rect_mask_2d", "Rect Mask 2D";
                HorizontalLayoutGroup, "engine.horizontal_layout_group", "Horizontal Layout Group";
                VerticalLayoutGroup, "engine.vertical_layout_group", "Vertical Layout Group";
                GridLayoutGroup, "engine.grid_layout_group", "Grid Layout Group";
                LayoutElement, "engine.layout_element", "Layout Element";
                ContentSizeFitter, "engine.content_size_fitter", "Content Size Fitter";
                AspectRatioFitter, "engine.aspect_ratio_fitter", "Aspect Ratio Fitter";
                SafeArea, "engine.safe_area", "Safe Area";
                Mask, "engine.mask", "Mask";
                ScrollRect, SCROLL_RECT, "Scroll Rect";
                Shadow, "engine.shadow", "Shadow";
                Outline, "engine.outline", "Outline";
            }
        }
        fn add_selectable<T: SceneComponent>(
            registry: &mut ComponentRegistry,
            id: &'static str,
            name: &str,
        ) {
            add::<T>(registry, id, name)
                .map(|builder| builder.group("Selectable").requires(RECT_TRANSFORM));
        }
        fn add_collider<T: SceneComponent>(
            registry: &mut ComponentRegistry,
            id: &'static str,
            name: &str,
        ) {
            add::<T>(registry, id, name).map(|builder| builder.group("Collider"));
        }
        fn add_physics_2d(registry: &mut ComponentRegistry) {
            fn add_collider<T: SceneComponent>(
                registry: &mut ComponentRegistry,
                id: &'static str,
                name: &str,
            ) {
                add::<T>(registry, id, name).map(|builder| builder.group("Collider2D"));
            }
            add::<Rigidbody2D>(registry, RIGIDBODY_2D, "Rigidbody 2D");
            let [rectangle, circle, capsule] = COLLIDERS_2D;
            add_collider::<BoxCollider2D>(registry, rectangle, "Box Collider 2D");
            add_collider::<CircleCollider2D>(registry, circle, "Circle Collider 2D");
            add_collider::<CapsuleCollider2D>(registry, capsule, "Capsule Collider 2D");
        }
        fn add_joint<T: SceneComponent>(
            registry: &mut ComponentRegistry,
            id: &'static str,
            name: &str,
        ) {
            add::<T>(registry, id, name).map(|builder| builder.group("Joint").requires(RIGIDBODY));
        }
        let mut registry = Self::default();
        add::<Transform>(&mut registry, "engine.transform", "Transform");
        add::<MeshRenderer>(&mut registry, "engine.mesh_renderer", "Mesh Renderer")
            .map(|builder| builder.group("Renderer"));
        add::<SkinnedMeshRenderer>(
            &mut registry,
            "engine.skinned_mesh_renderer",
            "Skinned Mesh Renderer",
        )
        .map(|builder| builder.group("Renderer"));
        add::<Camera>(&mut registry, "engine.camera", "Camera");
        add::<DirectionalLight>(
            &mut registry,
            "engine.directional_light",
            "Directional Light",
        )
        .map(|builder| builder.group("Light"));
        add::<PointLight>(&mut registry, "engine.point_light", "Point Light")
            .map(|builder| builder.group("Light"));
        add::<SpotLight>(&mut registry, "engine.spot_light", "Spot Light")
            .map(|builder| builder.group("Light"));
        add::<Sky>(&mut registry, "engine.sky", "Sky");
        add::<SpriteRenderer>(&mut registry, "engine.sprite_renderer", "Sprite Renderer");
        add::<Animator>(&mut registry, ANIMATOR, "Animator");
        add::<TwoBoneIK>(&mut registry, TWO_BONE_IK, "Two Bone IK");
        add::<LookAtIK>(&mut registry, LOOK_AT_IK, "Look At IK");
        add::<ChainIK>(&mut registry, CHAIN_IK, "Chain IK");
        add::<FootIK>(&mut registry, FOOT_IK, "Foot IK");
        add::<AudioSource>(&mut registry, AUDIO_SOURCE, "Audio Source");
        add::<AudioListener>(&mut registry, AUDIO_LISTENER, "Audio Listener");
        add_ui(&mut registry);
        add_selectable::<Button>(&mut registry, BUTTON, "Button");
        add_selectable::<Slider>(&mut registry, SLIDER, "Slider");
        add_selectable::<Toggle>(&mut registry, TOGGLE, "Toggle");
        add_selectable::<Scrollbar>(&mut registry, SCROLLBAR, "Scrollbar");
        add_selectable::<InputField>(&mut registry, INPUT_FIELD, "Input Field");
        add_selectable::<Dropdown>(&mut registry, DROPDOWN, "Dropdown");
        add::<EventSystem>(&mut registry, EVENT_SYSTEM, "Event System");
        add::<PlayerInput>(&mut registry, PLAYER_INPUT, "Player Input");
        add::<Rigidbody>(&mut registry, RIGIDBODY, "Rigidbody");
        add_collider::<BoxCollider>(&mut registry, "engine.box_collider", "Box Collider");
        add_collider::<SphereCollider>(&mut registry, "engine.sphere_collider", "Sphere Collider");
        add_collider::<CapsuleCollider>(
            &mut registry,
            "engine.capsule_collider",
            "Capsule Collider",
        );
        add_collider::<MeshCollider>(&mut registry, "engine.mesh_collider", "Mesh Collider");
        add_joint::<FixedJoint>(&mut registry, "engine.fixed_joint", "Fixed Joint");
        add_joint::<HingeJoint>(&mut registry, "engine.hinge_joint", "Hinge Joint");
        add_joint::<SpringJoint>(&mut registry, "engine.spring_joint", "Spring Joint");
        add_physics_2d(&mut registry);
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

    /// Adds to a component that is already registered.
    pub fn extend<T: SceneComponent>(&mut self, id: &str) -> Option<ComponentBuilder<'_, T>> {
        let info = self.components.get_mut(*self.by_id.get(id)?)?;
        debug_assert!(info.type_id == TypeId::of::<T>(), "wrong type for `{id}`");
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

    /// Reads a value of a type that some component contains.
    pub(crate) fn parse_as(
        &self,
        info: &TypeInfo,
        value: &Value,
    ) -> Option<Box<dyn PartialReflect>> {
        let registration = self.types.get(info.type_id())?;
        TypedReflectDeserializer::new(registration, &self.types)
            .deserialize(value)
            .ok()
    }

    /// The data of a component as [`save`](Self::save) would write it, with all fields, and
    /// with other objects that it refers to. Data that cannot be read stays as it is.
    pub(crate) fn normalize(
        &self,
        component: &str,
        value: &mut Value,
        map: &dyn Fn(ObjectId) -> Option<ObjectId>,
    ) {
        if let Some(info) = self.get(component)
            && let Ok(mut parsed) = (info.parse)(value, &self.types)
        {
            map_references(parsed.as_partial_reflect_mut(), map);
            if let Ok(saved) = self.save(parsed.as_partial_reflect()) {
                *value = saved;
            }
        }
    }

    /// Whether components of this kind can refer to objects.
    pub(crate) fn can_refer(&self, component: &str) -> bool {
        self.get(component)
            .is_some_and(ComponentInfo::has_references)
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
