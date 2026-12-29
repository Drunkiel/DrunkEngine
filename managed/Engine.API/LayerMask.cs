using System;
using Engine.Internal;

namespace Engine;

/// <summary>A set of layers, one bit for each. The layers have names in Project
/// Settings, Tags and Layers.</summary>
public struct LayerMask
{
    public int value;

    /// <summary>The number of a layer, or -1.</summary>
    public static int NameToLayer(string layerName) => Native.FindLayer(layerName);

    /// <summary>Empty if the layer has no name.</summary>
    public static string LayerToName(int layer) => Native.GetLayerName(layer);

    /// <summary>The set of the layers with these names.</summary>
    public static int GetMask(params string[] layerNames)
    {
        int mask = 0;
        foreach (string name in layerNames)
        {
            int layer = NameToLayer(name);
            if (layer < 0)
            {
                Debug.LogWarning($"There is no layer `{name}`.");
                continue;
            }
            mask |= 1 << layer;
        }
        return mask;
    }

    public static implicit operator int(LayerMask mask) => mask.value;
    public static implicit operator LayerMask(int value) => new() { value = value };

    public override readonly string ToString() => Convert.ToString(value, 2);
}
