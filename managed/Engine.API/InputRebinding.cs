using System;
using System.Collections.Generic;
using System.Text.Json;
using Engine.Internal;

namespace Engine;

/// <summary>Lets the player choose the controls of actions.</summary>
public static class InputActionRebindingExtensions
{
    private static readonly List<RebindingOperation> operations = [];

    /// <summary>
    /// Waits for the player to use a control, and uses it for a binding from then on. Call
    /// <see cref="RebindingOperation.Start"/> to begin. The action does nothing in the meantime.
    /// </summary>
    /// <param name="action">The action that gets the control.</param>
    /// <param name="bindingIndex">The position in <see cref="InputAction.bindings"/>. Without
    /// it, the first binding that is not a composite.</param>
    public static RebindingOperation PerformInteractiveRebinding(this InputAction action, int bindingIndex = -1)
    {
        int index = bindingIndex >= 0 ? bindingIndex : action.GetBindingIndex();
        if (index < 0 || index >= action.bindings.Count)
        {
            throw new ArgumentOutOfRangeException(nameof(bindingIndex), $"`{action.name}` has {action.bindings.Count} bindings.");
        }
        if (action.bindings[index].isComposite)
        {
            throw new ArgumentException($"Binding {index} of `{action.name}` is a composite. Choose the controls of its parts, which follow it.");
        }
        return new RebindingOperation(action, index);
    }

    /// <summary>The controls that the player has chosen, as text for
    /// <see cref="PlayerPrefs"/> or a file.</summary>
    public static string SaveBindingOverridesAsJson(this InputActionAsset asset)
    {
        var chosen = new Dictionary<string, string>();
        foreach (InputActionMap map in asset.actionMaps)
        {
            foreach (InputBinding binding in map.bindings)
            {
                if (binding.overridePath != null)
                {
                    chosen[binding.id] = binding.overridePath;
                }
            }
        }
        return JsonSerializer.Serialize(chosen);
    }

    /// <summary>Uses the controls that were saved. Those of bindings that do not exist any
    /// more are ignored, and so is empty text.</summary>
    public static void LoadBindingOverridesFromJson(this InputActionAsset asset, string? json, bool removeExisting = true)
    {
        Dictionary<string, string> chosen =
            string.IsNullOrEmpty(json) ? [] : JsonSerializer.Deserialize<Dictionary<string, string>>(json) ?? [];
        foreach (InputActionMap map in asset.actionMaps)
        {
            foreach (InputAction action in map.actions)
            {
                for (int i = 0; i < action.bindings.Count; i++)
                {
                    if (chosen.TryGetValue(action.bindings[i].id, out string? path) && !action.bindings[i].isComposite)
                    {
                        action.ApplyBindingOverride(i, path);
                    }
                    else if (removeExisting && action.bindings[i].overridePath != null)
                    {
                        action.RemoveBindingOverride(i);
                    }
                }
            }
        }
    }

    public static void RemoveAllBindingOverrides(this InputActionAsset asset) => asset.LoadBindingOverridesFromJson(null);

    internal static void Add(RebindingOperation operation) => operations.Add(operation);

    /// <summary>Called once per frame.</summary>
    internal static void Update()
    {
        if (operations.Count == 0)
        {
            return;
        }
        string[] used = Native.GetUsedControls();
        foreach (RebindingOperation operation in operations.ToArray())
        {
            ScriptRunner.Guard(() => operation.Update(used));
        }
        operations.RemoveAll(operation => !operation.started);
    }

    internal static void Clear() => operations.Clear();

    /// <summary>Waits for the player to choose a control.</summary>
    public sealed class RebindingOperation : IDisposable
    {
        private readonly int bindingIndex;
        private readonly List<string> excluded = ["<Mouse>/position", "<Mouse>/delta"];
        private readonly List<string> required = [];
        private string cancelPath = "<Keyboard>/escape";
        private Action<RebindingOperation>? onComplete;
        private Action<RebindingOperation>? onCancel;
        private float timeout;
        private float startTime;
        private int startFrame;
        private bool wasEnabled;

        internal RebindingOperation(InputAction action, int bindingIndex)
        {
            this.action = action;
            this.bindingIndex = bindingIndex;
        }

        public InputAction action { get; }
        /// <summary>Whether it is waiting.</summary>
        public bool started { get; private set; }
        public bool completed { get; private set; }
        public bool canceled { get; private set; }

        /// <summary>Ignores a control, or a whole device such as `&lt;Mouse&gt;`.</summary>
        public RebindingOperation WithControlsExcluding(string path)
        {
            excluded.Add(path);
            return this;
        }

        /// <summary>Accepts only controls that begin with this, for example
        /// `&lt;Gamepad&gt;`.</summary>
        public RebindingOperation WithControlsHavingToMatchPath(string path)
        {
            required.Add(path);
            return this;
        }

        /// <summary>The control that cancels it. Escape without this call.</summary>
        public RebindingOperation WithCancelingThrough(string path)
        {
            cancelPath = path;
            return this;
        }

        /// <summary>Cancels it after this many seconds.</summary>
        public RebindingOperation WithTimeout(float seconds)
        {
            timeout = seconds;
            return this;
        }

        public RebindingOperation OnComplete(Action<RebindingOperation> callback)
        {
            onComplete += callback;
            return this;
        }

        public RebindingOperation OnCancel(Action<RebindingOperation> callback)
        {
            onCancel += callback;
            return this;
        }

        public RebindingOperation Start()
        {
            if (!started)
            {
                started = true;
                completed = canceled = false;
                startTime = Time.unscaledTime;
                startFrame = Time.frameCount;
                wasEnabled = action.enabled;
                action.Disable();
                Add(this);
            }
            return this;
        }

        public void Cancel()
        {
            if (started)
            {
                Finish();
                canceled = true;
                onCancel?.Invoke(this);
            }
        }

        /// <summary>Stops waiting without calling anything.</summary>
        public void Dispose()
        {
            if (started)
            {
                Finish();
            }
        }

        internal void Update(string[] used)
        {
            // The control that the player has started this with does not count.
            if (!started || Time.frameCount == startFrame)
            {
                return;
            }
            if (Array.Exists(used, path => path == cancelPath) || (timeout > 0f && Time.unscaledTime - startTime > timeout))
            {
                Cancel();
                return;
            }
            string? chosen = Array.Find(used, IsAllowed);
            if (chosen == null)
            {
                return;
            }
            // A direction of a stick stands for the whole stick if the action needs one.
            bool isPart = action.bindings[bindingIndex].isPartOfComposite;
            if (!isPart && action.expectedControlType == "Vector2")
            {
                if (chosen.Split('/').Length < 3)
                {
                    return;
                }
                chosen = chosen[..chosen.LastIndexOf('/')];
            }
            Finish();
            action.ApplyBindingOverride(bindingIndex, chosen);
            completed = true;
            onComplete?.Invoke(this);
        }

        private bool IsAllowed(string path) =>
            !excluded.Exists(path.StartsWith) && (required.Count == 0 || required.Exists(path.StartsWith));

        private void Finish()
        {
            started = false;
            if (wasEnabled)
            {
                action.Enable();
            }
        }
    }
}
