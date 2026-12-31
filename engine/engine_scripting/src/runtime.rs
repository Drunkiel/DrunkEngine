use std::{
    ffi::c_void,
    mem::{self, MaybeUninit},
    path::Path,
    sync::OnceLock,
};

use engine_input::{ActionData, ActionEvent, InputState};
use engine_physics::CollisionMessage;
use engine_scene::ui::events::UiMessage;

use crate::{
    host,
    native::{FUNCTIONS, NativeFunctions},
};

/// The functions of `Bootstrap.cs`. Must match `ManagedFunctions` there.
#[derive(Clone, Copy)]
#[repr(C)]
struct ManagedFunctions {
    load: unsafe extern "C" fn(*const u8, i32) -> i32,
    start: unsafe extern "C" fn(f32),
    begin_frame: unsafe extern "C" fn(*const FrameInfo),
    fixed_update: unsafe extern "C" fn(),
    send_collisions: unsafe extern "C" fn(*const CollisionMessage, i32),
    update: unsafe extern "C" fn(),
    send_animation_events: unsafe extern "C" fn(*const u8, i32),
    send_animator_messages: unsafe extern "C" fn(*const u64, i32, i32),
    late_update: unsafe extern "C" fn(),
    leave_scene: unsafe extern "C" fn(),
    stop: unsafe extern "C" fn(),
    save_values: unsafe extern "C" fn(u64),
    set_value: unsafe extern "C" fn(u64, *const u8, i32, *const u8, i32, *const u8, i32),
    set_enabled: unsafe extern "C" fn(u64, *const u8, i32, i32),
}

/// Must match `FrameInfo` in `Bootstrap.cs`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct FrameInfo {
    pub time: f64,
    pub delta: f32,
    pub unscaled_delta: f32,
    pub fixed_delta: f32,
    pub padding: f32,
    pub input: InputState,
    /// The lists are only valid during the call.
    pub actions: *const ActionData,
    pub action_events: *const ActionEvent,
    pub ui_messages: *const UiMessage,
    pub action_count: i32,
    pub action_event_count: i32,
    pub ui_message_count: i32,
    pub end_padding: i32,
}

type InitializeFn =
    unsafe extern "C" fn(*const NativeFunctions, i32, *mut ManagedFunctions, i32) -> i32;

/// The running .NET with the C# part of the engine. The same one is used until the
/// process ends, because .NET cannot be started twice.
#[derive(Clone, Copy)]
pub struct Runtime(ManagedFunctions);

impl Runtime {
    /// `folder` contains the C# part of the engine, and `dotnet` the .NET to use in place of
    /// the installed one. Only the first call uses them.
    pub fn get(folder: &Path, dotnet: Option<&Path>) -> Result<Self, String> {
        static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
        RUNTIME.get_or_init(|| Self::start(folder, dotnet)).clone()
    }

    fn start(folder: &Path, dotnet: Option<&Path>) -> Result<Self, String> {
        let initialize = host::start(
            dotnet,
            &folder.join("Engine.Managed.dll"),
            "Engine.Managed.Bootstrap, Engine.Managed",
            "Initialize",
        )?;
        // SAFETY: the method in `Bootstrap.cs` has this signature.
        let initialize = unsafe { mem::transmute::<*const c_void, InitializeFn>(initialize) };
        let mut functions = MaybeUninit::<ManagedFunctions>::uninit();
        // SAFETY: both tables have the size that is passed. The method checks it.
        let result = unsafe {
            initialize(
                &raw const FUNCTIONS,
                length(size_of::<NativeFunctions>()),
                functions.as_mut_ptr(),
                length(size_of::<ManagedFunctions>()),
            )
        };
        if result == 0 {
            return Err("the C# part of the engine has another version".to_owned());
        }
        // SAFETY: the method has filled the table.
        Ok(Self(unsafe { functions.assume_init() }))
    }

    // The methods below may only be called while a scene is entered, except for
    // `load`. None of them throws exceptions.

    /// Replaces the scripts of the game. Returns whether it worked; the description
    /// of the scripts is then in [`take_text`](crate::native::take_text).
    pub fn load(self, assembly: &str) -> bool {
        // SAFETY: the text is valid during the call.
        unsafe { (self.0.load)(assembly.as_ptr(), length(assembly.len())) != 0 }
    }

    pub fn start_game(self, time_scale: f32) {
        // SAFETY: takes no pointers.
        unsafe { (self.0.start)(time_scale) }
    }

    pub fn begin_frame(self, info: &FrameInfo) {
        // SAFETY: the reference and the lists are valid during the call.
        unsafe { (self.0.begin_frame)(info) }
    }

    pub fn fixed_update(self) {
        // SAFETY: takes no pointers.
        unsafe { (self.0.fixed_update)() }
    }

    pub fn send_collisions(self, messages: &[CollisionMessage]) {
        // SAFETY: the messages are valid during the call.
        unsafe { (self.0.send_collisions)(messages.as_ptr(), length(messages.len())) }
    }

    pub fn update(self) {
        // SAFETY: takes no pointers.
        unsafe { (self.0.update)() }
    }

    /// `events` is JSON.
    pub fn send_animation_events(self, events: &str) {
        // SAFETY: the text is valid during the call.
        unsafe { (self.0.send_animation_events)(events.as_ptr(), length(events.len())) }
    }

    /// Calls OnAnimatorIK or OnAnimatorMove.
    pub fn send_animator_messages(self, ids: &[u64], is_ik: bool) {
        // SAFETY: the ids are valid during the call.
        unsafe {
            (self.0.send_animator_messages)(ids.as_ptr(), length(ids.len()), i32::from(is_ik));
        }
    }

    pub fn late_update(self) {
        // SAFETY: takes no pointers.
        unsafe { (self.0.late_update)() }
    }

    /// Ends all scripts, but not the game.
    pub fn leave_scene(self) {
        // SAFETY: takes no pointers.
        unsafe { (self.0.leave_scene)() }
    }

    pub fn stop_game(self) {
        // SAFETY: takes no pointers.
        unsafe { (self.0.stop)() }
    }

    /// Copies the fields of the scripts of an object to the scene.
    pub fn save_values(self, id: u64) {
        // SAFETY: takes no pointers.
        unsafe { (self.0.save_values)(id) }
    }

    /// `value` is JSON.
    pub fn set_value(self, id: u64, class: &str, field: &str, value: &str) {
        // SAFETY: the texts are valid during the call.
        unsafe {
            (self.0.set_value)(
                id,
                class.as_ptr(),
                length(class.len()),
                field.as_ptr(),
                length(field.len()),
                value.as_ptr(),
                length(value.len()),
            );
        }
    }

    pub fn set_enabled(self, id: u64, class: &str, enabled: bool) {
        // SAFETY: the text is valid during the call.
        unsafe {
            (self.0.set_enabled)(id, class.as_ptr(), length(class.len()), i32::from(enabled));
        }
    }
}

pub(crate) fn length(length: usize) -> i32 {
    i32::try_from(length).unwrap_or(i32::MAX)
}
