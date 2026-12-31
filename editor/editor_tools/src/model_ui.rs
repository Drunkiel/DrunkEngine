//! Import settings of models in the Inspector, and the materials of objects with meshes.

use std::{collections::BTreeMap, path::Path};

use egui::{ComboBox, PopupCloseBehavior, ScrollArea, Ui};
use engine_editor::{
    EditorContext, SceneEditor,
    engine_assets::{
        AssetId, IMPORT_MODEL, ModelAsset, ModelData, ModelNormals, ModelSettings, PresetData,
        animation::{AnimationType, ClipReference, RootSettings},
    },
    engine_scene::{
        ObjectId,
        assets::MaterialReference,
        components::SkinnedMeshRenderer,
        engine_assets::AssetLibrary,
        meshes::{materials_of, set_material},
    },
    theme::{self, icons, kind},
};

use crate::{
    ANIMATION_ID, AVATAR_ID, asset_fields,
    preset_ui::{self, Choice},
    preview::{self, Preview},
    reflect_ui::{self, Mixed},
    texture_ui::choice,
};

/// Changes have an effect only once the user applies them, because every change reads the
/// file again.
#[derive(Default)]
pub struct ModelInspector {
    /// The version of the model that the settings were read from.
    version: u64,
    settings: ModelSettings,
    preview: Preview,
}

const NORMALS: [(ModelNormals, &str); 2] = [
    (ModelNormals::Import, "Import"),
    (ModelNormals::Calculate, "Calculate"),
];

const TYPES: [(AnimationType, &str); 2] = [
    (AnimationType::Generic, "Generic"),
    (AnimationType::Humanoid, "Humanoid"),
];

