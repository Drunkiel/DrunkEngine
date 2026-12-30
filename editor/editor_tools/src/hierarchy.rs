use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use egui::{
    Id, Key, Label, Rect, Response, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2,
};
use engine_editor::{
    EditorCommand, EditorContext, EditorWindow, SceneEditor,
    engine_assets::{AssetId, animation::ClipReference},
    engine_scene::{
        ObjectId, Scene,
        animation::{ANIMATOR, Animator},
        assets::{ControllerReference, SpriteReference},
        templates::ObjectTemplate,
    },
    object_icon, object_menu,
    theme::{self, ROW_HEIGHT, icons, kind},
};

use crate::{
    asset_fields::{
        DraggedClip, DraggedController, DraggedGroup, DraggedModel, DraggedPrefab, released,
    },
    renaming::{Renaming, RenamingResult},
    shortcuts::object_shortcuts,
};

const INDENT: f32 = 14.0;

/// The objects of the scene as a tree.
#[derive(Default)]
pub struct Hierarchy {
    collapsed: HashSet<ObjectId>,
    renaming: Option<Renaming<ObjectId>>,
    /// Only objects with this in their name are shown.
    search: String,
}

struct Row {
    id: ObjectId,
    depth: usize,
    has_children: bool,
}

/// Changes are made after drawing, because drawing needs the scene as it is.
enum Action {
    Select(Option<ObjectId>),
    Toggle(ObjectId),
    /// Everything between the object that was selected last and this one.
    SelectRange(ObjectId),
    StartRenaming(ObjectId),
    Create(ObjectTemplate, Option<ObjectId>),
    CreateModel(AssetId, Option<ObjectId>),
    CreateInstance(AssetId, Option<ObjectId>),
    /// Lets an object play a clip.
    AddClip(ObjectId, ClipReference),
    SetController(ObjectId, AssetId),
    /// From sprites that are shown one after another.
    CreateAnimation(Vec<SpriteReference>),
    CreatePrefab(ObjectId),
    /// With the object that comes from it.
    OpenPrefab(ObjectId),
    ShowPrefab(ObjectId),
    UnpackPrefab(ObjectId),
    ClosePrefab,
    Copy,
    Paste,
    /// Concern all selected objects.
    Duplicate,
    Delete,
    Move {
        object: ObjectId,
        parent: Option<ObjectId>,
        index: Option<usize>,
    },
}

/// Where a dragged object lands relative to the row under the pointer.
enum DropPosition {
    Before,
    Into,
    After,
}

impl EditorWindow for Hierarchy {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        theme::icon_menu(ui, icons::PLUS, "Create an object", |ui| {
            if let Some(template) = object_menu(ui) {
                ctx.scene_mut().create(template, None);
            }
        });
        theme::search_field(ui, &mut self.search, "Search");
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let mut actions = Vec::new();
        let is_focused = ctx.is_focused();
        let folder = ctx.project().map(|project| project.assets_folder());
        let scene = ctx.scene_mut();
        if is_focused && !ui.ctx().text_edit_focused() {
            object_shortcuts(ui, scene);
            if let Some(selection) = scene.selection()
                && ui.input(|input| input.key_pressed(Key::F2))
            {
                actions.push(Action::StartRenaming(selection));
            }
        }

        scene_row(ui, scene, &mut actions);
        let search = self.search.to_lowercase();
        let mut rows = Vec::new();
        scene
            .scene()
            .visit_hierarchy(|object, depth, has_children| {
                if !search.is_empty() {
                    // A plain list of what was found.
                    if object.name.to_lowercase().contains(&search) {
                        rows.push(Row {
                            id: object.id(),
                            depth: 0,
                            has_children: false,
                        });
                    }
                    return true;
                }
                rows.push(Row {
                    id: object.id(),
                    depth,
                    has_children,
                });
                !self.collapsed.contains(&object.id())
            });
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, visible| {
                let height = rows.len() as f32 * ROW_HEIGHT;
                let all = (height + ROW_HEIGHT * 2.0).max(visible.height());
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), all), Sense::hover());
                // Only the rows that can be seen, because there may be thousands.
                let first = (visible.top() / ROW_HEIGHT).max(0.0) as usize;
                let last = (visible.bottom() / ROW_HEIGHT).ceil().max(0.0) as usize;
                let row_rect = |index: usize| {
                    let top = area.top() + index as f32 * ROW_HEIGHT;
                    Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), ROW_HEIGHT))
                };
                for (index, row) in rows.iter().enumerate().take(last).skip(first) {
                    self.object_row(ui, scene, row, row_rect(index), &mut actions);
                }
                let empty = area.with_min_y(area.top() + height);
                empty_area(ui, empty, &mut actions);
            });

        let mut commands = Vec::new();
        for action in actions {
            let command = match action {
                Action::CreatePrefab(id) => {
                    if let Some(folder) = &folder {
                        create_prefab(scene, id, &folder.join(PREFABS_FOLDER));
                    }
                    None
                }
                Action::OpenPrefab(id) => prefab_file(scene, id).map(EditorCommand::OpenPrefab),
                Action::ShowPrefab(id) => {
                    let path = prefab_file(scene, id);
                    scene.select_asset(path);
                    None
                }
                Action::ClosePrefab => Some(EditorCommand::ClosePrefab),
                action => {
                    self.apply(ui, action, scene, &rows);
                    None
                }
            };
            commands.extend(command);
        }
        for command in commands {
            ctx.send(command);
        }
    }
}

