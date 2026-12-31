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

/// <summary>Must match `InputState` in engine_input/src/keys.rs.</summary>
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

/// <summary>Must match `ActionData` in engine_input/src/actions.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct ActionData
{
    public Vector2 Value;
    public InputActionPhase Phase;
    public ActionFlags Flags;
}

/// <summary>Must match the constants of `ActionData` in engine_input/src/actions.rs.</summary>
[Flags]
internal enum ActionFlags
{
    Enabled = 1,
    Pressed = 1 << 1,
    PressedThisFrame = 1 << 2,
    ReleasedThisFrame = 1 << 3,
    PerformedThisFrame = 1 << 4,
}

/// <summary>Must match `ActionEvent` in engine_input/src/actions.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct ActionEvent
{
    public double Time;
    public double StartTime;
    public int Action;
    public int Phase;
    public Vector2 Value;
    public int Interaction;
    public int Padding;
}

/// <summary>Must match `GamepadState` in engine_input/src/system.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct GamepadState
{
    public fixed float Values[18];
    public uint PressedThisFrame;
    public uint ReleasedThisFrame;
}

/// <summary>Must match `UiMessageKind` in engine_scene/src/ui/events.rs.</summary>
internal enum UiMessageKind
{
    PointerEnter,
    PointerExit,
    PointerDown,
    PointerUp,
    BeginDrag,
    Drag,
    EndDrag,
    Drop,
    Scroll,
    Select,
    Deselect,
    Submit,
    Cancel,
    Clicked,
    ValueChanged,
    EndEdit,
}

/// <summary>Must match `UiMessage` in engine_scene/src/ui/events.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct UiMessage
{
    public ulong Target;
    public ulong Other;
    public UiMessageKind Kind;
    public int Button;
    public Vector2 Position;
    public Vector2 PressPosition;
    public Vector2 Delta;
    public Vector2 Scroll;
    public int ClickCount;
    public float Value;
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

    public delegate* unmanaged<ulong, int> GetLayer;
    public delegate* unmanaged<ulong, int, void> SetLayer;
    public delegate* unmanaged<byte*, int, int> FindLayer;
    public delegate* unmanaged<int, int> GetLayerName;

    public delegate* unmanaged<Vector3*, void> GetGravity;
    public delegate* unmanaged<Vector3*, void> SetGravity;
    public delegate* unmanaged<void> SyncTransforms;
    public delegate* unmanaged<Vector3*, float, Vector3*, float, int, int, ColliderHit*, int> Cast;
    public delegate* unmanaged<Vector3*, Vector3*, float, int, int, int> CastAll;
    public delegate* unmanaged<Vector3*, Vector3*, Quaternion*, int, int, int> Overlap;
    public delegate* unmanaged<Vector2*, void> GetGravity2D;
    public delegate* unmanaged<Vector2*, void> SetGravity2D;
    public delegate* unmanaged<void> SyncTransforms2D;
    public delegate* unmanaged<CastArguments2D*, ColliderHit*, int> Cast2D;
    public delegate* unmanaged<CastArguments2D*, int> CastAll2D;

    public delegate* unmanaged<ulong, ulong, int> GetSpriteName;
    public delegate* unmanaged<ulong, ulong, Vector2*, void> GetSpriteSize;
    public delegate* unmanaged<byte*, int, int, int> FindSprites;
    public delegate* unmanaged<byte*, int, ulong> FindFont;

    public delegate* unmanaged<ulong, int, int, AssetPart*, int> GetMaterial;
    public delegate* unmanaged<ulong, int, ulong, ulong, void> SetMaterial;
    public delegate* unmanaged<ulong, int> GetMaterialCount;
    public delegate* unmanaged<ulong, ulong, AssetPart*, void> DuplicateMaterial;
    public delegate* unmanaged<ulong, ulong, int> GetMaterialName;
    public delegate* unmanaged<ulong, ulong, int, float*, void> GetMaterialValue;
    public delegate* unmanaged<ulong, ulong, int, float*, void> SetMaterialValue;
    public delegate* unmanaged<ulong, ulong, int, AssetPart*, void> GetMaterialMap;
    public delegate* unmanaged<ulong, ulong, int, ulong, ulong, void> SetMaterialMap;
    public delegate* unmanaged<int, byte*, int, AssetPart*, int> FindAsset;
    public delegate* unmanaged<int, ulong, ulong, int> GetAssetName;
    public delegate* unmanaged<ulong, ulong, int*, void> GetTextureSize;
    public delegate* unmanaged<ulong, ulong, Vector3*, int*, void> GetMeshInfo;
    public delegate* unmanaged<ulong, ulong, ulong> CreateModel;
    public delegate* unmanaged<ulong, ulong, ulong> CreatePrefab;

    public delegate* unmanaged<int> GetInputAssets;
    public delegate* unmanaged<int, int, void> SetActionEnabled;
    public delegate* unmanaged<ulong, int, int, byte*, int, void> SetBindingOverride;
    public delegate* unmanaged<byte*, int, int, int> GetControlName;
    public delegate* unmanaged<int> GetUsedControls;
    public delegate* unmanaged<int> GetLastDevice;
    public delegate* unmanaged<int, GamepadState*, int> GetGamepad;
    public delegate* unmanaged<int> GetPlayerInputs;
    public delegate* unmanaged<ulong, int> GetPlayerInput;

    public delegate* unmanaged<ulong, int, int, int, float, float, int> ChangeState;
    public delegate* unmanaged<ulong, int, int, int> HasState;
    public delegate* unmanaged<ulong, int, int, AnimatorStateInfo*, void> GetStateInfo;
    public delegate* unmanaged<int, ulong, int, float, float> AudioValue;
    public delegate* unmanaged<byte*, int, int, int, float, float> MixerValue;
    public delegate* unmanaged<ulong, int, int> GetEventCalls;
    public delegate* unmanaged<ulong> GetSelected;
    public delegate* unmanaged<ulong, void> SetSelected;
    public delegate* unmanaged<ulong> GetEdited;
    public delegate* unmanaged<ulong, void> SetEdited;
    public delegate* unmanaged<ulong, int> GetInputText;
    public delegate* unmanaged<int> IsPointerOverUi;
    public delegate* unmanaged<int, int> GetApplication;
    public delegate* unmanaged<void> Quit;
    public delegate* unmanaged<int> SceneCount;
    public delegate* unmanaged<int, int> ScenePath;
    public delegate* unmanaged<int> ActiveScene;
    public delegate* unmanaged<int, int> LoadScene;
}

