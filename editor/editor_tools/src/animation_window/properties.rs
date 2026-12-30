//! The menu that adds properties to a clip.

use egui::{Button, Popup, Rect, ScrollArea, Ui};
use engine_editor::{
    SceneEditor, component_icon,
    engine_assets::animation::{OBJECT, Property, SCRIPT_PREFIX},
    engine_scene::{
        ObjectId,
        animation::{
            AnimatedField, FieldKind, FieldValue, animated_values, path_below, script_values,
        },
    },
    theme::{self, icons, kind},
};

use super::object_name;
use crate::{preset_ui::target_title, reflect_ui::readable};

/// A property that was chosen: the object, the component and the name.
pub type Chosen = (ObjectId, String, String);

/// The button below the properties, with the menu. Returns whether the menu is open and what
/// was chosen.
pub fn add_button(ui: &mut Ui, rect: Rect, contents: Contents) -> (bool, Option<Chosen>) {
    let button = ui.put(rect, Button::new("Add Property"));
    let mut chosen = None;
    let popup = Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(280.0);
            chosen = contents.show(ui);
        });
    (popup.is_some() || button.clicked(), chosen)
}

/// What the menu shows: components with their properties.
#[derive(Clone, Default)]
pub struct Contents {
    title: String,
    object: Option<ObjectId>,
    /// The id, the title and the names of the fields.
    components: Vec<(String, String, Vec<String>)>,
}

impl Contents {
    /// The properties of an object that the clip does not have yet.
    pub fn new(scene: &SceneEditor, root: ObjectId, object: ObjectId) -> Self {
        let Some(session) = scene.animation() else {
            return Self::default();
        };
        let Some(path) = path_below(scene.scene(), root, object) else {
            return Self::default();
        };
        let clip = session.clip();
        let mut components = Vec::new();
        for (component, fields) in all_values(scene, object) {
            let mut names: Vec<String> = Vec::new();
            for (field, _) in fields {
                let target = Property::new(&path, &component, &field.path);
                let is_used = clip.curves.iter().any(|track| track.target == target)
                    || clip.values.iter().any(|track| track.target == target);
                let name = group_name(&field);
                if !is_used && !names.contains(&name) {
                    names.push(name);
                }
            }
            if !names.is_empty() {
                let title = if component == OBJECT {
                    "Object".to_owned()
                } else {
                    target_title(scene, &component)
                };
                components.push((component, title, names));
            }
        }
        Self {
            title: object_name(scene.scene(), object),
            object: Some(object),
            components,
        }
    }

    fn show(self, ui: &mut Ui) -> Option<Chosen> {
        let mut chosen = None;
        ui.label(theme::title(&self.title));
        ui.weak("Select another object to animate that one.");
        ui.add_space(4.0);
        // The least height makes the menu open above the button if there is no room below it.
        let height = (ui.ctx().content_rect().height() * 0.4).min(340.0);
        let list = ScrollArea::vertical()
            .auto_shrink([false, true])
            .min_scrolled_height(height)
            .max_height(height);
        list.show(ui, |ui| {
            theme::style_menu(ui);
            for (component, title, names) in self.components {
                let (icon, color) = if component.starts_with(SCRIPT_PREFIX) {
                    (icons::SCRIPT, kind::SCRIPT)
                } else if component == OBJECT {
                    (icons::OBJECT, kind::NEUTRAL)
                } else {
                    component_icon(&component)
                };
                egui::CollapsingHeader::new(&title)
                    .id_salt(&component)
                    .default_open(component == "engine.transform")
                    .show(ui, |ui| {
                        for name in names {
                            let text = readable(&name);
                            if theme::menu_entry(ui, icon, color, &text).clicked()
                                && let Some(object) = self.object
                            {
                                chosen = Some((object, component.clone(), name));
                                ui.close();
                            }
                        }
                    });
            }
        });
        chosen
    }
}

/// All values of an object, also those of scripts that are as in the code.
fn all_values(
    scene: &SceneEditor,
    id: ObjectId,
) -> Vec<(String, Vec<(AnimatedField, FieldValue)>)> {
    let mut values = animated_values(scene.scene(), id);
    values.retain(|(component, _)| !component.starts_with(SCRIPT_PREFIX));
    for script in scene.scene().scripts(id) {
        let Some(class) = scene.scripting().class(&script.class) else {
            continue;
        };
        let mut fields = Vec::new();
        for field in &class.fields {
            let value = script.values.get(&field.name).unwrap_or(&field.default);
            script_values(&field.name, value, &mut fields);
        }
        if !fields.is_empty() {
            values.push((format!("{SCRIPT_PREFIX}{}", script.class), fields));
        }
    }
    values
}

/// Parts such as those of a position are added together.
fn group_name(field: &AnimatedField) -> String {
    match field.path.rsplit_once('.') {
        Some((name, part)) if part.len() == 1 => name.to_owned(),
        _ => field.path.clone(),
    }
}

/// Adds keys with the current values of a property.
pub fn add(scene: &mut SceneEditor, (object, component, name): Chosen) {
    let Some(root) = scene.animation().and_then(|session| session.root()) else {
        return;
    };
    let Some(path) = path_below(scene.scene(), root, object) else {
        return;
    };
    let values = all_values(scene, object);
    let fields = values.into_iter().find(|(other, _)| *other == component);
    let Some(session) = scene.animation_mut() else {
        return;
    };
    let time = session.time;
    let is_new = session.clip().length() <= 0.0;
    for (field, value) in fields.into_iter().flat_map(|(_, fields)| fields) {
        if group_name(&field) != name {
            continue;
        }
        let target = Property::new(&path, &component, &field.path);
        session.time = 0.0;
        session.record(&target, &field.kind, &value, &value);
        // Something to change at the end of a new clip.
        if is_new && field.kind == FieldKind::Number {
            session.time = 1.0;
            session.record(&target, &field.kind, &value, &value);
        }
    }
    session.time = time;
}
