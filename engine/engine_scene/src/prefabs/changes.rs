//! What is different between an object and the one in a prefab that it comes from.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{ComponentRegistry, ObjectData, ScriptData};

/// Paths have the parts of the function `contents`, separated by `/`, for example
/// `components/engine.camera/field_of_view` or `scripts/Door/values/speed`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Changes {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub set: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub removed: BTreeSet<String>,
}

/// Every instance of a prefab has its own values for these, whether they are different from
/// those in the prefab or not. Changes of the prefab do not move its instances.
const OWN_VALUES: [&str; 3] = [
    "components/engine.transform/position",
    "components/engine.transform/rotation",
    "components/engine.rect_transform/anchored_position",
];

pub(super) fn is_own_value(path: &str) -> bool {
    OWN_VALUES.contains(&path)
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.removed.is_empty()
    }

    /// `is_root` tells whether they are the objects at the top of the prefab.
    pub(super) fn between(base: &ObjectData, object: &ObjectData, is_root: bool) -> Self {
        let mut changes = Self::default();
        let (base, object) = (contents(base), contents(object));
        changes.compare(&mut Vec::new(), &base, &object);
        if is_root {
            changes.set.remove("name");
            for path in OWN_VALUES {
                let parts: Vec<_> = path.split('/').collect();
                let value = parts
                    .iter()
                    .try_fold(&object, |value, part| value.get(part));
                if let Some(value) = value {
                    changes.set.insert(path.to_owned(), value.clone());
                }
            }
        }
        changes
    }

    fn compare(&mut self, path: &mut Vec<String>, base: &Value, value: &Value) {
        if base == value {
            return;
        }
        let parts: Vec<_> = path.iter().map(String::as_str).collect();
        // Here, entries can be added and removed. Other objects always have the same fields.
        let is_list = matches!(
            parts[..],
            [] | ["components"] | ["scripts"] | ["scripts", _, "values"]
        );
        // Values of scripts have a meaning only as a whole.
        let is_whole = matches!(parts[..], ["scripts", _, "values", _]);
        if let (Value::Object(base), Value::Object(value)) = (base, value)
            && !is_whole
            && (is_list || base.keys().eq(value.keys()))
        {
            for key in base.keys().filter(|key| !value.contains_key(*key)) {
                path.push(key.clone());
                self.removed.insert(join(path));
                path.pop();
            }
            for (key, value) in value {
                path.push(key.clone());
                match base.get(key) {
                    Some(base) => self.compare(path, base, value),
                    None => {
                        self.set.insert(join(path), value.clone());
                    }
                }
                path.pop();
            }
            return;
        }
        self.set.insert(join(path), value.clone());
    }

    /// Leaves out what does not fit any more, for example fields of a component that the
    /// prefab has lost.
    pub(super) fn apply(&self, object: &mut ObjectData) {
        if self.is_empty() {
            return;
        }
        let mut contents = contents(object);
        for path in &self.removed {
            let (parent, key) = split(path);
            if let Some(Value::Object(parent)) = find(&mut contents, &parent) {
                parent.remove(&key);
            }
        }
        for (path, value) in &self.set {
            let (parent, key) = split(path);
            if let Some(Value::Object(parent)) = find(&mut contents, &parent) {
                parent.insert(key, value.clone());
            }
        }
        set_contents(object, contents);
    }

    /// The part that belongs to these paths.
    pub(super) fn only(&self, is_included: impl Fn(&str) -> bool) -> Self {
        let mut result = self.clone();
        result.set.retain(|path, _| is_included(path));
        result.removed.retain(|path| is_included(path));
        result
    }
}

fn find<'a>(value: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    path.iter()
        .try_fold(value, |value, part| value.get_mut(part))
}

/// Names can contain the separator, for example those of components of plugins.
fn join(path: &[String]) -> String {
    let parts: Vec<_> = path
        .iter()
        .map(|part| part.replace('~', "~0").replace('/', "~1"))
        .collect();
    parts.join("/")
}

/// The parts of a path.
pub(super) fn parts(path: &str) -> Vec<String> {
    path.split('/')
        .map(|part| part.replace("~1", "/").replace("~0", "~"))
        .collect()
}

fn split(path: &str) -> (Vec<String>, String) {
    let mut parts = parts(path);
    let last = parts.pop().unwrap_or_default();
    (parts, last)
}

/// Everything about an object except for its place and where it comes from.
fn contents(object: &ObjectData) -> Value {
    let scripts: Map<_, _> = object
        .scripts
        .iter()
        .map(|script| {
            let value = json!({ "enabled": script.enabled, "values": script.values });
            (script.class.clone(), value)
        })
        .collect();
    json!({
        "name": object.name,
        "active": object.active,
        "layer": object.layer,
        "components": object.components,
        "scripts": scripts,
    })
}

fn set_contents(object: &mut ObjectData, mut contents: Value) {
    let mut take = |key: &str| contents.get_mut(key).map(mem::take).unwrap_or_default();
    if let Value::String(name) = take("name") {
        object.name = name;
    }
    object.active = take("active").as_bool().unwrap_or(object.active);
    let layer = take("layer").as_u64().and_then(|l| u8::try_from(l).ok());
    object.layer = layer.unwrap_or(object.layer);
    if let Value::Object(components) = take("components") {
        object.components = components.into_iter().collect();
    }
    let Value::Object(mut scripts) = take("scripts") else {
        return;
    };
    // Scripts keep their order, and new ones follow.
    let mut result = Vec::new();
    let old = mem::take(&mut object.scripts);
    let known: Vec<_> = old.into_iter().map(|script| script.class).collect();
    let new: Vec<_> = scripts
        .keys()
        .filter(|c| !known.contains(c))
        .cloned()
        .collect();
    for class in known.into_iter().chain(new) {
        let Some(mut script) = scripts.get_mut(&class).map(mem::take) else {
            continue;
        };
        let values = match script.get_mut("values").map(mem::take) {
            Some(Value::Object(values)) => values,
            _ => Map::new(),
        };
        result.push(ScriptData {
            class,
            enabled: script
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            values,
        });
    }
    object.scripts = result;
}

/// What a path is about, for users: `Mesh Renderer, Color`.
pub(super) fn title(path: &str, registry: &ComponentRegistry) -> String {
    let parts = parts(path);
    let parts: Vec<_> = parts.iter().map(String::as_str).collect();
    let component = |id: &str| {
        registry
            .get(id)
            .map_or_else(|| id.to_owned(), |info| info.name().to_owned())
    };
    match parts[..] {
        ["components", id] => component(id),
        ["components", id, field, ..] => format!("{}, {}", component(id), readable(field)),
        ["scripts", class] => format!("{class} (Script)"),
        ["scripts", class, "values", field] => format!("{class}, {}", readable(field)),
        ["scripts", class, field, ..] => format!("{class}, {}", readable(field)),
        [field, ..] => readable(field),
        [] => String::new(),
    }
}

/// `cast_shadows` and `castShadows` become `Cast Shadows`.
fn readable(name: &str) -> String {
    let mut result = String::new();
    let mut starts_word = true;
    for c in name.chars() {
        if c == '_' {
            starts_word = true;
            continue;
        }
        if (starts_word || c.is_uppercase()) && !result.is_empty() {
            result.push(' ');
        }
        if starts_word {
            result.extend(c.to_uppercase());
        } else {
            result.push(c);
        }
        starts_word = false;
    }
    result
}
