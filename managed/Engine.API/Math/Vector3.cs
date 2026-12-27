using System;

namespace Engine;

/// <summary>A position or direction. Y points up and Z forward.</summary>
[Serializable]
public struct Vector3 : IEquatable<Vector3>
{
    public float x;
    public float y;
    public float z;

    public Vector3(float x, float y, float z = 0f)
    {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    public static Vector3 zero => new(0f, 0f, 0f);
    public static Vector3 one => new(1f, 1f, 1f);
    public static Vector3 up => new(0f, 1f, 0f);
    public static Vector3 down => new(0f, -1f, 0f);
    public static Vector3 left => new(-1f, 0f, 0f);
    public static Vector3 right => new(1f, 0f, 0f);
    public static Vector3 forward => new(0f, 0f, 1f);
    public static Vector3 back => new(0f, 0f, -1f);

    public readonly float sqrMagnitude => x * x + y * y + z * z;
    public readonly float magnitude => MathF.Sqrt(sqrMagnitude);

    /// <summary>The same direction with a length of 1, or zero for tiny vectors.</summary>
    public readonly Vector3 normalized
    {
        get
        {
            float length = magnitude;
            return length > 1E-05f ? this / length : zero;
        }
    }

    public float this[int index]
    {
        readonly get => index switch
        {
            0 => x,
            1 => y,
            2 => z,
            _ => throw new IndexOutOfRangeException(),
        };
        set
        {
            switch (index)
            {
                case 0: x = value; break;
                case 1: y = value; break;
                case 2: z = value; break;
                default: throw new IndexOutOfRangeException();
            }
        }
    }

    public void Normalize() => this = normalized;

    public void Set(float newX, float newY, float newZ) => this = new Vector3(newX, newY, newZ);

    public static float Dot(Vector3 a, Vector3 b) => a.x * b.x + a.y * b.y + a.z * b.z;

    public static Vector3 Cross(Vector3 a, Vector3 b) =>
        new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x);

    public static float Distance(Vector3 a, Vector3 b) => (a - b).magnitude;
    public static Vector3 Scale(Vector3 a, Vector3 b) => new(a.x * b.x, a.y * b.y, a.z * b.z);
    public static Vector3 Normalize(Vector3 value) => value.normalized;
    public static Vector3 Min(Vector3 a, Vector3 b) => new(Mathf.Min(a.x, b.x), Mathf.Min(a.y, b.y), Mathf.Min(a.z, b.z));
    public static Vector3 Max(Vector3 a, Vector3 b) => new(Mathf.Max(a.x, b.x), Mathf.Max(a.y, b.y), Mathf.Max(a.z, b.z));

    /// <summary>The angle between two directions in degrees, from 0 to 180.</summary>
    public static float Angle(Vector3 from, Vector3 to)
    {
        float lengths = MathF.Sqrt(from.sqrMagnitude * to.sqrMagnitude);
        return lengths < 1E-15f ? 0f : MathF.Acos(Mathf.Clamp(Dot(from, to) / lengths, -1f, 1f)) * Mathf.Rad2Deg;
    }

    /// <summary>The angle around an axis in degrees, from -180 to 180.</summary>
    public static float SignedAngle(Vector3 from, Vector3 to, Vector3 axis) =>
        Angle(from, to) * Mathf.Sign(Dot(axis, Cross(from, to)));

    public static Vector3 Project(Vector3 vector, Vector3 onNormal)
    {
        float length = onNormal.sqrMagnitude;
        return length < Mathf.Epsilon ? zero : onNormal * (Dot(vector, onNormal) / length);
    }

    public static Vector3 ProjectOnPlane(Vector3 vector, Vector3 planeNormal) => vector - Project(vector, planeNormal);

    public static Vector3 Reflect(Vector3 inDirection, Vector3 inNormal) =>
        inDirection - inNormal * (2f * Dot(inNormal, inDirection));

    public static Vector3 Lerp(Vector3 a, Vector3 b, float t) => LerpUnclamped(a, b, Mathf.Clamp01(t));
    public static Vector3 LerpUnclamped(Vector3 a, Vector3 b, float t) => a + (b - a) * t;

    public static Vector3 MoveTowards(Vector3 current, Vector3 target, float maxDistanceDelta)
    {
        Vector3 difference = target - current;
        float distance = difference.magnitude;
        return distance <= maxDistanceDelta || distance == 0f
            ? target
            : current + difference / distance * maxDistanceDelta;
    }

    public static Vector3 SmoothDamp(Vector3 current, Vector3 target, ref Vector3 currentVelocity, float smoothTime, float maxSpeed = Mathf.Infinity) =>
        new(
            Mathf.SmoothDamp(current.x, target.x, ref currentVelocity.x, smoothTime, maxSpeed),
            Mathf.SmoothDamp(current.y, target.y, ref currentVelocity.y, smoothTime, maxSpeed),
            Mathf.SmoothDamp(current.z, target.z, ref currentVelocity.z, smoothTime, maxSpeed));

    public static Vector3 ClampMagnitude(Vector3 vector, float maxLength) =>
        vector.sqrMagnitude > maxLength * maxLength ? vector.normalized * maxLength : vector;

    public static Vector3 operator +(Vector3 a, Vector3 b) => new(a.x + b.x, a.y + b.y, a.z + b.z);
    public static Vector3 operator -(Vector3 a, Vector3 b) => new(a.x - b.x, a.y - b.y, a.z - b.z);
    public static Vector3 operator -(Vector3 a) => new(-a.x, -a.y, -a.z);
    public static Vector3 operator *(Vector3 a, float d) => new(a.x * d, a.y * d, a.z * d);
    public static Vector3 operator *(float d, Vector3 a) => a * d;
    public static Vector3 operator /(Vector3 a, float d) => new(a.x / d, a.y / d, a.z / d);

    /// <summary>Whether the vectors are almost the same.</summary>
    public static bool operator ==(Vector3 a, Vector3 b) => (a - b).sqrMagnitude < 9.99999944E-11f;
    public static bool operator !=(Vector3 a, Vector3 b) => !(a == b);

    public readonly bool Equals(Vector3 other) => x.Equals(other.x) && y.Equals(other.y) && z.Equals(other.z);
    public override readonly bool Equals(object? other) => other is Vector3 vector && Equals(vector);
    public override readonly int GetHashCode() => HashCode.Combine(x, y, z);
    public override readonly string ToString() => $"({x:0.00###}, {y:0.00###}, {z:0.00###})";
}