/// <summary>Identifies a sprite of the project. No sprite if the texture is 0.</summary>
[StructLayout(LayoutKind.Sequential)]
internal readonly record struct SpriteId(ulong Texture, ulong Sprite);

/// <summary>What `GetMeshInfo` returns.</summary>
internal readonly record struct MeshInfo(Vector3 Min, Vector3 Max, int Vertices, int Triangles, int Parts);

/// <summary>Identifies an asset, or something in it: a mesh, a material or an image in a
/// model. Nothing if the asset is 0.</summary>
[StructLayout(LayoutKind.Sequential)]
internal readonly record struct AssetPart(ulong Asset, ulong Part);

/// <summary>Must match `find_asset` in engine_scripting/src/native.rs.</summary>
internal enum AssetKind
{
    Material,
    Model,
    Texture,
    Mesh,
    Prefab,
    Controller,
    AudioClip,
}

/// <summary>Must match `MixerValue` in engine_audio/src/sources.rs.</summary>
internal enum MixerValue
{
    Volume,
    Mute,
    LowPass,
    HighPass,
    Echo,
    Reverb,
}

/// <summary>Must match `audio_value` in engine_scripting/src/native.rs.</summary>
internal enum AudioValue
{
    Volume,
    Pause,
    Length,
    Channels,
    Frequency,
}

/// <summary>Must match `animator_change_state` in engine_scripting/src/native.rs.</summary>
internal enum StateChange
{
    Play,
    CrossFade,
    FixedCrossFade,
}

