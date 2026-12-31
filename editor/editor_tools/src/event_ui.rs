//! Lists of methods that buttons and other controls call, in the Inspector.

use egui::{Align, Frame, Layout, Ui, vec2};
use engine_editor::{
    SceneEditor,
    engine_scene::{
        ObjectId, ObjectReference, Scene,
        bevy_reflect::ReflectMut,
        ui::{
            BUTTON, DROPDOWN, EventArgument, EventCall, EventCalls, INPUT_FIELD, SCROLLBAR, SLIDER,
            TOGGLE,
        },
    },
    engine_scripting::{MethodParameter, ScriptClass},
    theme::{self, icons, kind},
};

use crate::{asset_fields::picker_button, reflect_ui::Mixed, script_ui};

/// The field with the methods for the end of writing.
const END_EDIT: &str = "on_end_edit";

/// The type of the value of a control.
type ValueParameter = Option<MethodParameter>;

/// Shows the methods that a component calls, if it calls any.
pub fn show(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    objects: &[ObjectId],
    component: &str,
    mixed: &Mixed,
) {
    let changed = "on_value_changed";
    let parts: &[(&str, &str, ValueParameter)] = match component {
        BUTTON => &[("on_click", "On Click ()", None)],
        SLIDER | SCROLLBAR => &[(
            changed,
            "On Value Changed (float)",
            Some(MethodParameter::Number),
        )],
        TOGGLE => &[(
            changed,
            "On Value Changed (bool)",
            Some(MethodParameter::Bool),
        )],
        DROPDOWN => &[(
            changed,
            "On Value Changed (int)",
            Some(MethodParameter::Integer),
        )],
        INPUT_FIELD => &[
            (
                changed,
                "On Value Changed (string)",
                Some(MethodParameter::Text),
            ),
            (
                END_EDIT,
                "On End Edit (string)",
                Some(MethodParameter::Text),
            ),
        ],
        _ => return,
    };
    for (field, title, value) in parts {
        ui.push_id(field, |ui| {
            event(ui, scene, objects, component, (field, title, *value), mixed);
        });
    }
}

/// The methods for one event.
fn event(
    ui: &mut Ui,
    scene: &mut SceneEditor,
    objects: &[ObjectId],
    component: &str,
    (field, title, value): (&str, &str, ValueParameter),
    mixed: &Mixed,
) {
    let calls = objects.last().and_then(|id| {
        let mut calls = None;
        // Only read here.
        with_calls(scene.scene_mut(), *id, component, field, |current| {
            calls = Some(current.clone());
            false
        });
        calls
    });
    let Some(mut calls) = calls else {
        return;
    };
    ui.add_space(4.0);
    let frame = Frame::new()
        .fill(theme::ROW_ALTERNATE)
        .corner_radius(theme::CORNER)
        .inner_margin(8.0);
    let changed = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title(title));
        if mixed.contains(field) {
            ui.weak("The selected objects call different methods. Changes replace all of them.");
        }
        list(ui, scene, &mut calls, value)
    });
    if changed.inner {
        for id in objects {
            with_calls(scene.scene_mut(), *id, component, field, |current| {
                current.clone_from(&calls);
                true
            });
        }
    }
}

/// Changes the methods of an event. `edit` returns whether it has changed something.
fn with_calls(
    scene: &mut Scene,
    id: ObjectId,
    component: &str,
    field: &str,
    mut edit: impl FnMut(&mut EventCalls) -> bool,
) {
    scene.edit_reflected(id, component, |value| {
        let value = value.as_partial_reflect_mut();
        let ReflectMut::Struct(value) = value.reflect_mut() else {
            return false;
        };
        let calls = value.field_mut(field);
        let calls = calls.and_then(|calls| calls.try_downcast_mut::<EventCalls>());
        calls.is_some_and(&mut edit)
    });
}

/// Returns whether the user has changed something.
fn list(ui: &mut Ui, scene: &SceneEditor, calls: &mut EventCalls, value: ValueParameter) -> bool {
    let mut changed = false;
    let mut removed = None;
    if calls.0.is_empty() {
        ui.weak("List is empty");
    }
    for (index, call) in calls.0.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                let width = ui.available_width() - 34.0;
                ui.allocate_ui(vec2(width, 0.0), |ui| {
                    ui.vertical(|ui| changed |= call_rows(ui, scene, call, value));
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if theme::icon_button(ui, icons::TRASH, "Remove").clicked() {
                        removed = Some(index);
                    }
                });
            });
            ui.separator();
        });
    }
    if let Some(index) = removed {
        calls.0.remove(index);
        changed = true;
    }
    if theme::icon_button(ui, icons::PLUS, "Call another method").clicked() {
        // Usually the methods are on the same object.
        let target = calls.0.last().map(|call| call.target).unwrap_or_default();
        calls.0.push(EventCall {
            target,
            ..Default::default()
        });
        changed = true;
    }
    changed
}

