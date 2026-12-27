using System;

namespace Engine;

/// <summary>A rotation.</summary>
[Serializable]
public struct Quaternion : IEquatable<Quaternion>
{
    public float x;
    public float y;
    public float z;
    public float w;

    public Quaternion(float x, float y, float z, float w)
    {
        this.x = x;
        this.y = y;
        this.z = z;
        this.w = w;
    }

    public static Quaternion identity => new(0f, 0f, 0f, 1f);

    /// <summary>Angles in degrees, applied in the order Z, X, Y.</summary>
    public Vector3 eulerAngles
    {
        readonly get
        {
            Quaternion q = normalized;
            float sinX = 2f * (q.w * q.x - q.y * q.z);
            float angleX, angleY, angleZ;
            if (MathF.Abs(sinX) > 0.99999f)
            {
                // Looking straight up or down, Y and Z turn around the same axis.
                angleX = MathF.CopySign(Mathf.PI / 2f, sinX);
                angleY = MathF.Atan2(2f * (q.w * q.y - q.x * q.z), 1f - 2f * (q.y * q.y + q.z * q.z));
                angleZ = 0f;
            }
            else
            {
                angleX = MathF.Asin(sinX);
                angleY = MathF.Atan2(2f * (q.x * q.z + q.w * q.y), 1f - 2f * (q.x * q.x + q.y * q.y));
                angleZ = MathF.Atan2(2f * (q.x * q.y + q.w * q.z), 1f - 2f * (q.x * q.x + q.z * q.z));
            }
            return new Vector3(
                Mathf.Repeat(angleX * Mathf.Rad2Deg, 360f),
                Mathf.Repeat(angleY * Mathf.Rad2Deg, 360f),
                Mathf.Repeat(angleZ * Mathf.Rad2Deg, 360f));
        }
        set => this = Euler(value);
    }

    public readonly Quaternion normalized
    {
        get
        {
            float length = MathF.Sqrt(Dot(this, this));
            return length < 1E-10f ? identity : new Quaternion(x / length, y / length, z / length, w / length);
        }
    }

    public void Normalize() => this = normalized;

    public static float Dot(Quaternion a, Quaternion b) => a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;

    public static Quaternion Euler(float x, float y, float z) =>
        AngleAxis(y, Vector3.up) * AngleAxis(x, Vector3.right) * AngleAxis(z, Vector3.forward);

    public static Quaternion Euler(Vector3 euler) => Euler(euler.x, euler.y, euler.z);

    public static Quaternion AngleAxis(float angle, Vector3 axis)
    {
        axis = axis.normalized;
        float half = angle * Mathf.Deg2Rad * 0.5f;
        float sin = MathF.Sin(half);
        return new Quaternion(axis.x * sin, axis.y * sin, axis.z * sin, MathF.Cos(half));
    }

    /// <summary>The rotation whose Z axis points along <paramref name="forward"/>.</summary>
    public static Quaternion LookRotation(Vector3 forward) => LookRotation(forward, Vector3.up);

    public static Quaternion LookRotation(Vector3 forward, Vector3 upwards)
    {
        Vector3 z = forward.normalized;
        if (z == Vector3.zero)
        {
            return identity;
        }
        Vector3 x = Vector3.Cross(upwards, z).normalized;
        if (x == Vector3.zero)
        {
            // Any direction works if `forward` points up.
            return FromToRotation(Vector3.forward, z);
        }
        Vector3 y = Vector3.Cross(z, x);

        // From the matrix with the columns x, y, z.
        float trace = x.x + y.y + z.z;
        if (trace > 0f)
        {
            float s = MathF.Sqrt(trace + 1f) * 2f;
            return new Quaternion((y.z - z.y) / s, (z.x - x.z) / s, (x.y - y.x) / s, s / 4f);
        }
        if (x.x > y.y && x.x > z.z)
        {
            float s = MathF.Sqrt(1f + x.x - y.y - z.z) * 2f;
            return new Quaternion(s / 4f, (y.x + x.y) / s, (z.x + x.z) / s, (y.z - z.y) / s);
        }
        if (y.y > z.z)
        {
            float s = MathF.Sqrt(1f + y.y - x.x - z.z) * 2f;
            return new Quaternion((y.x + x.y) / s, s / 4f, (z.y + y.z) / s, (z.x - x.z) / s);
        }
        else
        {
            float s = MathF.Sqrt(1f + z.z - x.x - y.y) * 2f;
            return new Quaternion((z.x + x.z) / s, (z.y + y.z) / s, s / 4f, (x.y - y.x) / s);
        }
    }

