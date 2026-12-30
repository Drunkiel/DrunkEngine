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

    protected GameObject? GetObject(int field) => ObjectTable.Get(Get<ulong>(field));

    /// <summary>The component of the object that the field refers to.</summary>
    protected T? GetObject<T>(int field) where T : Component => GetObject(field)?.GetComponent<T>();

    protected void SetObject(int field, GameObject? value) => Set(field, value != null ? value.Id : 0UL);

    protected void SetObject(int field, Component? value) => SetObject(field, value != null ? value.gameObject : null);

    protected Sprite? GetSprite(int field)
    {
        var id = Get<SpriteId>(field);
        return id.Texture == 0 ? null : new Sprite(id);
    }

    protected void SetSprite(int field, Sprite? value) => Set(field, value is null ? default : value.Id);

    protected Font? GetFont(int field)
    {
        ulong id = Get<ulong>(field);
        return id == 0 ? null : new Font(id);
    }

    protected void SetFont(int field, Font? value) => Set(field, value is null ? 0UL : value.Id);

    protected Mesh? GetMesh(int field)
    {
        var id = Get<AssetPart>(field);
        return id.Asset == 0 ? null : new Mesh(id);
    }

    protected void SetMesh(int field, Mesh? value) => Set(field, value?.Id ?? default);

    protected Material? GetMaterial(int field)
    {
        var id = Get<AssetPart>(field);
        return id.Asset == 0 ? null : new Material(id);
    }

    protected void SetMaterial(int field, Material? value) => Set(field, value?.Id ?? default);

    protected Texture? GetTexture(int field)
    {
        ulong id = Get<ulong>(field);
        return id == 0 ? null : new Texture(new AssetPart(id, 0));
    }

    protected void SetTexture(int field, Texture? value) => Set(field, value?.Id.Asset ?? 0UL);

    protected AudioClip? GetAudioClip(int field)
    {
        ulong id = Get<ulong>(field);
        return id == 0 ? null : new AudioClip(id);
    }

    protected void SetAudioClip(int field, AudioClip? value) => Set(field, value?.Id ?? 0UL);

    protected RuntimeAnimatorController? GetController(int field)
    {
        ulong id = Get<ulong>(field);
        return id == 0 ? null : new RuntimeAnimatorController(id);
    }

    protected void SetController(int field, RuntimeAnimatorController? value) => Set(field, value?.Id ?? 0UL);

    protected InputActionAsset? GetInputActions(int field)
    {
        ulong id = Get<ulong>(field);
        return id == 0 ? null : InputTable.Asset(id);
    }

    protected void SetInputActions(int field, InputActionAsset? value) => Set(field, value?.Id ?? 0UL);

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
    private static readonly Dictionary<int, Type> types = [];
    private static readonly Dictionary<Type, Type[]> matches = [];
    private static readonly List<Type> all = [];

    internal static void Clear()
    {
        indices.Clear();
        types.Clear();
        matches.Clear();
        all.Clear();
    }

    /// <summary>Makes the generated classes known.</summary>
    internal static void Register(Assembly assembly)
    {
        foreach (Type type in assembly.GetTypes())
        {
            if (type.IsSubclassOf(typeof(NativeComponent)) && !type.IsAbstract)
            {
                all.Add(type);
            }
        }
    }

    /// <summary>The class itself, or the components that are based on it, such as those
    /// that are a `Collider`.</summary>
    internal static Type[] Matching(Type type)
    {
        if (!matches.TryGetValue(type, out Type[]? result))
        {
            result = [.. all.FindAll(type.IsAssignableFrom)];
            matches.Add(type, result);
        }
        return result;
    }

    /// <summary>The class of the component with this number. Null if scripts cannot use
    /// it.</summary>
    internal static Type? At(int index)
    {
        if (types.Count == 0)
        {
            all.ForEach(type => types.Add(IndexOf(type), type));
        }
        return types.GetValueOrDefault(index);
    }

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
