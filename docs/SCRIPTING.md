# Writing games in C#

Scripts are `.cs` files anywhere in `Assets`. The namespace is `Engine` instead of
`UnityEngine`; most other names are those of Unity.

## Methods the engine calls

`Awake`, `OnEnable`, `Start`, `FixedUpdate`, `Update`, `LateUpdate`, `OnDisable`,
`OnDestroy`, `OnApplicationQuit`, `OnCollisionEnter`, `OnCollisionStay`,
`OnCollisionExit`, `OnTriggerEnter`, `OnTriggerStay`, `OnTriggerExit`. They may be
private. `Start` may return `IEnumerator` to run as a coroutine.

## Components

Every component has a class, for example `MeshRenderer`, `Camera` and
`DirectionalLight`:

```csharp
transform.position += Vector3.up;
GetComponent<MeshRenderer>().color = Color.red;
Camera.main.fieldOfView = 70f;
```

Components of plugins are in a namespace named after the plugin. The one of the
sample plugin is used like this:

```csharp
using SamplePlugin;

var rotator = gameObject.AddComponent<Rotator>();
rotator.degreesPerSecond = new Vector3(0, 45, 0);
rotator.Reverse();
```

`Library/Generated/Components.cs` in the project shows all of them.

## Physics

Objects with a `Rigidbody` are moved by physics. Colliders on them and on the objects
below them are their shape. Colliders without a `Rigidbody` do not move by themselves.
New cubes, spheres and other shapes have a collider already.

```csharp
public class Ball : MonoBehaviour
{
    public LayerMask ground;
    Rigidbody body;

    void Awake() => body = GetComponent<Rigidbody>();

    void FixedUpdate()
    {
        body.AddForce(Vector3.right * Input.GetAxis("Horizontal") * 10f);
        if (Input.GetKey(KeyCode.Space) && Physics.Raycast(transform.position, Vector3.down, 0.6f, ground))
            body.velocity = Vector3.up * 5f;
    }

    void OnCollisionEnter(Collision collision)
    {
        Debug.Log($"hit {collision.gameObject.name} with {collision.relativeVelocity.magnitude} m/s");
    }
}
```

- `Rigidbody`: `velocity`, `angularVelocity`, `AddForce`, `AddTorque`,
  `AddForceAtPosition`, `AddExplosionForce`, `MovePosition`, `MoveRotation`, `Sleep`,
  `WakeUp` and the fields in the Inspector.
- `BoxCollider`, `SphereCollider`, `CapsuleCollider`, `MeshCollider`, all based on
  `Collider`. With `isTrigger` they only report what is inside.
- `FixedJoint`, `HingeJoint`, `SpringJoint`, all based on `Joint`.
- `Physics`: `Raycast`, `RaycastAll`, `Linecast`, `SphereCast`, `OverlapSphere`,
  `OverlapBox`, `CheckSphere`, `gravity`, `SyncTransforms`.
- `gameObject.layer` and `LayerMask`. Layers get their names in Project Settings, Tags
  and Layers. Physics has the table of layers that collide.

For good performance with many objects:

- Move objects with a `Rigidbody` through it, not through their `transform`.
- Prefer boxes, spheres and capsules to stretched meshes.
- Turn off collisions between layers that do not need them.
- Methods like `OnCollisionStay` are called in every step for every contact. Leave them
  out if you do not need them.
- Window, Frame Stats shows how long a step takes and how many objects are awake.

## Models, materials and lights

```csharp
public Model crate;     // choose a model in the Inspector
public Material gold;   // choose a material

void Start()
{
    GameObject box = crate.Instantiate(new Vector3(0, 3, 0), Quaternion.identity);
    box.GetComponentInChildren<Renderer>().sharedMaterial = gold;

    // A copy that only this object uses.
    GetComponent<Renderer>().material.color = Color.red;
}
```

- `MeshRenderer` and `SkinnedMeshRenderer` are based on `Renderer`: `mesh`, `material`,
  `sharedMaterial`, `materials`, `sharedMaterials`, `castShadows`, `receiveShadows`, and `color`,
  which is multiplied with the material.
- `Material`: `shader`, `surface`, `color`, `metallic`, `smoothness`, `emission`,
  `emissionIntensity`, `mainTexture`, `normalMap` and others. `new Material()` creates one.
- `Mesh`: `bounds`, `vertexCount`, `triangleCount`, `subMeshCount`. `PrimitiveMesh.Cube` and
  others are the built-in ones.
