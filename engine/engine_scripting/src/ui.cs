namespace Engine
{
    using Engine.Internal;

    /// <summary>A control that the player can use, for example a button.</summary>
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
        /// <summary>Whether the selection goes from the last control on to the first
        /// one.</summary>
        public abstract bool wrapAround { get; set; }
        /// <summary>The control above, if the navigation is explicit.</summary>
        public abstract RectTransform selectOnUp { get; set; }
        public abstract RectTransform selectOnDown { get; set; }
        public abstract RectTransform selectOnLeft { get; set; }
        public abstract RectTransform selectOnRight { get; set; }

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

    public partial class Scrollbar
    {
        /// <summary>The player has moved it. Not called for changes by scripts, nor when the
        /// contents were scrolled in another way.</summary>
        public UnityEvent<float> onValueChanged => UiCalls.Event<UnityEvent<float>>(this);
    }

    public partial class InputField
    {
        /// <summary>The player has changed the text.</summary>
        public UnityEvent<string> onValueChanged => UiCalls.Event<UnityEvent<string>>(this);

        /// <summary>The player has finished writing, in any way.</summary>
        public UnityEvent<string> onEndEdit => UiCalls.EndEdit(this);

        /// <summary>The player has finished writing with Return or the key `Done`.</summary>
        public UnityEvent<string> onSubmit => UiCalls.Submit(this);

        /// <summary>Whether the player writes in this field.</summary>
        public bool isFocused => UiCalls.Edited == gameObject;

        /// <summary>Lets the player write in this field from the next frame on.</summary>
        public void ActivateInputField() => UiCalls.Edited = gameObject;

        /// <summary>Ends writing in this field.</summary>
        public void DeactivateInputField()
        {
            if (isFocused)
            {
                UiCalls.Edited = null;
            }
        }
    }

    public partial class Dropdown
    {
        /// <summary>The player has chosen another option. The value is its number.</summary>
        public UnityEvent<int> onValueChanged => UiCalls.Event<UnityEvent<int>>(this);

        /// <summary>The number of options.</summary>
        public int optionCount => options.Length == 0 ? 0 : options.Split('\n').Length;

        /// <summary>The text of the chosen option. Empty if there is none.</summary>
        public string selectedText
        {
            get
            {
                string[] all = options.Split('\n');
                return value >= 0 && value < all.Length ? all[value] : "";
            }
        }

        public void ClearOptions() => options = "";

        /// <summary>Adds options after those that are there.</summary>
        public void AddOptions(System.Collections.Generic.IEnumerable<string> texts)
        {
            // One option is one line.
            string added = string.Join("\n", System.Linq.Enumerable.Select(texts, text => text.Replace('\n', ' ')));
            if (added.Length > 0)
            {
                options = options.Length == 0 ? added : options + "\n" + added;
            }
        }
    }

    public partial class ScrollRect
    {
        /// <summary>Shows the start of the contents.</summary>
        public void ScrollToTop() => MoveTo(0f);

        /// <summary>Shows the end of the contents, for example the last line of a
        /// chat.</summary>
        public void ScrollToBottom() => MoveTo(1e6f);

        private void MoveTo(float y)
        {
            // The scroll view does not let contents move further than to their end.
            if (content is { } moved)
            {
                moved.anchoredPosition = new Vector2(moved.anchoredPosition.x, y);
            }
        }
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
