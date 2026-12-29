using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using Engine.Internal;

namespace Engine;

// In the order of the constants of `ActionData` in engine_input/src/actions.rs.
public enum InputActionPhase
{
    /// <summary>Nothing happens.</summary>
    Waiting,
    /// <summary>A control is used, but the action is not performed yet.</summary>
    Started,
    Performed,
}

public enum InputActionType
{
    /// <summary>Reports every change of the strongest control.</summary>
    Value,
    /// <summary>Is performed once when a control is pressed.</summary>
    Button,
    /// <summary>Reports every change of every control.</summary>
    PassThrough,
}

/// <summary>A pattern in time that performs an action.</summary>
public interface IInputInteraction;

/// <summary>A control was held for a while.</summary>
public sealed class HoldInteraction : IInputInteraction;

/// <summary>A control was pressed and released quickly.</summary>
public sealed class TapInteraction : IInputInteraction;

/// <summary>A control was tapped several times.</summary>
public sealed class MultiTapInteraction : IInputInteraction;

/// <summary>Connects a control with an action.</summary>
public sealed class InputBinding
{
    /// <summary>The name of a composite, or which part of one this is.</summary>
    public string name { get; internal init; } = "";
    public string id { get; internal init; } = "";
    /// <summary>The control in the file, for example `&lt;Keyboard&gt;/space`.</summary>
    public string path { get; internal init; } = "";
    /// <summary>The control that the player has chosen instead, or null.</summary>
    public string? overridePath { get; internal set; }
    /// <summary>The control that is used.</summary>
    public string effectivePath => overridePath ?? path;
    public string interactions { get; internal init; } = "";
    public string processors { get; internal init; } = "";
    /// <summary>The control schemes it belongs to, separated by `;`.</summary>
    public string groups { get; internal init; } = "";
    /// <summary>The name of the action.</summary>
    public string action { get; internal init; } = "";
    public bool isComposite { get; internal init; }
    public bool isPartOfComposite { get; internal init; }

    /// <summary>The name of the control for the player, for example `Left Stick Up`.</summary>
    public string ToDisplayString() => Native.GetControlName(effectivePath, false);

    public override string ToString() => $"{action}:{effectivePath}";

    internal bool IsInGroup(string? group) =>
        group == null || Array.Exists(groups.Split(';'), own => own.Trim() == group);
}

/// <summary>Something that the player can do, for example jump.</summary>
public sealed class InputAction
{
    private readonly int index;
    /// <summary>The positions of its bindings within the map.</summary>
    private readonly int[] bindingIndices;

    internal InputAction(InputActionMap map, int index, string name, string id, InputActionType type, string controlType, int[] bindings)
    {
        actionMap = map;
        this.index = index;
        this.name = name;
        this.id = id;
        this.type = type;
        expectedControlType = controlType;
        bindingIndices = bindings;
        this.bindings = Array.ConvertAll(bindings, binding => map.Bindings[binding]);
    }

    public string name { get; }
    public string id { get; }
    public InputActionType type { get; }
    /// <summary>`Vector2`, `Axis` or `Button`.</summary>
    public string expectedControlType { get; }
    public InputActionMap actionMap { get; }

    /// <summary>Composites are followed by their parts.</summary>
    public IReadOnlyList<InputBinding> bindings { get; }

    /// <summary>A control is used.</summary>
    public event Action<CallbackContext>? started;
    /// <summary>The action happens.</summary>
    public event Action<CallbackContext>? performed;
    /// <summary>The controls are released, or an interaction has failed.</summary>
    public event Action<CallbackContext>? canceled;

    /// <summary>All actions are enabled when the game starts, unless a
    /// <see cref="T:Engine.PlayerInput"/> uses another map.</summary>
    public bool enabled => Has(ActionFlags.Enabled);
    public InputActionPhase phase => Data.Phase;
    public bool inProgress => phase != InputActionPhase.Waiting;
    /// <summary>The same as <see cref="WasPerformedThisFrame"/>.</summary>
    public bool triggered => WasPerformedThisFrame();

    private ref ActionData Data => ref InputTable.Data(index);

    private bool Has(ActionFlags flag) => (Data.Flags & flag) != 0;

    /// <summary>The current value: a <see cref="Vector2"/>, `float` or `bool`.</summary>
    public T ReadValue<T>() where T : struct => Convert<T>(Data.Value);

    public bool IsPressed() => Has(ActionFlags.Pressed);
    public bool WasPressedThisFrame() => Has(ActionFlags.PressedThisFrame);
    public bool WasReleasedThisFrame() => Has(ActionFlags.ReleasedThisFrame);
    public bool WasPerformedThisFrame() => Has(ActionFlags.PerformedThisFrame);

    public void Enable() => SetEnabled(true);

    public void Disable() => SetEnabled(false);

    private void SetEnabled(bool value)
    {
        if (enabled != value)
        {
            Data.Flags = value ? ActionFlags.Enabled : 0;
            Native.SetActionEnabled(index, value);
        }
    }

    // Bindings

