# 6. Scenes and components

## Decision

- Users see *game objects* with components, as in Unity. Inside, an object is an
  entity of `bevy_ecs`, and game logic runs as bevy systems.
- `Scene` wraps the bevy `World`. It adds what an editor needs: ids that stay the
  same, names, a hierarchy with an order, and a counter of changes.
- Every object has a `Transform`, relative to its parent.
- A component is a struct that derives `Component` and `Reflect`. It is registered
  under a stable id. The Inspector, scene files and Undo work through reflection,
  so a new component needs no other code.
- A scene is a JSON file with the extension `.scene`. Fields missing in a file get
  their default value.
- Components of unknown type, or with values that do not fit, are kept as they are
  and written back. A missing plugin therefore does not destroy data.

Objects can come from prefabs, see [0017](0017-prefabs.md).

## Undo

Undo stores copies of the whole scene, taken when the user has finished a change.
Copies share the objects that have not changed, and only those are converted again.
No tool has to describe its changes, so none can forget to.
The stored copies keep object ids, so the selection survives.

## Play mode

Play keeps a copy of the scene and runs the systems once per frame with the `Time`
resource. Stop restores the copy. Systems run only while playing.

Scripts in C# run in the same frame; see [0008](0008-csharp-scripts.md).

## Limits

- Systems written in Rust must not create or remove objects; `Scene` would not know about it.
- Rotating an object with an unevenly scaled parent can skew it, as in Unity.

## Libraries

| Library | Version | Role |
|---|---|---|
| `bevy_ecs` | 0.20 | Entities, components, systems |
| `bevy_reflect` | 0.20 | Access to fields without knowing the type |
| `glam` | 0.33 | Vectors and matrices; the version `bevy_reflect` supports |

Bevy changes its API with every release. Plugins use it directly, which was chosen
because it needs the least code; the price is that an upgrade affects plugins too.
The C# API must not expose bevy types.