impl Hierarchy {
    fn apply(&mut self, ui: &Ui, action: Action, scene: &mut SceneEditor, rows: &[Row]) {
        match action {
            Action::Select(object) => scene.select(object),
            Action::Toggle(object) => scene.toggle_selection(object),
            Action::SelectRange(object) => {
                let position = |id| rows.iter().position(|row| row.id == id);
                let first = scene.selection().and_then(position);
                if let (Some(first), Some(last)) = (first, position(object)) {
                    let range = &rows[first.min(last)..=first.max(last)];
                    let anchor = rows[first].id;
                    // The start stays the last one, so that the next range has the same.
                    let others = range.iter().map(|row| row.id).filter(|id| *id != anchor);
                    scene.select_all(others.chain([anchor]).collect());
                } else {
                    scene.select(Some(object));
                }
            }
            Action::StartRenaming(id) => {
                if let Some(object) = scene.scene().object(id) {
                    self.renaming = Some(Renaming::new(id, object.name.clone()));
                }
            }
            Action::CreateModel(model, parent) => {
                scene.create_model(model, parent);
            }
            Action::CreateInstance(prefab, parent) => {
                scene.create_instance(prefab, parent);
            }
            Action::AddClip(id, clip) => {
                if let Err(error) = scene.add_clip(id, clip) {
                    log::error!("could not use the clip: {error}");
                }
                scene.select(Some(id));
            }
            Action::SetController(id, controller) => {
                let edit = |animator: &mut Animator| {
                    animator.controller = ControllerReference(controller);
                };
                if !scene.scene().has_component(id, ANIMATOR) {
                    scene.add_component(id, ANIMATOR);
                }
                scene.scene_mut().edit_component(id, edit);
                scene.select(Some(id));
            }
            Action::CreateAnimation(sprites) => {
                let first = sprites
                    .first()
                    .and_then(|sprite| sprite.get(scene.assets()));
                let name = first.map_or_else(|| "Sprite".to_owned(), |s| s.name.to_owned());
                if let Err(error) = scene.create_sprite_animation(&name, &sprites) {
                    log::error!("could not create the animation: {error}");
                }
            }
            Action::UnpackPrefab(id) => scene.scene_mut().unpack_prefab(id),
            // Applied by the window.
            Action::CreatePrefab(_)
            | Action::OpenPrefab(_)
            | Action::ShowPrefab(_)
            | Action::ClosePrefab => {}
            Action::Create(template, parent) => {
                scene.create(template, parent);
                if let Some(parent) = parent {
                    self.collapsed.remove(&parent);
                }
            }
            Action::Copy => {
                let names = scene.copy_selection();
                ui.ctx().copy_text(names.join("\n"));
            }
            Action::Paste => scene.paste(),
            Action::Duplicate => scene.duplicate_selection(),
            Action::Delete => scene.delete_selection(),
            Action::Move {
                object,
                parent,
                index,
            } => {
                // Dragging a selected object takes the others along.
                let objects = if scene.is_selected(object) {
                    scene.selected_roots()
                } else {
                    vec![object]
                };
                let is_fixed =
                    |id: &ObjectId| scene.scene().is_prefab_part(*id) || scene.is_stage_object(*id);
                if objects.iter().any(is_fixed) {
                    log::warn!(
                        "the prefab decides where its objects are; open it to move them, or \
                         unpack the instance"
                    );
                    return;
                }
                move_objects(scene.scene_mut(), &objects, parent, index);
                if let Some(parent) = parent {
                    self.collapsed.remove(&parent);
                }
            }
        }
    }

