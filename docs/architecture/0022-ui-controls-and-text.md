# 22. Controls, text and masks of user interfaces

Extends [0013](0013-user-interfaces.md).

## Controls

- `Scrollbar`, `InputField`, `Dropdown` and `ScrollRect` follow those of Unity. The first three
  are controls like `Button`, made with the macro `selectable!`.
- What the player does lives in `UiState`, as before: the caret and selection of a field, the
  speed of scrolled contents, what is open. The scene only gets the result: `text`, `value`, and
  the `anchored_position` of the content.
- A field does not write into its `Text`. While drawing, `Layout::texts` replaces what the text
  shows, and adds the caret and the selection. The same is done for the caption of a dropdown.
- `UiInput::text` has what was typed, with keys such as Backspace. `InputReader` makes it from the
  events of the window, so the layout of the keyboard and the clipboard work. While a field is
  edited, keys do not move the selection. Scripts still see them.
- An open list and the keyboard on the screen are objects of the scene, made when they are needed
  and removed afterwards. They are drawn and clicked like everything else. `UiState::popup` places
  them in front of their canvas, without masks, and confines the selection to them.
- A list is a copy of the template of its dropdown, so its look can be changed in the editor. The
  first Toggle in it is repeated for every option.
- The options of a dropdown are the lines of one text, because components have no lists that
  scripts can use.

## Selection without a mouse

- The next control is the closest one in a direction, on any canvas on the screen. `Explicit`
  chooses it by hand, and `wrap_around` goes on at the other end. The Scene window draws arrows
  for the selected control, calculated by the same code.
- Controls that a scroll view hides are only found from inside of the same view, which then
  scrolls to them.
- The keyboard on the screen opens only when a field was submitted with a gamepad.
- `EventSystem::select_automatically` is off, because the same stick usually moves the player.

## Text

- `ui/markup.rs` turns tags into styles of single letters. `TextLayout` has a font, size and color
  for every letter, and a place for the caret before each of them.
- A font names its bold and italic font and those that replace it, in its `.meta` file. Without
  them, letters are made thicker in the image of all letters, and tilted while drawing. Inter
  is the last replacement of every font.
- An outline is the same letter, made thicker by up to 8 pixels in the image and drawn
  behind. Thicker lines are drawn with fewer pixels.
- "Best Fit" looks for the largest whole size between two limits. Results are remembered like
  other layouts.

## Masks

- `RectMask2D` stays a list of planes. With `softness`, triangles are divided where the opacity
  begins to change, and each corner gets its own alpha. This needs no shader.
- `Mask` uses the alpha of an image, also of a sliced one. Triangles are divided at the pieces of
  that image, and every corner knows its place in it. The shader multiplies both. A stencil
  buffer would need more passes and has hard edges.

## Sizes of screens

- `CanvasScaler::screen_match_mode` has `Expand` and `Shrink`. `AspectRatioFitter` keeps
  proportions. `SafeArea` leaves margins and limits the width on very wide screens; its values are
  chosen, since computers do not report such an area.
- The Game window can show the game for a certain screen. `EditorContext::scaled_scene_shape`
  draws a picture with another number of pixels than the window has.

## Limits

- An element is masked by the shape of only one image, the closest one. The rectangles of masks
  further up still count. Clicks look only at rectangles.
- `Outline` and `Shadow` of an image multiply its colors, so a white outline of a dark image
  stays dark.
- No letters that join or are written from right to left, and no own shapes for them.
- One field is edited at a time, without Undo. The names on the keys of the keyboard on the
  screen are English; it has letters of Central and Western Europe.
- No groups of toggles, and no layouts of their own for wide and tall screens.
