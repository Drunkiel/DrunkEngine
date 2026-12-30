using System.Runtime.InteropServices;

namespace Engine.Internal;

/// <summary>Must match `CastArguments2D` in engine_scripting/src/native.rs.</summary>
public enum QueryShape2D
{
    Point,
    /// <summary>The radius is `size.x`.</summary>
    Circle,
    Box,
}

/// <summary>Must match `CastArguments2D` in engine_scripting/src/native.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CastArguments2D
{
    public QueryShape2D Shape;
    public Vector2 Origin;
    public Vector2 Size;
    /// <summary>In degrees.</summary>
    public float Angle;
    public Vector2 Direction;
    public float Distance;
    public int Layers;
    public int IncludeTriggers;
    public int IncludeStart;
}

/// <summary>What the class `Physics2D` needs from the engine. The class itself is
/// generated together with the components, because it uses them.</summary>
public static class Physics2DCalls
{
    public static Vector2 Gravity
    {
        get => Native.GetGravity2D();
        set => Native.SetGravity2D(value);
    }

    public static void SyncTransforms() => Native.SyncTransforms2D();

    public static bool Cast(
        QueryShape2D shape, Vector2 origin, Vector2 size, float angle, Vector2 direction, float distance, int layers,
        bool includeTriggers, bool includeStart, out ColliderHit hit) =>
        Native.Cast2D(Arguments(shape, origin, size, angle, direction, distance, layers, includeTriggers, includeStart), out hit);

    public static ColliderHit[] CastAll(
        QueryShape2D shape, Vector2 origin, Vector2 size, float angle, Vector2 direction, float distance, int layers,
        bool includeTriggers, bool includeStart) =>
        Native.CastAll2D(Arguments(shape, origin, size, angle, direction, distance, layers, includeTriggers, includeStart));

    public static ColliderHit[] Overlap(
        QueryShape2D shape, Vector2 point, Vector2 size, float angle, int layers, bool includeTriggers) =>
        // Without a direction, a cast finds what is at its start.
        CastAll(shape, point, size, angle, Vector2.zero, 0f, layers, includeTriggers, true);

    private static CastArguments2D Arguments(
        QueryShape2D shape, Vector2 origin, Vector2 size, float angle, Vector2 direction, float distance, int layers,
        bool includeTriggers, bool includeStart) => new()
        {
            Shape = shape,
            Origin = origin,
            Size = size,
            Angle = angle,
            Direction = direction,
            Distance = distance,
            Layers = layers,
            IncludeTriggers = includeTriggers ? 1 : 0,
            IncludeStart = includeStart ? 1 : 0,
        };
}
