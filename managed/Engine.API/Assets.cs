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
    /// A <see cref="Sprite"/>, <see cref="Texture"/>, <see cref="Font"/>,
    /// <see cref="Material"/>, <see cref="Mesh"/>, <see cref="Model"/>, <see cref="Prefab"/> or
    /// <see cref="RuntimeAnimatorController"/>, or null if it does not exist. `Trees/Oak` is the first mesh in the model `Trees/Oak`, and
    /// `Trees/Oak/Leaves` the one with the name `Leaves`. For an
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
        if (LoadPart(typeof(T), path) is { } asset)
        {
            return asset as T;
        }
        if (IsPart(typeof(T)))
        {
            return null;
        }
        T[] found = Find<T>(path, false);
        return found.Length > 0 ? found[0] : null;
    }

    private static bool IsPart(Type type) =>
        type == typeof(Material) || type == typeof(Model) || type == typeof(Texture) || type == typeof(Mesh)
        || type == typeof(Prefab) || type == typeof(RuntimeAnimatorController)
        || type == typeof(AudioClip);

    private static object? LoadPart(Type type, string path) => type switch
    {
        _ when type == typeof(Material) => Native.FindAsset(AssetKind.Material, path) is { } id ? new Material(id) : null,
        _ when type == typeof(Model) => Native.FindAsset(AssetKind.Model, path) is { } id ? new Model(id.Asset) : null,
        _ when type == typeof(Prefab) => Native.FindAsset(AssetKind.Prefab, path) is { } id ? new Prefab(id.Asset) : null,
        _ when type == typeof(RuntimeAnimatorController) => Native.FindAsset(AssetKind.Controller, path) is { } id
            ? new RuntimeAnimatorController(id.Asset) : null,
        _ when type == typeof(AudioClip) => Native.FindAsset(AssetKind.AudioClip, path) is { } id ? new AudioClip(id.Asset) : null,
        _ when type == typeof(Texture) => Native.FindAsset(AssetKind.Texture, path) is { } id ? new Texture(id) : null,
        _ when type == typeof(Mesh) => Native.FindAsset(AssetKind.Mesh, path) is { } id ? new Mesh(id) : null,
        _ => null,
    };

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
