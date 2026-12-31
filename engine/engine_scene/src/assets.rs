//! Assets in the world of a scene, and references to them in components.

use std::{
    collections::HashMap,
    ops::{Deref, DerefMut},
    sync::Arc,
};

use bevy_ecs::{resource::Resource, world::World};
use bevy_reflect::{Reflect, std_traits::ReflectDefault};
use engine_assets::{
    AssetId, AssetLibrary, BuiltinSprite, MaterialAsset, MaterialData, SpriteView,
    mesh::{BUILTIN_MESHES, MeshAsset, PrimitiveMesh},
};

use crate::ObjectId;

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

/// A field of a component that refers to a mesh of the engine or in a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct MeshReference {
    /// 0 for no mesh.
    pub asset: AssetId,
    /// The mesh within the asset.
    pub mesh: u32,
}

impl Default for MeshReference {
    fn default() -> Self {
        PrimitiveMesh::Cube.into()
    }
}

impl MeshReference {
    pub const NONE: Self = Self { asset: 0, mesh: 0 };

    /// The mesh may not exist any more. This can read the file of its model.
    pub fn get(self, assets: &AssetLibrary) -> Option<&Arc<MeshAsset>> {
        assets.mesh(self.asset, self.mesh)
    }
}

impl From<PrimitiveMesh> for MeshReference {
    fn from(mesh: PrimitiveMesh) -> Self {
        Self {
            asset: BUILTIN_MESHES,
            mesh: mesh.id(),
        }
    }
}

/// A field of a component that refers to a material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct MaterialReference {
    /// The file with the material, or the model that contains it. 0 for the material of
    /// the engine.
    pub asset: AssetId,
    /// The material within a model.
    pub material: u32,
}

impl MaterialReference {
    pub fn is_none(self) -> bool {
        self.asset == 0
    }
}

/// A field of a component that refers to an image. 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct ImageReference(pub AssetId);

/// Materials that the running game has made or changed. They hide those of the project,
/// whose files stay as they are.
#[derive(Resource, Clone, Default)]
pub struct RuntimeMaterials {
    materials: HashMap<MaterialReference, Arc<MaterialAsset>>,
    /// Copies that belong to one part of the mesh of an object.
    owners: HashMap<MaterialReference, (ObjectId, usize)>,
    /// The number of materials that were made.
    count: u32,
}

impl RuntimeMaterials {
    /// The asset of materials that do not exist in the project.
    const ASSET: AssetId = 4;

    pub fn get(&self, reference: MaterialReference) -> Option<&Arc<MaterialAsset>> {
        self.materials.get(&reference)
    }

    pub fn add(&mut self, name: String, data: MaterialData) -> MaterialReference {
        self.count += 1;
        let reference = MaterialReference {
            asset: Self::ASSET,
            material: self.count,
        };
        self.set(reference, name, data);
        reference
    }

    pub fn set(&mut self, reference: MaterialReference, name: String, data: MaterialData) {
        let material = Arc::new(MaterialAsset::new(name, None, data));
        self.materials.insert(reference, material);
    }

    /// Notes that a material is used only for one part of the mesh of an object.
    pub fn set_owner(&mut self, reference: MaterialReference, object: ObjectId, part: usize) {
        self.owners.insert(reference, (object, part));
    }

    pub fn is_owner(&self, reference: MaterialReference, object: ObjectId, part: usize) -> bool {
        self.owners.get(&reference) == Some(&(object, part))
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// The material with a reference, or that of the engine.
pub fn find_material(world: &World, reference: MaterialReference) -> &Arc<MaterialAsset> {
    let assets = world.resource::<Assets>();
    let changed = world.resource::<RuntimeMaterials>().get(reference);
    changed
        .or_else(|| assets.material(reference.asset, reference.material))
        .unwrap_or_else(|| assets.default_material())
}

/// A field of a component that refers to a file with input actions. 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct InputActionsReference(pub AssetId);

/// A field of a component that refers to an animator controller. 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct ControllerReference(pub AssetId);

/// A field of a component that refers to a model whose bones are those of a person. 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Default)]
pub struct AvatarReference(pub AssetId);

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
