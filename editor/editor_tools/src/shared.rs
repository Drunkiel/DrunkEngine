//! What the selected objects have in common, for the Inspector.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use engine_editor::{SceneEditor, engine_scene::ObjectId};
use serde_json::Value;

use crate::reflect_ui::{FieldPart, Mixed};

/// With more objects, comparing them in every frame would slow down a running game.
const MAX_LIVE_OBJECTS: usize = 200;
const REFRESH_INTERVAL: Duration = Duration::from_millis(250);

/// Differences between the selected objects. Updated when they change.
#[derive(Default)]
pub struct Shared {
    objects: Vec<ObjectId>,
    revision: Option<u64>,
    time: Option<Instant>,

    pub names_differ: bool,
    pub active_differs: bool,
    pub layers_differ: bool,
    /// The components that all objects have.
    pub components: Vec<&'static str>,
    /// The classes of scripts that all objects have.
    pub scripts: Vec<String>,
    /// Whether some objects have something that others do not.
    pub has_hidden: bool,
    /// Components and scripts that are not as in the prefab of the object, see
    /// `prefab_ui::InstanceInspector::changed_parts`.
    pub changed_parts: HashSet<String>,
    component_differences: HashMap<&'static str, Mixed>,
    script_differences: HashMap<String, Mixed>,
}

impl Shared {
    /// `objects` ends with the one whose values are shown.
    pub fn update(&mut self, scene: &SceneEditor, objects: &[ObjectId]) {
        let revision = scene.scene().revision();
        if self.objects == objects {
            let is_recent = self.time.is_some_and(|t| t.elapsed() < REFRESH_INTERVAL);
            if self.revision == Some(revision) || (objects.len() > MAX_LIVE_OBJECTS && is_recent) {
                return;
            }
        }
        *self = Self::compare(scene, objects);
        self.objects = objects.to_vec();
        self.revision = Some(revision);
        self.time = Some(Instant::now());
    }

    /// Compares again in the next frame, however many objects there are.
    pub fn refresh(&mut self) {
        self.revision = None;
        self.time = None;
    }

    /// `kind` is `components` or `scripts`.
    pub fn is_changed(&self, kind: &str, id: &str) -> bool {
        self.changed_parts.contains(&format!("{kind}/{id}"))
    }

    pub fn component(&self, id: &str) -> Mixed {
        self.component_differences
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    /// A field without a name stands for whether the script is enabled.
    pub fn script(&self, class: &str) -> Mixed {
        self.script_differences
            .get(class)
            .cloned()
            .unwrap_or_default()
    }

    fn compare(editor: &SceneEditor, objects: &[ObjectId]) -> Self {
        let mut shared = Self::default();
        let scene = editor.scene();
        let Some((active, others)) = objects.split_last() else {
            return shared;
        };
        shared.components = scene.components(*active);
        shared.scripts = scene
            .scripts(*active)
            .iter()
            .map(|script| script.class.clone())
            .collect();
        let Some(active_object) = scene.object(*active) else {
            return shared;
        };
        for other in others {
            if let Some(object) = scene.object(*other) {
                shared.names_differ |= object.name != active_object.name;
                shared.active_differs |= object.active != active_object.active;
                shared.layers_differ |= object.layer != active_object.layer;
            }
            let count = shared.components.len();
            shared.components.retain(|component| {
                let values = (
                    scene.reflected(*active, component),
                    scene.reflected(*other, component),
                );
                let (Some(a), Some(b)) = values else {
                    return false;
                };
                shared
                    .component_differences
                    .entry(component)
                    .or_default()
                    .compare(a.as_partial_reflect(), b.as_partial_reflect());
                true
            });
            shared.has_hidden |= shared.components.len() < count
                || scene.components(*other).len() > shared.components.len();

            let scripts = scene.scripts(*other);
            let count = shared.scripts.len();
            shared.scripts.retain(|class| {
                let find = |id| scene.scripts(id).iter().find(|s| s.class == *class);
                let (Some(a), Some(b)) = (find(*active), find(*other)) else {
                    return false;
                };
                let mixed = shared.script_differences.entry(class.clone()).or_default();
                if a.enabled != b.enabled {
                    mixed.insert(FieldPart::new("", None));
                }
                let fields = editor.scripting().class(class).map(|class| &class.fields);
                for field in fields.into_iter().flatten() {
                    let value = |script: &engine_editor::engine_scene::ScriptData| {
                        script.values.get(&field.name).cloned()
                    };
                    let a = value(a).unwrap_or_else(|| field.default.clone());
                    let b = value(b).unwrap_or_else(|| field.default.clone());
                    compare_values(mixed, &field.name, &a, &b);
                }
                true
            });
            shared.has_hidden |=
                shared.scripts.len() < count || scripts.len() > shared.scripts.len();
        }
        shared
    }
}

fn compare_values(mixed: &mut Mixed, field: &str, a: &Value, b: &Value) {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            for (axis, (a, b)) in a.iter().zip(b).enumerate() {
                if !is_same(a, b) {
                    mixed.insert(FieldPart::new(field, Some(axis)));
                }
            }
        }
        _ if !is_same(a, b) => mixed.insert(FieldPart::new(field, None)),
        _ => {}
    }
}

/// 1 and 1.0 are different values in JSON, but not for a script.
fn is_same(a: &Value, b: &Value) -> bool {
    a == b || matches!((a.as_f64(), b.as_f64()), (Some(a), Some(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use engine_editor::engine_scene::{
        ComponentRegistry, bevy_ecs::schedule::Schedule, components::Transform, glam::Vec3,
    };
    use serde_json::json;

    use super::*;

    #[test]
    fn only_what_all_objects_have_is_shown() {
        let registry = Arc::new(ComponentRegistry::with_engine_components());
        let mut editor = SceneEditor::new(registry, Schedule::default());
        let scene = editor.scene_mut();
        let [a, b] = ["A", "B"].map(|name| scene.create(name, None));
        for id in [a, b] {
            scene.add_component(id, "engine.mesh_renderer");
        }
        scene.add_component(a, "engine.directional_light");
        scene.edit_component(b, |t: &mut Transform| t.position = Vec3::Y);

        let mut shared = Shared::default();
        shared.update(&editor, &[a, b]);
        assert_eq!(
            shared.components,
            ["engine.transform", "engine.mesh_renderer"]
        );
        assert!(shared.has_hidden && shared.names_differ && !shared.layers_differ);
        let transform = shared.component("engine.transform");
        assert_eq!(transform.axes("position"), [false, true, false]);

        // It follows changes of the scene and of the selection.
        editor
            .scene_mut()
            .edit_component(b, |t: &mut Transform| t.position = Vec3::ZERO);
        shared.update(&editor, &[a, b]);
        assert_eq!(shared.component("engine.transform"), Mixed::default());
        shared.update(&editor, &[a]);
        assert_eq!(shared.components.len(), 3);
        assert!(!shared.has_hidden);
    }

    #[test]
    fn values_of_scripts_are_compared_as_numbers() {
        let mut mixed = Mixed::default();
        compare_values(&mut mixed, "speed", &json!(1), &json!(1.0));
        compare_values(&mut mixed, "offset", &json!([1, 2]), &json!([1.0, 3]));
        compare_values(&mut mixed, "title", &json!("a"), &json!("b"));
        assert!(!mixed.contains("speed") && mixed.contains("title"));
        assert_eq!(mixed.axes("offset"), [false, true]);
    }
}
