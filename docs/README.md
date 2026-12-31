# Documentation

| Document | Contents |
|---|---|
| [architecture/OVERVIEW.md](architecture/OVERVIEW.md) | Crates, their dependencies, what happens in a frame |
| [SYSTEM_REGISTRY.md](SYSTEM_REGISTRY.md) | Every existing system, where it is and its status |
| [SCRIPTING.md](SCRIPTING.md) | Writing games in C#, differences from Unity |
| [development/CODING_STANDARDS.md](development/CODING_STANDARDS.md) | Rules for code and checks |
| [architecture/0001-editor-window-system.md](architecture/0001-editor-window-system.md) | Decision: editor windows |
| [architecture/0002-ui-and-vulkan-stack.md](architecture/0002-ui-and-vulkan-stack.md) | Decision: UI and Vulkan libraries |
| [architecture/0003-editor-theme.md](architecture/0003-editor-theme.md) | Decision: look of the editor |
| [architecture/0004-multiple-os-windows.md](architecture/0004-multiple-os-windows.md) | Decision: editor windows outside the main window |
| [architecture/0005-projects-and-settings.md](architecture/0005-projects-and-settings.md) | Decision: projects and settings |
| [architecture/0006-scenes-and-components.md](architecture/0006-scenes-and-components.md) | Decision: objects, components, ECS, scene files, Undo, play mode |
| [architecture/0007-drawing-scenes.md](architecture/0007-drawing-scenes.md) | Decision: 3D pictures in editor windows |
| [architecture/0008-csharp-scripts.md](architecture/0008-csharp-scripts.md) | Decision: C# scripts |
| [architecture/0009-physics.md](architecture/0009-physics.md) | Decision: physics, and performance with many objects |
| [architecture/0010-editing-several-objects.md](architecture/0010-editing-several-objects.md) | Decision: selecting and editing several objects |
| [architecture/0011-frame-rate.md](architecture/0011-frame-rate.md) | Decision: measuring the frame rate, V-Sync; how to measure a scene |
| [architecture/0012-assets-and-sprites.md](architecture/0012-assets-and-sprites.md) | Decision: importing images and fonts, sprites, sorting |
| [architecture/0013-user-interfaces.md](architecture/0013-user-interfaces.md) | Decision: canvases, layout, text and reactions to the player |
| [architecture/0014-input.md](architecture/0014-input.md) | Decision: devices, input actions, gamepads |
| [architecture/0015-physics-2d.md](architecture/0015-physics-2d.md) | Decision: 2D physics |
| [architecture/0016-models-and-materials.md](architecture/0016-models-and-materials.md) | Decision: importing models, bones, materials, lights, shadows, sky |
| [architecture/0017-prefabs.md](architecture/0017-prefabs.md) | Decision: prefabs, variants, what is different in instances |
| [architecture/0018-animations.md](architecture/0018-animations.md) | Decision: clips, controllers, playing and editing animations |
| [architecture/0019-presets.md](architecture/0019-presets.md) | Decision: presets and the defaults of a project |
| [architecture/0020-audio.md](architecture/0020-audio.md) | Decision: sounds |
| [architecture/0021-building-games.md](architecture/0021-building-games.md) | Decision: finished games, packs, changing scenes, splash screen |
| [architecture/0022-ui-controls-and-text.md](architecture/0022-ui-controls-and-text.md) | Decision: scroll views, input fields, dropdowns, styles of text, masks, sizes of screens |
| [architecture/0023-humanoids-root-motion-ik.md](architecture/0023-humanoids-root-motion-ik.md) | Decision: animations for other skeletons, root motion, inverse kinematics, nested state machines |
| [../test_projects/README.md](../test_projects/README.md) | Projects for testing features by hand |

The public API is documented in the source. Build it with
`cargo doc --workspace --no-deps --open`.
