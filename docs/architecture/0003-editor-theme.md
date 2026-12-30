# 3. Editor theme

## Decision

- Names and the arrangement of windows follow Unity. Dark, rounded panels with gaps between
  them, room around controls and coloured icons follow Godot. No assets of Unity or Godot
  are used.
- The whole look is in one module, `engine_editor::theme`:

| File | Content |
|---|---|
| `theme.rs` | `apply` sets the egui style and the fonts; shared distances such as `SPACE` and `ROW_HEIGHT` |
| `theme/palette.rs` | All colours |
| `theme/icons.rs` | All icons |
| `theme/widgets.rs` | Parts that windows are built of: rows, sections, tool buttons, menus, search fields |

- `theme::apply` changes the global egui style, so extensions get the look without extra
  code.
- The font is Inter: Regular for text and SemiBold for titles, embedded in the program. The
  default egui fonts remain as a fallback for missing characters.

## Levels

Brightness shows what belongs together. From dark to bright: the background of the editor,
windows, section headers and buttons. Fields for values are darker than the window they are
in. Blue is only for what is selected, focused or turned on.

## Icons

- Icons are drawn in code from lines, circles and boxes on a square of 16 × 16 units. They
  stay sharp at every size and need no image files.
- The colour of an icon shows its kind. `theme::kind` has the colours:

| Colour | Kind |
|---|---|
| Orange | 3D |
| Blue | 2D |
| Purple | User interface |
| Green | Physics |
| Yellow | Cameras and lights |
| Teal | Scripts |
| Pink | Input |
| Grey | Anything else |

- Icons of commands, such as Copy, have the colour of the text.
- `engine_editor/src/object_icons.rs` maps components to icons. An object has the icon of
  its most characteristic component, so the Hierarchy, the Inspector and menus agree.

To add an icon, add it to the list in `theme/icons.rs`. A plugin declares its own with
`Icon::new`; see `NOTE` in `plugins/sample_plugin`. For a new component, add a line in
`object_icons.rs`; a test fails if one of the engine is missing.

## Differences from egui defaults

- The focused window has a blue line on its tab.
- Tabs have no close button. They are closed from the context menu, with the
  middle mouse button or from the Window menu.
- There is only a dark theme, regardless of the system setting.
