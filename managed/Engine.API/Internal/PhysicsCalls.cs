using System;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Engine.Internal;

/// <summary>The components in the order of `COLLIDERS` in engine_scene/src/physics.rs,
/// followed by `COLLIDERS_2D` in engine_scene/src/physics_2d.rs.</summary>
internal static class ColliderComponents
{
    private static readonly string[] ids =
    [
        "engine.box_collider",
        "engine.sphere_collider",
        "engine.capsule_collider",
        "engine.mesh_collider",
        "engine.box_collider_2d",
        "engine.circle_collider_2d",
        "engine.capsule_collider_2d",
    ];

    /// <summary>Null if the object or its collider does not exist any more.</summary>
    internal static NativeComponent? Find(ulong id, uint collider)
    {
        int index = Native.ComponentIndex(ids[collider]);
        return ObjectTable.Get(id) is { } gameObject && ComponentTypes.At(index) is { } type
            ? gameObject.GetComponent(type) as NativeComponent
            : null;
    }
}

/// <summary>Must match `RayHit` in engine_physics/src/queries.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct ColliderHit
{
    private ulong objectId;
    private ulong body;
    private uint collider;
    public float Distance;
    public Vector3 Point;
    public Vector3 Normal;

    public readonly NativeComponent? Collider => objectId == 0 ? null : ColliderComponents.Find(objectId, collider);

    /// <summary>The object with the Rigidbody.</summary>
    public readonly GameObject? Body => ObjectTable.Get(body);
}

/// <summary>What the class `Physics` needs from the engine. The class itself is
/// generated together with the components, because it uses them.</summary>
public static unsafe class PhysicsCalls
{
    public static Vector3 Gravity
    {
        get => Native.GetGravity();
        set => Native.SetGravity(value);
    }

    public static void SyncTransforms() => Native.SyncTransforms();

    /// <summary>A ray if the radius is zero, and otherwise a moving sphere.</summary>
    public static bool Cast(
        Vector3 origin, float radius, Vector3 direction, float maxDistance, int layers, bool includeTriggers, out ColliderHit hit)
    {
        ColliderHit result = default;
        bool found = Native.Cast(&origin, radius, &direction, maxDistance, layers, includeTriggers, &result);
        hit = result;
        return found;
    }

    public static ColliderHit[] CastAll(Vector3 origin, Vector3 direction, float maxDistance, int layers, bool includeTriggers) =>
        Native.CastAll(&origin, &direction, maxDistance, layers, includeTriggers);

    /// <summary>A box, or a sphere with the radius `size.x` if there is no
    /// rotation.</summary>
    public static ColliderHit[] Overlap(Vector3 center, Vector3 size, Quaternion? rotation, int layers, bool includeTriggers)
    {
        Quaternion value = rotation ?? default;
        return Native.Overlap(&center, &size, rotation.HasValue ? &value : null, layers, includeTriggers);
    }
}

/// <summary>Must match `CollisionMessage` in engine_physics/src/events.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CollisionMessage
{
    public ulong Receiver;
    public ulong Other;
    public ulong OtherBody;
    /// <summary>The position in <see cref="CollisionMethod.Names"/>.</summary>
    public uint Kind;
    public uint OtherCollider;
    public Vector3 Point;
    public Vector3 Normal;
    public Vector3 RelativeVelocity;
    public Vector3 Impulse;
}

/// <summary>Base of the generated classes `Collision` and `Collision2D`.</summary>
public abstract class CollisionData
{
    private CollisionMessage message;

    /// <summary>The object with the Rigidbody, or that with the collider if there is
    /// none.</summary>
    public GameObject gameObject => (ObjectTable.Get(message.OtherBody) ?? ObjectTable.Get(message.Other))!;
    public Transform transform => gameObject.transform;

    /// <summary>How the other object moved relative to this one before they touched.
    /// Zero in OnCollisionExit, like everything below.</summary>
    public Vector3 relativeVelocity => message.RelativeVelocity;

