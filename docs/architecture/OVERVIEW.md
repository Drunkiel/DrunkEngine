# Architecture overview

## Crates

```text
editor_app ──► editor_tools ───► engine_editor ──► engine_core
    │                               ▲  │  │
    ├────────► sample_plugin ───────┘  │  └──► engine_renderer ──► engine_scene
    │                                  │                               │
    └────────► engine_renderer         └─────► engine_project ◄────────┘
```

`game_player`, the program of finished games, uses `engine_game`, `engine_renderer` and
`engine_build`, but no editor code besides that of plugins.

`engine_editor` also uses `engine_build`, and `engine_game`, which uses `engine_scripting`, which runs C#, `engine_physics`,
`engine_animation` and `engine_audio`. All of them depend on `engine_scene`, the first two also on
`engine_project`, and `engine_scripting` also on the others and on `engine_input`. `engine_input` uses only `engine_project`. `engine_scene` uses `engine_assets`, which uses `engine_project`.
`engine_editor` uses `engine_scene` directly, `editor_app` uses
`engine_editor` and `engine_core`, and `editor_tools` uses `engine_core`.
`engine_editor` needs `engine_renderer` only for the description of viewports.

| Crate | Responsibility | Must not |
|---|---|---|
| `engine_core` | Services for all modules | depend on UI or graphics |
| `engine_animation` | Playing clips and controllers, calculating values at a time, retargeting, inverse kinematics | depend on UI or scripts |
| `engine_audio` | Mixing sounds, groups with effects, the sound device | depend on UI or scripts |
| `engine_assets` | Importing images, fonts, sounds, models, materials and input actions, sprites, built-in meshes, animation clips, controllers, presets, `.meta` files | depend on UI, Vulkan or scenes |
| `engine_game` | A frame of a game, changing scenes, plugins for games, the splash screen | know whether the editor or a finished game uses it, besides `Application.isEditor` |
| `engine_build` | Putting finished games together | depend on UI |
| `engine_input` | Devices, input actions, gamepads | depend on UI, scenes or scripts |
| `engine_scene` | Objects, components, scene files, prefabs, layout and reactions of user interfaces, what to draw | depend on UI or Vulkan |
| `engine_scripting` | Compiling and running C# scripts, access of scripts to the scene | depend on UI |
| `engine_physics` | Simulation of the 3D and 2D physics components, queries such as raycasts | show types of Rapier, depend on UI or scripts |
| `engine_project` | Project files, assets and settings | contain UI code |
| `engine_renderer` | All Vulkan code | know about editor windows or change scenes |
| `engine_editor` | Window API, docking, menus, settings pages, theme, selection, undo, play mode | know specific tools, create OS windows or use Vulkan |
| `editor_tools` | Built-in windows | use anything but the public API |
| `managed/Engine.API` | What games use in C# | show how the engine works inside |
| `managed/Engine.Managed` | Entry points for `engine_scripting`, loading of scripts | be used by games |
| `editor_app` | OS windows, event loop, extension list | contain tools |
| `game_player` | Window and event loop of finished games, list of plugins | contain what the editor needs, too |
| `sample_plugin` | Example extension | |

## One frame

Every OS window is drawn on its own:

1. `editor_app` receives a redraw request for an OS window and passes its input to
   egui.
2. `Editor::ui` draws the host of that window: its docked windows and, in the main
   window, also the menu and status bar.
3. For each visible tab, the window manager calls `EditorWindow::toolbar` and
   `EditorWindow::ui`.
4. Commands queued by windows are applied, then events are sent to all windows.
5. `engine_renderer` draws the scenes that windows asked for to textures, then the
   interface with those textures, using Vulkan.
6. `editor_app` creates or closes OS windows if the hosts have changed.

While the game is playing, one of the OS windows also advances it before drawing
(see [0011](0011-frame-rate.md)):

1. Input is read and turned into actions, then user interfaces react to it.
2. New scripts start. Callbacks for input actions and events of user interfaces.
3. As often as needed: FixedUpdate, Animators that belong to physics, a step of 3D and 2D physics, then OnCollisionEnter and
   similar methods.
4. Physics shows its objects between the last two steps.
5. Scripts: Update and coroutines.
6. Systems written in Rust.
7. Animators, root motion or OnAnimatorMove, OnAnimatorIK, inverse kinematics, then the events of
   their clips. What inverse kinematics has bent is put back before step 1 of the next frame.
8. Scripts: LateUpdate; then destroyed objects are removed.
9. Audio Sources. The device takes the mixed sound in a thread of its own.

`engine_game` does all of this, in the editor and in finished games. If a script has asked for
another scene, it is opened at the end.

In the main window the editor also compiles changed scripts, and records
changes for Undo once the user has finished them.

The editor sleeps until there is input or egui asks for another frame. While the
game is playing it draws continuously, as fast as V-Sync and the frame rate limit of
the project allow.

## Coordinates

As in Unity: left-handed, Y up, Z forward, one unit is one metre. Rotations are in
degrees and applied in the order Z, X, Y.
