use std::path::Path;

use egui::{ComboBox, Id, Popup, ScrollArea, Ui, vec2};
use engine_editor::{
    EditorCommand, EditorContext, EditorWindow, PlayState, SceneEditor, component_icon,
    engine_assets::{
        animation::ClipReference, is_audio, is_clip, is_controller, is_font, is_image,
        is_input_actions, is_material, is_model, is_prefab, is_preset,
    },
    engine_scene::{
        ComponentInfo, MAX_LAYER, ObjectId, ObjectReference, Scene,
        components::Transform,
        input::PLAYER_INPUT,
        interop::{FieldType, InteropValue, ValueType},
        ui::{RECT_TRANSFORM, is_element},
    },
    object_icon,
    theme::{self, SectionHeader, icons, kind},
};

use crate::{
    ANIMATION_ID, ANIMATOR_ID,
    animation_window::copy_button,
    audio_ui::AudioInspector,
    event_ui, font_ui, input_ui,
    material_ui::MaterialInspector,
    model_ui::{self, ModelInspector},
    prefab_ui::{self, InstanceInspector, Request},
    preset_ui::{self, PresetInspector},
    rect_ui,
    reflect_ui::{self, FieldPart, Mixed, Sources},
    script_ui,
    shared::Shared,
    texture_ui::TextureInspector,
};

/// Components that every object has and that cannot be removed.
const REQUIRED_COMPONENT: &str = "engine.transform";

/// Components with a list of materials.
const RENDERERS: [&str; 2] = ["engine.mesh_renderer", "engine.skinned_mesh_renderer"];

/// Shows and changes the components of the selected object.
///
/// With several objects, it shows the values of the one selected last, and marks those
/// that others do not have. Changing a value changes it in all of them.
#[derive(Default)]
pub struct Inspector {
    search: String,
    shared: Shared,
    texture: TextureInspector,
    model: ModelInspector,
    material: MaterialInspector,
    preset: PresetInspector,
    audio: AudioInspector,
    instance: InstanceInspector,
}

impl EditorWindow for Inspector {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if let Some(clip) = ctx.scene().selected_clip() {
            model_clip(ui, ctx, clip);
            return;
        }
        if let Some(path) = ctx.scene().selected_asset().map(Path::to_owned) {
            if is_input_actions(&path) {
                input_ui::file(ui, ctx, &path);
            } else if is_model(&path) {
                self.model.show(ui, ctx, &path);
            } else if is_material(&path) {
                self.material.show(ui, ctx, &path);
            } else if is_preset(&path) {
                self.preset.show(ui, ctx, &path);
            } else if is_clip(&path) || is_controller(&path) {
                animation_file(ui, ctx, &path);
            } else if is_audio(&path) {
                self.audio.show(ui, ctx, &path);
            } else if is_prefab(&path) {
                prefab_ui::file(ui, ctx, &path);
            } else if is_font(&path) {
                font_ui::file(ui, ctx, &path);
            } else {
                self.texture.show(ui, ctx, &path);
            }
            return;
        }
        if !ctx.scene().selected_assets().is_empty() {
            self.files(ui, ctx);
            return;
        }
        let scene = ctx.scene_mut();
        let objects = scene.selected();
        let Some(id) = objects.last().copied() else {
            let text = "Select an object or a file to see what it consists of.";
            theme::empty_state(ui, icons::INSPECTOR, text);
            return;
        };
        self.shared.update(scene, &objects);
        let revision = scene.scene().revision();
        let mut request = None;
        // Controls keep their state per object, not per position in the window.
        ui.push_id((id, objects.len()), |ui| {
            header(ui, scene, &objects, &self.shared);
            if objects.len() == 1 {
                request = self.instance.show(ui, scene, id);
                self.shared.changed_parts = self.instance.changed_parts(id);
            } else {
                self.instance.clear();
                self.shared.changed_parts.clear();
            }
            ui.add_space(theme::SPACE);
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for component in self.shared.components.clone() {
                        component_ui(ui, scene, &objects, component, &self.shared);
                    }
                    if objects.len() == 1 {
                        for component in scene.scene().unused_components(id) {
                            unused_component_ui(ui, scene, id, &component);
                        }
                    }
                    script_ui::scripts(ui, scene, &objects, &self.shared);
                    if self.shared.has_hidden {
                        ui.weak("Components that only some of the objects have are not shown.");
                    }
                    ui.add_space(theme::SPACE);
                    ui.vertical_centered(|ui| self.add_component(ui, scene, &objects));
                });
        });
        // A running game changes the scene all the time, a stopped one only for the user.
        if scene.play_state() == PlayState::Stopped && scene.scene().revision() != revision {
            self.shared.refresh();
        }
        let file = |prefab| Some(scene.assets().prefab(prefab)?.path.clone());
        match request {
            Some(Request::Open(prefab)) => {
                if let Some(path) = file(prefab) {
                    ctx.send(EditorCommand::OpenPrefab(path));
                }
            }
            Some(Request::ShowFile(prefab)) => {
                let path = file(prefab);
                scene.select_asset(path);
            }
            None => {}
        }
    }
}

