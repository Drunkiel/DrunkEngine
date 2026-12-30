# 7. Drawing scenes

## Decision

- A window calls `EditorContext::show_scene` with a `RenderView`: camera matrices,
  meshes, materials, lines and lights. It contains plain data, so windows need no Vulkan and
  the renderer does not see the scene.
- The renderer draws each view to a texture of its own before it draws the
  interface. egui shows the texture like any other picture. Scene and Game can
  therefore be docked, detached and shown at the same time.
- Textures exist only while a window uses them, and are created again when its size
  changes.
- 4x MSAA and a depth buffer. Objects with the same mesh and material are drawn with one
  instanced call.
- Handles and icons in the Scene window are drawn with egui on top of the picture.
  Grid and outlines are lines in the scene.
- The order is: shadows, opaque meshes, sky, grid, transparent meshes, sprites and canvases in the world, outlines, canvases on
  the screen. See [0012](0012-assets-and-sprites.md) and
  [0016](0016-models-and-materials.md).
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

- Those of lights, shadows and materials are in [0016](0016-models-and-materials.md).
- Meshes share memory, but every image has its own allocation. Use an allocator such as
  `gpu-allocator` before there are thousands of images.
