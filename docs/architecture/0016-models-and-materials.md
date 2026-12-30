# 0016: Models and materials

Status: accepted

## Models

- `engine_assets::model` reads glTF and GLB (`gltf`), FBX and OBJ with MTL (`ufbx`), and STL
  (own code). All become the same `ModelData`: objects, meshes, materials, images and bones.
- Everything is converted to the axes and units of the engine while reading. glTF is
  mirrored along X, FBX and OBJ are converted by `ufbx`, STL has Z up. FBX files say how
  large their unit is; for OBJ and STL there is "Scale Factor".
- A model file is read when something needs it for the first time, not when the project is
  opened. A damaged file gives an error in the Console and shows nothing.
- Meshes, materials and images in a model have ids made from their names (FNV-1a), so
  scenes stay correct when a file is exported again. Renaming something in the
  modelling program breaks its references.
- Dragging a model into a scene creates normal objects. They are copies: later changes to
  meshes and materials arrive in the scene, new objects and other positions do not.
- Import settings are in the `.meta` file: scale, normals, smoothing angle, colliders, and
  materials that replace those of the model.

`ufbx` is a C library that is compiled during the build, so a C compiler is needed. It was
chosen because there is no complete reader for FBX in Rust, and it also reads old and text
files. Blender's own format needs Blender to read; export glTF from it instead.

## Bones

Bones are objects of the scene. A `SkinnedMeshRenderer` refers to them, and has up to four
of them per vertex. The GPU moves the vertices. Whatever moves the objects moves the mesh:
today scripts and handles, later animations. Animations in files are described in
[0018](0018-animations.md).

## Materials

- A material is a `.mat` file in JSON, or part of a model. There are two shaders, Standard
  and Unlit, and three kinds of surfaces: opaque, cutout and transparent.
- Standard uses the usual model for metal and roughness (GGX), like glTF, Unity and
  Unreal. Images with several maps in one work: occlusion is read from red, roughness from
  green, metallic from blue. Gray images work for each of them too.
- Normal maps have Y up, as in OpenGL. They need no tangents, because the shader derives
  the directions from the texture coordinates.
- `MeshRenderer::materials` has one entry for each part of the mesh. Missing ones use a
  white default material. `color` is multiplied with the material.
- Changes in the Inspector are visible at once and written when the mouse button is
  released. They are not part of Undo.
- In C#, `renderer.material` makes a copy for this object, and `sharedMaterial` does not, as
  in Unity. Unlike in Unity, changes to shared materials are gone after Stop.

## Drawing

`engine_renderer` draws a picture in this order: shadows, opaque meshes, sky, grid,
transparent meshes, sprites and lines.

- **Lights**: any number of directional, point and spot lights. Each pixel calculates all of
  them. An intensity of 1 makes a white surface that faces the light white.
- **Shadows**: only from the first directional light that has them. Four areas behind
  each other have a shadow map each, so shadows near the camera are sharp.
- **Sky**: a component with either three colours or a panorama (HDR, PNG, JPG). It also
  gives light and reflections. They are calculated on the CPU when the sky changes: light
  as spherical harmonics, reflections as six blurred cube maps. Without a sky there is a
  weak even light.
- **Images** are decoded in threads, and get mipmaps on the GPU. Until they are there, the
  colour of the material is shown.
- **Memory**: meshes share buffers of 16 MB. Every image has an allocation of its own.
- Instances with the same mesh and material are one draw call.

Scenes made before (format 3) have no sky, so they look nearly as before, with shadows.

## Limits

- No blend shapes, cameras or lights from files. No glTF files compressed with
  Draco or meshopt, and no WebP or KTX2 images.
- No shadows from point and spot lights. They shine through walls.
- Reflections show the sky, not other objects.
- Transparent objects are sorted by their centre, so ones that go through each other can
  be drawn in the wrong order. They cast no shadows.
- With very many lights, all of them cost time everywhere. Clusters would help.
- Reading a large file blocks the editor for a moment: 1.5 s for an OBJ with a million
  triangles in a development build.
- No own shaders.

## Libraries

| Library | Role |
|---|---|
| `gltf` | Reading glTF and GLB |
| `ufbx` | Reading FBX and OBJ, C code |
| `base64` | Images and data inside of `.gltf` files |
