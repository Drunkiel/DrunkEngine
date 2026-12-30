using Engine;

/// Is above the ground at the start, with a child that is a trigger.
public class Physics2DProbe : MonoBehaviour
{
    public Rigidbody2D body;
    public Collider2D ground;
    public LayerMask mask;
    public string results = "";
    private int steps;

    void Check(string name, bool ok)
    {
        results += ok ? "" : name + ";";
    }

    static bool Near(Vector2 a, Vector2 b) => Vector2.Distance(a, b) < 0.001f;

    void Start()
    {
        Check("references", body.gameObject == gameObject && ground is BoxCollider2D);
        Check("base class", GetComponent<Collider2D>() is BoxCollider2D && GetComponents<Collider2D>().Length == 1);
        Check("attached", GetComponent<Collider2D>().attachedRigidbody == body && ground.attachedRigidbody == null);
        Check("not 3D", GetComponent<Collider>() == null && FindObjectsOfType<Collider2D>().Length == 4);
        Check("size", GetComponent<BoxCollider2D>().size == Vector2.one && ground.offset == Vector2.zero);
        Check("gravity", Physics2D.gravity == new Vector2(0, -9.81f));
        Check("body", body.bodyType == RigidbodyType2D.Dynamic && !body.isKinematic && body.gravityScale == 1);

        RaycastHit2D hit = Physics2D.Raycast(transform.position, Vector2.down, 10, mask);
        Check("ray", hit && hit.collider == ground && hit.rigidbody == null && hit.transform == ground.transform
            && Near(hit.point, new Vector2(300, 0)) && Near(hit.normal, Vector2.up) && Mathf.Abs(hit.distance - 2) < 0.001f);
        hit = Physics2D.Raycast(transform.position, Vector2.down);
        Check("starts inside", hit.rigidbody == body && hit.distance == 0);
        Physics2D.queriesStartInColliders = false;
        Check("starts outside", Physics2D.Raycast(transform.position, Vector2.down).collider == ground);
        Physics2D.queriesStartInColliders = true;
        Check("nothing", !Physics2D.Raycast(transform.position, Vector2.down, 1, mask)
            && Physics2D.Raycast(transform.position, Vector2.down, 1, mask).collider == null);

        Vector2 above = (Vector2)transform.position + Vector2.up * 5;
        Check("all hits", Physics2D.RaycastAll(above, Vector2.down).Length == 3 && Physics2D.LinecastAll(above, transform.position).Length == 2);
        Physics2D.queriesHitTriggers = false;
        Check("no triggers", Physics2D.RaycastAll(above, Vector2.down).Length == 2 && Physics2D.Linecast(above, transform.position).rigidbody == body);
        Physics2D.queriesHitTriggers = true;
        Check("circle cast", Mathf.Abs(Physics2D.CircleCast(transform.position, 0.5f, Vector2.down, 10, mask).distance - 1.5f) < 0.001f);
        Check("box cast", Mathf.Abs(Physics2D.BoxCast(transform.position, new Vector2(1, 2), 90, Vector2.down, 10, mask).distance - 1.5f) < 0.001f);
        Check("overlap", Physics2D.OverlapCircle(transform.position, 0.1f) == GetComponent<Collider2D>()
            && Physics2D.OverlapCircle(above, 0.1f) == null && Physics2D.OverlapPoint(new Vector2(305, -0.5f)) == ground);
        Check("overlap all", Physics2D.OverlapBoxAll(transform.position, new Vector2(0.1f, 10), 0).Length == 3
            && Physics2D.OverlapBox(transform.position, new Vector2(0.1f, 10), 0, mask) == ground);

        var bullet = new GameObject("Bullet");
        bullet.transform.position = new Vector3(350, 50, 3);
        bullet.AddComponent<CircleCollider2D>().radius = 0.2f;
        var bulletBody = bullet.AddComponent<Rigidbody2D>();
        bulletBody.gravityScale = 0;
        bulletBody.mass = 2;
        bulletBody.AddForce(Vector2.right * 6, ForceMode2D.Impulse);
        Check("impulse", Near(bulletBody.velocity, Vector2.right * 3));
        bulletBody.velocity = Vector2.zero;
        bulletBody.AddForce(Vector2.up * 100);
        Check("force", Near(bulletBody.velocity, Vector2.up * 50 * Time.fixedDeltaTime));
        bulletBody.angularVelocity = 90;
        Check("angular velocity", Mathf.Abs(bulletBody.angularVelocity - 90) < 0.01f);
        bulletBody.rotation = 30;
        bulletBody.position = new Vector2(351, 51);
        Check("place", bullet.transform.position == new Vector3(351, 51, 3) && Mathf.Abs(bulletBody.rotation - 30) < 0.01f);
        Destroy(bullet);
    }

    void FixedUpdate()
    {
        steps++;
        if (steps == 100)
        {
            Check("landed", Mathf.Abs(transform.position.y - 0.5f) < 0.02f && transform.position.z == 4);
            results += "jump;";
            body.velocity = new Vector2(body.velocity.x, 5);
        }
    }

    void OnCollisionEnter2D(Collision2D collision)
    {
        Check("collision", collision.collider == ground && collision.gameObject == ground.gameObject
            && collision.rigidbody == null && collision.contactCount == 1);
        Check("contact", Near(collision.GetContact(0).normal, Vector2.up) && Mathf.Abs(collision.contacts[0].point.y) < 0.05f);
        Check("impact", collision.relativeVelocity.y > 1 && collision.impulse.y > 1);
        results += "enter;";
    }

    // Reported when the scripts are compiled.
    void OnCollisionStay2D(Collision collision) => results += "wrong type;";

    void OnCollisionExit2D(Collision2D collision)
    {
        Check("no contact", collision.contactCount == 0 && collision.collider == ground);
        results += "exit;";
    }

    private void OnTriggerEnter2D(Collider2D other)
    {
        results += "trigger " + other.name + ";";
    }
}
