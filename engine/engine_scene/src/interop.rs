//! Component fields and functions as plain bytes, for code written in another
//! language.
//!
//! Numbers are stored as in memory, `bool` as one byte, and text as its length in
//! an `i32` followed by UTF-8. Enums are the number of the variant as an `i32`.

use bevy_ecs::{component::Mutable, entity::Entity, prelude::Component, world::World};
use bevy_reflect::{
    NamedField, PartialReflect, Reflect, ReflectMut, ReflectRef, TypeInfo, Typed,
    enums::{DynamicEnum, DynamicVariant, EnumInfo, VariantInfo},
};
use glam::{Quat, Vec2, Vec3};

use crate::{
    ObjectId, ObjectReference, RequiredComponent,
    assets::{
        ControllerReference, FontReference, ImageReference, InputActionsReference,
        MaterialReference, MeshReference, SpriteReference,
    },
    audio::AudioClipReference,
    components::Color,
    ik::LayerMask,
};

/// Types that can be passed to and from another language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    Bool,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Text,
    Vec2,
    Vec3,
    Color,
    Quat,
    /// The id of a game object as a `u64`, or 0.
    Object,
    /// The ids of the image and of the sprite in it, each as a `u64`.
    Sprite,
    /// The id of a font as a `u64`, or 0 for that of the engine.
    Font,
    /// The id of a file with input actions as a `u64`, or 0.
    InputActions,
    /// The ids of the model and of the mesh in it, each as a `u64`.
    Mesh,
    /// The ids of the file and of the material in it, each as a `u64`.
    Material,
    /// The id of an image as a `u64`, or 0.
    Image,
    /// The id of an animator controller as a `u64`, or 0.
    Controller,
    /// The id of a sound as a `u64`, or 0.
    AudioClip,
    /// A set of layers as an `i32`, one bit for each.
    LayerMask,
}

/// A value that can be passed to and from another language.
pub trait InteropValue: Sized {
    const TYPE: ValueType;

    fn write(&self, bytes: &mut Vec<u8>);

    /// Takes the value from the front of `bytes`. `None` if there are too few.
    fn read(bytes: &mut &[u8]) -> Option<Self>;
}

macro_rules! numbers {
    ($($type:ty: $value_type:ident),* $(,)?) => {$(
        impl InteropValue for $type {
            const TYPE: ValueType = ValueType::$value_type;

            fn write(&self, bytes: &mut Vec<u8>) {
                bytes.extend(self.to_ne_bytes());
            }

            fn read(bytes: &mut &[u8]) -> Option<Self> {
                let (value, rest) = bytes.split_first_chunk()?;
                *bytes = rest;
                Some(Self::from_ne_bytes(*value))
            }
        }
    )*};
}

numbers! {
    i8: I8, i16: I16, i32: I32, i64: I64,
    u8: U8, u16: U16, u32: U32, u64: U64,
    f32: F32, f64: F64,
}

impl InteropValue for bool {
    const TYPE: ValueType = ValueType::Bool;

    fn write(&self, bytes: &mut Vec<u8>) {
        bytes.push(u8::from(*self));
    }

    fn read(bytes: &mut &[u8]) -> Option<Self> {
        u8::read(bytes).map(|value| value != 0)
    }
}

impl InteropValue for String {
    const TYPE: ValueType = ValueType::Text;

    fn write(&self, bytes: &mut Vec<u8>) {
        // Text of this length does not fit in memory on the other side anyway.
        i32::try_from(self.len()).unwrap_or(0).write(bytes);
        bytes.extend(self.as_bytes());
    }

    fn read(bytes: &mut &[u8]) -> Option<Self> {
        let length = usize::try_from(i32::read(bytes)?).ok()?;
        let (text, rest) = bytes.split_at_checked(length)?;
        *bytes = rest;
        Some(String::from_utf8_lossy(text).into_owned())
    }
}

