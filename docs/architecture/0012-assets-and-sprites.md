# 12. Assets and sprites

## Decision

- `engine_assets` imports the files in `Assets`: PNG and JPG images, TTF and OTF
  fonts. `AssetLibrary` knows all of them. The editor looks for changes once a second,
  except while the game is playing.
- Every asset has a file next to it with `.meta` added to its name, as in Unity. It
  holds a random id and the import settings. Scenes refer to assets by this id, so files
  can be renamed and moved with their `.meta` file. Put `.meta` files under version
  control. If a file was copied with its `.meta`, one of the two gets a new id.
- An image has one sprite, or several made in the Sprite Editor. A sprite has an id
  within its image that never changes. Slicing again keeps the ids of sprites that cover
  mostly the same pixels.
- Import settings change only when the user presses "Apply", in the Inspector or in
  the Sprite Editor. They are not part of Undo.
- `TextureAsset` never changes. A new one with another `version` takes its place, so
  caches only have to compare versions. Pixels are read when they are needed and
  not kept.
- Shapes such as Square and Circle, and the parts of controls, are drawn by the
  engine (`builtin.rs`). They have fixed ids below 65536.

## Drawing

- `sprites.rs` turns sprites, texts and user interfaces into triangles on the CPU.
  Neighbours in the order with the same image become one draw call. Several sprites in
  one image are therefore faster than several images.
- The order is: sorting layer, order in layer, distance to the camera, place in
  the hierarchy. Sprites are drawn after all meshes. Meshes hide sprites behind them,
  sprites do not hide meshes in front.
- Sprites have no lighting. They blend as sRGB, like in image editors.
- Colours are multiplied by alpha when an image is loaded. Otherwise the colours of
  invisible pixels would show at the edges.
- `engine_renderer/src/textures.rs` uploads images when they are first drawn, and
  removes them after 600 frames without use.

Preparing a picture with `cargo run --example benchmark_2d -p engine_scene`, measured
on one cloud core in a development build:

| Scene | Time |
|---|---|
| 5000 sprites | 2.5 ms |
| 20 000 sprites | 11.6 ms |
| 1000 buttons with text | 3 ms |

## Limits

- No mipmaps, so images that are drawn much smaller than they are can flicker.
- Images are not packed into atlases. Put sprites that are drawn together into one
  file.
- Tiled sprites ignore their border.
- No 2D physics, animation of sprites, or tilemaps yet. Meshes cannot use images.

## Libraries

| Library | Role |
|---|---|
| `image` | Reading PNG and JPG, making images smaller |
| `ab_glyph` | Reading fonts and drawing letters |

Both were in `Cargo.lock` before, because libraries for windows use them.
