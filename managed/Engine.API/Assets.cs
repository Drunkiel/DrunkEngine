using System;
using Engine.Internal;

namespace Engine;

/// <summary>A sprite of the project. Two objects for the same sprite are equal.</summary>
public sealed class Sprite : IEquatable<Sprite>
{
    internal SpriteId Id { get; }

    internal Sprite(SpriteId id) => Id = id;

    /// <summary>Empty if the sprite does not exist any more.</summary>
    public string name => Native.GetSpriteName(Id);

    /// <summary>The size in units, as a Sprite Renderer shows it.</summary>
    public Vector2 size => Native.GetSpriteSize(Id);

    public bool Equals(Sprite? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as Sprite);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (Sprite)";
    public static bool operator ==(Sprite? a, Sprite? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Sprite? a, Sprite? b) => !(a == b);
}

/// <summary>A font of the project. Two objects for the same font are equal. Null stands
/// for the font of the engine.</summary>
public sealed class Font : IEquatable<Font>
{
    internal ulong Id { get; }

    internal Font(ulong id) => Id = id;

    public bool Equals(Font? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as Font);
    public override int GetHashCode() => Id.GetHashCode();
    public static bool operator ==(Font? a, Font? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Font? a, Font? b) => !(a == b);
}

/// <summary>Finds assets by their path below the `Assets` folder, without the extension.
/// Unlike in Unity, they do not have to be in a folder called `Resources`.</summary>
public static class Resources
{
    /// <summary>
    /// A <see cref="Sprite"/> or <see cref="Font"/>, or null if it does not exist. For an
    /// image with several sprites, `Enemies/Slime` is the first of them, and
    /// `Enemies/Slime/Jump` the one with the name `Jump`.
    /// </summary>
    public static T? Load<T>(string path) where T : class
    {
        if (typeof(T) == typeof(Font))
        {
            ulong font = Native.FindFont(path);
            return font == 0 ? null : (T)(object)new Font(font);
        }
        T[] found = Find<T>(path, false);
        return found.Length > 0 ? found[0] : null;
    }

    /// <summary>All sprites of an image, or of all images in a folder.</summary>
    public static T[] LoadAll<T>(string path) where T : class => Find<T>(path, true);

    private static T[] Find<T>(string path, bool inFolders) where T : class
    {
        if (typeof(T) != typeof(Sprite))
        {
            throw new ArgumentException($"{typeof(T).Name} cannot be loaded this way.");
        }
        return Array.ConvertAll(Native.FindSprites(path, inFolders), id => (T)(object)new Sprite(id));
    }
}
