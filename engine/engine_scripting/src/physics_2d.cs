
namespace Engine
{
    using System;
    using Engine.Internal;

    /// <summary>A shape that other 2D objects collide with.</summary>
    public abstract class Collider2D : NativeComponent
    {
        /// <summary>Whether it only reports what is inside, instead of stopping it.</summary>
        public abstract bool isTrigger { get; set; }
        public abstract float friction { get; set; }
        /// <summary>0 does not bounce, 1 loses no speed.</summary>
        public abstract float bounciness { get; set; }
        /// <summary>The center of the shape.</summary>
        public abstract Vector2 offset { get; set; }

        /// <summary>The Rigidbody2D on this object or above it, or null.</summary>
        public Rigidbody2D attachedRigidbody => gameObject.GetComponentInParent<Rigidbody2D>();
    }

    public enum ForceMode2D
    {
        /// <summary>A force in newtons that acts during the next step.</summary>
        Force = 0,
        /// <summary>A sudden push that depends on the mass.</summary>
        Impulse = 1,
    }

    /// <summary>Angles are in degrees, counterclockwise.</summary>
    public partial class Rigidbody2D
    {
        /// <summary>In meters per second.</summary>
        public Vector2 velocity
        {
            get => GetVelocity();
            set => SetVelocity(value);
        }

        /// <summary>In degrees per second.</summary>
        public float angularVelocity
        {
            get => GetAngularVelocity();
            set => SetAngularVelocity(value);
        }

        public Vector2 position
        {
            get => transform.position;
            set => transform.position = new Vector3(value.x, value.y, transform.position.z);
        }

        public float rotation
        {
            get => transform.eulerAngles.z;
            set
            {
                Vector3 angles = transform.eulerAngles;
                transform.eulerAngles = new Vector3(angles.x, angles.y, value);
            }
        }

        /// <summary>The same as a bodyType of Kinematic.</summary>
        public bool isKinematic
        {
            get => bodyType == RigidbodyType2D.Kinematic;
            set => bodyType = value ? RigidbodyType2D.Kinematic : RigidbodyType2D.Dynamic;
        }

        public Vector2 worldCenterOfMass => GetCenterOfMass();

        public void AddForce(Vector2 force, ForceMode2D mode = ForceMode2D.Force) => AddForce(force, (int)mode);

        /// <summary>The force follows the rotation of the object.</summary>
        public void AddRelativeForce(Vector2 relativeForce, ForceMode2D mode = ForceMode2D.Force) =>
            AddForce(Quaternion.Euler(0f, 0f, rotation) * relativeForce, (int)mode);

        public void AddTorque(float torque, ForceMode2D mode = ForceMode2D.Force) => AddTorque(torque, (int)mode);

        /// <summary>Also turns the object if the position is not its center of
        /// mass.</summary>
        public void AddForceAtPosition(Vector2 force, Vector2 position, ForceMode2D mode = ForceMode2D.Force) =>
            AddForceAtPosition(force, position, (int)mode);
    }

    /// <summary>A point where two objects touch.</summary>
    public struct ContactPoint2D
    {
        public Vector2 point { get; internal set; }
        /// <summary>Points from the other object to this one.</summary>
        public Vector2 normal { get; internal set; }
        /// <summary>The collider of the other object.</summary>
        public Collider2D collider { get; internal set; }
        public Vector2 relativeVelocity { get; internal set; }
    }

    /// <summary>What OnCollisionEnter2D and similar methods get.</summary>
    public sealed class Collision2D : CollisionData
    {
        /// <summary>The collider of the other object.</summary>
        public Collider2D collider => (Collider2D)Collider;

        /// <summary>The Rigidbody2D of the other object, or null.</summary>
        public Rigidbody2D rigidbody => gameObject.GetComponent<Rigidbody2D>();

        /// <summary>How the other object moved relative to this one before they touched.
        /// Zero in OnCollisionExit2D, like everything below.</summary>
        public new Vector2 relativeVelocity => base.relativeVelocity;

