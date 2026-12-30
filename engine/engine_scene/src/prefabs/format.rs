//! Turns the objects of a file into those of a scene and back.
//!
//! A file has one entry for an instance of a prefab, with what is different in it. In a scene,
//! all objects of the instance exist, and each of them knows where it comes from.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use engine_assets::{AssetId, AssetLibrary};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Changes, FIRST_DERIVED_ID, PrefabLink};
use crate::{ComponentRegistry, ObjectData, ObjectId, SceneFile, scripts};

/// Objects that come from a prefab, in a file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub(super) asset: AssetId,
    /// The ids of the objects below the first one, by their ids in the prefab.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) objects: BTreeMap<u64, ObjectId>,
    /// Objects of the prefab that this instance does not have, nor what is below them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) removed: BTreeSet<u64>,
    /// By the id of the object in the prefab.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) changes: BTreeMap<u64, Changes>,
    /// Objects below those of the prefab, if that is missing. They are written after this one.
    #[serde(skip)]
    pub(super) hidden: Vec<Arc<ObjectData>>,
}

/// The objects of a prefab, including those that come from other prefabs in it. Like in a
/// scene, but the ids are those in the prefab.
#[derive(Debug)]
pub struct PrefabData {
    /// The first one is above all others.
    pub(super) objects: Vec<Arc<ObjectData>>,
    positions: HashMap<ObjectId, usize>,
    /// Changes of these assets change the prefab. Those that are missing have the version 0.
    versions: Vec<(AssetId, u64)>,
}

impl PrefabData {
    pub(super) fn root(&self) -> ObjectId {
        self.objects[0].id
    }

    pub(super) fn get(&self, id: ObjectId) -> Option<&Arc<ObjectData>> {
        self.objects.get(*self.positions.get(&id)?)
    }

    pub(super) fn uses(&self, prefab: AssetId) -> bool {
        self.versions.iter().any(|(asset, _)| *asset == prefab)
    }

    pub(super) fn is_current(&self, library: &AssetLibrary) -> bool {
        let version = |asset| library.prefab(asset).map_or(0, |prefab| prefab.version);
        self.versions.iter().all(|(asset, v)| version(*asset) == *v)
    }
}

/// The prefabs that objects come from. Clones are cheap.
#[derive(Clone, Debug, Default)]
pub struct Prefabs(Arc<HashMap<AssetId, Arc<PrefabData>>>);

impl Prefabs {
    pub(super) fn get(&self, asset: AssetId) -> Option<&Arc<PrefabData>> {
        self.0.get(&asset)
    }

    pub(super) fn insert(&mut self, asset: AssetId, data: Arc<PrefabData>) {
        Arc::make_mut(&mut self.0).insert(asset, data);
    }

    pub(super) fn assets(&self) -> Vec<AssetId> {
        self.0.keys().copied().collect()
    }

    pub(super) fn is_same(&self, other: &Self, asset: AssetId) -> bool {
        match (self.get(asset), other.get(asset)) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() == b.is_none(),
        }
    }
}

/// Reads a prefab and the prefabs in it. `open` are those that are being read already.
pub(super) fn read_prefab(
    asset: AssetId,
    library: &AssetLibrary,
    registry: &ComponentRegistry,
    open: &mut Vec<AssetId>,
) -> Option<PrefabData> {
    let prefab = library.prefab(asset)?;
    if open.contains(&asset) {
        log::error!("the prefab `{}` contains itself", prefab.name);
        return None;
    }
    let file = SceneFile::parse(&prefab.path, &prefab.text)
        .inspect_err(|error| log::error!("{error}"))
        .ok()?;
    open.push(asset);
    let mut versions = vec![(asset, prefab.version)];
    let mut nested = Prefabs::default();
    for used in used_prefabs(&file.objects) {
        match read_prefab(used, library, registry, open) {
            Some(data) => {
                versions.extend(&data.versions);
                nested.insert(used, Arc::new(data));
            }
            None => versions.push((used, library.prefab(used).map_or(0, |p| p.version))),
        }
    }
    open.pop();

    let mut objects = expand(&file.objects, &nested, registry);
    let root = objects.iter().find(|object| object.parent.is_none());
    let Some(root) = root.map(|object| object.id) else {
        log::error!("the prefab `{}` is empty", prefab.name);
        return None;
    };
    // There is only one object at the top.
    let mut included = HashSet::from([root]);
    objects.retain(|object| {
        let is_below = object
            .parent
            .is_some_and(|parent| included.contains(&parent));
        if is_below {
            included.insert(object.id);
        }
        is_below || object.id == root
    });
    for object in &mut objects {
        let object = Arc::make_mut(object);
        // Every object of a scene has one.
        let transform = object.components.entry("engine.transform".to_owned());
        transform.or_insert_with(|| Value::Object(Map::new()));
        // The file may be older than some fields.
        for (component, value) in &mut object.components {
            registry.normalize(component, value, &Some);
        }
    }
    let ids = objects.iter().map(|object| object.id);
    Some(PrefabData {
        positions: ids.zip(0..).collect(),
        objects,
        versions,
    })
}