- `Resources.Load<Model>("Models/Crate")` also works for `Material`, `Texture` and `Mesh`.
- `DirectionalLight`, `PointLight` and `SpotLight` are based on `Light`: `color`, `intensity`.
- Bones are normal objects. Find them by name and turn their `Transform` to move a mesh.
- Changes to materials are gone when the game stops.

## Animations

```csharp
private Animator animator;

void Start() => animator = GetComponent<Animator>();

void Update()
{
    animator.SetFloat("Speed", body.velocity.magnitude);
    if (Input.GetKeyDown(KeyCode.Space))
    {
        animator.SetTrigger("Jump");
    }
}

// Called by an event of a clip. The parameter may be missing, or be a float, int, string or
// AnimationEvent.
void Footstep(int foot) { }
```

- Parameters: `SetFloat` (also with `dampTime`), `SetInteger`, `SetBool`, `SetTrigger`,
  `ResetTrigger` and the methods to read them, with a name or `Animator.StringToHash(name)`.
- States: `Play`, `CrossFade`, `CrossFadeInFixedTime`, `HasState`, `IsInTransition`,
  `GetCurrentAnimatorStateInfo(layer).IsName("Run")`, `normalizedTime`.
- `SetLayerWeight`, `speed`, `updateMode`, `runtimeAnimatorController`.
- Animations run between `Update` and `LateUpdate`. Change bones in `LateUpdate` to be the last.
- Clips can change fields of scripts. Those that the Inspector shows can be animated.
- States in state machines are found by any part of their name: `Hook`, `Combo.Hook` or
  `Base Layer.Fight.Combo.Hook`.

Root motion is applied by the engine if `applyRootMotion` is on. A script can do it instead:

```csharp
void OnAnimatorMove()
{
    transform.position += animator.deltaPosition * 0.5f;
    transform.rotation = animator.deltaRotation * transform.rotation;
}
```

- `ApplyBuiltinRootMotion()` in `OnAnimatorMove` does what the engine would do. `rootPosition`,
  `rootRotation`, `velocity`, `angularVelocity` and `hasRootMotion` can always be read.

Hands, feet and the head of a Humanoid can follow goals. They hold for one frame:

```csharp
void OnAnimatorIK(int layerIndex)
{
    animator.SetIKPositionWeight(AvatarIKGoal.RightHand, 1f);
    animator.SetIKPosition(AvatarIKGoal.RightHand, handle.position);
    animator.SetLookAtWeight(1f, 0.2f);
    animator.SetLookAtPosition(handle.position);
}
```

- `SetIKRotation`, `SetIKHintPosition` for elbows and knees, `SetBoneLocalRotation`, each in
  `OnAnimatorIK`. `GetBoneTransform(HumanBodyBones.Head)` works everywhere, `isHuman` tells whether
  there is an avatar.
- The components `TwoBoneIK`, `LookAtIK`, `ChainIK` and `FootIK` do this without code, for every
  skeleton: `GetComponent<TwoBoneIK>().weight = 0.5f`.

## Sounds

```csharp
public AudioClip jump;   // choose a file in the Inspector

void Jump() => GetComponent<AudioSource>().PlayOneShot(jump, 0.8f);
```

- `AudioSource`: `clip`, `Play`, `Stop`, `Pause`, `UnPause`, `PlayOneShot`, `isPlaying`, `time`,
  `volume`, `pitch`, `loop`, `mute`, `stereoPan`, `spatialBlend`, `minDistance`, `maxDistance`.
- `AudioSource.PlayClipAtPoint(clip, position)` needs no Audio Source in the scene.
- `AudioListener.volume` and `AudioListener.pause` are for the whole game.
- `Resources.Load<AudioClip>("Sounds/Jump")` finds a file by its path.
- `AudioSource.output` is the name of its group in the Audio Mixer.

```csharp
AudioMixer.SetVolume("Music", AudioMixer.ToDecibels(slider.value));   // a slider from 0 to 1
AudioMixer.SetLowPass("Music", 400f);                                 // 0 turns it off
```

`AudioMixer` also has `GetVolume`, `GetMute`, `SetMute`, `SetHighPass`, `SetEcho` and `SetReverb`.
Its changes last until the game stops.

## Scenes and the game

```csharp
SceneManager.LoadScene("Level 2");   // or its number in File, Build Settings
Application.Quit();                  // the same as Stop in the editor
```

- Only scenes in the list of Build Settings can be opened. This happens after the frame. All
  objects are destroyed, static fields and `PlayerPrefs` stay.
- `SceneManager.GetActiveScene()` has `name`, `path` and `buildIndex`.
- `Application` also has `productName`, `companyName`, `version`, `isEditor` and
  `persistentDataPath`, a folder for saved games.

