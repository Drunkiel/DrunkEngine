using System.Collections;
using Engine.Internal;

namespace Engine;

/// <summary>Which axes a movement or rotation follows.</summary>
public enum Space
{
    World,
    Self,
}

/// <summary>Position, rotation, scale and place in the hierarchy.</summary>
public sealed class Transform : Component, IEnumerable
{
    internal Transform()
    {
    }

    // Relative to the parent

    public Vector3 localPosition
    {
        get => Get<Vector3>(TransformPart.LocalPosition);
        set => Set(TransformPart.LocalPosition, value);
    }

    public Quaternion localRotation
    {
        get => Get<Quaternion>(TransformPart.LocalRotation);
        set => Set(TransformPart.LocalRotation, value);
    }

    /// <summary>The rotation as shown in the Inspector.</summary>
    public Vector3 localEulerAngles
    {
        get => Get<Vector3>(TransformPart.LocalEulerAngles);
        set => Set(TransformPart.LocalEulerAngles, value);
    }

    public Vector3 localScale
    {
        get => Get<Vector3>(TransformPart.LocalScale);
        set => Set(TransformPart.LocalScale, value);
    }

    // In the world

    public Vector3 position
    {
        get => Get<Vector3>(TransformPart.Position);
        set => Set(TransformPart.Position, value);
    }

    public Quaternion rotation
    {
        get => Get<Quaternion>(TransformPart.Rotation);
        set => Set(TransformPart.Rotation, value);
    }

    public Vector3 eulerAngles
    {
        get => rotation.eulerAngles;
        set => rotation = Quaternion.Euler(value);
    }

    /// <summary>The scale including that of all parents.</summary>
    public Vector3 lossyScale => Get<Vector3>(TransformPart.LossyScale);

    public Vector3 right
    {
        get => rotation * Vector3.right;
        set => rotation = Quaternion.FromToRotation(Vector3.right, value);
    }

    public Vector3 up
    {
        get => rotation * Vector3.up;
        set => rotation = Quaternion.FromToRotation(Vector3.up, value);
    }

    public Vector3 forward
    {
        get => rotation * Vector3.forward;
        set => rotation = Quaternion.LookRotation(value);
    }

    // Hierarchy

    /// <summary>Setting it does not move the object in the world.</summary>
    public Transform? parent
    {
        get => ObjectTable.Get(Native.GetParent(gameObject.Id))?.transform;
        set => SetParent(value);
    }

    public Transform root
    {
        get
        {
            Transform current = this;
            while (current.parent is { } above)
            {
                current = above;
            }
            return current;
        }
    }

    public int childCount => Native.GetChildren(gameObject.Id).Length;

    public Transform GetChild(int index) => ObjectTable.Get(Native.GetChildren(gameObject.Id)[index])!.transform;

    /// <param name="parent">Null removes the object from its parent.</param>
    /// <param name="worldPositionStays">Whether the object stays where it is in the world,
    /// or keeps its position relative to the parent.</param>
    public void SetParent(Transform? parent, bool worldPositionStays = true)
    {
        ulong parentId = parent != null ? parent.gameObject.Id : 0;
        if (!Native.SetParent(gameObject.Id, parentId, worldPositionStays))
        {
            Debug.LogError($"`{name}` cannot be placed below itself.");
        }
        ScriptRunner.RefreshActive();
    }

    public void DetachChildren()
    {
        foreach (Transform child in this)
        {
            child.SetParent(null);
        }
    }

