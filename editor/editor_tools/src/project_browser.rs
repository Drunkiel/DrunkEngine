use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use egui::{
    Align, Align2, Color32, FontId, Frame, Id, Key, KeyboardShortcut, Label, LayerId, Layout,
    Margin, Modifiers, Order, Panel, Pos2, Rect, Response, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, pos2, vec2,
};
use engine_editor::{
    EditorCommand, EditorContext, EditorWindow,
    engine_assets::{
        AssetId, MaterialData, SpriteMode, TextureAsset,
        animation::{AnimationClip, ClipReference, ControllerData},
        is_audio, is_clip, is_controller, is_font, is_input_actions, is_material, is_model,
        is_prefab, is_preset,
    },
    engine_input::ActionAsset,
    engine_project::{
        ProjectError,
        assets::{self, AssetEntry},
    },
    engine_scene::{
        ComponentRegistry, ObjectId, Scene,
        assets::{Assets, InputActionsReference, MaterialReference, SpriteReference},
        templates::default_scene,
    },
    engine_scripting::script_template,
    theme::{
        self,
        icons::{self, Icon},
        kind,
    },
};

use crate::{
    ANIMATION_ID, ANIMATOR_ID, INPUT_ACTIONS_ID, SPRITE_EDITOR_ID,
    asset_fields::{
        DraggedClip, DraggedController, DraggedGroup, DraggedModel, DraggedPrefab, DraggedSound,
        material_color, released,
    },
    external,
    hierarchy::create_prefab,
    renaming::{Renaming, RenamingResult},
    thumbnails::{self, paint_sprite, paint_texture},
};

const TILE: egui::Vec2 = vec2(96.0, 92.0);
const ICON: f32 = 46.0;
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
    selection: Selection,
    /// The items of the folder in the order in which they are shown, and where.
    tiles: Vec<(Item, Rect)>,
    /// Where the user has started to draw a frame around items, and what was selected then.
    frame: Option<(Pos2, Vec<Item>)>,
    /// Files that are being dragged, to put them into a folder.
    dragged: Vec<PathBuf>,
    renaming: Option<Renaming<PathBuf>>,
    /// Images and models whose sprites and clips are shown.
    expanded: HashSet<PathBuf>,
}

/// Something that can be selected.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// Also a folder.
    File(PathBuf),
    /// One of several sprites in an image.
    Sprite(SpriteReference),
    /// An animation in a model.
    Clip(ClipReference),
}

/// The selected items. The one selected last is at the end.
#[derive(Default)]
struct Selection {
    items: Vec<Item>,
    /// Where a range begins that is selected with Shift.
    anchor: Option<Item>,
}

impl Selection {
    fn contains(&self, item: &Item) -> bool {
        self.items.contains(item)
    }

    fn set(&mut self, item: Item) {
        self.items = vec![item.clone()];
        self.anchor = Some(item);
    }

    fn clear(&mut self) {
        *self = Self::default();
    }

    /// The user has clicked an item. `order` are all of them.
    fn click(&mut self, item: Item, modifiers: Modifiers, order: &[(Item, Rect)]) {
        let position = |item: &Item| order.iter().position(|(other, _)| other == item);
        let anchor = self.anchor.as_ref().and_then(position);
        if modifiers.shift
            && let (Some(from), Some(to)) = (anchor, position(&item))
        {
            let range = from.min(to)..=from.max(to);
            let range = order[range].iter().map(|(item, _)| item.clone());
            if modifiers.command {
                let new: Vec<_> = range.filter(|item| !self.contains(item)).collect();
                self.items.extend(new);
            } else {
                self.items = range.collect();
            }
        } else if modifiers.command {
            if self.contains(&item) {
                self.items.retain(|other| *other != item);
            } else {
                self.items.push(item.clone());
            }
            self.anchor = Some(item);
        } else {
            self.set(item);
        }
    }

    /// The selected files and folders.
    fn files(&self) -> Vec<PathBuf> {
        let files = self.items.iter().filter_map(|item| match item {
            Item::File(path) => Some(path.clone()),
            _ => None,
        });
        files.collect()
    }
}

enum Action {
    /// The selection has changed.
    ShowSelection,
    /// Shows or hides the sprites of an image, or the clips of a model.
    Expand(PathBuf),
    EditSprites(PathBuf),
    Show(PathBuf),
    Open(PathBuf),
    /// An animation of a model.
    OpenClip(ClipReference),
    StartRenaming(PathBuf),
    Rename(PathBuf, String),
    /// Files and folders.
    Delete(Vec<PathBuf>),
    /// Puts files and folders into another folder.
    Move(Vec<PathBuf>, PathBuf),
    CreateFolder,
    CreateScene,
    CreateScript,
    CreateInputActions,
    CreateMaterial,
    CreateClip,
    CreateController,
    CreateVariant(AssetId),
    /// From an object that was dragged here.
    CreatePrefab(ObjectId),
}

