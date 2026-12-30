using System;
using Engine.Internal;

namespace Engine;

/// <summary>An image of the project. Two objects for the same image are equal.</summary>
public sealed class Texture : IEquatable<Texture>
{
    internal AssetPart Id { get; }

    internal Texture(AssetPart id) => Id = id;

    /// <summary>Empty if the image does not exist any more.</summary>
    public string name => Native.GetAssetName(AssetKind.Texture, Id);

    /// <summary>In pixels.</summary>
    public int width => Native.GetTextureSize(Id).Width;
    public int height => Native.GetTextureSize(Id).Height;

    public bool Equals(Texture? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as Texture);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (Texture)";
    public static bool operator ==(Texture? a, Texture? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Texture? a, Texture? b) => !(a == b);
}

/// <summary>The smallest box around something.</summary>
public readonly record struct Bounds(Vector3 min, Vector3 max)
{
    public Vector3 center => (min + max) * 0.5f;
    public Vector3 size => max - min;
    public Vector3 extents => size * 0.5f;
}

/// <summary>A mesh of the engine or in a model. Two objects for the same mesh are
/// equal.</summary>
public sealed class Mesh : IEquatable<Mesh>
{
    internal AssetPart Id { get; }

    internal Mesh(AssetPart id) => Id = id;

    /// <summary>Empty if the mesh does not exist any more.</summary>
    public string name => Native.GetAssetName(AssetKind.Mesh, Id);

    public int vertexCount => Native.GetMeshInfo(Id).Vertices;
    public int triangleCount => Native.GetMeshInfo(Id).Triangles;

    /// <summary>The number of parts that can have different materials.</summary>
    public int subMeshCount => Native.GetMeshInfo(Id).Parts;

    /// <summary>Without the scale of objects that show the mesh.</summary>
    public Bounds bounds
    {
        get
        {
            MeshInfo info = Native.GetMeshInfo(Id);
            return new Bounds(info.Min, info.Max);
        }
    }

    public bool Equals(Mesh? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as Mesh);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (Mesh)";
    public static bool operator ==(Mesh? a, Mesh? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Mesh? a, Mesh? b) => !(a == b);
}

/// <summary>The meshes of the engine.</summary>
public static class PrimitiveMesh
{
    // Must match `BUILTIN_MESHES` and `PrimitiveMesh` in engine_assets/src/mesh.rs.
    private const ulong Asset = 3;

    public static Mesh Cube { get; } = new(new AssetPart(Asset, 0));
    public static Mesh Sphere { get; } = new(new AssetPart(Asset, 1));
    public static Mesh Capsule { get; } = new(new AssetPart(Asset, 2));
    public static Mesh Cylinder { get; } = new(new AssetPart(Asset, 3));
    public static Mesh Plane { get; } = new(new AssetPart(Asset, 4));
    public static Mesh Quad { get; } = new(new AssetPart(Asset, 5));
}

/// <summary>A file with a model.</summary>
public sealed class Model : IEquatable<Model>
{
    internal ulong Id { get; }

    internal Model(ulong id) => Id = id;

    /// <summary>Empty if the file does not exist any more.</summary>
    public string name => Native.GetAssetName(AssetKind.Model, new AssetPart(Id, 0));

    /// <summary>Creates the objects of the model. Returns the one that contains all others,
    /// or null if the file cannot be read.</summary>
    public GameObject? Instantiate(Transform? parent = null) =>
        ObjectTable.Get(Native.CreateModel(Id, parent != null ? parent.gameObject.Id : 0));

    public GameObject? Instantiate(Vector3 position, Quaternion rotation, Transform? parent = null)
    {
        GameObject? result = Instantiate(parent);
        if (result != null)
        {
            result.transform.position = position;
            result.transform.rotation = rotation;
        }
        return result;
    }

    public bool Equals(Model? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as Model);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (Model)";
    public static bool operator ==(Model? a, Model? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Model? a, Model? b) => !(a == b);
}

public enum MaterialShader
{
    Standard,
    /// <summary>Shows its color without any light.</summary>
    Unlit,
}

public enum SurfaceMode
{
    Opaque,
    /// <summary>Has holes where alpha is below <see cref="Material.alphaCutoff"/>.</summary>
    Cutout,
    Transparent,
}

/// <summary>
/// How a surface looks. Two objects for the same material are equal. Changes last until the
/// game ends; files stay as they are.
/// </summary>
public sealed class Material : IEquatable<Material>
{
    internal AssetPart Id { get; }

    internal Material(AssetPart id) => Id = id;

    /// <summary>A white material.</summary>
    public Material()
    {
        Id = Native.DuplicateMaterial(default);
        doubleSided = false;
        smoothness = 0.5f;
    }

