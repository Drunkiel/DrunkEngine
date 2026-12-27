using System;
using System.Collections;
using System.Collections.Generic;
using Engine.Internal;

namespace Engine;

/// <summary>A component that can be switched off.</summary>
public abstract class Behaviour : Component
{
    private bool isEnabled = true;

    /// <summary>Sets <see cref="enabled"/> before the script starts, without calling
    /// OnEnable or OnDisable.</summary>
    internal void InitializeEnabled(bool value) => isEnabled = value;

    public bool enabled
    {
        get => isEnabled;
        set
        {
            isEnabled = value;
            ScriptRunner.RefreshActive();
        }
    }

    /// <summary>Whether it is enabled and its game object is active.</summary>
    public bool isActiveAndEnabled => isEnabled && gameObject.activeInHierarchy;
}

/// <summary>
/// Base class of scripts. The engine calls these methods if a script has them, in this
/// order: Awake, OnEnable, Start, FixedUpdate, Update, LateUpdate, OnDisable, OnDestroy.
/// They may be private. OnApplicationQuit is called when the game stops.
/// </summary>
public abstract class MonoBehaviour : Behaviour
{
    /// <summary>Null while the constructor runs and after the script was destroyed.</summary>
    internal ScriptState? State { get; set; }

    /// <summary>Runs a method that returns IEnumerator over several frames. It continues
    /// after every <c>yield return</c>, until the game object becomes inactive.</summary>
    public Coroutine StartCoroutine(IEnumerator routine)
    {
        ArgumentNullException.ThrowIfNull(routine);
        if (State is not { } state || !gameObject.activeInHierarchy)
        {
            throw new InvalidOperationException("Coroutines can only be started on active game objects.");
        }
        var coroutine = new Coroutine(routine);
        state.Coroutines.Add(coroutine);
        // Runs until the first yield right away.
        ScriptRunner.Advance(this, coroutine);
        return coroutine;
    }

    public void StopCoroutine(Coroutine? routine) => routine?.Stop();

    public void StopCoroutine(IEnumerator routine)
    {
        foreach (Coroutine coroutine in new List<Coroutine>(State?.Coroutines ?? []))
        {
            if (coroutine.Runs(routine))
            {
                coroutine.Stop();
            }
        }
    }

    public void StopAllCoroutines()
    {
        foreach (Coroutine coroutine in State?.Coroutines ?? [])
        {
            coroutine.Stop();
        }
    }

    /// <summary>The same as <see cref="Debug.Log(object)"/>.</summary>
    public static void print(object? message) => Debug.Log(message);
}