impl EditorWindow for ProjectBrowser {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        if ctx.project().is_none() {
            return;
        }
        theme::icon_menu(ui, icons::PLUS, "Create a file or folder", |ui| {
            let mut actions = Vec::new();
            create_menu(ui, &mut actions);
            self.apply_all(actions, ctx);
        });
        theme::tool_separator(ui);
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
            let size = vec2(10.0, 10.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            icons::CHEVRON_RIGHT.paint(ui.painter(), rect, theme::TEXT_WEAK);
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
            let text = "Create or open a project in the File menu to see its files.";
            theme::empty_state(ui, icons::FOLDER, text);
            return;
        };
        let root = project.assets_folder();
        if self.root != root {
            self.root.clone_from(&root);
            self.show_folder(root);
        }
        self.refresh();
        ui.ctx().request_repaint_after(REFRESH_INTERVAL);

        let assets = ctx.scene().assets().clone();
        thumbnails::clean(ui.ctx(), &assets);
        let mut actions = Vec::new();
        if ctx.is_focused() && !ui.ctx().text_edit_focused() {
            self.read_keys(ui, &mut actions);
        }
        // On a darker ground than the files, so that it is clear where one ends and the
        // other begins.
        let sidebar = Frame::new()
            .fill(theme::SIDEBAR)
            .corner_radius(theme::CORNER)
            .inner_margin(Margin::same(4))
            .outer_margin(Margin {
                right: 8,
                ..Margin::ZERO
            });
        let folders = Panel::left("project_folders")
            .default_size(190.0)
            .show_separator_line(false)
            .frame(sidebar)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let root = self.root.clone();
                        self.folder_tree(ui, &root, "Assets", 0, &mut actions);
                    });
            });
        let folders = folders.response.rect;
        let line = Stroke::new(1.5, theme::DIVIDER);
        ui.painter()
            .vline(folders.right() - 4.0, folders.y_range(), line);
        ScrollArea::vertical()
            .id_salt("project_files")
            .auto_shrink([false, false])
            .show(ui, |ui| self.files(ui, &assets, &mut actions));
        if !ui.input(|input| input.pointer.any_down()) {
            self.dragged.clear();
        }
        self.apply_all(actions, ctx);
    }
}

impl ProjectBrowser {
    fn show_folder(&mut self, folder: PathBuf) {
        self.folder = folder;
        self.loaded_at = None;
        self.selection.clear();
        self.frame = None;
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

    fn read_keys(&mut self, ui: &Ui, actions: &mut Vec<Action>) {
        let select_all = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);
        if ui.input_mut(|input| input.consume_shortcut(&select_all)) {
            self.selection.items = self.tiles.iter().map(|(item, _)| item.clone()).collect();
            actions.push(Action::ShowSelection);
        }
        if ui.input(|input| input.key_pressed(Key::Escape)) && !self.selection.items.is_empty() {
            self.selection.clear();
            actions.push(Action::ShowSelection);
        }
        let files = self.selection.files();
        let Some(last) = files.last().cloned() else {
            return;
        };
        ui.input(|input| {
            if input.key_pressed(Key::Delete) {
                actions.push(Action::Delete(files));
            }
            if input.key_pressed(Key::F2) {
                actions.push(Action::StartRenaming(last.clone()));
            }
            if input.key_pressed(Key::Enter) {
                actions.push(Action::Open(last));
            }
        });
    }

