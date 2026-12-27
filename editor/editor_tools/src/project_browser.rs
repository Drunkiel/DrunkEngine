use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use egui::{
    Align, Align2, Color32, FontId, Id, Key, Label, Layout, Panel, Rect, Response, RichText,
    ScrollArea, Sense, Ui, UiBuilder, pos2, vec2,
};
use engine_editor::{
    EditorCommand, EditorContext, EditorWindow,
    engine_project::{
        ProjectError,
        assets::{self, AssetEntry},
    },
    engine_scene::{ComponentRegistry, Scene, templates::default_scene},
    engine_scripting::script_template,
    theme,
};

use crate::{
    external,
    renaming::{Renaming, RenamingResult},
};

const TILE: egui::Vec2 = vec2(92.0, 88.0);
const ICON: f32 = 44.0;
/// Files can also be changed by other programs.
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

/// Shows the files in the `Assets` folder of the project.
#[derive(Default)]
pub struct ProjectBrowser {
    /// The `Assets` folder of the project this window shows.
    root: PathBuf,
    folder: PathBuf,
    entries: Vec<AssetEntry>,
    loaded_at: Option<Instant>,
    selected: Option<PathBuf>,
    renaming: Option<Renaming<PathBuf>>,
}

enum Action {
    Select(Option<PathBuf>),
    Show(PathBuf),
    Open(PathBuf),
    StartRenaming(PathBuf),
    Rename(PathBuf, String),
    Delete(PathBuf),
    CreateFolder,
    CreateScene,
    CreateScript,
}

impl EditorWindow for ProjectBrowser {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if ctx.project().is_none() {
            return;
        }
        ui.menu_button("+", |ui| {
            let mut actions = Vec::new();
            create_menu(ui, &mut actions);
            self.apply_all(actions, ctx);
        });
        // The path from `Assets` to the open folder.
        let mut shown = None;
        let below_root = self
            .folder
            .strip_prefix(&self.root)
            .unwrap_or(Path::new(""));
        let mut path = self.root.clone();
        if ui.button("Assets").clicked() {
            shown = Some(path.clone());
        }
        for part in below_root {
            path.push(part);
            ui.label("›");
            if ui.button(part.to_string_lossy()).clicked() {
                shown = Some(path.clone());
            }
        }
        if let Some(folder) = shown {
            self.show_folder(folder);
        }
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let Some(project) = ctx.project() else {
            ui.centered_and_justified(|ui| {
                ui.label("Create or open a project in the File menu to see its files.");
            });
            return;
        };
        let root = project.assets_folder();
        if self.root != root {
            self.root.clone_from(&root);
            self.show_folder(root);
        }
        self.refresh();
        ui.ctx().request_repaint_after(REFRESH_INTERVAL);

        let mut actions = Vec::new();
        if ctx.is_focused() && !ui.ctx().text_edit_focused() {
            self.read_keys(ui, &mut actions);
        }
        Panel::left("project_folders")
            .default_size(160.0)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        folder_tree(ui, &self.root, "Assets", 0, &self.folder, &mut actions);
                    });
            });
        ScrollArea::vertical()
            .id_salt("project_files")
            .auto_shrink([false, false])
            .show(ui, |ui| self.files(ui, &mut actions));
        self.apply_all(actions, ctx);
    }
}

impl ProjectBrowser {
    fn show_folder(&mut self, folder: PathBuf) {
        self.folder = folder;
        self.loaded_at = None;
        self.selected = None;
        self.renaming = None;
    }

    fn refresh(&mut self) {
        let now = Instant::now();
        if self
            .loaded_at
            .is_some_and(|time| now.duration_since(time) < REFRESH_INTERVAL)
        {
            return;
        }
        self.loaded_at = Some(now);
        // The folder may have been removed by another program.
        if !self.folder.is_dir() {
            self.folder.clone_from(&self.root);
        }
        self.entries = if self.folder.is_dir() {
            assets::list(&self.folder).unwrap_or_else(|error| {
                log::error!("could not list the files of the project: {error}");
                Vec::new()
            })
        } else {
            Vec::new()
        };
    }

