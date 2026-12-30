using Engine;

public class Bell : MonoBehaviour
{
    public bool isRinging;

    void Awake() => isRinging = true;
}

/// Uses meshes, materials and models. The project contains Models/Roof.obj with two
/// materials and Models/Gold.mat.
public class ModelProbe : MonoBehaviour
{
    public Material gold;
    public Mesh mesh;
    public Model model;
    public Texture image;
    public Prefab lamp;
    public GameObject shown;
    public string results = "";

    void Check(string name, bool ok)
    {
        results += ok ? "" : name + ";";
    }

    void Start()
    {
        Check("fields", gold.name == "Gold" && mesh == PrimitiveMesh.Sphere && image == null);
        Check("load material", Resources.Load<Material>("Models/Gold") == gold);
        Check("material", gold.metallic == 1f && gold.smoothness == 0.75f && gold.color == new Color(1f, 0.5f, 0f));

        GameObject roof = model.Instantiate(new Vector3(1, 2, 3), Quaternion.identity);
        shown = roof;
        Check("model", roof.name == "Roof" && roof.transform.position == new Vector3(1, 2, 3));
        var renderer = roof.GetComponent<Renderer>();
        Check("mesh", renderer.mesh == Resources.Load<Mesh>("Models/Roof") && renderer.mesh.subMeshCount == 2);
        Check("bounds", renderer.mesh.bounds.size == new Vector3(2, 1, 1) && renderer.mesh.triangleCount == 4);
        Check("shared", renderer.sharedMaterials.Length == 2 && renderer.sharedMaterials[1].name == "Tiles");
        Check("missing", Resources.Load<Model>("Nothing") == null && Resources.Load<Mesh>("Models/Roof/Nothing") == null);

        // A copy, so that others with the same material do not change.
        Material own = renderer.material;
        own.color = Color.red;
        Check("own", renderer.material == own && renderer.material.color == Color.red
            && renderer.sharedMaterials[0] == own);
        var other = model.Instantiate().GetComponent<Renderer>();
        Check("others", other.sharedMaterial.color != Color.red);
        other.sharedMaterial = own;
        Check("copied again", other.material != own && other.material.color == Color.red);

        var glass = new Material(gold) { surface = SurfaceMode.Transparent, mainTextureScale = new Vector2(2, 3) };
        renderer.materials = new[] { gold, glass };
        Check("assign", renderer.sharedMaterials[1].surface == SurfaceMode.Transparent
            && renderer.sharedMaterials[1].mainTextureScale == new Vector2(2, 3)
            && gold.surface == SurfaceMode.Opaque);
        gold.emission = Color.green;
        Check("shared change", Resources.Load<Material>("Models/Gold").emission == Color.green);

        var light = new GameObject("Lamp").AddComponent<PointLight>();
        light.range = 5f;
        Check("light", light.GetComponent<Light>().type == LightType.Point && light.intensity == 2f);
        // A prefab with a script, which is ready at once.
        GameObject made = Instantiate(lamp, new Vector3(4, 5, 6), Quaternion.identity);
        Check("prefab", made.name == "Lamp(Clone)" && made.transform.position == new Vector3(4, 5, 6)
            && made.GetComponentInChildren<PointLight>().range == 7f);
        Check("awake", made.GetComponent<Bell>().isRinging);
        Check("load prefab", Resources.Load<Prefab>("Models/Lamp") == lamp && Resources.Load<Prefab>("Lamp") == null);
        Check("parent", lamp.Instantiate(made.transform).transform.parent == made.transform);
        Check("sun", FindObjectOfType<DirectionalLight>().shadows && FindObjectOfType<Sky>().panorama == null);
    }
}
