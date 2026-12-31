//! Makes clips ready for the object that plays them: for its bones, and without the movement
//! of the whole character.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use bevy_ecs::{entity::Entity, hierarchy::ChildOf, world::World};
use engine_scene::{
    GameObject,
    components::Transform,
    engine_assets::{
        AssetLibrary,
        animation::{AnimationType, Avatar, ClipAsset, HumanBone},
    },
    glam::Vec3,
};

use crate::{
    binding::find_object,
    retarget::retarget,
    root::{ChainLink, RootTrack, extract, extract_own},
};

/// So many prepared clips are kept.
const MAX_CACHED: usize = 1024;

/// A clip that is ready, and how it moves the object.
#[derive(Clone)]
pub struct Prepared {
    pub asset: Arc<ClipAsset>,
    pub root: Option<Arc<RootTrack>>,
}

/// The versions of the clip and both avatars, and the hash of the bones above the hips.
type Key = (u64, u64, u64, u64);

/// Versions are never used twice, so this can be shared by everything in the process.
static CACHE: LazyLock<Mutex<HashMap<Key, Prepared>>> = LazyLock::new(Mutex::default);

fn cached(key: Key, make: impl FnOnce() -> Prepared) -> Prepared {
    let lock = || CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = lock().get(&key) {
        return found.clone();
    }
    let result = make();
    let mut cache = lock();
    if cache.len() >= MAX_CACHED {
        cache.clear();
    }
    cache.insert(key, result.clone());
    result
}

/// The clip for the bones of `target`, if it was made for another person.
pub fn for_avatar(
    assets: &AssetLibrary,
    asset: &Arc<ClipAsset>,
    target: Option<&Arc<Avatar>>,
) -> Arc<ClipAsset> {
    let source = assets.avatar(asset.clip.model);
    let (Some(source), Some(target)) = (source, target) else {
        return asset.clone();
    };
    if source.version == target.version {
        return asset.clone();
    }
    let key = (asset.version, source.version, target.version, 0);
    let make = || Prepared {
        asset: retarget(asset, &source, target),
        root: None,
    };
    cached(key, make).asset
}

/// The path of the bone whose movement counts for the whole object. `None` for clips that move
/// only what they say.
fn root_bone(
    assets: &AssetLibrary,
    asset: &ClipAsset,
    avatar: Option<&Arc<Avatar>>,
) -> Option<String> {
    let model = assets.model(asset.clip.model)?;
    if model.settings.animation_type == AnimationType::Humanoid {
        let own = || assets.avatar(asset.clip.model);
        let avatar = avatar.cloned().or_else(own)?;
        return Some(avatar.node(HumanBone::Hips)?.path.clone());
    }
    let name = &model.settings.root_node;
    (!name.is_empty()).then(|| name.clone())
}

/// The objects below `root` down to `entity`.
fn chain(world: &World, root: Entity, entity: Entity) -> Option<Vec<ChainLink>> {
    let mut entities = Vec::new();
    let mut current = entity;
    while current != root {
        entities.push(current);
        current = world.get::<ChildOf>(current)?.parent();
    }
    let mut links: Vec<ChainLink> = Vec::new();
    for entity in entities.into_iter().rev() {
        let name = &world.get::<GameObject>(entity)?.name;
        let path = match links.last() {
            Some(above) => format!("{}/{name}", above.path),
            None => name.clone(),
        };
        let transform = world.get::<Transform>(entity).copied().unwrap_or_default();
        links.push(ChainLink {
            path,
            position: transform.position,
            rotation: transform.quaternion(),
            scale: transform.scale,
        });
    }
    (!links.is_empty()).then_some(links)
}

fn hash_of(chain: &[ChainLink]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for link in chain {
        link.path.hash(&mut hasher);
        let bits = |vector: Vec3| vector.to_array().map(f32::to_bits);
        bits(link.position).hash(&mut hasher);
        bits(link.scale).hash(&mut hasher);
        link.rotation.to_array().map(f32::to_bits).hash(&mut hasher);
    }
    // 0 stands for a clip that keeps the movement.
    hasher.finish().max(1)
}

/// The clip as the object `root` plays it. `applies_motion` tells whether clips move the
/// object itself from where it is.
pub fn prepare(
    world: &World,
    root: Entity,
    assets: &AssetLibrary,
    asset: &Arc<ClipAsset>,
    avatar: Option<&Arc<Avatar>>,
    applies_motion: bool,
) -> Prepared {
    let asset = for_avatar(assets, asset, avatar);
    let found = root_bone(assets, &asset, avatar)
        .and_then(|path| find_object(world, root, &path))
        .and_then(|entity| chain(world, root, entity));
    let with = |(asset, track)| Prepared {
        asset,
        root: Some(Arc::new(track)),
    };
    let without = || Prepared {
        asset: asset.clone(),
        root: None,
    };
    if let Some(chain) = found {
        let source = assets.avatar(asset.clip.model).map_or(0, |a| a.version);
        let target = avatar.map_or(0, |avatar| avatar.version);
        let key = (asset.version, source, target, hash_of(&chain));
        return cached(key, || extract(&asset, &chain).map_or_else(without, with));
    }
    let own = applies_motion.then(|| extract_own(&asset)).flatten();
    own.map_or_else(without, with)
}
