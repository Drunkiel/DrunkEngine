# 0009: Physics

Status: accepted

## Decision

Physics is simulated by [Rapier](https://rapier.rs) in the crate `engine_physics`.
It is written in Rust, uses all processor cores and SIMD, and has the same math
library (`glam`) as the engine. Bindings to PhysX or Jolt would have added a C++ build
and another language boundary. Rapier types do not leave the crate.

- `engine_scene::physics` has the components, which are only data. The editor and
  scene files need no physics.
- `engine_physics::Physics` is a resource in the world of the scene, and exists only
  while the game runs. Bevy systems and C# functions find it there.
- `engine_editor` calls it from the game loop.

2D physics is a second simulation, see [0015](0015-physics-2d.md).

## The game loop

The order in a frame is: for every fixed step FixedUpdate, the simulation, and
collision messages; then interpolated positions are shown; then Update, systems and
LateUpdate.

- Steps always have the same length. Between two steps, objects are shown at a
  position between them. Before FixedUpdate they go back to where the simulation has
  them.
- If the steps of one frame take longer than 50 ms, the rest is left out, and the game
  runs slower. Otherwise each frame would have more to catch up than the last one.

## Performance

The work should grow with what happens, not with the size of the scene:

- Changed components are found with the change detection of `bevy_ecs`. Created,
  removed and moved objects are listed in `StructureChanges`.
- Physics writes positions without marking them as changed. Changes that are found are
  therefore those of scripts, systems and the user.
- Only objects that have moved are written. Objects that lie still fall asleep.
- Collision events are created only for colliders whose object has a script with such a
  method. C# gets all messages of a step in one call.
- Layers are compared by Rapier before anything else is calculated.
- Meshes with a simple shape use that shape. Others are built once for each scale.
- The development profile optimizes dependencies fully and the engine lightly.
  Without that, code of the engine was about ten times slower.

The rest of the engine was changed too, so that 5000 objects are usable: only visible
rows of the Hierarchy and visible meshes are processed, and Undo converts and stores
only changed objects.

`cargo run -p engine_physics --example benchmark --release -- 5000` measures a pile in
which everything keeps moving. On two cores of a cloud server:

| Part | Time |
|---|---|
| Step while everything collides | 23 ms |
| Step while most of it rolls slowly | 13 ms |
| Step of 1000 objects | 2 ms |
| Step with everything asleep (development build) | 0.4 ms |
| Finding out that nothing has changed | 0.04 ms |
| Showing 5000 moved objects | 0.8 ms |
| Undo step, one changed object of 5000 (development build) | 0.9 ms, before 79 ms |

With one core, the first two take 38 ms and 19 ms.

## Behaviour that is not obvious

- If something else changes the transform of a moving body, only the changed
  coordinates are taken. What is shown is a little behind the simulation, so taking all
  of them would hold the body in place.
- The mass of a Rigidbody is distributed over the volume of its colliders.
- `Plane` and `Quad` are 0.1 m thick behind their surface, so that fast objects do not
  fall through.
- Queries find new objects at once. Moved ones are found after the next step or
  `Physics.SyncTransforms`.
- A message has one contact point, the deepest one.

## Limits

- Mesh colliders of bodies that move are always convex, because Rapier cannot let two hollow
  meshes collide. They do not follow bones.
- There are no character controllers, breaking joints or physics materials as assets.
  Friction and bounciness are fields of the colliders.
- Results are not the same on every run, because work is divided between threads.
  Rapier has an option for that, which is slower.
