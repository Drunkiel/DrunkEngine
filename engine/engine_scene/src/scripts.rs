use std::collections::HashMap;

use bevy_ecs::{component::Component, entity::Entity, world::World};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{ObjectId, Scene, StructureChanges};

/// The key of the object that stands for a reference to a game object.
const REFERENCE: &str = "object";

/// A script on a game object. The scene only stores it; `engine_scripting` runs it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptData {
    /// Full name of the class.
    pub class: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// Fields that differ from their value in the code.
    #[serde(default)]
    pub values: Map<String, Value>,
}

fn enabled_by_default() -> bool {
    true
}

/// The scripts of an object, in the order they were added.
#[derive(Component, Clone, Default)]
pub(crate) struct Scripts(pub Vec<ScriptData>);

/// For systems, which have no [`Scene`].
pub fn scripts_of(world: &World, entity: Entity) -> &[ScriptData] {
    world
        .get::<Scripts>(entity)
        .map_or(&[], |scripts| &scripts.0)
}

/// The value of a field that refers to an object or one of its components.
pub fn object_reference(id: ObjectId) -> Value {
    json!({ REFERENCE: id })
}

/// The object that a value refers to.
pub fn referenced_object(value: &Value) -> Option<ObjectId> {
    let object = value.as_object().filter(|object| object.len() == 1)?;
    object.get(REFERENCE)?.as_u64().map(ObjectId)
}

/// Makes references to copied objects refer to the copies.
pub(crate) fn replace_references(value: &mut Value, new_ids: &HashMap<ObjectId, ObjectId>) {
    map_references(value, &|id| Some(new_ids.get(&id).copied().unwrap_or(id)));
}

/// Replaces the object that a value refers to. `None` stands for no object.
pub(crate) fn map_references(value: &mut Value, map: &dyn Fn(ObjectId) -> Option<ObjectId>) {
    if let Some(id) = referenced_object(value) {
        *value = map(id).map_or(Value::Null, object_reference);
    }
}

/// An object can have every class of script once.
impl Scene {
    pub fn scripts(&self, id: ObjectId) -> &[ScriptData] {
        self.component::<Scripts>(id)
            .map_or(&[], |scripts| &scripts.0)
    }

    /// Changes whenever a script is added or removed anywhere, but not when its
    /// values change.
    pub fn scripts_revision(&self) -> u64 {
        self.scripts_revision
    }

    /// Does nothing if the object already has the script.
    pub fn add_script(&mut self, id: ObjectId, class: &str) {
        if self.scripts(id).iter().any(|script| script.class == class) {
            return;
        }
        let Some(entity) = self.entity(id) else {
            return;
        };
        self.scripts_revision += 1;
        let script = ScriptData {
            class: class.to_owned(),
            enabled: true,
            values: Map::new(),
        };
        self.world_mut()
            .entity_mut(entity)
            .entry::<Scripts>()
            .or_default()
            .get_mut()
            .0
            .push(script);
        StructureChanges::add(self.world_mut(), entity);
    }

    pub fn remove_script(&mut self, id: ObjectId, class: &str) {
        self.scripts_revision += 1;
        self.edit_component(id, |scripts: &mut Scripts| {
            scripts.0.retain(|script| script.class != class);
        });
        self.structure_changed(id);
    }

    /// Returns `None` if the object does not have the script. The class must not be
    /// changed.
    pub fn edit_script<R>(
        &mut self,
        id: ObjectId,
        class: &str,
        edit: impl FnOnce(&mut ScriptData) -> R,
    ) -> Option<R> {
        self.edit_component(id, |scripts: &mut Scripts| {
            let script = scripts.0.iter_mut().find(|script| script.class == class)?;
            Some(edit(script))
        })?
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ComponentRegistry;

    #[test]
    fn copies_refer_to_copied_objects() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let outside = scene.create("outside", None);
        let parent = scene.create("parent", None);
        let child = scene.create("child", Some(parent));
        scene.add_script(parent, "Follow");
        scene.add_script(parent, "Follow");
        assert_eq!(scene.scripts(parent).len(), 1);
        scene.edit_script(parent, "Follow", |script| {
            script.enabled = false;
            script
                .values
                .insert("inside".to_owned(), object_reference(child));
            script
                .values
                .insert("outside".to_owned(), object_reference(outside));
        });
        let revision = scene.scripts_revision();

        let copy = scene.duplicate(parent).unwrap();
        assert_ne!(scene.scripts_revision(), revision);
        let script = &scene.scripts(copy)[0];
        assert!(!script.enabled);
        let inside = referenced_object(&script.values["inside"]).unwrap();
        assert_eq!(scene.parent(inside), Some(copy));
        assert_eq!(referenced_object(&script.values["outside"]), Some(outside));

        let snapshot = scene.snapshot();
        scene.remove_script(copy, "Follow");
        assert!(scene.scripts(copy).is_empty());
        scene.restore(&snapshot);
        assert_eq!(scene.scripts(copy).len(), 1);
        assert_eq!(scene.descendants(Some(copy)).len(), 2);
        assert_eq!(scene.descendants(None).len(), 5);
    }
}