/// An animation of a model.
fn model_clip(ui: &mut Ui, ctx: &mut EditorContext<'_>, reference: ClipReference) {
    let assets = ctx.scene().assets().clone();
    let Some(clip) = assets.clip(reference) else {
        return;
    };
    theme::item_header(ui, icons::CLIP, kind::ANIMATION, &clip.name);
    theme::property(ui, "Length", |ui| {
        ui.label(format!("{:.2} s", clip.length));
    });
    theme::property(ui, "Bones", |ui| {
        ui.label(clip.clip.bones.len().to_string());
    });
    theme::property(ui, "Loop Time", |ui| {
        ui.label(if clip.clip.loop_time { "Yes" } else { "No" });
    });
    ui.weak("The clip is a part of the model. Loop Time is in the settings of the model.");
    ui.add_space(theme::SPACE);
    ui.horizontal(|ui| {
        if ui.button("Open Animation Window").clicked()
            || copy_button(ui, ctx.scene_mut(), reference)
        {
            ctx.open_window(ANIMATION_ID);
        }
    });
}

/// A clip or controller, which have windows of their own.
fn animation_file(ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let assets = ctx.scene().assets().clone();
    if let Some(clip) = assets.clip_at(path) {
        theme::item_header(ui, icons::CLIP, kind::ANIMATION, &name);
        let mut data = clip.clip.clone();
        theme::property(ui, "Length", |ui| {
            ui.label(format!("{:.2} s", clip.length));
        });
        let range = Some(&(1.0..=1000.0));
        let rate = &mut data.frame_rate;
        let mut changed = reflect_ui::number_row(ui, "Frames Per Second", rate, range, 0.5, false);
        changed |= reflect_ui::bool_row(ui, "Loop Time", &mut data.loop_time, false);
        if changed
            && data != clip.clip
            && let Err(error) = ctx.scene_mut().write_file(path, &data)
        {
            log::error!("could not save the clip: {error}");
        }
        ui.add_space(theme::SPACE);
        if ui.button("Open Animation Window").clicked() {
            ctx.open_window(ANIMATION_ID);
        }
        return;
    }
    theme::item_header(ui, icons::ANIMATOR, kind::ANIMATION, &name);
    if let Some(controller) = assets.controller_at(path) {
        let states: usize = controller.data.layers.iter().map(|l| l.states.len()).sum();
        ui.weak(format!(
            "{} parameters, {} layers, {states} states",
            controller.data.parameters.len(),
            controller.data.layers.len()
        ));
        ui.add_space(theme::SPACE);
        if ui.button("Open Animator Window").clicked() {
            ctx.open_window(ANIMATOR_ID);
        }
    }
}

