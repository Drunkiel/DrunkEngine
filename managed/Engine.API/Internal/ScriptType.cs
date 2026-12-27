using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;

namespace Engine.Internal;

/// <summary>What the engine needs to know about a class of scripts.</summary>
internal sealed class ScriptType
{
    // Contain types of the game, so they must be empty before it can be unloaded.
    private static readonly Dictionary<Type, ScriptType> byType = [];
    private static readonly Dictionary<string, ScriptType> byName = [];

    private readonly MethodInfo? start;
    private readonly MethodInfo?[] messages;

    private ScriptType(Type type)
    {
        Type = type;
        messages = Array.ConvertAll(Enum.GetNames<Message>(), name => FindMethod(type, name, typeof(void)));
        start = FindMethod(type, "Start", typeof(void)) ?? FindMethod(type, "Start", typeof(IEnumerator));
        Fields = ScriptField.Collect(type);
    }

    internal Type Type { get; }
    internal string Name => Type.FullName!;
    internal ScriptField[] Fields { get; }

    internal static IEnumerable<ScriptType> All => byName.Values;

    /// <summary>Makes the scripts of the game known by their names.</summary>
    internal static void Register(Assembly assembly)
    {
        foreach (Type type in assembly.GetTypes())
        {
            if (typeof(MonoBehaviour).IsAssignableFrom(type) && !type.IsAbstract && !type.ContainsGenericParameters)
            {
                byName.Add(type.FullName!, Of(type));
            }
        }
    }

    internal static void Clear()
    {
        byType.Clear();
        byName.Clear();
    }

    internal static ScriptType? Find(string name) => byName.GetValueOrDefault(name);

    internal static ScriptType Of(Type type)
    {
        if (!byType.TryGetValue(type, out ScriptType? result))
        {
            result = new ScriptType(type);
            byType.Add(type, result);
        }
        return result;
    }

    /// <summary>Null if the script does not have the method.</summary>
    internal Action? Bind(Message message, MonoBehaviour script) =>
        messages[(int)message]?.CreateDelegate<Action>(script);

    /// <summary>Calls Start. Returns its coroutine if it is one.</summary>
    internal IEnumerator? CallStart(MonoBehaviour script)
    {
        if (start == null)
        {
            return null;
        }
        if (start.ReturnType == typeof(void))
        {
            start.CreateDelegate<Action>(script)();
            return null;
        }
        return start.CreateDelegate<Func<IEnumerator>>(script)();
    }

    /// <summary>Private methods of base classes count too, the most derived one wins.</summary>
    private static MethodInfo? FindMethod(Type type, string name, Type returnType)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        for (Type? current = type; current != null && current != typeof(MonoBehaviour); current = current.BaseType)
        {
            MethodInfo? method = current.GetMethod(name, flags, Type.EmptyTypes);
            if (method?.ReturnType == returnType)
            {
                return method;
            }
        }
        return null;
    }
}

/// <summary>Methods of scripts that the engine calls. The names are those of the
/// methods.</summary>
internal enum Message
{
    Awake,
    OnEnable,
    FixedUpdate,
    Update,
    LateUpdate,
    OnDisable,
    OnDestroy,
    OnApplicationQuit,
}

/// <summary>The state of one script in the running game.</summary>
internal sealed class ScriptState(ScriptType type, MonoBehaviour script)
{
    internal ScriptType Type { get; } = type;
    internal List<Coroutine> Coroutines { get; } = [];
    internal Action? FixedUpdate { get; } = type.Bind(Message.FixedUpdate, script);
    internal Action? Update { get; } = type.Bind(Message.Update, script);
    internal Action? LateUpdate { get; } = type.Bind(Message.LateUpdate, script);

    internal bool IsAwake { get; set; }
    internal bool IsStarted { get; set; }
    /// <summary>OnEnable was called, and OnDisable was not called since.</summary>
    internal bool IsActive { get; set; }
}
