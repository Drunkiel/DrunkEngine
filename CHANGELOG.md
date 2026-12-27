# Changelog

## Unreleased

### Added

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

- Scene files have format version 2. Older files can still be opened.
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
