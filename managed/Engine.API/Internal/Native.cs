using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Engine.Internal;

internal enum LogLevel
{
    Error = 1,
    Warning = 2,
    Info = 3,
}

/// <summary>Must match `TransformPart` in engine_scripting/src/native.rs.</summary>
internal enum TransformPart
{
    LocalPosition,
    LocalEulerAngles,
    LocalScale,
    LocalRotation,
    Position,
    Rotation,
    LossyScale,
}

/// <summary>One bit for every <see cref="KeyCode"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct KeySet
{
    public ulong Low;
    public ulong High;

    public readonly bool Contains(int key) => ((key < 64 ? Low >> key : High >> (key - 64)) & 1) != 0;
}

/// <summary>Must match `InputState` in engine_scripting/src/input.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct InputState
{
    public KeySet Held;
    public KeySet Pressed;
    public KeySet Released;
    public float MouseX;
    public float MouseY;
    public float MouseDeltaX;
    public float MouseDeltaY;
    public float ScrollX;
    public float ScrollY;
    public float ScreenWidth;
    public float ScreenHeight;
}

/// <summary>
/// The functions of the engine. Must match `NativeFunctions` in
/// engine_scripting/src/native.rs. Results of unknown length are kept by the
/// engine and fetched with <see cref="CopyResult"/>.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct NativeFunctions
{
    public delegate* unmanaged<int, byte*, int, void> Log;
    public delegate* unmanaged<byte*, void> CopyResult;
    public delegate* unmanaged<byte*, int, void> ReturnText;
    public delegate* unmanaged<float, void> SetTimeScale;
    public delegate* unmanaged<byte*, int, float> GetAxis;

    public delegate* unmanaged<ulong, int> Exists;
    public delegate* unmanaged<ulong, int> IsActiveInHierarchy;
    public delegate* unmanaged<ulong, int> IsActiveSelf;
    public delegate* unmanaged<ulong, int, void> SetActive;
    public delegate* unmanaged<ulong, int> GetName;
    public delegate* unmanaged<ulong, byte*, int, void> SetName;
    public delegate* unmanaged<ulong, ulong> GetParent;
    public delegate* unmanaged<ulong, ulong, int, int> SetParent;
    public delegate* unmanaged<ulong, int> GetChildren;
    public delegate* unmanaged<ulong, int> GetDescendants;
    public delegate* unmanaged<byte*, int, ulong> Create;
    public delegate* unmanaged<int, ulong> CreatePrimitive;
    public delegate* unmanaged<ulong, ulong> Duplicate;
    public delegate* unmanaged<ulong, void> Remove;
    public delegate* unmanaged<byte*, int, ulong> Find;

    public delegate* unmanaged<byte*, int, int> ComponentIndex;
    public delegate* unmanaged<int, int, int> FindWithComponent;
    public delegate* unmanaged<ulong, int, int> HasComponent;
    public delegate* unmanaged<ulong, int, int> AddComponent;
    public delegate* unmanaged<ulong, int, void> RemoveComponent;
    public delegate* unmanaged<ulong, int, int, byte*, int, int> GetField;
    public delegate* unmanaged<ulong, int, int, byte*, int, int> SetField;
    public delegate* unmanaged<ulong, int, int, byte*, int, int> Call;

    public delegate* unmanaged<ulong, int, float*, int> GetTransform;
    public delegate* unmanaged<ulong, int, float*, int> SetTransform;

    public delegate* unmanaged<ulong> ScriptsRevision;
    public delegate* unmanaged<int> GetScriptObjects;
    public delegate* unmanaged<ulong, int> GetScripts;
    public delegate* unmanaged<ulong, byte*, int, void> AddScript;
    public delegate* unmanaged<ulong, byte*, int, void> RemoveScript;
    public delegate* unmanaged<ulong, byte*, int, int, byte*, int, void> SetScript;
}

/// <summary>Calls into the engine with C# types.</summary>
internal static unsafe class Native
{
    private static NativeFunctions functions;

    internal static void Initialize(NativeFunctions* table) => functions = *table;

