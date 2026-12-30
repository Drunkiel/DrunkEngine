//! Objects that are stored in a file of their own and can be used many times.
//!
//! In a scene, an instance of a prefab consists of ordinary objects. A [`PrefabLink`] on each
//! of them says which object of the prefab it comes from. When the prefab changes, the
//! instances are taken apart into what is different in them, and are made again from the new
//! prefab and these differences. Files with scenes hold only the differences.
//!
//! Prefabs can contain instances of others. A variant is nothing special: a prefab whose
//! first object is an instance of another prefab.
//!
//! [`Scene::prefabs`](crate::Scene) has the prefabs as they were when the objects in the scene
//! were made. Only then can the differences be found.

mod changes;
mod format;

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

use bevy_ecs::component::Component;
use engine_assets::{AssetId, is_prefab};
use glam::Vec3;

pub use changes::Changes;
pub use format::{Instance, PrefabData, Prefabs};
use format::{compress, expand, find_parts, map_references, read_prefab, sorted, used_prefabs};

use crate::{ObjectData, ObjectId, Scene, SceneFile, SceneSnapshot, assets::Assets};

/// Ids from here on are calculated for objects that were added to prefabs. Half of the
/// numbers that programs can read which store JSON numbers as `f64`.
pub(crate) const FIRST_DERIVED_ID: u64 = 1 << 51;

/// Says that an object comes from a prefab.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrefabLink {
    pub prefab: AssetId,
    /// The object in the prefab.
    pub source: ObjectId,
    /// The first object of the instance in the scene.
    pub root: ObjectId,
}

/// The entry of an instance in the file, if the prefab is missing. Kept so that saving the
/// scene does not lose it.
#[derive(Component, Clone)]
pub(crate) struct MissingPrefab(pub Arc<Instance>);

/// One difference between an instance and its prefab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// A value, component or script that was changed, added or removed. The path is that in
    /// [`Changes`].
    Value {
        object: ObjectId,
        path: String,
    },
    AddedObject(ObjectId),
    /// By the id in the prefab.
    RemovedObject(ObjectId),
}

/// What [`Scene::apply_to_prefab`] prepares.
pub struct PrefabUpdate {
    /// The new contents of the file.
    pub file: SceneFile,
    root: ObjectId,
    /// Objects of the scene that belong to the prefab from now on, with their ids there.
    added: BTreeMap<ObjectId, ObjectId>,
}

impl PrefabUpdate {
    /// Whether objects of the scene become part of the prefab.
    pub fn has_added(&self) -> bool {
        !self.added.is_empty()
    }
}

type Objects = Vec<Arc<ObjectData>>;

impl Scene {
    // Files

    /// Replaces all objects with those of a file.
    pub fn load(&mut self, file: &SceneFile) {
        for asset in used_prefabs(&file.objects) {
            if !self.ensure_prefab(asset) {
                log::warn!("a prefab is missing; its objects are kept in the file, but not shown");
            }
        }
        let objects = expand(&file.objects, &self.prefabs, &self.registry);
        self.clear();
        for object in objects {
            self.load_object(&object);
        }
    }

    /// The scene as it is written to a file.
    pub fn to_file(&self) -> SceneFile {
        self.snapshot().to_file(self)
    }

    /// One object with everything below it, as the contents of a prefab. `None` if there is
    /// no such object.
    ///
    /// If the object is an instance, the prefab becomes a variant.
    pub fn to_prefab_file(&self, id: ObjectId) -> Option<SceneFile> {
        let objects = self.subtree(id);
        let ids: HashMap<_, _> = objects.iter().map(|o| (o.id, o.id)).collect();
        let first = objects.first()?.id;
        Some(self.prefab_file(&objects, &ids, first))
    }

