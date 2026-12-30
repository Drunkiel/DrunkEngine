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
- Take colours, distances and row heights from `engine_editor::theme` instead of writing
  new values.
- Look in `theme/widgets.rs` before drawing something yourself: `icon_button`,
  `menu_entry`, `section`, `list_row`, `search_field`, `empty_state` and others.
- Give every window, settings page and menu entry an icon from `theme::icons`. Use the
  colour of its kind from `theme::kind`; see ADR 3.
- An icon without text needs a tooltip.
- Extensions use egui through `engine_editor::egui`.
- Use `theme::property` and `theme::number_field` for rows with a value.
- Store options of a project in a `SettingsSection` with a `SettingsPage`.
- Add a scroll area where content can grow; windows do not scroll by themselves.

## Scenes and components

- Create, remove and change objects through `Scene`, not through its bevy `World`.
  `Scene` keeps ids, hierarchy and the change counter right.
- Systems may change components of existing objects. They must not create or
  remove objects or components yet.
- Code that changes a component in every frame for its own purposes must bypass change
  detection. Physics and Undo take every detected change for one of the user or a
  script.
- Prefix the id of a component with the name of your plugin and never change it;
  scene files contain it.
- `engine_physics` has separate code for 3D and 2D. Look whether a fix belongs in both.
- Give number fields that have limits a range: `#[reflect(@0.0..=1.0_f32)]`.
- React to keys only if `EditorContext::is_focused` is true and no text is edited.

## Performance

- The goal is 5000 moving objects. Nothing that runs in every frame may allocate for
  every object, compare all objects with each other, or call C# for every object.
- Lists that can have thousands of entries draw only the visible ones.
- Measure before and after with
  `cargo run -p engine_physics --example benchmark --release`, and with
  `benchmark_physics_2d` for 2D.

## C#

- `Engine.API` follows the names of Unity. Where the behaviour differs, say so in
  `docs/SCRIPTING.md`.
- The tables of functions and the structs that both sides use have the same order in
  `Native.cs` and `native.rs`, in `Bootstrap.cs` and `runtime.rs`, in
  `PhysicsCalls.cs` and `engine_physics`, in `Physics2DCalls.cs` and `native.rs`, and for input and user interfaces in `Native.cs`
  and `engine_input` or `engine_scene/src/ui/events.rs`. Change them together.
- No exception may leave a method with `[UnmanagedCallersOnly]`.
- Static fields that hold types or objects of the game have to be cleared in
  `ScriptAssembly.Unload`; otherwise old scripts stay in memory.
- Comments that users of the API need are `<summary>` comments; IDEs show them.

## Before a change is finished

Run the checks for what was changed and for what depends on it:

```sh
cargo fmt --all
cargo clippy -p <crate> --all-targets
cargo test -p <crate>
```

Use `--workspace` instead for changes of shared APIs, file formats, component ids, the
interface between Rust and C#, or dependencies. `CLAUDE.md` has the details. If a change can
be seen in the editor, add it to a project in `test_projects`.

Then update the documents that the change affects, as listed in `CLAUDE.md`.