    /// Selects everything in the frame that the user draws with the mouse.
    fn select_in_frame(&mut self, ui: &Ui, background: &Response, actions: &mut Vec<Action>) {
        if background.drag_started()
            && let Some(start) = ui.input(|input| input.pointer.press_origin())
        {
            let keep = ui.input(|input| input.modifiers.command || input.modifiers.shift);
            let before = if keep {
                self.selection.items.clone()
            } else {
                Vec::new()
            };
            // From here on in the coordinates of the contents, which can be scrolled.
            self.frame = Some((start - background.rect.min.to_vec2(), before));
        }
        let Some((start, before)) = &self.frame else {
            return;
        };
        if let Some(pointer) = background.interact_pointer_pos() {
            let start = *start + background.rect.min.to_vec2();
            let frame = Rect::from_two_pos(start, pointer);
            let mut items = before.clone();
            for (item, rect) in &self.tiles {
                if rect.intersects(frame) && !items.contains(item) {
                    items.push(item.clone());
                }
            }
            if items != self.selection.items {
                self.selection.anchor = items.last().cloned();
                self.selection.items = items;
                actions.push(Action::ShowSelection);
            }
            let painter = ui.ctx().layer_painter(LayerId::new(
                Order::Foreground,
                Id::new("project_selection_frame"),
            ));
            let fill = theme::HIGHLIGHT.gamma_multiply(0.35);
            painter.with_clip_rect(ui.clip_rect()).rect(
                frame,
                0.0,
                fill,
                Stroke::new(1.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if background.drag_stopped() || !ui.input(|input| input.pointer.any_down()) {
            self.frame = None;
        }
    }

    /// Lets the user drop files on a folder.
    fn accept_files(&self, ui: &Ui, folder: &Path, target: &Response, actions: &mut Vec<Action>) {
        let is_possible = !self.dragged.is_empty()
            && target.contains_pointer()
            && self.dragged.iter().all(|path| {
                // Not into itself, and not to where it is already.
                !folder.starts_with(path) && path.parent() != Some(folder)
            });
        if !is_possible {
            return;
        }
        let stroke = Stroke::new(2.0, theme::SELECTION_OUTLINE);
        ui.painter()
            .rect_stroke(target.rect, theme::CORNER, stroke, egui::StrokeKind::Inside);
        if ui.input(|input| input.pointer.any_released()) {
            actions.push(Action::Move(self.dragged.clone(), folder.to_owned()));
        }
    }

    /// Selecting and dragging, which are the same for files and what is in them.
    fn handle_tile(
        &mut self,
        ui: &Ui,
        item: &Item,
        response: &Response,
        assets: &Assets,
        actions: &mut Vec<Action>,
    ) {
        let modifiers = ui.input(|input| input.modifiers);
        if response.clicked() {
            let order = std::mem::take(&mut self.tiles);
            self.selection.click(item.clone(), modifiers, &order);
            self.tiles = order;
            actions.push(Action::ShowSelection);
        }
        let is_new = !self.selection.contains(item);
        // The menu and dragging are for the whole selection, if the item belongs to it.
        if (response.secondary_clicked() || response.drag_started()) && is_new {
            self.selection.set(item.clone());
            actions.push(Action::ShowSelection);
        }
        if response.drag_started() {
            self.dragged = assets::without_nested(&self.selection.files());
            self.group(assets).store(ui);
        }
        if response.dragged() && self.selection.items.len() > 1 {
            drag_count(ui, self.selection.items.len());
        }
    }

    /// What other windows can use of the selection.
    fn group(&self, assets: &Assets) -> DraggedGroup {
        let mut group = DraggedGroup::default();
        for (item, _) in &self.tiles {
            if !self.selection.contains(item) {
                continue;
            }
            match item {
                Item::Sprite(sprite) => group.sprites.push(*sprite),
                Item::Clip(clip) => group.clips.push(*clip),
                Item::File(path) => {
                    if let Some(texture) = assets.texture_at(path)
                        && let Some(sprite) = texture.sprite_ids().first()
                    {
                        group.sprites.push(SpriteReference {
                            texture: texture.id,
                            sprite: *sprite,
                        });
                    }
                    let Some(asset) = assets.id_at(path) else {
                        continue;
                    };
                    if is_clip(path) {
                        group.clips.push(ClipReference { asset, clip: 0 });
                    } else if is_prefab(path) {
                        group.prefabs.push(asset);
                    } else if is_model(path) {
                        group.models.push(asset);
                    }
                }
            }
        }
        group
    }

    fn files(&mut self, ui: &mut Ui, assets: &Assets, actions: &mut Vec<Action>) {
        // Behind the tiles, so that they get the clicks first.
        let area = ui.available_rect_before_wrap();
        let background = ui.interact(area, Id::new("project_background"), Sense::click_and_drag());
        if background.clicked() {
            self.selection.clear();
            actions.push(Action::ShowSelection);
        }
        self.select_in_frame(ui, &background, actions);
        background.context_menu(|ui| create_menu(ui, actions));
        // Also over the tiles. The Hierarchy is where objects are dragged from.
        if background.dnd_hover_payload::<ObjectId>().is_some() {
            let stroke = Stroke::new(2.0, theme::SELECTION_OUTLINE);
            let kind = egui::StrokeKind::Inside;
            ui.painter().rect_stroke(area, theme::CORNER, stroke, kind);
        }
        if let Some(object) = released::<ObjectId>(&background) {
            actions.push(Action::CreatePrefab(object));
        }

        if self.entries.is_empty() {
            let text = "This folder is empty. Right-click to create something.";
            theme::empty_state(ui, icons::FOLDER, text);
        }
        let entries = std::mem::take(&mut self.entries);
        let mut tiles = Vec::with_capacity(entries.len());
        ui.horizontal_wrapped(|ui| {
            for entry in &entries {
                let texture = assets.texture_at(&entry.path);
                let rect = self.tile(ui, entry, assets, actions);
                tiles.push((Item::File(entry.path.clone()), rect));
                if let Some(texture) = texture
                    && self.expanded.contains(&entry.path)
                {
                    for sprite in texture.sprite_ids() {
                        let reference = SpriteReference {
                            texture: texture.id,
                            sprite,
                        };
                        let item = Item::Sprite(reference);
                        let response =
                            sprite_tile(ui, texture, sprite, self.selection.contains(&item));
                        self.handle_tile(ui, &item, &response, assets, actions);
                        tiles.push((item, response.rect));
                    }
                }
                if let Some(model) = assets.model_at(&entry.path)
                    && self.expanded.contains(&entry.path)
                    && let Ok(data) = model.data()
                {
                    for clip in &data.clips {
                        let reference = ClipReference {
                            asset: model.id,
                            clip: clip.id,
                        };
                        let item = Item::Clip(reference);
                        let is_selected = self.selection.contains(&item);
                        let response = clip_tile(ui, &clip.asset.name, reference, is_selected);
                        self.handle_tile(ui, &item, &response, assets, actions);
                        if response.double_clicked() {
                            actions.push(Action::OpenClip(reference));
                        }
                        tiles.push((item, response.rect));
                    }
                }
            }
        });
        self.tiles = tiles;
        self.entries = entries;
    }

    fn tile(
        &mut self,
        ui: &mut Ui,
        entry: &AssetEntry,
        assets: &Assets,
        actions: &mut Vec<Action>,
    ) -> Rect {
        let texture = assets.texture_at(&entry.path);
        let input_actions = assets.input_actions_at(&entry.path);
        let model = assets.model_at(&entry.path);
        let material = assets.material_at(&entry.path);
        let prefab = assets.prefab_at(&entry.path);
        let (rect, response) = ui.allocate_exact_size(TILE, Sense::click_and_drag());
        let item = Item::File(entry.path.clone());
        let is_selected = self.selection.contains(&item);
        theme::row_background(ui, rect, is_selected, response.hovered());
        let icon = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 8.0 + ICON / 2.0),
            vec2(ICON, ICON),
        );
        match texture {
            Some(texture) => {
                paint_texture(ui.painter(), icon, texture);
                let first = texture.sprite_ids().first().copied();
                drag_sprite(ui, &response, texture, first);
                if texture.settings.sprite_mode == SpriteMode::Multiple {
                    self.expand_button(ui, rect, &entry.path, actions);
                }
            }
            None => {
                let color = material.and_then(|material| material_color(&material.data));
                paint_icon(ui, icon, entry, color);
                // Only models that were read already, because reading takes long.
                let has_clips = model
                    .and_then(|model| model.loaded())
                    .is_some_and(|data| !data.clips.is_empty());
                if has_clips {
                    self.expand_button(ui, rect, &entry.path, actions);
                }
            }
        }

        let name_rect = Rect::from_min_max(
            pos2(rect.left() + 2.0, icon.bottom() + 6.0),
            rect.max - vec2(2.0, 4.0),
        );
        let name = display_name(entry);
        match &mut self.renaming {
            Some(renaming) if renaming.item == entry.path => {
                match renaming.show(ui, name_rect) {
                    RenamingResult::Continue => return rect,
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
                let label = Label::new(RichText::new(&name).size(12.0))
                    .selectable(false)
                    .truncate();
                let layout = Layout::top_down(Align::Center);
                ui.new_child(UiBuilder::new().max_rect(name_rect).layout(layout))
                    .add(label);
            }
        }

        self.handle_tile(ui, &item, &response, assets, actions);
        if entry.is_folder {
            self.accept_files(ui, &entry.path, &response, actions);
        }
        if response.double_clicked() {
            actions.push(Action::Open(entry.path.clone()));
        }
        response.context_menu(|ui| {
            theme::style_menu(ui);
            if texture.is_some()
                && theme::menu_entry(ui, icons::CROP, theme::TEXT, "Edit Sprites").clicked()
            {
                actions.push(Action::EditSprites(entry.path.clone()));
                ui.close();
            }
            if let Some(prefab) = prefab
                && theme::menu_entry(ui, icons::PREFAB, kind::PREFAB, "Create Variant").clicked()
            {
                actions.push(Action::CreateVariant(prefab.id));
                ui.close();
            }
            // Several files can be moved to the trash together.
            let files = self.selection.files();
            entry_menu(ui, &entry.path, files, actions);
        });
        if let Some(prefab) = prefab {
            response.dnd_set_drag_payload(DraggedPrefab(prefab.id));
            drag_icon(ui, &response, icons::PREFAB, kind::PREFAB);
        }
        if let Some(asset) = input_actions {
            response.dnd_set_drag_payload(InputActionsReference(asset.id));
        }
        if let Some(model) = model {
            response.dnd_set_drag_payload(DraggedModel(model.id));
            drag_icon(ui, &response, icons::MODEL, kind::THREE_D);
        }
        if let Some(asset) = assets.id_at(&entry.path).filter(|_| material.is_some()) {
            response.dnd_set_drag_payload(MaterialReference { asset, material: 0 });
            drag_icon(ui, &response, icons::MATERIAL, kind::THREE_D);
        }
        if let Some(asset) = assets.id_at(&entry.path) {
            if is_audio(&entry.path) {
                response.dnd_set_drag_payload(DraggedSound(asset));
                drag_icon(ui, &response, icons::SOUND, kind::SOUND);
            }
            let icon = if is_clip(&entry.path) {
                response.dnd_set_drag_payload(DraggedClip(ClipReference { asset, clip: 0 }));
                Some(icons::CLIP)
            } else if is_controller(&entry.path) {
                response.dnd_set_drag_payload(DraggedController(asset));
                Some(icons::ANIMATOR)
            } else {
                None
            };
            if let Some(icon) = icon {
                drag_icon(ui, &response, icon, kind::ANIMATION);
            }
        }
        if entry.is_folder {
            drag_icon(ui, &response, icons::FOLDER, kind::FOLDER);
        }
        response.on_hover_text(entry.file_name());
        rect
    }

    fn expand_button(&self, ui: &Ui, tile: Rect, path: &Path, actions: &mut Vec<Action>) {
        let rect = Rect::from_min_size(tile.right_top() - vec2(18.0, -20.0), vec2(16.0, 16.0));
        let id = Id::new(("expand", path));
        let response = ui.interact(rect, id, Sense::click());
        let color = if response.hovered() {
            theme::TEXT_STRONG
        } else {
            theme::TEXT_WEAK
        };
        let icon = if self.expanded.contains(path) {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        icon.paint(ui.painter(), rect.shrink(2.0), color);
        if response.clicked() {
            actions.push(Action::Expand(path.to_owned()));
        }
        response.on_hover_text("Show what is in this file");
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
            Action::ShowSelection if matches!(self.selection.items[..], [Item::Clip(_)]) => {
                if let [Item::Clip(clip)] = self.selection.items[..] {
                    ctx.scene_mut().select_clip(clip);
                }
            }
            Action::ShowSelection => {
                let has_settings = |path: &PathBuf| {
                    is_input_actions(path)
                        || is_model(path)
                        || is_material(path)
                        || is_prefab(path)
                        || is_clip(path)
                        || is_audio(path)
                        || is_font(path)
                        || is_controller(path)
                        || is_preset(path)
                        || ctx.scene().assets().texture_at(path).is_some()
                };
                let files = self.selection.files();
                // One file without settings leaves the Inspector as it is.
                let shown = if files.len() > 1 || files.iter().all(has_settings) {
                    files
                } else {
                    Vec::new()
                };
                if !shown.is_empty() || !ctx.scene().selected_assets().is_empty() {
                    ctx.scene_mut().select_assets(shown);
                }
            }
            Action::Expand(path) => {
                if !self.expanded.remove(&path) {
                    self.expanded.insert(path);
                }
            }
            Action::EditSprites(path) => {
                ctx.scene_mut().select_asset(Some(path));
                ctx.open_window(SPRITE_EDITOR_ID);
            }
            Action::Show(folder) => self.show_folder(folder),
            Action::Open(path) => {
                if path.is_dir() {
                    self.show_folder(path);
                } else if assets::is_scene(&path) {
                    ctx.send(EditorCommand::OpenScene(path));
                } else if is_input_actions(&path) {
                    ctx.scene_mut().select_asset(Some(path));
                    ctx.open_window(INPUT_ACTIONS_ID);
                } else if is_prefab(&path) {
                    ctx.send(EditorCommand::OpenPrefab(path));
                } else if is_controller(&path) {
                    ctx.scene_mut().select_asset(Some(path));
                    ctx.open_window(ANIMATOR_ID);
                } else if is_clip(&path) {
                    ctx.scene_mut().select_asset(Some(path));
                    ctx.open_window(ANIMATION_ID);
                } else if is_material(&path)
                    || is_preset(&path)
                    || is_audio(&path)
                    || is_font(&path)
                {
                    // The Inspector is where they are edited.
                    ctx.scene_mut().select_asset(Some(path));
                } else {
                    external::open(&path);
                }
            }
            Action::OpenClip(clip) => {
                ctx.scene_mut().select_clip(clip);
                ctx.open_window(ANIMATION_ID);
            }
            Action::StartRenaming(path) => self.start_renaming(path),
            Action::Rename(path, name) => {
                let new_path = assets::rename(&path, &name)?;
                rename_class(&path, &new_path);
                ctx.scene_mut().file_moved(&path, &new_path);
                if ctx.scene().selected_asset() == Some(&path) {
                    ctx.scene_mut().select_asset(Some(new_path.clone()));
                }
                self.selection.set(Item::File(new_path));
                self.loaded_at = None;
            }
            Action::Delete(paths) => {
                let paths = assets::without_nested(&paths);
                self.selection.clear();
                self.loaded_at = None;
                ctx.scene_mut().select_assets(Vec::new());
                for path in &paths {
                    assets::delete(path)?;
                }
                match paths.as_slice() {
                    [path] => log::info!("moved {} to the trash", path.display()),
                    paths => log::info!("moved {} files and folders to the trash", paths.len()),
                }
            }
            Action::Move(paths, folder) => {
                self.selection.clear();
                self.loaded_at = None;
                ctx.scene_mut().select_assets(Vec::new());
                for path in paths {
                    let new_path = assets::move_into(&path, &folder)?;
                    ctx.scene_mut().file_moved(&path, &new_path);
                }
                ctx.scene_mut().import_changes();
            }
            Action::CreateFolder => {
                let path = assets::create_folder(&self.folder)?;
                self.start_renaming(path);
            }
            Action::CreateScene => {
                let path =
                    assets::unused_path(&self.folder, "New Scene", Some(assets::SCENE_EXTENSION));
                let registry: &Arc<ComponentRegistry> = ctx.scene().scene().registry();
                let mut scene = Scene::new(registry.clone());
                default_scene(&mut scene);
                scene.to_file().write(&path)?;
                self.start_renaming(path);
            }
            Action::CreateScript => {
                let path =
                    assets::unused_path(&self.folder, "NewScript", Some(assets::SCRIPT_EXTENSION));
                assets::write_text(&path, &script_template(&file_stem(&path)))?;
                self.start_renaming(path);
            }
            Action::CreateMaterial => {
                let extension = Some(assets::MATERIAL_EXTENSION);
                let path = assets::unused_path(&self.folder, "New Material", extension);
                ctx.scene_mut()
                    .create_material(&path, MaterialData::default())?;
                ctx.scene_mut().select_asset(Some(path.clone()));
                self.start_renaming(path);
            }
            Action::CreateClip => {
                let extension = Some(assets::CLIP_EXTENSION);
                let path = assets::unused_path(&self.folder, "New Animation", extension);
                ctx.scene_mut()
                    .write_file(&path, &AnimationClip::default())?;
                self.start_renaming(path);
            }
            Action::CreateController => {
                let extension = Some(assets::CONTROLLER_EXTENSION);
                let path = assets::unused_path(&self.folder, "New Animator Controller", extension);
                ctx.scene_mut()
                    .write_file(&path, &ControllerData::default())?;
                self.start_renaming(path);
            }
            Action::CreateVariant(base) => {
                if let Some(path) = ctx.scene_mut().create_variant(base)? {
                    ctx.scene_mut().select_asset(Some(path.clone()));
                    self.start_renaming(path);
                }
            }
            Action::CreatePrefab(object) => {
                create_prefab(ctx.scene_mut(), object, &self.folder);
                self.loaded_at = None;
            }
            Action::CreateInputActions => {
                let extension = Some(assets::INPUT_ACTIONS_EXTENSION);
                let path = assets::unused_path(&self.folder, "Controls", extension);
                let asset = ActionAsset::template(&file_stem(&path));
                assets::write_text(&path, &asset.to_text())?;
                ctx.scene_mut().import_changes();
                self.start_renaming(path);
            }
        }
        Ok(())
    }

    /// A folder with the folders below it. Only those that contain the open folder are
    /// expanded.
    fn folder_tree(
        &self,
        ui: &mut Ui,
        folder: &Path,
        name: &str,
        depth: usize,
        actions: &mut Vec<Action>,
    ) {
        let is_open = folder == self.folder;
        let response = theme::list_row(ui, icons::FOLDER, kind::FOLDER, name, depth, is_open);
        self.accept_files(ui, folder, &response, actions);
        if response.clicked() {
            actions.push(Action::Show(folder.to_owned()));
        }
        if !self.folder.starts_with(folder) {
            return;
        }
        for entry in assets::list(folder).unwrap_or_default() {
            if entry.is_folder {
                let name = entry.file_name();
                self.folder_tree(ui, &entry.path, &name, depth + 1, actions);
            }
        }
    }

    fn start_renaming(&mut self, path: PathBuf) {
        let entry = AssetEntry {
            is_folder: path.is_dir(),
            path: path.clone(),
        };
        self.renaming = Some(Renaming::new(path.clone(), display_name(&entry)));
        self.selection.set(Item::File(path));
        self.loaded_at = None;
    }
}

/// Lets the user drop a sprite in the Scene window and in fields of the Inspector.
fn drag_sprite(ui: &Ui, response: &Response, texture: &TextureAsset, sprite: Option<u32>) {
    let Some(sprite) = sprite else {
        return;
    };
    response.dnd_set_drag_payload(SpriteReference {
        texture: texture.id,
        sprite,
    });
    if response.dragged()
        && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
        && let Some(view) = texture.sprite(sprite)
    {
        let layer = LayerId::new(Order::Tooltip, Id::new("dragged_sprite"));
        let painter = ui.ctx().layer_painter(layer);
        let rect = Rect::from_center_size(pointer, vec2(ICON, ICON));
        paint_sprite(&painter, rect, texture, &view);
    }
}

/// Shows an icon next to the pointer while something is dragged.
fn drag_icon(ui: &Ui, response: &Response, icon: Icon, color: Color32) {
    if response.dragged()
        && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
    {
        let layer = LayerId::new(Order::Tooltip, Id::new("dragged_asset"));
        let rect = Rect::from_center_size(pointer + vec2(14.0, 14.0), vec2(24.0, 24.0));
        icon.paint(&ui.ctx().layer_painter(layer), rect, color);
    }
}

/// Shows next to the pointer how many things are dragged.
fn drag_count(ui: &Ui, count: usize) {
    if let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) {
        let layer = LayerId::new(Order::Tooltip, Id::new("dragged_count"));
        let painter = ui.ctx().layer_painter(layer);
        let center = pointer + vec2(30.0, 30.0);
        painter.circle_filled(center, 10.0, theme::HIGHLIGHT);
        painter.text(
            center,
            Align2::CENTER_CENTER,
            count,
            FontId::proportional(11.0),
            theme::TEXT_STRONG,
        );
    }
}

/// One of the animations in a model.
fn clip_tile(ui: &mut Ui, name: &str, clip: ClipReference, is_selected: bool) -> Response {
    let (rect, response) = part_tile(ui, name, is_selected);
    let icon = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 8.0 + ICON / 2.0),
        vec2(ICON, ICON),
    );
    icons::CLIP.paint(ui.painter(), icon.shrink(8.0), kind::ANIMATION);
    response.dnd_set_drag_payload(DraggedClip(clip));
    drag_icon(ui, &response, icons::CLIP, kind::ANIMATION);
    response.on_hover_text(name)
}

