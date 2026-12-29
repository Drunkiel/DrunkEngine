using System;
using System.Collections.Generic;
using Engine.Internal;

namespace Engine;

public delegate void UnityAction();
public delegate void UnityAction<T>(T value);

/// <summary>Methods that are called when something happens, for example when a button is
/// clicked.</summary>
public abstract class UnityEventBase
{
    private protected readonly List<Delegate> listeners = [];

    /// <summary>Removes the listeners that scripts have added. Those of the Inspector
    /// stay.</summary>
    public void RemoveAllListeners() => listeners.Clear();

    private protected void InvokeAll(Action<Delegate> invoke)
    {
        // Listeners may add or remove others.
        foreach (Delegate listener in listeners.ToArray())
        {
            ScriptRunner.Guard(() => invoke(listener));
        }
    }
}

public sealed class UnityEvent : UnityEventBase
{
    public void AddListener(UnityAction call) => listeners.Add(call);
    public void RemoveListener(UnityAction call) => listeners.Remove(call);
    public void Invoke() => InvokeAll(listener => ((UnityAction)listener)());
}

public sealed class UnityEvent<T> : UnityEventBase
{
    public void AddListener(UnityAction<T> call) => listeners.Add(call);
    public void RemoveListener(UnityAction<T> call) => listeners.Remove(call);
    public void Invoke(T value) => InvokeAll(listener => ((UnityAction<T>)listener)(value));
}
