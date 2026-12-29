//! Input of the game: devices, and actions that are bound to their controls.
//!
//! - [`DeviceLayout`] lists the controls of a kind of device, such as `Gamepad`.
//!   [`Devices`] has their values. A new kind of device needs only a layout and code that
//!   sets the values; everything below works with it.
//! - [`ActionAsset`] is the content of an `.inputactions` file: maps of actions, and the
//!   controls that trigger them. The format is that of the Input System of Unity.
//! - [`InputSystem`] turns the values of the controls into actions once per frame.
//! - [`GameInput`] is the keyboard and mouse as numbered keys, which `Input.GetKey` uses.
//!
//! The crate knows nothing about scenes, scripts or windows.

mod actions;
mod asset;
mod controls;
mod devices;
mod gamepads;
mod interactions;
mod keys;
mod processors;
mod system;

pub use actions::{ActionData, ActionEvent};
pub use asset::{
    Action, ActionAsset, ActionKind, ActionMap, Binding, CompositeKind, ControlScheme,
    SchemeDevice, new_guid,
};
pub use controls::{Control, ControlKind, DeviceLayout, display_name, layouts, split_path};
pub use devices::{Device, DeviceId, Devices};
pub use gamepads::Gamepads;
pub use interactions::InteractionKind;
pub use keys::{GameInput, InputFrame, InputState, KeySet, axis_value, key_name, key_number};
pub use processors::{INTERACTIONS, PROCESSORS, Parameterized, Template};
pub use system::{GamepadState, InputSystem, Navigation};
