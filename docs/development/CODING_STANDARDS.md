# Coding standards

## Language

Code, comments, documentation and the editor interface are in English.

## Code

- Each crate has one responsibility; see
  [OVERVIEW.md](../architecture/OVERVIEW.md).
- Handle errors explicitly. `unwrap` is allowed only in tests; Clippy warns
  about it elsewhere.
- Use `unsafe` only for Vulkan and FFI. Every block has a `SAFETY` comment.
- Only `engine_renderer` uses Vulkan.
- Add a dependency only if it saves substantial work, and declare its version in
  the root `Cargo.toml`.
- Do not add code for features that do not exist yet.
- Comments explain why, not what.

## Editor windows

- Use normal egui widgets; the theme styles them.
- Put controls for the whole window in `EditorWindow::toolbar`.
- Take colours from `engine_editor::theme` instead of writing new values.
- Extensions use egui through `engine_editor::egui`.
- Use `theme::property` and `theme::number_field` for rows with a value.
- Store options of a project in a `SettingsSection` with a `SettingsPage`.
- Add a scroll area where content can grow; windows do not scroll by themselves.

## Scenes and components

- Create, remove and change objects through `Scene`, not through its bevy `World`.
  `Scene` keeps ids, hierarchy and the change counter right.
- Systems may change components of existing objects. They must not create or
  remove objects or components yet.
- Prefix the id of a component with the name of your plugin and never change it;
  scene files contain it.
- Give number fields that have limits a range: `#[reflect(@0.0..=1.0_f32)]`.
- React to keys only if `EditorContext::is_focused` is true and no text is edited.

## C#

- `Engine.API` follows the names of Unity. Where the behaviour differs, say so in
  `docs/SCRIPTING.md`.
- The tables of functions and the structs that both sides use have the same order in
  `Native.cs` and `native.rs`, and in `Bootstrap.cs` and `runtime.rs`. Change them
  together.
- No exception may leave a method with `[UnmanagedCallersOnly]`.
- Static fields that hold types or objects of the game have to be cleared in
  `ScriptAssembly.Unload`; otherwise old scripts stay in memory.
- Comments that users of the API need are `<summary>` comments; IDEs show them.

## Before a change is finished

```sh
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

Then update the documents that the change affects, as listed in `CLAUDE.md`.
