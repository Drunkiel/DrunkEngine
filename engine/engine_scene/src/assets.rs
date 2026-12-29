//! Assets in the world of a scene, and references to them in components.

use std::{
    ops::{Deref, DerefMut},
    sync::Arc,
};

use bevy_ecs::resource::Resource;
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use engine_assets::{AssetId, AssetLibrary, BuiltinSprite, SpriteView};

/// The assets of the open project. Copies are cheap, and stay as they are when the assets
/// change.
#[derive(Resource, Clone, Default)]
pub struct Assets(Arc<AssetLibrary>);

impl Assets {
    pub fn new(library: AssetLibrary) -> Self {
        Self(Arc::new(library))
    }
}

impl Deref for Assets {
    type Target = AssetLibrary;

    fn deref(&self) -> &AssetLibrary {
        &self.0
    }
}

impl DerefMut for Assets {
    fn deref_mut(&mut self) -> &mut AssetLibrary {
        Arc::make_mut(&mut self.0)
    }
}

/// A field of a component that refers to a sprite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct SpriteReference {
    /// 0 for no sprite.
    pub texture: AssetId,
    /// The sprite within the image.
    pub sprite: u32,
}

impl SpriteReference {
    pub fn is_none(self) -> bool {
        self.texture == 0
    }

    /// The sprite may not exist any more.
    pub fn get(self, assets: &AssetLibrary) -> Option<SpriteView<'_>> {
        assets.sprite(self.texture, self.sprite)
    }
}

impl From<BuiltinSprite> for SpriteReference {
    fn from(sprite: BuiltinSprite) -> Self {
        Self {
            texture: sprite.texture(),
            sprite: sprite.sprite(),
        }
    }
}

/// A field of a component that refers to a font. 0 is the font of the engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct FontReference(pub AssetId);

/// A field of a component that refers to a file with input actions. 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct InputActionsReference(pub AssetId);

/// The names of the sorting layers of the project. Later ones are in front.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct SortingLayers(pub Vec<String>);

/// The layer of new sprites. It always exists.
pub const DEFAULT_SORTING_LAYER: &str = "Default";

impl SortingLayers {
    /// Its place in the order. Unknown layers are where the default one is.
    pub fn rank(&self, name: &str) -> usize {
        let position = |name: &str| self.0.iter().position(|layer| layer == name);
        position(name)
            .or_else(|| position(DEFAULT_SORTING_LAYER))
            .unwrap_or(0)
    }
}
