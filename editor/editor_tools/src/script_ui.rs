//! Shows the scripts of an object in the Inspector.

use egui::{Id, ScrollArea, Ui};
use engine_editor::{
    SceneEditor,
    engine_scene::{
        ObjectId, Scene, ScriptData,
        assets::{
            ControllerReference, FontReference, InputActionsReference, MaterialReference,
            MeshReference, SpriteReference,
        },
        audio::AudioClipReference,
        components::Color,
        engine_assets::{AssetLibrary, TextureReference, animation::SCRIPT_PREFIX},
        object_reference, referenced_object,
    },
    engine_scripting::{FieldKind, ScriptField},
    object_icon,
    theme::{self, SectionHeader, icons, kind},
};
use serde_json::{Value, json};

use crate::{
    asset_fields, preset_ui,
    reflect_ui::{self, Mixed, readable},
    shared::Shared,
};

/// The name of a class without its namespace.
pub fn title(class: &str) -> String {
    let name = class.rsplit(['.', '+']).next().unwrap_or(class);
    format!("{} (Script)", readable(name))
}

/// Shows the scripts that all objects have, with the values of the last object.
pub fn scripts(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], shared: &Shared) {
    let Some(id) = objects.last().copied() else {
        return;
    };
    for script in scene.scene().scripts(id).to_vec() {
        if shared.scripts.contains(&script.class) {
            let mixed = shared.script(&script.class);
            let is_changed = shared.is_changed("scripts", &script.class);
            script_ui(ui, scene, objects, &script, &mixed, is_changed);
        }
    }
}

fn script_ui(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    objects: &[ObjectId],
    script: &ScriptData,
    mixed: &Mixed,
    is_changed: bool,
) {
    let class = script.class.as_str();
    let fields = scene
        .scripting()
        .class(class)
        .map(|class| class.fields.clone());
    let mut enabled = script.enabled;
    let title = title(class);
    let (color, title_color) = if fields.is_some() && is_changed {
        (kind::SCRIPT, kind::PREFAB)
    } else if fields.is_some() {
        (kind::SCRIPT, theme::TEXT_STRONG)
    } else {
        (theme::WARNING, theme::WARNING)
    };
    let header = SectionHeader {
        title_color,
        checked: Some((&mut enabled, mixed.contains(""))),
        ..SectionHeader::new(icons::SCRIPT, color, &title)
    };
    let section = theme::section(ui, Id::new(("script", class)), header, |ui| {
        theme::icon_menu(ui, icons::MORE, "Reset or remove", |ui| {
            script_menu(ui, scene, objects, script);
        });
        let target = format!("{SCRIPT_PREFIX}{class}");
        preset_ui::object_menu(ui, scene, objects, &target);
    });
    if section.toggled {
        for id in objects {
            scene.set_script_enabled(*id, class, enabled);
        }
    }
    if section.is_open {
        theme::section_body(ui, |ui| match &fields {
            Some(fields) => {
                for field in fields {
                    if let Some(header) = &field.header {
                        theme::group_title(ui, header);
                    }
                    let row = ui.scope(|ui| {
                        let value = script.values.get(&field.name).unwrap_or(&field.default);
                        field_row(ui, scene, field, value, mixed)
                    });
                    if let Some((value, axis)) = row.inner {
                        for id in objects {
                            let value = match axis {
                                Some(axis) => {
                                    with_axis(scene.scene(), *id, class, field, &value, axis)
                                }
                                None => value.clone(),
                            };
                            scene.set_script_value(*id, class, &field.name, Some(value));
                        }
                    }
                    if let Some(tooltip) = &field.tooltip {
                        row.response.on_hover_text(tooltip);
                    }
                }
            }
            None => {
                ui.label(
                    "The class does not exist, or the scripts have errors. The values are kept.",
                );
            }
        });
    }
    section
        .header
        .context_menu(|ui| script_menu(ui, scene, objects, script));
}

/// The vector that an object has, with one of its axes from another vector.
fn with_axis(
    scene: &Scene,
    id: ObjectId,
    class: &str,
    field: &ScriptField,
    vector: &Value,
    axis: usize,
) -> Value {
    let script = scene
        .scripts(id)
        .iter()
        .find(|script| script.class == class);
    let old = script.and_then(|script| script.values.get(&field.name));
    let mut result = old.unwrap_or(&field.default).clone();
    match (result.get_mut(axis), vector.get(axis)) {
        (Some(target), Some(source)) => {
            *target = source.clone();
            result
        }
        _ => vector.clone(),
    }
}

fn script_menu(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], script: &ScriptData) {
    theme::style_menu(ui);
    if theme::menu_entry(ui, icons::RESET, theme::TEXT, "Reset").clicked() {
        for id in objects {
            scene.reset_script(*id, &script.class);
        }
        ui.close();
    }
    if theme::menu_entry(ui, icons::TRASH, theme::TEXT, "Remove Component").clicked() {
        for id in objects {
            scene.scene_mut().remove_script(*id, &script.class);
        }
        ui.close();
    }
}