## Prefabs

```csharp
public Prefab enemy;   // choose a prefab in the Inspector

void Spawn()
{
    GameObject created = Instantiate(enemy, transform.position, Quaternion.identity);
    created.GetComponent<Enemy>().speed = 5f;
}
```

- Unlike in Unity, the type of the field is `Prefab` and not `GameObject`.
- `Awake` and `OnEnable` of the new scripts have run when `Instantiate` returns, `Start` has not.
- `Resources.Load<Prefab>("Prefabs/Enemy")` finds a prefab by its path.
- Variants are prefabs, too.

## 2D physics

Sprites use components of their own, which work like those above: `Rigidbody2D`,
`BoxCollider2D`, `CircleCollider2D` and `CapsuleCollider2D`. 2D and 3D objects never touch
each other. GameObject, 2D Object, Dynamic Sprite creates a square that falls.

```csharp
public class Player2D : MonoBehaviour
{
    public LayerMask ground;
    Rigidbody2D body;

    void Start() => body = GetComponent<Rigidbody2D>();

    void FixedUpdate()
    {
        body.velocity = new Vector2(Input.GetAxis("Horizontal") * 6f, body.velocity.y);
        if (Input.GetKey(KeyCode.Space) && Physics2D.Raycast(transform.position, Vector2.down, 0.6f, ground))
            body.velocity = new Vector2(body.velocity.x, 9f);
    }

    void OnTriggerEnter2D(Collider2D other) => Debug.Log($"touched {other.name}");
}
```

- `Rigidbody2D`: `bodyType`, `gravityScale`, `velocity`, `angularVelocity` and `rotation` in
  degrees, `AddForce`, `AddTorque`, `AddForceAtPosition`, `MovePosition`, `MoveRotation`,
  `Sleep`, `WakeUp` and the fields in the Inspector.
- `OnCollisionEnter2D`, `OnCollisionStay2D`, `OnCollisionExit2D` with a `Collision2D`, and
  `OnTriggerEnter2D`, `OnTriggerStay2D`, `OnTriggerExit2D` with a `Collider2D`.
- `Physics2D`: `Raycast`, `Linecast`, `CircleCast`, `BoxCast`, each also with `All`;
  `OverlapPoint`, `OverlapCircle`, `OverlapBox`, each also with `All`; `gravity`,
  `queriesHitTriggers`, `queriesStartInColliders`, `SyncTransforms`.
- As in Unity, a ray that starts inside of a collider hits it at once. Use a `LayerMask`
  without the layer of the player to look for the ground.
- Turn on Freeze Rotation for characters. Turn them around with a negative X scale.

## Sprites and user interfaces

```csharp
public class Hud : MonoBehaviour
{
    public Image health;
    public Text score;
    public Sprite broken;

    public void Show(float value, int points)
    {
        health.fillAmount = value;          // its Image Type is Filled
        score.text = $"Score: {points}";
        if (value <= 0f)
            health.sprite = broken;
    }
}
```

- `SpriteRenderer`: `sprite`, `color`, `flipX`, `flipY`, `drawMode`, `size`,
  `sortingLayer`, `orderInLayer`.
- `RectTransform`: `anchoredPosition`, `sizeDelta`, `anchorMin`, `anchorMax`, `pivot`.
  Get it with `GetComponent<RectTransform>()`. `transform.position` has no effect on
  elements of a canvas.
- `Image`, `Text`, `Button`, `Slider`, `Toggle` and the others have the fields that the
  Inspector shows.
- `Resources.Load<Sprite>("Enemies/Slime")` finds a file below `Assets`, and
  `"Enemies/Slime/Jump"` one of several sprites in it. `Resources.LoadAll<Sprite>` returns
  all sprites of an image or folder. `Resources.Load<Font>` works the same way.
- For a 2D game, turn on `orthographic` in the camera.

### Input fields, dropdowns and scroll views

```csharp
nameField.onSubmit.AddListener(text => Debug.Log($"Hello, {text}!"));   // Return, or Done
nameField.onValueChanged.AddListener(text => Debug.Log(text));          // every letter
nameField.ActivateInputField();                                         // from the next frame on

quality.ClearOptions();
quality.AddOptions(new[] { "Low", "Medium", "High" });
quality.onValueChanged.AddListener(index => Debug.Log(quality.selectedText));

Button row = Instantiate(rowTemplate, list.content.transform);
list.ScrollToBottom();
```

- `InputField`: `text`, `characterLimit`, `contentType` (`Integer`, `Password` and others),
  `lineType`, `readOnly`, `isFocused`, `onEndEdit`. `onScreenKeyboard` turns off the keyboard that
  players with a gamepad get.
