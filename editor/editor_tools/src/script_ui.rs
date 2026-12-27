//! Shows the scripts of an object in the Inspector.

use egui::{
    Align, Button, Id, Layout, RichText, ScrollArea, Ui, collapsing_header::CollapsingState,
};
use engine_editor::{
    SceneEditor,
    engine_scene::{ObjectId, ScriptData, components::Color, object_reference, referenced_object},
    engine_scripting::{FieldKind, ScriptField},
    theme,
};
use serde_json::{Value, json};

use crate::reflect_ui::{self, readable};

/// The name of a class without its namespace.
pub fn title(class: &str) -> String {
    let name = class.rsplit(['.', '+']).next().unwrap_or(class);
    format!("{} (Script)", readable(name))
}

pub fn scripts(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId) {
    for script in scene.scene().scripts(id).to_vec() {
        script_ui(ui, scene, id, &script);
        ui.separator();
    }
}

fn script_ui(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId, script: &ScriptData) {
    let class = script.class.as_str();
    let fields = scene
        .scripting()
        .class(class)
        .map(|class| class.fields.clone());
    let state = CollapsingState::load_with_default_open(ui.ctx(), Id::new(("script", class)), true);
    let (_, header, _) = state
        .show_header(ui, |ui| {
            let mut enabled = script.enabled;
            if ui.checkbox(&mut enabled, "").changed() {
                scene.set_script_enabled(id, class, enabled);
            }
            let color = if fields.is_some() {
                theme::TEXT_STRONG
            } else {
                theme::WARNING
            };
            ui.label(RichText::new(title(class)).strong().color(color))
                .on_hover_text(class);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("…", |ui| script_menu(ui, scene, id, script));
            });
        })
        .body_unindented(|ui| match &fields {
            Some(fields) => {
                for field in fields {
                    if let Some(header) = &field.header {
                        ui.add_space(6.0);
                        ui.label(RichText::new(header).strong());
                    }
                    let row = ui.scope(|ui| {
                        let value = script.values.get(&field.name).unwrap_or(&field.default);
                        field_row(ui, scene, field, value)
                    });
                    if let Some(value) = row.inner {
                        scene.set_script_value(id, class, &field.name, Some(value));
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
    header
        .response
        .context_menu(|ui| script_menu(ui, scene, id, script));
}

fn script_menu(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId, script: &ScriptData) {
    theme::style_menu(ui);
    if theme::menu_item(ui, "Reset", false).clicked() {
        for field in script.values.keys() {
            scene.set_script_value(id, &script.class, field, None);
        }
        ui.close();
    }
    if theme::menu_item(ui, "Remove Component", false).clicked() {
        scene.scene_mut().remove_script(id, &script.class);
        ui.close();
    }
}

/// Returns the new value if the user changed it.
fn field_row(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    field: &ScriptField,
    value: &Value,
) -> Option<Value> {
    let label = readable(&field.name);
    let range = field.range.map(|[min, max]| min..=max);
    match field.kind {
        FieldKind::Bool => {
            let mut checked = value.as_bool().unwrap_or_default();
            reflect_ui::bool_row(ui, &label, &mut checked).then(|| json!(checked))
        }
        FieldKind::Integer => {
            let mut number = value.as_i64().unwrap_or_default();
            let range = range.map(|range| *range.start() as i64..=*range.end() as i64);
            reflect_ui::number_row(ui, &label, &mut number, range.as_ref(), 0.1)
                .then(|| json!(number))
        }
        FieldKind::Number => {
            let mut number = value.as_f64().unwrap_or_default();
            reflect_ui::number_row(ui, &label, &mut number, range.as_ref(), 0.02)
                .then(|| json!(number))
        }
        FieldKind::Text => {
            let mut text = value.as_str().unwrap_or_default().to_owned();
            reflect_ui::text_row(ui, &label, &mut text).then(|| json!(text))
        }
        FieldKind::Vector2 => {
            let mut vector = numbers::<2>(value);
            reflect_ui::vector(ui, &label, &mut vector, 0.05).then(|| short_numbers(&vector))
        }
        FieldKind::Vector3 => {
            let mut vector = numbers::<3>(value);
            reflect_ui::vector(ui, &label, &mut vector, 0.05).then(|| short_numbers(&vector))
        }
        FieldKind::Color => {
            let channel = |name: &str| value[name].as_f64().unwrap_or(1.0) as f32;
            let mut color = Color::new(channel("r"), channel("g"), channel("b"));
            reflect_ui::color_row(ui, &label, &mut color).then(|| {
                let channels = short_numbers(&[color.r, color.g, color.b]);
                json!({ "r": channels[0], "g": channels[1], "b": channels[2] })
            })
        }
        FieldKind::Enum => {
            let current = value.as_str().unwrap_or_default();
            let options = field.options.iter().map(String::as_str);
            reflect_ui::choice_row(ui, &label, current, options).map(|option| json!(option))
        }
        FieldKind::Object => {
            let mut result = None;
            theme::property(ui, &label, |ui| {
                result = object_field(ui, scene, field, value);
            });
            result
        }
    }
}

/// A reference to an object. Objects can be dropped on it or chosen from a list.
fn object_field(
    ui: &mut Ui,
    scene: &SceneEditor,
    field: &ScriptField,
    value: &Value,
) -> Option<Value> {
    let scene = scene.scene();
    let current = referenced_object(value);
    let text = match current.map(|id| scene.object(id)) {
        None => format!("None ({})", field.type_name),
        Some(None) => format!("Missing ({})", field.type_name),
        Some(Some(object)) => format!("{} ({})", object.name, field.type_name),
    };
    let mut result = None;
    let button = Button::new(text)
        .fill(theme::INPUT)
        .truncate()
        .min_size(egui::vec2(ui.available_width(), 0.0));
    let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        theme::style_menu(ui);
        ui.set_min_width(180.0);
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            if theme::menu_item(ui, "None", current.is_none()).clicked() {
                result = Some(Value::Null);
                ui.close();
            }
            for id in scene.descendants(None) {
                let Some(object) = scene.object(id).filter(|_| field.accepts(scene, id)) else {
                    continue;
                };
                ui.push_id(id, |ui| {
                    if theme::menu_item(ui, &object.name, current == Some(id)).clicked() {
                        result = Some(object_reference(id));
                        ui.close();
                    }
                });
            }
        });
    });
    if let Some(dragged) = response.dnd_hover_payload::<ObjectId>()
        && field.accepts(scene, *dragged)
    {
        let stroke = egui::Stroke::new(1.5, theme::SELECTION_OUTLINE);
        ui.painter()
            .rect_stroke(response.rect, 2.0, stroke, egui::StrokeKind::Inside);
        if response.dnd_release_payload::<ObjectId>().is_some() {
            result = Some(object_reference(*dragged));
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
