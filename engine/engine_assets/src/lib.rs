//! Images, sprites and fonts of a project.
//!
//! An [`AssetLibrary`] knows all files in the `Assets` folder that it can import.
//! Next to each of them it keeps a file with the same name and `.meta`, which holds
//! the id of the asset and its import settings. Scenes refer to assets by this id, so
//! files can be renamed and moved together with their `.meta` file.

mod builtin;
mod font;
mod library;
pub mod slicing;
mod texture;

pub use builtin::{BuiltinSprite, SHAPES, UI_SPRITES};
pub use font::{DEFAULT_FONT, FontAsset};
pub use library::{
    AssetChanges, AssetLibrary, InputActionsAsset, is_font, is_image, is_input_actions,
};
pub use texture::{
    Border, Filter, Pixels, SpriteData, SpriteMode, SpriteRect, SpriteView, TextureAsset,
    TextureSettings, WHOLE_TEXTURE,
};

/// Identifies an asset within a project. 0 stands for none.
pub type AssetId = u64;

/// Ids below this belong to assets of the engine.
const FIRST_PROJECT_ID: AssetId = 1 << 16;
