//! The functions of the engine that C# calls.
//!
//! They work on the scene that was passed to [`enter`], and only on its thread.
//! Everywhere else they do nothing and report that the object does not exist.
//!
//! Results of unknown length, such as text, are kept until C# fetches them with
//! `copy_result`; the function itself returns the length, or -1.

use std::{
    cell::{Cell, RefCell},
    ptr, slice,
};

use engine_project::sections::InputAxis;
use engine_scene::{
    ObjectId, Scene,
    components::{Time, Transform},
    glam::{Mat4, Quat, Vec3},
    mesh::PrimitiveMesh,
    templates::ObjectTemplate,
};
use serde_json::{Map, Value};

use crate::input::{KeySet, axis_value};

thread_local! {
    static SCENE: Cell<*mut Scene> = const { Cell::new(ptr::null_mut()) };
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static RETURNED_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static INPUT: RefCell<(Vec<InputAxis>, KeySet)> = RefCell::default();
}

/// Lets C# use the scene while `run` calls it.
pub fn enter<R>(scene: &mut Scene, run: impl FnOnce() -> R) -> R {
    /// Also resets the pointer if `run` panics.
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            SCENE.set(ptr::null_mut());
        }
    }
    let _leave = Leave;
    SCENE.set(ptr::from_mut(scene));
    run()
}

/// Sets what `Input.GetAxis` uses.
pub fn set_input(axes: &[InputAxis], held: KeySet) {
    INPUT.with_borrow_mut(|input| {
        if input.0 != axes {
            input.0 = axes.to_vec();
        }
        input.1 = held;
    });
}

/// The text that C# returned last.
pub fn take_text() -> String {
    RETURNED_TEXT.take()
}

fn with_scene<R>(otherwise: R, run: impl FnOnce(&mut Scene) -> R) -> R {
    let scene = SCENE.get();
    if scene.is_null() {
        return otherwise;
    }
    // SAFETY: `enter` holds the only reference to the scene and does not use it
    // while C# runs. The functions below do not call C#, so there is never a second
    // reference.
    run(unsafe { &mut *scene })
}

/// # Safety
/// `text` must point to `length` bytes, unless `length` is zero.
unsafe fn bytes<'a>(text: *const u8, length: i32) -> &'a [u8] {
    match usize::try_from(length) {
        // SAFETY: guaranteed by the caller.
        Ok(length) if length > 0 => unsafe { slice::from_raw_parts(text, length) },
        _ => &[],
    }
}

/// # Safety
/// As for [`bytes`].
unsafe fn text(text: *const u8, length: i32) -> String {
    // SAFETY: guaranteed by the caller.
    String::from_utf8_lossy(unsafe { bytes(text, length) }).into_owned()
}

fn length(length: usize) -> i32 {
    i32::try_from(length).unwrap_or(i32::MAX)
}

/// Keeps bytes for `copy_result` and returns how many there are.
fn keep(result: Vec<u8>) -> i32 {
    let length = length(result.len());
    RESULT.set(result);
    length
}

fn keep_ids(ids: impl IntoIterator<Item = ObjectId>) -> i32 {
    let bytes: Vec<u8> = ids
        .into_iter()
        .flat_map(|id| id.raw().to_ne_bytes())
        .collect();
    let count = bytes.len() / size_of::<u64>();
    RESULT.set(bytes);
    length(count)
}

/// 0 stands for no object.
fn optional(id: u64) -> Option<ObjectId> {
    (id != 0).then(|| ObjectId::from_raw(id))
}

fn index(index: i32) -> usize {
    // Too large for any list.
    usize::try_from(index).unwrap_or(usize::MAX)
}

