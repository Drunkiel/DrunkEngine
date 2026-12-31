# Experimental Rust Game Engine

An experiment to find out how hard it is to build a basic 3D game engine in
Rust, with games written in C# and Vulkan as the graphics API.

## Status

The editor has dockable and detachable windows, arranged like those of Unity.
Projects have settings and scenes. Scenes consist of objects with components, are
edited in the Hierarchy, Inspector and Scene windows, and can be played. Models
from other programs are drawn with materials, lights, shadows and a sky. Games are written in C#. Objects can
fall, collide and be connected with joints. Images become sprites for 2D games, with
2D physics, and user interfaces, which react to mouse, keyboard and gamepads. Animations
change any value of objects. Finished games run without the editor.

## Running

You need Rust 1.95 or newer, a C compiler, a Vulkan driver, and the .NET SDK (tested with 11). On Linux,
ALSA is needed for sounds (`alsa-lib` on Arch, `libasound2-dev` on Debian), and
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
| `engine/engine_assets` | Images, sprites, fonts, models and materials, and their import settings |
| `engine/engine_audio` | Mixes sounds and sends them to the speakers |
| `engine/engine_core` | Services shared by all modules: logging, frame statistics |
| `engine/engine_game` | Runs a game, in the editor and on its own |
| `engine/engine_build` | Turns a project into a finished game |
| `engine/engine_input` | Devices, input actions, gamepads |
| `engine/engine_scene` | Objects, components, scene files, what to draw |
| `engine/engine_physics` | Simulates bodies, colliders and joints, in 3D and 2D |
| `engine/engine_animation` | Plays animation clips and animator controllers |
| `engine/engine_scripting` | Compiles and runs C# scripts |
| `managed` | The C# API and the C# side of `engine_scripting` |
| `engine/engine_project` | Project files, assets and settings |
| `engine/engine_editor` | Window API, registry, window manager, extensions, theme, Undo, play mode |
| `engine/engine_renderer` | Vulkan; the only crate that uses it |
| `editor/editor_tools` | Built-in windows: Scene, Game, Hierarchy, Inspector, Project and others |
| `editor/editor_app` | OS windows, event loop, list of extensions |
| `player/game_player` | The program of finished games |
| `plugins/sample_plugin` | Example extension to copy |
| `test_projects` | Projects for testing features by hand |

## Controls

| Input | Action |
|---|---|
| Right button and drag, with W A S D Q E | Look around and fly in the Scene window; Shift is faster |
| Middle button and drag, Alt + left button, wheel | Move, orbit, zoom |
| Click with Ctrl, click with Shift | Add to the selection or remove from it; select a range in the Hierarchy or Project window |
| Drag over empty space | Select with a rectangle in the Scene and Project windows |
| F | Look at the selected objects |
| Q, W, E, R | View, Move, Rotate, Scale |
| Ctrl while dragging a handle | Move in steps |
| F2, Delete, Ctrl+D | Rename, delete, duplicate |
| Ctrl+C, Ctrl+V, Ctrl+A | Copy, paste, select all |
| Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | Undo, redo |
| Ctrl+S | Save the scene and the project |
| Ctrl+B | Build the game and run it |
| Ctrl+P, Ctrl+Shift+P | Play or stop, pause |

Changes made while playing are undone when the game stops.

With several objects selected, the Inspector changes all of them. It shows "—" for
values that differ. "Duplicate as Grid" in the Edit menu fills a scene with copies.

## Models and materials

Put glTF, GLB, FBX, OBJ or STL files into the `Assets` folder and drag them into the Scene or
Hierarchy window. Images next to a model or inside of it are found automatically. Click a
model to change its scale, let it have colliders, or press "Extract Materials" to edit its
materials. Prefer GLB when a program offers it, as it holds everything in one file.

Create a material with + in the Project window, change it in the Inspector, and drag it on an
object. A Sky gives light and reflections; choose an HDR panorama for it to look real. See
[docs/architecture/0016-models-and-materials.md](docs/architecture/0016-models-and-materials.md).

## Prefabs

Drag an object from the Hierarchy into the Project window to make a prefab, and drag the file
into the scene for more instances. Double-click the file to change it: all instances change,
except for what is different in them. Save with Ctrl+S and press "Back to" to return.

"Create Variant" in the menu of a prefab makes one that follows the first, with changes of its
own. The Inspector lists what is different in an instance, to apply it to the prefab or to
revert it. See [docs/architecture/0017-prefabs.md](docs/architecture/0017-prefabs.md).

