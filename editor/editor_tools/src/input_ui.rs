//! Files with input actions and the Player Input component in the Inspector.

use std::path::Path;

use egui::{ComboBox, Ui};
use engine_editor::{
    EditorContext, SceneEditor,
    engine_input::ActionAsset,
    engine_scene::{
        ObjectId,
        input::{NotificationBehavior, PlayerInput},
    },
    theme::{self, icons, kind},
};

use crate::{
    INPUT_ACTIONS_ID, asset_fields,
    reflect_ui::{self, Mixed},
};

/// What is in a file with input actions.
pub fn file(ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    theme::item_header(ui, icons::INPUT, kind::INPUT, &name);
    if ui.button("Edit Actions").clicked() {
        ctx.open_window(INPUT_ACTIONS_ID);
    }
    ui.add_space(6.0);
    let Some(file) = ctx.scene().assets().input_actions_at(path) else {
        return;
    };
    match ActionAsset::parse(&file.text) {
        Ok(asset) => {
            for map in &asset.maps {
                theme::group_title(ui, &map.name);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for action in &map.actions {
                        let (icon, color) = (icons::EVENT, kind::INPUT);
                        theme::list_row(ui, icon, color, &action.name, 0, false);
                    }
                });
            }
            ui.add_space(6.0);
            ui.weak("Scripts can use a class with the name of the file.");
        }
        Err(error) => {
            ui.colored_label(theme::ERROR, format!("The file has errors: {error}"));
        }
    }
}

/// The fields of the component, with a list of the maps in the chosen file.
pub fn player_input(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], mixed: &Mixed) {
    let shown = objects.last();
    let shown = shown.and_then(|id| scene.scene().component::<PlayerInput>(*id));
    let Some(player) = shown.cloned() else {
        return;
    };
    let edit = |scene: &mut SceneEditor, change: &dyn Fn(&mut PlayerInput)| {
        for id in objects {
            scene
                .scene_mut()
                .edit_component(*id, |player: &mut PlayerInput| change(player));
        }
    };

    let mut chosen = None;
    theme::property(ui, "Actions", |ui| {
        let is_mixed = mixed.contains("actions");
        chosen = asset_fields::input_actions_field(ui, scene.assets(), player.actions, is_mixed);
    });
    if let Some(actions) = chosen {
        edit(scene, &|player| {
            player.actions = actions;
            player.default_map.clear();
        });
    }

    let maps: Vec<String> = scene
        .assets()
        .input_actions(player.actions.0)
        .and_then(|file| ActionAsset::parse(&file.text).ok())
        .map(|asset| asset.maps.into_iter().map(|map| map.name).collect())
        .unwrap_or_default();
    let first = maps.first().map_or("None", String::as_str);
    let first = format!("First ({first})");
    let current = match player.default_map.as_str() {
        _ if mixed.contains("default_map") => theme::MIXED.to_owned(),
        "" => first.clone(),
        name if maps.iter().any(|map| map == name) => name.to_owned(),
        name => format!("{name} (missing)"),
    };
    let mut chosen = None;
    theme::property(ui, "Default Map", |ui| {
        ComboBox::from_id_salt("default_map")
            .selected_text(current)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                let is_first = player.default_map.is_empty();
                if ui.selectable_label(is_first, first).clicked() {
                    chosen = Some(String::new());
                }
                for map in &maps {
                    if ui
                        .selectable_label(*map == player.default_map, map)
                        .clicked()
                    {
                        chosen = Some(map.clone());
                    }
                }
            });
    });
    if let Some(map) = chosen {
        edit(scene, &|player| player.default_map.clone_from(&map));
    }

    const BEHAVIORS: [(NotificationBehavior, &str); 2] = [
        (NotificationBehavior::SendMessages, "Send Messages"),
        (
            NotificationBehavior::BroadcastMessages,
            "Broadcast Messages",
        ),
    ];
    let current = BEHAVIORS
        .iter()
        .find(|(behavior, _)| *behavior == player.notification_behavior)
        .map_or("", |(_, name)| name);
    let names = BEHAVIORS.iter().map(|(_, name)| *name);
    let is_mixed = mixed.contains("notification_behavior");
    if let Some(name) = reflect_ui::choice_row(ui, "Behavior", current, names, is_mixed)
        && let Some((behavior, _)) = BEHAVIORS.iter().find(|(_, own)| *own == name)
    {
        edit(scene, &|player| player.notification_behavior = *behavior);
    }

    let map = maps.iter().find(|map| **map == player.default_map);
    if let Some(map) = map.or(maps.first())
        && let Some(file) = scene.assets().input_actions(player.actions.0)
        && let Ok(asset) = ActionAsset::parse(&file.text)
        && let Some(map) = asset.map(map)
    {
        let methods: Vec<_> = map
            .actions
            .iter()
            .map(|action| format!("On{}", action.name.replace(' ', "")))
            .collect();
        ui.weak(format!("Calls {}", methods.join(", ")));
    }
}