/// Returns the new value if the user changed it, and for vectors the changed axis.
fn field_row(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    field: &ScriptField,
    value: &Value,
    mixed: &Mixed,
) -> Option<(Value, Option<usize>)> {
    let is_mixed = mixed.contains(&field.name);
    let label = readable(&field.name);
    let range = field.range.map(|[min, max]| min..=max);
    let changed = match field.kind {
        FieldKind::Bool => {
            let mut checked = value.as_bool().unwrap_or_default();
            reflect_ui::bool_row(ui, &label, &mut checked, is_mixed).then(|| json!(checked))
        }
        FieldKind::Integer => {
            let mut number = value.as_i64().unwrap_or_default();
            let range = range.map(|range| *range.start() as i64..=*range.end() as i64);
            reflect_ui::number_row(ui, &label, &mut number, range.as_ref(), 0.1, is_mixed)
                .then(|| json!(number))
        }
        FieldKind::Number => {
            let mut number = value.as_f64().unwrap_or_default();
            reflect_ui::number_row(ui, &label, &mut number, range.as_ref(), 0.02, is_mixed)
                .then(|| json!(number))
        }
        FieldKind::Text => {
            let mut text = value.as_str().unwrap_or_default().to_owned();
            reflect_ui::text_row(ui, &label, &mut text, is_mixed).then(|| json!(text))
        }
        FieldKind::Vector2 => {
            return vector_row::<2>(ui, &label, value, mixed.axes(&field.name));
        }
        FieldKind::Vector3 => {
            return vector_row::<3>(ui, &label, value, mixed.axes(&field.name));
        }
        FieldKind::Color => {
            let channel = |name: &str| value[name].as_f64().unwrap_or(1.0) as f32;
            let mut color =
                Color::new(channel("r"), channel("g"), channel("b")).with_alpha(channel("a"));
            reflect_ui::color_row(ui, &label, &mut color, true, is_mixed).then(|| {
                let channels = short_numbers(&[color.r, color.g, color.b, color.a]);
                json!({ "r": channels[0], "g": channels[1], "b": channels[2], "a": channels[3] })
            })
        }
        FieldKind::Sprite => {
            let current = SpriteReference {
                texture: value["texture"].as_u64().unwrap_or(0),
                sprite: value["sprite"].as_u64().unwrap_or(0) as u32,
            };
            let mut chosen = None;
            theme::property(ui, &label, |ui| {
                chosen = asset_fields::sprite_field(ui, scene.assets(), current, is_mixed);
            });
            chosen.map(|sprite| {
                if sprite.is_none() {
                    Value::Null
                } else {
                    json!({ "texture": sprite.texture, "sprite": sprite.sprite })
                }
            })
        }
        FieldKind::Font => {
            let current = FontReference(value["font"].as_u64().unwrap_or(0));
            let mut chosen = None;
            theme::property(ui, &label, |ui| {
                chosen = asset_fields::font_field(ui, scene.assets(), current, is_mixed);
            });
            chosen.map(|font| {
                if font.0 == 0 {
                    Value::Null
                } else {
                    json!({ "font": font.0 })
                }
            })
        }
        FieldKind::Material
        | FieldKind::Mesh
        | FieldKind::Texture
        | FieldKind::Model
        | FieldKind::Prefab
        | FieldKind::Controller
        | FieldKind::AudioClip => {
            let asset = value["asset"].as_u64().unwrap_or(0);
            let part = value["part"].as_u64().unwrap_or(0) as u32;
            let mut chosen = None;
            theme::property(ui, &label, |ui| {
                chosen = asset_part_field(ui, scene.assets(), field.kind, (asset, part), is_mixed);
            });
            chosen.map(|(asset, part)| {
                if asset == 0 {
                    Value::Null
                } else {
                    json!({ "asset": asset, "part": part })
                }
            })
        }
        FieldKind::InputActions => {
            let current = InputActionsReference(value["input_actions"].as_u64().unwrap_or(0));
            let mut chosen = None;
            theme::property(ui, &label, |ui| {
                let assets = scene.assets();
                chosen = asset_fields::input_actions_field(ui, assets, current, is_mixed);
            });
            chosen.map(|actions| {
                if actions.0 == 0 {
                    Value::Null
                } else {
                    json!({ "input_actions": actions.0 })
                }
            })
        }
        FieldKind::InputAction => {
            let asset = value["input_actions"].as_u64();
            let current = asset.zip(value["action"].as_str());
            let mut chosen = None;
            theme::property(ui, &label, |ui| {
                let assets = scene.assets();
                chosen = asset_fields::input_action_field(ui, assets, current, is_mixed);
            });
            chosen.map(|action| match action {
                Some((asset, action)) => json!({ "input_actions": asset, "action": action }),
                None => Value::Null,
            })
        }
        FieldKind::LayerMask => {
            let mut mask = value.as_i64().unwrap_or_default() as i32;
            reflect_ui::layer_mask_row(ui, &label, &mut mask, scene.layers(), is_mixed)
                .then(|| json!(mask))
        }
        FieldKind::Enum => {
            let current = value.as_str().unwrap_or_default();
            let options = field.options.iter().map(String::as_str);
            reflect_ui::choice_row(ui, &label, current, options, is_mixed)
                .map(|option| json!(option))
        }
        FieldKind::Object => {
            let mut result = None;
            theme::property(ui, &label, |ui| {
                let scene = scene.scene();
                let accepts = |id| field.accepts(scene, id);
                let current = referenced_object(value);
                result = object_field(ui, scene, &field.type_name, current, is_mixed, accepts);
            });
            result.map(|id| id.map_or(Value::Null, object_reference))
        }
    };
    changed.map(|value| (value, None))
}

