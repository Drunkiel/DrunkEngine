using System;

namespace Engine;

/// <summary>A part of a game object.</summary>
public abstract class Component : Object
{
    private GameObject? owner;

    /// <summary>The object this component belongs to.</summary>
    public GameObject gameObject => IsDestroyed
        ? throw new MissingReferenceException($"The {GetType().Name} has been destroyed but is still used.")
        : owner ?? throw new InvalidOperationException(
            $"The {GetType().Name} does not belong to a game object. Create it with AddComponent instead of `new`.");

    public Transform transform => gameObject.transform;

    /// <summary>The name of the game object.</summary>
    public override string name
    {
        get => gameObject.name;
        set => gameObject.name = value;
    }

    public override int GetInstanceID() => HashCode.Combine(gameObject.Id, GetType());

    public T? GetComponent<T>() where T : class => gameObject.GetComponent<T>();
    public Component? GetComponent(Type type) => gameObject.GetComponent(type);
    public bool TryGetComponent<T>(out T component) where T : class => gameObject.TryGetComponent(out component);
    public T[] GetComponents<T>() where T : class => gameObject.GetComponents<T>();
    public T? GetComponentInChildren<T>(bool includeInactive = false) where T : class =>
        gameObject.GetComponentInChildren<T>(includeInactive);
    public T[] GetComponentsInChildren<T>(bool includeInactive = false) where T : class =>
        gameObject.GetComponentsInChildren<T>(includeInactive);
    public T? GetComponentInParent<T>() where T : class => gameObject.GetComponentInParent<T>();

    internal GameObject? Owner => owner;

    internal void Attach(GameObject gameObject) => owner = gameObject;
}
