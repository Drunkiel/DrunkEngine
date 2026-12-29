use std::collections::HashSet;

use egui::{
    Id, Key, Label, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, Ui, UiBuilder,
    pos2, vec2,
};
use engine_editor::{
    EditorContext, EditorWindow, SceneEditor,
    engine_scene::{ObjectId, Scene, templates::ObjectTemplate},
    object_menu, theme,
};

use crate::{
    renaming::{Renaming, RenamingResult},
    shortcuts::object_shortcuts,
};

const ROW_HEIGHT: f32 = 18.0;
const INDENT: f32 = 14.0;

/// The objects of the scene as a tree.
#[derive(Default)]
pub struct Hierarchy {
    collapsed: HashSet<ObjectId>,
    renaming: Option<Renaming<ObjectId>>,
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
    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let mut actions = Vec::new();
        let is_focused = ctx.is_focused();
        let scene = ctx.scene_mut();
        if is_focused && !ui.ctx().text_edit_focused() {
            object_shortcuts(ui, scene);
            if let Some(selection) = scene.selection()
                && ui.input(|input| input.key_pressed(Key::F2))
            {
                actions.push(Action::StartRenaming(selection));
            }
        }

        ui.label(RichText::new(scene.name()).strong());
        let mut rows = Vec::new();
        scene
            .scene()
            .visit_hierarchy(|object, depth, has_children| {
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

        for action in actions {
            self.apply(ui, action, scene, &rows);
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
        if is_selected {
            ui.painter().rect_filled(rect, 0.0, theme::HIGHLIGHT);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, theme::ROW_ALTERNATE);
        }

        let left = rect.left() + row.depth as f32 * INDENT;
        if row.has_children {
            let arrow = Rect::from_min_size(pos2(left, rect.top()), vec2(INDENT, ROW_HEIGHT));
            self.arrow(ui, arrow, id);
        }
        let text_rect = rect.with_min_x(left + INDENT + 2.0);
        if self.renaming.as_ref().is_some_and(|r| r.item == id) {
            self.rename_field(ui, text_rect, scene);
        } else {
            let color = if active {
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
        response.context_menu(|ui| object_context_menu(ui, id, scene.can_paste(), actions));
        self.drag_and_drop(ui, scene, id, &name, &response, actions);
    }

    fn arrow(&mut self, ui: &Ui, rect: Rect, id: ObjectId) {
        let response = ui.interact(rect, Id::new(("hierarchy_arrow", id)), Sense::click());
        if response.clicked() && !self.collapsed.remove(&id) {
            self.collapsed.insert(id);
        }
        let center = rect.center();
        let points = if self.collapsed.contains(&id) {
            [(-2.0, -4.0), (3.0, 0.0), (-2.0, 4.0)]
        } else {
            [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)]
        };
        let points = points.map(|(x, y)| center + vec2(x, y)).to_vec();
        ui.painter().add(Shape::convex_polygon(
            points,
            theme::TEXT_WEAK,
            Stroke::NONE,
        ));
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
                egui::FontId::proportional(12.0),
                theme::TEXT_STRONG,
            );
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
            DropPosition::Into => painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside),
        };
        if response.dnd_release_payload::<ObjectId>().is_some() {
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
    if let Some(dragged) = response.dnd_release_payload::<ObjectId>() {
        actions.push(Action::Move {
            object: *dragged,
            parent: None,
            index: None,
        });
    }
    response.context_menu(|ui| {
        if let Some(template) = object_menu(ui) {
            actions.push(Action::Create(template, None));
        }
    });
}

fn object_context_menu(ui: &mut Ui, id: ObjectId, can_paste: bool, actions: &mut Vec<Action>) {
    theme::style_menu(ui);
    for (title, enabled, action) in [
        ("Rename", true, Action::StartRenaming(id)),
        ("Copy", true, Action::Copy),
        ("Paste", can_paste, Action::Paste),
        ("Duplicate", true, Action::Duplicate),
        ("Delete", true, Action::Delete),
    ] {
        ui.add_enabled_ui(enabled, |ui| {
            if theme::menu_item(ui, title, false).clicked() {
                actions.push(action);
                ui.close();
            }
        });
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
