using System;
using System.Reflection;
using System.Text;
using System.Text.Json;

namespace Engine.Internal;

/// <summary>Animators for the classes that the editor generates.</summary>
public static class AnimatorCalls
{
    /// <summary>Must match `name_hash` in engine_animation/src/instance.rs.</summary>
    public static int Hash(string name)
    {
        uint hash = 0x811c9dc5;
        foreach (byte value in Encoding.UTF8.GetBytes(name))
        {
            hash = unchecked((hash ^ value) * 0x01000193);
        }
        return unchecked((int)hash);
    }

    /// <summary>NaN for the time stands for the start of a state that is not active yet.</summary>
    public static void Play(Component animator, int state, string? name, int layer, float time)
    {
        float start = float.IsFinite(time) ? time : float.NaN;
        Report(Native.ChangeState(animator.gameObject.Id, layer, state, StateChange.Play, start, 0f), animator, state, name);
    }

    public static void CrossFade(Component animator, int state, string? name, float duration, bool isFixed, int layer, float offset)
    {
        StateChange change = isFixed ? StateChange.FixedCrossFade : StateChange.CrossFade;
        float start = float.IsFinite(offset) ? offset : 0f;
        Report(Native.ChangeState(animator.gameObject.Id, layer, state, change, duration, start), animator, state, name);
    }

    public static bool HasState(Component animator, int layer, int state) =>
        Native.HasState(animator.gameObject.Id, layer, state);

    public static AnimatorStateInfo StateInfo(Component animator, int layer, bool next) =>
        Native.GetStateInfo(animator.gameObject.Id, layer, next);

    /// <summary>The Transform of an object, or null for 0.</summary>
    public static Transform? Object(ulong id) => ObjectTable.Get(id)?.transform;

    private static void Report(bool found, Component animator, int state, string? name)
    {
        if (!found)
        {
            string text = name != null ? $"called `{name}`" : $"with the hash {state}";
            Debug.LogWarning($"The Animator of `{animator.gameObject.name}` has no state {text}.");
        }
    }

    // Events of clips

    /// <param name="json">A list of events, each with the `object` and the `function`.</param>
    internal static void SendEvents(JsonElement json)
    {
        foreach (JsonElement element in json.EnumerateArray())
        {
            // Earlier events may have destroyed the object.
            ulong id = element.GetProperty("object").GetUInt64();
            if (!Native.Exists(id) || ObjectTable.Get(id) is not { } target)
            {
                continue;
            }
            var data = new AnimationEvent
            {
                functionName = element.GetProperty("function").GetString() ?? "",
                time = element.GetProperty("time").GetSingle(),
                floatParameter = element.GetProperty("number").GetSingle(),
                intParameter = element.GetProperty("integer").GetInt32(),
                stringParameter = element.GetProperty("text").GetString() ?? "",
            };
            Send(target, data);
        }
    }

    private static void Send(GameObject target, AnimationEvent data)
    {
        bool found = false;
        foreach (MonoBehaviour script in target.Scripts.ToArray())
        {
            if (script.IsDestroyed || FindMethod(script.GetType(), data.functionName) is not { } method)
            {
                continue;
            }
            found = true;
            if (script.State is { IsActive: true })
            {
                ParameterInfo[] parameters = method.GetParameters();
                object?[] arguments = parameters.Length == 0 ? [] : [Argument(parameters[0].ParameterType, data)];
                ScriptRunner.Guard(() => method.Invoke(script, BindingFlags.DoNotWrapExceptions, null, arguments, null));
            }
        }
        if (!found)
        {
            Debug.LogWarning($"An animation of `{target.name}` calls `{data.functionName}`, but none of its scripts has such a method.");
        }
    }

    private static MethodInfo? FindMethod(Type type, string name)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        for (Type? current = type; current != null && current != typeof(MonoBehaviour); current = current.BaseType)
        {
            foreach (MethodInfo method in current.GetMethods(flags))
            {
                ParameterInfo[] parameters = method.GetParameters();
                if (method.Name == name && !method.IsGenericMethod
                    && (parameters.Length == 0 || (parameters.Length == 1 && IsSupported(parameters[0].ParameterType))))
                {
                    return method;
                }
            }
        }
        return null;
    }

    private static bool IsSupported(Type type) =>
        type == typeof(float) || type == typeof(int) || type == typeof(string) || type == typeof(AnimationEvent);

    private static object Argument(Type type, AnimationEvent data)
    {
        if (type == typeof(float))
        {
            return data.floatParameter;
        }
        if (type == typeof(int))
        {
            return data.intParameter;
        }
        return type == typeof(string) ? data.stringParameter : data;
    }
}