fn header(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], shared: &Shared) {
    let Some(id) = objects.last().copied() else {
        return;
    };
    let Some(object) = scene.scene().object(id) else {
        return;
    };
    let (mut active, mut name) = (object.active, object.name.clone());
    let (icon, color) = object_icon(scene.scene(), id);
    ui.horizontal(|ui| {
        theme::large_icon(ui, icon, color);
        if reflect_ui::checkbox(ui, &mut active, "", shared.active_differs) {
            for id in objects {
                scene.scene_mut().set_active(*id, active);
            }
        }
        if reflect_ui::text_field(ui, &mut name, shared.names_differ) {
            for id in objects {
                scene.scene_mut().set_name(*id, &name);
            }
        }
    });
    if objects.len() > 1 {
        ui.weak(format!("{} objects are selected", objects.len()));
    }
    layer_row(ui, scene, objects, id, shared.layers_differ);
}

fn layer_row(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    objects: &[ObjectId],
    id: ObjectId,
    mixed: bool,
) {
    let Some(layer) = scene.scene().object(id).map(|object| object.layer) else {
        return;
    };
    let layers = scene.layers();
    let title = |layer: u8| match layers.get(usize::from(layer)) {
        Some(name) if !name.is_empty() => name.clone(),
        _ => format!("Layer {layer}"),
    };
    let mut chosen = None;
    theme::property(ui, "Layer", |ui| {
        ComboBox::from_id_salt("layer")
            .selected_text(if mixed {
                theme::MIXED.to_owned()
            } else {
                title(layer)
            })
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (number, name) in (0..=MAX_LAYER).zip(layers) {
                    if !name.is_empty() {
                        let is_current = number == layer && !mixed;
                        if ui.selectable_label(is_current, name).clicked() {
                            chosen = Some(number);
                        }
                    }
                }
                ui.separator();
                ui.weak("Project Settings, Tags and Layers\nhas the list of layers");
            });
    });
    if let Some(chosen) = chosen {
        for id in objects {
            scene.scene_mut().set_layer(*id, chosen);
        }
    }
}

/// Fields that refer to other objects.
fn references(
    ui: &mut Ui,
    scene: &mut Scene,
    objects: &[ObjectId],
    component: &str,
    mixed: &Mixed,
) {
    let Some(id) = objects.last().copied() else {
        return;
    };
    let registry = scene.registry().clone();
    let Some(index) = registry.index_of(component) else {
        return;
    };
    let fields = registry.at(index).map_or(&[][..], ComponentInfo::fields);
    for (field_index, field) in fields.iter().enumerate() {
        let mut bytes = Vec::new();
        if !matches!(field.field_type, FieldType::Value(ValueType::Object))
            || !scene.read_field(id, index, field_index, &mut bytes)
        {
            continue;
        }
        let is_hidden = scene
            .reflected(id, component)
            .is_some_and(|value| !reflect_ui::is_shown(value.as_partial_reflect(), field.name));
        if is_hidden && !mixed.contains(field.name) {
            continue;
        }
        let current = ObjectReference::read(&mut bytes.as_slice()).and_then(ObjectReference::get);
        let required = field.requires.and_then(|id| registry.get(id));
        let type_name = required.map_or("GameObject", ComponentInfo::type_name);
        let mut chosen = None;
        theme::property(ui, &reflect_ui::readable(field.name), |ui| {
            let accepts = |other| {
                !objects.contains(&other)
                    && required.is_none_or(|info| scene.has_component(other, info.id()))
            };
            chosen = script_ui::object_field(
                ui,
                scene,
                type_name,
                current,
                mixed.contains(field.name),
                accepts,
            );
        });
        if let Some(chosen) = chosen {
            bytes.clear();
            ObjectReference::new(chosen).write(&mut bytes);
            for id in objects {
                scene.write_field(*id, index, field_index, &bytes);
            }
        }
    }
}