    fn read_keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let Some(selected) = &self.selected else {
            return;
        };
        ui.input(|input| {
            if input.key_pressed(Key::Delete) {
                actions.push(Action::Delete(selected.clone()));
            }
            if input.key_pressed(Key::F2) {
                actions.push(Action::StartRenaming(selected.clone()));
            }
            if input.key_pressed(Key::Enter) {
                actions.push(Action::Open(selected.clone()));
            }
        });
    }

    fn files(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        // Behind the tiles, so that they get the clicks first.
        let area = ui.available_rect_before_wrap();
        let background = ui.interact(area, Id::new("project_background"), Sense::click());
        if background.clicked() {
            actions.push(Action::Select(None));
        }
        background.context_menu(|ui| create_menu(ui, actions));

        if self.entries.is_empty() {
            ui.weak("This folder is empty. Right-click to create something.");
        }
        let entries = std::mem::take(&mut self.entries);
        ui.horizontal_wrapped(|ui| {
            for entry in &entries {
                self.tile(ui, entry, actions);
            }
        });
        self.entries = entries;
    }

    fn tile(&mut self, ui: &mut Ui, entry: &AssetEntry, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(TILE, Sense::click());
        if self.selected.as_ref() == Some(&entry.path) {
            ui.painter().rect_filled(rect, 3.0, theme::HIGHLIGHT);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 3.0, theme::ROW_ALTERNATE);
        }
        let icon = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 8.0 + ICON / 2.0),
            vec2(ICON, ICON),
        );
        paint_icon(ui, icon, entry);

        let name_rect = Rect::from_min_max(
            pos2(rect.left() + 2.0, icon.bottom() + 6.0),
            rect.max - vec2(2.0, 4.0),
        );
        let name = display_name(entry);
        match &mut self.renaming {
            Some(renaming) if renaming.item == entry.path => {
                match renaming.show(ui, name_rect) {
                    RenamingResult::Continue => return,
                    RenamingResult::Cancel => {}
                    RenamingResult::Rename(new_name) => {
                        if new_name != name {
                            actions.push(Action::Rename(entry.path.clone(), new_name));
                        }
                    }
                }
                self.renaming = None;
            }
            _ => {
                let label = Label::new(RichText::new(&name).size(11.0))
                    .selectable(false)
                    .truncate();
                let layout = Layout::top_down(Align::Center);
                ui.new_child(UiBuilder::new().max_rect(name_rect).layout(layout))
                    .add(label);
            }
        }

        if response.clicked() || response.secondary_clicked() {
            actions.push(Action::Select(Some(entry.path.clone())));
        }
        if response.double_clicked() {
            actions.push(Action::Open(entry.path.clone()));
        }
        response.context_menu(|ui| entry_menu(ui, &entry.path, actions));
        response.on_hover_text(entry.file_name());
    }

    fn apply_all(&mut self, actions: Vec<Action>, ctx: &mut EditorContext<'_>) {
        for action in actions {
            if let Err(error) = self.apply(action, ctx) {
                log::error!("{error}");
            }
        }
    }

    fn apply(&mut self, action: Action, ctx: &mut EditorContext<'_>) -> Result<(), ProjectError> {
        match action {
            Action::Select(path) => self.selected = path,
            Action::Show(folder) => self.show_folder(folder),
            Action::Open(path) => {
                if path.is_dir() {
                    self.show_folder(path);
                } else if assets::is_scene(&path) {
                    ctx.send(EditorCommand::OpenScene(path));
                } else {
                    external::open(&path);
                }
            }
            Action::StartRenaming(path) => self.start_renaming(path),
            Action::Rename(path, name) => {
                let new_path = assets::rename(&path, &name)?;
                rename_class(&path, &new_path);
                ctx.scene_mut().file_moved(&path, &new_path);
                self.selected = Some(new_path);
                self.loaded_at = None;
            }
            Action::Delete(path) => {
                assets::delete(&path)?;
                log::info!("moved {} to the trash", path.display());
                self.selected = None;
                self.loaded_at = None;
            }
            Action::CreateFolder => {
                let path = assets::create_folder(&self.folder)?;
                self.start_renaming(path);
            }
            Action::CreateScene => {
                let path =
                    assets::unused_path(&self.folder, "New Scene", Some(assets::SCENE_EXTENSION));
                let registry: &std::sync::Arc<ComponentRegistry> = ctx.scene().scene().registry();
                let mut scene = Scene::new(registry.clone());
                default_scene(&mut scene);
                scene.snapshot().write(&path)?;
                self.start_renaming(path);
            }
            Action::CreateScript => {
                let path =
                    assets::unused_path(&self.folder, "NewScript", Some(assets::SCRIPT_EXTENSION));
                assets::write_text(&path, &script_template(&file_stem(&path)))?;
                self.start_renaming(path);
            }
        }
        Ok(())
    }

    fn start_renaming(&mut self, path: PathBuf) {
        let entry = AssetEntry {
            is_folder: path.is_dir(),
            path: path.clone(),
        };
        self.renaming = Some(Renaming::new(path.clone(), display_name(&entry)));
        self.selected = Some(path);
        self.loaded_at = None;
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Gives the class in a new script the name of its file. Scripts that the user has
/// changed stay as they are.
fn rename_class(old_path: &Path, new_path: &Path) {
    let is_script = new_path
        .extension()
        .is_some_and(|extension| extension == assets::SCRIPT_EXTENSION);
    if !is_script {
        return;
    }
    let is_unchanged = std::fs::read_to_string(new_path)
        .is_ok_and(|content| content == script_template(&file_stem(old_path)));
    if is_unchanged
        && let Err(error) = assets::write_text(new_path, &script_template(&file_stem(new_path)))
    {
        log::error!("{error}");
    }
}

/// Files are shown without their extension, as the icon tells what they are.
fn display_name(entry: &AssetEntry) -> String {
    if entry.is_folder {
        entry.file_name()
    } else {
        file_stem(&entry.path)
    }
}

fn create_menu(ui: &mut Ui, actions: &mut Vec<Action>) {
    theme::style_menu(ui);
    for (title, action) in [
        ("Create Folder", Action::CreateFolder),
        ("Create Scene", Action::CreateScene),
        ("Create C# Script", Action::CreateScript),
    ] {
        if theme::menu_item(ui, title, false).clicked() {
            actions.push(action);
            ui.close();
        }
    }
}

fn entry_menu(ui: &mut Ui, path: &Path, actions: &mut Vec<Action>) {
    theme::style_menu(ui);
    for (title, action) in [
        ("Open", Action::Open(path.to_owned())),
        ("Rename", Action::StartRenaming(path.to_owned())),
        ("Move to Trash", Action::Delete(path.to_owned())),
    ] {
        if theme::menu_item(ui, title, false).clicked() {
            actions.push(action);
            ui.close();
        }
    }
    ui.separator();
    create_menu(ui, actions);
}

/// A folder with the folders below it. Only those that contain the open folder
/// are expanded.
fn folder_tree(
    ui: &mut Ui,
    folder: &Path,
    name: &str,
    depth: usize,
    open: &Path,
    actions: &mut Vec<Action>,
) {
    let size = vec2(ui.available_width(), 18.0);
    let (rect, response): (Rect, Response) = ui.allocate_exact_size(size, Sense::click());
    if folder == open {
        ui.painter().rect_filled(rect, 0.0, theme::HIGHLIGHT);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::ROW_ALTERNATE);
    }
    let left = rect.left() + 4.0 + depth as f32 * 12.0;
    let icon = Rect::from_center_size(pos2(left + 6.0, rect.center().y), vec2(12.0, 12.0));
    paint_folder(ui, icon);
    ui.painter_at(rect).text(
        pos2(left + 17.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.0),
        theme::TEXT,
    );
    if response.clicked() {
        actions.push(Action::Show(folder.to_owned()));
    }
    if !open.starts_with(folder) {
        return;
    }
    for entry in assets::list(folder).unwrap_or_default() {
        if entry.is_folder {
            let name = entry.file_name();
            folder_tree(ui, &entry.path, &name, depth + 1, open, actions);
        }
    }
}

