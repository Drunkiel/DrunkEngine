using Engine;

/// Uses input fields, dropdowns and scroll views.
public class FieldProbe : MonoBehaviour
{
    public InputField field;
    public Dropdown dropdown;
    public ScrollRect view;
    public string results = "";
    public string log = "";
    public int step;
    int done;

    void Check(string name, bool ok)
    {
        results += ok ? "" : name + ";";
    }

    void Start()
    {
        field.onValueChanged.AddListener(text => log += $"text {text},");
        field.onEndEdit.AddListener(text => log += "end,");
        field.onSubmit.AddListener(text => log += "submit,");
        dropdown.ClearOptions();
        Check("empty", dropdown.optionCount == 0 && dropdown.selectedText == "");
        dropdown.AddOptions(new[] { "Easy", "Hard" });
        Check("options", dropdown.optionCount == 2 && dropdown.selectedText == "Easy");
        dropdown.onValueChanged.AddListener(value => log += $"option {value} {dropdown.selectedText},");
        Check("wrap", !dropdown.wrapAround && dropdown.selectOnUp == null);
    }

    // Called by the controls.
    public void Written(string text) => log += $"written {text},";
    public void Chosen(int option) => log += $"chosen {option},";

    void Update()
    {
        if (done == step)
        {
            return;
        }
        done = step;
        switch (step)
        {
            case 1:
                field.ActivateInputField();
                break;
            case 2:
                Check("focused", field.isFocused && EventSystem.current.currentSelectedGameObject == field.gameObject);
                field.text = "from a script";
                view.ScrollToBottom();
                break;
            case 3:
                Check("not focused", !field.isFocused && field.text == "Ann");
                Check("scrolled", view.content.anchoredPosition.y > 50f && view.verticalScrollbar.value < 0.01f);
                view.ScrollToTop();
                break;
            case 4:
                Check("at the top", Mathf.Abs(view.content.anchoredPosition.y) < 0.01f);
                break;
        }
    }
}
