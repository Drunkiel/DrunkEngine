# 1. Editor window system

## Decision

- Each tool implements `EditorWindow`. A `WindowDescriptor` holds its id, title,
  menu category, default placement and whether it allows several instances.
- `WindowRegistry` stores descriptors with factories. `WindowManager` owns the
  open instances and the docking layouts (see
  [0004](0004-multiple-os-windows.md)).
- Windows draw directly with egui. A wrapper would have to cover every widget
  before tools could use it.
- A window can add controls to a toolbar by implementing `EditorWindow::toolbar`.
  The manager draws the toolbar and the margin around the content, so all windows
  look alike.
- Windows cannot reach the manager. They queue commands through `EditorContext`,
  and the editor applies them after drawing. This avoids changing the set of
  windows while iterating over it.
- Extensions are registered at startup and compiled in.

## Consequences

- Tools depend on the egui version of the editor. Extensions should use the
  `engine_editor::egui` re-export so that the versions cannot differ.
- An egui upgrade can break extensions.
- Built-in tools live in `editor_tools` and use only the public API.
- Dynamic loading and hot reload wait until this API is stable.
- Engine plugins (importers, components, systems) are a separate concept and
  will get their own interface.

## Not done yet

- Saving the layout. The dock state refers to instance ids, so it has to be
  stored together with the window id of each instance.
