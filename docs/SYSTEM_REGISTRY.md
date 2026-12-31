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
| Engine settings sections | `engine_project/src/sections.rs` | `PlayerSettings` and others | partial: anti-aliasing and tags are not used |
| Files in folders or packs | `engine_project/src/storage.rs` | `storage::read`, `mount`, `write_pack` | working |
| Running a game, changing scenes | `engine_game/src/game.rs`, `clock.rs` | `Game`, `FrameClock` | working |
| Components and systems for the editor and games | `engine_game/src/plugin.rs` | `GamePlugin` | working |
| Splash screen | `engine_game/src/splash.rs` | `Splash`, `SplashSettings` | working |
| Building games | `engine_build/src/lib.rs`, `player.rs` | `BuildTask`, `EditorCommand::BuildGame` | partial: only for the system of the editor; Windows was not tried |
| Finished games | `player/game_player/src/app.rs` | `game_player` | working |
| C# classes for the game and its scenes | `managed/Engine.API/Application.cs`, `SceneManager.cs` | `Application`, `SceneManager` | working |
| Files in `Assets` | `engine_project/src/assets.rs` | `assets::list`, `create_folder`, `rename`, `delete` | working |
| Images, sprites, fonts, models, materials, prefabs and input actions of a project | `engine_assets/src/library.rs` | `AssetLibrary`, `TextureAsset`, `Assets` in the world | partial: PNG, JPG, BMP, TGA, HDR, TTF, OTF, input actions, models, sounds |
| Importing models | `engine_assets/src/model/` | `ModelAsset`, `ModelData`, `ModelSettings` | partial: glTF, GLB, FBX, OBJ, STL with bones and animations; no blend shapes |
| Animation clips, curves | `engine_assets/src/animation/` | `AnimationClip`, `Curve`, `ClipReference` | working |
| Animator controllers | `engine_assets/src/animation/controller.rs` | `ControllerData`, `StateMachine`, `ControllerAsset` | partial: no synchronized layers |
| Persons: bones by name, T-pose | `engine_assets/src/animation/humanoid.rs` | `Avatar`, `HumanBone`, `AvatarSettings`, `AssetLibrary::avatar` | partial: no muscles |
| Reading sounds | `engine_assets/src/audio.rs` | `AudioClipAsset`, `AudioData` | working: whole files in memory |
| Files with presets | `engine_assets/src/preset.rs` | `PresetData`, `ImportSettings` | working |
| Materials | `engine_assets/src/material.rs` | `MaterialAsset`, `MaterialData` | working: Standard and Unlit; no own shaders |
| Meshes, built-in meshes | `engine_assets/src/mesh.rs` | `MeshData`, `PrimitiveMesh` | working |
| Slicing images | `engine_assets/src/slicing.rs` | `slicing::automatic`, `Grid` | working |
| Sprites of the engine | `engine_assets/src/builtin.rs` | `BuiltinSprite` | working |
| Scenes, objects and hierarchy | `engine_scene/src/scene.rs` | `Scene` | working |
| Component types | `engine_scene/src/registry.rs` | `ComponentRegistry` | working |
| Built-in components | `engine_scene/src/components.rs` | `Transform`, `MeshRenderer`, `SkinnedMeshRenderer`, `Camera`, `DirectionalLight`, `PointLight`, `SpotLight` | working |
| Physics components | `engine_scene/src/physics.rs` | `Rigidbody`, `BoxCollider`, `HingeJoint` and others, `Collider` | working |
| 2D physics components | `engine_scene/src/physics_2d.rs` | `Rigidbody2D`, `BoxCollider2D` and others, `Placement2D` | partial: boxes, circles and capsules; no joints or effectors |
| Layers | `engine_scene/src/object.rs` | `GameObject::layer`, `Scene::set_layer` | working |
| References between objects in components | `engine_scene/src/object.rs` | `ObjectReference`, `RequiredComponent` | working |
| Which objects were created, removed or moved | `engine_scene/src/changes.rs` | `StructureChanges` | working |
| Scene files and copies | `engine_scene/src/snapshot.rs` | `SceneFile`, `SceneSnapshot`, `SnapshotCache` | working |
| Templates for new objects | `engine_scene/src/templates.rs` | `ObjectTemplate` | working |
| Copies of objects with their children | `engine_scene/src/scene.rs` | `Scene::copy`, `Scene::paste`, `ObjectCopy` | working |
| Meshes and materials of objects | `engine_scene/src/meshes.rs` | `mesh_of`, `materials_of`, `set_material` | working |
| Objects of a model, bones | `engine_scene/src/models.rs` | `create`, `bone_lines` | working |
| Prefabs, variants, differences of instances | `engine_scene/src/prefabs/` | `Scene::instantiate_prefab`, `refresh_prefabs`, `prefab_differences` | working |
| Animator component, values that can be animated | `engine_scene/src/animation.rs` | `Animator`, `AnimatedField`, `animated_values` | working |
| Values of components as presets | `engine_scene/src/presets.rs` | `Scene::preset_values`, `use_preset` | working |
| Audio Source and Audio Listener components | `engine_scene/src/audio.rs` | `AudioSource`, `AudioListener` | working |
| Playing sounds | `engine_audio/src/sources.rs`, `mixer.rs`, `output.rs` | `Audio`, `Mixer`, `AudioOutput` | partial: no Doppler or streaming |
| Groups of sounds with effects | `engine_audio/src/bus.rs`, `engine_project/src/sections.rs` | `MixerSettings`, `Audio::set_group_value`, `Mixer::set_groups` | working |
| Playing animations | `engine_animation/src/animators.rs`, `instance.rs` | `Animators`, `AnimationOutput` | partial: root motion only from the first layer, no blend shapes |
| Animations for other skeletons | `engine_animation/src/retarget.rs`, `prepare.rs` | internal | working |
| Root motion of clips | `engine_animation/src/root.rs` | `RootMotion`, `ObjectMotion` | working |
| Applying root motion, ground for feet | `engine_game/src/animation.rs`, `engine_physics/src/root_motion.rs` | `Movement` | working |
| Inverse kinematics | `engine_scene/src/ik.rs`, `engine_animation/src/ik/` | `TwoBoneIK`, `LookAtIK`, `ChainIK`, `FootIK`, `Ik` | partial: only while the game runs |
| Clips at a time without a game | `engine_animation/src/preview.rs` | `ClipPreview` | working |
| Benchmark for animations | `engine_animation/examples/benchmark.rs` | `cargo run --release --example benchmark -p engine_animation` | working |
| Sky | `engine_scene/src/sky.rs` | `Sky` | working: one per scene |
| References to assets, materials changed by scripts, sorting layers | `engine_scene/src/assets.rs` | `SpriteReference`, `MeshReference`, `MaterialReference`, `RuntimeMaterials`, `SortingLayers` | working |
| Sprites, and triangles for sprites and user interfaces | `engine_scene/src/sprites.rs` | `SpriteRenderer`, `outlines` | working |
| Components of user interfaces | `engine_scene/src/ui/mod.rs` | `Canvas`, `RectTransform`, `Button` and others | partial: no groups of toggles |
| Reactions of user interfaces to the player, navigation | `engine_scene/src/ui/events.rs` | `events::update`, `UiState`, `UiMessage`, `neighbors` | working |
| Writing in input fields | `engine_scene/src/ui/events/editing.rs` | `TextEvent`, `UiState::edit` | partial: no Undo |
| Scroll views | `engine_scene/src/ui/events/scrolling.rs` | `ScrollRect`, `Scrollbar` | working |
| Lists of dropdowns | `engine_scene/src/ui/events/dropdown.rs` | `Dropdown` | working |
| Keyboard on the screen | `engine_scene/src/ui/events/keyboard.rs` | internal | working |
| Event System and Player Input components | `engine_scene/src/input.rs` | `EventSystem`, `PlayerInput` | working: one player |
| Layout of user interfaces | `engine_scene/src/ui/layout.rs` | `layout_canvas` | working |
| Text | `engine_scene/src/ui/text.rs` | `TextCache` | partial: only from left to right, no joined letters |
| Tags in texts | `engine_scene/src/ui/markup.rs` | internal | working |
| What to draw | `engine_scene/src/render.rs` | `RenderView`, `collect`, `game_view`, `Frustum` | working |
| Picking | `engine_scene/src/picking.rs` | `Ray`, `pick`, `pick_rect` | working |
| Fields and functions for other languages | `engine_scene/src/interop.rs` | `ComponentField`, `ComponentBuilder::function`, `world_function` | partial: no lists or nested structs |
| Scripts stored in scenes | `engine_scene/src/scripts.rs` | `Scene::scripts`, `ScriptData` | working: one of each class per object |
| Physics simulation | `engine_physics/src/physics.rs` | `Physics` | working |
| Raycasts and other physics queries | `engine_physics/src/queries.rs` | `Physics::raycast`, `overlap_sphere` and others | working |
| 2D physics simulation | `engine_physics/src/two_d/mod.rs` | `Physics2D` | working |
| Raycasts and other 2D physics queries | `engine_physics/src/two_d/queries.rs` | `Physics2D::cast`, `cast_all`, `overlap` | working |
| Benchmark for 2D physics | `engine_physics/examples/benchmark_physics_2d.rs` | `cargo run --example benchmark_physics_2d -p engine_physics` | working |
| Benchmark for sprites and user interfaces | `engine_scene/examples/benchmark_2d.rs` | `cargo run --example benchmark_2d -p engine_scene` | working |
| Collision messages | `engine_physics/src/events.rs` | `CollisionMessage` | working: one contact point |
| Benchmark for many objects | `engine_physics/examples/benchmark.rs` | `cargo run --example benchmark` | working |
| Compiling and running scripts | `engine_scripting/src/scripting.rs` | `Scripting` | working |
| Generated C# classes for components | `engine_scripting/src/bindings.rs` | internal | working |
| C# classes for physics | `engine_scripting/src/physics.cs` | `Physics`, `Collision`, `Collider` | working |
| C# classes for 2D physics | `engine_scripting/src/physics_2d.cs` | `Physics2D`, `Collision2D`, `Collider2D` | working |
| .NET in the process | `engine_scripting/src/host.rs`, `runtime.rs` | internal | working |
| Functions that C# calls | `engine_scripting/src/native.rs` | internal | working |
| Input of the game | `engine_input/src/system.rs` | `InputSystem` | working: keyboard, mouse, gamepads |
| Kinds of devices and their controls | `engine_input/src/controls.rs`, `devices.rs` | `DeviceLayout`, `Devices` | working |
| Files with input actions | `engine_input/src/asset.rs` | `ActionAsset` | working: format of Unity |
| Actions, processors and interactions | `engine_input/src/actions.rs`, `processors.rs`, `interactions.rs` | internal | partial: Hold, Tap, MultiTap |
| Gamepads | `engine_input/src/gamepads.rs` | `Gamepads` | working: no rumble |
| Keys as numbers, for `Input.GetKey` | `engine_input/src/keys.rs` | `GameInput`, `KeySet` | working |
| Generated C# classes for input actions | `engine_scripting/src/input_class.rs` | internal | working |
| C# classes for user interfaces and Player Input | `engine_scripting/src/ui.cs` | `Selectable`, `EventSystem`, `PlayerInput` | working |
| C# classes for sounds | `engine_scripting/src/audio.cs`, `managed/Engine.API/Audio.cs` | `AudioSource`, `AudioClip`, `AudioMixer` | working |
| C# class for Animators | `engine_scripting/src/animation.cs`, `managed/Engine.API/Animation.cs` | `Animator`, `AnimatorStateInfo`, `AnimationEvent`, `HumanBodyBones`, `AvatarIKGoal` | working |
| C# classes for lights | `engine_scripting/src/rendering.cs` | `Light` | working |
| Materials, meshes and models in C# | `managed/Engine.API/Materials.cs`, `Renderer.cs`, `Prefab.cs` | `Material`, `Mesh`, `Model`, `Prefab`, `Renderer` | partial: meshes cannot be created |
| C# API | `managed/Engine.API` | `MonoBehaviour`, `GameObject` | working |
| Input actions in C#, choosing keys | `managed/Engine.API/InputActions.cs`, `InputRebinding.cs` | `InputAction`, `PerformInteractiveRebinding` | working |
| Events of user interfaces in C# | `managed/Engine.API/EventHandlers.cs`, `Internal/UiDispatcher.cs` | `IPointerClickHandler`, `UnityEvent` | working |
| Values kept between games | `managed/Engine.API/PlayerPrefs.cs` | `PlayerPrefs` | working |
| Selection, copy and paste, grids, Undo, play mode, open scene | `engine_editor/src/scene_editor.rs` | `EditorContext::scene_mut`, `SceneEditor` | working |
| Editing prefabs, Apply and Revert | `engine_editor/src/prefab_stage.rs` | `SceneEditor::create_prefab`, `create_instance`, `EditorCommand::OpenPrefab` | working |
| Clip that is edited, preview, recording | `engine_editor/src/animation_session.rs` | `SceneEditor::open_animation`, `AnimationSession`, `create_clip` | working |
| Presets of the project | `engine_editor/src/presets.rs` | `SceneEditor::preset_of`, `use_preset`, `reset_script` | working |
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
| Editor theme | `engine_editor/src/theme.rs`, `theme/palette.rs` | `theme::apply`, `theme::kind` | working: dark only |
| Parts of editor windows | `engine_editor/src/theme/widgets.rs` | `theme::section`, `theme::list_row`, `theme::icon_button` and others | working |
| Icons | `engine_editor/src/theme/icons.rs` | `theme::icons`, `Icon`, `WindowDescriptor::icon` | working |
| Icons of components and objects | `engine_editor/src/object_icons.rs` | `component_icon`, `object_icon` | partial: components of plugins have a common icon |
| Vulkan renderer | `engine_renderer/src/renderer.rs` | `Renderer`, `Renderer::for_window` | working |
| 3D scenes in textures | `engine_renderer/src/scene_pass.rs`, `pipelines.rs`, `shaders/scene.wgsl` | `EditorContext::show_scene`, `ViewportFrame` | working |
| Shadows | `engine_renderer/src/shadows.rs` | `GraphicsSettings::shadows` | partial: one directional light |
| Light and reflections of the sky | `engine_renderer/src/environment.rs` | internal | working |
| Meshes and materials on the GPU | `engine_renderer/src/meshes.rs`, `materials.rs`, `uploads.rs` | internal | working |
| Number of drawn objects and triangles | `engine_renderer/src/scene_pass.rs` | `RenderStats`, `EditorContext::render_stats` | working |
| Textures of sprites on the GPU | `engine_renderer/src/textures.rs` | internal | partial: no mipmaps |
| GPU memory | `engine_renderer/src/memory.rs` | internal | partial: shared for meshes, one allocation per image |
| Scene window, camera, handles | `editor_tools/src/scene_view/` | `BuiltinTools` | working |
| Handles for elements of user interfaces | `editor_tools/src/scene_view/rect_tool.rs` | internal | working |
| Outlines of colliders and joints | `editor_tools/src/scene_view/colliders.rs` | internal | working |
| Game window, sizes of screens | `editor_tools/src/game_view.rs` | `BuiltinTools` | working |
| Hierarchy window, search by name | `editor_tools/src/hierarchy.rs` | `BuiltinTools` | working |
| Inspector window | `editor_tools/src/inspector.rs` | `BuiltinTools` | working |
| What selected objects have in common | `editor_tools/src/shared.rs` | internal | working |
| Duplicate as Grid window | `editor_tools/src/grid_copies.rs` | `BuiltinTools` | working |
| Shortcuts for selected objects | `editor_tools/src/shortcuts.rs` | internal | working |
| Controls for reflected values | `editor_tools/src/reflect_ui.rs` | internal | partial: no lists, maps or enum variants with fields; references are in `inspector.rs` |
| Scripts in the Inspector | `editor_tools/src/script_ui.rs` | internal | partial: no lists or own classes as fields |
| Rect Transform in the Inspector | `editor_tools/src/rect_ui.rs` | internal | working |
| Import settings of images in the Inspector | `editor_tools/src/texture_ui.rs` | `SceneEditor::select_asset` | working |
| Import settings of models, materials of objects | `editor_tools/src/model_ui.rs` | internal | working |
| Materials in the Inspector | `editor_tools/src/material_ui.rs` | internal | working: without Undo |
| Small 3D pictures in the Inspector | `editor_tools/src/preview.rs` | internal | working |
| Animation window | `editor_tools/src/animation_window/` | `BuiltinTools` | working |
| Animator window | `editor_tools/src/animator_window/` | `BuiltinTools` | working |
| Avatar window | `editor_tools/src/avatar_window.rs` | `BuiltinTools` | working |
| Settings of fonts in the Inspector | `editor_tools/src/font_ui.rs` | `SceneEditor::set_font_settings` | working |
| Sounds in the Inspector | `editor_tools/src/audio_ui.rs` | `SceneEditor::preview_sound` | working |
| Audio Mixer window and page of the settings | `editor_tools/src/audio_mixer.rs` | `BuiltinTools` | working |
| Presets in the Inspector and the project settings | `editor_tools/src/preset_ui.rs` | internal | working |
| Input Actions window | `editor_tools/src/input_actions.rs` | `BuiltinTools` | working |
| Player Input and input actions in the Inspector | `editor_tools/src/input_ui.rs` | internal | working |
| Methods called by controls, in the Inspector | `editor_tools/src/event_ui.rs` | internal | working |
| Sprite Editor window | `editor_tools/src/sprite_editor.rs` | `BuiltinTools` | working |
| Fields for assets, dropping them | `editor_tools/src/asset_fields.rs` | `released` | working |
| Images in the interface of the editor | `editor_tools/src/thumbnails.rs` | internal | working |
| Project window | `editor_tools/src/project_browser.rs` | `BuiltinTools` | working |
| Prefabs in the Inspector | `editor_tools/src/prefab_ui.rs` | internal | working |
| Console window, details of a message | `editor_tools/src/console.rs` | `BuiltinTools` | working |
| Project Settings window | `editor_tools/src/project_settings.rs`, `settings_pages.rs` | `BuiltinTools` | working |
| Build Settings window | `editor_tools/src/build_settings.rs` | `BuiltinTools` | working |
| Splash Screen page | `editor_tools/src/splash_ui.rs` | `BuiltinTools` | working |
| Frame Stats window | `editor_tools/src/frame_stats.rs` | `BuiltinTools` | working |
| Application and event loop | `editor_app/src/lib.rs` | `EditorApp` | working |
| Notes window, Rotator component and system | `plugins/sample_plugin/src/lib.rs` | `SamplePlugin` | example |

Projects for testing by hand are listed in
[test_projects/README.md](../test_projects/README.md).

Not implemented: recording of sounds, snapshots of the Audio Mixer, shadows of point and spot lights, own shaders,
several players with a device each, polygon and edge colliders and joints for 2D physics,
tilemaps, tags, character controllers, building games for other systems, icons of games,
several scenes at once.
