# 0015: 2D physics

Status: accepted

## Decision

2D physics is a second simulation next to the one in [0009](0009-physics.md). It uses
`rapier2d`, the 2D version of the same library, and components of its own, as in Unity.

- `engine_scene::physics_2d` has the components: `Rigidbody2D`, `BoxCollider2D`,
  `CircleCollider2D`, `CapsuleCollider2D`.
- `engine_physics::Physics2D` simulates them. It is in the same crate as `Physics`,
  because collision messages, query results, layers and finding changed components are
  shared.
- The code that calls Rapier exists twice. For the compiler, the types of `rapier2d` and
  `rapier3d` have nothing in common, so sharing it would need traits for most of Rapier.
  A fix in one of them often belongs in the other one too.
- The two do not see each other. A 2D object falls through a 3D floor.
- `StructureChanges` has a list for every system that reads it, so that both simulations
  find out about new objects.
- Gravity, solver iterations and the layers that collide are separate settings, on the page
  "Physics 2D".

The game loop is that of [0009](0009-physics.md); in each fixed step, 2D follows 3D.
Messages of both go to C# in one call. The numbers of 2D colliders in messages and query
results continue after those of the 3D ones.

## Position, angle and mirroring

`Placement2D` turns the matrix of an object into a position, an angle and a scale. The
Y axis of the object decides about the angle. An object that is mirrored with a negative
X scale, or turned around the Y axis, therefore keeps its angle, and only its scale is
negative.

Physics changes only the X and Y position and the angle. The Z position and other rotations
stay as they are.

Colliders keep their contacts as long as their shape stays the same, so a character that
turns around does not land again.

## Behaviour that is not obvious

- `MovePosition` and `MoveRotation` give the body a velocity for one step. It pushes others,
  a dynamic body is stopped by obstacles, and gravity does not act on it in that step.
  Afterwards it has its own velocity again.
- Setting the transform of a kinematic body does the same.
- Friction of two colliders is combined as the square root of the product, and the higher
  bounciness counts. This is the rule of Unity for 2D.
- A new collider gets the size of the sprite of its object.

## Performance

`cargo run -p engine_physics --example benchmark_physics_2d --release -- 5000` drops objects
into a box, where all of them keep moving. On two cores of a cloud server:

| Part | Time |
|---|---|
| Step while falling | 2 to 4 ms |
| Step while everything collides | 6 to 8 ms, longest 13 ms |
| Showing 5000 moved objects | 0.5 ms |
| Finding out that nothing has changed | 0.03 ms |

A scene without 2D physics skips the simulation.

## Limits

- No polygon, edge, composite or tilemap colliders, joints or effectors.
- The Scene window shows outlines of colliders, but has no handles to change them.
