use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use bevy_ecs::{
    component::{Component, Mutable},
    entity::Entity,
    hierarchy::{ChildOf, Children},
    world::World,
};
use bevy_reflect::Reflect;
use engine_assets::AssetId;
use glam::Mat4;
use serde_json::Value;

use crate::{
    ComponentRegistry, GameObject, MAX_LAYER, ObjectData, ObjectId, SceneSnapshot,
    StructureChanges,
    assets::{Assets, RuntimeMaterials, SortingLayers},
    components::{ShadowQuality, Transform},
    object, physics_2d,
    prefabs::{FIRST_DERIVED_ID, MissingPrefab, PrefabLink, Prefabs},
    scripts::{Scripts, replace_references},
    snapshot::{CachedObject, SnapshotCache},
    ui::TextCache,
};

/// Component data that cannot be used, because its plugin is missing or the
/// data is invalid. Kept so that saving the scene does not lose it.
#[derive(Component, Clone, Default)]
struct UnusedComponents(BTreeMap<String, Value>);

/// An object with everything below it, for [`Scene::paste`]. Can also be used in
/// another scene.
#[derive(Clone, Debug)]
pub struct ObjectCopy(SceneSnapshot);

impl ObjectCopy {
    /// The prefabs whose instances are among the objects.
    pub fn prefabs(&self) -> Vec<AssetId> {
        let links = self.0.objects.iter().filter_map(|object| object.link);
        let mut prefabs: Vec<_> = links.map(|link| link.prefab).collect();
        prefabs.dedup();
        prefabs
    }

    pub(crate) fn into_objects(self) -> Vec<Arc<ObjectData>> {
        self.0.objects
    }
}

/// A hierarchy of game objects in a `bevy_ecs` world.
///
/// Systems may change components freely. Objects have to be created, moved and
/// removed through the scene.
pub struct Scene {
    pub(crate) world: World,
    pub(crate) registry: Arc<ComponentRegistry>,
    entities: HashMap<ObjectId, Entity>,
    /// Objects without a parent, in their order.
    roots: Vec<Entity>,
    pub(crate) next_id: u64,
    pub(crate) revision: u64,
    pub(crate) scripts_revision: u64,
    /// The prefabs that objects of the scene come from, as they are in these objects.
    pub(crate) prefabs: Prefabs,
}

impl Scene {
    pub fn new(registry: Arc<ComponentRegistry>) -> Self {
        let mut world = World::new();
        world.init_resource::<Assets>();
        world.init_resource::<SortingLayers>();
        world.init_resource::<RuntimeMaterials>();
        world.init_resource::<ShadowQuality>();
        world.init_resource::<TextCache>();
        Self {
            world,
            registry,
            entities: HashMap::new(),
            roots: Vec::new(),
            next_id: 1,
            revision: 0,
            scripts_revision: 0,
            prefabs: Prefabs::default(),
        }
    }