    public bool IsChildOf(Transform parent)
    {
        for (Transform? current = this; current != null; current = current.parent)
        {
            if (current == parent)
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>A child with this name, or null. `A/B` finds B below A.</summary>
    public Transform? Find(string n)
    {
        Transform? current = this;
        foreach (string part in n.Split('/'))
        {
            Transform? next = null;
            foreach (Transform child in current)
            {
                if (child.name == part)
                {
                    next = child;
                    break;
                }
            }
            if (next is null)
            {
                return null;
            }
            current = next;
        }
        return current;
    }

    /// <summary>Goes through the children.</summary>
    public IEnumerator GetEnumerator()
    {
        foreach (ulong id in Native.GetChildren(gameObject.Id))
        {
            if (ObjectTable.Get(id) is { } child)
            {
                yield return child.transform;
            }
        }
    }

    // Movement

    public void Translate(Vector3 translation, Space relativeTo = Space.Self) =>
        position += relativeTo == Space.Self ? rotation * translation : translation;

    public void Translate(float x, float y, float z, Space relativeTo = Space.Self) =>
        Translate(new Vector3(x, y, z), relativeTo);

    /// <param name="eulers">Angles in degrees, applied in the order Z, X, Y.</param>
    /// <param name="relativeTo">Whose axes to turn around.</param>
    public void Rotate(Vector3 eulers, Space relativeTo = Space.Self)
    {
        Quaternion change = Quaternion.Euler(eulers);
        if (relativeTo == Space.Self)
        {
            localRotation *= change;
        }
        else
        {
            rotation = change * rotation;
        }
    }

    public void Rotate(float xAngle, float yAngle, float zAngle, Space relativeTo = Space.Self) =>
        Rotate(new Vector3(xAngle, yAngle, zAngle), relativeTo);

    public void Rotate(Vector3 axis, float angle, Space relativeTo = Space.Self)
    {
        Quaternion change = Quaternion.AngleAxis(angle, axis);
        if (relativeTo == Space.Self)
        {
            localRotation *= change;
        }
        else
        {
            rotation = change * rotation;
        }
    }

    public void RotateAround(Vector3 point, Vector3 axis, float angle)
    {
        Quaternion change = Quaternion.AngleAxis(angle, axis);
        position = point + change * (position - point);
        rotation = change * rotation;
    }

    /// <summary>Turns the Z axis towards a point.</summary>
    public void LookAt(Vector3 worldPosition, Vector3 worldUp)
    {
        Vector3 direction = worldPosition - position;
        if (direction != Vector3.zero)
        {
            rotation = Quaternion.LookRotation(direction, worldUp);
        }
    }

    public void LookAt(Vector3 worldPosition) => LookAt(worldPosition, Vector3.up);
    public void LookAt(Transform target) => LookAt(target.position, Vector3.up);

    public void SetPositionAndRotation(Vector3 position, Quaternion rotation)
    {
        this.position = position;
        this.rotation = rotation;
    }

    // Between the object and the world

    /// <summary>From a position relative to this object to one in the world.</summary>
    public Vector3 TransformPoint(Vector3 position)
    {
        Vector3 result = position;
        for (Transform? current = this; current != null; current = current.parent)
        {
            result = current.localPosition + current.localRotation * Vector3.Scale(result, current.localScale);
        }
        return result;
    }

    /// <summary>From a position in the world to one relative to this object.</summary>
    public Vector3 InverseTransformPoint(Vector3 position)
    {
        Vector3 inParent = parent is { } above ? above.InverseTransformPoint(position) : position;
        Vector3 rotated = Quaternion.Inverse(localRotation) * (inParent - localPosition);
        Vector3 scale = localScale;
        return new Vector3(Divide(rotated.x, scale.x), Divide(rotated.y, scale.y), Divide(rotated.z, scale.z));

        static float Divide(float value, float by) => by == 0f ? 0f : value / by;
    }

    /// <summary>Like <see cref="TransformPoint"/> without position and scale.</summary>
    public Vector3 TransformDirection(Vector3 direction) => rotation * direction;
    public Vector3 InverseTransformDirection(Vector3 direction) => Quaternion.Inverse(rotation) * direction;

    private T Get<T>(TransformPart part) where T : unmanaged =>
        Native.TryGetTransform(gameObject.Id, part, out T value) ? value : throw Missing();

    private void Set<T>(TransformPart part, T value) where T : unmanaged
    {
        if (!Native.SetTransform(gameObject.Id, part, value))
        {
            throw Missing();
        }
    }

    private static MissingReferenceException Missing() =>
        new("The game object does not exist any more, or it is used outside of the main thread.");
}