/// The object, the method and the value.
fn call_rows(
    ui: &mut Ui,
    scene: &SceneEditor,
    call: &mut EventCall,
    value: ValueParameter,
) -> bool {
    let mut changed = false;
    let target = call.target.get();
    let any = |_: ObjectId| true;
    if let Some(chosen) =
        script_ui::object_field(ui, scene.scene(), "GameObject", target, false, any)
    {
        call.target = ObjectReference::new(chosen);
        changed = true;
    }
    let text = if call.method.is_empty() {
        "No Function".to_owned()
    } else if is_known(scene, call) {
        format!("{}.{}", short_name(&call.class), call.method)
    } else {
        format!("Missing {}.{}", short_name(&call.class), call.method)
    };
    ui.add_enabled_ui(call.target.get().is_some(), |ui| {
        picker_button(ui, (icons::EVENT, kind::UI), &text, |ui, search| {
            if let Some(chosen) = method_list(ui, scene, call, value, search) {
                *call = chosen;
                changed = true;
                ui.close();
            }
        });
    });
    changed | argument_row(ui, &mut call.argument)
}

fn argument_row(ui: &mut Ui, argument: &mut EventArgument) -> bool {
    match argument {
        EventArgument::None => false,
        EventArgument::Value => {
            ui.weak("with the current value");
            false
        }
        EventArgument::Bool(value) => theme::checkbox(ui, value, "Value", false).changed(),
        EventArgument::Integer(value) => ui.add(egui::DragValue::new(value).speed(0.1)).changed(),
        EventArgument::Number(value) => ui.add(egui::DragValue::new(value).speed(0.02)).changed(),
        EventArgument::Text(value) => {
            let edit = egui::TextEdit::singleline(value).desired_width(f32::INFINITY);
            ui.add(edit).changed()
        }
    }
}

/// The classes of scripts that the target of a call has.
fn classes<'a>(scene: &'a SceneEditor, call: &EventCall) -> Vec<&'a ScriptClass> {
    let Some(target) = call.target.get() else {
        return Vec::new();
    };
    let scripts = scene.scene().scripts(target).iter();
    scripts
        .filter_map(|script| scene.scripting().class(&script.class))
        .collect()
}

fn is_known(scene: &SceneEditor, call: &EventCall) -> bool {
    call.class == EventCall::GAME_OBJECT
        || classes(scene, call).iter().any(|class| {
            class.name == call.class && class.methods.iter().any(|m| m.name == call.method)
        })
}

fn short_name(class: &str) -> &str {
    class.rsplit(['.', '+']).next().unwrap_or(class)
}

/// Returns the call with another method if the user has chosen one.
fn method_list(
    ui: &mut Ui,
    scene: &SceneEditor,
    call: &EventCall,
    value: ValueParameter,
    search: &str,
) -> Option<EventCall> {
    let mut chosen = None;
    let mut item = |ui: &mut Ui, class: &str, method: &str, argument: EventArgument| {
        let parameter = match argument {
            EventArgument::None => "",
            EventArgument::Value => "current value",
            EventArgument::Bool(_) => "bool",
            EventArgument::Integer(_) => "int",
            EventArgument::Number(_) => "float",
            EventArgument::Text(_) => "string",
        };
        let title = format!("{}.{method} ({parameter})", short_name(class));
        let is_current = call.class == class
            && call.method == method
            && std::mem::discriminant(&call.argument) == std::mem::discriminant(&argument);
        if title.to_lowercase().contains(search)
            && theme::menu_item(ui, &title, is_current).clicked()
        {
            chosen = Some(EventCall {
                target: call.target,
                class: class.to_owned(),
                method: method.to_owned(),
                argument,
            });
        }
    };
    let classes = classes(scene, call);
    egui::ScrollArea::vertical()
        .max_height(300.0)
        .show(ui, |ui| {
            for class in &classes {
                for method in &class.methods {
                    // The value of the control first, as it is wanted more often.
                    if value == Some(method.parameter) {
                        item(ui, &class.name, &method.name, EventArgument::Value);
                    }
                    let argument = match method.parameter {
                        MethodParameter::None => EventArgument::None,
                        MethodParameter::Bool => EventArgument::Bool(false),
                        MethodParameter::Integer => EventArgument::Integer(0),
                        MethodParameter::Number => EventArgument::Number(0.0),
                        MethodParameter::Text => EventArgument::Text(String::new()),
                    };
                    item(ui, &class.name, &method.name, argument);
                }
            }
            if value == Some(MethodParameter::Bool) {
                item(
                    ui,
                    EventCall::GAME_OBJECT,
                    "SetActive",
                    EventArgument::Value,
                );
            }
            let argument = EventArgument::Bool(false);
            item(ui, EventCall::GAME_OBJECT, "SetActive", argument);
            if classes.is_empty() {
                ui.weak("Public methods of scripts on the object\nappear here.");
            }
        });
    chosen
}
