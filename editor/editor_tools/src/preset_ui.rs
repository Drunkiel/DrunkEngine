//! Presets: saving and using them in the Inspector, their files, and the page of the project
//! settings with those for new components.

use std::path::{Path, PathBuf};

use egui::{Color32, ScrollArea, TextEdit, Ui};
use engine_editor::{
    EditorContext, SceneEditor, component_icon,
    engine_assets::{
        AssetId, IMPORT_MODEL, IMPORT_TEXTURE, PresetAsset, PresetData, animation::SCRIPT_PREFIX,
    },
    engine_project::sections::{DefaultPreset, PresetSettings},
    engine_scene::{ObjectId, PresetUse, Scene},
    theme::{
        self,
        icons::{self, Icon},
        kind,
    },
};
use serde_json::Value;

use crate::{
    reflect_ui::{self, Mixed, Sources},
    script_ui,
};

/// Below `Assets`.
const FOLDER: &str = "Presets";

/// What a preset is for, as the user knows it.
pub fn target_title(scene: &SceneEditor, target: &str) -> String {
    match target {
        IMPORT_TEXTURE => "Import Settings of Images".to_owned(),
        IMPORT_MODEL => "Import Settings of Models".to_owned(),
        _ => match target.strip_prefix(SCRIPT_PREFIX) {
            Some(class) => script_ui::title(class),
            None => {
                let info = scene.scene().registry().get(target);
                info.map_or(target, |info| info.name()).to_owned()
            }
        },
    }
}

fn target_icon(target: &str) -> (Icon, Color32) {
    match target {
        IMPORT_TEXTURE => (icons::IMAGE, kind::TWO_D),
        IMPORT_MODEL => (icons::MODEL, kind::THREE_D),
        _ if target.starts_with(SCRIPT_PREFIX) => (icons::SCRIPT, kind::SCRIPT),
        _ => component_icon(target),
    }
}

/// What the user does in the menu of presets.
pub enum Choice {
    Use(PresetData),
    /// With this name.
    Save(String),
    /// Puts the current values into a file.
    Replace(PathBuf),
}

/// A button that opens a list of the presets for something, and saves new ones.
pub fn menu(ui: &mut Ui, scene: &SceneEditor, target: &str) -> Option<Choice> {
    let mut choice = None;
    theme::icon_form(ui, icons::PRESET, "Presets", |ui| {
        ui.set_width(250.0);
        ui.label(theme::title(target_title(scene, target)));
        let presets = scene.assets().presets();
        let presets: Vec<&PresetAsset> = presets
            .iter()
            .filter(|preset| preset.data.target == target)
            .map(|preset| &***preset)
            .collect();
        if presets.is_empty() {
            ui.weak("There are no presets for this yet.");
        }
        ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            theme::style_menu(ui);
            for preset in presets {
                ui.push_id(preset.id, |ui| {
                    ui.horizontal(|ui| {
                        let button = theme::icon_button(
                            ui,
                            icons::SAVE,
                            "Replace this preset with the current values",
                        );
                        if button.clicked() {
                            choice = Some(Choice::Replace(preset.path.clone()));
                            ui.close();
                        }
                        let (icon, color) = target_icon(target);
                        if theme::menu_entry(ui, icon, color, &preset.name)
                            .on_hover_text("Use this preset")
                            .clicked()
                        {
                            choice = Some(Choice::Use(preset.data.clone()));
                            ui.close();
                        }
                    });
                });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let id = ui.id().with(("preset_name", target));
            let mut name = ui.data(|data| {
                data.get_temp::<String>(id)
                    .unwrap_or_else(|| target_title(scene, target))
            });
            let field = ui.add(TextEdit::singleline(&mut name).desired_width(150.0));
            if field.changed() {
                ui.data_mut(|data| data.insert_temp(id, name.clone()));
            }
            let is_valid = !name.trim().is_empty();
            let button = ui.add_enabled(is_valid, egui::Button::new("Save New"));
            if button
                .on_hover_text(format!("Saves the current values to Assets/{FOLDER}"))
                .clicked()
            {
                choice = Some(Choice::Save(name.trim().to_owned()));
                ui.data_mut(|data| data.remove::<String>(id));
                ui.close();
            }
        });
    });
    choice
}

/// The [`menu`] for a component or script of the selected objects.
pub fn object_menu(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], target: &str) {
    let Some(choice) = menu(ui, scene, target) else {
        return;
    };
    let current = objects.last().and_then(|id| scene.preset_of(*id, target));
    match choice {
        Choice::Use(preset) => scene.use_preset(objects, &preset),
        choice => save(scene, choice, current),
    }
}