/// <summary>Must match `material_value` in engine_scripting/src/native.rs.</summary>
internal enum MaterialProperty
{
    Shader,
    Surface,
    AlphaCutoff,
    DoubleSided,
    Color,
    Metallic,
    Smoothness,
    NormalStrength,
    OcclusionStrength,
    Emission,
    EmissionIntensity,
    Tiling,
    Offset,
}

/// <summary>In the order of `MaterialData::maps` in engine_assets.</summary>
internal enum MaterialMap
{
    Color,
    Metallic,
    Roughness,
    Normal,
    Occlusion,
    Emission,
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

    // Layers

    internal static int GetLayer(ulong id) => functions.GetLayer(id);
    internal static void SetLayer(ulong id, int layer) => functions.SetLayer(id, layer);
    internal static string GetLayerName(int layer) => TakeText(functions.GetLayerName(layer)) ?? "";

    /// <summary>-1 if there is no layer with this name.</summary>
    internal static int FindLayer(string name)
    {
        byte[] text = Encoding.UTF8.GetBytes(name);
        fixed (byte* pointer = text)
        {
            return functions.FindLayer(pointer, text.Length);
        }
    }

    // Physics

    internal static Vector3 GetGravity()
    {
        Vector3 gravity = default;
        functions.GetGravity(&gravity);
        return gravity;
    }

    internal static void SetGravity(Vector3 gravity) => functions.SetGravity(&gravity);
    internal static void SyncTransforms() => functions.SyncTransforms();

    internal static bool Cast(
        Vector3* origin, float radius, Vector3* direction, float maxDistance, int layers, bool includeTriggers, ColliderHit* hit) =>
        functions.Cast(origin, radius, direction, maxDistance, layers, includeTriggers ? 1 : 0, hit) != 0;

    internal static ColliderHit[] CastAll(Vector3* origin, Vector3* direction, float maxDistance, int layers, bool includeTriggers) =>
        TakeHits(functions.CastAll(origin, direction, maxDistance, layers, includeTriggers ? 1 : 0));

    internal static ColliderHit[] Overlap(Vector3* center, Vector3* size, Quaternion* rotation, int layers, bool includeTriggers) =>
        TakeHits(functions.Overlap(center, size, rotation, layers, includeTriggers ? 1 : 0));

    internal static Vector2 GetGravity2D()
    {
        Vector2 gravity = default;
        functions.GetGravity2D(&gravity);
        return gravity;
    }

    internal static void SetGravity2D(Vector2 gravity) => functions.SetGravity2D(&gravity);
    internal static void SyncTransforms2D() => functions.SyncTransforms2D();

    internal static bool Cast2D(CastArguments2D arguments, out ColliderHit hit)
    {
        ColliderHit result = default;
        bool found = functions.Cast2D(&arguments, &result) != 0;
        hit = result;
        return found;
    }

    internal static ColliderHit[] CastAll2D(CastArguments2D arguments) => TakeHits(functions.CastAll2D(&arguments));

    private static ColliderHit[] TakeHits(int count)
    {
        if (count <= 0)
        {
            return [];
        }
        var hits = new ColliderHit[count];
        fixed (ColliderHit* pointer = hits)
        {
            functions.CopyResult((byte*)pointer);
        }
        return hits;
    }

    // Assets

    internal static string GetSpriteName(SpriteId id) => TakeText(functions.GetSpriteName(id.Texture, id.Sprite)) ?? "";

    /// <summary>Zero if the sprite does not exist.</summary>
    internal static Vector2 GetSpriteSize(SpriteId id)
    {
        Vector2 size = default;
        functions.GetSpriteSize(id.Texture, id.Sprite, &size);
        return size;
    }

    internal static SpriteId[] FindSprites(string path, bool inFolders)
    {
        byte[] text = Encoding.UTF8.GetBytes(path);
        int count;
        fixed (byte* pointer = text)
        {
            count = functions.FindSprites(pointer, text.Length, inFolders ? 1 : 0);
        }
        if (count <= 0)
        {
            return [];
        }
        var ids = new SpriteId[count];
        fixed (SpriteId* pointer = ids)
        {
            functions.CopyResult((byte*)pointer);
        }
        return ids;
    }