impl ModelInspector {
    pub fn show(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        theme::item_header(ui, icons::MODEL, kind::THREE_D, &name);
        let assets = ctx.scene().assets().clone();
        let Some(model) = assets.model_at(path) else {
            return;
        };
        if self.version != model.version {
            self.version = model.version;
            self.settings = model.settings.clone();
        }
        theme::property(ui, "Import Settings", |ui| {
            self.presets(ui, ctx.scene_mut())
        });
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.contents(ui, ctx, path, model, &assets));
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        path: &Path,
        model: &ModelAsset,
        assets: &AssetLibrary,
    ) {
        let settings = &mut self.settings;
        let range = Some(&(0.000_1..=10_000.0));
        reflect_ui::number_row(ui, "Scale Factor", &mut settings.scale, range, 0.01, false);
        choice(ui, "Normals", &mut settings.normals, &NORMALS);
        let range = Some(&(0.0..=180.0));
        let angle = &mut settings.smoothing_angle;
        reflect_ui::number_row(ui, "Smoothing Angle", angle, range, 1.0, false);
        let colliders = &mut settings.generate_colliders;
        reflect_ui::bool_row(ui, "Generate Colliders", colliders, false);

        let data = match model.data() {
            Ok(data) => data,
            Err(error) => {
                ui.colored_label(theme::ERROR, format!("The file cannot be read: {error}"));
                self.apply_buttons(ui, ctx, path, model);
                return;
            }
        };
        if data.nodes.len() > 1 {
            self.rig(ui, ctx, model, data, assets);
        }
        if !data.clips.is_empty() {
            self.clips(ui, ctx, model.id, data);
        }
        if !data.materials.is_empty() {
            theme::group_title(ui, "Materials");
            for material in &data.materials {
                let name = &material.asset.name;
                let replaced = self.settings.materials.get(name).copied();
                let current = MaterialReference {
                    asset: replaced.unwrap_or(0),
                    material: 0,
                };
                ui.push_id(material.id, |ui| {
                    theme::property(ui, name, |ui| {
                        let none = "From the model";
                        let chosen = asset_fields::material_field(ui, assets, current, false, none);
                        match chosen {
                            // Only files, because models can change each other otherwise.
                            Some(chosen) if chosen.material == 0 && !chosen.is_none() => {
                                self.settings.materials.insert(name.clone(), chosen.asset);
                            }
                            Some(_) => {
                                self.settings.materials.remove(name);
                            }
                            None => {}
                        }
                    });
                });
            }
        }
        ui.add_space(theme::SPACE);
        self.apply_buttons(ui, ctx, path, model);
        if !data.materials.is_empty() {
            let button = ui.button("Extract Materials");
            let hint = "Writes the materials to files that can be edited, and uses these";
            if button.on_hover_text(hint).clicked()
                && let Err(error) = ctx.scene_mut().extract_materials(path)
            {
                log::error!("{error}");
            }
        }
        ui.add_space(theme::SPACE);
        let (contents, sphere) = preview::model(ctx, data, model.id, assets);
        self.preview.show(ui, ctx, contents, sphere);
        statistics(ui, data);
    }

    /// Whether the bones are those of a person, so that animations fit other persons.
    fn rig(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        model: &ModelAsset,
        data: &ModelData,
        assets: &AssetLibrary,
    ) {
        theme::group_title(ui, "Rig");
        let settings = &mut self.settings;
        choice(ui, "Animation Type", &mut settings.animation_type, &TYPES);
        if settings.animation_type == AnimationType::Generic {
            root_node(ui, &mut settings.root_node, data);
            return;
        }
        let source = settings.avatar.source;
        theme::property(ui, "Avatar From", |ui| {
            let chosen = asset_fields::model_field_or(ui, assets, source, false, "This Model");
            if let Some(chosen) = chosen.filter(|chosen| *chosen != model.id) {
                settings.avatar.source = chosen;
            }
        });
        let avatar = match assets.model(source) {
            Some(other) if other.settings.animation_type != AnimationType::Humanoid => {
                let text = format!("`{}` is not a Humanoid.", other.name);
                theme::note(ui, icons::INSPECTOR, theme::WARNING, &text);
                return;
            }
            Some(other) => other.own_avatar(),
            None => model.own_avatar(),
        };
        match avatar {
            Some(Ok(avatar)) => {
                let count = avatar.bones.iter().flatten().count();
                ui.weak(format!("A person with {count} bones."));
            }
            Some(Err(missing)) => {
                let text = format!("Not a person: {missing}.");
                theme::note(ui, icons::INSPECTOR, theme::WARNING, &text);
            }
            None => {}
        }
        if source == 0 {
            let button = ui.button("Configure Avatar…");
            let hint = "Shows the bones that were found, and lets you choose others";
            if button.on_hover_text(hint).clicked() {
                ctx.open_window(AVATAR_ID);
            }
        }
    }

    /// The animations, and which of them start again at their end.
    fn clips(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        asset: AssetId,
        data: &ModelData,
    ) {
        theme::group_title(ui, "Animations");
        let settings = &mut self.settings;
        let has_root =
            settings.animation_type == AnimationType::Humanoid || !settings.root_node.is_empty();
        let roots = &mut settings.root_motion;
        let looped = &mut settings.looped_clips;
        for clip in &data.clips {
            let name = &clip.asset.name;
            ui.push_id(clip.id, |ui| {
                theme::property(ui, name, |ui| {
                    let mut is_looped = looped.contains(name);
                    let changed = theme::checkbox(ui, &mut is_looped, "Loop", false).changed();
                    if changed && is_looped {
                        looped.insert(name.clone());
                    } else if changed {
                        looped.remove(name);
                    }
                    if ui.button("Open").on_hover_text("Shows its keys").clicked() {
                        let clip = clip.id;
                        ctx.scene_mut().select_clip(ClipReference { asset, clip });
                        ctx.open_window(ANIMATION_ID);
                    }
                    ui.weak(format!("{:.2} s", clip.asset.length));
                });
                if has_root {
                    root_motion(ui, name, roots);
                }
            });
        }
        ui.weak("Open the model in the Project window with the arrow to drag its animations.");
    }

    /// Presets do not contain what belongs to one model.
    fn presets(&mut self, ui: &mut Ui, scene: &mut SceneEditor) {
        let Some(choice) = preset_ui::menu(ui, scene, IMPORT_MODEL) else {
            return;
        };
        if let Choice::Use(preset) = &choice {
            match serde_json::from_value::<ModelSettings>(preset.values.clone()) {
                Ok(settings) => {
                    self.settings = ModelSettings {
                        materials: std::mem::take(&mut self.settings.materials),
                        looped_clips: std::mem::take(&mut self.settings.looped_clips),
                        root_node: std::mem::take(&mut self.settings.root_node),
                        avatar: std::mem::take(&mut self.settings.avatar),
                        root_motion: std::mem::take(&mut self.settings.root_motion),
                        ..settings
                    };
                }
                Err(error) => log::error!("could not use the preset: {error}"),
            }
            return;
        }
        let settings = ModelSettings {
            materials: Default::default(),
            looped_clips: Default::default(),
            root_node: Default::default(),
            avatar: Default::default(),
            root_motion: Default::default(),
            ..self.settings.clone()
        };
        let values = serde_json::to_value(settings).unwrap_or_default();
        let target = IMPORT_MODEL.to_owned();
        preset_ui::save(scene, choice, Some(PresetData { target, values }));
    }

    fn apply_buttons(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        path: &Path,
        model: &ModelAsset,
    ) {
        ui.add_enabled_ui(self.settings != model.settings, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Apply").clicked() {
                    let settings = self.settings.clone();
                    if let Err(error) = ctx.scene_mut().set_model_settings(path, settings) {
                        log::error!("{error}");
                    }
                }
                if ui.button("Revert").clicked() {
                    self.settings = model.settings.clone();
                }
            });
        });
    }
}

