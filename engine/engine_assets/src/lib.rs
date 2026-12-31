//! Images, sprites, fonts, sounds, models, materials, animations and presets of a project.
//!
//! An [`AssetLibrary`] knows all files in the `Assets` folder that it can import.
//! Next to each of them it keeps a file with the same name and `.meta`, which holds
//! the id of the asset and its import settings. Scenes refer to assets by this id, so
//! files can be renamed and moved together with their `.meta` file.

pub mod animation;
mod audio;
mod builtin;
mod font;
mod library;
mod material;
pub mod mesh;
pub mod model;
mod preset;
pub mod slicing;
mod texture;

pub use audio::{AudioClipAsset, AudioData};
pub use builtin::{BuiltinSprite, SHAPES, UI_SPRITES};
pub use font::{DEFAULT_FONT, DEFAULT_FONT_BOLD, FontAsset, FontSettings, INTER, INTER_BOLD};
pub use library::{
    AssetChanges, AssetLibrary, ImportSettings, InputActionsAsset, PrefabAsset, is_audio, is_clip,
    is_controller, is_font, is_image, is_input_actions, is_material, is_model, is_prefab,
    is_preset,
};
pub use material::{MaterialAsset, MaterialData, Shader, SurfaceMode, TextureReference};
pub use model::{ModelAsset, ModelData, ModelNormals, ModelSettings};
pub use preset::{IMPORT_MODEL, IMPORT_TEXTURE, PresetAsset, PresetData};
pub use texture::{
    Border, Filter, LinearPixels, Pixels, SpriteData, SpriteMode, SpriteRect, SpriteView,
    TextureAsset, TextureSettings, WHOLE_TEXTURE,
};

/// Identifies an asset within a project. 0 stands for none.
pub type AssetId = u64;

/// Ids below this belong to assets of the engine.
const FIRST_PROJECT_ID: AssetId = 1 << 16;