        /// <summary>What pushed this object away during the step. Divided by
        /// Time.fixedDeltaTime it is a force.</summary>
        public new Vector2 impulse => base.impulse;

        /// <summary>The deepest contact. Empty in OnCollisionExit2D.</summary>
        public ContactPoint2D[] contacts => contactCount == 0 ? Array.Empty<ContactPoint2D>() : new[] { GetContact(0) };

        public int contactCount => Normal == Vector3.zero ? 0 : 1;

        public ContactPoint2D GetContact(int index) => index >= 0 && index < contactCount
            ? new ContactPoint2D { point = Point, normal = Normal, collider = collider, relativeVelocity = relativeVelocity }
            : throw new ArgumentOutOfRangeException(nameof(index));
    }

    /// <summary>Can be used like a bool, which tells whether something was hit.</summary>
    public struct RaycastHit2D
    {
        private ColliderHit hit;

        internal RaycastHit2D(ColliderHit hit) => this.hit = hit;

        /// <summary>Null if nothing was hit.</summary>
        public Collider2D collider => (Collider2D)hit.Collider;
        /// <summary>The Rigidbody2D that the collider belongs to, or null.</summary>
        public Rigidbody2D rigidbody => hit.Body?.GetComponent<Rigidbody2D>();
        /// <summary>The object with the Rigidbody2D, or that with the collider.</summary>
        public Transform transform => hit.Body?.transform ?? collider?.transform;
        public Vector2 point => hit.Point;
        public Vector2 normal => hit.Normal;
        /// <summary>Zero if the cast started inside of the collider.</summary>
        public float distance => hit.Distance;

        public static implicit operator bool(RaycastHit2D hit) => hit.collider != null;
    }

    /// <summary>
    /// Finds 2D colliders. They are where the last step has left them; new objects can be
    /// found at once. Layers are sets with one bit for every layer, see <see cref="LayerMask"/>.
    /// Angles are in degrees.
    /// </summary>
    public static class Physics2D
    {
        public const int AllLayers = -1;
        public const int DefaultRaycastLayers = AllLayers;

        /// <summary>Whether queries find triggers.</summary>
        public static bool queriesHitTriggers { get; set; } = true;

        /// <summary>Whether casts find colliders that they start in.</summary>
        public static bool queriesStartInColliders { get; set; } = true;

        public static Vector2 gravity
        {
            get => Physics2DCalls.Gravity;
            set => Physics2DCalls.Gravity = value;
        }

        /// <summary>Makes changed transforms known to physics before the next step.</summary>
        public static void SyncTransforms() => Physics2DCalls.SyncTransforms();

        public static RaycastHit2D Raycast(
            Vector2 origin, Vector2 direction, float distance = float.PositiveInfinity, int layerMask = DefaultRaycastLayers) =>
            Cast(QueryShape2D.Point, origin, Vector2.zero, 0f, direction, distance, layerMask);

        /// <summary>Everything that the ray passes through, the closest first.</summary>
        public static RaycastHit2D[] RaycastAll(
            Vector2 origin, Vector2 direction, float distance = float.PositiveInfinity, int layerMask = DefaultRaycastLayers) =>
            CastAll(QueryShape2D.Point, origin, Vector2.zero, 0f, direction, distance, layerMask);

        /// <summary>What is between two points.</summary>
        public static RaycastHit2D Linecast(Vector2 start, Vector2 end, int layerMask = DefaultRaycastLayers) =>
            Raycast(start, end - start, Vector2.Distance(start, end), layerMask);

        public static RaycastHit2D[] LinecastAll(Vector2 start, Vector2 end, int layerMask = DefaultRaycastLayers) =>
            RaycastAll(start, end - start, Vector2.Distance(start, end), layerMask);

