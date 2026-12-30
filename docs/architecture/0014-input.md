# 14. Input

## Decision

- `engine_input` turns devices into actions. It knows nothing about scenes, scripts or
  windows. The Game window gives it keyboard and mouse, and it reads gamepads itself.
- A kind of device is a `DeviceLayout`: a list of controls with names and kinds. A
  connected device has one number per channel. Bindings, processors, interactions,
  choosing new keys and the list in the editor work only with these, so a new kind of
  device needs a layout in `controls.rs` and code that calls `Devices::set`.
- `gilrs` reads gamepads and finds out which button is where. Only `gamepads.rs` uses it.
  On Linux it needs `libudev`.
- Rumble in `gilrs` is turned off. Its thread writes to gamepads 20 times per second, also to
  those that were disconnected while no game was running, and fills the log with errors.
- `gilrs` reports only the first of several changes between two calls. Therefore gamepads are
  looked for again after a pause and shortly after one came or went.
- Actions are in `.inputactions` files with the format of the Input System of Unity, so
  files from there can be used. What the engine does not know, such as other
  interactions, is kept when a file is saved, and reported in the Console when the game
  starts.
- The library of assets keeps only the text of these files (`engine_assets` does not depend
  on `engine_input`). `read_input_actions` in `engine_scripting` connects both.
- `Input.GetKey` and the axes in the Project Settings stay. They are simpler for small
  tests. Both use the same `GameInput`.

## Once per frame

1. The Game window adds what happened since it was last drawn. It may be drawn more or less
   often than the game is updated, so presses are collected.
2. `InputSystem::update` calculates all actions. If a button was pressed and released
   within a frame, actions are calculated twice, first with the button pressed. Nothing
   is lost at a low frame rate.
3. User interfaces react, see [0013](0013-user-interfaces.md).
4. C# receives the state of all actions and a list of what happened in one call. Reading an
   action in a script does not call Rust.

## Differences from Unity that make it simpler

- All actions are enabled when the game starts. In Unity, forgetting `Enable()` is a common
  mistake. `Enable()` and `Disable()` still work, and a `PlayerInput` enables only its map
  and the one called `UI`.
- A file with actions exists once. All scripts that use it share its state and its changed
  keys.
- The C# class for a file is always generated, into `Library/Generated/InputActions.cs`. It
  has the name of the file, with `Actions` added if a script uses that name already.

## Limits

- One player: all gamepads control the same actions. Several players with a device each would
  need one state per player.
- The interactions are Hold, Tap and MultiTap. The composites are those with two or four
  directions and with one or two modifiers.
- The left and right Shift, Ctrl and Alt keys are the same key, because egui does not tell
  them apart.
- No vibration, touch screens or pens, and no pointer that is locked in the window.
- Actions cannot be created by scripts, only read from files.
