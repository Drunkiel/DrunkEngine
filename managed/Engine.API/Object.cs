using System;
using System.Collections.Generic;
using Engine.Internal;

namespace Engine;

/// <summary>Thrown when a destroyed object is used.</summary>
public class MissingReferenceException(string message) : Exception(message);

/// <summary>Base of game objects and components. Compares equal to null once it is
/// destroyed.</summary>
public abstract class Object
{
    internal bool IsDestroyed { get; set; }

    public abstract string name { get; set; }

    public abstract int GetInstanceID();

    /// <summary>Removes a game object with everything below it, or a component, at the
    /// end of the frame.</summary>
    public static void Destroy(Object? obj, float t = 0f)
    {
        if (obj != null)
        {
            ScriptRunner.DestroyLater(obj, t);
        }
    }

    public static void DestroyImmediate(Object? obj)
    {
        if (obj != null)
        {
            ScriptRunner.DestroyNow(obj);
        }
    }

    /// <summary>Copies a game object with everything below it. For a component, copies
    /// its game object and returns the same component of the copy.</summary>
    public static T Instantiate<T>(T original) where T : Object => Copy(original, null, true, null, null);

    public static T Instantiate<T>(T original, Transform? parent, bool worldPositionStays = false) where T : Object =>
        Copy(original, parent, worldPositionStays, null, null);

    public static T Instantiate<T>(T original, Vector3 position, Quaternion rotation, Transform? parent = null) where T : Object =>
        Copy(original, parent, true, position, rotation);

    /// <summary>The same as <see cref="Prefab.Instantiate(Transform?)"/>.</summary>
    public static GameObject Instantiate(Prefab prefab, Transform? parent = null) => prefab.Instantiate(parent);

    public static GameObject Instantiate(Prefab prefab, Vector3 position, Quaternion rotation, Transform? parent = null) =>
        prefab.Instantiate(position, rotation, parent);

    /// <summary>An active component of this type or a derived one, or null.</summary>
    public static T? FindObjectOfType<T>(bool includeInactive = false) where T : class
    {
        T[] found = FindObjectsOfType<T>(includeInactive);
        return found.Length > 0 ? found[0] : null;
    }

    public static T[] FindObjectsOfType<T>(bool includeInactive = false) where T : class
    {
        var result = new List<T>();
        foreach (ulong id in ObjectTable.Candidates(typeof(T), includeInactive))
        {
            ObjectTable.Get(id)?.CollectComponents(typeof(T), result);
        }
        return [.. result];
    }

    public static T? FindFirstObjectByType<T>() where T : class => FindObjectOfType<T>();
    public static T? FindAnyObjectByType<T>() where T : class => FindObjectOfType<T>();

    private static T Copy<T>(T original, Transform? parent, bool worldPositionStays, Vector3? position, Quaternion? rotation)
        where T : Object
    {
        if (original == null)
        {
            throw new ArgumentNullException(nameof(original), "The object to instantiate is null or destroyed.");
        }
        GameObject source = original as GameObject ?? ((Component)(Object)original).gameObject;
        GameObject copy = ScriptRunner.Instantiate(source, parent, worldPositionStays, position, rotation);
        return original is GameObject
            ? (T)(Object)copy
            : (T)(Object)copy.GetComponent(original.GetType())!;
    }

    public static implicit operator bool(Object? obj) => obj != null;

    public static bool operator ==(Object? a, Object? b)
    {
        bool aIsNull = a is null || a.IsDestroyed;
        bool bIsNull = b is null || b.IsDestroyed;
        // There is only one object for everything in the scene.
        return aIsNull || bIsNull ? aIsNull && bIsNull : ReferenceEquals(a, b);
    }

    public static bool operator !=(Object? a, Object? b) => !(a == b);

    public override bool Equals(object? other) => ReferenceEquals(this, other);
    public override int GetHashCode() => base.GetHashCode();
    public override string ToString() => IsDestroyed ? "null" : $"{name} ({GetType().Name})";
}
