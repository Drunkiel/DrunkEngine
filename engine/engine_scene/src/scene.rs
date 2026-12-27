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
use glam::Mat4;
use serde_json::Value;

use crate::{
    ComponentRegistry, GameObject, ObjectData, ObjectId, SceneSnapshot,
    components::Transform,
    scripts::{Scripts, replace_references},
};

/// Component data that cannot be used, because its plugin is missing or the
/// data is invalid. Kept so that saving the scene does not lose it.
#[derive(Component, Clone, Default)]
struct UnusedComponents(BTreeMap<String, Value>);

/// A hierarchy of game objects in a `bevy_ecs` world.
///
/// Systems may change components freely. Objects have to be created, moved and
/// removed through the scene.
pub struct Scene {
    world: World,
    registry: Arc<ComponentRegistry>,
    entities: HashMap<ObjectId, Entity>,
    /// Objects without a parent, in their order.
    roots: Vec<Entity>,
    next_id: u64,
    revision: u64,
    pub(crate) scripts_revision: u64,
}

impl Scene {
    pub fn new(registry: Arc<ComponentRegistry>) -> Self {
        Self {
            world: World::new(),
            registry,
            entities: HashMap::new(),
            roots: Vec::new(),
            next_id: 1,
            revision: 0,
            scripts_revision: 0,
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
        let entity = self.spawn(id, name.to_owned(), true);
        self.attach(entity, parent.and_then(|id| self.entity(id)), None);
        id
    }

    /// Removes an object and everything below it.
    pub fn remove(&mut self, id: ObjectId) {
        if let Some(entity) = self.entity(id) {
            self.revision += 1;
            self.roots.retain(|root| *root != entity);
            // Also despawns the children.
            self.world.despawn(entity);
            let world = &self.world;
            self.entities
                .retain(|_, entity| world.get_entity(*entity).is_ok());
        }
    }

    /// Copies an object with everything below it, and places the copy after it.
    pub fn duplicate(&mut self, id: ObjectId) -> Option<ObjectId> {
        let entity = self.entity(id)?;
        let mut objects = Vec::new();
        self.save_object(entity, &mut objects);

        let mut new_ids = HashMap::new();
        for object in &mut objects {
            let new_id = ObjectId(self.next_id + new_ids.len() as u64);
            new_ids.insert(object.id, new_id);
            object.id = new_id;
            if let Some(parent) = object.parent
                && let Some(new_parent) = new_ids.get(&parent)
            {
                object.parent = Some(*new_parent);
            }
        }
        let copy = *new_ids.get(&id)?;
        for object in &mut objects {
            for script in &mut object.scripts {
                script
                    .values
                    .values_mut()
                    .for_each(|value| replace_references(value, &new_ids));
            }
        }
        for object in &objects {
            self.load_object(object);
        }
        let parent = self.parent(id);
        let index = self.siblings(parent).iter().position(|s| *s == id)?;
        self.move_to(copy, parent, Some(index + 1));
        Some(copy)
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
        self.edit_component(id, |object: &mut GameObject| object.active = active);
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
        let mut matrix = Mat4::IDENTITY;
        let mut current = self.entity(id);
        while let Some(entity) = current {
            matrix = self.local_matrix(entity) * matrix;
            current = self.world.get::<ChildOf>(entity).map(ChildOf::parent);
        }
        matrix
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
        let mut current = Some(id);
        while let Some(id) = current {
            if !self.object(id).is_some_and(|object| object.active) {
                return false;
            }
            current = self.parent(id);
        }
        true
    }

    /// The object itself and everything below it, parents first. All objects for
    /// `None`.
    pub fn descendants(&self, id: Option<ObjectId>) -> Vec<ObjectId> {
        let mut result: Vec<_> = id.into_iter().filter(|id| self.contains(*id)).collect();
        if id.is_some() && result.is_empty() {
            return result;
        }
        for child in self.siblings(id) {
            result.extend(self.descendants(Some(child)));
        }
        result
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

    /// Adds a component with its default values.
    pub fn add_component(&mut self, id: ObjectId, component: &str) {
        let registry = self.registry.clone();
        if let (Some(entity), Some(info)) = (self.entity(id), registry.get(component)) {
            info.insert_default(self.world_mut(), entity);
        }
    }

    pub fn remove_component(&mut self, id: ObjectId, component: &str) {
        let registry = self.registry.clone();
        let Some(entity) = self.entity(id) else {
            return;
        };
        if let Some(info) = registry.get(component) {
            info.remove(self.world_mut(), entity);
        } else {
            self.edit_component(id, |unused: &mut UnusedComponents| {
                unused.0.remove(component);
            });
        }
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
            let function = registry.at(component)?.functions().get(function)?;
            let entity = self.entity(id)?;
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
        SceneSnapshot::new(objects)
    }

    /// Replaces all objects. Their ids are those of the snapshot.
    pub fn restore(&mut self, snapshot: &SceneSnapshot) {
        self.clear();
        for object in &snapshot.objects {
            self.load_object(object);
        }
    }

    pub fn clear(&mut self) {
        self.revision += 1;
        for root in std::mem::take(&mut self.roots) {
            self.world.despawn(root);
        }
        self.entities.clear();
        self.next_id = 1;
    }

    fn save_object(&self, entity: Entity, objects: &mut Vec<ObjectData>) {
        let Some(object) = self.world.get::<GameObject>(entity) else {
            return;
        };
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
        objects.push(ObjectData {
            id: object.id,
            name: object.name.clone(),
            active: object.active,
            parent: self.parent(object.id),
            components,
            scripts: self.scripts(object.id).to_vec(),
        });
        for child in self.children(entity) {
            self.save_object(*child, objects);
        }
    }

    fn load_object(&mut self, object: &ObjectData) {
        // Files edited by hand may use an id twice.
        let id = if self.contains(object.id) {
            log::warn!("`{}` has the id of another object; changed it", object.name);
            ObjectId(self.next_id)
        } else {
            object.id
        };
        let entity = self.spawn(id, object.name.clone(), object.active);
        let registry = self.registry.clone();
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
        if !unused.is_empty() {
            self.world
                .entity_mut(entity)
                .insert(UnusedComponents(unused));
        }
        if !object.scripts.is_empty() {
            self.scripts_revision += 1;
            self.world
                .entity_mut(entity)
                .insert(Scripts(object.scripts.clone()));
        }
        self.attach(entity, object.parent.and_then(|id| self.entity(id)), None);
    }

    fn spawn(&mut self, id: ObjectId, name: String, active: bool) -> Entity {
        self.revision += 1;
        self.next_id = self.next_id.max(id.0.saturating_add(1));
        let object = GameObject { id, name, active };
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
    }

    fn children(&self, entity: Entity) -> &[Entity] {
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
    use glam::{Vec3, vec3};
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

        let text = serde_json::to_string(&snapshot).unwrap();
        assert!(
            text.contains("\"points\":0.1,") || text.contains("\"points\":0.1}"),
            "{text}"
        );
        let loaded: SceneSnapshot = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded, snapshot);

        let mut other = Scene::new(registry(true));
        other.restore(&loaded);
        assert_eq!(other.snapshot(), snapshot);
        assert!(!other.object(child).unwrap().active);
        assert_eq!(other.component::<Health>(child).unwrap().tags, ["x"]);
        // New objects do not reuse ids.
        let new = other.create("new", None);
        assert!(!scene.contains(new));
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

        let components = &mut snapshot.objects[0].components;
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
        snapshot.objects[0]
            .components
            .insert("engine.camera".to_owned(), camera);
        snapshot
    }

    #[test]
    fn game_view_sees_the_object_in_front_of_the_camera() {
        let mut scene = Scene::new(registry(false));
        assert!(render::game_view(&scene, 1.0).is_none());
        default_scene(&mut scene);
        let cube = ObjectTemplate::Mesh(PrimitiveMesh::Cube).create(&mut scene, None);
        scene.edit_component(cube, |t: &mut Transform| t.position = vec3(2.0, 1.0, 0.0));
        scene.edit_component(cube, |r: &mut MeshRenderer| {
            r.color = Color::new(1.0, 0.0, 0.0)
        });

        let view = render::game_view(&scene, 1.0).unwrap();
        assert_eq!(view.meshes.len(), 1);
        let point = (view.projection * view.view).project_point3(vec3(2.0, 1.0, 0.0));
        // X points right in the picture, as in Unity.
        assert!(point.x > 0.1 && point.y.abs() < 1e-4, "{point}");
        assert!((0.0..1.0).contains(&point.z));

        let position = glam::vec2(point.x * 0.5 + 0.5, 0.5 - point.y * 0.5);
        let ray = Ray::through_view(view.view, view.projection, position);
        assert_eq!(pick(&scene, ray), Some(cube));
        scene.set_active(cube, false);
        assert_eq!(pick(&scene, ray), None);
    }
}