fn vector_row<const N: usize>(
    ui: &mut Ui,
    label: &str,
    value: &Value,
    mixed: [bool; N],
) -> Option<(Value, Option<usize>)> {
    let mut vector = numbers::<N>(value);
    let changed = reflect_ui::vector_row(ui, label, &mut vector, 0.05, mixed);
    let axis = changed.iter().position(|changed| *changed)?;
    Some((short_numbers(&vector), Some(axis)))
}

/// A reference to an object. Objects can be dropped on it or chosen from a list.
/// Returns the new reference if the user changed it.
pub fn object_field(
    ui: &mut Ui,
    scene: &Scene,
    type_name: &str,
    current: Option<ObjectId>,
    mixed: bool,
    accepts: impl Fn(ObjectId) -> bool,
) -> Option<Option<ObjectId>> {
    // Every choice is a change if the objects have different ones.
    let current = current.filter(|_| !mixed);
    let text = match current.map(|id| scene.object(id)) {
        _ if mixed => format!("{} ({type_name})", theme::MIXED),
        None => format!("None ({type_name})"),
        Some(None) => format!("Missing ({type_name})"),
        Some(Some(object)) => format!("{} ({type_name})", object.name),
    };
    let mut result = None;
    let button = theme::reference_button(ui, &text);
    let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        theme::style_menu(ui);
        ui.set_min_width(180.0);
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            if theme::menu_item(ui, "None", current.is_none() && !mixed).clicked() {
                result = Some(None);
                ui.close();
            }
            for id in scene.descendants(None) {
                let Some(object) = scene.object(id).filter(|_| accepts(id)) else {
                    continue;
                };
                ui.push_id(id, |ui| {
                    let (icon, color) = object_icon(scene, id);
                    if theme::menu_entry(ui, icon, color, &object.name).clicked() {
                        result = Some(Some(id));
                        ui.close();
                    }
                });
            }
        });
    });
    let (icon, color) = current
        .filter(|id| scene.contains(*id))
        .map_or((icons::OBJECT, theme::TEXT_WEAK), |id| {
            object_icon(scene, id)
        });
    theme::reference_icon(ui, &response, icon, color);
    if let Some(dragged) = response.dnd_hover_payload::<ObjectId>()
        && accepts(*dragged)
    {
        let stroke = egui::Stroke::new(1.5, theme::SELECTION_OUTLINE);
        ui.painter()
            .rect_stroke(response.rect, 2.0, stroke, egui::StrokeKind::Inside);
        if response.dnd_release_payload::<ObjectId>().is_some() {
            result = Some(Some(*dragged));
        }
    }
    result
}

fn numbers<const N: usize>(value: &Value) -> [f32; N] {
    std::array::from_fn(|index| value[index].as_f64().unwrap_or_default() as f32)
}

/// Writes 0.1 instead of 0.10000000149011612.
fn short_numbers(numbers: &[f32]) -> Value {
    numbers
        .iter()
        .map(|number| serde_json::from_str::<Value>(&number.to_string()).unwrap_or_default())
        .collect()
}

/// A field for an asset, or something in it, as the id of the file and the number of the
/// part. Returns the new ones if the user changed them.
fn asset_part_field(
    ui: &mut Ui,
    assets: &AssetLibrary,
    kind: FieldKind,
    (asset, part): (u64, u32),
    mixed: bool,
) -> Option<(u64, u32)> {
    match kind {
        FieldKind::Material => {
            let current = MaterialReference {
                asset,
                material: part,
            };
            asset_fields::material_field(ui, assets, current, mixed, "None (Material)")
                .map(|material| (material.asset, material.material))
        }
        FieldKind::Mesh => {
            let current = MeshReference { asset, mesh: part };
            asset_fields::mesh_field(ui, assets, current, mixed).map(|mesh| (mesh.asset, mesh.mesh))
        }
        FieldKind::Texture => {
            let current = TextureReference { asset, image: part };
            asset_fields::texture_field(ui, assets, current, mixed)
                .map(|texture| (texture.asset, texture.image))
        }
        FieldKind::Prefab => {
            asset_fields::prefab_field(ui, assets, asset, mixed).map(|prefab| (prefab, 0))
        }
        FieldKind::AudioClip => {
            asset_fields::audio_field(ui, assets, AudioClipReference(asset), mixed)
                .map(|clip| (clip.0, 0))
        }
        FieldKind::Controller => {
            let current = ControllerReference(asset);
            asset_fields::controller_field(ui, assets, current, mixed)
                .map(|controller| (controller.0, 0))
        }
        _ => asset_fields::model_field(ui, assets, asset, mixed).map(|model| (model, 0)),
    }
}