/// The object whose movement moves the whole character.
fn root_node(ui: &mut Ui, name: &mut String, data: &ModelData) {
    let text = if name.is_empty() { "None" } else { &**name };
    let mut chosen = None;
    theme::property(ui, "Root Node", |ui| {
        let icon = (icons::BONES, kind::THREE_D);
        let response = asset_fields::picker_button(ui, icon, text, |ui, search| {
            if theme::menu_item(ui, "None", name.is_empty()).clicked() {
                chosen = Some(String::new());
                ui.close();
            }
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for node in data.nodes.iter().filter(|node| node.mesh.is_none()) {
                    if node.name.to_lowercase().contains(search)
                        && theme::menu_item(ui, &node.name, node.name == *name).clicked()
                    {
                        chosen = Some(node.name.clone());
                        ui.close();
                    }
                }
            });
        });
        response.on_hover_text("Its movement can move the whole character, see Root Motion");
    });
    if let Some(chosen) = chosen {
        *name = chosen;
    }
}

/// What the clip does with the movement of the whole character.
fn root_motion(ui: &mut Ui, clip: &str, roots: &mut BTreeMap<String, RootSettings>) {
    let old = roots.get(clip).copied().unwrap_or_default();
    let mut new = old;
    let kept: Vec<_> = [
        (old.keep_rotation, "Rotation"),
        (old.keep_height, "Height"),
        (old.keep_position, "Position"),
    ]
    .into_iter()
    .filter_map(|(is_kept, name)| is_kept.then_some(name))
    .collect();
    let text = if kept.is_empty() {
        "Nothing".to_owned()
    } else {
        kept.join(", ")
    };
    theme::property(ui, "    Keep in Pose", |ui| {
        let list = ComboBox::from_id_salt("root motion")
            .selected_text(text)
            .width(ui.available_width())
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let list = list.show_ui(ui, |ui| {
            for (value, label, hint) in [
                (
                    &mut new.keep_rotation,
                    "Rotation",
                    "Otherwise turns of the hips turn the object",
                ),
                (
                    &mut new.keep_height,
                    "Height",
                    "Otherwise the hips move the object up and down, as in a climb",
                ),
                (
                    &mut new.keep_position,
                    "Position",
                    "Otherwise steps move the object over the ground",
                ),
            ] {
                theme::checkbox(ui, value, label, false).on_hover_text(hint);
            }
        });
        let hint = "Movements of the hips that are only seen. The others are root motion";
        list.response.on_hover_text(hint);
    });
    if new == RootSettings::default() {
        roots.remove(clip);
    } else if new != old {
        roots.insert(clip.to_owned(), new);
    }
}

fn statistics(ui: &mut Ui, data: &ModelData) {
    let vertices: usize = data
        .meshes
        .iter()
        .map(|m| m.asset.data.vertices.len())
        .sum();
    let bones = data.nodes.iter().filter(|node| node.is_bone).count();
    let mut lines = vec![
        format!("{} objects, {} meshes", data.nodes.len(), data.meshes.len()),
        format!("{} triangles, {vertices} vertices", data.triangle_count()),
    ];
    if bones > 0 {
        lines.push(format!("{bones} bones"));
    }
    if let Some(size) = data.size() {
        lines.push(format!(
            "{:.2} × {:.2} × {:.2} m large",
            size.x, size.y, size.z
        ));
    }
    ui.weak(lines.join("\n"));
}

/// The materials of the selected objects, one for each part of the mesh, and what the
/// reflected fields cannot show.
pub fn renderer(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], mixed: &Mixed) {
    let Some(id) = objects.last().copied() else {
        return;
    };
    let materials = materials_of(scene.scene(), id);
    let assets = scene.assets().clone();
    let count = materials.len();
    let mut changed = None;
    for (index, current) in materials.into_iter().enumerate() {
        let label = if count == 1 {
            "Material".to_owned()
        } else {
            format!("Material {}", index + 1)
        };
        ui.push_id(("material", index), |ui| {
            theme::property(ui, &label, |ui| {
                let is_mixed = mixed.contains("materials");
                let none = "Default";
                let chosen = asset_fields::material_field(ui, &assets, current, is_mixed, none);
                changed = changed.or(chosen.map(|chosen| (index, chosen)));
            });
        });
    }
    if let Some(renderer) = scene.scene().component::<SkinnedMeshRenderer>(id) {
        let bones = renderer.bones.len().to_string();
        theme::property(ui, "Bones", |ui| {
            ui.weak(bones);
        });
    }
    if let Some((index, material)) = changed {
        for id in objects {
            set_material(scene.scene_mut(), *id, index, material);
        }
    }
}

/// Gives all parts of the mesh of an object the same material.
pub fn apply_material(scene: &mut SceneEditor, id: ObjectId, material: MaterialReference) {
    for part in 0..materials_of(scene.scene(), id).len() {
        set_material(scene.scene_mut(), id, part, material);
    }
}