- `Dropdown`: `value` is the number of the option. `options` has one option in every line.
- `ScrollRect`: `content.anchoredPosition` is how far it is scrolled. `verticalScrollbar.value` is 1
  at the top.
- `Text` understands `<b>`, `<i>`, `<color=#ff8800>` and `<size=150%>`. Turn off `richText` for names
  that players write.
- Scripts still receive keys while the player writes. Check `isFocused` first if that matters.

### Clicks and other events

Add public methods of scripts below "On Click ()" of a button in the Inspector, or listen
in code. Other controls have `onValueChanged`:

```csharp
playButton.onClick.AddListener(() => Debug.Log("play"));
volume.onValueChanged.AddListener(value => Debug.Log(value));
```

Scripts on any element with an `Image` or `Text` receive events by implementing
`IPointerClickHandler`, `IPointerEnterHandler`, `IPointerExitHandler`,
`IPointerDownHandler`, `IPointerUpHandler`, `IBeginDragHandler`, `IDragHandler`,
`IEndDragHandler`, `IDropHandler`, `IScrollHandler`, `ISelectHandler`,
`IDeselectHandler`, `ISubmitHandler` or `ICancelHandler`:

```csharp
public class Card : MonoBehaviour, IPointerClickHandler
{
    public void OnPointerClick(PointerEventData data) => Debug.Log(data.clickCount);
}
```

- What is behind an element cannot be clicked, unless `raycastTarget` is off.
- Keyboard and gamepads move a selection from one control to the next. Choose the first one
  in the Event System, or call `button.Select()`. Nothing moves while nothing is selected, unless
  "Select Automatically" is on there. Turn it on for menus only: otherwise the stick that moves
  the player also selects buttons.
- `navigation = NavigationMode.Explicit` uses `selectOnUp`, `selectOnDown`, `selectOnLeft` and
  `selectOnRight`.
- `EventSystem.current.IsPointerOverGameObject()` tells whether a click belongs to the user
  interface instead of the game.

## Fields in the Inspector

Public fields and private ones with `[SerializeField]` are shown and saved. Types:
numbers, `bool`, `string`, enums, `Vector2`, `Vector3`, `Color`, `LayerMask`, `Sprite`, `Font`, `Material`,
`Mesh`, `Texture`, `Model`, `Prefab`,
`InputActionReference`, `InputActionAsset`, and references to `GameObject`, components and scripts. Attributes: `[Range]`, `[Header]`, `[Tooltip]`,
`[HideInInspector]`, `[RequireComponent]`.

Drag an object from the Hierarchy to a reference, or click it to choose one.

Only fields that you change in the Inspector are saved with the scene. The others
keep following the value in the code. "Reset" goes back to the values in the code.

## Input

Input arrives while the Game window has the focus. There are two ways to read it.

### Keys

`Input.GetKey(KeyCode.Space)` and `Input.GetAxis("Horizontal")` are enough for small tests.
The axes are in Project Settings, Input. They know only keyboard and mouse.

### Input actions

Actions such as "Jump" have a name, and can be triggered by several controls of several
devices. In the Project window, choose Create Input Actions with + and double-click the new
file. It already has actions for a player and for user interfaces. Press "Listen" to choose a
control by using it, and "Save" at the end.

Scripts can use the actions in three ways. The simplest one is a "Player Input" component. It
calls methods on scripts of the same object:

```csharp
void OnMove(InputValue value) => move = value.Get<Vector2>();
void OnJump() => body.velocity = Vector3.up * 5f;
```

A field lets you choose any action in the Inspector:

```csharp
public InputActionReference fire;

void Update()
{
    if (fire.action.WasPressedThisFrame())
        Shoot();
}
```

A class with the name of the file is generated, so that the compiler finds misspelled
names:

```csharp
Controls controls;

void Awake()
{
    controls = new Controls();
    controls.Player.Interact.performed += context =>
        Debug.Log(context.interaction is HoldInteraction ? "held" : "tapped");
}

void Update() => transform.position += (Vector3)controls.Player.Move.ReadValue<Vector2>();
```

- `ReadValue<T>` returns `Vector2`, `float` or `bool`. There are also `IsPressed`,
  `WasPressedThisFrame`, `WasReleasedThisFrame`, `WasPerformedThisFrame`, and the events
  `started`, `performed` and `canceled`.
- Interactions perform an action only after a pattern: Hold, Tap or Multi Tap. If there are
  several, such as Tap and Hold, the first one that succeeds counts.