    pub fn registry(&self) -> &Arc<ComponentRegistry> {
        &self.registry
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// Counts as a change of the scene.
    pub fn world_mut(&mut self) -> &mut World {
        self.revision += 1;
        &mut self.world
    }

    /// Increases whenever the scene may have changed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    // Objects

    /// Creates an object as the last child of `parent`, or as a root.
    pub fn create(&mut self, name: &str, parent: Option<ObjectId>) -> ObjectId {
        let id = ObjectId(self.next_id);
        let entity = self.spawn(id);
        self.attach(entity, parent.and_then(|id| self.entity(id)), None);
        self.set_name(id, name);
        id
    }

    /// Removes an object and everything below it.
    pub fn remove(&mut self, id: ObjectId) {
        if let Some(entity) = self.entity(id) {
            self.revision += 1;
            if self.world.get::<ChildOf>(entity).is_none() {
                self.roots.retain(|root| *root != entity);
            }
            let mut removed = Vec::new();
            self.visit_below(entity, &mut |entity| removed.push(entity));
            for entity in removed {
                if let Some(id) = self.id_of(entity) {
                    self.entities.remove(&id);
                }
                StructureChanges::add(&mut self.world, entity);
            }
            // Also despawns the children.
            self.world.despawn(entity);
        }
    }

    /// Copies an object with everything below it, and places the copy after it.
    pub fn duplicate(&mut self, id: ObjectId) -> Option<ObjectId> {
        let copy = self.copy(id)?;
        let parent = self.parent(id);
        let index = self.siblings(parent).iter().position(|s| *s == id)?;
        let copy = self.paste(&copy, parent)?;
        self.move_to(copy, parent, Some(index + 1));
        Some(copy)
    }

    /// Remembers an object with everything below it.
    pub fn copy(&self, id: ObjectId) -> Option<ObjectCopy> {
        let mut objects = Vec::new();
        self.save_object(self.entity(id)?, &mut objects);
        Some(ObjectCopy(SceneSnapshot {
            objects: objects.into_iter().map(Arc::new).collect(),
            prefabs: self.prefabs.clone(),
        }))
    }

    /// Adds copied objects as the last child of `parent`, or as a root. The transform
    /// relative to the parent stays the same.
    pub fn paste(&mut self, copy: &ObjectCopy, parent: Option<ObjectId>) -> Option<ObjectId> {
        let first = ObjectId(self.next_id);
        // Prefabs may have changed since the objects were copied.
        let copy = self.adopt(&copy.0);
        let new_ids: HashMap<_, _> = (self.next_id..)
            .zip(&copy.objects)
            .map(|(new_id, object)| (object.id, ObjectId(new_id)))
            .collect();
        for (index, object) in copy.objects.iter().enumerate() {
            let mut object = ObjectData::clone(object);
            object.id = *new_ids.get(&object.id)?;
            object.parent = if index == 0 {
                parent
            } else {
                object.parent.and_then(|id| new_ids.get(&id).copied())
            };
            // A part of a prefab without the rest of it is an ordinary object.
            object.link = object.link.and_then(|link| {
                let root = *new_ids.get(&link.root)?;
                Some(PrefabLink { root, ..link })
            });
            for script in &mut object.scripts {
                script
                    .values
                    .values_mut()
                    .for_each(|value| replace_references(value, &new_ids));
            }
            self.load_object(&object);
        }
        for id in new_ids.values() {
            self.replace_component_references(*id, &new_ids);
        }
        self.contains(first).then_some(first)
    }

    /// Makes references to copied objects refer to the copies.
    fn replace_component_references(
        &mut self,
        id: ObjectId,
        new_ids: &HashMap<ObjectId, ObjectId>,
    ) {
        let registry = self.registry.clone();
        let Some(entity) = self.entity(id) else {
            return;
        };
        for info in registry.iter().filter(|info| info.has_references()) {
            info.edit(&mut self.world, entity, &mut |component| {
                object::replace_references(component.as_partial_reflect_mut(), new_ids)
            });
        }
    }

    pub fn entity(&self, id: ObjectId) -> Option<Entity> {
        // A system may have despawned the entity.
        self.entities
            .get(&id)
            .copied()
            .filter(|entity| self.world.get_entity(*entity).is_ok())
    }

    pub fn id_of(&self, entity: Entity) -> Option<ObjectId> {
        self.world.get::<GameObject>(entity).map(|object| object.id)
    }

    pub fn contains(&self, id: ObjectId) -> bool {
        self.entity(id).is_some()
    }

    pub fn object(&self, id: ObjectId) -> Option<&GameObject> {
        self.world.get(self.entity(id)?)
    }

    pub fn set_name(&mut self, id: ObjectId, name: &str) {
        self.edit_component(id, |object: &mut GameObject| {
            name.clone_into(&mut object.name)
        });
    }

    pub fn set_active(&mut self, id: ObjectId, active: bool) {
        let changed = self.edit_component(id, |object: &mut GameObject| {
            std::mem::replace(&mut object.active, active) != active
        });
        if changed == Some(true) {
            self.structure_changed(id);
        }
    }

    /// `layer` is from 0 to [`MAX_LAYER`].
    pub fn set_layer(&mut self, id: ObjectId, layer: u8) {
        self.edit_component(id, |object: &mut GameObject| {
            object.layer = layer.min(MAX_LAYER)
        });
        self.structure_changed(id);
    }

    /// Records the change for systems that need it.
    pub(crate) fn structure_changed(&mut self, id: ObjectId) {
        if let Some(entity) = self.entity(id) {
            StructureChanges::add(&mut self.world, entity);
        }
    }

    // Hierarchy

    pub fn parent(&self, id: ObjectId) -> Option<ObjectId> {
        let parent = self.world.get::<ChildOf>(self.entity(id)?)?.parent();
        self.id_of(parent)
    }

    /// The children of an object, or the roots.
    pub fn siblings(&self, parent: Option<ObjectId>) -> Vec<ObjectId> {
        let entities = match parent {
            Some(id) => match self.entity(id) {
                Some(entity) => self.children(entity),
                None => &[],
            },
            None => &self.roots,
        };
        entities.iter().filter_map(|e| self.id_of(*e)).collect()
    }

    /// Whether `id` is `ancestor` or somewhere below it.
    pub fn is_within(&self, id: ObjectId, ancestor: ObjectId) -> bool {
        let mut current = Some(id);
        while let Some(object) = current {
            if object == ancestor {
                return true;
            }
            current = self.parent(object);
        }
        false
    }

    /// Moves an object to another place in the hierarchy without moving it in the
    /// world. `index` is its new position among its siblings; `None` is the end.
    ///
    /// Returns `false` if the object would become its own descendant.
    pub fn move_to(
        &mut self,
        id: ObjectId,
        parent: Option<ObjectId>,
        index: Option<usize>,
    ) -> bool {
        if parent.is_some_and(|parent| self.is_within(parent, id)) {
            return false;
        }
        let Some(entity) = self.entity(id) else {
            return false;
        };
        let same_parent = self.parent(id) == parent;
        // Removing the object first moves the siblings after it.
        let index = index.map(|index| {
            let old = self.siblings(parent).iter().position(|s| *s == id);
            match old {
                Some(old) if old < index => index - 1,
                _ => index,
            }
        });
        let matrix = self.world_matrix(id);
        self.world.entity_mut(entity).remove::<ChildOf>();
        self.roots.retain(|root| *root != entity);
        self.attach(entity, parent.and_then(|id| self.entity(id)), index);
        if !same_parent {
            self.set_world_matrix(id, matrix);
        }
        true
    }

    // Transforms

    pub fn world_matrix(&self, id: ObjectId) -> Mat4 {
        self.entity(id).map_or(Mat4::IDENTITY, |entity| {
            Transform::world_matrix(&self.world, entity)
        })
    }

    pub fn set_world_matrix(&mut self, id: ObjectId, matrix: Mat4) {
        let parent = self
            .parent(id)
            .map_or(Mat4::IDENTITY, |parent| self.world_matrix(parent));
        // A parent with a scale of zero cannot be reversed.
        if parent.determinant().abs() < 1e-12 {
            return;
        }
        let local = Transform::from_matrix(parent.inverse() * matrix);
        self.edit_component(id, |transform: &mut Transform| *transform = local);
    }

    /// Whether the object and all its parents are active.
    pub fn is_active_in_hierarchy(&self, id: ObjectId) -> bool {
        self.entity(id)
            .is_some_and(|entity| object::is_active(&self.world, entity))
    }

    /// The object itself and everything below it, parents first. All objects for
    /// `None`.
    pub fn descendants(&self, id: Option<ObjectId>) -> Vec<ObjectId> {
        let mut result = Vec::new();
        let mut add = |entity| result.extend(self.id_of(entity));
        match id {
            Some(id) => {
                if let Some(entity) = self.entity(id) {
                    self.visit_below(entity, &mut add);
                }
            }
            None => {
                for root in &self.roots {
                    self.visit_below(*root, &mut add);
                }
            }
        }
        result
    }

    /// Calls `visit` for all objects in the order of the hierarchy, with the number of
    /// objects above them and whether they have children. It returns whether to visit
    /// these too.
    pub fn visit_hierarchy(&self, mut visit: impl FnMut(&GameObject, usize, bool) -> bool) {
        let mut open: Vec<_> = self.roots.iter().rev().map(|root| (*root, 0)).collect();
        while let Some((entity, depth)) = open.pop() {
            let Some(object) = self.world.get::<GameObject>(entity) else {
                continue;
            };
            let children = self.children(entity);
            if visit(object, depth, !children.is_empty()) {
                open.extend(children.iter().rev().map(|child| (*child, depth + 1)));
            }
        }
    }

    /// Visits the entity itself first.
    fn visit_below(&self, entity: Entity, visit: &mut impl FnMut(Entity)) {
        visit(entity);
        for child in self.children(entity) {
            self.visit_below(*child, visit);
        }
    }

    /// Calls `visit` with the world matrix of every active object, in the order of
    /// the hierarchy.
    pub fn visit_active(&self, mut visit: impl FnMut(Entity, Mat4)) {
        for root in &self.roots {
            self.visit_from(*root, Mat4::IDENTITY, &mut visit);
        }
    }

    fn visit_from(&self, entity: Entity, parent: Mat4, visit: &mut impl FnMut(Entity, Mat4)) {
        if self
            .world
            .get::<GameObject>(entity)
            .is_none_or(|object| !object.active)
        {
            return;
        }
        let matrix = parent * self.local_matrix(entity);
        visit(entity, matrix);
        for child in self.children(entity) {
            self.visit_from(*child, matrix, visit);
        }
    }

    // Components

    pub fn component<T: Component>(&self, id: ObjectId) -> Option<&T> {
        self.world.get(self.entity(id)?)
    }

    /// Returns `None` if the object does not have the component.
    pub fn edit_component<T: Component<Mutability = Mutable>, R>(
        &mut self,
        id: ObjectId,
        edit: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let entity = self.entity(id)?;
        let mut component = self.world.get_mut::<T>(entity)?;
        self.revision += 1;
        Some(edit(&mut component))
    }

    /// Ids of the registered components of an object, in registration order.
    pub fn components(&self, id: ObjectId) -> Vec<&'static str> {
        let Some(entity) = self.entity(id) else {
            return Vec::new();
        };
        self.registry
            .iter()
            .filter(|info| info.get(&self.world, entity).is_some())
            .map(|info| info.id())
            .collect()
    }

