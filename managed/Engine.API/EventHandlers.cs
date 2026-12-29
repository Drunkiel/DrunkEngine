namespace Engine;

/// <summary>What happened in a user interface.</summary>
public class BaseEventData
{
    /// <summary>The element that the keyboard and gamepads use.</summary>
    public GameObject? selectedObject { get; internal init; }
}

/// <summary>What the pointer did.</summary>
public class PointerEventData : BaseEventData
{
    // In the order of the buttons of the engine.
    public enum InputButton
    {
        Left,
        Right,
        Middle,
    }

    public InputButton button { get; internal init; }
    /// <summary>In pixels from the bottom left corner of the picture.</summary>
    public Vector2 position { get; internal init; }
    public Vector2 pressPosition { get; internal init; }
    /// <summary>Since the last frame.</summary>
    public Vector2 delta { get; internal init; }
    public Vector2 scrollDelta { get; internal init; }
    /// <summary>2 for a double click.</summary>
    public int clickCount { get; internal init; }
    /// <summary>The object that is dragged, or null.</summary>
    public GameObject? pointerDrag { get; internal init; }
    /// <summary>The element in front under the pointer.</summary>
    public GameObject? pointerCurrentRaycast { get; internal init; }
}

// Scripts receive events by implementing these interfaces. If the element under the pointer
// has no such script, the closest object above it that has one receives the event.

public interface IEventSystemHandler;

public interface IPointerEnterHandler : IEventSystemHandler
{
    /// <summary>Also called if the pointer enters an element below this one.</summary>
    void OnPointerEnter(PointerEventData eventData);
}

public interface IPointerExitHandler : IEventSystemHandler
{
    void OnPointerExit(PointerEventData eventData);
}

public interface IPointerDownHandler : IEventSystemHandler
{
    void OnPointerDown(PointerEventData eventData);
}

public interface IPointerUpHandler : IEventSystemHandler
{
    /// <summary>Called for the object where the button was pressed.</summary>
    void OnPointerUp(PointerEventData eventData);
}

public interface IPointerClickHandler : IEventSystemHandler
{
    /// <summary>The button was pressed and released on the object.</summary>
    void OnPointerClick(PointerEventData eventData);
}

public interface IBeginDragHandler : IEventSystemHandler
{
    void OnBeginDrag(PointerEventData eventData);
}

/// <summary>Needed for all events about dragging.</summary>
public interface IDragHandler : IEventSystemHandler
{
    void OnDrag(PointerEventData eventData);
}

public interface IEndDragHandler : IEventSystemHandler
{
    void OnEndDrag(PointerEventData eventData);
}

public interface IDropHandler : IEventSystemHandler
{
    /// <summary>Something was dropped on the object; <see cref="PointerEventData.pointerDrag"/>
    /// tells what.</summary>
    void OnDrop(PointerEventData eventData);
}

public interface IScrollHandler : IEventSystemHandler
{
    void OnScroll(PointerEventData eventData);
}

public interface ISelectHandler : IEventSystemHandler
{
    void OnSelect(BaseEventData eventData);
}

public interface IDeselectHandler : IEventSystemHandler
{
    void OnDeselect(BaseEventData eventData);
}

public interface ISubmitHandler : IEventSystemHandler
{
    void OnSubmit(BaseEventData eventData);
}

public interface ICancelHandler : IEventSystemHandler
{
    void OnCancel(BaseEventData eventData);
}
