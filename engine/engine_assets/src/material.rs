//! Materials: how the surface of a mesh looks.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::{Deserialize, Serialize};

use crate::AssetId;

/// The image that a material uses: a file, or an image inside of a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct TextureReference {
    /// 0 for none.
    pub asset: AssetId,
    /// The image within a model.
    #[serde(skip_serializing_if = "is_zero")]
    pub image: u32,
}

fn is_zero(image: &u32) -> bool {
    *image == 0
}

impl TextureReference {
    pub fn is_none(&self) -> bool {
        self.asset == 0
    }
}

impl From<AssetId> for TextureReference {
    fn from(asset: AssetId) -> Self {
        Self { asset, image: 0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shader {
    /// Reacts to light like real materials.
    #[default]
    Standard,
    /// Shows its color without any light.
    Unlit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceMode {
    /// Ignores the alpha of the color.
    #[default]
    Opaque,
    /// Has holes where alpha is below a limit, for example leaves.
    Cutout,
    /// Shows what is behind it, for example glass.
    Transparent,
}

/// The properties of a material. Also the format of `.mat` files.
///
/// Colors are sRGB. Every map multiplies the value it belongs to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaterialData {
    pub shader: Shader,
    pub surface: SurfaceMode,
    /// The lowest alpha that is visible with [`SurfaceMode::Cutout`].
    pub alpha_cutoff: f32,
    /// Whether the back of triangles is drawn.
    pub double_sided: bool,
    pub color: [f32; 4],
    pub color_map: TextureReference,
    pub metallic: f32,
    /// The blue channel counts, so that images with several maps in one work.
    pub metallic_map: TextureReference,
    /// The opposite of roughness.
    pub smoothness: f32,
    /// The green channel counts.
    pub roughness_map: TextureReference,
    /// Directions in tangent space, with Y up as in OpenGL.
    pub normal_map: TextureReference,
    pub normal_strength: f32,
    /// How much light from the sky reaches the surface. The red channel counts.
    pub occlusion_map: TextureReference,
    pub occlusion_strength: f32,
    pub emission: [f32; 3],
    pub emission_intensity: f32,
    pub emission_map: TextureReference,
    /// How often the maps are repeated.
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
}

impl Default for MaterialData {
    fn default() -> Self {
        Self {
            shader: Shader::Standard,
            surface: SurfaceMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            color: [1.0; 4],
            color_map: TextureReference::default(),
            metallic: 0.0,
            metallic_map: TextureReference::default(),
            smoothness: 0.5,
            roughness_map: TextureReference::default(),
            normal_map: TextureReference::default(),
            normal_strength: 1.0,
            occlusion_map: TextureReference::default(),
            occlusion_strength: 1.0,
            emission: [0.0; 3],
            emission_intensity: 1.0,
            emission_map: TextureReference::default(),
            tiling: [1.0; 2],
            offset: [0.0; 2],
        }
    }
}

impl MaterialData {
    /// The images in a fixed order: color, metallic, roughness, normal, occlusion and
    /// emission.
    pub fn maps(&self) -> [TextureReference; 6] {
        [
            self.color_map,
            self.metallic_map,
            self.roughness_map,
            self.normal_map,
            self.occlusion_map,
            self.emission_map,
        ]
    }

    pub fn maps_mut(&mut self) -> [&mut TextureReference; 6] {
        [
            &mut self.color_map,
            &mut self.metallic_map,
            &mut self.roughness_map,
            &mut self.normal_map,
            &mut self.occlusion_map,
            &mut self.emission_map,
        ]
    }
}

/// A material with a name. It never changes: when it is edited, a new one takes its place.
#[derive(Debug)]
pub struct MaterialAsset {
    /// Different for every material that was ever made. For caches.
    pub version: u64,
    pub name: String,
    /// `None` for materials inside of models and that of the engine.
    pub path: Option<PathBuf>,
    pub data: MaterialData,
}

impl MaterialAsset {
    pub fn new(name: String, path: Option<PathBuf>, data: MaterialData) -> Self {
        static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);
        Self {
            version: NEXT_VERSION.fetch_add(1, Ordering::Relaxed),
            name,
            path,
            data,
        }
    }

    /// The material of objects that have none.
    pub(crate) fn builtin() -> Arc<Self> {
        let data = MaterialData {
            // Planes and quads can be seen from both sides without a material.
            double_sided: true,
            smoothness: 0.3,
            ..MaterialData::default()
        };
        Arc::new(Self::new("Default".to_owned(), None, data))
    }
}
