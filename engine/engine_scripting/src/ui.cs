namespace Engine
{
    using Engine.Internal;

    /// <summary>A control that the player can use: a button, slider or toggle.</summary>
    public abstract class Selectable : NativeComponent
    {
        public abstract bool interactable { get; set; }
        public abstract Color normalColor { get; set; }
        /// <summary>While the pointer is over it.</summary>
        public abstract Color highlightedColor { get; set; }
        public abstract Color pressedColor { get; set; }
        /// <summary>While the keyboard and gamepads use it.</summary>
        public abstract Color selectedColor { get; set; }
        public abstract Color disabledColor { get; set; }
        /// <summary>How many seconds a change of the color takes.</summary>
        public abstract float fadeDuration { get; set; }
        /// <summary>The image that changes its color. Null for that of the same object.</summary>
        public abstract Image targetGraphic { get; set; }
        public abstract NavigationMode navigation { get; set; }

        /// <summary>Lets the keyboard and gamepads use this control.</summary>
        public void Select() => UiCalls.Selected = gameObject;
    }

    public partial class Button
    {
        /// <summary>The player has clicked the button. Methods chosen in the Inspector are
        /// called first.</summary>
        public UnityEvent onClick => UiCalls.Event<UnityEvent>(this);
    }

    public partial class Slider
    {
        /// <summary>The player has changed the value. Not called for changes by
        /// scripts.</summary>
        public UnityEvent<float> onValueChanged => UiCalls.Event<UnityEvent<float>>(this);
    }

    public partial class Toggle
    {
        /// <summary>The player has turned it on or off. Not called for changes by
        /// scripts.</summary>
        public UnityEvent<bool> onValueChanged => UiCalls.Event<UnityEvent<bool>>(this);
    }

    public partial class EventSystem
    {
        /// <summary>The one in the scene, or null.</summary>
        public static EventSystem current => FindObjectOfType<EventSystem>();

        /// <summary>The element that the keyboard and gamepads use, or null.</summary>
        public GameObject currentSelectedGameObject => UiCalls.Selected;

        /// <summary>Null for none.</summary>
        public void SetSelectedGameObject(GameObject selected) => UiCalls.Selected = selected;

        /// <summary>Whether the mouse is over a user interface. Use it so that a click on a
        /// button does not also fire a weapon.</summary>
        public bool IsPointerOverGameObject() => UiCalls.IsPointerOver;
    }

    public partial class PlayerInput
    {
        /// <summary>The map whose actions call methods.</summary>
        public InputActionMap currentActionMap => InputCalls.CurrentMap(gameObject);

        /// <summary>Uses the actions of another map, for example in a vehicle. Those of the
        /// previous one are disabled.</summary>
        public void SwitchCurrentActionMap(string mapName) => InputCalls.SwitchMap(gameObject, mapName);

        /// <summary>The control scheme with the device that the player used last, for example
        /// `Gamepad`. `OnControlsChanged` is called when it changes.</summary>
        public string currentControlScheme => InputCalls.ControlScheme(gameObject);
    }
}
