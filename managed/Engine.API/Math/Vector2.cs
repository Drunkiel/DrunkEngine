using System;

namespace Engine;

[Serializable]
public struct Vector2 : IEquatable<Vector2>
{
    public float x;
    public float y;

    public Vector2(float x, float y)
    {
        this.x = x;
        this.y = y;
    }

    public static Vector2 zero => new(0f, 0f);
    public static Vector2 one => new(1f, 1f);
    public static Vector2 up => new(0f, 1f);
    public static Vector2 down => new(0f, -1f);
    public static Vector2 left => new(-1f, 0f);
    public static Vector2 right => new(1f, 0f);

    public readonly float sqrMagnitude => x * x + y * y;
    public readonly float magnitude => MathF.Sqrt(sqrMagnitude);

    /// <summary>The same direction with a length of 1, or zero for tiny vectors.</summary>
    public readonly Vector2 normalized
    {
        get
        {
            float length = magnitude;
            return length > 1E-05f ? this / length : zero;
        }
    }

    public void Normalize() => this = normalized;

    public void Set(float newX, float newY) => this = new Vector2(newX, newY);

    public static float Dot(Vector2 a, Vector2 b) => a.x * b.x + a.y * b.y;
    public static float Distance(Vector2 a, Vector2 b) => (a - b).magnitude;
    public static Vector2 Scale(Vector2 a, Vector2 b) => new(a.x * b.x, a.y * b.y);
    public static Vector2 Perpendicular(Vector2 direction) => new(-direction.y, direction.x);

    /// <summary>The angle between two directions in degrees, from 0 to 180.</summary>
    public static float Angle(Vector2 from, Vector2 to) => Vector3.Angle(from, to);

    public static Vector2 Lerp(Vector2 a, Vector2 b, float t) => LerpUnclamped(a, b, Mathf.Clamp01(t));
    public static Vector2 LerpUnclamped(Vector2 a, Vector2 b, float t) => a + (b - a) * t;

    public static Vector2 MoveTowards(Vector2 current, Vector2 target, float maxDistanceDelta) =>
        Vector3.MoveTowards(current, target, maxDistanceDelta);

    public static Vector2 ClampMagnitude(Vector2 vector, float maxLength) =>
        vector.sqrMagnitude > maxLength * maxLength ? vector.normalized * maxLength : vector;

    public static Vector2 operator +(Vector2 a, Vector2 b) => new(a.x + b.x, a.y + b.y);
    public static Vector2 operator -(Vector2 a, Vector2 b) => new(a.x - b.x, a.y - b.y);
    public static Vector2 operator -(Vector2 a) => new(-a.x, -a.y);
    public static Vector2 operator *(Vector2 a, float d) => new(a.x * d, a.y * d);
    public static Vector2 operator *(float d, Vector2 a) => a * d;
    public static Vector2 operator /(Vector2 a, float d) => new(a.x / d, a.y / d);

    public static implicit operator Vector2(Vector3 v) => new(v.x, v.y);
    public static implicit operator Vector3(Vector2 v) => new(v.x, v.y, 0f);

    /// <summary>Whether the vectors are almost the same.</summary>
    public static bool operator ==(Vector2 a, Vector2 b) => (a - b).sqrMagnitude < 9.99999944E-11f;
    public static bool operator !=(Vector2 a, Vector2 b) => !(a == b);

    public readonly bool Equals(Vector2 other) => x.Equals(other.x) && y.Equals(other.y);
    public override readonly bool Equals(object? other) => other is Vector2 vector && Equals(vector);
    public override readonly int GetHashCode() => HashCode.Combine(x, y);
    public override readonly string ToString() => $"({x:0.00###}, {y:0.00###})";
}
