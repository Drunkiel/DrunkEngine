# 3. Editor theme

## Decision

- The editor follows the dark theme of Unity 2022.3: colours and sizes were
  measured from a screenshot of that version.
- All of it is in `engine_editor/src/theme.rs`. `theme::apply` changes the global
  egui style, so extensions get the look without extra code.
- The font is Inter Regular, embedded in the program. The default egui fonts
  remain as a fallback for missing characters.
- Icons are drawn in code. No Unity icons or other Unity assets are used.

## Differences from egui defaults

- The focused window has a blue line on its tab.
- Tabs have no close button. They are closed from the context menu, with the
  middle mouse button or from the Window menu.
- There is only a dark theme, regardless of the system setting.