/// Writes a preset if that is what the user has chosen.
pub fn save(scene: &mut SceneEditor, choice: Choice, preset: Option<PresetData>) {
    let Some(preset) = preset else {
        return;
    };
    let result = match choice {
        Choice::Use(_) => return,
        Choice::Save(name) => {
            let Some(folder) = scene.assets().root().map(|root| root.join(FOLDER)) else {
                log::warn!("create or open a project in the File menu to save presets");
                return;
            };
            scene.create_preset(&folder, &name, &preset)
        }
        Choice::Replace(path) => scene.write_file(&path, &preset).map(|_| path),
    };
    match result {
        Ok(path) => log::info!("saved the preset {}", path.display()),
        Err(error) => log::error!("could not save the preset: {error}"),
    }
}

// Files

/// Shows a preset and lets the user change it.
#[derive(Default)]
pub struct PresetInspector {
    /// The preset that is shown, on an object that only exists for this.
    shown: Option<(PathBuf, PresetData, Scene, ObjectId)>,
    is_changed: bool,
}

impl PresetInspector {
    pub fn show(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        theme::item_header(ui, icons::PRESET, kind::NEUTRAL, &name);
        let Some(preset) = ctx.scene().assets().preset_at(path).cloned() else {
            return;
        };
        let target = preset.data.target.clone();
        let title = target_title(ctx.scene(), &target);
        theme::property(ui, "For", |ui| {
            let (icon, color) = target_icon(&target);
            theme::icon(ui, icon, color);
            ui.label(&title);
        });
        default_row(ui, ctx, &target, preset.id);
        ui.add_space(theme::SPACE);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if ctx.scene().scene().registry().get(&target).is_some() {
                    self.component(ui, ctx, path, &preset.data);
                } else {
                    values(ui, &preset.data.values);
                    ui.add_space(theme::SPACE);
                    ui.weak(
                        "To change this preset, use it, change the values there, and save it \
                         again with the button of the presets.",
                    );
                }
            });
    }

    fn component(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        path: &Path,
        preset: &PresetData,
    ) {
        let is_shown = |(shown, data, ..): &(PathBuf, PresetData, Scene, ObjectId)| {
            shown == path && (data == preset || self.is_changed)
        };
        if !self.shown.as_ref().is_some_and(is_shown) {
            let mut scene = Scene::new(ctx.scene().scene().registry().clone());
            let id = scene.create("Preset", None);
            scene.add_component(id, &preset.target);
            if let Value::Object(values) = &preset.values {
                scene.use_preset(id, &preset.target, values, PresetUse::All);
            }
            self.is_changed = false;
            self.shown = Some((path.to_owned(), preset.clone(), scene, id));
        }
        let Some((_, data, scene, id)) = &mut self.shown else {
            return;
        };
        let assets = ctx.scene().assets().clone();
        let sorting_layers = ctx.scene().sorting_layers().to_vec();
        let mixer_groups = ctx.scene().mixer_groups();
        let layers = ctx.scene().layers().to_vec();
        let sources = Sources {
            assets: &assets,
            sorting_layers: &sorting_layers,
            mixer_groups: &mixer_groups,
            layers: &layers,
        };
        scene.edit_reflected(*id, &preset.target, |value| {
            let value = value.as_partial_reflect_mut();
            let changed = reflect_ui::fields(ui, value, &Mixed::default(), sources);
            self.is_changed |= !changed.is_empty();
            !changed.is_empty()
        });
        // Not for every step while a value is dragged.
        let is_busy = ui.input(|input| input.pointer.any_down()) || ui.ctx().text_edit_focused();
        if self.is_changed && !is_busy {
            self.is_changed = false;
            if let Some(values) = scene.preset_values(*id, &preset.target) {
                data.values = Value::Object(values);
                if let Err(error) = ctx.scene_mut().write_file(path, data) {
                    log::error!("could not save the preset: {error}");
                }
                // As the library has it now, with rounded numbers.
                if let Some(saved) = ctx.scene().assets().preset_at(path) {
                    data.clone_from(&saved.data);
                }
            }
        }
    }
}

/// The values of a preset that has no component to show them with.
fn values(ui: &mut Ui, values: &Value) {
    let Value::Object(values) = values else {
        return;
    };
    for (name, value) in values {
        theme::property(ui, &reflect_ui::readable(name), |ui| {
            let text = match value {
                Value::String(text) => text.clone(),
                value => value.to_string(),
            };
            ui.add(egui::Label::new(text).truncate());
        });
    }
}