    // Text and lists

    private static byte[] TakeResult(int length)
    {
        var result = new byte[length];
        fixed (byte* pointer = result)
        {
            functions.CopyResult(pointer);
        }
        return result;
    }

    private static string? TakeText(int length) =>
        length < 0 ? null : Encoding.UTF8.GetString(TakeResult(length));

    private static ulong[] TakeIds(int count)
    {
        if (count <= 0)
        {
            return [];
        }
        var ids = new ulong[count];
        fixed (ulong* pointer = ids)
        {
            functions.CopyResult((byte*)pointer);
        }
        return ids;
    }

    // Application

    internal static void Log(LogLevel level, string message)
    {
        byte[] text = Encoding.UTF8.GetBytes(message);
        fixed (byte* pointer = text)
        {
            functions.Log((int)level, pointer, text.Length);
        }
    }

    internal static void ReturnText(ReadOnlySpan<byte> text)
    {
        fixed (byte* pointer = text)
        {
            functions.ReturnText(pointer, text.Length);
        }
    }

    internal static void SetTimeScale(float scale) => functions.SetTimeScale(scale);

    internal static float GetAxis(string name)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        fixed (byte* pointer = text)
        {
            return functions.GetAxis(pointer, text.Length);
        }
    }

    // Objects

    internal static bool Exists(ulong id) => functions.Exists(id) != 0;
    internal static bool IsActiveInHierarchy(ulong id) => functions.IsActiveInHierarchy(id) != 0;
    internal static bool IsActiveSelf(ulong id) => functions.IsActiveSelf(id) != 0;
    internal static void SetActive(ulong id, bool active) => functions.SetActive(id, active ? 1 : 0);
    internal static string GetName(ulong id) => TakeText(functions.GetName(id)) ?? "";
    internal static ulong GetParent(ulong id) => functions.GetParent(id);
    internal static bool SetParent(ulong id, ulong parent, bool worldPositionStays) =>
        functions.SetParent(id, parent, worldPositionStays ? 1 : 0) != 0;

    /// <summary>The children of an object, or the roots for 0.</summary>
    internal static ulong[] GetChildren(ulong id) => TakeIds(functions.GetChildren(id));

    /// <summary>The object itself and everything below it, parents first.</summary>
    internal static ulong[] GetDescendants(ulong id) => TakeIds(functions.GetDescendants(id));

    internal static ulong CreatePrimitive(PrimitiveType type) => functions.CreatePrimitive((int)type);
    internal static ulong Duplicate(ulong id) => functions.Duplicate(id);
    internal static void Remove(ulong id) => functions.Remove(id);

    internal static void SetName(ulong id, string name)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        fixed (byte* pointer = text)
        {
            functions.SetName(id, pointer, text.Length);
        }
    }

    internal static ulong Create(string name)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        fixed (byte* pointer = text)
        {
            return functions.Create(pointer, text.Length);
        }
    }

    /// <summary>The first active object with this name or path, or 0.</summary>
    internal static ulong Find(string name)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        fixed (byte* pointer = text)
        {
            return functions.Find(pointer, text.Length);
        }
    }

    // Components

    /// <summary>-1 if there is no such component.</summary>
    internal static int ComponentIndex(string id)
    {
        byte[] text = Encoding.UTF8.GetBytes(id);
        fixed (byte* pointer = text)
        {
            return functions.ComponentIndex(pointer, text.Length);
        }
    }

    internal static ulong[] FindWithComponent(int component, bool includeInactive) =>
        TakeIds(functions.FindWithComponent(component, includeInactive ? 1 : 0));

    internal static bool HasComponent(ulong id, int component) => functions.HasComponent(id, component) != 0;
    internal static bool AddComponent(ulong id, int component) => functions.AddComponent(id, component) != 0;
    internal static void RemoveComponent(ulong id, int component) => functions.RemoveComponent(id, component);

    internal static bool TryGetField<T>(ulong id, int component, int field, out T value) where T : unmanaged
    {
        T result = default;
        bool found = functions.GetField(id, component, field, (byte*)&result, sizeof(T)) == sizeof(T);
        value = result;
        return found;
    }

    internal static string? GetTextField(ulong id, int component, int field)
    {
        // Values that do not fit are not written, but their length is returned.
        int length = functions.GetField(id, component, field, null, 0);
        if (length < 0)
        {
            return null;
        }
        var bytes = new byte[length];
        fixed (byte* pointer = bytes)
        {
            functions.GetField(id, component, field, pointer, length);
        }
        return Arguments.ReadText(bytes);
    }

    internal static bool SetField(ulong id, int component, int field, ReadOnlySpan<byte> value)
    {
        fixed (byte* pointer = value)
        {
            return functions.SetField(id, component, field, pointer, value.Length) != 0;
        }
    }

    /// <summary>Returns null if the function could not be called.</summary>
    internal static byte[]? Call(ulong id, int component, int function, ReadOnlySpan<byte> arguments)
    {
        fixed (byte* pointer = arguments)
        {
            int length = functions.Call(id, component, function, pointer, arguments.Length);
            return length < 0 ? null : TakeResult(length);
        }
    }

    internal static bool TryGetTransform<T>(ulong id, TransformPart part, out T value) where T : unmanaged
    {
        T result = default;
        bool found = functions.GetTransform(id, (int)part, (float*)&result) != 0;
        value = result;
        return found;
    }

    internal static bool SetTransform<T>(ulong id, TransformPart part, T value) where T : unmanaged =>
        functions.SetTransform(id, (int)part, (float*)&value) != 0;

    // Scripts

    /// <summary>Changes whenever scripts are added or removed anywhere.</summary>
    internal static ulong ScriptsRevision => functions.ScriptsRevision();

    internal static ulong[] GetScriptObjects() => TakeIds(functions.GetScriptObjects());

    /// <summary>JSON: a list of objects with `class`, `enabled` and `values`.</summary>
    internal static byte[] GetScripts(ulong id)
    {
        int length = functions.GetScripts(id);
        return length < 0 ? "[]"u8.ToArray() : TakeResult(length);
    }

    internal static void AddScript(ulong id, string className)
    {
        byte[] text = Encoding.UTF8.GetBytes(className);
        fixed (byte* pointer = text)
        {
            functions.AddScript(id, pointer, text.Length);
        }
    }

    internal static void RemoveScript(ulong id, string className)
    {
        byte[] text = Encoding.UTF8.GetBytes(className);
        fixed (byte* pointer = text)
        {
            functions.RemoveScript(id, pointer, text.Length);
        }
    }

    internal static void SetScript(ulong id, string className, bool enabled, ReadOnlySpan<byte> values)
    {
        byte[] text = Encoding.UTF8.GetBytes(className);
        fixed (byte* pointer = text, jsonPointer = values)
        {
            functions.SetScript(id, pointer, text.Length, enabled ? 1 : 0, jsonPointer, values.Length);
        }
    }
}

/// <summary>Values for a call of a component function, one after the other.</summary>
public struct Arguments
{
    private byte[]? bytes;
    private int length;

    internal readonly ReadOnlySpan<byte> Bytes => bytes.AsSpan(0, length);

    public void Add<T>(T value) where T : unmanaged
    {
        int size = Unsafe.SizeOf<T>();
        MemoryMarshal.Write(Reserve(size), in value);
    }

    public void Add(string? value)
    {
        value ??= "";
        int size = Encoding.UTF8.GetByteCount(value);
        Add(size);
        Encoding.UTF8.GetBytes(value, Reserve(size));
    }

    internal static string ReadText(ReadOnlySpan<byte> bytes) =>
        Encoding.UTF8.GetString(bytes.Slice(sizeof(int), MemoryMarshal.Read<int>(bytes)));

    private Span<byte> Reserve(int size)
    {
        int start = length;
        length += size;
        if (bytes == null || bytes.Length < length)
        {
            Array.Resize(ref bytes, Math.Max(length, 32));
        }
        return bytes.AsSpan(start, size);
    }
}
