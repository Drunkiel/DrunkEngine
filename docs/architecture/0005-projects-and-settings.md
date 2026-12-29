# 5. Projects and settings

## Decision

- A project is a folder with `project.json`. It holds the name and a format
  version, so that older engines refuse projects they would damage.
- Settings are JSON files in `ProjectSettings`, one per section. This keeps
  changes readable in version control, and the settings of a missing plugin stay
  untouched.
- Files that the user works with are in `Assets`. The Project window deletes them by
  moving them to the trash of the system. Import settings are in `.meta` files next to
  them, see [0012](0012-assets-and-sprites.md).
- `engine_project` has no UI code, so that the game runtime can read the same
  settings later.
- A section is a type that implements `SettingsSection`. A page for it is
  registered with `EditorRegistrar::register_settings`. The engine and plugins use
  the same mechanism.
- Changes are saved automatically half a second after the last input, when another
  project is opened, on exit, and with Ctrl+S.
- A file that cannot be read is reported and left alone until the user replaces it.
- The list of recent projects belongs to the user, not to a project. It is in
  `experimental-engine/editor.json` in the configuration folder of the system. The
  last project is opened at startup.

## Sections without an effect

Player, Audio and the anti-aliasing in Graphics exist before the systems that will
use them. Their pages say so. When a system starts to read its section, remove
`not_used_yet` from the page. The fields may still change until then.

Layers are referred to by number, so only the last one can be removed.

## Libraries

| Library | Role |
|---|---|
| `serde`, `serde_json` | Reading and writing JSON |
| `trash` | Moving files to the trash |
| `rfd` | Folder dialog of the system, on Linux through the XDG desktop portal |

The path can also be typed, for desktops without a portal. The folder dialog runs
on its own thread, which macOS does not allow; this has to change before the
editor is supported there.