/// Whether a preset is used for new components.
fn default_row(ui: &mut Ui, ctx: &mut EditorContext<'_>, target: &str, preset: AssetId) {
    let Some(project) = ctx.project() else {
        return;
    };
    let Ok(mut settings) = project.settings.get::<PresetSettings>() else {
        return;
    };
    let list = settings.defaults.entry(target.to_owned()).or_default();
    let mut is_default = list.iter().any(|default| default.preset == preset);
    let mut changed = false;
    theme::property(ui, "Use for New", |ui| {
        changed = theme::checkbox(ui, &mut is_default, "", false)
            .on_hover_text(
                "New ones in this project get these values. Project Settings, Presets has more \
                 options.",
            )
            .changed();
    });
    if !changed {
        return;
    }
    if is_default {
        // In place of the one for all objects. Those with a filter come first.
        list.retain(|default| !default.filter.is_empty());
        list.push(DefaultPreset {
            filter: String::new(),
            preset,
        });
    } else {
        list.retain(|default| default.preset != preset);
    }
    settings.defaults.retain(|_, list| !list.is_empty());
    if let Err(error) = project.settings.set(&settings) {
        log::error!("{error}");
    }
}

// Project settings

/// The page with the presets for new components.
pub fn settings_page(ui: &mut Ui, settings: &mut PresetSettings, scene: &SceneEditor) {
    ui.label(
        "New components, objects from the menus and imported files get the values of these \
         presets. The first one whose filter fits is used.",
    );
    ui.weak(
        "A filter is a part of the name of the object, for example Button. Without a filter, a \
         preset does not replace what an object from a menu has already, such as the image of \
         a button.",
    );
    ui.add_space(theme::SPACE);
    let assets = scene.assets();
    let presets = assets.presets();
    let mut emptied = false;
    for (target, list) in &mut settings.defaults {
        let title = target_title(scene, target);
        theme::group_title(ui, &title);
        let has_filter = !target.starts_with("import:");
        let count = list.len();
        let mut removed = None;
        let mut moved = None;
        for (index, default) in list.iter_mut().enumerate() {
            ui.push_id((target, index), |ui| {
                ui.horizontal(|ui| {
                    let hint = "All names";
                    let filter = TextEdit::singleline(&mut default.filter).hint_text(hint);
                    ui.add_enabled(has_filter, filter.desired_width(130.0));
                    let name = assets.preset(default.preset);
                    let name = name.map_or("Missing (Preset)", |preset| &preset.name);
                    egui::ComboBox::from_id_salt("preset")
                        .selected_text(name)
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for preset in presets.iter().filter(|p| p.data.target == *target) {
                                ui.selectable_value(&mut default.preset, preset.id, &preset.name);
                            }
                        });
                    ui.add_enabled_ui(index > 0, |ui| {
                        if ui.button("Up").clicked() {
                            moved = Some(index);
                        }
                    });
                    if theme::icon_button(ui, icons::TRASH, "Remove").clicked() {
                        removed = Some(index);
                    }
                });
            });
        }
        if let Some(index) = moved.filter(|index| *index < count) {
            list.swap(index - 1, index);
        }
        if let Some(index) = removed {
            list.remove(index);
            emptied |= list.is_empty();
        }
    }
    if emptied {
        settings.defaults.retain(|_, list| !list.is_empty());
    }
    ui.add_space(theme::SPACE);
    if presets.is_empty() {
        let text = "The project has no presets yet. Save one with the button of the presets in \
                    the header of a component in the Inspector.";
        theme::note(ui, icons::PRESET, theme::ACCENT, text);
        return;
    }
    ui.menu_button("Add Default Preset", |ui| {
        theme::style_menu(ui);
        for preset in &presets {
            let target = &preset.data.target;
            let (icon, color) = target_icon(target);
            let title = format!("{} ({})", preset.name, target_title(scene, target));
            if theme::menu_entry(ui, icon, color, &title).clicked() {
                let list = settings.defaults.entry(target.clone()).or_default();
                // Before those without a filter, which would hide it.
                let index = list.iter().position(|default| default.filter.is_empty());
                let default = DefaultPreset {
                    filter: String::new(),
                    preset: preset.id,
                };
                list.insert(index.unwrap_or(list.len()), default);
                ui.close();
            }
        }
    });
}
