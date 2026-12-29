using System;

namespace Engine;

/// <summary>An sRGB color. Every channel is from 0 to 1. Only sprites and the user
/// interface use alpha.</summary>
[Serializable]
public struct Color : IEquatable<Color>
{
    public float r;
    public float g;
    public float b;
    public float a;

    public Color(float r, float g, float b, float a = 1f)
    {
        this.r = r;
        this.g = g;
        this.b = b;
        this.a = a;
    }

    public static Color white => new(1f, 1f, 1f);
    public static Color black => new(0f, 0f, 0f);
    public static Color gray => new(0.5f, 0.5f, 0.5f);
    public static Color grey => gray;
    public static Color red => new(1f, 0f, 0f);
    public static Color green => new(0f, 1f, 0f);
    public static Color blue => new(0f, 0f, 1f);
    public static Color yellow => new(1f, 0.92f, 0.016f);
    public static Color cyan => new(0f, 1f, 1f);
    public static Color magenta => new(1f, 0f, 1f);
    public static Color clear => new(0f, 0f, 0f, 0f);

    public static Color Lerp(Color a, Color b, float t) => a + (b - a) * Mathf.Clamp01(t);

    /// <summary>Hue, saturation and brightness from 0 to 1.</summary>
    public static Color HSVToRGB(float h, float s, float v)
    {
        float Channel(float offset)
        {
            float k = (offset + h * 6f) % 6f;
            return v - v * s * Mathf.Clamp01(Mathf.Min(k, 4f - k));
        }
        return new Color(Channel(5f), Channel(3f), Channel(1f));
    }

    public static Color operator +(Color a, Color b) => new(a.r + b.r, a.g + b.g, a.b + b.b, a.a + b.a);
    public static Color operator -(Color a, Color b) => new(a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a);
    public static Color operator *(Color a, Color b) => new(a.r * b.r, a.g * b.g, a.b * b.b, a.a * b.a);
    public static Color operator *(Color a, float d) => new(a.r * d, a.g * d, a.b * d, a.a * d);
    public static Color operator *(float d, Color a) => a * d;
    public static bool operator ==(Color a, Color b) => a.Equals(b);
    public static bool operator !=(Color a, Color b) => !a.Equals(b);

    public readonly bool Equals(Color other) => r.Equals(other.r) && g.Equals(other.g) && b.Equals(other.b) && a.Equals(other.a);
    public override readonly bool Equals(object? other) => other is Color color && Equals(color);
    public override readonly int GetHashCode() => HashCode.Combine(r, g, b, a);
    public override readonly string ToString() => $"RGBA({r:0.000}, {g:0.000}, {b:0.000}, {a:0.000})";
}
