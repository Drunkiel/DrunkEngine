using Engine.Internal;

namespace Engine;

public static class Time
{
    private static float scale = 1f;

    /// <summary>Seconds since the previous frame. In FixedUpdate the same as
    /// <see cref="fixedDeltaTime"/>.</summary>
    public static float deltaTime { get; internal set; }

    /// <summary>Seconds since the game started.</summary>
    public static float time => (float)timeAsDouble;
    public static double timeAsDouble { get; internal set; }

    /// <summary>Like <see cref="deltaTime"/>, but not changed by <see cref="timeScale"/>.</summary>
    public static float unscaledDeltaTime { get; internal set; }
    public static float unscaledTime { get; internal set; }

    /// <summary>Seconds between two calls of FixedUpdate.</summary>
    public static float fixedDeltaTime { get; internal set; }

    public static int frameCount { get; internal set; }

    /// <summary>How fast time passes; 0 stops it and 1 is normal.</summary>
    public static float timeScale
    {
        get => scale;
        set
        {
            scale = Mathf.Max(value, 0f);
            Native.SetTimeScale(scale);
        }
    }

    internal static void Reset(float initialScale)
    {
        scale = initialScale;
        deltaTime = unscaledDeltaTime = unscaledTime = 0f;
        timeAsDouble = 0.0;
        frameCount = 0;
    }
}
