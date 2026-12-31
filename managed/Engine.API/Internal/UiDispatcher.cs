using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json;

namespace Engine.Internal;

/// <summary>Tells scripts what happened in user interfaces.</summary>
internal static class UiDispatcher
{
    /// <summary>What a button of the mouse was pressed on.</summary>
    private struct Press
    {
        public GameObject? Down;
        public GameObject? Click;
        public GameObject? Drag;
    }

    private static UiMessage[] messages = [];
    private static int messageCount;
    private static readonly Press[] presses = new Press[3];
    /// <summary>Input fields have three events, and other controls only the first.</summary>
    private const int EventCount = 3;
    internal const int EndEdit = 1;
    internal const int Submit = 2;
    /// <summary>Listeners that scripts have added, by the object and the number of the event.</summary>
    private static readonly Dictionary<(ulong, int), UnityEventBase> events = [];

    internal static void Clear()
    {
        messageCount = 0;
        Array.Clear(presses);
        events.Clear();
    }

    internal static void Remove(ulong id)
    {
        for (int number = 0; number < EventCount; number++)
        {
            events.Remove((id, number));
        }
    }

    internal static T Event<T>(ulong id, int number = 0) where T : UnityEventBase, new()
    {
        if (events.GetValueOrDefault((id, number)) is not T found)
        {
            found = new T();
            events[(id, number)] = found;
        }
        return found;
    }

    /// <summary>Copies the messages for the next frame.</summary>
    internal static void SetFrame(ReadOnlySpan<UiMessage> newMessages)
    {
        if (messages.Length < newMessages.Length)
        {
            messages = new UiMessage[newMessages.Length * 2];
        }
        newMessages.CopyTo(messages);
        messageCount = newMessages.Length;
    }

    internal static void Dispatch()
    {
        for (int i = 0; i < messageCount; i++)
        {
            UiMessage message = messages[i];
            // Earlier messages may have destroyed it.
            if (ObjectTable.Get(message.Target) is { } target && Native.Exists(message.Target))
            {
                Dispatch(message, target);
            }
        }
        messageCount = 0;
    }

