//! The Rect Transform in the Inspector.

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use engine_editor::{
    SceneEditor,
    engine_scene::{
        ObjectId,
        glam::{Vec2, vec2 as glam_vec2},
        ui::{RectTransform, canvas_of, is_in_layout_group, layout_canvas},
    },
    theme,
};

use crate::reflect_ui::{self, Mixed};

/// Anchors along one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Preset {
    /// Both anchors at this place, from 0 to 1.
    At(f32),
    Stretch,
}

const PRESETS: [Preset; 4] = [
    Preset::At(0.0),
    Preset::At(0.5),
    Preset::At(1.0),
    Preset::Stretch,
];

impl Preset {
    fn anchors(self) -> [f32; 2] {
        match self {
            Self::At(place) => [place, place],
            Self::Stretch => [0.0, 1.0],
        }
    }
}

/// `objects` ends with the one whose values are shown.
pub fn show(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], mixed: &Mixed) {
    let Some(rect) = objects
        .last()
        .and_then(|id| scene.scene().component::<RectTransform>(*id))
        .copied()
    else {
        return;
    };
    let in_canvas = objects.iter().all(|id| scene.scene().parent(*id).is_some());
    if !in_canvas {
        let mut size = rect.size_delta;
        let names = ["Width", "Height"];
        let changed = reflect_ui::numbers_row(
            ui,
            "Size",
            names,
            36.0,
            size.as_mut(),
            1.0,
            mixed.axes("size_delta"),
        );
        edit(scene, objects, changed, |rect, axis| {
            rect.size_delta[axis] = size[axis]
        });
        ui.weak(
            "Used by canvases in the world. On the screen, a canvas is as large as the screen.",
        );
        return;
    }

    if objects
        .iter()
        .any(|id| is_in_layout_group(scene.scene(), *id))
    {
        ui.weak("The layout group above decides where this element is.");
    }
    theme::property(ui, "Anchor Preset", |ui| {
        ui.menu_button(preset_name(&rect), |ui| {
            preset_menu(ui, scene, objects, &rect)
        });
    });
    // Whether the element grows with its parent decides which values are useful.
    for (axis, label, names) in [
        (0, "Horizontal", [["Pos X", "Width"], ["Left", "Right"]]),
        (1, "Vertical", [["Pos Y", "Height"], ["Bottom", "Top"]]),
    ] {
        let is_mixed = [
            mixed.axes::<2>("anchored_position")[axis],
            mixed.axes::<2>("size_delta")[axis],
        ];
        let is_stretched = rect.anchor_min[axis] != rect.anchor_max[axis];
        if is_stretched {
            let mut margins = margins(&rect, axis);
            let mixed = [is_mixed[0] || is_mixed[1]; 2];
            let changed =
                reflect_ui::numbers_row(ui, label, names[1], 36.0, &mut margins, 1.0, mixed);
            edit(scene, objects, changed, |rect, side| {
                let mut values = self::margins(rect, axis);
                values[side] = margins[side];
                set_margins(rect, axis, values);
            });
        } else {
            let mut values = [rect.anchored_position[axis], rect.size_delta[axis]];
            let changed =
                reflect_ui::numbers_row(ui, label, names[0], 36.0, &mut values, 1.0, is_mixed);
            edit(scene, objects, changed, |rect, part| match part {
                0 => rect.anchored_position[axis] = values[0],
                _ => rect.size_delta[axis] = values[1],
            });
        }
    }
    type Field = fn(&mut RectTransform) -> &mut Vec2;
    let fields: [(&str, &str, Field); 3] = [
        ("Anchor Min", "anchor_min", |rect| &mut rect.anchor_min),
        ("Anchor Max", "anchor_max", |rect| &mut rect.anchor_max),
        ("Pivot", "pivot", |rect| &mut rect.pivot),
    ];
    for (label, name, field) in fields {
        let mut copy = rect;
        let mut value = *field(&mut copy);
        let changed = reflect_ui::vector_row(ui, label, value.as_mut(), 0.01, mixed.axes(name));
        edit(scene, objects, changed, |rect, axis| {
            field(rect)[axis] = value[axis]
        });
    }
}

fn edit(
    scene: &mut SceneEditor,
    objects: &[ObjectId],
    changed: [bool; 2],
    change: impl Fn(&mut RectTransform, usize),
) {
    for part in [0, 1] {
        if changed[part] {
            for id in objects {
                scene
                    .scene_mut()
                    .edit_component(*id, |rect: &mut RectTransform| change(rect, part));
            }
        }
    }
}

/// The distances to the anchors at the left and right, or at the bottom and top.
fn margins(rect: &RectTransform, axis: usize) -> [f32; 2] {
    let (position, size, pivot) = (
        rect.anchored_position[axis],
        rect.size_delta[axis],
        rect.pivot[axis],
    );
    [position - size * pivot, -(position + size * (1.0 - pivot))]
}

fn set_margins(rect: &mut RectTransform, axis: usize, [low, high]: [f32; 2]) {
    let size = -(low + high);
    rect.size_delta[axis] = size;
    rect.anchored_position[axis] = low + size * rect.pivot[axis];
}

/// Changes the anchors along one axis. The element stays where it is, or, with
/// `parent` being unknown, moves with its anchors.
fn set_anchors(rect: &mut RectTransform, axis: usize, new: [f32; 2], parent: Option<f32>) {
    match parent {
        Some(parent) => {
            let [low, high] = margins(rect, axis);
            // Relative to the edges of the parent.
            let start = rect.anchor_min[axis] * parent + low;
            let end = rect.anchor_max[axis] * parent - high;
            let margins = [start - new[0] * parent, new[1] * parent - end];
            set_margins(rect, axis, margins);
        }
        None => {
            rect.anchored_position[axis] = 0.0;
            if new[0] == new[1] {
                rect.pivot[axis] = new[0];
            } else {
                rect.size_delta[axis] = 0.0;
            }
        }
    }
    [rect.anchor_min[axis], rect.anchor_max[axis]] = new;
}

