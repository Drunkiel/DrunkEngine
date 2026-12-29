use egui::Ui;
use engine_scene::{
    engine_assets::BuiltinSprite,
    mesh::PrimitiveMesh,
    templates::{ObjectTemplate, UiTemplate},
};

use crate::theme;

/// Adds menu items for creating objects. Returns the one that was clicked.
/// Used by the GameObject menu, and by context menus.
pub fn object_menu(ui: &mut Ui) -> Option<ObjectTemplate> {
    theme::style_menu(ui);
    let mut chosen = None;
    let mut item = |ui: &mut Ui, title: &str, template: ObjectTemplate| {
        if theme::menu_item(ui, title, false).clicked() {
            chosen = Some(template);
            ui.close();
        }
    };
    item(ui, "Create Empty", ObjectTemplate::Empty);
    ui.menu_button("3D Object", |ui| {
        theme::style_menu(ui);
        for mesh in PrimitiveMesh::ALL {
            let template = ObjectTemplate::Mesh(mesh);
            item(ui, template.name(), template);
        }
    });
    ui.menu_button("2D Object", |ui| {
        theme::style_menu(ui);
        for sprite in BuiltinSprite::ALL_SHAPES {
            let template = ObjectTemplate::Sprite(sprite);
            item(ui, template.name(), template);
        }
    });
    ui.menu_button("UI", |ui| {
        theme::style_menu(ui);
        for element in UiTemplate::ALL {
            let template = ObjectTemplate::Ui(element);
            item(ui, template.name(), template);
        }
    });
    ui.menu_button("Light", |ui| {
        theme::style_menu(ui);
        let template = ObjectTemplate::DirectionalLight;
        item(ui, template.name(), template);
    });
    item(ui, ObjectTemplate::Camera.name(), ObjectTemplate::Camera);
    chosen
}
