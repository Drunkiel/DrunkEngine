# System registry

Check this list and the source before adding a system. Status is one of
*working*, *partial* or *example*.

| System | Location | Entry point | Status |
|---|---|---|---|
| Engine services | `engine_core/src/lib.rs` | `EngineContext` | partial: logging and frame statistics only |
| Logging | `engine_core/src/logging.rs` | `log` macros, `LogBuffer` | working |
| Frame statistics | `engine_core/src/frame_stats.rs` | `FrameStats` | working |
| Projects | `engine_project/src/project.rs` | `Project` | working |
| Project settings | `engine_project/src/settings.rs` | `SettingsSection`, `ProjectSettings` | working |
| Engine settings sections | `engine_project/src/sections.rs` | `PlayerSettings` and others | partial: only Time and Input are used |
| Files in `Assets` | `engine_project/src/assets.rs` | `assets::list`, `create_folder`, `rename`, `delete` | partial: files only, no importing or asset ids |
| Scenes, objects and hierarchy | `engine_scene/src/scene.rs` | `Scene` | working |
| Component types | `engine_scene/src/registry.rs` | `ComponentRegistry` | working |
| Built-in components | `engine_scene/src/components.rs` | `Transform`, `MeshRenderer`, `Camera`, `DirectionalLight` | working |
| Scene files and copies | `engine_scene/src/snapshot.rs` | `SceneSnapshot` | working |
| Templates for new objects | `engine_scene/src/templates.rs` | `ObjectTemplate` | working |
| Built-in meshes | `engine_scene/src/mesh.rs` | `PrimitiveMesh` | working |
| What to draw | `engine_scene/src/render.rs` | `RenderView`, `collect`, `game_view` | working |
| Picking | `engine_scene/src/picking.rs` | `Ray`, `pick` | working: tests every triangle |
| Fields and functions for other languages | `engine_scene/src/interop.rs` | `ComponentField`, `ComponentBuilder::function` | partial: no lists or nested structs |
| Scripts stored in scenes | `engine_scene/src/scripts.rs` | `Scene::scripts`, `ScriptData` | working: one of each class per object |
| Compiling and running scripts | `engine_scripting/src/scripting.rs` | `Scripting` | working |
| Generated C# classes for components | `engine_scripting/src/bindings.rs` | internal | working |
| .NET in the process | `engine_scripting/src/host.rs`, `runtime.rs` | internal | working |
| Functions that C# calls | `engine_scripting/src/native.rs` | internal | working |
| Input of the game | `engine_scripting/src/input.rs` | `GameInput` | partial: keyboard and mouse, no gamepads |
| C# API | `managed/Engine.API` | `MonoBehaviour`, `GameObject` | working |
| Selection, Undo, play mode, open scene | `engine_editor/src/scene_editor.rs` | `EditorContext::scene_mut`, `SceneEditor` | working: one selected object |
| Menu of new objects | `engine_editor/src/object_menu.rs` | `object_menu` | working |
| Editor shell (menu, play bar, status bar, commands) | `engine_editor/src/editor.rs` | `Editor` | working |
| Window interface | `engine_editor/src/window.rs` | `EditorWindow`, `WindowDescriptor` | working |
| Window registry | `engine_editor/src/registry.rs` | `WindowRegistry` | working |
| Window manager, docking and detached windows | `engine_editor/src/manager.rs` | `WindowManager` | partial: the layout is not saved |
| Settings pages | `engine_editor/src/settings.rs` | `SettingsPage`, `EditorRegistrar::register_settings` | working |
| Editor preferences | `engine_editor/src/preferences.rs` | internal | partial: recent projects and their last scenes |
| New and Open Project dialogs | `engine_editor/src/project_dialog.rs` | internal | working |
| Editor extensions | `engine_editor/src/extension.rs` | `EditorExtension` | working: registered at startup |
| Commands and events | `engine_editor/src/context.rs` | `EditorContext`, `EditorEvent` | working |
| Editor theme | `engine_editor/src/theme.rs` | `theme::apply` | working: dark only |
| Vulkan renderer | `engine_renderer/src/renderer.rs` | `Renderer`, `Renderer::for_window` | working |
| 3D scenes in textures | `engine_renderer/src/scene_pass.rs` | `EditorContext::show_scene`, `ViewportFrame` | partial: colour and directional light; no textures, materials or shadows |
| GPU memory | `engine_renderer/src/memory.rs` | internal | partial: one allocation per resource |
| Scene window, camera, handles | `editor_tools/src/scene_view/` | `BuiltinTools` | working |
| Game window | `editor_tools/src/game_view.rs` | `BuiltinTools` | working |
| Hierarchy window | `editor_tools/src/hierarchy.rs` | `BuiltinTools` | working |
| Inspector window | `editor_tools/src/inspector.rs` | `BuiltinTools` | working |
| Controls for reflected values | `editor_tools/src/reflect_ui.rs` | internal | partial: no lists, maps or enum variants with fields |
| Scripts in the Inspector | `editor_tools/src/script_ui.rs` | internal | partial: no lists or own classes as fields |
| Project window | `editor_tools/src/project_browser.rs` | `BuiltinTools` | working |
| Console window | `editor_tools/src/console.rs` | `BuiltinTools` | working |
| Project Settings window | `editor_tools/src/project_settings.rs`, `settings_pages.rs` | `BuiltinTools` | working |
| Frame Stats window | `editor_tools/src/frame_stats.rs` | `BuiltinTools` | working |
| Application and event loop | `editor_app/src/lib.rs` | `EditorApp` | working |
| Notes window, Rotator component and system | `plugins/sample_plugin/src/lib.rs` | `SamplePlugin` | example |

Not implemented: importing assets, textures, materials, shadows, physics,
audio, prefabs, engine plugins without the editor, game runtime.