        /// <summary>The first thing that a moving circle touches.</summary>
        public static RaycastHit2D CircleCast(
            Vector2 origin, float radius, Vector2 direction, float distance = float.PositiveInfinity, int layerMask = DefaultRaycastLayers) =>
            Cast(QueryShape2D.Circle, origin, new Vector2(radius, 0f), 0f, direction, distance, layerMask);

        public static RaycastHit2D[] CircleCastAll(
            Vector2 origin, float radius, Vector2 direction, float distance = float.PositiveInfinity, int layerMask = DefaultRaycastLayers) =>
            CastAll(QueryShape2D.Circle, origin, new Vector2(radius, 0f), 0f, direction, distance, layerMask);

        /// <summary>The first thing that a moving box touches.</summary>
        public static RaycastHit2D BoxCast(
            Vector2 origin, Vector2 size, float angle, Vector2 direction, float distance = float.PositiveInfinity,
            int layerMask = DefaultRaycastLayers) =>
            Cast(QueryShape2D.Box, origin, size, angle, direction, distance, layerMask);

        public static RaycastHit2D[] BoxCastAll(
            Vector2 origin, Vector2 size, float angle, Vector2 direction, float distance = float.PositiveInfinity,
            int layerMask = DefaultRaycastLayers) =>
            CastAll(QueryShape2D.Box, origin, size, angle, direction, distance, layerMask);

        /// <summary>A collider at this position, or null.</summary>
        public static Collider2D OverlapPoint(Vector2 point, int layerMask = DefaultRaycastLayers) =>
            First(OverlapPointAll(point, layerMask));

        public static Collider2D[] OverlapPointAll(Vector2 point, int layerMask = DefaultRaycastLayers) =>
            Overlap(QueryShape2D.Point, point, Vector2.zero, 0f, layerMask);

        /// <summary>A collider that touches the circle, or null.</summary>
        public static Collider2D OverlapCircle(Vector2 point, float radius, int layerMask = DefaultRaycastLayers) =>
            First(OverlapCircleAll(point, radius, layerMask));

        public static Collider2D[] OverlapCircleAll(Vector2 point, float radius, int layerMask = DefaultRaycastLayers) =>
            Overlap(QueryShape2D.Circle, point, new Vector2(radius, 0f), 0f, layerMask);

        /// <summary>A collider that touches the box, or null.</summary>
        public static Collider2D OverlapBox(Vector2 point, Vector2 size, float angle, int layerMask = DefaultRaycastLayers) =>
            First(OverlapBoxAll(point, size, angle, layerMask));

        public static Collider2D[] OverlapBoxAll(Vector2 point, Vector2 size, float angle, int layerMask = DefaultRaycastLayers) =>
            Overlap(QueryShape2D.Box, point, size, angle, layerMask);

        private static RaycastHit2D Cast(
            QueryShape2D shape, Vector2 origin, Vector2 size, float angle, Vector2 direction, float distance, int layerMask) =>
            Physics2DCalls.Cast(
                shape, origin, size, angle, direction, distance, layerMask, queriesHitTriggers, queriesStartInColliders,
                out ColliderHit hit)
                ? new RaycastHit2D(hit)
                : default;

        private static RaycastHit2D[] CastAll(
            QueryShape2D shape, Vector2 origin, Vector2 size, float angle, Vector2 direction, float distance, int layerMask) =>
            Array.ConvertAll(
                Physics2DCalls.CastAll(
                    shape, origin, size, angle, direction, distance, layerMask, queriesHitTriggers, queriesStartInColliders),
                hit => new RaycastHit2D(hit));

        private static Collider2D[] Overlap(QueryShape2D shape, Vector2 point, Vector2 size, float angle, int layerMask) =>
            Array.ConvertAll(
                Physics2DCalls.Overlap(shape, point, size, angle, layerMask, queriesHitTriggers),
                hit => (Collider2D)hit.Collider);

        private static Collider2D First(Collider2D[] colliders) => colliders.Length > 0 ? colliders[0] : null;
    }
}