fn component_ui(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    objects: &[ObjectId],
    component: &'static str,
    shared: &Shared,
) {
    let Some((id, others)) = objects.split_last() else {
        return;
    };
    let registry = scene.scene().registry().clone();
    let Some(info) = registry.get(component) else {
        return;
    };
    let (icon, color) = component_icon(component);
    let is_changed = shared.is_changed("components", component);
    let header = SectionHeader {
        // As the names of objects that come from a prefab.
        title_color: if is_changed {
            kind::PREFAB
        } else {
            theme::TEXT_STRONG
        },
        ..SectionHeader::new(icon, color, info.name())
    };
    let section = theme::section(ui, Id::new(component), header, |ui| {
        theme::icon_menu(ui, icons::MORE, "Reset or remove", |ui| {
            component_menu(ui, scene, objects, component);
        });
        if component != REQUIRED_COMPONENT {
            preset_ui::object_menu(ui, scene, objects, component);
        }
    });
    if section.is_open {
        theme::section_body(ui, |ui| {
            let mixed = shared.component(component);
            let changed = if component == REQUIRED_COMPONENT {
                transform_ui(ui, scene, *id, &mixed)
            } else if component == RECT_TRANSFORM {
                // It changes all objects itself, because some values depend on others.
                rect_ui::show(ui, scene, objects, &mixed);
                Vec::new()
            } else if component == PLAYER_INPUT {
                input_ui::player_input(ui, scene, objects, &mixed);
                Vec::new()
            } else {
                references(ui, scene.scene_mut(), objects, component, &mixed);
                let mut changed = Vec::new();
                let assets = scene.assets().clone();
                let sorting_layers = scene.sorting_layers().to_vec();
                let mixer_groups = scene.mixer_groups();
                let layers = scene.layers().to_vec();
                let sources = Sources {
                    assets: &assets,
                    sorting_layers: &sorting_layers,
                    mixer_groups: &mixer_groups,
                    layers: &layers,
                };
                scene.scene_mut().edit_reflected(*id, component, |value| {
                    let value = value.as_partial_reflect_mut();
                    changed = reflect_ui::fields(ui, value, &mixed, sources);
                    !changed.is_empty()
                });
                changed
            };
            copy_to_others(scene.scene_mut(), *id, others, component, &changed);
            if RENDERERS.contains(&component) {
                model_ui::renderer(ui, scene, objects, &mixed);
            }
            event_ui::show(ui, scene, objects, component, &mixed);
        });
    }
    section
        .header
        .context_menu(|ui| component_menu(ui, scene, objects, component));
}

/// Gives the other objects the values that the user has changed in one of them.
fn copy_to_others(
    scene: &mut Scene,
    source: ObjectId,
    others: &[ObjectId],
    component: &str,
    changed: &[FieldPart],
) {
    if changed.is_empty() || others.is_empty() {
        return;
    }
    let Some(source) = scene
        .reflected(source, component)
        .and_then(|value| value.as_partial_reflect().to_dynamic().ok())
    else {
        return;
    };
    for id in others {
        scene.edit_reflected(*id, component, |target| {
            reflect_ui::copy_parts(&*source, target.as_partial_reflect_mut(), changed)
        });
    }
}

fn component_menu(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], component: &str) {
    theme::style_menu(ui);
    if theme::menu_entry(ui, icons::RESET, theme::TEXT, "Reset").clicked() {
        for id in objects {
            scene.add_component(*id, component);
        }
        ui.close();
    }
    ui.add_enabled_ui(component != REQUIRED_COMPONENT, |ui| {
        if theme::menu_entry(ui, icons::TRASH, theme::TEXT, "Remove Component").clicked() {
            for id in objects {
                scene.scene_mut().remove_component(*id, component);
            }
            ui.close();
        }
    });
}

