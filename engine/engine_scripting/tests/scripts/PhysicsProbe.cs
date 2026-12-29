using Engine;

/// Is above the ground at the start, with a child that is a trigger.
public class PhysicsProbe : MonoBehaviour
{
    public Rigidbody body;
    public Collider ground;
    public Joint joint;
    public LayerMask mask;
    public string results = "";
    public int stays;
    private int steps;

    void Check(string name, bool ok)
    {
        results += ok ? "" : name + ";";
    }

    void Start()
    {
        Check("references", body.gameObject == gameObject && ground is MeshCollider && joint is HingeJoint);
        Check("connected body", joint.connectedBody == body && joint.GetComponent<Joint>() == joint);
        joint.connectedBody = null;
        Check("no connected body", joint.connectedBody == null);
        Check("base class", GetComponent<Collider>() is BoxCollider && GetComponents<Collider>().Length == 1);
        Check("all colliders", FindObjectsOfType<Collider>().Length >= 3);
        Check("attached", GetComponent<Collider>().attachedRigidbody == body);
        Check("layers", ground.gameObject.layer == 3 && LayerMask.NameToLayer("Ground") == 3 && LayerMask.LayerToName(3) == "Ground");
        Check("mask", mask == LayerMask.GetMask("Ground"));
        Check("gravity", Physics.gravity == new Vector3(0, -9.81f, 0));

        Check("ray", Physics.Raycast(transform.position, Vector3.down, out RaycastHit hit)
            && hit.collider == ground && hit.rigidbody == null && hit.transform == ground.transform
            && Mathf.Abs(hit.distance - 2) < 0.001f && hit.normal == Vector3.up);
        Vector3 above = transform.position + Vector3.up * 5;
        Check("ray hits the body", Physics.Raycast(above, Vector3.down, out hit, 10) && hit.rigidbody == body);
        Check("ray with a mask", Physics.Raycast(above, Vector3.down, out hit, 10, mask) && hit.collider == ground);
        Check("short ray", !Physics.Raycast(above, Vector3.down, 1));
        Check("no triggers", Physics.RaycastAll(above, Vector3.down, 100, Physics.AllLayers, QueryTriggerInteraction.Ignore).Length == 2);
        Check("all hits", Physics.RaycastAll(above, Vector3.down).Length == 3);
        Check("overlap", Physics.OverlapSphere(transform.position, 1.6f, ~mask.value).Length == 2);
        Check("overlap box", Physics.OverlapBox(ground.transform.position, Vector3.one * 0.5f).Length == 1);

        var bullet = GameObject.CreatePrimitive(PrimitiveType.Sphere);
        bullet.transform.position = new Vector3(50, 50, 0);
        var bulletBody = bullet.AddComponent<Rigidbody>();
        bulletBody.useGravity = false;
        bulletBody.mass = 2;
        bulletBody.AddForce(Vector3.right * 6, ForceMode.Impulse);
        Check("impulse", Vector3.Distance(bulletBody.velocity, Vector3.right * 3) < 0.001f);
        bulletBody.velocity = Vector3.zero;
        bulletBody.AddForce(Vector3.up * 100);
        Check("force", Vector3.Distance(bulletBody.velocity, Vector3.up * 50 * Time.fixedDeltaTime) < 0.001f);
        Destroy(bullet);
    }

    void FixedUpdate()
    {
        steps++;
        if (steps == 100)
        {
            Check("landed", Mathf.Abs(transform.position.y - 0.5f) < 0.02f);
            results += "jump;";
            body.AddForce(Vector3.up * 5, ForceMode.VelocityChange);
        }
    }

    void OnCollisionEnter(Collision collision)
    {
        Check("collision", collision.collider == ground && collision.gameObject == ground.gameObject
            && collision.rigidbody == null && collision.contactCount == 1);
        Check("contact", collision.GetContact(0).normal == Vector3.up && Mathf.Abs(collision.contacts[0].point.y) < 0.05f);
        Check("impact", collision.relativeVelocity.y > 1 && collision.impulse.y > 1);
        results += "enter;";
    }

    void OnCollisionStay() => stays++;

    void OnCollisionExit(Collision collision)
    {
        Check("no contact", collision.contactCount == 0 && collision.collider == ground);
        results += "exit;";
    }

    private void OnTriggerEnter(Collider other)
    {
        results += "trigger " + other.name + ";";
    }
}
