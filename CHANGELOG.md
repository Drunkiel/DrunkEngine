# Changelog

## Unreleased

### Added

- Input actions in `.inputactions` files, with a window to edit them, action maps,
  composites, processors and the interactions Hold, Tap and Multi Tap.
- Gamepads. This adds the dependency `gilrs`, which needs `libudev` on Linux.
- Player Input component, `InputActionReference`, and a generated C# class for every file
  with actions.
- Players can choose their own keys. `PlayerPrefs` keeps them.
- Buttons, sliders and toggles react to the mouse, the keyboard and gamepads, and change
  their colors. Methods to call can be chosen in the Inspector.
- `IPointerClickHandler` and other interfaces for events of user interfaces.
- Event System component.
- `test_projects` with projects for testing by hand.
- PNG, JPG, TTF and OTF files are imported, with settings in `.meta` files.
- Sprite Editor: slicing automatically, by a grid or by hand, pivots, and borders for 9
  slices.
- Sprite Renderer with sorting layers, flipping, slicing and tiling. The menu "2D Object"
  has simple shapes.
- 2D view in the Scene window, and orthographic cameras.
- User interfaces: canvases on the screen and in the world, anchors, images, text, masks,
  layout groups, and the look of buttons, sliders and toggles.
- `Sprite`, `Font`, `Resources` and all new components in C#.
- Colors have an alpha channel. It counts only for sprites and user interfaces.
- F looks at the selection while the pointer is over the Scene window, without clicking it
  first.
- Several objects can be selected: in the Hierarchy with Ctrl, Shift and Ctrl+A, in the
  Scene window with Ctrl, Shift and a rectangle. Handles, dragging, deleting and
  duplicating work on all of them.
- The Inspector edits components and scripts of all selected objects at once.
- Copy and paste of objects, also between scenes.
- "Duplicate as Grid" in the Edit menu.
- Frame Stats shows the real frame rate of the game with average, 1% low, worst frame
  and a graph, and the number of objects and triangles.
- "Vertical Sync" and "Frame Rate Limit" in the project settings have an effect. The
  game was limited to 200 updates per second before.
- Physics with Rapier: Rigidbody; box, sphere, capsule and mesh colliders; triggers;
  fixed, hinge and spring joints. The Scene window shows their outlines.
- Physics in C#: forces, velocities, `OnCollisionEnter` and similar methods, raycasts and
  other queries.
- Layers of objects, a table of layers that collide, and `LayerMask`.
- References to other objects in components (`ObjectReference`).
- `ComponentBuilder::world_function` and `requires`; `ComponentRegistry::extend`.
- `SettingsPage::with_project` for pages that need several sections.
- Frame Stats shows the time of a physics step and the number of active objects.
- A benchmark with many moving objects.
- C# scripts with an API like that of Unity: `MonoBehaviour`, `GameObject`,
  `Transform`, `Input`, `Time`, coroutines, creating, destroying and finding objects.
- C# classes for all components, including those of plugins.
- `ComponentBuilder::function` makes methods of components available to scripts.
- "Create C# Script" in the Project window. Files that are not scenes open in the
  default program.
- Scripts in the Inspector, with references to objects.
- FixedUpdate, and keyboard and mouse input in the Game window.
- `WindowDescriptor::show_on_play`; the Game window comes to the front on Play.
- Scenes with objects and components, based on `bevy_ecs`, stored in `.scene`
  files.
- Scene, Game, Hierarchy, Inspector and Project windows.
- Handles for moving, rotating and scaling objects.
- GameObject menu with Empty, Cube, Sphere, Capsule, Cylinder, Plane, Quad,
  Directional Light and Camera.
- Undo and Redo. Play, Pause and Step.
- 3D rendering with colours and a directional light.
- `EditorRegistrar::register_component` and `EditorRegistrar::schedule`.
- `EditorContext::scene`, `scene_mut`, `show_scene`, `is_focused` and `send`.
- `WindowDescriptor::without_margin`.
- A question about unsaved changes before a scene is closed.
- Rotator component in the sample plugin.
- Tabs can be dragged out into OS windows of their own, and moved back with
  "Dock to Main Window".
- Projects: New, Open, Open Recent and Save in the File menu. The last project is
  opened at startup.
- Project Settings window in the Edit menu, with pages for Player, Time, Graphics,
  Physics, Input, Audio, and Tags and Layers. Extensions can add pages.
- `Placement::Floating` and `WindowDescriptor::menu`.
- `theme::property` and `theme::number_field`.
- Editor theme modelled on Unity 2022.3, with the Inter font.
- `EditorWindow::toolbar` for controls above the content of a window.
- Status bar with the latest log message.
- `LogBuffer::last` and `LogBuffer::count`.
- "Close Tab" in the context menu of tabs, and closing with the middle button.
- Documentation index, architecture overview, system registry, coding standards.

### Changed

- Scene files have format version 3, which adds layers.
- New cubes, spheres and other shapes have a collider. Those in existing scenes do not;
  add one with "Add Component".
- The Physics settings and the layers are used.
- Development builds are optimized. The first build takes longer.
- Undo stores and restores only changed objects. The Hierarchy draws only visible rows,
  and the renderer only visible meshes.
- `Scripting::update` is divided into `begin_frame`, `fixed_update`, `send_collisions`
  and `update`.
- Scene files of older versions can still be opened.
- `EditorRegistrar::register_component` returns a `ComponentBuilder`.
- The Input settings are used by scripts.
- The .NET SDK is needed to build the engine with support for scripts.
- Projects have an `Assets` folder. A new project starts with
  `Assets/Scenes/Main.scene`.
- The Time settings are used while playing.
- Frame Stats and Notes are no longer open at startup.
- Numbers are shown without trailing zeros.
- `Editor::ui` takes the host to draw, and `Editor::open_default_windows` is now
  `Editor::start`.
- `Renderer::render` takes a function to call before presenting.
- Informational messages of winit are no longer logged.
- The Console shows icons, message counts and the source below each message.
- The Window menu marks open windows with a check mark.
- Tabs no longer have a close button.

## 0.1.0 – 2026-12-27

- Editor with dockable windows, extensions and a sample plugin.
- Console and Frame Stats windows.
- Vulkan renderer for the editor interface.
