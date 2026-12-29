# System registry

Check this list and the source before adding a system. Status is one of
*working*, *partial* or *example*.

| System | Location | Entry point | Status |
|---|---|---|---|
| Engine services | `engine_core/src/lib.rs` | `EngineContext` | partial: logging and frame statistics only |
| Logging | `engine_core/src/logging.rs` | `log` macros, `LogBuffer` | working |
| Time spent in the editor per frame | `engine_core/src/frame_stats.rs` | `FrameStats` | working |
| Frame rate of the game | `engine_core/src/frame_rate.rs` | `FrameRate`, `SceneEditor::frame_rate` | working |
| Projects | `engine_project/src/project.rs` | `Project` | working |
| Project settings | `engine_project/src/settings.rs` | `SettingsSection`, `ProjectSettings` | working |
| Engine settings sections | `engine_project/src/sections.rs` | `PlayerSettings` and others | partial: Player, Audio, anti-aliasing and tags are not used |
| Files in `Assets` | `engine_project/src/assets.rs` | `assets::list`, `create_folder`, `rename`, `delete` | working |
| Images, sprites, fonts and input actions of a project | `engine_assets/src/library.rs` | `AssetLibrary`, `TextureAsset`, `Assets` in the world | partial: PNG, JPG, TTF, OTF, input actions |
| Slicing images | `engine_assets/src/slicing.rs` | `slicing::automatic`, `Grid` | working |
| Sprites of the engine | `engine_assets/src/builtin.rs` | `BuiltinSprite` | working |
| Scenes, objects and hierarchy | `engine_scene/src/scene.rs` | `Scene` | working |
| Component types | `engine_scene/src/registry.rs` | `ComponentRegistry` | working |
| Built-in components | `engine_scene/src/components.rs` | `Transform`, `MeshRenderer`, `Camera`, `DirectionalLight` | working |
| Physics components | `engine_scene/src/physics.rs` | `Rigidbody`, `BoxCollider`, `HingeJoint` and others, `Collider` | working: mesh colliders only for built-in meshes |
| Layers | `engine_scene/src/object.rs` | `GameObject::layer`, `Scene::set_layer` | working |
| References between objects in components | `engine_scene/src/object.rs` | `ObjectReference`, `RequiredComponent` | working |
| Which objects were created, removed or moved | `engine_scene/src/changes.rs` | `StructureChanges` | working |
| Scene files and copies | `engine_scene/src/snapshot.rs` | `SceneSnapshot`, `SnapshotCache` | working |
| Templates for new objects | `engine_scene/src/templates.rs` | `ObjectTemplate` | working |
| Copies of objects with their children | `engine_scene/src/scene.rs` | `Scene::copy`, `Scene::paste`, `ObjectCopy` | working |
| Built-in meshes | `engine_scene/src/mesh.rs` | `PrimitiveMesh` | working |
| References to sprites and fonts, sorting layers | `engine_scene/src/assets.rs` | `SpriteReference`, `FontReference`, `SortingLayers` | working |
| Sprites, and triangles for sprites and user interfaces | `engine_scene/src/sprites.rs` | `SpriteRenderer`, `outlines` | working |
| Components of user interfaces | `engine_scene/src/ui/mod.rs` | `Canvas`, `RectTransform`, `Button` and others | partial: no text fields, scroll views or dropdowns |
| Reactions of user interfaces to the player | `engine_scene/src/ui/events.rs` | `events::update`, `UiState`, `UiMessage` | working |
| Event System and Player Input components | `engine_scene/src/input.rs` | `EventSystem`, `PlayerInput` | working: one player |
| Layout of user interfaces | `engine_scene/src/ui/layout.rs` | `layout_canvas` | working |
| Text | `engine_scene/src/ui/text.rs` | `TextCache` | partial: one style per text, left to right |
| What to draw | `engine_scene/src/render.rs` | `RenderView`, `collect`, `game_view`, `Frustum` | working |
| Picking | `engine_scene/src/picking.rs` | `Ray`, `pick`, `pick_rect` | working |
| Fields and functions for other languages | `engine_scene/src/interop.rs` | `ComponentField`, `ComponentBuilder::function`, `world_function` | partial: no lists or nested structs |
| Scripts stored in scenes | `engine_scene/src/scripts.rs` | `Scene::scripts`, `ScriptData` | working: one of each class per object |
| Physics simulation | `engine_physics/src/physics.rs` | `Physics` | working |
| Raycasts and other physics queries | `engine_physics/src/queries.rs` | `Physics::raycast`, `overlap_sphere` and others | working |
| Benchmark for sprites and user interfaces | `engine_scene/examples/benchmark_2d.rs` | `cargo run --example benchmark_2d -p engine_scene` | working |
| Collision messages | `engine_physics/src/events.rs` | `CollisionMessage` | working: one contact point |
| Benchmark for many objects | `engine_physics/examples/benchmark.rs` | `cargo run --example benchmark` | working |
| Compiling and running scripts | `engine_scripting/src/scripting.rs` | `Scripting` | working |
| Generated C# classes for components | `engine_scripting/src/bindings.rs` | internal | working |
| C# classes for physics | `engine_scripting/src/physics.cs` | `Physics`, `Collision`, `Collider` | working |
| .NET in the process | `engine_scripting/src/host.rs`, `runtime.rs` | internal | working |
| Functions that C# calls | `engine_scripting/src/native.rs` | internal | working |
| Input of the game | `engine_input/src/system.rs` | `InputSystem` | working: keyboard, mouse, gamepads |
| Kinds of devices and their controls | `engine_input/src/controls.rs`, `devices.rs` | `DeviceLayout`, `Devices` | working |
| Files with input actions | `engine_input/src/asset.rs` | `ActionAsset` | working: format of Unity |
| Actions, processors and interactions | `engine_input/src/actions.rs`, `processors.rs`, `interactions.rs` | internal | partial: Hold, Tap, MultiTap |
| Gamepads | `engine_input/src/gamepads.rs` | `Gamepads` | working in tests with simulated devices, not yet tried with a real one |
| Keys as numbers, for `Input.GetKey` | `engine_input/src/keys.rs` | `GameInput`, `KeySet` | working |
| Generated C# classes for input actions | `engine_scripting/src/input_class.rs` | internal | working |
| C# classes for user interfaces and Player Input | `engine_scripting/src/ui.cs` | `Selectable`, `EventSystem`, `PlayerInput` | working |
| C# API | `managed/Engine.API` | `MonoBehaviour`, `GameObject` | working |
| Input actions in C#, choosing keys | `managed/Engine.API/InputActions.cs`, `InputRebinding.cs` | `InputAction`, `PerformInteractiveRebinding` | working |
| Events of user interfaces in C# | `managed/Engine.API/EventHandlers.cs`, `Internal/UiDispatcher.cs` | `IPointerClickHandler`, `UnityEvent` | working |
| Values kept between games | `managed/Engine.API/PlayerPrefs.cs` | `PlayerPrefs` | working |
| Selection, copy and paste, grids, Undo, play mode, open scene | `engine_editor/src/scene_editor.rs` | `EditorContext::scene_mut`, `SceneEditor` | working |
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
| 3D scenes in textures | `engine_renderer/src/scene_pass.rs` | `EditorContext::show_scene`, `ViewportFrame` | partial: colour and directional light; no materials or shadows |
| Number of drawn objects and triangles | `engine_renderer/src/scene_pass.rs` | `RenderStats`, `EditorContext::render_stats` | working |
| Textures of sprites on the GPU | `engine_renderer/src/textures.rs` | internal | partial: no mipmaps |
| GPU memory | `engine_renderer/src/memory.rs` | internal | partial: one allocation per resource |
| Scene window, camera, handles | `editor_tools/src/scene_view/` | `BuiltinTools` | working |
| Handles for elements of user interfaces | `editor_tools/src/scene_view/rect_tool.rs` | internal | working |
| Outlines of colliders and joints | `editor_tools/src/scene_view/colliders.rs` | internal | working |
| Game window | `editor_tools/src/game_view.rs` | `BuiltinTools` | working |
| Hierarchy window | `editor_tools/src/hierarchy.rs` | `BuiltinTools` | working |
| Inspector window | `editor_tools/src/inspector.rs` | `BuiltinTools` | working |
| What selected objects have in common | `editor_tools/src/shared.rs` | internal | working |
| Duplicate as Grid window | `editor_tools/src/grid_copies.rs` | `BuiltinTools` | working |
| Shortcuts for selected objects | `editor_tools/src/shortcuts.rs` | internal | working |
| Controls for reflected values | `editor_tools/src/reflect_ui.rs` | internal | partial: no lists, maps or enum variants with fields; references are in `inspector.rs` |
| Scripts in the Inspector | `editor_tools/src/script_ui.rs` | internal | partial: no lists or own classes as fields |
| Rect Transform in the Inspector | `editor_tools/src/rect_ui.rs` | internal | working |
| Import settings in the Inspector | `editor_tools/src/texture_ui.rs` | `SceneEditor::select_asset` | working: images only |
| Input Actions window | `editor_tools/src/input_actions.rs` | `BuiltinTools` | working |
| Player Input and input actions in the Inspector | `editor_tools/src/input_ui.rs` | internal | working |
| Methods called by controls, in the Inspector | `editor_tools/src/event_ui.rs` | internal | working |
| Sprite Editor window | `editor_tools/src/sprite_editor.rs` | `BuiltinTools` | working |
| Fields for sprites, fonts and input actions | `editor_tools/src/asset_fields.rs` | internal | working |
| Images in the interface of the editor | `editor_tools/src/thumbnails.rs` | internal | working |
| Project window | `editor_tools/src/project_browser.rs` | `BuiltinTools` | working |
| Console window | `editor_tools/src/console.rs` | `BuiltinTools` | working |
| Project Settings window | `editor_tools/src/project_settings.rs`, `settings_pages.rs` | `BuiltinTools` | working |
| Frame Stats window | `editor_tools/src/frame_stats.rs` | `BuiltinTools` | working |
| Application and event loop | `editor_app/src/lib.rs` | `EditorApp` | working |
| Notes window, Rotator component and system | `plugins/sample_plugin/src/lib.rs` | `SamplePlugin` | example |

Projects for testing by hand are listed in
[test_projects/README.md](../test_projects/README.md).

Not implemented: importing models and audio, materials, shadows, several players with
a device each, 2D physics, sprite animation, tilemaps, tags,
character controllers, prefabs, engine plugins without the editor, game runtime.
