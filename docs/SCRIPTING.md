# Writing games in C#

Scripts are `.cs` files anywhere in `Assets`. The namespace is `Engine` instead of
`UnityEngine`; most other names are those of Unity.

## Methods the engine calls

`Awake`, `OnEnable`, `Start`, `FixedUpdate`, `Update`, `LateUpdate`, `OnDisable`,
`OnDestroy`, `OnApplicationQuit`. They may be private. `Start` may return
`IEnumerator` to run as a coroutine.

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

## Fields in the Inspector

Public fields and private ones with `[SerializeField]` are shown and saved. Types:
numbers, `bool`, `string`, enums, `Vector2`, `Vector3`, `Color`, and references to
`GameObject`, components and scripts. Attributes: `[Range]`, `[Header]`, `[Tooltip]`,
`[HideInInspector]`, `[RequireComponent]`.

Drag an object from the Hierarchy to a reference, or click it to choose one.

Only fields that you change in the Inspector are saved with the scene. The others
keep following the value in the code. "Reset" goes back to the values in the code.

## Input

Input arrives while the Game window has the focus. `Input.GetAxis` reads the axes in
Project Settings, Input.

## Differences from Unity

- There are no prefabs. `Instantiate` copies objects of the scene.
- An object can have one component or script of each class.
- `Color` has no alpha.
- `Input.GetAxis` is not smoothed. It is the same as `GetAxisRaw`.
- `Destroy` of an inactive script or object works, but `OnDestroy` is only called if
  `Awake` was.
- `[HideInInspector]` fields are not saved.
- Lists, arrays and own classes are not shown as fields.
- Physics, tags, layers, UI and audio do not exist yet.
- The API works only on the main thread. After `await`, a method may continue on
  another one; use coroutines instead.