    /// `ids` are those in the file.
    fn prefab_file(
        &self,
        objects: &[Arc<ObjectData>],
        ids: &HashMap<ObjectId, ObjectId>,
        first: ObjectId,
    ) -> SceneFile {
        let map = |id| ids.get(&id).copied();
        let objects: Objects = objects
            .iter()
            .filter_map(|object| {
                let mut new = ObjectData::clone(object);
                new.id = map(object.id)?;
                new.parent = object.parent.and_then(map).filter(|_| object.id != first);
                new.link = object.link.and_then(|link| {
                    let root = map(link.root)?;
                    Some(PrefabLink { root, ..link })
                });
                // Other objects of the scene are not in the prefab.
                map_references(&mut new, &self.registry, &map);
                Some(Arc::new(new))
            })
            .collect();
        SceneFile::new(compress(&objects, &self.prefabs, &self.registry))
    }

    fn subtree(&self, id: ObjectId) -> Objects {
        self.copy(id)
            .map(|copy| copy.into_objects())
            .unwrap_or_default()
    }

    // Prefabs that the scene knows

    /// Reads a prefab if the scene does not know it yet. Returns whether it exists.
    fn ensure_prefab(&mut self, asset: AssetId) -> bool {
        if self.prefabs.get(asset).is_some() {
            return true;
        }
        let library = self.world.resource::<Assets>().clone();
        match read_prefab(asset, &library, &self.registry, &mut Vec::new()) {
            Some(data) => {
                self.prefabs.insert(asset, Arc::new(data));
                true
            }
            None => false,
        }
    }

    /// Whether a prefab contains another one, or is the same.
    pub fn prefab_uses(&mut self, prefab: AssetId, used: AssetId) -> bool {
        prefab == used
            || (self.ensure_prefab(prefab)
                && self.prefabs.get(prefab).is_some_and(|data| data.uses(used)))
    }

    /// The prefab that a variant is based on.
    pub fn prefab_base(&mut self, prefab: AssetId) -> Option<AssetId> {
        self.ensure_prefab(prefab);
        let data = self.prefabs.get(prefab)?;
        data.objects.first()?.link.map(|link| link.prefab)
    }

    /// Changes the instances of all prefabs whose files have changed. Returns whether there
    /// were any, or prefabs that were missing before.
    pub fn refresh_prefabs(&mut self) -> bool {
        let Some(new) = self.new_prefabs() else {
            return self.restore_missing();
        };
        let snapshot = self.snapshot();
        let target = SceneSnapshot {
            objects: rebase(&snapshot, &new, self),
            prefabs: new.clone(),
        };
        self.prefabs = new;
        self.restore_changes(&snapshot, &target);
        self.restore_missing();
        true
    }

    /// The known prefabs as their files are now. `None` if none of them have changed.
    fn new_prefabs(&self) -> Option<Prefabs> {
        let library = self.world.resource::<Assets>();
        let mut new = self.prefabs.clone();
        let mut has_changed = false;
        for asset in self.prefabs.assets() {
            let is_current = |data: &Arc<PrefabData>| data.is_current(library);
            // Instances of a prefab that was removed stay as they are.
            if self.prefabs.get(asset).is_none_or(is_current) || library.prefab(asset).is_none() {
                continue;
            }
            if let Some(data) = read_prefab(asset, library, &self.registry, &mut Vec::new()) {
                new.insert(asset, Arc::new(data));
                has_changed = true;
            }
        }
        has_changed.then_some(new)
    }

    /// Creates the objects of prefabs that were missing when the scene was opened.
    fn restore_missing(&mut self) -> bool {
        let mut query = self.world.query::<&MissingPrefab>();
        let assets: BTreeSet<_> = query
            .iter(&self.world)
            .map(|missing| missing.0.asset)
            .collect();
        let mut found = false;
        for asset in assets {
            found |= self.ensure_prefab(asset);
        }
        if found {
            self.load(&self.to_file());
        }
        found
    }