    pub fn has_component(&self, id: ObjectId, component: &str) -> bool {
        match (self.entity(id), self.registry.get(component)) {
            (Some(entity), Some(info)) => info.get(&self.world, entity).is_some(),
            _ => false,
        }
    }

    /// Ids of components that were loaded but cannot be used.
    pub fn unused_components(&self, id: ObjectId) -> Vec<String> {
        self.component::<UnusedComponents>(id)
            .map(|unused| unused.0.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Adds a component with its default values, and the components it requires.
    pub fn add_component(&mut self, id: ObjectId, component: &str) {
        let registry = self.registry.clone();
        if let (Some(entity), Some(info)) = (self.entity(id), registry.get(component)) {
            info.insert_default(self.world_mut(), entity);
            physics_2d::fit_to_sprite(self, id, component);
            StructureChanges::add(&mut self.world, entity);
            for required in info.requires() {
                if !self.has_component(id, required) {
                    self.add_component(id, required);
                }
            }
        }
    }

    pub fn remove_component(&mut self, id: ObjectId, component: &str) {
        let registry = self.registry.clone();
        let Some(entity) = self.entity(id) else {
            return;
        };
        if let Some(info) = registry.get(component) {
            info.remove(self.world_mut(), entity);
            StructureChanges::add(&mut self.world, entity);
        } else {
            self.edit_component(id, |unused: &mut UnusedComponents| {
                unused.0.remove(component);
            });
        }
    }

    /// A component of a type that is only known by its id.
    pub fn reflected(&self, id: ObjectId, component: &str) -> Option<&dyn Reflect> {
        self.registry
            .get(component)?
            .get(&self.world, self.entity(id)?)
    }

    /// Changes a component of a type that is only known by its id. `edit` returns
    /// whether it changed anything.
    pub fn edit_reflected(
        &mut self,
        id: ObjectId,
        component: &str,
        mut edit: impl FnMut(&mut dyn Reflect) -> bool,
    ) {
        let registry = self.registry.clone();
        if let (Some(entity), Some(info)) = (self.entity(id), registry.get(component))
            && info.edit(&mut self.world, entity, &mut edit)
        {
            self.revision += 1;
        }
    }

    // Access by number, for other languages. Components are numbered as in the
    // registry, fields and functions as in `ComponentInfo`. The result is `false` if
    // something does not exist or the bytes do not fit.

    /// Appends the value to `result`.
    pub fn read_field(
        &self,
        id: ObjectId,
        component: usize,
        field: usize,
        result: &mut Vec<u8>,
    ) -> bool {
        let mut read = || {
            let info = self.registry.at(component)?;
            let value = info.get(&self.world, self.entity(id)?)?;
            info.fields()
                .get(field)?
                .read(value.as_partial_reflect(), result)
        };
        read().is_some()
    }

    pub fn write_field(
        &mut self,
        id: ObjectId,
        component: usize,
        field: usize,
        bytes: &[u8],
    ) -> bool {
        let registry = self.registry.clone();
        let mut written = false;
        if let (Some(info), Some(entity)) = (registry.at(component), self.entity(id))
            && let Some(field) = info.fields().get(field)
        {
            info.edit(&mut self.world, entity, &mut |component| {
                let component = component.as_partial_reflect_mut();
                written = field.write(component, bytes).is_some();
                written
            });
        }
        if written {
            self.revision += 1;
        }
        written
    }

    /// Appends the returned value to `result`.
    pub fn call_function(
        &mut self,
        id: ObjectId,
        component: usize,
        function: usize,
        arguments: &[u8],
        result: &mut Vec<u8>,
    ) -> bool {
        let registry = self.registry.clone();
        let mut call = || {
            let info = registry.at(component)?;
            let function = info.functions().get(function)?;
            let entity = self.entity(id)?;
            info.get(&self.world, entity)?;
            self.revision += 1;
            function.call(&mut self.world, entity, arguments, result)
        };
        call().is_some()
    }

    // Storage

    pub fn snapshot(&self) -> SceneSnapshot {
        let mut objects = Vec::new();
        for root in &self.roots {
            self.save_object(*root, &mut objects);
        }
        SceneSnapshot {
            objects: objects.into_iter().map(Arc::new).collect(),
            prefabs: self.prefabs.clone(),
        }
    }

    /// Like [`snapshot`](Self::snapshot), but converts only objects that have changed
    /// since the last call with this cache. The rest is taken from there.
    pub fn snapshot_changes(&mut self, cache: &mut SnapshotCache) -> SceneSnapshot {
        let now = self.world.change_tick();
        let mut entities = Vec::with_capacity(self.entities.len());
        for root in &self.roots {
            self.visit_below(*root, &mut |entity| entities.push(entity));
        }
        let mut old = std::mem::take(&mut cache.0);
        let mut objects = Vec::with_capacity(entities.len());
        for entity in entities {
            let Ok(entity_ref) = self.world.get_entity(entity) else {
                continue;
            };
            let archetype = entity_ref.archetype();
            let cached = old.remove(&entity).filter(|cached| {
                cached.archetype == archetype.id()
                    && !archetype.components().iter().any(|component| {
                        entity_ref
                            .get_change_ticks_by_id(*component)
                            .is_some_and(|ticks| ticks.is_changed(cached.time, now))
                    })
            });
            let data = match cached {
                Some(cached) => cached.data,
                None => match self.object_data(entity) {
                    Some(data) => Arc::new(data),
                    None => continue,
                },
            };
            objects.push(data.clone());
            let time = now;
            let archetype = archetype.id();
            cache.0.insert(
                entity,
                CachedObject {
                    data,
                    time,
                    archetype,
                },
            );
        }
        // Changes from now on are newer than the snapshot.
        self.world.increment_change_tick();
        SceneSnapshot {
            objects,
            prefabs: self.prefabs.clone(),
        }
    }

    /// Replaces all objects. Their ids are those of the snapshot.
    pub fn restore(&mut self, snapshot: &SceneSnapshot) {
        let snapshot = self.adopt(snapshot).into_owned();
        self.clear();
        for object in &snapshot.objects {
            self.load_object(object);
        }
    }

    /// Like [`restore`](Self::restore), if the scene is still like `current`. Leaves
    /// objects alone that are the same in both snapshots, unless objects were created,
    /// removed or moved in the hierarchy.
    pub fn restore_changes(&mut self, current: &SceneSnapshot, target: &SceneSnapshot) {
        let target = self.adopt(target);
        let place = |object: &Arc<ObjectData>| (object.id, object.parent);
        let has_same_places = current
            .objects
            .iter()
            .map(place)
            .eq(target.objects.iter().map(place));
        if !has_same_places {
            self.restore(&target);
            return;
        }
        for (old, new) in current.objects.iter().zip(&target.objects) {
            if !Arc::ptr_eq(old, new)
                && old != new
                && let Some(entity) = self.entity(new.id)
            {
                self.revision += 1;
                self.load_contents(entity, new);
            }
        }
    }

    pub fn clear(&mut self) {
        self.revision += 1;
        for root in std::mem::take(&mut self.roots) {
            StructureChanges::add(&mut self.world, root);
            self.world.despawn(root);
        }
        self.entities.clear();
        self.next_id = 1;
    }

    fn save_object(&self, entity: Entity, objects: &mut Vec<ObjectData>) {
        objects.extend(self.object_data(entity));
        for child in self.children(entity) {
            self.save_object(*child, objects);
        }
    }

    fn object_data(&self, entity: Entity) -> Option<ObjectData> {
        let object = self.world.get::<GameObject>(entity)?;
        let mut components = self
            .world
            .get::<UnusedComponents>(entity)
            .cloned()
            .unwrap_or_default()
            .0;
        for info in self.registry.iter() {
            let Some(component) = info.get(&self.world, entity) else {
                continue;
            };
            match self.registry.save(component.as_partial_reflect()) {
                Ok(value) => {
                    components.insert(info.id().to_owned(), value);
                }
                Err(error) => log::error!("could not save component `{}`: {error}", info.id()),
            }
        }
        Some(ObjectData {
            id: object.id,
            name: object.name.clone(),
            active: object.active,
            layer: object.layer,
            parent: self.parent(object.id),
            components,
            scripts: self.scripts(object.id).to_vec(),
            prefab: self
                .world
                .get::<MissingPrefab>(entity)
                .map(|missing| missing.0.clone()),
            index: None,
            link: self.world.get::<PrefabLink>(entity).copied(),
        })
    }

    pub(crate) fn load_object(&mut self, object: &ObjectData) {
        // Files edited by hand may use an id twice.
        let id = if self.contains(object.id) {
            log::warn!("`{}` has the id of another object; changed it", object.name);
            ObjectId(self.next_id)
        } else {
            object.id
        };
        let entity = self.spawn(id);
        self.load_contents(entity, object);
        self.attach(entity, object.parent.and_then(|id| self.entity(id)), None);
    }

    /// Replaces everything on an object.
    fn load_contents(&mut self, entity: Entity, object: &ObjectData) {
        if let Some(mut game_object) = self.world.get_mut::<GameObject>(entity) {
            game_object.name.clone_from(&object.name);
            game_object.active = object.active;
            game_object.layer = object.layer.min(MAX_LAYER);
        }
        let registry = self.registry.clone();
        for info in registry.iter() {
            if !object.components.contains_key(info.id()) && info.get(&self.world, entity).is_some()
            {
                info.remove(&mut self.world, entity);
            }
        }
        let mut unused = BTreeMap::new();
        for (component, value) in &object.components {
            let result = match registry.get(component) {
                Some(info) => registry.load(info, &mut self.world, entity, value),
                None => Err("no plugin defines it".to_owned()),
            };
            if let Err(error) = result {
                log::warn!(
                    "component `{component}` of `{}` is not used: {error}",
                    object.name
                );
                unused.insert(component.clone(), value.clone());
            }
        }
        let mut entity_mut = self.world.entity_mut(entity);
        if unused.is_empty() {
            entity_mut.remove::<UnusedComponents>();
        } else {
            entity_mut.insert(UnusedComponents(unused));
        }
        match object.link {
            Some(link) => entity_mut.insert(link),
            None => entity_mut.remove::<PrefabLink>(),
        };
        match &object.prefab {
            Some(missing) => entity_mut.insert(MissingPrefab(missing.clone())),
            None => entity_mut.remove::<MissingPrefab>(),
        };
        let had_scripts = entity_mut.contains::<Scripts>();
        if object.scripts.is_empty() {
            entity_mut.remove::<Scripts>();
        } else {
            entity_mut.insert(Scripts(object.scripts.clone()));
        }
        if had_scripts || !object.scripts.is_empty() {
            self.scripts_revision += 1;
        }
        // Every object needs one, also if the file does not say so.
        if self.world.get::<Transform>(entity).is_none() {
            self.world.entity_mut(entity).insert(Transform::default());
        }
        StructureChanges::add(&mut self.world, entity);
    }

    /// Creates an active object without a name.
    fn spawn(&mut self, id: ObjectId) -> Entity {
        self.revision += 1;
        // Those above are not given in order.
        if id.0 < FIRST_DERIVED_ID {
            self.next_id = self.next_id.max(id.0 + 1);
        }
        let object = GameObject {
            id,
            name: String::new(),
            active: true,
            layer: 0,
        };
        let entity = self.world.spawn((object, Transform::default())).id();
        self.entities.insert(id, entity);
        entity
    }

    /// Adds an entity without a parent below `parent` or to the roots.
    fn attach(&mut self, entity: Entity, parent: Option<Entity>, index: Option<usize>) {
        self.revision += 1;
        match parent {
            Some(parent) => {
                let count = self.children(parent).len();
                let index = index.unwrap_or(count).min(count);
                self.world
                    .entity_mut(parent)
                    .insert_children(index, &[entity]);
            }
            None => {
                let index = index.unwrap_or(self.roots.len()).min(self.roots.len());
                self.roots.insert(index, entity);
            }
        }
        StructureChanges::add(&mut self.world, entity);
    }

    pub(crate) fn children(&self, entity: Entity) -> &[Entity] {
        self.world
            .get::<Children>(entity)
            .map_or(&[], |children| children)
    }

    fn local_matrix(&self, entity: Entity) -> Mat4 {
        self.world
            .get::<Transform>(entity)
            .map_or(Mat4::IDENTITY, Transform::matrix)
    }
}

#[cfg(test)]
mod tests {
    use bevy_reflect::{Reflect, std_traits::ReflectDefault};
    use glam::{Vec2, Vec3, vec3};
    use serde_json::json;

    use super::*;
    use crate::{
        components::{Camera, Color, MeshRenderer},
        mesh::PrimitiveMesh,
        picking::{Ray, pick},
        render,
        templates::{ObjectTemplate, default_scene},
    };

    #[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
    #[reflect(Default)]
    struct Health {
        points: f32,
        tags: Vec<String>,
    }

    fn registry(with_health: bool) -> Arc<ComponentRegistry> {
        let mut registry = ComponentRegistry::with_engine_components();
        if with_health {
            assert!(
                registry
                    .register::<Health>("test.health", "Health")
                    .is_some()
            );
            assert!(
                registry
                    .register::<Health>("test.health", "Health")
                    .is_none()
            );
        }
        Arc::new(registry)
    }

    fn names(scene: &Scene, parent: Option<ObjectId>) -> Vec<String> {
        scene
            .siblings(parent)
            .into_iter()
            .map(|id| scene.object(id).unwrap().name.clone())
            .collect()
    }

    #[test]
    fn hierarchy_keeps_order_and_world_position() {
        let mut scene = Scene::new(registry(false));
        let [a, b, c] = ["a", "b", "c"].map(|name| scene.create(name, None));
        scene.edit_component(a, |t: &mut Transform| {
            t.position = vec3(1.0, 2.0, 3.0);
            t.rotation = vec3(0.0, 90.0, 0.0);
        });
        scene.edit_component(b, |t: &mut Transform| t.position = vec3(5.0, 0.0, 0.0));

        assert!(scene.move_to(b, Some(a), None));
        assert_eq!(names(&scene, None), ["a", "c"]);
        assert_eq!(names(&scene, Some(a)), ["b"]);
        let position = scene.world_matrix(b).transform_point3(Vec3::ZERO);
        assert!(position.abs_diff_eq(vec3(5.0, 0.0, 0.0), 1e-3));

        // An object cannot be moved into itself.
        assert!(!scene.move_to(a, Some(b), None));
        assert!(!scene.move_to(a, Some(a), None));

        // The index counts the siblings before the move.
        assert!(scene.move_to(a, None, Some(2)));
        assert_eq!(names(&scene, None), ["c", "a"]);
        assert!(scene.move_to(a, None, Some(0)));
        assert_eq!(names(&scene, None), ["a", "c"]);

        scene.remove(a);
        assert_eq!(names(&scene, None), ["c"]);
        assert!(!scene.contains(b));
        assert!(scene.contains(c));
    }

    #[test]
    fn copies_can_be_pasted_anywhere() {
        let mut scene = Scene::new(registry(true));
        let object = scene.create("object", None);
        let child = scene.create("child", Some(object));
        scene.edit_component(child, |t: &mut Transform| t.position.x = 3.0);
        scene.add_script(child, "Follow");
        scene.edit_script(child, "Follow", |script| {
            script
                .values
                .insert("target".to_owned(), crate::object_reference(object));
        });
        let copy = scene.copy(object).unwrap();
        // The original is not needed any more.
        scene.remove(object);
        let parent = scene.create("parent", None);
        let pasted = [Some(parent), Some(parent), None].map(|p| scene.paste(&copy, p).unwrap());
        assert_eq!(names(&scene, Some(parent)), ["object", "object"]);
        assert_eq!(names(&scene, None), ["parent", "object"]);
        for id in pasted {
            let child = scene.siblings(Some(id))[0];
            let target = &scene.scripts(child)[0].values["target"];
            assert_eq!(crate::referenced_object(target), Some(id));
            let position = scene.component::<Transform>(child).unwrap().position;
            assert_eq!(position.x, 3.0);
        }

        let mut other = Scene::new(registry(true));
        assert!(other.paste(&copy, None).is_some());
        assert_eq!(other.descendants(None).len(), 2);
    }

    #[test]
    fn duplicate_copies_children_and_components() {
        let mut scene = Scene::new(registry(true));
        let a = scene.create("a", None);
        scene.create("b", None);
        let child = scene.create("child", Some(a));
        scene.add_component(child, "test.health");
        scene.edit_component(child, |health: &mut Health| health.points = 7.0);

        let copy = scene.duplicate(a).unwrap();
        assert_eq!(names(&scene, None), ["a", "a", "b"]);
        assert_eq!(scene.siblings(None)[1], copy);
        let copied_child = scene.siblings(Some(copy))[0];
        assert_ne!(copied_child, child);
        assert_eq!(scene.component::<Health>(copied_child).unwrap().points, 7.0);
    }

    #[test]
    fn snapshot_restores_everything() {
        let mut scene = Scene::new(registry(true));
        default_scene(&mut scene);
        let cube = ObjectTemplate::Mesh(PrimitiveMesh::Sphere).create(&mut scene, None);
        let child = scene.create("child", Some(cube));
        scene.add_component(child, "test.health");
        scene.edit_component(child, |health: &mut Health| {
            health.points = 0.1;
            health.tags = vec!["x".to_owned()];
        });
        scene.set_active(child, false);
        let snapshot = scene.snapshot();

        let text = serde_json::to_string(&scene.to_file()).unwrap();
        assert!(
            text.contains("\"points\":0.1,") || text.contains("\"points\":0.1}"),
            "{text}"
        );
        let loaded: crate::SceneFile = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded, scene.to_file());

        let mut other = Scene::new(registry(true));
        other.load(&loaded);
        assert_eq!(other.snapshot(), snapshot);
        assert!(!other.object(child).unwrap().active);
        assert_eq!(other.component::<Health>(child).unwrap().tags, ["x"]);
        // New objects do not reuse ids.
        let new = other.create("new", None);
        assert!(!scene.contains(new));
    }

    #[test]
    fn snapshots_share_objects_that_have_not_changed() {
        let mut scene = Scene::new(registry(true));
        let ids = ["a", "b", "c"].map(|name| scene.create(name, None));
        let child = scene.create("child", Some(ids[2]));
        let mut cache = SnapshotCache::default();
        let first = scene.snapshot_changes(&mut cache);
        assert_eq!(first, scene.snapshot());

        scene.edit_component(ids[1], |t: &mut Transform| t.position.x = 5.0);
        scene.add_component(ids[2], "test.health");
        let second = scene.snapshot_changes(&mut cache);
        assert_eq!(second, scene.snapshot());
        let shared: Vec<_> = (0..4)
            .map(|i| Arc::ptr_eq(&first.objects[i], &second.objects[i]))
            .collect();
        assert_eq!(shared, [true, false, false, true]);

        // Only the values are different, so entities stay.
        let entity = scene.entity(ids[2]);
        scene.restore_changes(&second, &first);
        assert_eq!(scene.snapshot(), first);
        assert_eq!(scene.entity(ids[2]), entity);
        assert_eq!(scene.snapshot_changes(&mut cache), first);

        for change in 0..3 {
            let before = scene.snapshot_changes(&mut cache);
            match change {
                0 => scene.set_name(child, "renamed"),
                1 => assert!(scene.move_to(child, None, Some(1))),
                _ => scene.remove(ids[0]),
            }
            let after = scene.snapshot_changes(&mut cache);
            assert_eq!(after, scene.snapshot());
            assert_ne!(after, before);
            scene.restore_changes(&after, &before);
            assert_eq!(scene.snapshot(), before);
        }
    }

    #[test]
    fn unknown_components_survive_and_missing_fields_get_defaults() {
        let mut scene = Scene::new(registry(true));
        let object = scene.create("object", None);
        scene.add_component(object, "test.health");
        let mut snapshot = scene.snapshot();

        let mut without_plugin = Scene::new(registry(false));
        without_plugin.restore(&snapshot);
        assert_eq!(without_plugin.unused_components(object), ["test.health"]);
        assert_eq!(without_plugin.snapshot(), snapshot);

        let components = &mut Arc::make_mut(&mut snapshot.objects[0]).components;
        components.insert("engine.camera".to_owned(), json!({ "priority": 3 }));
        components.insert("test.health".to_owned(), json!({ "points": "many" }));
        scene.restore(&snapshot);
        let camera = scene.component::<Camera>(object).unwrap();
        assert_eq!(camera.priority, 3);
        assert_eq!(camera.field_of_view, Camera::default().field_of_view);
        assert_eq!(scene.unused_components(object), ["test.health"]);
        assert_eq!(
            scene.snapshot(),
            snapshot_with_full_camera(&snapshot, &scene)
        );
    }

    /// Saving writes all fields of the camera, not only the one that was given.
    fn snapshot_with_full_camera(snapshot: &SceneSnapshot, scene: &Scene) -> SceneSnapshot {
        let mut snapshot = snapshot.clone();
        let camera = scene.snapshot().objects[0].components["engine.camera"].clone();
        Arc::make_mut(&mut snapshot.objects[0])
            .components
            .insert("engine.camera".to_owned(), camera);
        snapshot
    }

    #[test]
    fn game_view_sees_the_object_in_front_of_the_camera() {
        let mut scene = Scene::new(registry(false));
        assert!(render::game_view(&scene, Vec2::ONE).is_none());
        default_scene(&mut scene);
        let cube = ObjectTemplate::Mesh(PrimitiveMesh::Cube).create(&mut scene, None);
        scene.edit_component(cube, |t: &mut Transform| t.position = vec3(2.0, 1.0, 0.0));
        scene.edit_component(cube, |r: &mut MeshRenderer| {
            r.color = Color::new(1.0, 0.0, 0.0)
        });

        let view = render::game_view(&scene, Vec2::ONE).unwrap();
        assert_eq!(view.contents.instances.len(), 1);
        let point = (view.projection * view.view).project_point3(vec3(2.0, 1.0, 0.0));
        // X points right in the picture, as in Unity.
        assert!(point.x > 0.1 && point.y.abs() < 1e-4, "{point}");
        assert!((0.0..1.0).contains(&point.z));

        let position = glam::vec2(point.x * 0.5 + 0.5, 0.5 - point.y * 0.5);
        let ray = Ray::through_view(view.view, view.projection, position);
        assert_eq!(pick(&scene, ray, Vec2::ONE), Some(cube));
        scene.set_active(cube, false);
        assert_eq!(pick(&scene, ray, Vec2::ONE), None);
    }
}
