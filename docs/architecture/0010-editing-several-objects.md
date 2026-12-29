# 10. Editing several objects

## Decision

- The selection is a list of object ids in `SceneEditor`. The last one is the
  *active* object, whose values windows show.
- Tools that move, copy or delete objects use `SceneEditor::selected_roots`, which
  leaves out objects below other selected ones. They would be changed twice.
- The Inspector shows components and scripts that all selected objects have. A value
  that differs is shown as "—".
- The user edits the active object. The Inspector then copies only what was changed
  to the others: one field, or one axis of a vector. Other differences stay.
- Copied objects are kept in the editor, not in the clipboard of the system, which
  only gets their names. Copies cannot be pasted into another running editor.
  They can be pasted into another scene; references to objects that were not copied
  are kept as in "Duplicate".

## Adding a control to the Inspector

A control in `reflect_ui.rs` gets the flag `mixed`. It has to show `theme::MIXED`
then, and report a change even if the user chooses the value that the active object
has already.

## Performance

`shared.rs` compares the selected objects only when the scene or the selection has
changed. With more than 200 objects it does so at most four times a second.
Outlines of colliders are drawn for the first 100 selected objects.