    /// The snapshot with the prefabs that the scene knows now.
    pub(crate) fn adopt<'a>(&mut self, snapshot: &'a SceneSnapshot) -> Cow<'a, SceneSnapshot> {
        let assets: BTreeSet<_> = snapshot
            .objects
            .iter()
            .filter_map(|object| Some(object.link?.prefab))
            .collect();
        for asset in &assets {
            if !self.ensure_prefab(*asset)
                && let Some(data) = snapshot.prefabs.get(*asset)
            {
                // The file was removed since then.
                self.prefabs.insert(*asset, data.clone());
            }
        }
        let is_same = |asset| snapshot.prefabs.is_same(&self.prefabs, asset);
        if assets.into_iter().all(is_same) {
            return Cow::Borrowed(snapshot);
        }
        Cow::Owned(SceneSnapshot {
            objects: rebase(snapshot, &self.prefabs, self),
            prefabs: self.prefabs.clone(),
        })
    }

    /// The snapshot as it would be if prefabs had been then as they are now.
    pub fn update_snapshot(&mut self, snapshot: &SceneSnapshot) -> SceneSnapshot {
        self.adopt(snapshot).into_owned()
    }

    // Instances

    pub fn prefab_link(&self, id: ObjectId) -> Option<PrefabLink> {
        self.component::<PrefabLink>(id).copied()
    }

    /// The prefab of an instance, if this is its first object.
    pub fn prefab_of(&self, id: ObjectId) -> Option<AssetId> {
        let link = self.prefab_link(id)?;
        (link.root == id).then_some(link.prefab)
    }

    /// Whether an object stands for an instance whose prefab is missing.
    pub fn is_missing_prefab(&self, id: ObjectId) -> bool {
        self.component::<MissingPrefab>(id).is_some()
    }

    /// Whether an object belongs to an instance and is not its first object. The prefab
    /// decides about its place in the hierarchy.
    pub fn is_prefab_part(&self, id: ObjectId) -> bool {
        self.prefab_link(id).is_some_and(|link| link.root != id)
    }

    /// Adds an instance of a prefab as the last child of `parent`, or as a root.
    pub fn instantiate_prefab(
        &mut self,
        asset: AssetId,
        parent: Option<ObjectId>,
    ) -> Result<ObjectId, String> {
        if !self.ensure_prefab(asset) {
            return Err("the prefab does not exist or cannot be read".to_owned());
        }
        let Some(prefab) = self.prefabs.get(asset) else {
            return Err("the prefab does not exist".to_owned());
        };
        let id = ObjectId(self.next_id);
        let others = prefab.objects.iter().skip(1).map(|object| object.id.0);
        let ids = (self.next_id + 1..).map(ObjectId);
        let instance = Instance {
            asset,
            objects: others.zip(ids).collect(),
            ..Default::default()
        };
        let mut root = ObjectData::clone(&prefab.objects[0]);
        root.id = id;
        root.link = None;
        root.prefab = Some(Arc::new(instance));
        for object in expand(&[Arc::new(root)], &self.prefabs, &self.registry) {
            let mut object = ObjectData::clone(&object);
            if object.id == id {
                object.parent = parent;
            }
            self.load_object(&object);
        }
        Ok(id)
    }

    /// Makes an instance independent of its prefab. Instances of other prefabs in it stay
    /// what they are, so a variant becomes an instance of the prefab it is based on.
    pub fn unpack_prefab(&mut self, root: ObjectId) {
        let Some(asset) = self.prefab_of(root) else {
            return;
        };
        let objects = self.subtree(root);
        let parts = find_parts(&objects, &self.prefabs).remove(&root);
        let parts = parts.unwrap_or_default();
        let Some(prefab) = self.prefabs.get(asset).cloned() else {
            return;
        };
        for object in objects {
            let Some(link) = object.link.filter(|link| link.root == root) else {
                continue;
            };
            let nested = parts
                .get(&link.source)
                .filter(|id| **id == object.id)
                .and_then(|_| prefab.get(link.source)?.link)
                .and_then(|nested| {
                    let root = *parts.get(&nested.root)?;
                    Some(PrefabLink { root, ..nested })
                })
                .filter(|nested| self.ensure_prefab(nested.prefab));
            self.set_link(object.id, nested);
        }
    }

    fn set_link(&mut self, id: ObjectId, link: Option<PrefabLink>) {
        if let Some(entity) = self.entity(id) {
            self.revision += 1;
            let mut entity = self.world.entity_mut(entity);
            match link {
                Some(link) => entity.insert(link),
                None => entity.remove::<PrefabLink>(),
            };
        }
    }

    /// Everything in an instance that is not as in the prefab, except for what is always its
    /// own, such as its position.
    pub fn prefab_differences(&self, root: ObjectId) -> Vec<Difference> {
        let Some(asset) = self.prefab_of(root) else {
            return Vec::new();
        };
        let objects = self.subtree(root);
        let file = compress(&objects, &self.prefabs, &self.registry);
        let parts = find_parts(&objects, &self.prefabs)
            .remove(&root)
            .unwrap_or_default();
        let (Some(instance), Some(prefab)) = (
            file.first().and_then(|object| object.prefab.as_ref()),
            self.prefabs.get(asset),
        ) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for (source, object) in &parts {
            let Some(changes) = instance.changes.get(&source.0) else {
                continue;
            };
            let is_root = *object == root;
            let paths = changes.set.keys().chain(&changes.removed);
            let paths = paths.filter(|path| !(is_root && changes::is_own_value(path)));
            result.extend(paths.map(|path| Difference::Value {
                object: *object,
                path: path.clone(),
            }));
        }
        let is_part = |id| parts.values().any(|part| *part == id);
        let added = objects.iter().filter(|object| {
            object.id != root && !is_part(object.id) && object.parent.is_some_and(is_part)
        });
        result.extend(added.map(|object| Difference::AddedObject(object.id)));
        // In the order of the prefab.
        let removed = prefab.objects.iter().map(|object| object.id);
        let removed = removed.filter(|id| instance.removed.contains(&id.0));
        result.extend(removed.map(Difference::RemovedObject));
        result
    }

    /// Describes a difference of an instance for users: the object, and what is different.
    pub fn describe_difference(&self, root: ObjectId, difference: &Difference) -> (String, String) {
        let name = |id| {
            self.object(id)
                .map_or_else(String::new, |object| object.name.clone())
        };
        match difference {
            Difference::Value { object, path } => {
                (name(*object), changes::title(path, &self.registry))
            }
            Difference::AddedObject(object) => (name(*object), "Added object".to_owned()),
            Difference::RemovedObject(source) => {
                let prefab = self
                    .prefab_of(root)
                    .and_then(|asset| self.prefabs.get(asset));
                let source = prefab.and_then(|prefab| prefab.get(*source));
                let name = source.map_or_else(String::new, |object| object.name.clone());
                (name, "Removed object".to_owned())
            }
        }
    }

    /// Makes parts of an instance like the prefab again.
    pub fn revert_to_prefab(&mut self, root: ObjectId, differences: &[Difference]) {
        let Some(link) = self.prefab_link(root).filter(|link| link.root == root) else {
            return;
        };
        for difference in differences {
            if let Difference::AddedObject(object) = difference {
                self.remove(*object);
            }
        }
        let current = self.snapshot();
        let mut file = compress(&current.objects, &self.prefabs, &self.registry);
        let sources: HashMap<_, _> = current
            .objects
            .iter()
            .filter_map(|object| Some((object.id, object.link?.source)))
            .collect();
        let Some(entry) = file.iter_mut().find(|object| object.id == root) else {
            return;
        };
        let Some(instance) = &mut Arc::make_mut(entry).prefab else {
            return;
        };
        let instance = Arc::make_mut(instance);
        for difference in differences {
            match difference {
                Difference::Value { object, path } => {
                    if let Some(source) = sources.get(object)
                        && let Some(changes) = instance.changes.get_mut(&source.0)
                    {
                        *changes = changes.only(|other| other != path);
                    }
                }
                Difference::RemovedObject(source) => {
                    instance.removed.remove(&source.0);
                }
                Difference::AddedObject(_) => {}
            }
        }
        debug_assert_eq!(instance.asset, link.prefab);
        let target = SceneSnapshot {
            objects: expand(&file, &self.prefabs, &self.registry),
            prefabs: self.prefabs.clone(),
        };
        self.restore_changes(&current, &target);
    }

    /// Prepares to change the prefab of an instance to what is different in the instance.
    /// Write the file, then call [`finish_update`](Self::finish_update).
    pub fn apply_to_prefab(
        &mut self,
        root: ObjectId,
        differences: &[Difference],
    ) -> Option<PrefabUpdate> {
        let asset = self.prefab_of(root)?;
        let prefab = self.prefabs.get(asset)?.clone();
        let nested: BTreeSet<_> = prefab
            .objects
            .iter()
            .filter_map(|object| Some(object.link?.prefab))
            .collect();
        for asset in nested {
            self.ensure_prefab(asset);
        }
        let objects = self.subtree(root);
        let parts = find_parts(&objects, &self.prefabs).remove(&root)?;
        let file = compress(&objects, &self.prefabs, &self.registry);
        let instance = file.first()?.prefab.clone()?;

        // From the ids in the scene to those in the prefab.
        let mut sources: HashMap<ObjectId, ObjectId> =
            parts.iter().map(|(source, id)| (*id, *source)).collect();
        let normal_ids = prefab.objects.iter().map(|object| object.id.0);
        let last = normal_ids.filter(|id| *id < FIRST_DERIVED_ID).max();
        let mut next_id = last.unwrap_or(0) + 1;
        let mut added = BTreeMap::new();
        let mut added_objects = Vec::new();
        for difference in differences {
            let Difference::AddedObject(object) = difference else {
                continue;
            };
            for object in self.subtree(*object) {
                let id = ObjectId(next_id);
                next_id += 1;
                sources.insert(object.id, id);
                added.insert(object.id, id);
                added_objects.push(object);
            }
        }

        let to_prefab = |id: ObjectId| sources.get(&id).copied();
        let to_scene = |id: ObjectId| parts.get(&id).copied();
        let mut result = Vec::new();
        let mut removed = BTreeSet::new();
        for source in &prefab.objects {
            let is_removed = differences.contains(&Difference::RemovedObject(source.id))
                || source
                    .parent
                    .is_some_and(|parent| removed.contains(&parent));
            if is_removed {
                removed.insert(source.id);
                continue;
            }
            let changes = to_scene(source.id).and_then(|object| {
                let changes = instance.changes.get(&source.id.0)?;
                let changes = changes.only(|path| {
                    differences.iter().any(|difference| {
                        matches!(difference, Difference::Value { object: o, path: p }
                            if *o == object && p == path)
                    })
                });
                (!changes.is_empty()).then_some(changes)
            });
            let Some(changes) = changes else {
                result.push(source.clone());
                continue;
            };
            // The changes contain ids of the scene.
            let mut object = ObjectData::clone(source);
            map_references(&mut object, &self.registry, &to_scene);
            changes.apply(&mut object);
            map_references(&mut object, &self.registry, &to_prefab);
            result.push(Arc::new(object));
        }
        for object in added_objects {
            let mut new = ObjectData::clone(&object);
            new.id = added[&object.id];
            new.parent = object.parent.and_then(to_prefab);
            new.link = object.link.and_then(|link| {
                let root = *added.get(&link.root)?;
                Some(PrefabLink { root, ..link })
            });
            map_references(&mut new, &self.registry, &to_prefab);
            result.push(Arc::new(new));
        }
        let result = sorted(result);
        Some(PrefabUpdate {
            file: SceneFile::new(compress(&result, &self.prefabs, &self.registry)),
            root,
            added,
        })
    }

    /// Call after the file of an update was written and imported. Changes all other instances.
    pub fn finish_update(&mut self, update: &PrefabUpdate) {
        let Some(asset) = self.prefab_of(update.root) else {
            return;
        };
        let snapshot = self.snapshot();
        let Some(new) = self.new_prefabs() else {
            return;
        };
        let mut file = compress(&snapshot.objects, &self.prefabs, &self.registry);
        // For this instance, the new prefab is what it has to be compared with.
        let mut objects = self.subtree(update.root);
        let own: BTreeSet<_> = objects.iter().map(|object| object.id).collect();
        for object in &mut objects {
            if let Some(source) = update.added.get(&object.id) {
                Arc::make_mut(object).link = Some(PrefabLink {
                    prefab: asset,
                    source: *source,
                    root: update.root,
                });
            }
        }
        let mut entries = compress(&objects, &new, &self.registry);
        if let Some(first) = file.iter().position(|object| object.id == update.root) {
            if let Some(entry) = entries.first_mut() {
                let entry = Arc::make_mut(entry);
                entry.parent = file[first].parent;
                entry.index = file[first].index;
            }
            let count = file[first..]
                .iter()
                .take_while(|object| own.contains(&object.id))
                .count();
            file.splice(first..first + count, entries);
        }
        let target = SceneSnapshot {
            objects: expand(&file, &new, &self.registry),
            prefabs: new.clone(),
        };
        self.prefabs = new;
        self.restore_changes(&snapshot, &target);
    }

    /// Prepares to make a prefab from an object with everything below it, at the origin.
    /// Write the file, then call [`link_to_prefab`](Self::link_to_prefab).
    ///
    /// An instance of a prefab becomes a variant.
    pub fn create_prefab(&mut self, id: ObjectId) -> Option<PrefabUpdate> {
        let objects = self.subtree(id);
        let ids: BTreeMap<_, _> = objects
            .iter()
            .zip(1..)
            .map(|(object, id)| (object.id, ObjectId(id)))
            .collect();
        let mut at_origin = objects;
        let first = Arc::make_mut(at_origin.first_mut()?);
        if let Some(transform) = first.components.get_mut("engine.transform")
            && let Some(position) = transform.get_mut("position")
        {
            *position = serde_json::to_value(Vec3::ZERO.to_array()).unwrap_or_default();
        }
        let map = ids.iter().map(|(old, new)| (*old, *new)).collect();
        Some(PrefabUpdate {
            file: self.prefab_file(&at_origin, &map, id),
            root: id,
            added: ids,
        })
    }

    /// Makes an object the instance of a prefab that was created from it.
    pub fn link_to_prefab(&mut self, update: &PrefabUpdate, prefab: AssetId) {
        if !self.ensure_prefab(prefab) {
            return;
        }
        for (object, source) in &update.added {
            let link = PrefabLink {
                prefab,
                source: *source,
                root: update.root,
            };
            self.set_link(*object, Some(link));
        }
    }

    /// The prefab at a path below `Assets` without extension.
    pub fn find_prefab(&self, path: &str) -> Option<AssetId> {
        self.world.resource::<Assets>().find(path, is_prefab)
    }
}

/// The contents of a file for a prefab that is based on another one, without any differences.
pub fn variant_of(base: AssetId, name: &str) -> SceneFile {
    let root = ObjectData {
        id: ObjectId(1),
        name: name.to_owned(),
        active: true,
        layer: 0,
        parent: None,
        components: BTreeMap::new(),
        scripts: Vec::new(),
        prefab: Some(Arc::new(Instance {
            asset: base,
            ..Default::default()
        })),
        index: None,
        link: None,
    };
    SceneFile::new(vec![Arc::new(root)])
}

/// The objects of a snapshot as they would be with other prefabs.
fn rebase(snapshot: &SceneSnapshot, prefabs: &Prefabs, scene: &Scene) -> Objects {
    let file = compress(&snapshot.objects, &snapshot.prefabs, &scene.registry);
    expand(&file, prefabs, &scene.registry)
}

impl SceneSnapshot {
    /// The contents of the snapshot as they are written to a file.
    pub fn to_file(&self, scene: &Scene) -> SceneFile {
        SceneFile::new(compress(&self.objects, &self.prefabs, &scene.registry))
    }
}

#[cfg(test)]
mod tests;