    /// <summary>The first binding in a control scheme, such as `Gamepad`, or -1.</summary>
    public int GetBindingIndex(string? group = null)
    {
        for (int i = 0; i < bindings.Count; i++)
        {
            if (!bindings[i].isComposite && bindings[i].IsInGroup(group))
            {
                return i;
            }
        }
        return -1;
    }

    /// <summary>The control of a binding for the player, for example `Space`. For a
    /// composite, those of its parts.</summary>
    public string GetBindingDisplayString(int bindingIndex)
    {
        InputBinding binding = Binding(bindingIndex);
        if (!binding.isComposite)
        {
            return binding.ToDisplayString();
        }
        var parts = new List<string>();
        for (int i = bindingIndex + 1; i < bindings.Count && bindings[i].isPartOfComposite; i++)
        {
            parts.Add(bindings[i].ToDisplayString());
        }
        string path = binding.path;
        return string.Join(path.Contains("Modifier") ? "+" : "/", parts);
    }

    /// <summary>All controls in a control scheme, for example `W/S/A/D | Left Stick`. Without
    /// a scheme, all of them.</summary>
    public string GetBindingDisplayString(string? group = null)
    {
        var texts = new List<string>();
        for (int i = 0; i < bindings.Count; i++)
        {
            InputBinding binding = bindings[i];
            // Unity gives groups only to the parts.
            InputBinding member = binding.isComposite && i + 1 < bindings.Count ? bindings[i + 1] : binding;
            if (!binding.isPartOfComposite && member.IsInGroup(group))
            {
                texts.Add(GetBindingDisplayString(i));
            }
        }
        return string.Join(" | ", texts);
    }

    /// <summary>Uses another control for a binding, for example `&lt;Keyboard&gt;/f`.
    /// Null uses the one in the file again.</summary>
    public void ApplyBindingOverride(int bindingIndex, string? path)
    {
        InputBinding binding = Binding(bindingIndex);
        if (binding.isComposite)
        {
            throw new ArgumentException($"Binding {bindingIndex} of `{name}` is a composite. Change its parts, which follow it.");
        }
        if (binding.overridePath != path)
        {
            binding.overridePath = path;
            Native.SetBindingOverride(actionMap.asset.Id, actionMap.Index, bindingIndices[bindingIndex], path);
        }
    }

    public void RemoveBindingOverride(int bindingIndex) => ApplyBindingOverride(bindingIndex, null);

    public void RemoveAllBindingOverrides()
    {
        for (int i = 0; i < bindings.Count; i++)
        {
            if (bindings[i].overridePath != null)
            {
                RemoveBindingOverride(i);
            }
        }
    }

    private InputBinding Binding(int bindingIndex) => bindingIndex >= 0 && bindingIndex < bindings.Count
        ? bindings[bindingIndex]
        : throw new ArgumentOutOfRangeException(nameof(bindingIndex), $"`{name}` has {bindings.Count} bindings.");

    public override string ToString() => $"{actionMap.name}/{name}";

    // Events

    internal void Send(in ActionEvent message)
    {
        var context = new CallbackContext(this, message);
        Action<CallbackContext>? handlers = message.Phase switch
        {
            1 => started,
            2 => performed,
            _ => canceled,
        };
        foreach (Delegate handler in handlers?.GetInvocationList() ?? [])
        {
            ScriptRunner.Guard(() => ((Action<CallbackContext>)handler)(context));
        }
    }

    internal static T Convert<T>(Vector2 value) where T : struct
    {
        if (typeof(T) == typeof(Vector2))
        {
            return Unsafe.As<Vector2, T>(ref value);
        }
        if (typeof(T) == typeof(float))
        {
            return Unsafe.As<float, T>(ref value.x);
        }
        if (typeof(T) == typeof(bool))
        {
            bool isPressed = value.magnitude >= 0.5f;
            return Unsafe.As<bool, T>(ref isPressed);
        }
        throw new InvalidOperationException($"Input actions have values of the types Vector2, float and bool, but not {typeof(T).Name}.");
    }

    /// <summary>Tells what happened to an action.</summary>
    public readonly struct CallbackContext
    {
        private readonly Vector2 value;
        private readonly int kind;

        internal CallbackContext(InputAction action, in ActionEvent message)
        {
            this.action = action;
            value = message.Value;
            kind = message.Phase;
            time = message.Time;
            startTime = message.StartTime;
            interaction = message.Interaction switch
            {
                1 => new HoldInteraction(),
                2 => new TapInteraction(),
                3 => new MultiTapInteraction(),
                _ => null,
            };
        }

        public InputAction action { get; }
        public bool started => kind == 1;
        public bool performed => kind == 2;
        public bool canceled => kind == 3;
        /// <summary>Seconds since the game started, not affected by the time scale.</summary>
        public double time { get; }
        public double startTime { get; }
        /// <summary>For how long the controls are used.</summary>
        public double duration => time - startTime;
        /// <summary>The interaction that has caused this, or null.</summary>
        public IInputInteraction? interaction { get; }

        public T ReadValue<T>() where T : struct => Convert<T>(value);
        public bool ReadValueAsButton() => Convert<bool>(value);
    }
}