    /// <summary>Null if there is no such asset.</summary>
    internal static AssetPart? FindAsset(AssetKind kind, string path)
    {
        byte[] text = Encoding.UTF8.GetBytes(path);
        AssetPart result;
        fixed (byte* pointer = text)
        {
            return functions.FindAsset((int)kind, pointer, text.Length, &result) != 0 ? result : null;
        }
    }

    internal static bool ChangeState(ulong id, int layer, int state, StateChange change, float a, float b) =>
        functions.ChangeState(id, layer, state, (int)change, a, b) != 0;

    internal static bool HasState(ulong id, int layer, int state) => functions.HasState(id, layer, state) != 0;

    /// <summary>Zeros if there is no such state.</summary>
    internal static AnimatorStateInfo GetStateInfo(ulong id, int layer, bool next)
    {
        AnimatorStateInfo result = default;
        functions.GetStateInfo(id, layer, next ? 1 : 0, &result);
        return result;
    }

    /// <summary>Changes the value if there is a new one.</summary>
    internal static float Audio(AudioValue kind, ulong clip, float? value) =>
        functions.AudioValue((int)kind, clip, value.HasValue ? 1 : 0, value ?? 0f);

    /// <summary>Changes the value if there is a new one.</summary>
    internal static float Mixer(string group, MixerValue kind, float? value)
    {
        byte[] text = Encoding.UTF8.GetBytes(group);
        fixed (byte* pointer = text)
        {
            return functions.MixerValue(pointer, text.Length, (int)kind, value.HasValue ? 1 : 0, value ?? 0f);
        }
    }

    internal static string GetAssetName(AssetKind kind, AssetPart id) =>
        TakeText(functions.GetAssetName((int)kind, id.Asset, id.Part)) ?? "";

    internal static (int Width, int Height) GetTextureSize(AssetPart id)
    {
        int* size = stackalloc int[2];
        functions.GetTextureSize(id.Asset, id.Part, size);
        return (size[0], size[1]);
    }

    /// <summary>Zeros if the mesh does not exist.</summary>
    internal static MeshInfo GetMeshInfo(AssetPart id)
    {
        Vector3* corners = stackalloc Vector3[2];
        int* counts = stackalloc int[3];
        functions.GetMeshInfo(id.Asset, id.Part, corners, counts);
        return new MeshInfo(corners[0], corners[1], counts[0], counts[1], counts[2]);
    }

    /// <summary>0 if the file cannot be read.</summary>
    internal static ulong CreatePrefab(ulong prefab, ulong parent) => functions.CreatePrefab(prefab, parent);

    internal static ulong CreateModel(ulong model, ulong parent) => functions.CreateModel(model, parent);

    // Materials

    internal static int GetMaterialCount(ulong id) => functions.GetMaterialCount(id);

    /// <summary>Null if the mesh of the object has no such part.</summary>
    internal static Material? GetMaterial(ulong id, int part, bool copy)
    {
        AssetPart material;
        return functions.GetMaterial(id, part, copy ? 1 : 0, &material) != 0 ? new Material(material) : null;
    }

    internal static void SetMaterial(ulong id, int part, Material? material)
    {
        AssetPart value = material?.Id ?? default;
        functions.SetMaterial(id, part, value.Asset, value.Part);
    }

    internal static AssetPart DuplicateMaterial(AssetPart id)
    {
        AssetPart copy = default;
        functions.DuplicateMaterial(id.Asset, id.Part, &copy);
        return copy;
    }

    internal static string GetMaterialName(AssetPart id) => TakeText(functions.GetMaterialName(id.Asset, id.Part)) ?? "";

    internal static Color GetMaterialValue(AssetPart id, MaterialProperty property)
    {
        Color value = default;
        functions.GetMaterialValue(id.Asset, id.Part, (int)property, (float*)&value);
        return value;
    }

    internal static void SetMaterialValue(AssetPart id, MaterialProperty property, Color value) =>
        functions.SetMaterialValue(id.Asset, id.Part, (int)property, (float*)&value);

    internal static Texture? GetMaterialMap(AssetPart id, MaterialMap map)
    {
        AssetPart texture = default;
        functions.GetMaterialMap(id.Asset, id.Part, (int)map, &texture);
        return texture.Asset == 0 ? null : new Texture(texture);
    }

