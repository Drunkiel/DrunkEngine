//! What the shaders receive. The layouts are the same as in `scene.wgsl`.

use bytemuck::{Pod, Zeroable};
use engine_scene::{
    components::Color,
    engine_assets::Shader,
    glam::{Mat4, UVec4, Vec2, Vec3, Vec4},
    render::{LightKind, RenderLight, RenderMaterial},
};

pub(crate) const CASCADES: usize = 4;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct ViewUniform {
    pub view_projection: Mat4,
    pub inverse: Mat4,
    pub camera: Vec4,
    pub depth: Vec4,
    pub irradiance: [Vec4; 9],
    pub sky_colors: [Vec4; 3],
    pub sky: Vec4,
    pub cascades: [Mat4; CASCADES],
    pub cascade_ends: Vec4,
    pub cascade_pixels: Vec4,
    pub shadow_strength: f32,
    pub light_count: u32,
    pub has_panorama: u32,
    pub has_sun: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct Instance {
    pub transform: Mat4,
    pub color: Vec4,
    /// The material, the first bone, whether it receives shadows, and the shadow map.
    pub numbers: UVec4,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct MaterialUniform {
    color: Vec4,
    emission: Vec3,
    alpha_cutoff: f32,
    tiling: Vec2,
    offset: Vec2,
    metallic: f32,
    roughness: f32,
    normal_strength: f32,
    occlusion_strength: f32,
    is_unlit: u32,
    has_normal_map: u32,
    padding: [u32; 2],
}

impl From<&RenderMaterial> for MaterialUniform {
    fn from(material: &RenderMaterial) -> Self {
        let has_normal_map = material.textures[3].is_some();
        let material = &material.material.data;
        let [r, g, b, a] = material.color;
        let [emission_r, emission_g, emission_b] = material.emission;
        let emission = Color::new(emission_r, emission_g, emission_b).to_linear();
        Self {
            color: Color::new(r, g, b).to_linear().extend(a),
            emission: emission * material.emission_intensity.max(0.0),
            alpha_cutoff: material.alpha_cutoff,
            tiling: material.tiling.into(),
            offset: material.offset.into(),
            metallic: material.metallic.clamp(0.0, 1.0),
            roughness: 1.0 - material.smoothness.clamp(0.0, 1.0),
            normal_strength: material.normal_strength,
            occlusion_strength: material.occlusion_strength.clamp(0.0, 1.0),
            is_unlit: u32::from(material.shader == Shader::Unlit),
            has_normal_map: u32::from(has_normal_map),
            padding: [0; 2],
        }
    }
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct LightUniform {
    position: Vec3,
    range: f32,
    direction: Vec3,
    outer: f32,
    color: Vec3,
    inner: f32,
}

impl From<&RenderLight> for LightUniform {
    fn from(light: &RenderLight) -> Self {
        // The shader takes a range of 0 for a directional light.
        let (range, outer, inner) = match light.kind {
            LightKind::Directional => (0.0, 0.0, 0.0),
            LightKind::Point { range } => (range.max(1e-3), -2.0, 0.0),
            LightKind::Spot {
                range,
                outer,
                inner,
            } => (range.max(1e-3), outer, inner),
        };
        Self {
            position: light.position,
            range,
            direction: light.direction,
            outer,
            color: light.color,
            inner,
        }
    }
}