macro_rules! structs {
    ($($type:ident { $($field:ident),* }),* $(,)?) => {$(
        impl InteropValue for $type {
            const TYPE: ValueType = ValueType::$type;

            fn write(&self, bytes: &mut Vec<u8>) {
                $(self.$field.write(bytes);)*
            }

            fn read(bytes: &mut &[u8]) -> Option<Self> {
                Some(Self { $($field: f32::read(bytes)?),* })
            }
        }
    )*};
}

impl InteropValue for Quat {
    const TYPE: ValueType = ValueType::Quat;

    fn write(&self, bytes: &mut Vec<u8>) {
        self.to_array().iter().for_each(|value| value.write(bytes));
    }

    fn read(bytes: &mut &[u8]) -> Option<Self> {
        let mut next = || f32::read(bytes);
        Some(Self::from_xyzw(next()?, next()?, next()?, next()?))
    }
}

impl InteropValue for ObjectReference {
    const TYPE: ValueType = ValueType::Object;

    fn write(&self, bytes: &mut Vec<u8>) {
        self.get().map_or(0, ObjectId::raw).write(bytes);
    }

    fn read(bytes: &mut &[u8]) -> Option<Self> {
        let id = u64::read(bytes)?;
        Some(Self::new((id != 0).then_some(ObjectId(id))))
    }
}

/// References to something within an asset.
macro_rules! parts {
    ($($type:ident { $asset:ident, $part:ident }: $value_type:ident),* $(,)?) => {$(
        impl InteropValue for $type {
            const TYPE: ValueType = ValueType::$value_type;

            fn write(&self, bytes: &mut Vec<u8>) {
                self.$asset.write(bytes);
                u64::from(self.$part).write(bytes);
            }

            fn read(bytes: &mut &[u8]) -> Option<Self> {
                Some(Self {
                    $asset: u64::read(bytes)?,
                    $part: u32::try_from(u64::read(bytes)?).ok()?,
                })
            }
        }
    )*};
}

parts! {
    SpriteReference { texture, sprite }: Sprite,
    MeshReference { asset, mesh }: Mesh,
    MaterialReference { asset, material }: Material,
}

/// References to a whole asset.
macro_rules! assets {
    ($($type:ident: $value_type:ident),* $(,)?) => {$(
        impl InteropValue for $type {
            const TYPE: ValueType = ValueType::$value_type;

            fn write(&self, bytes: &mut Vec<u8>) {
                self.0.write(bytes);
            }

            fn read(bytes: &mut &[u8]) -> Option<Self> {
                u64::read(bytes).map(Self)
            }
        }
    )*};
}

assets! {
    FontReference: Font,
    InputActionsReference: InputActions,
    ImageReference: Image,
    ControllerReference: Controller,
    AudioClipReference: AudioClip,
}

impl InteropValue for LayerMask {
    const TYPE: ValueType = ValueType::LayerMask;

    fn write(&self, bytes: &mut Vec<u8>) {
        self.0.write(bytes);
    }

    fn read(bytes: &mut &[u8]) -> Option<Self> {
        i32::read(bytes).map(Self)
    }
}

structs! { Vec2 { x, y }, Vec3 { x, y, z }, Color { r, g, b, a } }

/// Calls a macro with every type that a field can have besides enums.
macro_rules! for_each_type {
    ($macro:ident) => {
        $macro!(
            bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 String Vec2 Vec3 Color ObjectReference
            SpriteReference FontReference InputActionsReference MeshReference MaterialReference
            ImageReference ControllerReference AudioClipReference LayerMask
        )
    };
}

