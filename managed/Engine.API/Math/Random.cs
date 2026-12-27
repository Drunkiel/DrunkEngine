namespace Engine;

public static class Random
{
    private static System.Random generator = new();

    /// <summary>From 0 to 1.</summary>
    public static float value => generator.NextSingle();

    public static Vector3 onUnitSphere
    {
        get
        {
            float z = Range(-1f, 1f);
            float angle = Range(0f, Mathf.PI * 2f);
            float radius = Mathf.Sqrt(1f - z * z);
            return new Vector3(radius * Mathf.Cos(angle), radius * Mathf.Sin(angle), z);
        }
    }

    public static Vector3 insideUnitSphere => onUnitSphere * Mathf.Pow(value, 1f / 3f);

    public static Vector2 insideUnitCircle
    {
        get
        {
            float angle = Range(0f, Mathf.PI * 2f);
            return new Vector2(Mathf.Cos(angle), Mathf.Sin(angle)) * Mathf.Sqrt(value);
        }
    }

    public static Quaternion rotation => Quaternion.AngleAxis(Range(0f, 360f), onUnitSphere);

    /// <summary>Makes the following numbers the same every time.</summary>
    public static void InitState(int seed) => generator = new System.Random(seed);

    public static float Range(float minInclusive, float maxInclusive) =>
        minInclusive + (maxInclusive - minInclusive) * value;

    /// <summary><paramref name="maxExclusive"/> itself is never returned.</summary>
    public static int Range(int minInclusive, int maxExclusive)
    {
        if (minInclusive == maxExclusive)
        {
            return minInclusive;
        }
        return minInclusive < maxExclusive
            ? generator.Next(minInclusive, maxExclusive)
            : generator.Next(maxExclusive, minInclusive);
    }

    internal static void Reset() => generator = new System.Random();
}
