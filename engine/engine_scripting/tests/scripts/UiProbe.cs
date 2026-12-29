using Engine;

/// Uses sprites, fonts and user interfaces.
public class UiProbe : MonoBehaviour
{
    public Sprite icon;
    public Font font;
    public Color tint = new Color(1, 0.5f, 0, 0.25f);
    public Image image;
    public string results = "";

    void Check(string name, bool ok)
    {
        results += ok ? "" : name + ";";
    }

    void Start()
    {
        Check("field", icon.name == "Circle" && icon.size == Vector2.one && font == null);
        Check("saved color", tint == new Color(0, 0, 1, 0.5f));
        Check("no sprite", image.sprite == null && image.color == Color.white);
        image.sprite = icon;
        image.color = tint;
        image.imageType = ImageType.Filled;
        image.fillAmount = 0.5f;
        Check("sprite", image.sprite == icon && image.color.a == 0.5f && image.fillAmount == 0.5f);
        image.sprite = null;
        Check("sprite removed", image.sprite == null);

        Sprite slime = Resources.Load<Sprite>("Enemies/Slime");
        Check("load", slime != null && slime.name == "Slime" && slime.size.x == 0.08f);
        Check("load all", Resources.LoadAll<Sprite>("Enemies").Length == 1);
        Check("missing", Resources.Load<Sprite>("Slime") == null && Resources.Load<Font>("Slime") == null);

        var player = new GameObject("Player");
        var renderer = player.AddComponent<SpriteRenderer>();
        renderer.sprite = slime;
        renderer.flipX = true;
        renderer.sortingLayer = "Front";
        Check("renderer", renderer.sprite == slime && renderer.flipX && renderer.sortingLayer == "Front");

        var label = new GameObject("Label").AddComponent<Text>();
        label.transform.SetParent(image.transform, false);
        label.text = "Score: 1";
        var rect = label.GetComponent<RectTransform>();
        rect.sizeDelta = new Vector2(200, 40);
        rect.anchorMin = rect.anchorMax = Vector2.zero;
        Check("text", label.text == "Score: 1" && rect.sizeDelta.x == 200 && rect.anchorMax.y == 0);
        Check("camera", Camera.main.orthographic == false && Camera.main.orthographicSize == 5);
        results += "done";
    }
}
