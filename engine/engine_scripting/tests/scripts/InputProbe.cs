using System.Collections.Generic;
using Engine;

/// Uses input actions and events of user interfaces.
public class InputProbe : MonoBehaviour, IPointerClickHandler, IPointerEnterHandler, IDragHandler, IDropHandler
{
    public InputActionReference jump;
    public InputActionAsset asset;
    public Button button;
    public Slider slider;
    public string results = "";
    public string log = "";
    Controls controls;

    void Check(string name, bool ok)
    {
        results += ok ? "" : name + ";";
    }

    void Awake() => controls = new Controls();

    void Start()
    {
        InputAction action = controls.Player.Jump;
        Check("same action", jump.action == action && asset.FindAction("Player/Jump") == action && asset["jump"] == action);
        Check("description", action.name == "Jump" && action.type == InputActionType.Button && action.actionMap.name == "Player");
        Check("enabled", action.enabled && controls.UI.enabled && !controls.Car.enabled);
        Check("bindings", action.bindings.Count == 2 && action.GetBindingDisplayString("Keyboard&Mouse") == "Space");
        Check("composite", controls.Player.Move.GetBindingDisplayString(0) == "W/S/A/D");
        Check("group", controls.Player.Move.GetBindingDisplayString("Gamepad") == "Left Stick");
        Check("no gamepad", Gamepad.current == null && Gamepad.all.Count == 0);
        action.started += context => log += "started,";
        action.performed += OnJumpPerformed;
        action.canceled += context => log += "canceled,";
        controls.Player.Charge.performed += context =>
            log += context.interaction is HoldInteraction ? "charged," : "wrong,";
        button.onClick.AddListener(() => log += "click,");
        slider.onValueChanged.AddListener(value => log += $"slider {value},");
    }

    void OnJumpPerformed(InputAction.CallbackContext context) => log += $"jump {context.ReadValue<float>()},";

    // Called by the Player Input.
    void OnMove(InputValue value) => log += $"move {value.Get<Vector2>()},";
    void OnJump() => log += "message,";
    void OnDrive() => log += "drive,";

    // Called by the button.
    public void Play() => log += "play,";
    public void Volume(float value) => log += $"volume {value},";
    public void Mode(string mode) => log += $"mode {mode},";
    public int NotOffered() => 0;

    public void OnPointerClick(PointerEventData data) => log += $"clicked {data.button} {data.clickCount},";
    public void OnPointerEnter(PointerEventData data) => log += "enter,";
    public void OnDrag(PointerEventData data) => log += $"drag {data.pointerDrag.name},";
    public void OnDrop(PointerEventData data) => log += "drop,";

    /// Called by the test at certain points.
    public string command
    {
        get => "";
        set { }
    }

    public int step;
    int done;

    void Update()
    {
        if (done == step)
        {
            return;
        }
        done = step;
        InputAction action = controls.Player.Jump;
        switch (step)
        {
            case 1:
                action.PerformInteractiveRebinding(0).OnComplete(operation => log += "chosen,").Start();
                break;
            case 2:
                Check("rebound", action.bindings[0].effectivePath == "<Keyboard>/k" && action.GetBindingDisplayString(0) == "K" && action.enabled);
                PlayerPrefs.SetString("controls", asset.SaveBindingOverridesAsJson());
                PlayerPrefs.SetInt("number", 3);
                PlayerPrefs.Save();
                break;
            case 3:
                asset.RemoveAllBindingOverrides();
                Check("removed", action.bindings[0].overridePath == null);
                asset.LoadBindingOverridesFromJson(PlayerPrefs.GetString("controls"));
                Check("loaded", action.bindings[0].overridePath == "<Keyboard>/k" && PlayerPrefs.GetInt("number") == 3);
                PlayerPrefs.DeleteAll();
                GetComponent<PlayerInput>().SwitchCurrentActionMap("Car");
                Check("switched", GetComponent<PlayerInput>().currentActionMap == controls.Car.Get() && !action.enabled);
                break;
            case 4:
                Check("scheme", GetComponent<PlayerInput>().currentControlScheme == "Keyboard&Mouse");
                EventSystem.current.SetSelectedGameObject(slider.gameObject);
                Check("selected", EventSystem.current.currentSelectedGameObject == slider.gameObject);
                button.Select();
                Check("over", EventSystem.current.IsPointerOverGameObject());
                break;
        }
    }

    public List<string> notShown;
}