fn preset_of(rect: &RectTransform, axis: usize) -> Option<Preset> {
    let anchors = [rect.anchor_min[axis], rect.anchor_max[axis]];
    PRESETS.into_iter().find(|p| p.anchors() == anchors)
}

fn preset_name(rect: &RectTransform) -> String {
    let name = |axis: usize, names: [&'static str; 3]| match preset_of(rect, axis) {
        Some(Preset::At(place)) => names[(place * 2.0) as usize],
        Some(Preset::Stretch) => "Stretch",
        None => "Custom",
    };
    let vertical = name(1, ["Bottom", "Middle", "Top"]);
    let horizontal = name(0, ["Left", "Center", "Right"]);
    format!("{vertical} / {horizontal}")
}

fn preset_menu(ui: &mut Ui, scene: &mut SceneEditor, objects: &[ObjectId], shown: &RectTransform) {
    const CELL: f32 = 40.0;
    ui.weak("Hold Alt to also move the element there");
    let rows = [
        Preset::At(1.0),
        Preset::At(0.5),
        Preset::At(0.0),
        Preset::Stretch,
    ];
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    for vertical in rows {
        ui.horizontal(|ui| {
            for horizontal in PRESETS {
                let (rect, response) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                let is_current = preset_of(shown, 0) == Some(horizontal)
                    && preset_of(shown, 1) == Some(vertical);
                paint_preset(
                    ui,
                    rect,
                    horizontal,
                    vertical,
                    is_current,
                    response.hovered(),
                );
                if response.clicked() {
                    let moves = ui.input(|input| input.modifiers.alt);
                    for id in objects {
                        let parent = parent_size(scene, *id).filter(|_| !moves);
                        scene
                            .scene_mut()
                            .edit_component(*id, |rect: &mut RectTransform| {
                                let anchors = [horizontal, vertical].map(Preset::anchors);
                                for axis in [0, 1] {
                                    let parent = parent.map(|size| size[axis]);
                                    set_anchors(rect, axis, anchors[axis], parent);
                                }
                            });
                    }
                    ui.close();
                }
            }
        });
    }
}

fn paint_preset(
    ui: &Ui,
    rect: Rect,
    horizontal: Preset,
    vertical: Preset,
    is_current: bool,
    is_hovered: bool,
) {
    let painter = ui.painter();
    let background = if is_current {
        theme::HIGHLIGHT
    } else {
        theme::INPUT
    };
    painter.rect_filled(rect, 2.0, background);
    let border = if is_hovered {
        theme::TEXT_STRONG
    } else {
        theme::TEXT_WEAK
    };
    let parent = rect.shrink(7.0);
    painter.rect_stroke(parent, 0.0, Stroke::new(1.0, border), StrokeKind::Middle);
    let place = |preset: Preset, low: f32, high: f32| match preset {
        Preset::At(place) => {
            let start = low + (high - low - 10.0) * place;
            (start, start + 10.0)
        }
        Preset::Stretch => (low, high),
    };
    let x = place(horizontal, parent.left(), parent.right());
    let (top, bottom) = {
        // Anchors count from the bottom.
        let (low, high) = place(vertical, -parent.bottom(), -parent.top());
        (-high, -low)
    };
    let element = Rect::from_min_max(egui::pos2(x.0, top), egui::pos2(x.1, bottom));
    painter.rect_filled(element.shrink(1.5), 1.0, theme::SELECTION_OUTLINE);
}

/// The size of the element or canvas above an object.
fn parent_size(editor: &SceneEditor, id: ObjectId) -> Option<Vec2> {
    let scene = editor.scene();
    let parent = scene.parent(id)?;
    let canvas = canvas_of(scene, parent)?;
    let layout = layout_canvas(
        scene,
        scene.entity(canvas)?,
        scene.world_matrix(canvas),
        editor.screen_size(),
    );
    let size = layout.get(scene.entity(parent)?)?.size();
    Some(glam_vec2(size.x, size.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_stay_in_place_when_anchors_change() {
        let mut rect = RectTransform {
            anchored_position: glam_vec2(30.0, 0.0),
            pivot: glam_vec2(0.0, 0.5),
            ..RectTransform::with_size(100.0, 40.0)
        };
        // From 130 to 230 in a parent with a width of 200.
        set_anchors(&mut rect, 0, [0.0, 1.0], Some(200.0));
        assert_eq!(margins(&rect, 0), [130.0, -30.0]);
        assert_eq!(rect.size_delta.x, -100.0);
        set_anchors(&mut rect, 0, [1.0, 1.0], Some(200.0));
        assert_eq!(
            (rect.size_delta.x, rect.anchored_position.x),
            (100.0, -70.0)
        );

        set_anchors(&mut rect, 0, [1.0, 1.0], None);
        assert_eq!((rect.pivot.x, rect.anchored_position.x), (1.0, 0.0));
        assert_eq!(rect.size_delta.x, 100.0);
        set_anchors(&mut rect, 1, [0.0, 1.0], None);
        assert_eq!(margins(&rect, 1), [0.0, 0.0]);
        assert_eq!(preset_name(&rect), "Stretch / Right");
    }
}
