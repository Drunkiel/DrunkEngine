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

### Clicks and other events

Add public methods of scripts below "On Click ()" of a button in the Inspector, or listen
in code. Sliders and toggles have `onValueChanged`:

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
  in the Event System, or call `button.Select()`. Nothing moves while nothing is selected.
- `EventSystem.current.IsPointerOverGameObject()` tells whether a click belongs to the user
  interface instead of the game.

## Fields in the Inspector

Public fields and private ones with `[SerializeField]` are shown and saved. Types:
numbers, `bool`, `string`, enums, `Vector2`, `Vector3`, `Color`, `LayerMask`, `Sprite`, `Font`,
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

- There are no prefabs. `Instantiate` copies objects of the scene.
- An object can have one component or script of each class.
- The alpha of a `Color` counts only for sprites and user interfaces.
- `Sprite` and `Font` are not based on `Object`. `Resources` finds files in all of `Assets`,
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
- Everything is in the namespace `Engine`, also what is in `UnityEngine.InputSystem`,
  `UnityEngine.UI`, `UnityEngine.Events` and `UnityEngine.EventSystems`.
- `Input.GetAxis` is not smoothed. It is the same as `GetAxisRaw`.
- `Destroy` of an inactive script or object works, but `OnDestroy` is only called if
  `Awake` was.
- `[HideInInspector]` fields are not saved.
- Lists, arrays and own classes are not shown as fields.
- Tags and audio do not exist yet. Neither does `CharacterController`.
- Friction and bounciness are fields of colliders instead of a `PhysicMaterial`.
- `Collision` has only the deepest contact point.
- Hinges have `useMotor`, `motorVelocity` and `minAngle` instead of `motor` and
  `limits`. Springs have one `distance`. Joints do not break.
- New Rigidbodies are interpolated. In Unity this is off at first.
- Setting the `transform` of a kinematic object moves it like `MovePosition`, so that it
  pushes others.
- The API works only on the main thread. After `await`, a method may continue on
  another one; use coroutines instead.