    fn object_row(
        &mut self,
        ui: &mut Ui,
        scene: &mut SceneEditor,
        row: &Row,
        rect: Rect,
        actions: &mut Vec<Action>,
    ) {
        let id = row.id;
        let Some(object) = scene.scene().object(id) else {
            return;
        };
        let (name, active) = (object.name.clone(), object.active);

        let response = ui.interact(
            rect,
            Id::new(("hierarchy_row", id)),
            Sense::click_and_drag(),
        );
        let is_selected = scene.is_selected(id);
        theme::row_background(ui, rect, is_selected, response.hovered());

        for level in 0..row.depth {
            // Shows where the children of an object end.
            let x = rect.left() + (level as f32 + 0.5) * INDENT;
            let stroke = Stroke::new(1.0, theme::SECTION);
            ui.painter().vline(x, rect.y_range(), stroke);
        }
        let left = rect.left() + row.depth as f32 * INDENT;
        if row.has_children {
            let arrow = Rect::from_min_size(pos2(left, rect.top()), vec2(INDENT, ROW_HEIGHT));
            let is_open = !self.collapsed.contains(&id);
            if theme::fold_arrow(ui, arrow, Id::new(("hierarchy_arrow", id)), is_open)
                && !self.collapsed.remove(&id)
            {
                self.collapsed.insert(id);
            }
        }
        let is_instance = scene.scene().prefab_of(id).is_some();
        let is_missing = scene.scene().is_missing_prefab(id);
        let prefab_color = if is_missing {
            Some(theme::ERROR)
        } else {
            scene.scene().prefab_link(id).map(|_| kind::PREFAB)
        };
        let (icon, icon_color) = if is_instance || is_missing {
            (icons::PREFAB, prefab_color.unwrap_or(kind::PREFAB))
        } else {
            object_icon(scene.scene(), id)
        };
        let opacity = if active { 1.0 } else { 0.45 };
        let icon_center = pos2(left + INDENT + 2.0 + icons::SIZE / 2.0, rect.center().y);
        let icon_color = icon_color.gamma_multiply(opacity);
        theme::paint_icon(ui.painter(), icon_center, icon, icon_color);
        let text_rect = rect.with_min_x(icon_center.x + icons::SIZE / 2.0 + 6.0);
        if self.renaming.as_ref().is_some_and(|r| r.item == id) {
            self.rename_field(ui, text_rect, scene);
        } else {
            let color = if let Some(color) = prefab_color.filter(|_| !is_selected) {
                color.gamma_multiply(opacity)
            } else if active && is_selected {
                theme::TEXT_STRONG
            } else if active {
                theme::TEXT
            } else {
                theme::TEXT_WEAK
            };
            let mut text_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(text_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let label = Label::new(RichText::new(&name).color(color))
                .selectable(false)
                .truncate();
            text_ui.add(label);
        }

        if response.clicked() {
            let modifiers = ui.input(|i| i.modifiers);
            actions.push(if modifiers.shift {
                Action::SelectRange(id)
            } else if modifiers.command {
                Action::Toggle(id)
            } else {
                Action::Select(Some(id))
            });
        }
        // The menu is for all selected objects.
        if response.secondary_clicked() && !is_selected {
            actions.push(Action::Select(Some(id)));
        }
        if response.double_clicked() {
            actions.push(Action::StartRenaming(id));
        }
        response.context_menu(|ui| {
            object_context_menu(ui, scene, id, actions);
        });
        self.drag_and_drop(ui, scene, id, &name, &response, actions);
    }

    fn rename_field(&mut self, ui: &mut Ui, rect: Rect, scene: &mut SceneEditor) {
        let Some(renaming) = &mut self.renaming else {
            return;
        };
        match renaming.show(ui, rect) {
            RenamingResult::Continue => return,
            RenamingResult::Cancel => {}
            RenamingResult::Rename(name) => scene.scene_mut().set_name(renaming.item, &name),
        }
        self.renaming = None;
    }

    /// Dropping on the middle of a row makes the object a child, dropping near its
    /// edges places it before or after.
    fn drag_and_drop(
        &self,
        ui: &Ui,
        scene: &SceneEditor,
        id: ObjectId,
        name: &str,
        response: &Response,
        actions: &mut Vec<Action>,
    ) {
        response.dnd_set_drag_payload(id);
        let count = scene.selected().len();
        let title = if scene.is_selected(id) && count > 1 {
            format!("{count} objects")
        } else {
            name.to_owned()
        };
        if response.dragged()
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            let painter = ui
                .ctx()
                .layer_painter(egui::LayerId::new(egui::Order::Tooltip, response.id));
            painter.text(
                pointer + vec2(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(theme::TEXT_SIZE),
                theme::TEXT_STRONG,
            );
        }

        if response.dnd_hover_payload::<DraggedModel>().is_some()
            || response.dnd_hover_payload::<DraggedPrefab>().is_some()
            || response.dnd_hover_payload::<DraggedClip>().is_some()
            || response.dnd_hover_payload::<DraggedController>().is_some()
        {
            let stroke = Stroke::new(2.0, theme::SELECTION_OUTLINE);
            let kind = egui::StrokeKind::Inside;
            ui.painter()
                .rect_stroke(response.rect, theme::CORNER, stroke, kind);
            drop_objects(ui, response, Some(id), actions);
            if let Some(clip) = released::<DraggedClip>(response) {
                for clip in DraggedGroup::with(ui, clip.0, |group| &group.clips) {
                    actions.push(Action::AddClip(id, clip));
                }
            }
            if let Some(controller) = released::<DraggedController>(response) {
                actions.push(Action::SetController(id, controller.0));
            }
            return;
        }
        let Some(dragged) = response.dnd_hover_payload::<ObjectId>() else {
            return;
        };
        let Some(pointer) = ui.ctx().pointer_interact_pos() else {
            return;
        };
        if scene.scene().is_within(id, *dragged) {
            return;
        }
        let rect = response.rect;
        let has_visible_children =
            !self.collapsed.contains(&id) && !scene.scene().siblings(Some(id)).is_empty();
        let position = match (pointer.y - rect.top()) / rect.height() {
            y if y < 0.25 => DropPosition::Before,
            // Below the row are its children, so there is no place after it.
            y if y > 0.75 && !has_visible_children => DropPosition::After,
            _ => DropPosition::Into,
        };
        let stroke = Stroke::new(2.0, theme::SELECTION_OUTLINE);
        let painter = ui.painter();
        match position {
            DropPosition::Before => painter.hline(rect.x_range(), rect.top(), stroke),
            DropPosition::After => painter.hline(rect.x_range(), rect.bottom(), stroke),
            DropPosition::Into => {
                painter.rect_stroke(rect, theme::CORNER, stroke, egui::StrokeKind::Inside)
            }
        };
        if released::<ObjectId>(response).is_some() {
            let parent = scene.scene().parent(id);
            let siblings = scene.scene().siblings(parent);
            let index = siblings.iter().position(|sibling| *sibling == id);
            let (parent, index) = match position {
                DropPosition::Before => (parent, index),
                DropPosition::After => (parent, index.map(|index| index + 1)),
                DropPosition::Into => (Some(id), None),
            };
            actions.push(Action::Move {
                object: *dragged,
                parent,
                index,
            });
        }
    }
}

/// Where the menu puts new prefabs, below `Assets`.
const PREFABS_FOLDER: &str = "Prefabs";

/// Makes a prefab from an object. Reports problems in the log.
pub fn create_prefab(scene: &mut SceneEditor, id: ObjectId, folder: &Path) {
    if scene.is_stage_object(id) {
        log::warn!("this object is the open prefab already");
        return;
    }
    match scene.create_prefab(id, folder) {
        Ok(path) => log::info!("created the prefab {}", path.display()),
        Err(error) => log::error!("could not create the prefab: {error}"),
    }
}

/// The file with the prefab that an object comes from.
fn prefab_file(scene: &SceneEditor, id: ObjectId) -> Option<PathBuf> {
    let link = scene.scene().prefab_link(id)?;
    Some(scene.assets().prefab(link.prefab)?.path.clone())
}

/// The name of the scene, as the root of the objects.
fn scene_row(ui: &mut Ui, scene: &SceneEditor, actions: &mut Vec<Action>) {
    if let Some(waiting) = scene.waiting_scene() {
        let title = format!("Back to {waiting}");
        let row = theme::list_row(ui, icons::CHEVRON_LEFT, theme::TEXT, &title, 0, false);
        if row.clicked() {
            actions.push(Action::ClosePrefab);
        }
    }
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, theme::CORNER, theme::SECTION);
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(theme::SPACE, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if scene.is_prefab_open() {
        theme::icon(&mut row, icons::PREFAB, kind::PREFAB);
    } else {
        theme::icon(&mut row, icons::SCENE, kind::NEUTRAL);
    }
    // A star for changes that are not saved, as in the title of the editor.
    let mark = if scene.is_dirty() { "*" } else { "" };
    let name = theme::title(format!("{}{mark}", scene.name()));
    row.add(Label::new(name).selectable(false).truncate());
}

/// Moves objects to one place in the hierarchy, in their order.
fn move_objects(
    scene: &mut Scene,
    objects: &[ObjectId],
    parent: Option<ObjectId>,
    mut index: Option<usize>,
) {
    for object in objects {
        if scene.move_to(*object, parent, index) && index.is_some() {
            let siblings = scene.siblings(parent);
            index = siblings.iter().position(|id| id == object).map(|i| i + 1);
        }
    }
}

/// The space below the objects: deselects, creates roots, and is where objects
/// can be dropped to remove them from their parent.
fn empty_area(ui: &Ui, rect: Rect, actions: &mut Vec<Action>) {
    let response = ui.interact(rect, ui.id().with("empty"), Sense::click());
    if response.clicked() {
        actions.push(Action::Select(None));
    }
    if let Some(dragged) = released::<ObjectId>(&response) {
        actions.push(Action::Move {
            object: dragged,
            parent: None,
            index: None,
        });
    }
    drop_objects(ui, &response, None, actions);
    if let Some(sprite) = released::<SpriteReference>(&response) {
        let sprites = DraggedGroup::with(ui, sprite, |group| &group.sprites);
        if sprites.len() > 1 {
            actions.push(Action::CreateAnimation(sprites));
        }
    }
    response.context_menu(|ui| {
        if let Some(template) = object_menu(ui) {
            actions.push(Action::Create(template, None));
        }
    });
}

/// Creates models and instances of prefabs that are dragged here from the Project window.
fn drop_objects(ui: &Ui, response: &Response, parent: Option<ObjectId>, actions: &mut Vec<Action>) {
    if let Some(model) = released::<DraggedModel>(response) {
        let models = DraggedGroup::with(ui, model.0, |group| &group.models);
        actions.extend(models.into_iter().map(|id| Action::CreateModel(id, parent)));
    }
    if let Some(prefab) = released::<DraggedPrefab>(response) {
        let prefabs = DraggedGroup::with(ui, prefab.0, |group| &group.prefabs);
        actions.extend(
            prefabs
                .into_iter()
                .map(|id| Action::CreateInstance(id, parent)),
        );
    }
}

fn object_context_menu(ui: &mut Ui, scene: &SceneEditor, id: ObjectId, actions: &mut Vec<Action>) {
    let can_paste = scene.can_paste();
    theme::style_menu(ui);
    for (icon, title, enabled, action) in [
        (icons::COPY, "Copy", true, Action::Copy),
        (icons::PASTE, "Paste", can_paste, Action::Paste),
        (icons::DUPLICATE, "Duplicate", true, Action::Duplicate),
        (icons::RENAME, "Rename", true, Action::StartRenaming(id)),
        (icons::TRASH, "Delete", true, Action::Delete),
    ] {
        ui.add_enabled_ui(enabled, |ui| {
            if theme::menu_entry(ui, icon, theme::TEXT, title).clicked() {
                actions.push(action);
                ui.close();
            }
        });
    }
    ui.separator();
    let is_instance = scene.scene().prefab_of(id).is_some();
    let mut entry = |ui: &mut Ui, title, action| {
        if theme::menu_entry(ui, icons::PREFAB, kind::PREFAB, title).clicked() {
            actions.push(action);
            ui.close();
        }
    };
    if scene.scene().prefab_link(id).is_some() {
        entry(ui, "Open Prefab", Action::OpenPrefab(id));
        entry(ui, "Show Prefab File", Action::ShowPrefab(id));
    }
    if is_instance {
        entry(ui, "Create Variant", Action::CreatePrefab(id));
        entry(ui, "Unpack Prefab", Action::UnpackPrefab(id));
    } else if !scene.is_stage_object(id) && !scene.scene().is_missing_prefab(id) {
        entry(ui, "Create Prefab", Action::CreatePrefab(id));
    }
    ui.separator();
    if let Some(template) = object_menu(ui) {
        actions.push(Action::Create(template, Some(id)));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use engine_editor::engine_scene::ComponentRegistry;

    use super::*;

    #[test]
    fn moved_objects_keep_their_order() {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let [a, b, c, d, e] = ["a", "b", "c", "d", "e"].map(|name| scene.create(name, None));
        // From both sides of the target.
        move_objects(&mut scene, &[a, b, e], None, Some(3));
        assert_eq!(scene.siblings(None), [c, a, b, e, d]);
        move_objects(&mut scene, &[a, d], Some(c), None);
        assert_eq!(scene.siblings(Some(c)), [a, d]);
        // Nothing can be moved below itself.
        move_objects(&mut scene, &[c, b], Some(a), Some(0));
        assert_eq!(scene.siblings(Some(a)), [b]);
        assert_eq!(scene.siblings(None), [c, e]);
    }
}