fn paint_icon(ui: &Ui, rect: Rect, entry: &AssetEntry) {
    if entry.is_folder {
        paint_folder(ui, rect);
        return;
    }
    // A sheet with the extension on it.
    let sheet = rect.shrink2(vec2(rect.width() * 0.14, 0.0));
    let painter = ui.painter();
    painter.rect_filled(sheet, 3.0, Color32::from_gray(0x5a));
    let band = Rect::from_min_max(pos2(sheet.left(), sheet.center().y), sheet.max);
    let color = if entry.is_scene() {
        theme::AXIS_Z
    } else {
        Color32::from_gray(0x4a)
    };
    painter.rect_filled(band, 3.0, color);
    let extension = entry
        .path
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_default();
    let extension: String = extension.chars().take(5).collect();
    painter.text(
        band.center(),
        Align2::CENTER_CENTER,
        extension,
        FontId::proportional(9.0),
        theme::TEXT_STRONG,
    );
}

fn paint_folder(ui: &Ui, rect: Rect) {
    let color = Color32::from_gray(0xb8);
    let rounding = rect.width() * 0.08;
    let point = |x: f32, y: f32| rect.min + vec2(rect.width() * x, rect.height() * y);
    let tab = Rect::from_min_max(point(0.05, 0.16), point(0.45, 0.4));
    let body = Rect::from_min_max(point(0.05, 0.26), point(0.95, 0.86));
    ui.painter().rect_filled(tab, rounding, color);
    ui.painter().rect_filled(body, rounding, color);
}
