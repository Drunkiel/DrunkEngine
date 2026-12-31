using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Engine.Internal;

namespace Engine.Managed;

/// <summary>Must match `ManagedFunctions` in engine_scripting/src/runtime.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct ManagedFunctions
{
    public delegate* unmanaged<byte*, int, int> Load;
    public delegate* unmanaged<float, void> Start;
    public delegate* unmanaged<FrameInfo*, void> BeginFrame;
    public delegate* unmanaged<void> FixedUpdate;
    public delegate* unmanaged<CollisionMessage*, int, void> SendCollisions;
    public delegate* unmanaged<void> Update;
    public delegate* unmanaged<byte*, int, void> SendAnimationEvents;
    public delegate* unmanaged<ulong*, int, int, void> SendAnimatorMessages;
    public delegate* unmanaged<void> LateUpdate;
    public delegate* unmanaged<void> LeaveScene;
    public delegate* unmanaged<void> Stop;
    public delegate* unmanaged<ulong, void> SaveValues;
    public delegate* unmanaged<ulong, byte*, int, byte*, int, byte*, int, void> SetValue;
    public delegate* unmanaged<ulong, byte*, int, int, void> SetEnabled;
}

/// <summary>Must match `FrameInfo` in engine_scripting/src/runtime.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FrameInfo
{
    public double Time;
    public float DeltaTime;
    public float UnscaledDeltaTime;
    public float FixedDeltaTime;
    public float Padding;
    public InputState Input;
    public ActionData* Actions;
    public ActionEvent* ActionEvents;
    public UiMessage* UiMessages;
    public int ActionCount;
    public int ActionEventCount;
    public int UiMessageCount;
    public int EndPadding;
}

/// <summary>The functions that the engine calls. None of them may throw, because
/// exceptions cannot pass through Rust.</summary>
internal static unsafe class Bootstrap
{
    /// <summary>Called once, before everything else. Returns 0 if both sides do not
    /// agree on the size of the tables.</summary>
    [UnmanagedCallersOnly]
    internal static int Initialize(NativeFunctions* native, int nativeSize, ManagedFunctions* managed, int managedSize)
    {
        if (nativeSize != sizeof(NativeFunctions) || managedSize != sizeof(ManagedFunctions))
        {
            return 0;
        }
        Native.Initialize(native);
        *managed = new ManagedFunctions
        {
            Load = &Load,
            Start = &Start,
            BeginFrame = &BeginFrame,
            FixedUpdate = &FixedUpdate,
            SendCollisions = &SendCollisions,
            Update = &Update,
            SendAnimationEvents = &SendAnimationEvents,
            SendAnimatorMessages = &SendAnimatorMessages,
            LateUpdate = &LateUpdate,
            LeaveScene = &LeaveScene,
            Stop = &Stop,
            SaveValues = &SaveValues,
            SetValue = &SetValue,
            SetEnabled = &SetEnabled,
        };
        return 1;
    }

    /// <summary>Returns 1 and the description of the scripts as text, or 0.</summary>
    [UnmanagedCallersOnly]
    private static int Load(byte* path, int length)
    {
        string text = Text(path, length);
        return Guard(() => Native.ReturnText(ScriptAssembly.Load(text))) ? 1 : 0;
    }

    [UnmanagedCallersOnly]
    private static void Start(float timeScale) => Guard(() => ScriptRunner.Start(timeScale));

    [UnmanagedCallersOnly]
    private static void BeginFrame(FrameInfo* info)
    {
        FrameInfo frame = *info;
        Time.timeAsDouble = frame.Time;
        Time.deltaTime = frame.DeltaTime;
        Time.unscaledDeltaTime = frame.UnscaledDeltaTime;
        Time.unscaledTime += frame.UnscaledDeltaTime;
        Time.fixedDeltaTime = frame.FixedDeltaTime;
        Input.SetState(frame.Input);
        Screen.width = (int)frame.Input.ScreenWidth;
        Screen.height = (int)frame.Input.ScreenHeight;
        InputTable.SetFrame(
            new ReadOnlySpan<ActionData>(frame.Actions, frame.ActionCount),
            new ReadOnlySpan<ActionEvent>(frame.ActionEvents, frame.ActionEventCount));
        UiDispatcher.SetFrame(new ReadOnlySpan<UiMessage>(frame.UiMessages, frame.UiMessageCount));
        Guard(ScriptRunner.BeginFrame);
    }

    [UnmanagedCallersOnly]
    private static void FixedUpdate() => Guard(ScriptRunner.FixedUpdate);

    [UnmanagedCallersOnly]
    private static void SendCollisions(CollisionMessage* messages, int count) =>
        Guard(() => ScriptRunner.SendCollisions(new ReadOnlySpan<CollisionMessage>(messages, count)));

    [UnmanagedCallersOnly]
    private static void Update() => Guard(ScriptRunner.Update);

    [UnmanagedCallersOnly]
    private static void SendAnimationEvents(byte* json, int length)
    {
        string text = Text(json, length);
        Guard(() =>
        {
            using JsonDocument document = JsonDocument.Parse(text);
            AnimatorCalls.SendEvents(document.RootElement);
        });
    }

    [UnmanagedCallersOnly]
    private static void SendAnimatorMessages(ulong* ids, int count, int isIK) =>
        Guard(() => ScriptRunner.SendAnimatorMessages(new ReadOnlySpan<ulong>(ids, count), isIK != 0));

    [UnmanagedCallersOnly]
    private static void LateUpdate() => Guard(ScriptRunner.LateUpdate);

    [UnmanagedCallersOnly]
    private static void LeaveScene() => Guard(ScriptRunner.LeaveScene);

    [UnmanagedCallersOnly]
    private static void Stop() => Guard(ScriptRunner.Stop);

    [UnmanagedCallersOnly]
    private static void SaveValues(ulong id) => Guard(() => ScriptRunner.SaveValues(id));

    [UnmanagedCallersOnly]
    private static void SetValue(ulong id, byte* className, int classLength, byte* field, int fieldLength, byte* json, int jsonLength)
    {
        string classText = Text(className, classLength);
        string fieldText = Text(field, fieldLength);
        string jsonText = Text(json, jsonLength);
        Guard(() =>
        {
            using JsonDocument document = JsonDocument.Parse(jsonText);
            ScriptRunner.SetValue(id, classText, fieldText, document.RootElement);
        });
    }

    [UnmanagedCallersOnly]
    private static void SetEnabled(ulong id, byte* className, int classLength, int enabled)
    {
        string classText = Text(className, classLength);
        Guard(() => ScriptRunner.SetEnabled(id, classText, enabled != 0));
    }

    private static string Text(byte* text, int length) => Encoding.UTF8.GetString(text, length);

    private static bool Guard(Action action)
    {
        try
        {
            action();
            return true;
        }
        catch (Exception exception)
        {
            Debug.LogException(exception);
            return false;
        }
    }
}
