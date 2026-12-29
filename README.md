# Experimental Rust Game Engine

An experiment to find out how hard it is to build a basic 3D game engine in
Rust, with games written in C# and Vulkan as the graphics API.

## Status

The editor has dockable and detachable windows, styled after Unity 2022.3.
Projects have settings and scenes. Scenes consist of objects with components, are
edited in the Hierarchy, Inspector and Scene windows, and can be played. Objects
are drawn with a colour and a directional light. Games are written in C#. Objects can
fall, collide and be connected with joints. Images become sprites for 2D games and
user interfaces, which react to mouse, keyboard and gamepads. There are no materials or imported models yet.

## Running

You need Rust 1.95 or newer, a Vulkan driver, and the .NET SDK (tested with 11). On Linux,
`libudev` is needed for gamepads (`systemd-libs` on Arch, `libudev-dev` on Debian).
Without the .NET SDK the editor works, but cannot run scripts.

```sh
cargo run
```

The first build takes several minutes, because libraries are optimized even in
development builds. Later ones compile only the engine.

Debug builds use the Vulkan validation layers if they are installed. Install
them (`vulkan-validation-layers` in most distributions) while working on the
renderer; their messages appear in the Console window.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```

## Layout

| Crate | Purpose |
|---|---|
| `engine/engine_assets` | Images, sprites and fonts, and their import settings |
| `engine/engine_core` | Services shared by all modules: logging, frame statistics |
| `engine/engine_input` | Devices, input actions, gamepads |
| `engine/engine_scene` | Objects, components, scene files, meshes |
| `engine/engine_physics` | Simulates bodies, colliders and joints |
| `engine/engine_scripting` | Compiles and runs C# scripts |
| `managed` | The C# API and the C# side of `engine_scripting` |
| `engine/engine_project` | Project files, assets and settings |
| `engine/engine_editor` | Window API, registry, window manager, extensions, theme, Undo, play mode |
| `engine/engine_renderer` | Vulkan; the only crate that uses it |
| `editor/editor_tools` | Built-in windows: Scene, Game, Hierarchy, Inspector, Project and others |
| `editor/editor_app` | OS windows, event loop, list of extensions |
| `plugins/sample_plugin` | Example extension to copy |
| `test_projects` | Projects for testing features by hand |

## Controls

| Input | Action |
|---|---|
| Right button and drag, with W A S D Q E | Look around and fly in the Scene window; Shift is faster |
| Middle button and drag, Alt + left button, wheel | Move, orbit, zoom |
| Click with Ctrl, click with Shift | Add to the selection or remove from it; select a range in the Hierarchy |
| Drag over empty space | Select with a rectangle in the Scene window |
| F | Look at the selected objects |
| Q, W, E, R | View, Move, Rotate, Scale |
| Ctrl while dragging a handle | Move in steps |
| F2, Delete, Ctrl+D | Rename, delete, duplicate |
| Ctrl+C, Ctrl+V, Ctrl+A | Copy, paste, select all |
| Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | Undo, redo |
| Ctrl+S | Save the scene and the project |
| Ctrl+P, Ctrl+Shift+P | Play or stop, pause |

Changes made while playing are undone when the game stops.

With several objects selected, the Inspector changes all of them. It shows "—" for
values that differ. "Duplicate as Grid" in the Edit menu fills a scene with copies.

## Sprites and user interfaces

Put PNG or JPG files into the `Assets` folder of the project. Click one to see its import
settings in the Inspector, or open the Sprite Editor from there to divide it into several
sprites. Drag a sprite into the Scene window to create an object. The button "2D" in the
Scene window looks at the scene from the front.

GameObject, UI creates elements, and a canvas for them if there is none. The canvas is
large in the Scene window: select it, move the pointer over the Scene window and press F.
Drag elements to move them and their edges to resize them.

## Input

Choose Create Input Actions with + in the Project window and double-click the file. Add a
"Player Input" component to an object and choose the file there; it then calls methods such as
`OnMove` and `OnJump` of its scripts. See [docs/SCRIPTING.md](docs/SCRIPTING.md#input).

Below "On Click ()" of a button, choose an object and a public method of its scripts.

## Measuring the frame rate

Open Window, Frame Stats and press Play. For real numbers, start the editor with
`cargo run --release`, turn off V-Sync there and hide the Scene window. See
[docs/architecture/0011-frame-rate.md](docs/architecture/0011-frame-rate.md).

## Scripts

Right-click in the Project window and choose "Create C# Script", then add it to an
object with "Add Component". Scripts look like those of Unity:

```csharp
using Engine;

public class Player : MonoBehaviour
{
    public float speed = 5f;

    void Update()
    {
        var move = new Vector3(Input.GetAxis("Horizontal"), 0, Input.GetAxis("Vertical"));
        transform.position += move * speed * Time.deltaTime;
    }
}
```

They are compiled when a file changes. Errors appear in the Console. See
[docs/SCRIPTING.md](docs/SCRIPTING.md), also for physics.

## Adding a component and a system

Components are normal `bevy_ecs` components. Register them and the systems in
your `EditorExtension`:

```rust
#[derive(Component, Reflect, Default)]
#[reflect(Default)]
struct Rotator {
    degrees_per_second: Vec3,
}

registrar.register_component::<Rotator>("my_plugin.rotator", "Rotator")?;
registrar.schedule().add_systems(rotate);
```

The Inspector shows the fields, scenes store them, and C# scripts can use them
without further code. Add `.function(...)` to let scripts call methods. Your
crate needs `bevy_ecs` and `bevy_reflect` as dependencies. The whole example is in
`plugins/sample_plugin`.

## Adding a tool

1. Implement `EditorWindow` for your window.
2. Implement `EditorExtension` and register the window in it.
3. Add the extension to the list in `editor/editor_app/src/main.rs`.

`plugins/sample_plugin` shows all of it in one file. Step 3 is the only change
outside your crate. To avoid even that, create your own binary that depends on
`editor_app` and builds an `EditorApp` with the extensions you want.

Documentation starts at [docs/README.md](docs/README.md). Changes are listed in
[CHANGELOG.md](CHANGELOG.md).

## Licences

The editor embeds the Inter font, licensed under the SIL Open Font License. See
`engine/engine_assets/assets/fonts/Inter-LICENSE.txt`.