    public static Quaternion FromToRotation(Vector3 fromDirection, Vector3 toDirection)
    {
        Vector3 from = fromDirection.normalized;
        Vector3 to = toDirection.normalized;
        float dot = Vector3.Dot(from, to);
        if (dot < -0.99999f)
        {
            Vector3 axis = Vector3.Cross(Vector3.right, from);
            return AngleAxis(180f, axis.sqrMagnitude > 1E-06f ? axis : Vector3.Cross(Vector3.up, from));
        }
        Vector3 cross = Vector3.Cross(from, to);
        return new Quaternion(cross.x, cross.y, cross.z, 1f + dot).normalized;
    }

    public static Quaternion Inverse(Quaternion rotation)
    {
        Quaternion q = rotation.normalized;
        return new Quaternion(-q.x, -q.y, -q.z, q.w);
    }

    /// <summary>The angle between two rotations in degrees.</summary>
    public static float Angle(Quaternion a, Quaternion b)
    {
        float dot = Mathf.Min(MathF.Abs(Dot(a, b)), 1f);
        return dot > 0.999999f ? 0f : MathF.Acos(dot) * 2f * Mathf.Rad2Deg;
    }

    public static Quaternion Slerp(Quaternion a, Quaternion b, float t) => SlerpUnclamped(a, b, Mathf.Clamp01(t));

    public static Quaternion SlerpUnclamped(Quaternion a, Quaternion b, float t)
    {
        float dot = Dot(a, b);
        if (dot < 0f)
        {
            // The other quaternion for the same rotation is closer.
            b = new Quaternion(-b.x, -b.y, -b.z, -b.w);
            dot = -dot;
        }
        float weightA = 1f - t;
        float weightB = t;
        if (dot < 0.9995f)
        {
            float angle = MathF.Acos(dot);
            float sin = MathF.Sin(angle);
            weightA = MathF.Sin(weightA * angle) / sin;
            weightB = MathF.Sin(weightB * angle) / sin;
        }
        return new Quaternion(
            a.x * weightA + b.x * weightB,
            a.y * weightA + b.y * weightB,
            a.z * weightA + b.z * weightB,
            a.w * weightA + b.w * weightB).normalized;
    }

    public static Quaternion Lerp(Quaternion a, Quaternion b, float t) => Slerp(a, b, t);

    public static Quaternion RotateTowards(Quaternion from, Quaternion to, float maxDegreesDelta)
    {
        float angle = Angle(from, to);
        return angle == 0f ? to : SlerpUnclamped(from, to, Mathf.Min(1f, maxDegreesDelta / angle));
    }

    /// <summary>First <paramref name="b"/>, then <paramref name="a"/>.</summary>
    public static Quaternion operator *(Quaternion a, Quaternion b) => new(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y + a.y * b.w + a.z * b.x - a.x * b.z,
        a.w * b.z + a.z * b.w + a.x * b.y - a.y * b.x,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z);

    public static Vector3 operator *(Quaternion rotation, Vector3 point)
    {
        var axis = new Vector3(rotation.x, rotation.y, rotation.z);
        Vector3 t = Vector3.Cross(axis, point) * 2f;
        return point + t * rotation.w + Vector3.Cross(axis, t);
    }

    /// <summary>Whether the rotations are almost the same.</summary>
    public static bool operator ==(Quaternion a, Quaternion b) => Dot(a, b) > 0.999999f;
    public static bool operator !=(Quaternion a, Quaternion b) => !(a == b);

    public readonly bool Equals(Quaternion other) =>
        x.Equals(other.x) && y.Equals(other.y) && z.Equals(other.z) && w.Equals(other.w);
    public override readonly bool Equals(object? other) => other is Quaternion rotation && Equals(rotation);
    public override readonly int GetHashCode() => HashCode.Combine(x, y, z, w);
    public override readonly string ToString() => $"({x:0.00###}, {y:0.00###}, {z:0.00###}, {w:0.00###})";
}