    private static void Dispatch(in UiMessage message, GameObject target)
    {
        ref Press press = ref presses[Math.Clamp(message.Button, 0, 2)];
        switch (message.Kind)
        {
            case UiMessageKind.PointerEnter:
                Send<IPointerEnterHandler>(target, message, (handler, data) => handler.OnPointerEnter(data));
                break;
            case UiMessageKind.PointerExit:
                Send<IPointerExitHandler>(target, message, (handler, data) => handler.OnPointerExit(data));
                break;
            case UiMessageKind.PointerDown:
                press = new Press
                {
                    Down = Above<IPointerDownHandler>(target, Controls.All),
                    Click = Above<IPointerClickHandler>(target, Controls.Clickable),
                };
                press.Down ??= press.Click;
                Send<IPointerDownHandler>(press.Down, message, (handler, data) => handler.OnPointerDown(data));
                break;
            case UiMessageKind.PointerUp:
                GameObject? clicked = press.Drag == null ? press.Click : null;
                Send<IPointerUpHandler>(press.Down, message, (handler, data) => handler.OnPointerUp(data));
                if (clicked != null
                    && ObjectTable.Get(message.Other) is { } current
                    && Above<IPointerClickHandler>(current, Controls.Clickable) == clicked)
                {
                    Send<IPointerClickHandler>(clicked, message, (handler, data) => handler.OnPointerClick(data));
                }
                break;
            case UiMessageKind.BeginDrag:
                press.Drag = Above<IDragHandler>(target, Controls.Draggable);
                Send<IBeginDragHandler>(press.Drag, message, (handler, data) => handler.OnBeginDrag(data));
                break;
            case UiMessageKind.Drag:
                Send<IDragHandler>(press.Drag, message, (handler, data) => handler.OnDrag(data));
                break;
            case UiMessageKind.Drop when press.Drag != null:
                Send<IDropHandler>(Above<IDropHandler>(target, 0), message, (handler, data) => handler.OnDrop(data));
                break;
            case UiMessageKind.EndDrag:
                Send<IEndDragHandler>(press.Drag, message, (handler, data) => handler.OnEndDrag(data));
                press.Drag = null;
                break;
            case UiMessageKind.Scroll:
                Send<IScrollHandler>(Above<IScrollHandler>(target, 0), message, (handler, data) => handler.OnScroll(data));
                break;
            case UiMessageKind.Select:
                Send<ISelectHandler>(target, message, (handler, data) => handler.OnSelect(data));
                break;
            case UiMessageKind.Deselect:
                Send<IDeselectHandler>(target, message, (handler, data) => handler.OnDeselect(data));
                break;
            case UiMessageKind.Submit:
                Send<ISubmitHandler>(target, message, (handler, data) => handler.OnSubmit(data));
                break;
            case UiMessageKind.Cancel:
                Send<ICancelHandler>(target, message, (handler, data) => handler.OnCancel(data));
                break;
            case UiMessageKind.Clicked:
                CallMethods(message.Target, null);
                Event<UnityEvent>(message.Target).Invoke();
                break;
            case UiMessageKind.ValueChanged when Is(message.Target, "engine.toggle"):
                CallMethods(message.Target, message.Value != 0f);
                Event<UnityEvent<bool>>(message.Target).Invoke(message.Value != 0f);
                break;
            case UiMessageKind.ValueChanged when Is(message.Target, "engine.dropdown"):
                CallMethods(message.Target, (int)message.Value);
                Event<UnityEvent<int>>(message.Target).Invoke((int)message.Value);
                break;
            case UiMessageKind.ValueChanged when Is(message.Target, "engine.input_field"):
                string written = Native.GetInputText(message.Target);
                CallMethods(message.Target, written);
                Event<UnityEvent<string>>(message.Target).Invoke(written);
                break;
            case UiMessageKind.EndEdit:
                string text = Native.GetInputText(message.Target);
                CallMethods(message.Target, text, EndEdit);
                Event<UnityEvent<string>>(message.Target, EndEdit).Invoke(text);
                if (message.Value != 0f)
                {
                    Event<UnityEvent<string>>(message.Target, Submit).Invoke(text);
                }
                break;
            case UiMessageKind.ValueChanged:
                CallMethods(message.Target, message.Value);
                Event<UnityEvent<float>>(message.Target).Invoke(message.Value);
                break;
        }
    }

    [Flags]
    private enum Controls
    {
        Clickable = 1,
        Draggable = 2,
        All = Clickable | Draggable,
    }

    private static readonly string[] clickable =
        ["engine.button", "engine.toggle", "engine.input_field", "engine.dropdown"];
    private static readonly string[] draggable =
        ["engine.slider", "engine.scrollbar", "engine.input_field", "engine.scroll_rect"];

    /// <summary>The object itself or the closest one above it with a script that has this
    /// interface. Buttons and other controls handle some events themselves, so nothing above
    /// them receives these.</summary>
    private static GameObject? Above<T>(GameObject target, Controls stops) where T : class
    {
        for (Transform? current = target.transform; current != null; current = current.parent)
        {
            GameObject gameObject = current.gameObject;
            ulong id = gameObject.Id;
            bool isStop = ((stops & Controls.Clickable) != 0 && Array.Exists(clickable, name => Is(id, name)))
                || ((stops & Controls.Draggable) != 0 && Array.Exists(draggable, name => Is(id, name)));
            if (isStop || gameObject.Scripts.Exists(script => script is T && script.State is { IsActive: true }))
            {
                return gameObject;
            }
        }
        return null;
    }

    private static bool Is(ulong id, string component) => Native.HasComponent(id, Native.ComponentIndex(component));

    private static void Send<T>(GameObject? target, in UiMessage message, Action<T, PointerEventData> call) where T : class
    {
        if (target == null)
        {
            return;
        }
        PointerEventData? data = null;
        foreach (MonoBehaviour script in target.Scripts.ToArray())
        {
            if (script is T handler && script.State is { IsActive: true })
            {
                data ??= Data(message);
                PointerEventData argument = data;
                ScriptRunner.Guard(() => call(handler, argument));
            }
        }
    }