    internal static void SetMaterialMap(AssetPart id, MaterialMap map, Texture? texture)
    {
        AssetPart value = texture?.Id ?? default;
        functions.SetMaterialMap(id.Asset, id.Part, (int)map, value.Asset, value.Part);
    }

    /// <summary>0 if there is no such font.</summary>
    internal static ulong FindFont(string path)
    {
        byte[] text = Encoding.UTF8.GetBytes(path);
        fixed (byte* pointer = text)
        {
            return functions.FindFont(pointer, text.Length);
        }
    }

    // Input

    /// <summary>JSON, see `get_input_assets` in native.rs.</summary>
    internal static byte[] GetInputAssets()
    {
        int length = functions.GetInputAssets();
        return length < 0 ? "[]"u8.ToArray() : TakeResult(length);
    }

    internal static void SetActionEnabled(int action, bool enabled) => functions.SetActionEnabled(action, enabled ? 1 : 0);

    /// <summary>Null uses the control in the file again.</summary>
    internal static void SetBindingOverride(ulong asset, int map, int binding, string? path)
    {
        byte[] text = Encoding.UTF8.GetBytes(path ?? "");
        fixed (byte* pointer = text)
        {
            functions.SetBindingOverride(asset, map, binding, pointer, path == null ? -1 : text.Length);
        }
    }

    internal static string GetControlName(string path, bool withDevice)
    {
        byte[] text = Encoding.UTF8.GetBytes(path);
        fixed (byte* pointer = text)
        {
            return TakeText(functions.GetControlName(pointer, text.Length, withDevice ? 1 : 0)) ?? "";
        }
    }

    /// <summary>Paths of the controls that were used in this frame.</summary>
    internal static string[] GetUsedControls() =>
        (TakeText(functions.GetUsedControls()) ?? "").Split('\n', StringSplitOptions.RemoveEmptyEntries);

    internal static string GetLastDevice() => TakeText(functions.GetLastDevice()) ?? "";

    /// <summary>Returns the number of gamepads.</summary>
    internal static int GetGamepad(int index, out GamepadState state)
    {
        GamepadState result = default;
        int count = functions.GetGamepad(index, &result);
        state = result;
        return count;
    }

    internal static ulong[] GetPlayerInputs() => TakeIds(functions.GetPlayerInputs());

    /// <summary>JSON, or null if there is no such component.</summary>
    internal static string? GetPlayerInput(ulong id) => TakeText(functions.GetPlayerInput(id));

    // User interfaces

    /// <summary>JSON, or null if the object is no button, slider or toggle.</summary>
    internal static string? GetEventCalls(ulong id, int number) => TakeText(functions.GetEventCalls(id, number));

    internal static ulong Selected
    {
        get => functions.GetSelected();
        set => functions.SetSelected(value);
    }

    /// <summary>The input field in which the player writes.</summary>
    internal static ulong Edited
    {
        get => functions.GetEdited();
        set => functions.SetEdited(value);
    }

    internal static string GetInputText(ulong id) => TakeText(functions.GetInputText(id)) ?? "";

    internal static bool IsPointerOverUi => functions.IsPointerOverUi() != 0;

    // Application

    internal static string CompanyName => TakeText(functions.GetApplication(0)) ?? "";
    internal static string ProductName => TakeText(functions.GetApplication(1)) ?? "";
    internal static string Version => TakeText(functions.GetApplication(2)) ?? "";
    internal static bool IsEditor => !string.IsNullOrEmpty(TakeText(functions.GetApplication(3)));
    internal static void Quit() => functions.Quit();

    // Scenes

    internal static int SceneCount => functions.SceneCount();
    internal static int ActiveScene => functions.ActiveScene();

    /// <summary>That of the open scene for -1.</summary>
    internal static string GetScenePath(int index) => TakeText(functions.ScenePath(index)) ?? "";

    internal static bool LoadScene(int index) => functions.LoadScene(index) != 0;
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

    public void Add(AudioClip? value) => Add(value?.Id ?? 0UL);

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