/// <summary>Actions that belong together, for example those for driving a car.</summary>
public sealed class InputActionMap
{
    internal InputActionMap(InputActionAsset asset, int index, string name, string id, InputBinding[] bindings)
    {
        this.asset = asset;
        Index = index;
        this.name = name;
        this.id = id;
        Bindings = bindings;
    }

    internal int Index { get; }
    internal InputBinding[] Bindings { get; }

    public string name { get; }
    public string id { get; }
    public InputActionAsset asset { get; }
    public IReadOnlyList<InputAction> actions { get; internal set; } = [];
    public IReadOnlyList<InputBinding> bindings => Bindings;

    /// <summary>Whether any of its actions is enabled.</summary>
    public bool enabled
    {
        get
        {
            foreach (InputAction action in actions)
            {
                if (action.enabled)
                {
                    return true;
                }
            }
            return false;
        }
    }

    public void Enable()
    {
        foreach (InputAction action in actions)
        {
            action.Enable();
        }
    }

    public void Disable()
    {
        foreach (InputAction action in actions)
        {
            action.Disable();
        }
    }

    /// <summary>By name or id.</summary>
    public InputAction? FindAction(string nameOrId, bool throwIfNotFound = false)
    {
        foreach (InputAction action in actions)
        {
            if (action.id == nameOrId || string.Equals(action.name, nameOrId, StringComparison.OrdinalIgnoreCase))
            {
                return action;
            }
        }
        return throwIfNotFound
            ? throw new ArgumentException($"There is no action `{nameOrId}` in the map `{name}`.")
            : null;
    }

    public InputAction this[string actionName] => FindAction(actionName, true)!;
}

/// <summary>A file with input actions. Two objects for the same file share their actions.</summary>
public sealed class InputActionAsset
{
    internal ulong Id { get; }

    internal InputActionAsset(ulong id) => Id = id;

    private InputTable.Entry Entry => InputTable.Find(Id);

    /// <summary>That of the file.</summary>
    public string name => Entry.Name;
    public IReadOnlyList<InputActionMap> actionMaps => Entry.Maps;

    /// <summary>The names of the control schemes, for example `Gamepad`.</summary>
    public IReadOnlyList<string> controlSchemes => Array.ConvertAll(Entry.Schemes, scheme => scheme.Name);

    /// <summary>Whether any of its actions is enabled.</summary>
    public bool enabled => Array.Exists(Entry.Maps, map => map.enabled);

    public void Enable() => Array.ForEach(Entry.Maps, map => map.Enable());
    public void Disable() => Array.ForEach(Entry.Maps, map => map.Disable());

    /// <summary>By name or id.</summary>
    public InputActionMap? FindActionMap(string nameOrId, bool throwIfNotFound = false)
    {
        InputActionMap? found = Array.Find(
            Entry.Maps,
            map => map.id == nameOrId || string.Equals(map.name, nameOrId, StringComparison.OrdinalIgnoreCase));
        return found == null && throwIfNotFound
            ? throw new ArgumentException($"There is no action map `{nameOrId}` in `{name}`.")
            : found;
    }

    /// <summary>By name, id, or the names of the map and the action, such as
    /// `Player/Jump`.</summary>
    public InputAction? FindAction(string nameOrId, bool throwIfNotFound = false)
    {
        if (Entry.Actions.TryGetValue(nameOrId, out InputAction? found))
        {
            return found;
        }
        int slash = nameOrId.IndexOf('/');
        if (slash >= 0)
        {
            found = FindActionMap(nameOrId[..slash])?.FindAction(nameOrId[(slash + 1)..]);
        }
        else
        {
            foreach (InputActionMap map in Entry.Maps)
            {
                found ??= map.FindAction(nameOrId);
            }
        }
        return found == null && throwIfNotFound
            ? throw new ArgumentException($"There is no action `{nameOrId}` in `{name}`.")
            : found;
    }

    public InputAction this[string actionNameOrId] => FindAction(actionNameOrId, true)!;
}

/// <summary>Refers to an action of a file. Use it as a field to choose the action in the
/// Inspector.</summary>
public sealed class InputActionReference
{
    internal InputActionReference(InputActionAsset asset, string actionId)
    {
        this.asset = asset;
        ActionId = actionId;
    }

    internal string ActionId { get; }

    public InputActionAsset asset { get; }

    /// <summary>Throws an exception if the action was removed from the file.</summary>
    public InputAction action => asset.FindAction(ActionId, true)!;

    public static InputActionReference Create(InputAction action) => new(action.actionMap.asset, action.id);

    public static implicit operator InputAction(InputActionReference reference) => reference.action;
}

/// <summary>What methods such as `OnMove` of a <see cref="T:Engine.PlayerInput"/> receive.</summary>
public sealed class InputValue
{
    private readonly Vector2 value;

    internal InputValue(Vector2 value) => this.value = value;

    public T Get<T>() where T : struct => InputAction.Convert<T>(value);
    public bool isPressed => Get<bool>();
}