/// The tile of something in a file, on another background than those of files.
fn part_tile(ui: &mut Ui, name: &str, is_selected: bool) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(TILE, Sense::click_and_drag());
    let background = if is_selected {
        theme::HIGHLIGHT
    } else if response.hovered() {
        theme::ROW_ALTERNATE
    } else {
        theme::INPUT
    };
    ui.painter().rect_filled(rect, theme::CORNER, background);
    let name_rect = Rect::from_min_max(
        pos2(rect.left() + 2.0, rect.top() + 8.0 + ICON + 6.0),
        rect.max - vec2(2.0, 4.0),
    );
    let label = Label::new(RichText::new(name).size(12.0))
        .selectable(false)
        .truncate();
    let layout = Layout::top_down(Align::Center);
    ui.new_child(UiBuilder::new().max_rect(name_rect).layout(layout))
        .add(label);
    (rect, response)
}

/// One of several sprites in an image.
fn sprite_tile(ui: &mut Ui, texture: &TextureAsset, sprite: u32, is_selected: bool) -> Response {
    let view = texture.sprite(sprite);
    let name = view.as_ref().map_or("", |view| view.name);
    let (rect, response) = part_tile(ui, name, is_selected);
    let Some(view) = view else {
        return response;
    };
    let icon = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 8.0 + ICON / 2.0),
        vec2(ICON, ICON),
    );
    paint_sprite(ui.painter(), icon, texture, &view);
    drag_sprite(ui, &response, texture, Some(sprite));
    response.on_hover_text(view.name)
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
    for (icon, color, title, action) in [
        (
            icons::FOLDER,
            kind::FOLDER,
            "Create Folder",
            Action::CreateFolder,
        ),
        (
            icons::SCENE,
            kind::TWO_D,
            "Create Scene",
            Action::CreateScene,
        ),
        (
            icons::SCRIPT,
            kind::SCRIPT,
            "Create C# Script",
            Action::CreateScript,
        ),
        (
            icons::INPUT,
            kind::INPUT,
            "Create Input Actions",
            Action::CreateInputActions,
        ),
        (
            icons::MATERIAL,
            kind::THREE_D,
            "Create Material",
            Action::CreateMaterial,
        ),
        (
            icons::CLIP,
            kind::ANIMATION,
            "Create Animation Clip",
            Action::CreateClip,
        ),
        (
            icons::ANIMATOR,
            kind::ANIMATION,
            "Create Animator Controller",
            Action::CreateController,
        ),
    ] {
        if theme::menu_entry(ui, icon, color, title).clicked() {
            actions.push(action);
            ui.close();
        }
    }
}

