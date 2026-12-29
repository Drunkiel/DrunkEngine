
namespace Engine
{
    using System;
    using Engine.Internal;

    /// <summary>A shape that other objects collide with.</summary>
    public abstract class Collider : NativeComponent
    {
        /// <summary>Whether it only reports what is inside, instead of stopping it.</summary>
        public abstract bool isTrigger { get; set; }
        public abstract float friction { get; set; }
        /// <summary>0 does not bounce, 1 loses no speed.</summary>
        public abstract float bounciness { get; set; }

        /// <summary>The Rigidbody on this object or above it, or null.</summary>
        public Rigidbody attachedRigidbody => gameObject.GetComponentInParent<Rigidbody>();
    }

    /// <summary>Connects two objects.</summary>
    public abstract class Joint : NativeComponent
    {
        /// <summary>Null attaches the object to the world.</summary>
        public abstract Rigidbody connectedBody { get; set; }
        public abstract bool enableCollision { get; set; }
    }

    public enum ForceMode
    {
        /// <summary>A force in newtons that acts during the next step.</summary>
        Force = 0,
        /// <summary>Like a force, but objects with any mass react the same way.</summary>
        Acceleration = 5,
        /// <summary>A sudden push that depends on the mass.</summary>
        Impulse = 1,
        /// <summary>Changes the velocity directly.</summary>
        VelocityChange = 2,
    }

    public partial class Rigidbody
    {
        /// <summary>In meters per second.</summary>
        public Vector3 velocity
        {
            get => GetVelocity();
            set => SetVelocity(value);
        }

        /// <summary>In radians per second.</summary>
        public Vector3 angularVelocity
        {
            get => GetAngularVelocity();
            set => SetAngularVelocity(value);
        }

        public Vector3 position
        {
            get => transform.position;
            set => transform.position = value;
        }

        public Quaternion rotation
        {
            get => transform.rotation;
            set => transform.rotation = value;
        }

        public Vector3 worldCenterOfMass => GetCenterOfMass();

        /// <summary>All axes at once.</summary>
        public bool freezeRotation
        {
            get => freezeRotationX && freezeRotationY && freezeRotationZ;
            set => freezeRotationX = freezeRotationY = freezeRotationZ = value;
        }

        public void AddForce(Vector3 force, ForceMode mode = ForceMode.Force) => AddForce(force, (int)mode);

        public void AddForce(float x, float y, float z, ForceMode mode = ForceMode.Force) =>
            AddForce(new Vector3(x, y, z), (int)mode);

        /// <summary>The force follows the rotation of the object.</summary>
        public void AddRelativeForce(Vector3 force, ForceMode mode = ForceMode.Force) =>
            AddForce(transform.rotation * force, (int)mode);

        public void AddTorque(Vector3 torque, ForceMode mode = ForceMode.Force) => AddTorque(torque, (int)mode);

        public void AddRelativeTorque(Vector3 torque, ForceMode mode = ForceMode.Force) =>
            AddTorque(transform.rotation * torque, (int)mode);

        /// <summary>Also turns the object if the position is not its center of
        /// mass.</summary>
        public void AddForceAtPosition(Vector3 force, Vector3 position, ForceMode mode = ForceMode.Force) =>
            AddForceAtPosition(force, position, (int)mode);

        /// <summary>Pushes the object away from a point. The force gets weaker with the
        /// distance.</summary>
        public void AddExplosionForce(
            float explosionForce, Vector3 explosionPosition, float explosionRadius, float upwardsModifier = 0f, ForceMode mode = ForceMode.Force)
        {
            Vector3 center = GetCenterOfMass();
            float distance = Vector3.Distance(center, explosionPosition);
            float strength = explosionRadius > 0f ? 1f - distance / explosionRadius : 1f;
            if (strength > 0f)
            {
                Vector3 direction = center - (explosionPosition - Vector3.up * upwardsModifier);
                AddForce(direction.normalized * (explosionForce * strength), (int)mode);
            }
        }
    }

    /// <summary>A point where two objects touch.</summary>
    public struct ContactPoint
    {
        public Vector3 point { get; internal set; }
        /// <summary>Points from the other object to this one.</summary>
        public Vector3 normal { get; internal set; }
        public Collider otherCollider { get; internal set; }
    }

    /// <summary>What OnCollisionEnter and similar methods get.</summary>
    public sealed class Collision : CollisionData
    {
        /// <summary>The collider of the other object.</summary>
        public Collider collider => (Collider)Collider;

        /// <summary>The Rigidbody of the other object, or null.</summary>
        public Rigidbody rigidbody => gameObject.GetComponent<Rigidbody>();

        /// <summary>The deepest contact. Empty in OnCollisionExit.</summary>
        public ContactPoint[] contacts => contactCount == 0 ? Array.Empty<ContactPoint>() : new[] { GetContact(0) };

        public int contactCount => Normal == Vector3.zero ? 0 : 1;

        public ContactPoint GetContact(int index) => index >= 0 && index < contactCount
            ? new ContactPoint { point = Point, normal = Normal, otherCollider = collider }
            : throw new ArgumentOutOfRangeException(nameof(index));
    }

