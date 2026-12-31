# 0018: Animations

Status: accepted

## Decision

- Animations work as in Unity: an `Animator` plays a controller, a graph of states that play
  clips. The same system moves sprites, 3D objects, bones, user interfaces and fields of scripts.
- A clip (`.anim`) has tracks. Each one names an object by its path below the Animator, a
  component by its id, and a field, for example `Arm`, `engine.transform`, `rotation.z`.
  Numbers have curves. Other values, such as sprites, change at their keys.
- The fields come from the same registry as those for C#, so components of plugins can be
  animated without further code. The component `object` stands for the object itself (`active`),
  and `script:Name` for a script.
- A controller (`.controller`) has parameters and layers with states and transitions. A state
  plays a clip or a blend tree with one or two parameters.
- `engine_assets` reads the files, `engine_animation` plays them. It does not know scripts:
  it returns values for their fields and events, and `engine_scripting` passes them on.

## Playing

- An Animator finds the objects and fields of all its clips once, and again when objects are
  created, removed or moved. After that, a frame only calculates and writes values.
- Rotations of bones from models are mixed as quaternions, those from curves as angles.
- "Write Defaults" of a state gives values that its clip does not have back to what they were
  when the Animator started.
- Layers are applied in their order, as Override or Additive. A mask is a list of paths; it
  contains everything below them.
- While a transition runs, only transitions that are earlier in the list can interrupt it, if
  it allows that. Otherwise two of them could take turns forever.
- Animators run after Update and before LateUpdate. With "Physics" they run before every step.
- A bone that is not at its path is searched by its name. Clips from one file therefore work with
  the model of another, if the bones have the same names.

## Models

glTF and FBX files can have several animations. They are read into the same type of clip, with one
list of positions, rotations and scales for each bone. Which ones loop is an import setting.
"Edit a Copy" in the Inspector or the Animation window makes a file with curves that can be
changed. The Animator plays the file instead of the clip in the model from then on.

## In the editor

- `AnimationSession` holds the clip that is edited. The Animation window keeps it open.
- For the preview, the scene is changed before windows are drawn and restored after it. The
  scene that is saved, compared and recorded for Undo never has values of the preview.
- While recording, a change of a value becomes a key and not a change of the scene.
- Changes of clips and controllers are written when the mouse button is released, and are steps
  of Undo like changes of the scene.

## Performance

A release build on one cloud core, `engine_animation/examples/benchmark.rs`:

| Animators | 100 | 1000 |
|---|---|---|
| Characters with 16 bones, a blend tree and 2 layers | 0.5 ms | 5.9 ms |
| Sprites | 0.1 ms | 1.1 ms |

This is only the time for Animators, without drawing.

## Limits

Humanoids, root motion, inverse kinematics and nested state machines came later, see
[0023](0023-humanoids-root-motion-ik.md).


- No blend shapes, synchronized layers or scripts on states.
- Fields of scripts are not shown in the preview, because scripts do not run then.
- Animators outside of the view are not skipped.
