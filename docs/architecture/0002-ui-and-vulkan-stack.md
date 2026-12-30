# 2. UI and Vulkan libraries

## Decision

| Library | Version | Role |
|---|---|---|
| `ash` | 0.38 | Vulkan bindings |
| `winit` | 0.30 | OS window and input |
| `egui`, `egui-winit` | 0.36 | Interface and its input |
| `egui_dock` | 0.21.1 | Docking |
| `egui-ash-renderer` | 0.13 | Draws egui with Vulkan |

For drawing scenes see [0007](0007-drawing-scenes.md) and [0016](0016-models-and-materials.md).

egui 0.36 is not the newest release. It is the newest one that
`egui-ash-renderer` supported when this was written (December 2026). Before
upgrading, check that `egui_dock` and `egui-ash-renderer` both support the same
egui version, then change all four together.

## Renderer choices

- **Render pass** instead of dynamic rendering: works on Vulkan 1.1 without
  optional features. Scenes use one as well.
- **One frame in flight**: once the previous frame has finished, the GPU uses
  nothing, so textures can be replaced or freed safely. The cost is that the CPU
  and GPU do not work in parallel. Revisit when scenes become slow to draw.
- **One device** shared by the renderers of all OS windows.
- **One queue** for graphics and presentation. Devices without such a queue are
  rejected.
- **Redraw on demand**: the editor sleeps when nothing changes.
- **Non-sRGB window format** if available, because egui blends in gamma space.

`engine_renderer` depends on egui to draw the editor interface. Move that part
out before the game runtime starts using the renderer, so that games do not
include egui.
