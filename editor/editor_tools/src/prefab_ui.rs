//! Prefabs in the Inspector: the files, and what is different in their instances.

use std::{collections::HashSet, path::Path};

use egui::{Button, ScrollArea, Ui, vec2};
use engine_editor::{
    EditorCommand, EditorContext, PlayState, SceneEditor,
    engine_assets::AssetId,
    engine_scene::{ObjectId, prefabs::Difference},
    theme::{self, icons, kind},
};

/// What is different in the instance that the Inspector shows. Finding it takes too long for
/// every frame.
#[derive(Default)]
pub struct InstanceInspector {
    /// The instance and the revision of the scene.
    key: Option<(ObjectId, u64)>,
    differences: Vec<Shown>,
}

struct Shown {
    difference: Difference,
    object: String,
    title: String,
}

/// What the user wants to do. Needs more than the scene.
pub enum Request {
    Open(AssetId),
    ShowFile(AssetId),
}

impl InstanceInspector {
    /// A box with the prefab that an object comes from.
    pub fn show(&mut self, ui: &mut Ui, scene: &mut SceneEditor, id: ObjectId) -> Option<Request> {
        if scene.scene().is_missing_prefab(id) {
            let text = "The prefab of this object is missing. What was changed here is kept in \
                        the scene, and comes back with the file of the prefab.";
            theme::note(ui, icons::PREFAB, theme::WARNING, text);
            return None;
        }
        let link = scene.scene().prefab_link(id)?;
        self.update(scene, link.root);
        let prefab = scene.assets().prefab(link.prefab);
        let name = prefab.map(|prefab| prefab.name.clone());
        let mut request = None;
        theme::property(ui, "Prefab", |ui| {
            let Some(name) = name else {
                ui.colored_label(theme::WARNING, "The file does not exist any more");
                return;
            };
            ui.spacing_mut().item_spacing.x = 4.0;
            let buttons = 52.0;
            let width = (ui.available_width() - buttons - 4.0).max(40.0);
            let button = theme::reference_button(ui, &name).min_size(vec2(width, 0.0));
            let button = ui.add_sized(vec2(width, ui.spacing().interact_size.y), button);
            theme::reference_icon(ui, &button, icons::PREFAB, kind::PREFAB);
            if button.on_hover_text("Show the file").clicked() {
                request = Some(Request::ShowFile(link.prefab));
            }
            let open = ui.add_sized(
                vec2(buttons, ui.spacing().interact_size.y),
                Button::new("Open"),
            );
            if open.on_hover_text("Edit the prefab").clicked() {
                request = Some(Request::Open(link.prefab));
            }
        });
        if link.root != id {
            let root = scene
                .scene()
                .object(link.root)
                .map(|root| root.name.clone());
            theme::property(ui, "Part of", |ui| {
                if ui.button(root.unwrap_or_default()).clicked() {
                    scene.select(Some(link.root));
                }
            });
        }
        if scene.play_state() == PlayState::Stopped {
            self.changes(ui, scene, link.root);
        }
        request
    }

    /// Components and scripts of an object that are not as in the prefab, as the starts of
    /// paths in [`Difference`].
    pub fn changed_parts(&self, id: ObjectId) -> HashSet<String> {
        let paths = self
            .differences
            .iter()
            .filter_map(|shown| match &shown.difference {
                Difference::Value { object, path } if *object == id => Some(path),
                _ => None,
            });
        paths
            .filter_map(|path| {
                let mut parts = path.split('/');
                Some(format!("{}/{}", parts.next()?, parts.next()?))
            })
            .collect()
    }

    pub fn clear(&mut self) {
        self.key = None;
        self.differences.clear();
    }

    fn update(&mut self, scene: &SceneEditor, root: ObjectId) {
        if scene.play_state() != PlayState::Stopped {
            self.clear();
            return;
        }
        let key = Some((root, scene.scene().revision()));
        if self.key == key {
            return;
        }
        self.key = key;
        let scene = scene.scene();
        let describe = |difference: Difference| {
            let (object, title) = scene.describe_difference(root, &difference);
            Shown {
                difference,
                object,
                title,
            }
        };
        let differences = scene.prefab_differences(root);
        self.differences = differences.into_iter().map(describe).collect();
    }

