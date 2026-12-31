# 0023: Humanoids, root motion, inverse kinematics and nested state machines

Status: accepted. Adds to [0018](0018-animations.md).

## Humanoids

- "Animation Type" in the import settings of a model makes it a Humanoid. Its bones are then found
  by their names. Mixamo, Unreal, Rigify, Synty and 3ds Max Biped are known; what is wrong or
  missing is chosen in the Avatar window. 15 bones are required, 55 are possible, with the numbers
  of `HumanBodyBones` in Unity.
- An `Avatar` is the skeleton in a T-pose. Arms and legs of models in another pose are
  straightened, unless "T-Pose" says that the model is right. It is calculated when it is needed,
  and only the settings are saved in the `.meta` file.
- The Animator has the field `avatar`. A clip of another person is rewritten once for the bones
  of this avatar: how far each bone is turned away from the T-pose, in the axes of the person, is
  the same for all skeletons. The hips move by the ratio of the heights of the hips.
- The result is an ordinary clip in memory, so playing it costs as much as playing any other.
  Everything that is not a bone, such as curves of components and events, stays.
- "Avatar From" uses the avatar of another model, for files that only contain animations.

## Root motion

- The movement of the hips over the ground is taken out of the pose of Humanoids. For Generic
  models this happens if a "Root Node" is chosen. Without "Apply Root Motion" the character stays
  in place.
- Import settings of each clip decide what stays in the pose. By default these are turns and
  height, because hips always turn and bob a little.
- With "Apply Root Motion", curves for the object of the Animator itself move it from where it is.
- `engine_animation` only returns movements. `engine_game` applies them: a dynamic Rigidbody gets a
  velocity, so that walls stop it and gravity still works; a kinematic one is moved; other objects
  are moved directly. A script with `OnAnimatorMove` takes its place.
- Only the first layer moves the object.

## Inverse kinematics

- Components: Two Bone IK for arms and legs, Look At IK, Chain IK (FABRIK) for tails and ropes,
  and Foot IK, which puts feet on the ground with rays. All work with any skeleton; Foot IK
  finds the feet of a Humanoid by itself.
- Scripts use `OnAnimatorIK` and the methods of Unity on Humanoids.
- Order: feet, bones set by scripts, heads, chains, hands and feet with a goal. Each moves what
  comes after it.
- What was bent is put back at the start of the next frame, before scripts run. So nothing adds up,
  and bones without an animation keep the values of the scene. If something else has changed
  a bone in the meantime, that counts.
- `engine_animation` does not depend on physics. It gets a function that finds the ground.

## Nested state machines

- A layer has a flat list of states and one of state machines. Both have the id of the state
  machine that contains them; without one, they are in the layer. Older files stay valid.
- A transition can lead to a state machine, whose entry chooses the state. Its Exit is followed by
  a transition from the state machine, or else by the entry of what contains it.
- Any State applies to the whole layer, wherever its arrow is drawn.
- Names are unique within a state machine. Scripts find `Hook`, `Combo.Hook` and
  `Base Layer.Fight.Combo.Hook`.

## Performance

A release build on one cloud core, whole frames without drawing, with physics running, for persons
with 19 bones:

| Persons | 100 | 500 |
|---|---|---|
| Own animations | 0.7 ms | 3.8 ms |
| Animations of another person | 0.6 ms | 5.6 ms |
| The same with Foot IK | 0.9 ms | 6.1 ms |

## Limits

- No muscles with limits, mirrored animations, masks by parts of the body, blend shapes, stretching
  or twist bones.
- No "IK Pass" of layers, "Foot IK" of states, `MatchTarget`, `StateMachineBehaviour` or
  synchronized layers. `OnAnimatorIK` is always called for the first layer.
- Fingers are only as good as the T-pose of the hands, because they are not straightened.
- IK is not shown before the game runs. Lines in the Scene window show what will bend.
- The preview in the Animation window shows root motion as a movement of the hips.
- Clips in `.anim` files keep the settings for root motion that the model had when they were
  copied. There is no control for them.
