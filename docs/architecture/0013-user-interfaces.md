# 13. User interfaces of games

## Decision

- Components and names are those of Unity: `Canvas`, `CanvasScaler`, `RectTransform`,
  `Image`, `Text`, `Button`, `Slider`, `Toggle`, `RectMask2D`, layout groups,
  `LayoutElement` and `ContentSizeFitter`.
- Unlike in Unity, `RectTransform` is a component of its own besides `Transform`. The
  rotation and scale of the `Transform` count, its position does not. The Inspector does
  not show it.
- `layout_canvas` calculates where everything is for every picture and stores
  nothing in the scene. Changing the size of a window is therefore not a change of the
  scene, and Undo knows nothing about it.
- A canvas is on the screen, or an object in the world. In the Scene window, canvases
  for the screen are shown with one unit per pixel, starting at the origin, as in
  Unity. Their size is that of the Game window.
- Masks cut off triangles on the CPU. This works for masks that are turned or inside of
  each other, and needs no extra draw calls. They are always rectangles.
- Sliders and toggles only change how other elements are placed: a slider sets the
  anchors of its parts, a toggle hides its checkmark.

## Reactions to the player

- `ui/events.rs` runs once per frame of the game. It finds the element under the pointer,
  lets buttons, sliders and toggles react, and moves the selection for keyboard and
  gamepads. It works without scripts. It does not know devices, only a `UiInput`.
- What happened becomes a list of `UiMessage`s. `UiDispatcher` in C# finds the scripts for
  them: the element itself, or the closest object above it that handles the event, as in
  Unity.
- Colors that fade, the selection and pressed buttons are in the resource `UiState`, which
  exists only while the game runs. They are neither saved nor part of Undo.
- Button, Slider and Toggle repeat the fields of `Selectable` (macro `selectable!`), so
  that the Inspector and scene files need no nested structs. Older scenes get the default
  values.
- Methods chosen in the Inspector are `EventCalls` in the component. They name a script and
  a public method with at most one parameter, or `GameObject.SetActive`.
- An `EventSystem` component is optional. It chooses the first selected element and the
  actions that move the selection.

## Text

`ui/text.rs` places letters and draws each of them once into an image that all
texts share. It starts with 512 x 512 pixels and grows to 4096 x 4096. On the screen,
letters are drawn with the exact size in pixels and placed on whole pixels. In
the world, only a few sizes are used. Plain rectangles use an opaque part
of the same image, so that they are drawn together with text.

Texts are placed again only when they change.

## Limits

- There is no text field for the player, scroll view, dropdown or group of toggles yet.
- Objects in the world without a canvas do not receive pointer events.
- Text has one font, size and colour. Languages that connect letters or are written from
  right to left are not supported.
- Masks with round corners are not possible.
- Buttons whose text is above their image need two draw calls each.
