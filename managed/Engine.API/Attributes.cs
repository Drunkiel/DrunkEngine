using System;

namespace Engine;

/// <summary>Shows a private field in the Inspector and saves it with the scene.</summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class SerializeField : Attribute;

/// <summary>Neither shows nor saves a public field.</summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class HideInInspector : Attribute;

/// <summary>Limits a number in the Inspector.</summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class RangeAttribute(float min, float max) : Attribute
{
    public float min { get; } = min;
    public float max { get; } = max;
}

/// <summary>Adds a heading above a field in the Inspector.</summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class HeaderAttribute(string header) : Attribute
{
    public string header { get; } = header;
}

/// <summary>Explains a field when the pointer is over it.</summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class TooltipAttribute(string tooltip) : Attribute
{
    public string tooltip { get; } = tooltip;
}

/// <summary>Adds other components together with this script.</summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = true)]
public sealed class RequireComponent(Type requiredComponent) : Attribute
{
    public Type requiredComponent { get; } = requiredComponent;
}