    /// <summary>What pushed this object away during the step. Divided by
    /// Time.fixedDeltaTime it is a force.</summary>
    public Vector3 impulse => message.Impulse;

    protected Vector3 Point => message.Point;
    protected Vector3 Normal => message.Normal;
    protected NativeComponent? Collider => ColliderComponents.Find(message.Other, message.OtherCollider);

    internal static CollisionData Create(Type type, in CollisionMessage message)
    {
        var collision = (CollisionData)RuntimeHelpers.GetUninitializedObject(type);
        collision.message = message;
        return collision;
    }
}

/// <summary>A method like OnCollisionEnter of a class of scripts.</summary>
internal sealed class CollisionMethod
{
    /// <summary>In the order of `MessageKind` in engine_physics/src/events.rs.</summary>
    internal static readonly string[] Names =
    [
        "OnCollisionEnter",
        "OnCollisionStay",
        "OnCollisionExit",
        "OnTriggerEnter",
        "OnTriggerStay",
        "OnTriggerExit",
        "OnCollisionEnter2D",
        "OnCollisionStay2D",
        "OnCollisionExit2D",
        "OnTriggerEnter2D",
        "OnTriggerStay2D",
        "OnTriggerExit2D",
    ];

    private readonly MethodInfo method;
    /// <summary>Null if the method has no parameter.</summary>
    private readonly Type? parameter;

    private CollisionMethod(MethodInfo method, Type? parameter)
    {
        this.method = method;
        this.parameter = parameter;
    }

    /// <summary>Null if the class does not have the method.</summary>
    internal static CollisionMethod? Find(Type type, int kind)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        bool is2D = kind >= 6;
        bool isCollision = kind % 6 < 3;
        Type expected = isCollision ? typeof(CollisionData) : typeof(NativeComponent);
        string name = isCollision ? "Collision" : "Collider";
        for (Type? current = type; current != null && current != typeof(MonoBehaviour); current = current.BaseType)
        {
            foreach (MethodInfo method in current.GetMethods(flags))
            {
                if (method.Name != Names[kind] || method.ReturnType != typeof(void))
                {
                    continue;
                }
                ParameterInfo[] parameters = method.GetParameters();
                if (parameters.Length == 0)
                {
                    return new CollisionMethod(method, null);
                }
                if (parameters.Length == 1 && expected.IsAssignableFrom(parameters[0].ParameterType)
                    && !IsA(parameters[0].ParameterType, is2D ? name : name + "2D"))
                {
                    return new CollisionMethod(method, parameters[0].ParameterType);
                }
                Debug.LogError($"`{type.Name}.{method.Name}` needs a parameter of the type {name}{(is2D ? "2D" : "")}.");
            }
        }
        return null;
    }

    /// <summary>Whether a class or one of its bases is the generated class with this
    /// name.</summary>
    private static bool IsA(Type? type, string name)
    {
        for (; type != null; type = type.BaseType)
        {
            if (type.Namespace == "Engine" && type.Name == name)
            {
                return true;
            }
        }
        return false;
    }

    internal Action<CollisionMessage> Bind(MonoBehaviour script)
    {
        if (parameter == null)
        {
            var action = method.CreateDelegate<Action>(script);
            return _ => action();
        }
        return (Action<CollisionMessage>)typeof(CollisionMethod)
            .GetMethod(nameof(BindTyped), BindingFlags.NonPublic | BindingFlags.Static)!
            .MakeGenericMethod(parameter)
            .Invoke(null, [method, script])!;
    }

    private static Action<CollisionMessage> BindTyped<T>(MethodInfo method, MonoBehaviour script) where T : class
    {
        var action = method.CreateDelegate<Action<T>>(script);
        if (typeof(CollisionData).IsAssignableFrom(typeof(T)))
        {
            return message => action((T)(object)CollisionData.Create(typeof(T), message));
        }
        return message =>
        {
            if (ColliderComponents.Find(message.Other, message.OtherCollider) is T collider)
            {
                action(collider);
            }
        };
    }
}