/// `files` are all selected ones.
fn entry_menu(ui: &mut Ui, path: &Path, files: Vec<PathBuf>, actions: &mut Vec<Action>) {
    let files = if files.iter().any(|file| file == path) {
        files
    } else {
        vec![path.to_owned()]
    };
    theme::style_menu(ui);
    for (icon, title, action) in [
        (icons::OPEN, "Open", Action::Open(path.to_owned())),
        (
            icons::RENAME,
            "Rename",
            Action::StartRenaming(path.to_owned()),
        ),
        (icons::TRASH, "Move to Trash", Action::Delete(files)),
    ] {
        if theme::menu_entry(ui, icon, theme::TEXT, title).clicked() {
            actions.push(action);
            ui.close();
        }
    }
    ui.separator();
    create_menu(ui, actions);
}

/// The icon of a kind of file and its colour.
fn file_icon(entry: &AssetEntry) -> (Icon, Color32) {
    let extension = entry.path.extension().unwrap_or_default();
    if entry.is_folder {
        (icons::FOLDER, kind::FOLDER)
    } else if entry.is_scene() {
        (icons::SCENE, kind::TWO_D)
    } else if extension == assets::SCRIPT_EXTENSION {
        (icons::SCRIPT, kind::SCRIPT)
    } else if is_input_actions(&entry.path) {
        (icons::INPUT, kind::INPUT)
    } else if is_model(&entry.path) {
        (icons::MODEL, kind::THREE_D)
    } else if is_prefab(&entry.path) {
        (icons::PREFAB, kind::PREFAB)
    } else if is_material(&entry.path) {
        (icons::MATERIAL, kind::THREE_D)
    } else if is_audio(&entry.path) {
        (icons::SOUND, kind::SOUND)
    } else if is_clip(&entry.path) {
        (icons::CLIP, kind::ANIMATION)
    } else if is_controller(&entry.path) {
        (icons::ANIMATOR, kind::ANIMATION)
    } else if is_preset(&entry.path) {
        (icons::PRESET, kind::NEUTRAL)
    } else if is_font(&entry.path) {
        (icons::FONT, kind::NEUTRAL)
    } else {
        (icons::FILE, kind::NEUTRAL)
    }
}

