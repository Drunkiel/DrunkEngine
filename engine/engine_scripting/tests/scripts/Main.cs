using System.Collections;
using Engine;
using Tests;

public enum Mode { Slow, Fast }

public class Probe : MonoBehaviour
{
    [Header("Movement")]
    [Range(0, 10)] public float speed = 2.5f;
    public Mode mode = Mode.Fast;
    public Transform target;
    public Helper helper;
    public Vector3 offset = new Vector3(1, 2, 3);
    [SerializeField] private string label = "x";
    [HideInInspector] public int hidden = 5;
    public static int runs;

    public string results = "";

    void Check(string name, bool ok)
    {
        results += ok ? "" : name + ";";
    }

    void Awake()
    {
        runs++;
        Check("statics are reset", runs == 1);
        Check("saved value", speed == 7.5f && label == "saved" && mode == Mode.Slow);
        Check("references", target.name == "Target" && helper.gameObject == target.gameObject);
        Check("helper is not awake", !helper.awake);
    }

    void Start()
    {
        Check("helper is awake", helper.awake);
        Transforms();
        Components();
        Objects();
        StartCoroutine(Routine());
        StartCoroutine(Broken());
    }

    void Transforms()
    {
        Transform parent = new GameObject("Parent").transform;
        parent.position = new Vector3(10, 0, 0);
        parent.eulerAngles = new Vector3(0, 90, 0);
        parent.localScale = Vector3.one * 2;
        Transform child = new GameObject("Child").transform;
        child.SetParent(parent, false);
        child.localPosition = Vector3.forward;
        Check("world position", child.position == new Vector3(12, 0, 0));
        Check("forward", child.forward == Vector3.right);
        Check("transform point", child.TransformPoint(Vector3.forward) == new Vector3(14, 0, 0));
        Check("inverse point", child.InverseTransformPoint(new Vector3(14, 0, 0)) == Vector3.forward);
        child.position = new Vector3(10, 4, 0);
        Check("set world position", child.localPosition == new Vector3(0, 2, 0));
        child.rotation = Quaternion.identity;
        Check("set world rotation", child.localEulerAngles.y == -90f || child.localEulerAngles.y == 270f);
        child.Rotate(0, 45, 0);
        Check("rotate", Quaternion.Angle(child.rotation, Quaternion.Euler(0, 45, 0)) < 0.01f);
        child.LookAt(new Vector3(10, 4, 5));
        Check("look at", child.forward == Vector3.forward);
        child.LookAt(new Vector3(10, 9, 0));
        Check("look up", child.forward == Vector3.up);
        child.Translate(0, 0, 1);
        Check("translate", child.position == new Vector3(10, 5, 0));
        Check("lossy scale", child.lossyScale == Vector3.one * 2);
        Check("hierarchy", parent.childCount == 1 && parent.GetChild(0) == child && child.root == parent
            && child.IsChildOf(parent) && parent.Find("Child") == child);
        Check("find path", GameObject.Find("Parent/Child") == child.gameObject && GameObject.Find("Nobody") == null);
        Quaternion q = Quaternion.Euler(30, 40, 50);
        Check("euler", (q.eulerAngles - new Vector3(30, 40, 50)).magnitude < 0.001f);
        transform.localRotation = q;
        Check("same euler as engine", (transform.localEulerAngles - new Vector3(30, 40, 50)).magnitude < 0.001f);
        Check("look rotation", Quaternion.Angle(Quaternion.LookRotation(q * Vector3.forward, q * Vector3.up), q) < 0.1f);
    }

    void Components()
    {
        var renderer = gameObject.AddComponent<MeshRenderer>();
        renderer.color = Color.red;
        renderer.mesh = PrimitiveMesh.Capsule;
        Check("fields", GetComponent<MeshRenderer>().color == Color.red && renderer.mesh == PrimitiveMesh.Capsule);
        Check("same wrapper", ReferenceEquals(renderer, GetComponent<MeshRenderer>()));
        Check("missing component", GetComponent<Camera>() == null && !TryGetComponent<Camera>(out _));
        Check("camera", Camera.main.fieldOfView == 60f && Camera.main.name == "Main Camera");
        var door = gameObject.AddComponent<Door>();
        door.label = "Zażółć";
        Check("text", door.label == "Zażółć");
        Check("function", door.TurnBy(15f, 3) == 45f && door.angle == 45f);
        Check("text function", door.Describe("!") == "Zażółć at 45!");
        door.Close();
        Check("void function", door.angle == 0f);
        Destroy(door);
        Check("destroyed later", door != null);
        Check("base types", GetComponent<MonoBehaviour>() == this && GetComponents<Component>().Length >= 2);
    }

    void Objects()
    {
        GameObject cube = GameObject.CreatePrimitive(PrimitiveType.Cube);
        Check("primitive", cube.GetComponent<MeshRenderer>().mesh == PrimitiveMesh.Cube);
        Helper copy = Instantiate(helper, new Vector3(5, 6, 7), Quaternion.identity);
        Check("instantiate", copy != helper && copy.name == "Target(Clone)" && copy.awake && copy.number == 42
            && copy.transform.position == new Vector3(5, 6, 7));
        Check("find all", FindObjectsOfType<Helper>().Length == 2 && FindObjectsOfType<MeshRenderer>().Length >= 2);
        Check("interface", GetComponentInChildren<IThing>() == null && copy.GetComponent<IThing>() != null);
        copy.gameObject.SetActive(false);
        // The first one was copied.
        Check("inactive", copy.log == "enable,enable,disable," && FindObjectsOfType<Helper>().Length == 1);
        copy.gameObject.SetActive(true);
        Destroy(copy.gameObject);
        clone = copy;
    }

    Helper clone;
    int updates, fixedUpdates, lateUpdates;

    IEnumerator Routine()
    {
        int start = Time.frameCount;
        yield return null;
        Check("one frame", Time.frameCount == start + 1);
        Check("destroyed", clone == null && clone.log.EndsWith("destroy,") && GetComponent<Door>() == null);
        float time = Time.time;
        yield return new WaitForSeconds(0.25f);
        Check("seconds", Time.time - time >= 0.25f && Time.time - time < 0.36f);
        yield return Inner();
        yield return StartCoroutine(Inner());
        Check("nested", inner == 2);
        yield return new WaitUntil(() => Input.GetKey(KeyCode.Space));
        Check("input", Input.GetKeyDown(KeyCode.Space) && Input.GetAxis("Horizontal") == 1f
            && Input.GetMouseButton(0) && Input.mousePosition == new Vector3(30, 40, 0) && Screen.width == 640);
        yield return new WaitForEndOfFrame();
        Check("late", lateUpdates == updates);
        results += "done";
        Debug.Log("finished");
    }

    int inner;
    IEnumerator Inner()
    {
        yield return null;
        inner++;
    }

    IEnumerator Broken()
    {
        yield return null;
        Vector3 position = clone.transform.position;
    }

    void FixedUpdate()
    {
        fixedUpdates++;
        Check("fixed delta", Mathf.Approximately(Time.deltaTime, 0.02f));
    }
    void Update()
    {
        updates++;
        Check("delta", Mathf.Approximately(Time.deltaTime, 0.1f));
    }
    void LateUpdate() => lateUpdates++;
}
