using System;
using System.Collections.Generic;
using Engine.Internal;

namespace Engine;

/// <summary>Shapes for <see cref="GameObject.CreatePrimitive"/>.</summary>
// In the order of `PrimitiveMesh` in engine_scene.
public enum PrimitiveType
{
    Cube,
    Sphere,
    Capsule,
    Cylinder,
    Plane,
    Quad,
}

/// <summary>An object of the scene. Components make up what it is and does.</summary>
public sealed class GameObject : Object
{
    internal ulong Id { get; }

    /// <summary>In the order they were added.</summary>
    internal List<MonoBehaviour> Scripts { get; } = [];

    private readonly Dictionary<Type, NativeComponent> nativeComponents = [];

    /// <summary>Creates an object without a parent.</summary>
    public GameObject(string name = "New Game Object", params Type[] components) : this(Native.Create(name))
    {
        if (Id == 0)
        {
            throw new InvalidOperationException("Game objects can only be created on the main thread while the game runs.");
        }
        ObjectTable.Add(this);
        foreach (Type component in components)
        {
            AddComponent(component);
        }
    }

    internal GameObject(ulong id)
    {
        Id = id;
        transform = new Transform();
        transform.Attach(this);
    }

    public static GameObject CreatePrimitive(PrimitiveType type) =>
        ObjectTable.Get(Native.CreatePrimitive(type)) ?? throw new InvalidOperationException("The object could not be created.");

    /// <summary>The first active object with this name. `A/B` finds B below A.</summary>
    public static GameObject? Find(string name) => ObjectTable.Get(Native.Find(name));

    public Transform transform { get; }
    public GameObject gameObject => this;

    public override string name
    {
        get => Native.GetName(CheckedId);
        set => Native.SetName(CheckedId, value);
    }

    /// <summary>Whether the object itself is active, no matter what its parents are.</summary>
    public bool activeSelf => Native.IsActiveSelf(CheckedId);

    /// <summary>Whether the object and all its parents are active.</summary>
    public bool activeInHierarchy => Native.IsActiveInHierarchy(CheckedId);

    /// <summary>Inactive objects and everything below them are not drawn, and their
    /// scripts do not run.</summary>
    public void SetActive(bool value)
    {
        Native.SetActive(CheckedId, value);
        ScriptRunner.RefreshActive();
    }

    /// <summary>From 0 to 31. Decides which objects collide with each other, and which
    /// ones <see cref="LayerMask"/> selects.</summary>
    public int layer
    {
        get => Native.GetLayer(CheckedId);
        set
        {
            if (value is < 0 or > 31)
            {
                throw new ArgumentOutOfRangeException(nameof(value), "Layers are numbered from 0 to 31.");
            }
            Native.SetLayer(CheckedId, value);
        }
    }

    public override int GetInstanceID() => unchecked((int)Id);

    // Components

    public T AddComponent<T>() where T : Component => (T)AddComponent(typeof(T));

    public Component AddComponent(Type componentType)
    {
        ulong id = CheckedId;
        if (typeof(MonoBehaviour).IsAssignableFrom(componentType))
        {
            return ScriptRunner.AddScript(this, componentType);
        }
        if (componentType == typeof(Transform))
        {
            throw new ArgumentException("Every game object already has a Transform.");
        }
        int index = ComponentTypes.IndexOf(componentType);
        if (!Native.AddComponent(id, index))
        {
            Debug.LogWarning($"`{name}` already has a {componentType.Name}. An object can have one of each type.");
        }
        return GetComponent(componentType)!;
    }

    public T? GetComponent<T>() where T : class => GetComponent(typeof(T)) as T;

    /// <summary>The first component of this type, a derived type, or with this
    /// interface. Null if there is none.</summary>
    public Component? GetComponent(Type type)
    {
        ulong id = CheckedId;
        if (type.IsInstanceOfType(transform))
        {
            return transform;
        }
        if (type.IsSubclassOf(typeof(NativeComponent)))
        {
            foreach (Type match in ComponentTypes.Matching(type))
            {
                if (Native.HasComponent(id, ComponentTypes.IndexOf(match)))
                {
                    return GetNative(match);
                }
            }
            return null;
        }
        foreach (MonoBehaviour script in Scripts)
        {
            if (!script.IsDestroyed && type.IsInstanceOfType(script))
            {
                return script;
            }
        }
        return null;
    }

    public bool TryGetComponent<T>(out T component) where T : class
    {
        T? found = GetComponent<T>();
        component = found!;
        return found != null;
    }

    public T[] GetComponents<T>() where T : class
    {
        var result = new List<T>();
        CollectComponents(typeof(T), result);
        return [.. result];
    }

    public T? GetComponentInChildren<T>(bool includeInactive = false) where T : class
    {
        T[] found = GetComponentsInChildren<T>(includeInactive);
        return found.Length > 0 ? found[0] : null;
    }

    /// <summary>Also searches this object.</summary>
    public T[] GetComponentsInChildren<T>(bool includeInactive = false) where T : class
    {
        var result = new List<T>();
        foreach (ulong id in Native.GetDescendants(CheckedId))
        {
            if (includeInactive || Native.IsActiveInHierarchy(id))
            {
                ObjectTable.Get(id)?.CollectComponents(typeof(T), result);
            }
        }
        return [.. result];
    }

    /// <summary>Also searches this object.</summary>
    public T? GetComponentInParent<T>() where T : class
    {
        for (Transform? current = transform; current != null; current = current.parent)
        {
            if (current.gameObject.GetComponent<T>() is { } found)
            {
                return found;
            }
        }
        return null;
    }

    internal void CollectComponents<T>(Type type, List<T> result) where T : class
    {
        if (type.IsSubclassOf(typeof(NativeComponent)))
        {
            foreach (Type match in ComponentTypes.Matching(type))
            {
                if (Native.HasComponent(CheckedId, ComponentTypes.IndexOf(match)) && GetNative(match) is T component)
                {
                    result.Add(component);
                }
            }
            return;
        }
        if (transform is T sameTransform)
        {
            result.Add(sameTransform);
        }
        foreach (MonoBehaviour script in Scripts)
        {
            if (!script.IsDestroyed && script is T match)
            {
                result.Add(match);
            }
        }
    }

    internal void RemoveNative(NativeComponent component)
    {
        component.IsDestroyed = true;
        nativeComponents.Remove(component.GetType());
        Native.RemoveComponent(Id, component.ComponentIndex);
    }

    internal void MarkDestroyed()
    {
        IsDestroyed = true;
        transform.IsDestroyed = true;
        foreach (NativeComponent component in nativeComponents.Values)
        {
            component.IsDestroyed = true;
        }
    }

    private NativeComponent GetNative(Type type)
    {
        if (!nativeComponents.TryGetValue(type, out NativeComponent? component))
        {
            component = ComponentTypes.Create(type, this);
            nativeComponents.Add(type, component);
        }
        return component;
    }

    private ulong CheckedId => IsDestroyed
        ? throw new MissingReferenceException("The game object has been destroyed but is still used.")
        : Id;
}
