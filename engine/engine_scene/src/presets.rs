//! The values of components as data, for presets.

use bevy_reflect::{PartialReflect, TypeInfo};
use serde_json::{Map, Value};

use crate::{ObjectId, Scene, object::has_references};

/// Which values of a preset are used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetUse {
    All,
    /// Only for fields that still have the value of a new component.
    Unchanged,
}

/// The names of the fields that refer to objects. They are not part of presets, because
/// objects of a scene do not exist in others.
fn reference_fields(value: &dyn PartialReflect) -> Vec<&'static str> {
    let Some(TypeInfo::Struct(info)) = value.get_represented_type_info() else {
        return Vec::new();
    };
    let fields = info.iter().filter(|field| {
        let info = field.type_info();
        info.is_some_and(has_references)
    });
    fields.map(|field| field.name()).collect()
}

impl Scene {
    /// The values of a component, without references to objects.
    pub fn preset_values(&self, id: ObjectId, component: &str) -> Option<Map<String, Value>> {
        let value = self.reflected(id, component)?.as_partial_reflect();
        let Ok(Value::Object(mut values)) = self.registry().save(value) else {
            return None;
        };
        for field in reference_fields(value) {
            values.remove(field);
        }
        Some(values)
    }

    /// Changes a component to the values of a preset. References to objects stay as they are,
    /// and so do fields that the preset does not have. Returns whether the component exists
    /// and the values fit.
    pub fn use_preset(
        &mut self,
        id: ObjectId,
        component: &str,
        preset: &Map<String, Value>,
        which: PresetUse,
    ) -> bool {
        let registry = self.registry().clone();
        let (Some(info), Some(entity)) = (registry.get(component), self.entity(id)) else {
            return false;
        };
        let Some(value) = self.reflected(id, component) else {
            return false;
        };
        let value = value.as_partial_reflect();
        let references = reference_fields(value);
        let Ok(Value::Object(mut values)) = registry.save(value) else {
            return false;
        };
        let defaults = match which {
            PresetUse::All => None,
            PresetUse::Unchanged => registry.save(&*info.default_value()).ok(),
        };
        for (field, new) in preset {
            let is_changed =
                |defaults: &Value| defaults.get(field.as_str()) != values.get(field.as_str());
            if values.contains_key(field)
                && !references.contains(&field.as_str())
                && !defaults.as_ref().is_some_and(is_changed)
            {
                values.insert(field.clone(), new.clone());
            }
        }
        match registry.load(info, self.world_mut(), entity, &Value::Object(values)) {
            Ok(()) => {
                self.structure_changed(id);
                true
            }
            Err(error) => {
                log::warn!("a preset for {} could not be used: {error}", info.name());
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::{
        ComponentRegistry,
        templates::{ObjectTemplate, UiTemplate},
        ui::Slider,
    };

    #[test]
    fn presets_keep_references() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let [a, b] = [(); 2].map(|()| {
            let id = ObjectTemplate::Ui(UiTemplate::Slider).create(&mut scene, None);
            scene.set_name(id, "Volume");
            id
        });
        scene.edit_component(a, |slider: &mut Slider| slider.max_value = 50.0);
        let preset = scene.preset_values(a, "engine.slider").unwrap();
        assert!(!preset.contains_key("fill_rect"), "{preset:?}");
        let fill = scene.component::<Slider>(b).unwrap().fill_rect;
        assert!(scene.use_preset(b, "engine.slider", &preset, PresetUse::All));
        let slider = scene.component::<Slider>(b).unwrap();
        assert_eq!((slider.max_value, slider.fill_rect), (50.0, fill));
        assert!(!scene.use_preset(b, "engine.button", &preset, PresetUse::All));

        // Only what is not set yet.
        let preset = json!({"max_value": 7.0, "min_value": 3.0, "old_name": 1});
        let preset = preset.as_object().unwrap();
        assert!(scene.use_preset(b, "engine.slider", preset, PresetUse::Unchanged));
        let slider = scene.component::<Slider>(b).unwrap();
        assert_eq!((slider.min_value, slider.max_value), (3.0, 50.0));
    }
}