/// The prefabs whose instances are among the objects of a file.
pub(super) fn used_prefabs(objects: &[Arc<ObjectData>]) -> BTreeSet<AssetId> {
    let instances = objects.iter().filter_map(|object| object.prefab.as_ref());
    instances.map(|instance| instance.asset).collect()
}

/// Makes everything that an object refers to refer to something else.
pub(super) fn map_references(
    object: &mut ObjectData,
    registry: &ComponentRegistry,
    map: &dyn Fn(ObjectId) -> Option<ObjectId>,
) {
    for (component, value) in &mut object.components {
        if registry.can_refer(component) {
            registry.normalize(component, value, map);
        }
    }
    for script in &mut object.scripts {
        for value in script.values.values_mut() {
            scripts::map_references(value, map);
        }
    }
}

/// An id for an object that was added to a prefab after the file with the instance was
/// written. It is always the same, because other files may refer to it.
fn derived_id(root: ObjectId, source: ObjectId, used: &mut HashSet<ObjectId>) -> ObjectId {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in root
        .0
        .to_le_bytes()
        .into_iter()
        .chain(source.0.to_le_bytes())
    {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let mut id = ObjectId(FIRST_DERIVED_ID | ((hash ^ (hash >> 32)) % FIRST_DERIVED_ID));
    while !used.insert(id) {
        id.0 = FIRST_DERIVED_ID | ((id.0 + 1) % FIRST_DERIVED_ID);
    }
    id
}

/// Objects by their parents, to bring them into the order of the hierarchy.
#[derive(Default)]
struct Tree {
    objects: HashMap<ObjectId, Arc<ObjectData>>,
    children: HashMap<Option<ObjectId>, Vec<ObjectId>>,
}

impl Tree {
    fn add(&mut self, object: Arc<ObjectData>, parent: Option<ObjectId>, index: Option<usize>) {
        let siblings = self.children.entry(parent).or_default();
        let index = index.unwrap_or(siblings.len()).min(siblings.len());
        siblings.insert(index, object.id);
        self.objects.insert(object.id, object);
    }

    fn into_list(mut self) -> Vec<Arc<ObjectData>> {
        let mut result = Vec::with_capacity(self.objects.len());
        let mut open = self.children.remove(&None).unwrap_or_default();
        open.reverse();
        while let Some(id) = open.pop() {
            result.extend(self.objects.remove(&id));
            let children = self.children.remove(&Some(id)).unwrap_or_default();
            open.extend(children.into_iter().rev());
        }
        result
    }
}

/// Brings objects into the order of the hierarchy. Those with the same parent keep theirs.
pub(super) fn sorted(objects: Vec<Arc<ObjectData>>) -> Vec<Arc<ObjectData>> {
    let mut tree = Tree::default();
    for object in objects {
        let parent = object.parent;
        tree.add(object, parent, None);
    }
    tree.into_list()
}

/// Creates all objects of the instances in a file.
pub(super) fn expand(
    file: &[Arc<ObjectData>],
    prefabs: &Prefabs,
    registry: &ComponentRegistry,
) -> Vec<Arc<ObjectData>> {
    if file.iter().all(|object| object.prefab.is_none()) {
        return file.to_vec();
    }
    let mut used: HashSet<ObjectId> = file.iter().map(|object| object.id).collect();
    let instances = file.iter().filter_map(|object| object.prefab.as_ref());
    used.extend(instances.flat_map(|instance| instance.objects.values().copied()));

    let mut tree = Tree::default();
    // The first objects of the instances, and the parents of what is below them.
    let mut roots: HashMap<ObjectId, Arc<ObjectData>> = HashMap::new();
    // Ids in files of objects that do not exist, with the instance they belonged to.
    let mut lost: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut is_missing: HashSet<ObjectId> = HashSet::new();
    for object in file {
        let Some(instance) = &object.prefab else {
            continue;
        };
        lost.extend(instance.objects.values().map(|id| (*id, object.id)));
        let Some(prefab) = prefabs.get(instance.asset) else {
            is_missing.insert(object.id);
            roots.insert(object.id, object.clone());
            continue;
        };
        for part in instantiate(object, instance, prefab, &mut used, registry) {
            lost.remove(&part.id);
            if part.id == object.id {
                roots.insert(part.id, part);
            } else {
                let parent = part.parent;
                tree.add(part, parent, None);
            }
        }
    }
    let ids: HashSet<ObjectId> = file.iter().map(|object| object.id).collect();
    let mut hidden: HashMap<ObjectId, ObjectId> = HashMap::new();
    for object in file {
        let mut parent = object.parent;
        if let Some(id) = parent {
            let missing = lost.get(&id).filter(|root| is_missing.contains(root));
            if let Some(root) = missing.or_else(|| hidden.get(&id)).copied() {
                // Kept until the prefab is there again.
                hidden.insert(object.id, root);
                if let Some(root) = roots.get_mut(&root) {
                    let instance = &mut Arc::make_mut(root).prefab;
                    if let Some(instance) = instance {
                        Arc::make_mut(instance).hidden.push(object.clone());
                    }
                }
                continue;
            }
            if let Some(root) = lost.get(&id) {
                log::warn!(
                    "the parent of `{}` is not in its prefab any more; moved it up",
                    object.name
                );
                parent = Some(*root);
            } else if !ids.contains(&id) && !tree.objects.contains_key(&id) {
                parent = None;
            }
        }
        // The objects at the top are added last, when missing prefabs know what they hide.
        let new = roots.get(&object.id).unwrap_or(object);
        let mut new = new.clone();
        if new.parent != parent || new.index.is_some() {
            let new = Arc::make_mut(&mut new);
            new.parent = parent;
            new.index = None;
        }
        tree.add(new, parent, object.index);
    }
    for (id, root) in roots {
        if is_missing.contains(&id)
            && let Some(object) = tree.objects.get_mut(&id)
        {
            Arc::make_mut(object).prefab.clone_from(&root.prefab);
        }
    }
    tree.into_list()
}

/// The objects of one instance.
fn instantiate(
    root: &ObjectData,
    instance: &Instance,
    prefab: &PrefabData,
    used: &mut HashSet<ObjectId>,
    registry: &ComponentRegistry,
) -> Vec<Arc<ObjectData>> {
    let mut ids: HashMap<ObjectId, ObjectId> = HashMap::from([(prefab.root(), root.id)]);
    let mut kept = Vec::with_capacity(prefab.objects.len());
    for object in &prefab.objects {
        if object.id != prefab.root() {
            let is_removed = instance.removed.contains(&object.id.0)
                || object
                    .parent
                    .is_none_or(|parent| !ids.contains_key(&parent));
            if is_removed {
                continue;
            }
            let known = instance.objects.get(&object.id.0).copied();
            let id = known.unwrap_or_else(|| derived_id(root.id, object.id, used));
            ids.insert(object.id, id);
        }
        kept.push(object);
    }
    let map = |id| ids.get(&id).copied();
    let parts = kept.into_iter().map(|source| {
        let mut object = ObjectData::clone(source);
        map_references(&mut object, registry, &map);
        if let Some(changes) = instance.changes.get(&source.id.0) {
            changes.apply(&mut object);
        }
        object.id = ids[&source.id];
        if object.id == root.id {
            object.parent = root.parent;
            object.name.clone_from(&root.name);
        } else {
            object.parent = source.parent.and_then(map);
        }
        object.prefab = None;
        object.link = Some(PrefabLink {
            prefab: instance.asset,
            source: source.id,
            root: root.id,
        });
        Arc::new(object)
    });
    parts.collect()
}

/// The objects of each instance in a scene that are still where the prefab has them, by
/// the id of the first one and their ids in the prefab. Others count as ordinary objects.
pub(super) fn find_parts(
    objects: &[Arc<ObjectData>],
    prefabs: &Prefabs,
) -> HashMap<ObjectId, BTreeMap<ObjectId, ObjectId>> {
    let mut found: HashMap<ObjectId, BTreeMap<ObjectId, ObjectId>> = HashMap::new();
    for object in objects {
        let Some(link) = object.link else {
            continue;
        };
        let Some(prefab) = prefabs.get(link.prefab) else {
            continue;
        };
        if link.root == object.id {
            if prefab.root() == link.source {
                found.insert(object.id, BTreeMap::from([(link.source, object.id)]));
            }
        } else if let Some(parts) = found.get_mut(&link.root)
            && let Some(source) = prefab.get(link.source)
            && !parts.contains_key(&source.id)
            && source.parent.and_then(|parent| parts.get(&parent).copied()) == object.parent
        {
            parts.insert(source.id, object.id);
        }
    }
    found
}

/// Replaces the objects of instances with one entry for each instance.
pub(super) fn compress(
    objects: &[Arc<ObjectData>],
    prefabs: &Prefabs,
    registry: &ComponentRegistry,
) -> Vec<Arc<ObjectData>> {
    let is_plain = |o: &Arc<ObjectData>| o.link.is_none() && o.prefab.is_none();
    if objects.iter().all(is_plain) {
        return objects.to_vec();
    }
    let found = find_parts(objects, prefabs);
    let parts: HashSet<ObjectId> = found.values().flat_map(|p| p.values().copied()).collect();
    let by_id: HashMap<ObjectId, &Arc<ObjectData>> =
        objects.iter().map(|object| (object.id, object)).collect();
    let mut counts: HashMap<ObjectId, usize> = HashMap::new();
    let mut result = Vec::new();
    for object in objects {
        let index = object.parent.map(|parent| {
            let count = counts.entry(parent).or_default();
            *count += 1;
            *count - 1
        });
        let index = index.filter(|_| object.parent.is_some_and(|p| parts.contains(&p)));
        if let Some(own_parts) = found.get(&object.id) {
            let Some(link) = object.link else { continue };
            let Some(prefab) = prefabs.get(link.prefab) else {
                continue;
            };
            let instance = record(link.prefab, prefab, own_parts, &by_id, registry);
            result.push(Arc::new(ObjectData {
                id: object.id,
                name: object.name.clone(),
                active: true,
                layer: 0,
                parent: object.parent,
                components: BTreeMap::new(),
                scripts: Vec::new(),
                prefab: Some(Arc::new(instance)),
                index,
                link: None,
            }));
            continue;
        }
        if parts.contains(&object.id) {
            continue;
        }
        if object.link.is_none() && object.prefab.is_none() && index.is_none() {
            result.push(object.clone());
            continue;
        }
        let mut new = ObjectData::clone(object);
        new.link = None;
        new.index = index;
        let hidden = new.prefab.as_mut().map(|missing| {
            let missing = Arc::make_mut(missing);
            std::mem::take(&mut missing.hidden)
        });
        result.push(Arc::new(new));
        result.extend(hidden.unwrap_or_default());
    }
    result
}

fn record(
    asset: AssetId,
    prefab: &PrefabData,
    parts: &BTreeMap<ObjectId, ObjectId>,
    objects: &HashMap<ObjectId, &Arc<ObjectData>>,
    registry: &ComponentRegistry,
) -> Instance {
    let mut instance = Instance {
        asset,
        ..Default::default()
    };
    let map = |id| parts.get(&id).copied();
    for source in &prefab.objects {
        let Some(id) = map(source.id) else {
            // What is below is gone, too.
            if source.parent.and_then(map).is_some() {
                instance.removed.insert(source.id.0);
            }
            continue;
        };
        let is_root = source.id == prefab.root();
        if !is_root {
            instance.objects.insert(source.id.0, id);
        }
        let mut base = ObjectData::clone(source);
        map_references(&mut base, registry, &map);
        let changes = Changes::between(&base, objects[&id], is_root);
        if !changes.is_empty() {
            instance.changes.insert(source.id.0, changes);
        }
    }
    instance
}
