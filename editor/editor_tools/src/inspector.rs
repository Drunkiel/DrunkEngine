use egui::{
    Align, CollapsingHeader, Id, Layout, Popup, RichText, ScrollArea, TextEdit, Ui,
    collapsing_header::CollapsingState, vec2,
};
use engine_editor::{
    EditorContext, EditorWindow, SceneEditor,
    engine_scene::{ObjectId, components::Transform},
    theme,
};

use crate::{reflect_ui, script_ui};

/// Components that every object has and that cannot be removed.
const REQUIRED_COMPONENT: &str = "engine.transform";

/// Shows and changes the components of the selected object.
#[derive(Default)]
pub struct Inspector {
    search: String,
}

impl EditorWindow for Inspector {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let scene = ctx.scene_mut();
        let Some(id) = scene.selection() else {
            return;
        };
        // Controls keep their state per object, not per position in the window.
        ui.push_id(id, |ui| {
            header(ui, scene, id);
            ui.separator();
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for component in scene.scene().components(id) {
                        component_ui(ui, scene, id, component);
                        ui.separator();
                    }
                    for component in scene.scene().unused_components(id) {
                        unused_component_ui(ui, scene, id, &component);
                        ui.separator();
                    }
                    script_ui::scripts(ui, scene, id);
                    ui.add_space(4.0);
                    ui.vertical_centered(|ui| self.add_component(ui, scene, id));
                });
        });
    }
}

fn header(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId) {
    let Some(object) = scene.scene().object(id) else {
        return;
    };
    let (mut active, mut name) = (object.active, object.name.clone());
    ui.horizontal(|ui| {
        if ui
            .checkbox(&mut active, "")
            .on_hover_text("Active objects are drawn")
            .changed()
        {
            scene.scene_mut().set_active(id, active);
        }
        let field = TextEdit::singleline(&mut name).desired_width(f32::INFINITY);
        if ui.add(field).changed() {
            scene.scene_mut().set_name(id, &name);
        }
    });
}

fn component_ui(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId, component: &'static str) {
    let registry = scene.scene().registry().clone();
    let Some(info) = registry.get(component) else {
        return;
    };
    let state = CollapsingState::load_with_default_open(ui.ctx(), Id::new(component), true);
    let (_, title, _) = state
        .show_header(ui, |ui| {
            ui.label(RichText::new(info.name()).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("…", |ui| component_menu(ui, scene, id, component));
            });
        })
        .body_unindented(|ui| {
            if component == REQUIRED_COMPONENT {
                transform_ui(ui, scene, id);
            } else {
                scene.scene_mut().edit_reflected(id, component, |value| {
                    reflect_ui::fields(ui, value.as_partial_reflect_mut())
                });
            }
        });
    title
        .response
        .context_menu(|ui| component_menu(ui, scene, id, component));
}

fn component_menu(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId, component: &str) {
    theme::style_menu(ui);
    if theme::menu_item(ui, "Reset", false).clicked() {
        scene.scene_mut().add_component(id, component);
        ui.close();
    }
    ui.add_enabled_ui(component != REQUIRED_COMPONENT, |ui| {
        if theme::menu_item(ui, "Remove Component", false).clicked() {
            scene.scene_mut().remove_component(id, component);
            ui.close();
        }
    });
}

fn transform_ui(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId) {
    let Some(mut transform) = scene.scene().component::<Transform>(id).copied() else {
        return;
    };
    let mut changed = false;
    changed |= reflect_ui::vector(ui, "Position", transform.position.as_mut(), 0.05);
    changed |= reflect_ui::vector(ui, "Rotation", transform.rotation.as_mut(), 0.5);
    changed |= reflect_ui::vector(ui, "Scale", transform.scale.as_mut(), 0.02);
    if changed {
        scene
            .scene_mut()
            .edit_component(id, |value: &mut Transform| *value = transform);
    }
}

fn unused_component_ui(ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId, component: &str) {
    CollapsingHeader::new(RichText::new(component).color(theme::WARNING))
        .default_open(true)
        .show(ui, |ui| {
            ui.label(
                "This component cannot be used. Its plugin is missing, or the scene file \
                 has values that do not fit. It is kept when the scene is saved.",
            );
            if ui.button("Remove").clicked() {
                scene.scene_mut().remove_component(id, component);
            }
        });
}

impl Inspector {
    fn add_component(&mut self, ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId) {
        let button = ui.add_sized(vec2(200.0, 22.0), egui::Button::new("Add Component"));
        if button.clicked() {
            self.search.clear();
        }
        Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(200.0);
                let field = ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Search")
                        .desired_width(f32::INFINITY),
                );
                if button.clicked() {
                    field.request_focus();
                }
                theme::style_menu(ui);
                let registry = scene.scene().registry().clone();
                let present = scene.scene().components(id);
                let search = self.search.to_lowercase();
                ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    let mut is_empty = true;
                    let mut item = |ui: &mut Ui, name: &str| {
                        if !name.to_lowercase().contains(&search) {
                            return false;
                        }
                        is_empty = false;
                        let clicked = theme::menu_item(ui, name, false).clicked();
                        if clicked {
                            ui.close();
                        }
                        clicked
                    };
                    for info in registry.iter() {
                        if !present.contains(&info.id()) && item(ui, info.name()) {
                            scene.scene_mut().add_component(id, info.id());
                        }
                    }
                    let mut added = None;
                    for class in scene.scripting().classes() {
                        let scripts = scene.scene().scripts(id);
                        let is_present = scripts.iter().any(|script| script.class == class.name);
                        if !is_present && item(ui, &script_ui::title(&class.name)) {
                            added = Some(class.name.clone());
                        }
                    }
                    if let Some(class) = added {
                        scene.add_script(id, &class);
                    }
                    if is_empty {
                        ui.weak("No components found");
                    }
                });
            });
    }
}
