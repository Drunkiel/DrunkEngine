//! Presets: files with the values of a component, and the ones that new components get.

use std::path::{Path, PathBuf};

use engine_project::{
    ProjectError,
    assets::{PRESET_EXTENSION, unused_path},
};
use engine_scene::{
    ObjectId, PresetUse,
    engine_assets::{ImportSettings, PresetData, animation::SCRIPT_PREFIX},
};
use engine_scripting::FieldKind;
use serde_json::{Map, Value};

use crate::{SceneEditor, prefab_stage::file_name};

impl SceneEditor {
    /// The values of a component or script, as a preset for others of its kind. `target` is
    /// the id of a component, or `script:` with the name of a class.
    pub fn preset_of(&self, id: ObjectId, target: &str) -> Option<PresetData> {
        let values = match target.strip_prefix(SCRIPT_PREFIX) {
            Some(class) => self.script_values(id, class)?,
            None => self.scene.preset_values(id, target)?,
        };
        Some(PresetData {
            target: target.to_owned(),
            values: Value::Object(values),
        })
    }

    /// The values of a script, without references to objects.
    fn script_values(&self, id: ObjectId, class: &str) -> Option<Map<String, Value>> {
        let script = self.scene.scripts(id).iter().find(|s| s.class == class)?;
        let fields = self.scripting().class(class)?.fields.iter();
        let fields = fields.filter(|field| field.kind != FieldKind::Object);
        let values = fields.map(|field| {
            let value = script.values.get(&field.name).unwrap_or(&field.default);
            (field.name.clone(), value.clone())
        });
        Some(values.collect())
    }

    /// Writes a new file into a folder and returns its path.
    pub fn create_preset(
        &mut self,
        folder: &Path,
        name: &str,
        preset: &PresetData,
    ) -> Result<PathBuf, ProjectError> {
        let name = file_name(name, "Preset");
        let path = unused_path(folder, &name, Some(PRESET_EXTENSION));
        self.write_file(&path, preset)?;
        Ok(path)
    }

    /// Changes a component or script of some objects to the values of a preset.
    pub fn use_preset(&mut self, objects: &[ObjectId], preset: &PresetData) {
        for id in objects {
            self.use_values(*id, preset, PresetUse::All);
        }
    }

    fn use_values(&mut self, id: ObjectId, preset: &PresetData, which: PresetUse) {
        let Value::Object(values) = &preset.values else {
            return;
        };
        let Some(class) = preset.target.strip_prefix(SCRIPT_PREFIX) else {
            self.scene.use_preset(id, &preset.target, values, which);
            return;
        };
        let Some(info) = self.scripting().class(class) else {
            return;
        };
        let fields = info.fields.iter();
        let fields: Vec<_> = fields
            .filter(|field| field.kind != FieldKind::Object)
            .filter_map(|field| Some((field.name.clone(), values.get(&field.name)?.clone())))
            .collect();
        for (field, value) in fields {
            self.set_script_value(id, class, &field, Some(value));
        }
    }

    /// The preset that the project has for new components of a kind on an object.
    fn default_preset(&self, id: ObjectId, target: &str) -> Option<(PresetData, bool)> {
        let name = &self.scene.object(id)?.name;
        let (preset, has_filter) = self.game.settings().presets.find(target, name)?;
        let preset = self.assets().preset(preset)?;
        // The file may have been replaced by one for something else.
        (preset.data.target == target).then(|| (preset.data.clone(), has_filter))
    }

    /// Adds a component with the values that the project has chosen for new ones. If the
    /// object has the component already, it is reset to them.
    pub fn add_component(&mut self, id: ObjectId, component: &str) {
        let existing = self.scene.components(id);
        self.scene.add_component(id, component);
        for added in self.scene.components(id) {
            // Others can be added together with it.
            if (added == component || !existing.contains(&added))
                && let Some((preset, _)) = self.default_preset(id, added)
            {
                self.use_values(id, &preset, PresetUse::All);
            }
        }
    }

    /// Gives a script the values of a new one: those in the code, or of the project's preset.
    pub fn reset_script(&mut self, id: ObjectId, class: &str) {
        let scripts = self.scene.scripts(id).iter();
        let fields: Vec<_> = scripts
            .filter(|script| script.class == class)
            .flat_map(|script| script.values.keys().cloned())
            .collect();
        for field in fields {
            self.set_script_value(id, class, &field, None);
        }
        self.use_default_script_values(id, class);
    }

    /// Gives a script that was just added the values that the project has chosen.
    pub(crate) fn use_default_script_values(&mut self, id: ObjectId, class: &str) {
        let target = format!("{SCRIPT_PREFIX}{class}");
        if let Some((preset, _)) = self.default_preset(id, &target) {
            self.use_values(id, &preset, PresetUse::All);
        }
    }

    /// Uses the presets of the project for objects that were just made from a template.
    ///
    /// What the template has set stays, such as the image of a button, unless the filter of
    /// a preset chose the object by its name.
    pub(crate) fn use_default_presets(&mut self, root: ObjectId) {
        if self.game.settings().presets.defaults.is_empty() {
            return;
        }
        for id in self.scene.descendants(Some(root)) {
            for component in self.scene.components(id) {
                if let Some((preset, has_filter)) = self.default_preset(id, component) {
                    let which = if has_filter {
                        PresetUse::All
                    } else {
                        PresetUse::Unchanged
                    };
                    self.use_values(id, &preset, which);
                }
            }
        }
    }

    /// Tells the library how to import new files.
    pub(crate) fn update_import_presets(&mut self) {
        use engine_scene::{
            assets::Assets,
            engine_assets::{IMPORT_MODEL, IMPORT_TEXTURE},
        };
        let presets = [IMPORT_TEXTURE, IMPORT_MODEL]
            .into_iter()
            .filter_map(|target| {
                let (preset, _) = self.game.settings().presets.find(target, "")?;
                let preset = self.assets().preset(preset)?;
                (preset.data.target == target).then_some(&preset.data)
            });
        let settings = ImportSettings::from_presets(presets);
        if *self.assets().new_file_settings() != settings {
            let mut assets = self.scene.world_mut().resource_mut::<Assets>();
            assets.set_new_file_settings(settings);
        }
    }
}