/// Declares the functions and the table with pointers to them.
macro_rules! native_functions {
    ($(
        $(#[$attribute:meta])*
        fn $name:ident($($argument:ident: $type:ty),* $(,)?) $(-> $result:ty)? $body:block
    )*) => {
        /// Must match `NativeFunctions` in `Native.cs`.
        #[repr(C)]
        pub struct NativeFunctions {
            $($name: unsafe extern "C" fn($($type),*) $(-> $result)?,)*
        }

        pub static FUNCTIONS: NativeFunctions = NativeFunctions { $($name),* };

        $(
            $(#[$attribute])*
            /// # Safety
            /// Pointers must be valid for the length that follows them.
            unsafe extern "C" fn $name($($argument: $type),*) $(-> $result)? $body
        )*
    };
}

native_functions! {
    fn log(level: i32, message: *const u8, length: i32) {
        // SAFETY: guaranteed by the caller.
        let message = unsafe { text(message, length) };
        let level = match level {
            1 => log::Level::Error,
            2 => log::Level::Warn,
            _ => log::Level::Info,
        };
        log::log!(target: "script", level, "{message}");
    }

    /// `target` must have room for the length that was returned last.
    fn copy_result(target: *mut u8) {
        RESULT.with_borrow(|result| {
            if !result.is_empty() {
                // SAFETY: guaranteed by the caller.
                unsafe { ptr::copy_nonoverlapping(result.as_ptr(), target, result.len()) };
            }
        });
    }

    fn return_text(value: *const u8, length: i32) {
        // SAFETY: guaranteed by the caller.
        RETURNED_TEXT.set(unsafe { text(value, length) });
    }

    fn set_time_scale(scale: f32) {
        with_scene((), |scene| {
            if let Some(mut time) = scene.world_mut().get_resource_mut::<Time>() {
                time.scale = f64::from(scale);
            }
        });
    }

    /// NaN if there is no such axis.
    fn get_axis(name: *const u8, length: i32) -> f32 {
        // SAFETY: guaranteed by the caller.
        let name = unsafe { text(name, length) };
        INPUT.with_borrow(|(axes, held)| axis_value(axes, &name, *held).unwrap_or(f32::NAN))
    }

    fn exists(id: u64) -> i32 {
        with_scene(0, |scene| i32::from(scene.contains(ObjectId::from_raw(id))))
    }

    fn is_active_in_hierarchy(id: u64) -> i32 {
        with_scene(0, |scene| {
            i32::from(scene.is_active_in_hierarchy(ObjectId::from_raw(id)))
        })
    }

    fn is_active_self(id: u64) -> i32 {
        with_scene(0, |scene| {
            let object = scene.object(ObjectId::from_raw(id));
            i32::from(object.is_some_and(|object| object.active))
        })
    }

    fn set_active(id: u64, active: i32) {
        with_scene((), |scene| scene.set_active(ObjectId::from_raw(id), active != 0));
    }

    fn get_name(id: u64) -> i32 {
        with_scene(-1, |scene| match scene.object(ObjectId::from_raw(id)) {
            Some(object) => keep(object.name.clone().into_bytes()),
            None => -1,
        })
    }

    fn set_name(id: u64, name: *const u8, length: i32) {
        // SAFETY: guaranteed by the caller.
        let name = unsafe { text(name, length) };
        with_scene((), |scene| scene.set_name(ObjectId::from_raw(id), &name));
    }

    fn get_parent(id: u64) -> u64 {
        with_scene(0, |scene| {
            scene.parent(ObjectId::from_raw(id)).map_or(0, ObjectId::raw)
        })
    }

    fn set_parent(id: u64, parent: u64, keep_world_position: i32) -> i32 {
        with_scene(0, |scene| {
            let id = ObjectId::from_raw(id);
            let local = scene.component::<Transform>(id).copied();
            let moved = scene.move_to(id, optional(parent), None);
            if moved
                && keep_world_position == 0
                && let Some(local) = local
            {
                scene.edit_component(id, |transform: &mut Transform| *transform = local);
            }
            i32::from(moved)
        })
    }

    /// The roots for 0.
    fn get_children(id: u64) -> i32 {
        with_scene(0, |scene| keep_ids(scene.siblings(optional(id))))
    }

    fn get_descendants(id: u64) -> i32 {
        with_scene(0, |scene| {
            keep_ids(scene.descendants(Some(ObjectId::from_raw(id))))
        })
    }

    fn create(name: *const u8, length: i32) -> u64 {
        // SAFETY: guaranteed by the caller.
        let name = unsafe { text(name, length) };
        with_scene(0, |scene| scene.create(&name, None).raw())
    }

    fn create_primitive(shape: i32) -> u64 {
        with_scene(0, |scene| match PrimitiveMesh::ALL.get(index(shape)) {
            Some(mesh) => ObjectTemplate::Mesh(*mesh).create(scene, None).raw(),
            None => 0,
        })
    }

    fn duplicate(id: u64) -> u64 {
        with_scene(0, |scene| {
            scene.duplicate(ObjectId::from_raw(id)).map_or(0, ObjectId::raw)
        })
    }

    fn remove(id: u64) {
        with_scene((), |scene| scene.remove(ObjectId::from_raw(id)));
    }

    /// `name` can be a path such as `parent/child`.
    fn find(name: *const u8, length: i32) -> u64 {
        // SAFETY: guaranteed by the caller.
        let name = unsafe { text(name, length) };
        with_scene(0, |scene| find_object(scene, &name).map_or(0, ObjectId::raw))
    }

    /// -1 if there is no such component.
    fn component_index(component: *const u8, length: i32) -> i32 {
        // SAFETY: guaranteed by the caller.
        let component = unsafe { text(component, length) };
        with_scene(-1, |scene| {
            let index = scene.registry().index_of(&component);
            index.and_then(|index| i32::try_from(index).ok()).unwrap_or(-1)
        })
    }

    fn find_with_component(component: i32, include_inactive: i32) -> i32 {
        with_scene(0, |scene| {
            let registry = scene.registry().clone();
            let Some(info) = registry.at(index(component)) else {
                return keep_ids([]);
            };
            keep_ids(scene.descendants(None).into_iter().filter(|id| {
                scene.has_component(*id, info.id())
                    && (include_inactive != 0 || scene.is_active_in_hierarchy(*id))
            }))
        })
    }

    fn has_component(id: u64, component: i32) -> i32 {
        with_scene(0, |scene| {
            let registry = scene.registry().clone();
            let info = registry.at(index(component));
            i32::from(info.is_some_and(|info| {
                scene.has_component(ObjectId::from_raw(id), info.id())
            }))
        })
    }

    /// 0 if the object has the component already.
    fn add_component(id: u64, component: i32) -> i32 {
        with_scene(0, |scene| {
            let id = ObjectId::from_raw(id);
            let registry = scene.registry().clone();
            match registry.at(index(component)) {
                Some(info) if !scene.has_component(id, info.id()) => {
                    scene.add_component(id, info.id());
                    1
                }
                _ => 0,
            }
        })
    }

    fn remove_component(id: u64, component: i32) {
        with_scene((), |scene| {
            let registry = scene.registry().clone();
            if let Some(info) = registry.at(index(component)) {
                scene.remove_component(ObjectId::from_raw(id), info.id());
            }
        });
    }

    /// Returns the length of the value, and writes it only if there is room for it.
    fn get_field(id: u64, component: i32, field: i32, target: *mut u8, capacity: i32) -> i32 {
        with_scene(-1, |scene| {
            RESULT.with_borrow_mut(|result| {
                result.clear();
                let id = ObjectId::from_raw(id);
                if !scene.read_field(id, index(component), index(field), result) {
                    return -1;
                }
                if result.len() <= usize::try_from(capacity).unwrap_or(0) {
                    // SAFETY: guaranteed by the caller.
                    unsafe { ptr::copy_nonoverlapping(result.as_ptr(), target, result.len()) };
                }
                length(result.len())
            })
        })
    }

    fn set_field(id: u64, component: i32, field: i32, value: *const u8, length: i32) -> i32 {
        // SAFETY: guaranteed by the caller.
        let value = unsafe { bytes(value, length) };
        with_scene(0, |scene| {
            let id = ObjectId::from_raw(id);
            i32::from(scene.write_field(id, index(component), index(field), value))
        })
    }

    fn call(id: u64, component: i32, function: i32, arguments: *const u8, length: i32) -> i32 {
        // SAFETY: guaranteed by the caller.
        let arguments = unsafe { bytes(arguments, length) };
        with_scene(-1, |scene| {
            let id = ObjectId::from_raw(id);
            let mut result = Vec::new();
            let (component, function) = (index(component), index(function));
            if scene.call_function(id, component, function, arguments, &mut result) {
                keep(result)
            } else {
                -1
            }
        })
    }

    /// Writes three numbers, or four for rotations.
    fn get_transform(id: u64, part: i32, target: *mut f32) -> i32 {
        with_scene(0, |scene| {
            let id = ObjectId::from_raw(id);
            let Some(values) = read_transform(scene, id, part) else {
                return 0;
            };
            // SAFETY: guaranteed by the caller.
            unsafe { ptr::copy_nonoverlapping(values.as_ptr(), target, values.len()) };
            1
        })
    }

    fn set_transform(id: u64, part: i32, values: *const f32) -> i32 {
        let is_rotation = part == LOCAL_ROTATION || part == ROTATION;
        // SAFETY: guaranteed by the caller.
        let values = unsafe { slice::from_raw_parts(values, if is_rotation { 4 } else { 3 }) };
        with_scene(0, |scene| {
            i32::from(write_transform(scene, ObjectId::from_raw(id), part, values).is_some())
        })
    }

    fn scripts_revision() -> u64 {
        with_scene(0, |scene| scene.scripts_revision())
    }

    /// The objects with scripts in the order of the hierarchy.
    fn get_script_objects() -> i32 {
        with_scene(0, |scene| {
            let all = scene.descendants(None);
            keep_ids(all.into_iter().filter(|id| !scene.scripts(*id).is_empty()))
        })
    }

    /// The scripts of an object as JSON.
    fn get_scripts(id: u64) -> i32 {
        with_scene(-1, |scene| {
            match serde_json::to_vec(scene.scripts(ObjectId::from_raw(id))) {
                Ok(json) => keep(json),
                Err(_) => -1,
            }
        })
    }

    fn add_script(id: u64, class: *const u8, length: i32) {
        // SAFETY: guaranteed by the caller.
        let class = unsafe { text(class, length) };
        with_scene((), |scene| scene.add_script(ObjectId::from_raw(id), &class));
    }

    fn remove_script(id: u64, class: *const u8, length: i32) {
        // SAFETY: guaranteed by the caller.
        let class = unsafe { text(class, length) };
        with_scene((), |scene| scene.remove_script(ObjectId::from_raw(id), &class));
    }

    /// `values` is a JSON object with all fields.
    fn set_script(
        id: u64,
        class: *const u8,
        class_length: i32,
        enabled: i32,
        values: *const u8,
        values_length: i32,
    ) {
        // SAFETY: guaranteed by the caller.
        let (class, values) =
            unsafe { (text(class, class_length), bytes(values, values_length)) };
        let Ok(values) = serde_json::from_slice::<Map<String, Value>>(values) else {
            return;
        };
        with_scene((), |scene| {
            scene.edit_script(ObjectId::from_raw(id), &class, |script| {
                script.enabled = enabled != 0;
                script.values = values;
            });
        });
    }
}

/// The first active object with this name, or path of names.
fn find_object(scene: &Scene, path: &str) -> Option<ObjectId> {
    let path = path.trim_start_matches('/');
    let mut names = path.split('/').rev();
    let name = names.next()?;
    let parents: Vec<_> = names.collect();
    scene.descendants(None).into_iter().find(|id| {
        if scene.object(*id).is_none_or(|object| object.name != name)
            || !scene.is_active_in_hierarchy(*id)
        {
            return false;
        }
        let mut current = *id;
        parents.iter().all(|parent_name| {
            let Some(parent) = scene.parent(current) else {
                return false;
            };
            current = parent;
            scene
                .object(parent)
                .is_some_and(|object| object.name == *parent_name)
        })
    })
}

// Must match `TransformPart` in `Native.cs`.
const LOCAL_POSITION: i32 = 0;
const LOCAL_EULER_ANGLES: i32 = 1;
const LOCAL_SCALE: i32 = 2;
const LOCAL_ROTATION: i32 = 3;
const POSITION: i32 = 4;
const ROTATION: i32 = 5;
const LOSSY_SCALE: i32 = 6;

fn read_transform(scene: &Scene, id: ObjectId, part: i32) -> Option<Vec<f32>> {
    let local = scene.component::<Transform>(id)?;
    let vector = |vector: Vec3| Some(vector.to_array().to_vec());
    let rotation = |rotation: Quat| Some(rotation.to_array().to_vec());
    match part {
        LOCAL_POSITION => vector(local.position),
        LOCAL_EULER_ANGLES => vector(local.rotation),
        LOCAL_SCALE => vector(local.scale),
        LOCAL_ROTATION => rotation(local.quaternion()),
        POSITION => vector(scene.world_matrix(id).w_axis.truncate()),
        ROTATION => rotation(world_rotation(scene, Some(id))),
        LOSSY_SCALE => vector(scene.world_matrix(id).to_scale_rotation_translation().0),
        _ => None,
    }
}

fn write_transform(scene: &mut Scene, id: ObjectId, part: i32, values: &[f32]) -> Option<()> {
    let vector = Vec3::from_slice(values);
    // A single broken number would spread to everything below the object.
    if !values.iter().all(|value| value.is_finite()) {
        log::error!(target: "script", "a transform cannot contain NaN or infinity");
        return Some(());
    }
    let rotation = || Quat::from_slice(values).normalize();
    let parent = scene.parent(id);
    let mut local = *scene.component::<Transform>(id)?;
    match part {
        LOCAL_POSITION => local.position = vector,
        LOCAL_EULER_ANGLES => local.rotation = vector,
        LOCAL_SCALE => local.scale = vector,
        LOCAL_ROTATION => local.set_quaternion(rotation()),
        POSITION => {
            let parent = parent.map_or(Mat4::IDENTITY, |parent| scene.world_matrix(parent));
            // With a scale of zero every position is the same.
            if parent.determinant().abs() > 1e-12 {
                local.position = parent.inverse().transform_point3(vector);
            }
        }
        ROTATION => {
            local.set_quaternion(world_rotation(scene, parent).inverse() * rotation());
        }
        _ => return None,
    }
    scene.edit_component(id, |transform: &mut Transform| *transform = local)
}

/// The product of the rotations of an object and its parents, which uneven scales
/// do not influence.
fn world_rotation(scene: &Scene, id: Option<ObjectId>) -> Quat {
    let mut rotation = Quat::IDENTITY;
    let mut current = id;
    while let Some(id) = current {
        if let Some(transform) = scene.component::<Transform>(id) {
            rotation = transform.quaternion() * rotation;
        }
        current = scene.parent(id);
    }
    rotation.normalize()
}
