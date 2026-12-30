
namespace Engine
{
    using Engine.Internal;

    public enum LightType
    {
        Spot,
        Directional,
        Point,
    }

    /// <summary>The common part of <see cref="DirectionalLight"/>, <see cref="PointLight"/>
    /// and <see cref="SpotLight"/>.</summary>
    public abstract class Light : NativeComponent
    {
        public abstract Color color { get; set; }
        public abstract float intensity { get; set; }

        public LightType type => this switch
        {
            DirectionalLight => LightType.Directional,
            PointLight => LightType.Point,
            _ => LightType.Spot,
        };
    }
}