/// The type of a component field.
#[derive(Clone, Copy, Debug)]
pub enum FieldType {
    Value(ValueType),
    /// Only enums whose variants have no fields.
    Enum(&'static EnumInfo),
}

/// A component field that other languages can use.
#[derive(Clone, Debug)]
pub struct ComponentField {
    pub name: &'static str,
    pub field_type: FieldType,
    /// For objects, the id of the component that they must have.
    pub requires: Option<&'static str>,
    /// Its position in the struct.
    index: usize,
}

/// The usable fields of a component. Others, such as lists, are left out.
pub(crate) fn fields_of<T: Typed>() -> Vec<ComponentField> {
    let TypeInfo::Struct(info) = T::type_info() else {
        return Vec::new();
    };
    info.iter()
        .enumerate()
        .filter_map(|(index, field)| {
            Some(ComponentField {
                name: field.name(),
                field_type: field_type(field)?,
                requires: field.get_attribute::<RequiredComponent>().map(|r| r.0),
                index,
            })
        })
        .collect()
}

fn field_type(field: &NamedField) -> Option<FieldType> {
    macro_rules! check {
        ($($type:ty)*) => {$(
            if field.is::<$type>() {
                return Some(FieldType::Value(<$type>::TYPE));
            }
        )*};
    }
    for_each_type!(check);
    match field.type_info()? {
        TypeInfo::Enum(info) if info.iter().all(|v| matches!(v, VariantInfo::Unit(_))) => {
            Some(FieldType::Enum(info))
        }
        _ => None,
    }
}

impl ComponentField {
    pub(crate) fn read(&self, component: &dyn PartialReflect, bytes: &mut Vec<u8>) -> Option<()> {
        let ReflectRef::Struct(component) = component.reflect_ref() else {
            return None;
        };
        let value = component.field_at(self.index)?;
        macro_rules! read {
            ($($type:ty)*) => {$(
                if let Some(value) = value.try_downcast_ref::<$type>() {
                    value.write(bytes);
                    return Some(());
                }
            )*};
        }
        for_each_type!(read);
        let ReflectRef::Enum(value) = value.reflect_ref() else {
            return None;
        };
        i32::try_from(value.variant_index()).ok()?.write(bytes);
        Some(())
    }

