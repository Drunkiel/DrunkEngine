using System;
using System.Collections.Generic;

namespace Engine.Internal;

/// <summary>Makes sure that there is only one <see cref="GameObject"/> for every
/// object of the scene.</summary>
internal static class ObjectTable
{
    private static readonly Dictionary<ulong, GameObject> objects = [];

    /// <summary>Null for 0 and for objects that do not exist.</summary>
    internal static GameObject? Get(ulong id)
    {
        if (objects.TryGetValue(id, out GameObject? gameObject))
        {
            return gameObject;
        }
        if (id == 0 || !Native.Exists(id))
        {
            return null;
        }
        gameObject = new GameObject(id);
        objects.Add(id, gameObject);
        return gameObject;
    }

    internal static void Add(GameObject gameObject) => objects.Add(gameObject.Id, gameObject);

    /// <summary>Marks an object as destroyed.</summary>
    internal static void Remove(ulong id)
    {
        if (objects.Remove(id, out GameObject? gameObject))
        {
            gameObject.MarkDestroyed();
        }
    }

    internal static void Clear() => objects.Clear();

    /// <summary>Objects that may have a component of this type.</summary>
    internal static IEnumerable<ulong> Candidates(Type type, bool includeInactive)
    {
        if (type.IsSubclassOf(typeof(NativeComponent)))
        {
            return Native.FindWithComponent(ComponentTypes.IndexOf(type), includeInactive);
        }
        ulong[] ids = typeof(MonoBehaviour).IsAssignableFrom(type) || type.IsInterface
            ? Native.GetScriptObjects()
            : Native.FindWithComponent(Native.ComponentIndex("engine.transform"), true);
        return Array.FindAll(ids, id => includeInactive || Native.IsActiveInHierarchy(id));
    }
}
