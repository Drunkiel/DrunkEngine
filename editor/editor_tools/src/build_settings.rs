use std::path::PathBuf;

use egui::{Button, ProgressBar, ScrollArea, TextEdit, Ui};
use engine_editor::{
    EditorCommand, EditorContext, EditorWindow,
    engine_build::Platform,
    engine_project::{
        Project,
        assets::is_scene,
        sections::{BuildScene, BuildSettings},
        storage,
    },
    theme::{self, icons, kind, property},
};

use crate::{
    PROJECT_SETTINGS_ID, external,
    settings_pages::{checkbox, note},
};

/// Turns the project into a game that runs without the editor.
#[derive(Default)]
pub struct BuildSettingsWindow;

impl EditorWindow for BuildSettingsWindow {
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let open_scene = ctx.scene().path().map(PathBuf::from);
        let is_prefab = ctx.scene().is_prefab_open();
        if ctx.project().is_none() {
            let text = "Create or open a project in the File menu to build its game.";
            theme::empty_state(ui, icons::MODEL, text);
            return;
        }
        let open_scene = open_scene.filter(|_| !is_prefab);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(project) = ctx.project() {
                    settings(ui, project, open_scene);
                }
                ui.add_space(theme::SPACE);
                build_controls(ui, ctx);
            });
    }
}

/// `open_scene` is the file of the open scene.
fn settings(ui: &mut Ui, project: &mut Project, open_scene: Option<PathBuf>) {
    let mut settings: BuildSettings = match project.settings.get() {
        Ok(settings) => settings,
        Err(error) => {
            ui.colored_label(theme::ERROR, error.to_string());
            return;
        }
    };
    let open_scene = open_scene.and_then(|path| project.scene_name(&path));
    let assets = project.assets_folder();
    theme::group_title(ui, "Scenes in the Game");
    scene_list(ui, &mut settings.scenes, |scene| {
        assets.join(scene).is_file()
    });
    ui.horizontal(|ui| {
        let is_listed = |path: &String| settings.scenes.iter().any(|scene| scene.path == *path);
        let new = open_scene.filter(|path| !is_listed(path));
        let add = ui.add_enabled(new.is_some(), Button::new("Add Open Scene"));
        if let Some(path) = new.filter(|_| add.clicked()) {
            settings.scenes.push(BuildScene {
                path,
                enabled: true,
            });
        }
        if ui.button("Add All Scenes").clicked() {
            let mut files = storage::files_in(&assets);
            files.retain(|path| is_scene(path));
            files.sort();
            for path in files.iter().filter_map(|path| project.scene_name(path)) {
                if !settings.scenes.iter().any(|scene| scene.path == path) {
                    settings.scenes.push(BuildScene {
                        path,
                        enabled: true,
                    });
                }
            }
        }
    });
    ui.add_space(theme::SPACE);
    theme::group_title(ui, "Game");
    property(ui, "Platform", |ui| {
        ui.label(Platform::CURRENT.name());
    });
    note(ui, "Games are built for the system that the editor runs on");
    property(ui, "Output Folder", |ui| {
        let edit = TextEdit::singleline(&mut settings.output_folder);
        ui.add(edit.desired_width(f32::INFINITY));
    });
    note(
        ui,
        "In the folder of the project, or anywhere with a whole path",
    );
    checkbox(ui, "Development Build", &mut settings.development);
    note(
        ui,
        "Builds faster and shows where errors in scripts are, but runs slower",
    );
    checkbox(ui, "Include .NET", &mut settings.include_dotnet);
    note(
        ui,
        "About 80 MB. Without it, players have to install .NET themselves",
    );
    if let Err(error) = project.settings.set(&settings) {
        log::error!("could not change project settings: {error}");
    }
}

fn scene_list(ui: &mut Ui, scenes: &mut Vec<BuildScene>, exists: impl Fn(&str) -> bool) {
    if scenes.is_empty() {
        ui.weak("None yet. The open scene is added when you build.");
    }
    let mut number = 0;
    let mut remove = None;
    let mut swap = None;
    let count = scenes.len();
    for (index, scene) in scenes.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                theme::checkbox(ui, &mut scene.enabled, "", false)
                    .on_hover_text("Whether the game contains it");
                let place = if scene.enabled {
                    number += 1;
                    (number - 1).to_string()
                } else {
                    "–".to_owned()
                };
                ui.add_sized([18.0, 20.0], egui::Label::new(place))
                    .on_hover_text("The number for SceneManager.LoadScene");
                theme::icon(ui, icons::SCENE, kind::TWO_D);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, icons::TRASH, "Remove from the list").clicked() {
                        remove = Some(index);
                    }
                    let up = ui.add_enabled(index > 0, Button::new("⏶").small());
                    if up.on_hover_text("Earlier").clicked() {
                        swap = Some((index, index - 1));
                    }
                    let down = ui.add_enabled(index + 1 < count, Button::new("⏷").small());
                    if down.on_hover_text("Later").clicked() {
                        swap = Some((index, index + 1));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if exists(&scene.path) {
                            ui.add(egui::Label::new(&scene.path).truncate());
                        } else {
                            let text = format!("{} (missing)", scene.path);
                            ui.colored_label(theme::ERROR, text);
                        }
                    });
                });
            });
        });
    }
    if let Some((a, b)) = swap {
        scenes.swap(a, b);
    }
    if let Some(index) = remove {
        scenes.remove(index);
    }
    if count > 0 {
        ui.weak("The game starts with number 0.");
    }
}

fn build_controls(ui: &mut Ui, ctx: &mut EditorContext<'_>) {
    if let Some(progress) = ctx.build().progress() {
        ui.add(ProgressBar::new(progress.fraction).text(progress.text));
        if ui.button("Cancel").clicked() {
            ctx.send(EditorCommand::CancelBuild);
        }
        return;
    }
    ui.horizontal(|ui| {
        if ui.button("Build").clicked() {
            ctx.send(EditorCommand::BuildGame { run: false });
        }
        if ui.button("Build And Run").clicked() {
            ctx.send(EditorCommand::BuildGame { run: true });
        }
        if ui.button("Player and Splash Screen…").clicked() {
            ctx.open_window(PROJECT_SETTINGS_ID);
        }
    });
    note(
        ui,
        "Saves the scene and the project first. The first build takes some minutes",
    );
    match ctx.build().last() {
        Some(Ok(game)) => {
            let text = format!(
                "Built in {:.0} s, {:.0} MB: {}",
                game.time.as_secs_f32(),
                game.size as f64 / 1e6,
                game.program.display()
            );
            theme::note(ui, icons::GAME, kind::PHYSICS, &text);
            if ui.button("Show in Folder").clicked()
                && let Some(folder) = game.program.parent()
            {
                external::open(folder);
            }
        }
        Some(Err(error)) => theme::note(ui, icons::CONSOLE, theme::ERROR, error),
        None => {}
    }
}