- `GetComponent<PlayerInput>().SwitchCurrentActionMap("Vehicle")` uses other actions.
  `currentControlScheme` tells whether the player uses a gamepad, and `OnControlsChanged` is
  called when that changes.
- `Gamepad.current` reads a gamepad directly.

### Letting the player choose keys

```csharp
action.PerformInteractiveRebinding()
    .WithControlsExcluding("<Mouse>")
    .OnComplete(operation => label.text = operation.action.GetBindingDisplayString(0))
    .Start();

PlayerPrefs.SetString("keys", controls.asset.SaveBindingOverridesAsJson());
controls.asset.LoadBindingOverridesFromJson(PlayerPrefs.GetString("keys"));
```

`PlayerPrefs` keeps values in the folder of the user, on Linux in
`~/.config/<Company Name>/<Product Name>/PlayerPrefs.json`. The names are in Project
Settings, Player. `test_projects/input/actions_and_ui` shows all of this.

## Differences from Unity

- Fields for prefabs have the type `Prefab`. A field of the type `GameObject` is for objects of
  the scene, which `Instantiate` copies.
- One scene is open at a time. There is no `DontDestroyOnLoad`, `LoadSceneAsync` or `sceneLoaded`.
- `Application.Quit` stops the game in the editor, too.
- An object can have one component or script of each class.
- `OnAnimatorIK` needs no "IK Pass" and is only called for the first layer. There is no
  `MatchTarget`, `StateMachineBehaviour`, muscle or mirrored animation, and scripts cannot change
  the avatar. The component `Animation` does not exist.
- A project has one Audio Mixer. `AudioMixer` is static, takes the name of a group and has methods
  in place of `SetFloat`. There are no snapshots, sends or ducking.
- Sounds have no Doppler or own curves for the distance. Scripts cannot
  read or create samples. Without an Audio Listener, sounds are heard from the camera.
- Transitions from Any State do not start the current state again, unless they allow it.
- The alpha of a `Color` counts for sprites, user interfaces and transparent materials.
- A model is not a `GameObject`: use `model.Instantiate(...)` instead of `Instantiate(model)`.
- Materials have properties such as `metallic` instead of `SetFloat("_Metallic", ...)`.
- `Sprite`, `Font`, `Material`, `Mesh`, `Texture` and `Model` are not based on `Object`. `Resources` finds files in all of `Assets`,
  not only in folders called `Resources`.
- `Image.type` is called `imageType`, and `sortingLayerName` is `sortingLayer`.
- All input actions are enabled when the game starts. `Enable()` is only needed after
  `Disable()`.
- All objects of a generated class, and all fields for the same file, share their actions.
  Several players with a gamepad each are not supported.
- `new InputAction(...)` does not exist; actions come from files. Neither do `Keyboard.current`
  and `Mouse.current`; use `Input`.
- `Shift + Space` and `Space` both happen if both have an action.
- The colors of a button are fields such as `highlightedColor` instead of a `colors` struct.
- `onValueChanged` is only called for changes by the player, not by scripts.
- `Dropdown` has texts without images, and `AddOptions` takes strings. There are no `ToggleGroup`,
  `CanvasGroup` and TextMesh Pro; `Text` has some of its features.
- `RectTransform` is not a `Transform`: use `content.transform` as the parent for `Instantiate`.
- Everything is in the namespace `Engine`, also what is in `UnityEngine.InputSystem`,
  `UnityEngine.UI`, `UnityEngine.Events` and `UnityEngine.EventSystems`.
- `Input.GetAxis` is not smoothed. It is the same as `GetAxisRaw`.
- `Destroy` of an inactive script or object works, but `OnDestroy` is only called if
  `Awake` was.
- `[HideInInspector]` fields are not saved.
- Lists, arrays and own classes are not shown as fields.
- Tags do not exist yet. Neither does `CharacterController`.
- Friction and bounciness are fields of colliders instead of a `PhysicMaterial`.
- `Collision` has only the deepest contact point.
- Hinges have `useMotor`, `motorVelocity` and `minAngle` instead of `motor` and
  `limits`. Springs have one `distance`. Joints do not break.
- 2D physics has no polygon, edge or composite colliders, joints or effectors. Friction and
  bounciness are fields of colliders instead of a `PhysicsMaterial2D`.
- `OverlapCircle` and similar methods return the collider of the oldest object if there are
  several, not the one with the lowest Z position.
- New Rigidbodies are interpolated. In Unity this is off at first.
- Setting the `transform` of a kinematic object moves it like `MovePosition`, so that it
  pushes others.
- The API works only on the main thread. After `await`, a method may continue on
  another one; use coroutines instead.
