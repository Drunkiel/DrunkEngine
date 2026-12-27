using System;
using System.Collections.Generic;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Engine.Internal;

/// <summary>The id under which the engine knows a component.</summary>
[AttributeUsage(AttributeTargets.Class)]
public sealed class NativeComponentAttribute(string id) : Attribute
{
    public string Id { get; } = id;
}

/// <summary>
/// Base of the classes that the editor generates for the components of the engine
/// and its plugins. The data stays in the engine.
/// </summary>
public abstract class NativeComponent : Component
{
    internal int ComponentIndex { get; set; }

    protected T Get<T>(int field) where T : unmanaged =>
        Native.TryGetField(gameObject.Id, ComponentIndex, field, out T value) ? value : throw Missing();

    protected string GetText(int field) =>
        Native.GetTextField(gameObject.Id, ComponentIndex, field) ?? throw Missing();

    protected void Set<T>(int field, T value) where T : unmanaged => Write(field, MemoryMarshal.AsBytes(new ReadOnlySpan<T>(in value)));

    protected void SetText(int field, string? value)
    {
        var bytes = new Arguments();
        bytes.Add(value);
        Write(field, bytes.Bytes);
    }

    protected void Call(int function, Arguments arguments) => Run(function, arguments);

    protected T Call<T>(int function, Arguments arguments) where T : unmanaged =>
        MemoryMarshal.Read<T>(Run(function, arguments));

    protected string CallText(int function, Arguments arguments) => Arguments.ReadText(Run(function, arguments));

    private void Write(int field, ReadOnlySpan<byte> bytes)
    {
        if (!Native.SetField(gameObject.Id, ComponentIndex, field, bytes))
        {
            throw Missing();
        }
    }

    private byte[] Run(int function, Arguments arguments) =>
        Native.Call(gameObject.Id, ComponentIndex, function, arguments.Bytes) ?? throw Missing();

    private MissingReferenceException Missing() =>
        new($"The {GetType().Name} does not exist any more, or it is used outside of the main thread.");
}

/// <summary>Finds the engine's number for a component class.</summary>
internal static class ComponentTypes
{
    // Contains types of the game, so it must be empty before the game can be unloaded.
    private static readonly Dictionary<Type, int> indices = [];

    internal static void Clear() => indices.Clear();

    internal static int IndexOf(Type type)
    {
        if (!indices.TryGetValue(type, out int index))
        {
            var attribute = type.GetCustomAttribute<NativeComponentAttribute>();
            index = attribute == null ? -1 : Native.ComponentIndex(attribute.Id);
            if (index < 0)
            {
                throw new ArgumentException($"{type.Name} is not a component that the engine knows.");
            }
            indices.Add(type, index);
        }
        return index;
    }

    internal static NativeComponent Create(Type type, GameObject gameObject)
    {
        var component = (NativeComponent)RuntimeHelpers.GetUninitializedObject(type);
        component.ComponentIndex = IndexOf(type);
        component.Attach(gameObject);
        return component;
    }
}
