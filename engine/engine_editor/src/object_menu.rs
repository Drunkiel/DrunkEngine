use egui::Ui;
use engine_scene::{
    engine_assets::BuiltinSprite,
    mesh::PrimitiveMesh,
    templates::{ObjectTemplate, UiTemplate},
};

use crate::{
    object_icons::template_icon,
    theme::{self, icons, kind},
};

/// Adds menu items for creating objects. Returns the one that was clicked.
/// Used by the GameObject menu, and by context menus.
pub fn object_menu(ui: &mut Ui) -> Option<ObjectTemplate> {
    theme::style_menu(ui);
    let mut chosen = None;
    let mut item = |ui: &mut Ui, title: &str, template: ObjectTemplate| {
        let (icon, color) = template_icon(template);
        if theme::menu_entry(ui, icon, color, title).clicked() {
            chosen = Some(template);
            ui.close();
        }
    };
    item(ui, "Create Empty", ObjectTemplate::Empty);
    ui.separator();
    theme::submenu(ui, icons::MESH, kind::THREE_D, "3D Object", |ui| {
        for mesh in PrimitiveMesh::ALL {
            let template = ObjectTemplate::Mesh(mesh);
            item(ui, template.name(), template);
        }
    });
    theme::submenu(ui, icons::IMAGE, kind::TWO_D, "2D Object", |ui| {
        for sprite in BuiltinSprite::ALL_SHAPES {
            let template = ObjectTemplate::Sprite(sprite);
            item(ui, template.name(), template);
        }
        ui.separator();
        for template in [ObjectTemplate::StaticSprite, ObjectTemplate::DynamicSprite] {
            item(ui, template.name(), template);
        }
    });
    theme::submenu(ui, icons::CANVAS, kind::UI, "UI", |ui| {
        for element in UiTemplate::ALL {
            let template = ObjectTemplate::Ui(element);
            item(ui, template.name(), template);
        }
    });
    theme::submenu(ui, icons::LIGHT, kind::VIEW, "Light", |ui| {
        for template in [
            ObjectTemplate::DirectionalLight,
            ObjectTemplate::PointLight,
            ObjectTemplate::SpotLight,
            ObjectTemplate::Sky,
        ] {
            item(ui, template.name(), template);
        }
    });
    item(
        ui,
        ObjectTemplate::AudioSource.name(),
        ObjectTemplate::AudioSource,
    );
    item(ui, ObjectTemplate::Camera.name(), ObjectTemplate::Camera);
    chosen
}