/// `color` takes the place of the usual one.
fn paint_icon(ui: &Ui, rect: Rect, entry: &AssetEntry, color: Option<Color32>) {
    let (icon, usual) = file_icon(entry);
    let color = color.unwrap_or(usual);
    if entry.is_folder {
        icon.paint(ui.painter(), rect, color);
        return;
    }
    // On a sheet, so that files differ from folders.
    let sheet = rect.shrink2(vec2(rect.width() * 0.08, 0.0));
    ui.painter()
        .rect_filled(sheet, theme::CORNER, theme::SECTION);
    icon.paint(ui.painter(), rect.shrink(10.0), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_selected_like_in_other_programs() {
        let item = |name: &str| Item::File(PathBuf::from(name));
        let order = ["a", "b", "c", "d"].map(|name| (item(name), Rect::NOTHING));
        let names = |selection: &Selection| {
            let files = selection.files().into_iter();
            files
                .map(|path| path.display().to_string())
                .collect::<String>()
        };
        let mut selection = Selection::default();
        selection.click(item("b"), Modifiers::SHIFT, &order);
        assert_eq!(names(&selection), "b");
        selection.click(item("d"), Modifiers::SHIFT, &order);
        assert_eq!(names(&selection), "bcd");
        // The range starts at the same file again.
        selection.click(item("a"), Modifiers::SHIFT, &order);
        assert_eq!(names(&selection), "ab");
        selection.click(item("d"), Modifiers::COMMAND, &order);
        selection.click(item("a"), Modifiers::COMMAND, &order);
        assert_eq!(names(&selection), "bd");
        selection.click(item("c"), Modifiers::NONE, &order);
        assert_eq!(names(&selection), "c");
    }
}
