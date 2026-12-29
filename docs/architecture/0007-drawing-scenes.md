# 7. Drawing scenes

## Decision

- A window calls `EditorContext::show_scene` with a `RenderView`: camera matrices,
  meshes, lines and light. It contains plain data, so windows need no Vulkan and
  the renderer does not see the scene.
- The renderer draws each view to a texture of its own before it draws the
  interface. egui shows the texture like any other picture. Scene and Game can
  therefore be docked, detached and shown at the same time.
- Textures exist only while a window uses them, and are created again when its size
  changes.
- 4x MSAA and a depth buffer. Objects with the same mesh are drawn with one
  instanced call.
- Handles and icons in the Scene window are drawn with egui on top of the picture.
  Grid and outlines are lines in the scene.
- The order is: meshes, grid, sprites and canvases in the world, outlines, canvases on
  the screen. See [0012](0012-assets-and-sprites.md).
- Meshes and sprites outside of the view are left out.

## Colours

Colours are stored as sRGB. Light is calculated in linear space, and the shader
converts the result back. The texture has two formats: it is written as plain sRGB
values, so that lines blend like the interface, and read through an sRGB view,
because `egui-ash-renderer` expects linear values.

## Shaders

Shaders are written in WGSL and compiled to SPIR-V by `naga` during the build. No
Vulkan SDK is needed.

## Limits

- One directional light, no shadows or materials. Only sprites have textures.
- Both sides of every surface are drawn.
- Every resource has its own memory allocation. Use an allocator such as
  `gpu-allocator` before there are many meshes and textures.
