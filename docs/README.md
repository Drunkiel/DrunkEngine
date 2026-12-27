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

The public API is documented in the source. Build it with
`cargo doc --workspace --no-deps --open`.
