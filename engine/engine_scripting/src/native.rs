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

use engine_input::{GamepadState, InputSystem, axis_value, display_name};
use engine_physics::{Physics, QueryOptions, RayHit};
use engine_project::sections::InputAxis;
use engine_scene::{
    GameObject, ObjectId, Scene,
    assets::{Assets, SpriteReference},
    components::{Time, Transform},
    glam::{Mat4, Quat, Vec3},
    input::{NotificationBehavior, PlayerInput},
    mesh::PrimitiveMesh,
    templates::ObjectTemplate,
    ui::{Button, EventArgument, EventCalls, Slider, Toggle, events::UiState},
};
use serde_json::{Map, Value, json};

use crate::Application;

thread_local! {
    static SCENE: Cell<*mut Scene> = const { Cell::new(ptr::null_mut()) };
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static RETURNED_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static LAYERS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static INPUT: Cell<*mut InputSystem> = const { Cell::new(ptr::null_mut()) };
    static AXES: RefCell<Vec<InputAxis>> = const { RefCell::new(Vec::new()) };
    static APPLICATION: RefCell<Application> = RefCell::default();
}

/// Lets C# use the scene and the input while `run` calls it.
pub fn enter<R>(scene: &mut Scene, input: &mut InputSystem, run: impl FnOnce() -> R) -> R {
    /// Also resets the pointer if `run` panics.
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            SCENE.set(ptr::null_mut());
            INPUT.set(ptr::null_mut());
        }
    }
    let _leave = Leave;
    SCENE.set(ptr::from_mut(scene));
    INPUT.set(ptr::from_mut(input));
    run()
}

/// Sets what `Input.GetAxis` uses.
pub fn set_axes(new: &[InputAxis]) {
    AXES.with_borrow_mut(|axes| {
        if axes != new {
            *axes = new.to_vec();
        }
    });
}

pub fn set_application(new: &Application) {
    APPLICATION.with_borrow_mut(|application| {
        if application != new {
            *application = new.clone();
        }
    });
}