    public struct RaycastHit
    {
        private ColliderHit hit;

        internal RaycastHit(ColliderHit hit) => this.hit = hit;

        /// <summary>Null if nothing was hit.</summary>
        public Collider collider => (Collider)hit.Collider;
        /// <summary>The Rigidbody that the collider belongs to, or null.</summary>
        public Rigidbody rigidbody => hit.Body?.GetComponent<Rigidbody>();
        /// <summary>The object with the Rigidbody, or that with the collider.</summary>
        public Transform transform => hit.Body?.transform ?? collider?.transform;
        public Vector3 point => hit.Point;
        public Vector3 normal => hit.Normal;
        public float distance => hit.Distance;
    }

    public enum QueryTriggerInteraction
    {
        /// <summary>The same as Collide.</summary>
        UseGlobal,
        /// <summary>Does not find triggers.</summary>
        Ignore,
        Collide,
    }

    /// <summary>
    /// Finds colliders. They are where the last step has left them; new objects can be
    /// found at once. Layers are sets with one bit for every layer, see <see cref="LayerMask"/>.
    /// </summary>
    public static class Physics
    {
        public const int AllLayers = -1;
        public const int DefaultRaycastLayers = AllLayers;

        public static Vector3 gravity
        {
            get => PhysicsCalls.Gravity;
            set => PhysicsCalls.Gravity = value;
        }

        /// <summary>Makes changed transforms known to physics before the next step.</summary>
        public static void SyncTransforms() => PhysicsCalls.SyncTransforms();

        public static bool Raycast(
            Vector3 origin, Vector3 direction, out RaycastHit hitInfo, float maxDistance = float.PositiveInfinity,
            int layerMask = DefaultRaycastLayers, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal) =>
            Cast(origin, 0f, direction, out hitInfo, maxDistance, layerMask, queryTriggerInteraction);

        public static bool Raycast(
            Vector3 origin, Vector3 direction, float maxDistance = float.PositiveInfinity,
            int layerMask = DefaultRaycastLayers, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal) =>
            Cast(origin, 0f, direction, out _, maxDistance, layerMask, queryTriggerInteraction);

        /// <summary>Whether something is between two points.</summary>
        public static bool Linecast(Vector3 start, Vector3 end, out RaycastHit hitInfo, int layerMask = DefaultRaycastLayers) =>
            Raycast(start, end - start, out hitInfo, Vector3.Distance(start, end), layerMask);

        /// <summary>Everything that the ray passes through, the closest first.</summary>
        public static RaycastHit[] RaycastAll(
            Vector3 origin, Vector3 direction, float maxDistance = float.PositiveInfinity,
            int layerMask = DefaultRaycastLayers, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal) =>
            Array.ConvertAll(
                PhysicsCalls.CastAll(origin, direction, maxDistance, layerMask, IncludesTriggers(queryTriggerInteraction)),
                hit => new RaycastHit(hit));

        /// <summary>The first thing that a moving sphere touches.</summary>
        public static bool SphereCast(
            Vector3 origin, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance = float.PositiveInfinity,
            int layerMask = DefaultRaycastLayers, QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal) =>
            Cast(origin, Mathf.Max(radius, 0.0001f), direction, out hitInfo, maxDistance, layerMask, queryTriggerInteraction);

        public static Collider[] OverlapSphere(
            Vector3 position, float radius, int layerMask = AllLayers,
            QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal) =>
            Overlap(position, Vector3.one * radius, null, layerMask, queryTriggerInteraction);

        public static Collider[] OverlapBox(
            Vector3 center, Vector3 halfExtents, Quaternion? orientation = null, int layerMask = AllLayers,
            QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal) =>
            Overlap(center, halfExtents, orientation ?? Quaternion.identity, layerMask, queryTriggerInteraction);

        public static bool CheckSphere(
            Vector3 position, float radius, int layerMask = DefaultRaycastLayers,
            QueryTriggerInteraction queryTriggerInteraction = QueryTriggerInteraction.UseGlobal) =>
            PhysicsCalls.Overlap(position, Vector3.one * radius, null, layerMask, IncludesTriggers(queryTriggerInteraction)).Length > 0;

        private static bool Cast(
            Vector3 origin, float radius, Vector3 direction, out RaycastHit hitInfo, float maxDistance,
            int layerMask, QueryTriggerInteraction triggers)
        {
            bool found = PhysicsCalls.Cast(origin, radius, direction, maxDistance, layerMask, IncludesTriggers(triggers), out ColliderHit hit);
            hitInfo = new RaycastHit(hit);
            return found;
        }

        private static Collider[] Overlap(
            Vector3 center, Vector3 size, Quaternion? rotation, int layerMask, QueryTriggerInteraction triggers) =>
            Array.ConvertAll(
                PhysicsCalls.Overlap(center, size, rotation, layerMask, IncludesTriggers(triggers)),
                hit => (Collider)hit.Collider);

        private static bool IncludesTriggers(QueryTriggerInteraction triggers) => triggers != QueryTriggerInteraction.Ignore;
    }
}