/// Returns what the user has changed.
fn transform_ui(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    id: ObjectId,
    mixed: &Mixed,
) -> Vec<FieldPart> {
    let mut changed = Vec::new();
    let Some(mut transform) = scene.scene().component::<Transform>(id).copied() else {
        return changed;
    };
    let is_element = is_element(scene.scene(), id);
    for (field, label, value, speed) in [
        ("position", "Position", &mut transform.position, 0.05),
        ("rotation", "Rotation", &mut transform.rotation, 0.5),
        ("scale", "Scale", &mut transform.scale, 0.02),
    ] {
        // The Rect Transform decides where elements of a user interface are.
        if is_element && field == "position" {
            continue;
        }
        let axes = reflect_ui::vector_row(ui, label, value.as_mut(), speed, mixed.axes(field));
        changed.extend(reflect_ui::changed_axes(field, &axes));
    }
    if !changed.is_empty() {
        scene
            .scene_mut()
            .edit_component(id, |value: &mut Transform| *value = transform);
    }
    changed
}

fn unused_component_ui(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId, component: &str) {
    let header = SectionHeader {
        title_color: theme::WARNING,
        ..SectionHeader::new(icons::COMPONENT, theme::WARNING, component)
    };
    if theme::section(ui, Id::new(component), header, |_| {}).is_open {
        theme::section_body(ui, |ui| {
            ui.label(
                "This component cannot be used. Its plugin is missing, or the scene file \
                 has values that do not fit. It is kept when the scene is saved.",
            );
            if ui.button("Remove").clicked() {
                scene.scene_mut().remove_component(id, component);
            }
        });
    }
}

impl Inspector {
    /// Several files are selected.
    fn files(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let paths = ctx.scene().selected_assets().to_vec();
        ui.label(theme::title(format!("{} files are selected", paths.len())));
        ui.add_space(theme::SPACE);
        let are_images = paths.iter().all(|path| is_image(path));
        if let Some(path) = paths.last().filter(|_| are_images) {
            self.texture.show(ui, ctx, path);
            return;
        }
        ui.weak(
            "Settings of several files can only be changed together if all of them are images.",
        );
        ui.add_space(theme::SPACE);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for path in &paths {
                    ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                }
            });
    }

    fn add_component(&mut self, ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId]) {
        let button = ui.add_sized(vec2(220.0, 28.0), egui::Button::new("Add Component"));
        if button.clicked() {
            self.search.clear();
        }
        Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(260.0);
                let field = theme::search_field(ui, &mut self.search, "Search");
                if button.clicked() {
                    field.request_focus();
                }
                theme::style_menu(ui);
                let registry = scene.scene().registry().clone();
                // Only what all objects have already is left out.
                let present = &self.shared.components;
                let search = self.search.to_lowercase();
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    let mut is_empty = true;
                    let mut item = |ui: &mut Ui, (icon, color), name: &str| {
                        if !name.to_lowercase().contains(&search) {
                            return false;
                        }
                        is_empty = false;
                        let clicked = theme::menu_entry(ui, icon, color, name).clicked();
                        if clicked {
                            ui.close();
                        }
                        clicked
                    };
                    for info in registry.iter() {
                        let icon = component_icon(info.id());
                        if !present.contains(&info.id()) && item(ui, icon, info.name()) {
                            for id in objects {
                                if !scene.scene().has_component(*id, info.id()) {
                                    scene.add_component(*id, info.id());
                                }
                            }
                        }
                    }
                    let mut added = None;
                    for class in scene.scripting().classes() {
                        let is_present = self.shared.scripts.contains(&class.name);
                        let icon = (icons::SCRIPT, kind::SCRIPT);
                        if !is_present && item(ui, icon, &script_ui::title(&class.name)) {
                            added = Some(class.name.clone());
                        }
                    }
                    if let Some(class) = added {
                        for id in objects {
                            scene.add_script(*id, &class);
                        }
                    }
                    if is_empty {
                        ui.weak("No components found");
                    }
                });
            });
    }
}
