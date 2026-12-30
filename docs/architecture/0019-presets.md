# 0019: Presets

Status: accepted

## Decision

- A preset (`.preset`) has a target and values. The target is the id of a component,
  `script:Name` for a script, or `import:texture` and `import:model` for import settings.
- References to other objects are not saved in presets, and stay as they are when one is used.
- `ProjectSettings/presets.json` has the presets for new components. Each target has a list with
  filters. The first filter that is a part of the name of the object is used, without regard to
  capital letters. An empty filter fits every name.

## When defaults are used

| What | Values that change |
|---|---|
| "Add Component" and "Reset", also for scripts | All |
| Objects from the menus, preset with a filter | All |
| Objects from the menus, preset without a filter | Those that the menu did not set |
| New images and models in `Assets` | Import settings, when the `.meta` file is made |

The third row exists because "Button" in the menu consists of an Image with a sprite of its own. A
preset for all images must not remove it. With the filter "Button" it is meant for buttons.

Existing objects, prefabs and objects created by scripts do not change.

## Limits

- `Transform` has no presets. `Rect Transform` has, including its position.
- Materials and other files have no presets.
