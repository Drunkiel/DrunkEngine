using System;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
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
    private readonly CollisionMethod?[] collisions;
    private readonly MethodInfo? animatorIK;

    private readonly Dictionary<string, MethodInfo?> inputMethods = [];

    private ScriptType(Type type)
    {
        Type = type;
        messages = Array.ConvertAll(Enum.GetNames<Message>(), name => FindMethod(type, name, typeof(void)));
        collisions = [.. Enumerable.Range(0, CollisionMethod.Names.Length).Select(kind => CollisionMethod.Find(type, kind))];
        animatorIK = FindMethod(type, "OnAnimatorIK", typeof(void), [typeof(int)]);
        start = FindMethod(type, "Start", typeof(void)) ?? FindMethod(type, "Start", typeof(IEnumerator));
        Fields = ScriptField.Collect(type);
    }

    internal Type Type { get; }
    internal string Name => Type.FullName!;
    internal ScriptField[] Fields { get; }

    /// <summary>One bit for every kind of collision message that the class
    /// receives.</summary>
    internal int CollisionMessages
    {
        get
        {
            int bits = 0;
            for (int kind = 0; kind < collisions.Length; kind++)
            {
                bits |= collisions[kind] != null ? 1 << kind : 0;
            }
            return bits;
        }
    }

    /// <summary>Null if the class does not receive any.</summary>
    internal Action<CollisionMessage>?[]? BindCollisions(MonoBehaviour script) =>
        CollisionMessages == 0 ? null : Array.ConvertAll(collisions, method => method?.Bind(script));

    internal static IEnumerable<ScriptType> All => byName.Values;

    /// <summary>Makes the scripts of the game known by their names.</summary>
    internal static void Register(Assembly assembly)
    {
        ComponentTypes.Register(assembly);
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

    internal bool HasAnimatorMove => messages[(int)Message.OnAnimatorMove] != null;
    internal bool HasAnimatorIK => animatorIK != null;

    internal Action<int>? BindAnimatorIK(MonoBehaviour script) => animatorIK?.CreateDelegate<Action<int>>(script);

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

    /// <summary>Calls a method such as `OnJump`, with the value if it has a parameter for
    /// it.</summary>
    internal void CallInput(MonoBehaviour script, string name, Func<Type, object?> argument)
    {
        if (!inputMethods.TryGetValue(name, out MethodInfo? method))
        {
            method = FindInputMethod(name);
            inputMethods.Add(name, method);
        }
        if (method == null)
        {
            return;
        }
        ParameterInfo[] parameters = method.GetParameters();
        object?[] arguments = parameters.Length == 0 ? [] : [argument(parameters[0].ParameterType)];
        method.Invoke(script, BindingFlags.DoNotWrapExceptions, null, arguments, null);
    }

    private MethodInfo? FindInputMethod(string name)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        for (Type? current = Type; current != null && current != typeof(MonoBehaviour); current = current.BaseType)
        {
            foreach (MethodInfo method in current.GetMethods(flags))
            {
                ParameterInfo[] parameters = method.GetParameters();
                if (method.Name == name
                    && (parameters.Length == 0
                        || (parameters.Length == 1 && PlayerInputs.IsArgument(parameters[0].ParameterType))))
                {
                    return method;
                }
            }
        }
        return null;
    }

    /// <summary>The public methods that a button can call: those without a result and with
    /// at most one parameter of a simple type.</summary>
    internal IEnumerable<(MethodInfo Method, string Parameter)> EventMethods()
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly;
        var names = new HashSet<string>();
        for (Type? current = Type; current != null && current != typeof(MonoBehaviour); current = current.BaseType)
        {
            foreach (MethodInfo method in current.GetMethods(flags))
            {
                ParameterInfo[] parameters = method.GetParameters();
                if (method.ReturnType != typeof(void) || method.IsGenericMethod || parameters.Length > 1)
                {
                    continue;
                }
                string? parameter = parameters.Length == 0 ? "none" : ParameterKind(parameters[0].ParameterType);
                if (parameter != null && names.Add(method.Name + "/" + parameter))
                {
                    yield return (method, parameter);
                }
            }
        }
    }

    /// <summary>Must match `MethodParameter` in engine_scripting/src/classes.rs.</summary>
    private static string? ParameterKind(Type type)
    {
        if (type == typeof(bool))
        {
            return "bool";
        }
        if (type == typeof(int))
        {
            return "integer";
        }
        if (type == typeof(float))
        {
            return "number";
        }
        return type == typeof(string) ? "text" : null;
    }

    /// <summary>Private methods of base classes count too, the most derived one wins.</summary>
    private static MethodInfo? FindMethod(Type type, string name, Type returnType, Type[]? parameters = null)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        for (Type? current = type; current != null && current != typeof(MonoBehaviour); current = current.BaseType)
        {
            MethodInfo? method = current.GetMethod(name, flags, parameters ?? Type.EmptyTypes);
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
    OnAnimatorMove,
}

/// <summary>The state of one script in the running game.</summary>
internal sealed class ScriptState(ScriptType type, MonoBehaviour script)
{
    internal ScriptType Type { get; } = type;
    internal List<Coroutine> Coroutines { get; } = [];
    internal Action? FixedUpdate { get; } = type.Bind(Message.FixedUpdate, script);
    internal Action? Update { get; } = type.Bind(Message.Update, script);
    internal Action? LateUpdate { get; } = type.Bind(Message.LateUpdate, script);

    internal Action? AnimatorMove { get; } = type.Bind(Message.OnAnimatorMove, script);
    internal Action<int>? AnimatorIK { get; } = type.BindAnimatorIK(script);

    /// <summary>By the kind of the message.</summary>
    internal Action<CollisionMessage>?[]? Collisions { get; } = type.BindCollisions(script);

    internal bool IsAwake { get; set; }
    internal bool IsStarted { get; set; }
    /// <summary>OnEnable was called, and OnDisable was not called since.</summary>
    internal bool IsActive { get; set; }
}