    /// A list with buttons for all differences of an instance.
    fn changes(&self, ui: &mut Ui, scene: &mut SceneEditor, root: ObjectId) {
        let mut applied: Vec<Difference> = Vec::new();
        let mut reverted: Vec<Difference> = Vec::new();
        let all = || {
            self.differences
                .iter()
                .map(|shown| shown.difference.clone())
        };
        theme::property(ui, "Changes", |ui| {
            if self.differences.is_empty() {
                ui.weak("None. It is like the prefab.");
                return;
            }
            let text = match self.differences.len() {
                1 => "1 change".to_owned(),
                count => format!("{count} changes"),
            };
            let button = theme::reference_button(ui, &text);
            egui::containers::menu::MenuButton::from_button(button)
                .config(
                    egui::containers::menu::MenuConfig::new()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                )
                .ui(ui, |ui| {
                    ui.set_width(380.0);
                    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for (index, shown) in self.differences.iter().enumerate() {
                            ui.push_id(index, |ui| {
                                let [apply, revert] = difference_row(ui, shown);
                                if apply {
                                    applied.push(shown.difference.clone());
                                }
                                if revert {
                                    reverted.push(shown.difference.clone());
                                }
                            });
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        let hint = "Change the prefab, and with it all other instances. This \
                                    cannot be undone.";
                        if ui.button("Apply All").on_hover_text(hint).clicked() {
                            applied.extend(all());
                            ui.close();
                        }
                        let hint = "Make this instance like the prefab again";
                        if ui.button("Revert All").on_hover_text(hint).clicked() {
                            reverted.extend(all());
                            ui.close();
                        }
                    });
                });
        });
        if !applied.is_empty()
            && let Err(error) = scene.apply_instance(root, &applied)
        {
            log::error!("could not write the prefab: {error}");
        }
        if !reverted.is_empty() {
            scene.revert_instance(root, &reverted);
        }
    }
}

/// Returns whether to apply and whether to revert the difference.
fn difference_row(ui: &mut Ui, shown: &Shown) -> [bool; 2] {
    let mut result = [false; 2];
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            result[1] = ui.button("Revert").clicked();
            result[0] = ui.button("Apply").clicked();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.strong(&shown.object);
                ui.add(egui::Label::new(&shown.title).truncate());
            });
        });
    });
    result
}

/// The page for a file with a prefab.
pub fn file(ui: &mut Ui, ctx: &mut EditorContext<'_>, path: &Path) {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    theme::item_header(ui, icons::PREFAB, kind::PREFAB, &name);
    let Some(prefab) = ctx.scene().assets().prefab_at(path).cloned() else {
        ui.weak("The file cannot be read. The Console says why.");
        return;
    };
    let base = ctx.scene_mut().scene_mut().prefab_base(prefab.id);
    let base = base.map(|base| ctx.scene().assets().prefab(base).cloned());
    if let Some(base) = base {
        theme::property(ui, "Variant of", |ui| match base {
            Some(base) => {
                let button = ui.add(theme::reference_button(ui, &base.name));
                theme::reference_icon(ui, &button, icons::PREFAB, kind::PREFAB);
                if button.clicked() {
                    ctx.scene_mut().select_asset(Some(base.path.clone()));
                }
            }
            None => {
                ui.colored_label(theme::WARNING, "A prefab that is missing");
            }
        });
    }
    ui.add_space(theme::SPACE);
    ui.horizontal(|ui| {
        if ui.button("Open Prefab").clicked() {
            ctx.send(EditorCommand::OpenPrefab(path.to_owned()));
        }
        let hint = "A prefab that is like this one, except for what you change in it";
        if ui.button("Create Variant").on_hover_text(hint).clicked() {
            create_variant(ctx, prefab.id);
        }
    });
    ui.add_space(theme::SPACE);
    ui.weak(
        "Drag the file into the scene to add an instance. Changes of the prefab change all \
         instances, except for what was changed in them.",
    );
}

/// Makes a variant next to the file and selects it.
pub fn create_variant(ctx: &mut EditorContext<'_>, base: AssetId) {
    match ctx.scene_mut().create_variant(base) {
        Ok(Some(path)) => ctx.scene_mut().select_asset(Some(path)),
        Ok(None) => {}
        Err(error) => log::error!("could not write the prefab: {error}"),
    }
}
