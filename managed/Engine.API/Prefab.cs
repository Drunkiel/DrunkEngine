using System;
using Engine.Internal;

namespace Engine;

/// <summary>A file with objects that can be created many times. Use it as the type of a field
/// and choose the prefab in the Inspector, or load it with
/// <see cref="Resources.Load{T}(string)"/>.</summary>
public sealed class Prefab : IEquatable<Prefab>
{
    internal ulong Id { get; }

    internal Prefab(ulong id) => Id = id;

    /// <summary>Empty if the file does not exist any more.</summary>
    public string name => Native.GetAssetName(AssetKind.Prefab, new AssetPart(Id, 0));

    /// <summary>Creates the objects of the prefab, with the position and rotation that they
    /// have there. Returns the one that contains all others.</summary>
    public GameObject Instantiate(Transform? parent = null) =>
        ScriptRunner.Instantiate(this, parent, null, null);

    public GameObject Instantiate(Vector3 position, Quaternion rotation, Transform? parent = null) =>
        ScriptRunner.Instantiate(this, parent, position, rotation);

    public bool Equals(Prefab? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as Prefab);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (Prefab)";
    public static bool operator ==(Prefab? a, Prefab? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Prefab? a, Prefab? b) => !(a == b);
}
