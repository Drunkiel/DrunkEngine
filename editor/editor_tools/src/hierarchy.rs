use std::collections::HashSet;

use egui::{
    Id, Key, Label, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, Ui, UiBuilder,
    pos2, vec2,
};
use engine_editor::{
    EditorContext, EditorWindow, SceneEditor,
    engine_scene::{ObjectId, templates::ObjectTemplate},
    object_menu, theme,
};

use crate::renaming::{Renaming, RenamingResult};

const ROW_HEIGHT: f32 = 18.0;
const INDENT: f32 = 14.0;

/// The objects of the scene as a tree.
#[derive(Default)]
pub struct Hierarchy {
    collapsed: HashSet<ObjectId>,
    renaming: Option<Renaming<ObjectId>>,
}

/// Changes are made after drawing, because drawing needs the scene as it is.
enum Action {
    Select(Option<ObjectId>),
    StartRenaming(ObjectId),
    Create(ObjectTemplate, Option<ObjectId>),
    Duplicate(ObjectId),
    Delete(ObjectId),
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
            self.read_keys(ui, scene, &mut actions);
        }

        ui.label(RichText::new(scene.name()).strong());
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for object in scene.scene().siblings(None) {
                    self.object_row(ui, scene, object, 0, &mut actions);
                }
                empty_area(ui, &mut actions);
            });

        for action in actions {
            self.apply(action, scene);
        }
    }
}

impl Hierarchy {
    fn read_keys(&mut self, ui: &Ui, scene: &SceneEditor, actions: &mut Vec<Action>) {
        let Some(selection) = scene.selection() else {
            return;
        };
        ui.input(|input| {
            if input.key_pressed(Key::Delete) {
                actions.push(Action::Delete(selection));
            }
            if input.key_pressed(Key::F2) {
                actions.push(Action::StartRenaming(selection));
            }
        });
    }

    fn apply(&mut self, action: Action, scene: &mut SceneEditor) {
        match action {
            Action::Select(object) => scene.select(object),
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
            Action::Duplicate(object) => {
                scene.select(Some(object));
                scene.duplicate_selection();
            }
            Action::Delete(object) => {
                scene.select(Some(object));
                scene.delete_selection();
            }
            Action::Move {
                object,
                parent,
                index,
            } => {
                scene.scene_mut().move_to(object, parent, index);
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
        id: ObjectId,
        depth: usize,
        actions: &mut Vec<Action>,
    ) {
        let children = scene.scene().siblings(Some(id));
        let Some(object) = scene.scene().object(id) else {
            return;
        };
        let (name, active) = (object.name.clone(), object.active);

        let size = vec2(ui.available_width(), ROW_HEIGHT);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let response = ui.interact(
            rect,
            Id::new(("hierarchy_row", id)),
            Sense::click_and_drag(),
        );
        let is_selected = scene.selection() == Some(id);
        if is_selected {
            ui.painter().rect_filled(rect, 0.0, theme::HIGHLIGHT);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, theme::ROW_ALTERNATE);
        }

        let left = rect.left() + depth as f32 * INDENT;
        if !children.is_empty() {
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

        if response.clicked() || response.secondary_clicked() {
            actions.push(Action::Select(Some(id)));
        }
        if response.double_clicked() {
            actions.push(Action::StartRenaming(id));
        }
        response.context_menu(|ui| object_context_menu(ui, id, actions));
        self.drag_and_drop(ui, scene, id, &name, &response, actions);

        if !self.collapsed.contains(&id) {
            for child in children {
                self.object_row(ui, scene, child, depth + 1, actions);
            }
        }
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
        if response.dragged()
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            let painter = ui
                .ctx()
                .layer_painter(egui::LayerId::new(egui::Order::Tooltip, response.id));
            painter.text(
                pointer + vec2(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                name,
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

/// The space below the objects: deselects, creates roots, and is where objects
/// can be dropped to remove them from their parent.
fn empty_area(ui: &mut Ui, actions: &mut Vec<Action>) {
    let size = vec2(
        ui.available_width(),
        ui.available_height().max(ROW_HEIGHT * 2.0),
    );
    let (_, response) = ui.allocate_exact_size(size, Sense::click());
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

fn object_context_menu(ui: &mut Ui, id: ObjectId, actions: &mut Vec<Action>) {
    theme::style_menu(ui);
    for (title, action) in [
        ("Rename", Action::StartRenaming(id)),
        ("Duplicate", Action::Duplicate(id)),
        ("Delete", Action::Delete(id)),
    ] {
        if theme::menu_item(ui, title, false).clicked() {
            actions.push(action);
            ui.close();
        }
    }
    ui.separator();
    if let Some(template) = object_menu(ui) {
        actions.push(Action::Create(template, Some(id)));
    }
}