/// Sets the names that `LayerMask` uses.
pub fn set_layers(names: &[String]) {
    LAYERS.with_borrow_mut(|layers| {
        if layers != names {
            *layers = names.to_vec();
        }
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

fn with_input<R>(otherwise: R, run: impl FnOnce(&mut InputSystem) -> R) -> R {
    let input = INPUT.get();
    if input.is_null() {
        return otherwise;
    }
    // SAFETY: as in `with_scene`.
    run(unsafe { &mut *input })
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
        let held = with_input(None, |input| Some(input.state().held)).unwrap_or_default();
        AXES.with_borrow(|axes| axis_value(axes, &name, held).unwrap_or(f32::NAN))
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

    /// -1 if the object does not exist.
    fn get_layer(id: u64) -> i32 {
        with_scene(-1, |scene| {
            let object = scene.object(ObjectId::from_raw(id));
            object.map_or(-1, |object| i32::from(object.layer))
        })
    }

    fn set_layer(id: u64, layer: i32) {
        let layer = u8::try_from(layer).unwrap_or(0);
        with_scene((), |scene| scene.set_layer(ObjectId::from_raw(id), layer));
    }

    /// The number of the layer, or -1.
    fn find_layer(name: *const u8, length: i32) -> i32 {
        // SAFETY: guaranteed by the caller.
        let name = unsafe { text(name, length) };
        LAYERS.with_borrow(|layers| {
            let index = layers.iter().position(|layer| *layer == name && !name.is_empty());
            index.and_then(|index| i32::try_from(index).ok()).unwrap_or(-1)
        })
    }

    fn get_layer_name(layer: i32) -> i32 {
        let name = LAYERS.with_borrow(|layers| layers.get(index(layer)).cloned());
        keep(name.unwrap_or_default().into_bytes())
    }

    fn get_gravity(target: *mut Vec3) {
        let gravity = with_scene(Vec3::ZERO, |scene| {
            let physics = scene.world().get_resource::<Physics>();
            physics.map_or(Vec3::ZERO, Physics::gravity)
        });
        // SAFETY: guaranteed by the caller.
        unsafe { target.write(gravity) };
    }

    fn set_gravity(gravity: *const Vec3) {
        // SAFETY: guaranteed by the caller.
        let gravity = unsafe { *gravity };
        with_scene((), |scene| {
            if let Some(mut physics) = scene.world_mut().get_resource_mut::<Physics>() {
                physics.set_gravity(gravity);
            }
        });
    }

    fn sync_transforms() {
        with_scene((), |scene| Physics::sync_transforms(scene.world_mut()));
    }

    /// A ray, or a sphere if the radius is not zero. Returns whether it hits
    /// something.
    fn cast(
        origin: *const Vec3,
        radius: f32,
        direction: *const Vec3,
        distance: f32,
        layers: i32,
        include_triggers: i32,
        target: *mut RayHit,
    ) -> i32 {
        // SAFETY: guaranteed by the caller.
        let (origin, direction) = unsafe { (*origin, *direction) };
        let options = query_options(layers, include_triggers);
        let hit = with_scene(None, |scene| {
            let world = scene.world_mut();
            if radius > 0.0 {
                Physics::sphere_cast(world, origin, radius, direction, distance, options)
            } else {
                Physics::raycast(world, origin, direction, distance, options)
            }
        });
        if let Some(hit) = hit {
            // SAFETY: guaranteed by the caller.
            unsafe { target.write(hit) };
        }
        i32::from(hit.is_some())
    }

    fn cast_all(
        origin: *const Vec3,
        direction: *const Vec3,
        distance: f32,
        layers: i32,
        include_triggers: i32,
    ) -> i32 {
        // SAFETY: guaranteed by the caller.
        let (origin, direction) = unsafe { (*origin, *direction) };
        let options = query_options(layers, include_triggers);
        with_scene(0, |scene| {
            let world = scene.world_mut();
            keep_hits(&Physics::raycast_all(world, origin, direction, distance, options))
        })
    }

    /// A box with half of its size, or a sphere with the radius `size.x` if
    /// `rotation` is null.
    fn overlap(
        center: *const Vec3,
        size: *const Vec3,
        rotation: *const [f32; 4],
        layers: i32,
        include_triggers: i32,
    ) -> i32 {
        // SAFETY: guaranteed by the caller. C# does not align quaternions as `Quat`.
        let (center, size, rotation) = unsafe { (*center, *size, rotation.as_ref()) };
        let options = query_options(layers, include_triggers);
        with_scene(0, |scene| {
            let world = scene.world_mut();
            keep_hits(&match rotation {
                Some(rotation) => {
                    let rotation = Quat::from_array(*rotation);
                    Physics::overlap_box(world, center, size, rotation, options)
                }
                None => Physics::overlap_sphere(world, center, size.x, options),
            })
        })
    }

    /// -1 if there is no such sprite.
    fn get_sprite_name(texture: u64, sprite: u64) -> i32 {
        with_scene(-1, |scene| {
            let assets = scene.world().resource::<Assets>();
            match sprite_reference(texture, sprite).get(assets) {
                Some(sprite) => keep(sprite.name.as_bytes().to_vec()),
                None => -1,
            }
        })
    }

    /// Does not write a size if there is no such sprite.
    fn get_sprite_size(texture: u64, sprite: u64, size: *mut [f32; 2]) {
        with_scene((), |scene| {
            let assets = scene.world().resource::<Assets>();
            if let Some(sprite) = sprite_reference(texture, sprite).get(assets) {
                // SAFETY: guaranteed by the caller.
                unsafe { *size = sprite.size() };
            }
        });
    }

    /// Returns the number of sprites. Each of them is two ids.
    fn find_sprites(path: *const u8, length: i32, in_folders: i32) -> i32 {
        // SAFETY: guaranteed by the caller.
        let path = unsafe { text(path, length) };
        with_scene(0, |scene| {
            let assets = scene.world().resource::<Assets>();
            let sprites = assets.find_sprites(&path, in_folders != 0);
            let ids = sprites
                .iter()
                .flat_map(|(texture, sprite)| [*texture, u64::from(*sprite)]);
            keep(ids.flat_map(u64::to_ne_bytes).collect()) / (2 * size_of::<u64>()) as i32
        })
    }

    /// 0 if there is no such font.
    fn find_font(path: *const u8, length: i32) -> u64 {
        // SAFETY: guaranteed by the caller.
        let path = unsafe { text(path, length) };
        with_scene(0, |scene| {
            let assets = scene.world().resource::<Assets>();
            assets.find_font(&path).unwrap_or(0)
        })
    }

    /// The input actions of the project as JSON: a list of objects with `id`, `name`, the
    /// position `first` of the first action, and the contents of the file as `file`.
    fn get_input_assets() -> i32 {
        with_input(-1, |input| {
            let assets: Vec<_> = input
                .assets()
                .map(|(id, name, asset, first)| {
                    json!({ "id": id, "name": name, "first": first, "file": asset })
                })
                .collect();
            serde_json::to_vec(&assets).map_or(-1, keep)
        })
    }

    fn set_action_enabled(action: i32, enabled: i32) {
        with_input((), |input| input.set_enabled(index(action), enabled != 0));
    }

    /// A negative length uses the control in the file again.
    fn set_binding_override(asset: u64, map: i32, binding: i32, path: *const u8, length: i32) {
        // SAFETY: guaranteed by the caller.
        let path = (length >= 0).then(|| unsafe { text(path, length) });
        with_input((), |input| {
            input.set_override(asset, index(map), index(binding), path);
        });
    }

    /// The name of a control for the user.
    fn get_control_name(path: *const u8, length: i32, with_device: i32) -> i32 {
        // SAFETY: guaranteed by the caller.
        let path = unsafe { text(path, length) };
        keep(display_name(&path, with_device != 0).into_bytes())
    }

    /// The paths of the controls that were used in this frame, one in every line.
    fn get_used_controls() -> i32 {
        with_input(-1, |input| keep(input.used_controls().join("\n").into_bytes()))
    }

    /// The kind of the device that was used last.
    fn get_last_device() -> i32 {
        with_input(-1, |input| keep(input.last_used_device().as_bytes().to_vec()))
    }

    /// Returns the number of gamepads. Writes the state only if there is one with this
    /// number.
    fn get_gamepad(number: i32, target: *mut GamepadState) -> i32 {
        with_input(0, |input| {
            if let Some(state) = input.gamepads().get(index(number)) {
                // SAFETY: guaranteed by the caller.
                unsafe { target.write(*state) };
            }
            length(input.gamepads().len())
        })
    }

    /// The active objects with a `PlayerInput`.
    fn get_player_inputs() -> i32 {
        with_scene(0, |scene| {
            let world = scene.world_mut();
            let mut query = world.query::<(&GameObject, &PlayerInput)>();
            let ids: Vec<_> = query.iter(world).map(|(object, _)| object.id()).collect();
            keep_ids(ids.into_iter().filter(|id| scene.is_active_in_hierarchy(*id)))
        })
    }

    /// JSON with the id of the `asset`, the `map`, and whether it is a `broadcast`.
    fn get_player_input(id: u64) -> i32 {
        with_scene(-1, |scene| {
            let Some(player) = scene.component::<PlayerInput>(ObjectId::from_raw(id)) else {
                return -1;
            };
            let is_broadcast =
                player.notification_behavior == NotificationBehavior::BroadcastMessages;
            let player = json!({
                "asset": player.actions.0,
                "map": player.default_map,
                "broadcast": is_broadcast,
            });
            keep(player.to_string().into_bytes())
        })
    }

    /// The methods that a button, slider or toggle calls, as JSON.
    fn get_event_calls(id: u64) -> i32 {
        with_scene(-1, |scene| {
            let id = ObjectId::from_raw(id);
            let button = scene.component::<Button>(id).map(|button| &button.on_click);
            let slider = scene.component::<Slider>(id).map(|slider| &slider.on_value_changed);
            let toggle = scene.component::<Toggle>(id).map(|toggle| &toggle.on_value_changed);
            match button.or(slider).or(toggle) {
                Some(calls) => keep(event_calls(calls).to_string().into_bytes()),
                None => -1,
            }
        })
    }

    /// The element that the keyboard and gamepads use, or 0.
    fn get_selected() -> u64 {
        with_scene(0, |scene| {
            let state = scene.world().get_resource::<UiState>();
            state.and_then(UiState::selected).map_or(0, ObjectId::raw)
        })
    }

    fn set_selected(id: u64) {
        with_scene((), |scene| {
            if let Some(mut state) = scene.world_mut().get_resource_mut::<UiState>() {
                state.select(optional(id));
            }
        });
    }

    fn is_pointer_over_ui() -> i32 {
        with_scene(0, |scene| {
            let state = scene.world().get_resource::<UiState>();
            i32::from(state.is_some_and(UiState::is_pointer_over))
        })
    }

    /// The name of the company for 0, or of the game for 1.
    fn get_application(part: i32) -> i32 {
        let name = APPLICATION.with_borrow(|application| match part {
            0 => application.company.clone(),
            _ => application.product.clone(),
        });
        keep(name.into_bytes())
    }
}

fn event_calls(calls: &EventCalls) -> Value {
    let calls = calls.0.iter().map(|call| {
        // The kinds are known to `UiDispatcher` in C#.
        let (kind, argument) = match &call.argument {
            EventArgument::None => ("none", Value::Null),
            EventArgument::Value => ("value", Value::Null),
            EventArgument::Bool(value) => ("bool", json!(value)),
            EventArgument::Integer(value) => ("integer", json!(value)),
            EventArgument::Number(value) => ("number", json!(value)),
            EventArgument::Text(value) => ("text", json!(value)),
        };
        json!({
            "target": call.target.get().map_or(0, ObjectId::raw),
            "class": call.class,
            "method": call.method,
            "kind": kind,
            "argument": argument,
        })
    });
    calls.collect()
}

fn sprite_reference(texture: u64, sprite: u64) -> SpriteReference {
    SpriteReference {
        texture,
        // An id that is too large belongs to no sprite.
        sprite: u32::try_from(sprite).unwrap_or(u32::MAX),
    }
}

fn query_options(layers: i32, include_triggers: i32) -> QueryOptions {
    QueryOptions {
        layers: layers.cast_unsigned(),
        include_triggers: include_triggers != 0,
    }
}

/// Keeps the hits for `copy_result` and returns how many there are.
fn keep_hits(hits: &[RayHit]) -> i32 {
    // SAFETY: the struct has no padding, so all of its bytes are initialized.
    let bytes = unsafe { slice::from_raw_parts(hits.as_ptr().cast::<u8>(), size_of_val(hits)) };
    RESULT.set(bytes.to_vec());
    length(hits.len())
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

fn world_rotation(scene: &Scene, id: Option<ObjectId>) -> Quat {
    id.and_then(|id| scene.entity(id))
        .map_or(Quat::IDENTITY, |entity| {
            Transform::world_rotation(scene.world(), entity)
        })
}