    /// <summary>A copy.</summary>
    public Material(Material source) => Id = Native.DuplicateMaterial(source.Id);

    public string name => Native.GetMaterialName(Id);

    public MaterialShader shader
    {
        get => (MaterialShader)Number(MaterialProperty.Shader);
        set => Set(MaterialProperty.Shader, (int)value);
    }

    public SurfaceMode surface
    {
        get => (SurfaceMode)Number(MaterialProperty.Surface);
        set => Set(MaterialProperty.Surface, (int)value);
    }

    public float alphaCutoff
    {
        get => Number(MaterialProperty.AlphaCutoff);
        set => Set(MaterialProperty.AlphaCutoff, value);
    }

    /// <summary>Whether the back of triangles is drawn.</summary>
    public bool doubleSided
    {
        get => Number(MaterialProperty.DoubleSided) != 0f;
        set => Set(MaterialProperty.DoubleSided, value ? 1f : 0f);
    }

    /// <summary>Its alpha has an effect only if <see cref="surface"/> is not
    /// opaque.</summary>
    public Color color
    {
        get => Native.GetMaterialValue(Id, MaterialProperty.Color);
        set => Native.SetMaterialValue(Id, MaterialProperty.Color, value);
    }

    public float metallic
    {
        get => Number(MaterialProperty.Metallic);
        set => Set(MaterialProperty.Metallic, value);
    }

    public float smoothness
    {
        get => Number(MaterialProperty.Smoothness);
        set => Set(MaterialProperty.Smoothness, value);
    }

    public float normalStrength
    {
        get => Number(MaterialProperty.NormalStrength);
        set => Set(MaterialProperty.NormalStrength, value);
    }

    public float occlusionStrength
    {
        get => Number(MaterialProperty.OcclusionStrength);
        set => Set(MaterialProperty.OcclusionStrength, value);
    }

    /// <summary>Light that the surface seems to send out. It does not light other
    /// objects.</summary>
    public Color emission
    {
        get
        {
            Color color = Native.GetMaterialValue(Id, MaterialProperty.Emission);
            return new Color(color.r, color.g, color.b);
        }
        set => Native.SetMaterialValue(Id, MaterialProperty.Emission, value);
    }

    public float emissionIntensity
    {
        get => Number(MaterialProperty.EmissionIntensity);
        set => Set(MaterialProperty.EmissionIntensity, value);
    }

    /// <summary>How often the maps are repeated.</summary>
    public Vector2 mainTextureScale
    {
        get => Vector(MaterialProperty.Tiling);
        set => Set(MaterialProperty.Tiling, value.x, value.y);
    }

    public Vector2 mainTextureOffset
    {
        get => Vector(MaterialProperty.Offset);
        set => Set(MaterialProperty.Offset, value.x, value.y);
    }

    /// <summary>The image with the color.</summary>
    public Texture? mainTexture
    {
        get => Native.GetMaterialMap(Id, MaterialMap.Color);
        set => Native.SetMaterialMap(Id, MaterialMap.Color, value);
    }

    public Texture? metallicMap
    {
        get => Native.GetMaterialMap(Id, MaterialMap.Metallic);
        set => Native.SetMaterialMap(Id, MaterialMap.Metallic, value);
    }

    public Texture? roughnessMap
    {
        get => Native.GetMaterialMap(Id, MaterialMap.Roughness);
        set => Native.SetMaterialMap(Id, MaterialMap.Roughness, value);
    }

    public Texture? normalMap
    {
        get => Native.GetMaterialMap(Id, MaterialMap.Normal);
        set => Native.SetMaterialMap(Id, MaterialMap.Normal, value);
    }

    public Texture? occlusionMap
    {
        get => Native.GetMaterialMap(Id, MaterialMap.Occlusion);
        set => Native.SetMaterialMap(Id, MaterialMap.Occlusion, value);
    }

    public Texture? emissionMap
    {
        get => Native.GetMaterialMap(Id, MaterialMap.Emission);
        set => Native.SetMaterialMap(Id, MaterialMap.Emission, value);
    }

    private float Number(MaterialProperty property) => Native.GetMaterialValue(Id, property).r;

    private Vector2 Vector(MaterialProperty property)
    {
        Color value = Native.GetMaterialValue(Id, property);
        return new Vector2(value.r, value.g);
    }

    private void Set(MaterialProperty property, float x, float y = 0f) =>
        Native.SetMaterialValue(Id, property, new Color(x, y, 0f, 0f));

    public bool Equals(Material? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as Material);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (Material)";
    public static bool operator ==(Material? a, Material? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Material? a, Material? b) => !(a == b);
}