    private static PointerEventData Data(in UiMessage message)
    {
        ref Press press = ref presses[Math.Clamp(message.Button, 0, 2)];
        bool hasOther = message.Kind == UiMessageKind.PointerUp;
        return new PointerEventData
        {
            selectedObject = ObjectTable.Get(Native.Selected),
            button = (PointerEventData.InputButton)message.Button,
            position = message.Position,
            pressPosition = message.PressPosition,
            delta = message.Delta,
            scrollDelta = message.Scroll,
            clickCount = message.ClickCount,
            pointerDrag = press.Drag,
            pointerCurrentRaycast = ObjectTable.Get(hasOther ? message.Other : message.Target),
        };
    }

    // Methods that were chosen in the Inspector

    /// <param name="id">The control.</param>
    /// <param name="value">Its value, for methods that want it.</param>
    /// <param name="number">Of the event.</param>
    private static void CallMethods(ulong id, object? value, int number = 0)
    {
        if (Native.GetEventCalls(id, number) is not { } text)
        {
            return;
        }
        using JsonDocument document = JsonDocument.Parse(text);
        foreach (JsonElement call in document.RootElement.EnumerateArray())
        {
            JsonElement copy = call.Clone();
            ScriptRunner.Guard(() => CallMethod(copy, value));
        }
    }

    private static void CallMethod(JsonElement call, object? value)
    {
        string className = call.GetProperty("class").GetString() ?? "";
        string methodName = call.GetProperty("method").GetString() ?? "";
        if (methodName.Length == 0)
        {
            return;
        }
        if (ObjectTable.Get(call.GetProperty("target").GetUInt64()) is not { } target)
        {
            Debug.LogWarning($"`{methodName}` cannot be called: its object does not exist.");
            return;
        }
        JsonElement json = call.GetProperty("argument");
        (string kind, object? argument) = call.GetProperty("kind").GetString() switch
        {
            "value" => (value switch { bool => "bool", int => "integer", string => "text", _ => "number" }, value),
            "bool" => ("bool", json.GetBoolean()),
            "integer" => ("integer", json.GetInt32()),
            "number" => ("number", json.GetSingle()),
            "text" => ("text", json.GetString()),
            _ => ("none", (object?)null),
        };
        // Must match `EventCall::GAME_OBJECT` in engine_scene.
        if (className == "GameObject")
        {
            if (methodName == "SetActive" && argument is bool active)
            {
                target.SetActive(active);
            }
            return;
        }
        MonoBehaviour? script = target.Scripts.Find(script => !script.IsDestroyed && script.GetType().FullName == className);
        if (script?.State == null)
        {
            Debug.LogWarning($"`{className}.{methodName}` cannot be called: `{target.name}` does not have this script.");
            return;
        }
        foreach ((MethodInfo method, string parameter) in script.State.Type.EventMethods())
        {
            if (method.Name == methodName && parameter == kind)
            {
                method.Invoke(script, BindingFlags.DoNotWrapExceptions, null, kind == "none" ? [] : [argument], null);
                return;
            }
        }
        Debug.LogWarning($"`{className}` has no public method `{methodName}` that can be called this way.");
    }
}

/// <summary>User interfaces for the classes that the editor generates.</summary>
public static class UiCalls
{
    public static T Event<T>(Component component) where T : UnityEventBase, new() =>
        UiDispatcher.Event<T>(component.gameObject.Id);

    /// <summary>After the player has finished a text.</summary>
    public static UnityEvent<string> EndEdit(Component field) =>
        UiDispatcher.Event<UnityEvent<string>>(field.gameObject.Id, UiDispatcher.EndEdit);

    /// <summary>After the player has finished a text with Return.</summary>
    public static UnityEvent<string> Submit(Component field) =>
        UiDispatcher.Event<UnityEvent<string>>(field.gameObject.Id, UiDispatcher.Submit);

    public static GameObject? Edited
    {
        get => ObjectTable.Get(Native.Edited);
        set => Native.Edited = value != null ? value.Id : 0;
    }

    public static GameObject? Selected
    {
        get => ObjectTable.Get(Native.Selected);
        set => Native.Selected = value != null ? value.Id : 0;
    }

    public static bool IsPointerOver => Native.IsPointerOverUi;
}
