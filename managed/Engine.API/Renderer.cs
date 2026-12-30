using Engine.Internal;

namespace Engine;

/// <summary>Draws a mesh.</summary>
public abstract class Renderer : NativeComponent
{
    public abstract Mesh? mesh { get; set; }

    /// <summary>Multiplies the color of the materials. Unlike changing a material, this
    /// does not make the game slower.</summary>
    public abstract Color color { get; set; }
    public abstract bool castShadows { get; set; }
    public abstract bool receiveShadows { get; set; }

    /// <summary>The first material. Reading it makes a copy that only this object uses,
    /// so that changing it changes no other object.</summary>
    public Material? material
    {
        get => Native.GetMaterial(gameObject.Id, 0, true);
        set => Native.SetMaterial(gameObject.Id, 0, value);
    }

    /// <summary>The first material, which other objects can use too. Changes last until
    /// the game ends.</summary>
    public Material? sharedMaterial
    {
        get => Native.GetMaterial(gameObject.Id, 0, false);
        set => Native.SetMaterial(gameObject.Id, 0, value);
    }

    /// <summary>One material for each part of the mesh, copied like
    /// <see cref="material"/>. Assign the array to change which ones are used.</summary>
    public Material[] materials
    {
        get => AllMaterials(true);
        set => SetMaterials(value);
    }

    /// <summary>One material for each part of the mesh.</summary>
    public Material[] sharedMaterials
    {
        get => AllMaterials(false);
        set => SetMaterials(value);
    }

    private Material[] AllMaterials(bool copy)
    {
        var result = new Material[Native.GetMaterialCount(gameObject.Id)];
        for (int i = 0; i < result.Length; i++)
        {
            result[i] = Native.GetMaterial(gameObject.Id, i, copy)!;
        }
        return result;
    }

    private void SetMaterials(Material[] materials)
    {
        for (int i = 0; i < materials.Length; i++)
        {
            Native.SetMaterial(gameObject.Id, i, materials[i]);
        }
    }
}