    pub(crate) fn write(&self, component: &mut dyn PartialReflect, mut bytes: &[u8]) -> Option<()> {
        let ReflectMut::Struct(component) = component.reflect_mut() else {
            return None;
        };
        let target = component.field_at_mut(self.index)?;
        macro_rules! write {
            ($($type:ty)*) => {$(
                if let Some(target) = target.try_downcast_mut::<$type>() {
                    *target = <$type>::read(&mut bytes)?;
                    return Some(());
                }
            )*};
        }
        for_each_type!(write);
        let FieldType::Enum(info) = self.field_type else {
            return None;
        };
        let index = usize::try_from(i32::read(&mut bytes)?).ok()?;
        let variant = info.variant_at(index)?;
        target
            .try_apply(&DynamicEnum::new(variant.name(), DynamicVariant::Unit))
            .ok()
    }
}

// Functions

type CallFn = dyn Fn(&mut World, Entity, &[u8], &mut Vec<u8>) -> Option<()> + Send + Sync;

/// A function of a component that other languages can call.
pub struct ComponentFunction {
    pub name: &'static str,
    pub parameters: Vec<(&'static str, ValueType)>,
    pub returns: Option<ValueType>,
    call: Box<CallFn>,
}

impl ComponentFunction {
    pub(crate) fn new<T, F, M>(name: &'static str, parameters: F::Names, function: F) -> Self
    where
        T: Component<Mutability = Mutable> + Reflect,
        F: ComponentMethod<T, M>,
    {
        Self {
            name,
            parameters: F::parameters(parameters),
            returns: F::RETURNS,
            call: Box::new(move |world, entity, arguments, result| {
                let mut component = world.get_mut::<T>(entity)?;
                function.call(&mut component, arguments, result)
            }),
        }
    }

    pub(crate) fn in_world<F, M>(name: &'static str, parameters: F::Names, function: F) -> Self
    where
        F: WorldFunction<M>,
    {
        Self {
            name,
            parameters: F::parameters(parameters),
            returns: F::RETURNS,
            call: Box::new(move |world, entity, arguments, result| {
                function.call(world, entity, arguments, result)
            }),
        }
    }

    /// Appends the returned value to `result`. `None` if the component does not
    /// exist or the arguments are wrong.
    pub(crate) fn call(
        &self,
        world: &mut World,
        entity: Entity,
        arguments: &[u8],
        result: &mut Vec<u8>,
    ) -> Option<()> {
        (self.call)(world, entity, arguments, result)
    }
}

/// What a component function may return.
pub trait InteropReturn {
    const RETURN_TYPE: Option<ValueType>;

    fn write_result(&self, bytes: &mut Vec<u8>);
}

impl InteropReturn for () {
    const RETURN_TYPE: Option<ValueType> = None;

    fn write_result(&self, _bytes: &mut Vec<u8>) {}
}

impl<T: InteropValue> InteropReturn for T {
    const RETURN_TYPE: Option<ValueType> = Some(T::TYPE);

    fn write_result(&self, bytes: &mut Vec<u8>) {
        self.write(bytes);
    }
}

/// A method of the component `T` with up to four parameters. `Marker` only tells
/// the implementations apart.
pub trait ComponentMethod<T, Marker>: Send + Sync + 'static {
    /// The names of the parameters.
    type Names;
    const RETURNS: Option<ValueType>;

    fn parameters(names: Self::Names) -> Vec<(&'static str, ValueType)>;

    fn call(&self, component: &mut T, arguments: &[u8], result: &mut Vec<u8>) -> Option<()>;
}

/// A function with the parameters `&mut World`, `Entity` and up to four more, for
/// components whose state is elsewhere in the world.
pub trait WorldFunction<Marker>: Send + Sync + 'static {
    /// The names of the parameters after the entity.
    type Names;
    const RETURNS: Option<ValueType>;

    fn parameters(names: Self::Names) -> Vec<(&'static str, ValueType)>;

    fn call(
        &self,
        world: &mut World,
        entity: Entity,
        arguments: &[u8],
        result: &mut Vec<u8>,
    ) -> Option<()>;
}

/// Marks methods with `&self`.
pub struct Shared;
/// Marks methods with `&mut self`.
pub struct Exclusive;

macro_rules! methods {
    ($count:literal: $($argument:ident $index:tt),*) => {
        methods!(@ Shared, (&T), $count: $($argument $index),*);
        methods!(@ Exclusive, (&mut T), $count: $($argument $index),*);
    };
    (@ $marker:ident, ($($receiver:tt)*), $count:literal: $($argument:ident $index:tt),*) => {
        impl<T, F, R, $($argument),*> ComponentMethod<T, ($marker, R, $($argument),*)> for F
        where
            F: Fn($($receiver)*, $($argument),*) -> R + Send + Sync + 'static,
            R: InteropReturn,
            $($argument: InteropValue),*
        {
            type Names = [&'static str; $count];
            const RETURNS: Option<ValueType> = R::RETURN_TYPE;

            fn parameters(names: Self::Names) -> Vec<(&'static str, ValueType)> {
                let types: [ValueType; $count] = [$($argument::TYPE),*];
                names.into_iter().zip(types).collect()
            }

            #[allow(non_snake_case, reason = "the names are also those of the types")]
            #[allow(unused_mut, unused_variables, reason = "not used without parameters")]
            fn call(&self, component: &mut T, arguments: &[u8], result: &mut Vec<u8>) -> Option<()> {
                let mut arguments = arguments;
                $(let $argument = $argument::read(&mut arguments)?;)*
                self(component, $($argument),*).write_result(result);
                Some(())
            }
        }
    };
}

macro_rules! world_functions {
    ($count:literal: $($argument:ident),*) => {
        impl<F, R, $($argument),*> WorldFunction<(R, $($argument),*)> for F
        where
            F: Fn(&mut World, Entity, $($argument),*) -> R + Send + Sync + 'static,
            R: InteropReturn,
            $($argument: InteropValue),*
        {
            type Names = [&'static str; $count];
            const RETURNS: Option<ValueType> = R::RETURN_TYPE;

            fn parameters(names: Self::Names) -> Vec<(&'static str, ValueType)> {
                let types: [ValueType; $count] = [$($argument::TYPE),*];
                names.into_iter().zip(types).collect()
            }

            #[allow(non_snake_case, reason = "the names are also those of the types")]
            #[allow(unused_mut, unused_variables, reason = "not used without parameters")]
            fn call(
                &self,
                world: &mut World,
                entity: Entity,
                arguments: &[u8],
                result: &mut Vec<u8>,
            ) -> Option<()> {
                let mut arguments = arguments;
                $(let $argument = $argument::read(&mut arguments)?;)*
                self(world, entity, $($argument),*).write_result(result);
                Some(())
            }
        }
    };
}

world_functions!(0:);
world_functions!(1: A);
world_functions!(2: A, B);
world_functions!(3: A, B, C);
world_functions!(4: A, B, C, D);

methods!(0:);
methods!(1: A 0);
methods!(2: A 0, B 1);
methods!(3: A 0, B 1, C 2);
methods!(4: A 0, B 1, C 2, D 3);

#[cfg(test)]
mod tests {
    use bevy_reflect::std_traits::ReflectDefault;

    use super::*;
    use crate::{ComponentRegistry, Scene, components::MeshRenderer, mesh::PrimitiveMesh};

    #[derive(Component, Reflect, Default)]
    #[reflect(Default)]
    struct Door {
        label: String,
        skipped: Vec<i32>,
        angle: f32,
    }

    impl Door {
        fn turn(&mut self, degrees: f32, times: i32) -> f32 {
            self.angle += degrees * times as f32;
            self.angle
        }

        fn describe(&self) -> String {
            format!("{} at {}", self.label, self.angle)
        }

        fn close(&mut self) {
            self.angle = 0.0;
        }
    }

    #[test]
    fn fields_and_functions_are_available_as_bytes() {
        let mut registry = ComponentRegistry::with_engine_components();
        registry
            .register::<Door>("test.door", "Door")
            .unwrap()
            .function("turn", ["degrees", "times"], Door::turn)
            .function("describe", [], Door::describe)
            .function("close", [], Door::close);
        let door = registry.index_of("test.door").unwrap();
        let renderer = registry.index_of("engine.mesh_renderer").unwrap();
        let info = registry.get("test.door").unwrap();
        let names: Vec<_> = info.fields().iter().map(|field| field.name).collect();
        assert_eq!(names, ["label", "angle"]);
        assert_eq!(info.functions()[0].returns, Some(ValueType::F32));
        assert_eq!(info.functions()[2].returns, None);

        let mut scene = Scene::new(registry.into());
        let id = scene.create("object", None);
        scene.add_component(id, "test.door");
        scene.add_component(id, "engine.mesh_renderer");

        let mut label = Vec::new();
        "Gate".to_owned().write(&mut label);
        assert!(scene.write_field(id, door, 0, &label));
        let mut result = Vec::new();
        assert!(scene.read_field(id, door, 0, &mut result));
        assert_eq!(String::read(&mut result.as_slice()).unwrap(), "Gate");

        let mut arguments = Vec::new();
        15_f32.write(&mut arguments);
        3_i32.write(&mut arguments);
        result.clear();
        assert!(scene.call_function(id, door, 0, &arguments, &mut result));
        assert_eq!(f32::read(&mut result.as_slice()), Some(45.0));
        result.clear();
        assert!(scene.call_function(id, door, 1, &[], &mut result));
        assert_eq!(String::read(&mut result.as_slice()).unwrap(), "Gate at 45");

        // Wrong input changes nothing.
        assert!(!scene.call_function(id, door, 0, &arguments[..6], &mut result));
        assert!(!scene.call_function(id, door, 9, &[], &mut result));
        assert!(!scene.write_field(id, renderer, 0, &99_i32.to_ne_bytes()));
        let sphere = MeshReference::from(PrimitiveMesh::Sphere);
        let mut bytes = Vec::new();
        sphere.write(&mut bytes);
        assert!(scene.write_field(id, renderer, 0, &bytes));
        let mesh = scene.component::<MeshRenderer>(id).unwrap().mesh;
        assert_eq!(mesh, sphere);
    }
}