## Animations

Select an object, open Window, Animation and press "Create Clip". The object gets an Animator.
Press the red button, move the line of the time, and change the object in the Inspector or the
Scene window: every change becomes a key. "Add Property" does the same without recording.

- **Sprites**: select the images of a movement in the Project window and drag them into the scene
  together.
- **Models**: press the arrow on a model in the Project window and drag one of its animations on
  the object. Animations from other files work if the bones have the same names.
- **Persons**: select the model, choose Humanoid as "Animation Type" and press Apply, for the
  character and for the file with the animations. The character then plays animations that were
  made for another skeleton. "Configure Avatar…" shows the bones that were found.
- **Root motion**: "Apply Root Motion" of the Animator lets the steps of an animation move the
  object, or its Rigidbody. "Keep in Pose" of each clip in the model decides what does not.
- **Inverse kinematics**: add Two Bone IK, Look At IK, Chain IK or Foot IK to the character and
  choose the bone and a target. Foot IK needs only a Humanoid and colliders to stand on.
- **States**: Window, Animator shows the clips of an object as states. Right-click for new states
  and transitions. Scripts set the parameters, for example `animator.SetFloat("Speed", 2f)`.
  "Create Sub-State Machine" keeps large controllers clear; a double click opens it.

See [docs/architecture/0018-animations.md](docs/architecture/0018-animations.md) and
[0023](docs/architecture/0023-humanoids-root-motion-ik.md).

## Sounds

Put WAV, OGG, MP3 or FLAC files into the `Assets` folder. Click one to listen to it. GameObject,
Audio Source plays one in the game. With "Spatial Blend" at 1 it comes from the place of the
object. The Audio Listener, or the camera without one, is where it is heard.

Window, Audio Mixer has groups with volume, Mute, Solo and effects. Choose the group of an Audio
Source in its field "Output". Changes can be heard at once and are kept, also those made while the
game runs. See
[docs/architecture/0020-audio.md](docs/architecture/0020-audio.md).

## Building a game

File, Build Settings has the list of scenes in the game and the button Build And Run. The game is
put into the folder `Builds` of the project. Copy its whole folder to share it; players need
neither the engine nor .NET. The first build compiles the player, which takes some minutes.
"Development Build" uses what is compiled for the editor already.

Edit, Project Settings, Player has the name, the version and the window. Splash Screen has your
logo and that of the engine: where they are, how large, and whether they are shown at all. The
messages of a game are in `Player.log`, in the folder of `Application.persistentDataPath`. See
[docs/architecture/0021-building-games.md](docs/architecture/0021-building-games.md).

## Presets

The button with sliders next to a component saves its values as a preset, or uses one. Turn on
"Use for New" in a preset to give its values to new components of the project. Edit, Project
Settings, Presets has all of them, and filters such as "Button" for the names of objects.

## Sprites and user interfaces

Put PNG or JPG files into the `Assets` folder of the project. Click one to see its import
settings in the Inspector, or open the Sprite Editor from there to divide it into several
sprites. Drag a sprite into the Scene window to create an object. The button "2D" in the
Scene window looks at the scene from the front.

GameObject, UI creates elements, and a canvas for them if there is none. The canvas is
large in the Scene window: select it, move the pointer over the Scene window and press F.
Drag elements to move them and their edges to resize them.

- Scroll View, Input Field and Dropdown are ready to use. Put what is scrolled into "Content"; with
  a Vertical Layout Group and a Content Size Fitter it becomes as large as needed. The look of the
  list of a dropdown is that of its inactive child "Template".
- Text understands tags such as `<b>`, `<color=red>` and `<size=30>`. "Best Fit" and "Overflow"
  decide what happens to long texts, and the components Outline and Shadow add effects. Click a
  font in the Project window to choose its bold and italic font and those for missing letters.
- A Rect Mask 2D hides what is outside of its rectangle, if wanted with soft edges. A Mask uses the
  shape of the image of the same object.
- Yellow arrows in the Scene window show where a gamepad goes from the selected control. Change
  that with "Navigation" and "Wrap Around".
- For different screens, set the Canvas Scaler to "Scale With Screen Size", and choose a screen at
  the top of the Game window. See also Aspect Ratio Fitter and Safe Area.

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
a `GamePlugin`, so that finished games have them, too:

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

Add the plugin in your `EditorExtension` with `registrar.register_plugin(&MyPlugin)`, and to the
list in `player/game_player/src/main.rs`.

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
