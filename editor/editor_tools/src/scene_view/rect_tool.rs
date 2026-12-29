//! Moves and resizes elements of user interfaces.

use egui::{CursorIcon, Painter, Pos2, Stroke, Ui};
use engine_editor::{
    engine_scene::{
        ObjectId, Scene,
        glam::{Mat4, Vec2, Vec3},
        ui::{Element, RectTransform, canvas_of, layout_canvas},
    },
    theme,
};

use super::gizmo::{Pointer, ViewInfo};

/// How close the pointer has to be to grab an edge, in points.
const GRAB_DISTANCE: f32 = 7.0;
/// Shorter movements are clicks, which select what is under the pointer.
const MIN_DRAG: f32 = 4.0;
/// Units of the canvas.
const SNAP: f32 = 10.0;

/// The part of the element that is moved along each axis: the low side, everything, or
/// the high side.
type Sides = [Side; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Low,
    None,
    High,
}

#[derive(Default)]
pub struct RectTool {
    drag: Option<Drag>,
}

struct Drag {
    /// `None` moves the elements.
    sides: Option<Sides>,
    start_pointer: Pos2,
    /// The point in the world that was grabbed.
    grabbed: Vec3,
    /// The active element when the drag started.
    element: Element,
    objects: Vec<(ObjectId, RectTransform, Element)>,
    has_moved: bool,
}

/// How the tool uses the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerUse {
    /// Dragging must not do anything else.
    pub drag: bool,
    /// A click must not select anything.
    pub click: bool,
}

/// The element that belongs to an object. `None` if it is not visible.
fn element_of(scene: &Scene, id: ObjectId, screen: Vec2) -> Option<Element> {
    let canvas = canvas_of(scene, id)?;
    let matrix = scene.world_matrix(canvas);
    let layout = layout_canvas(scene, scene.entity(canvas)?, matrix, screen);
    layout.get(scene.entity(id)?).copied()
}

impl RectTool {
    /// `screen` is the size of the screen in pixels.
    #[allow(
        clippy::too_many_arguments,
        reason = "the same as for the other handles"
    )]
    pub fn show(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        info: &ViewInfo,
        scene: &mut Scene,
        objects: &[ObjectId],
        active: ObjectId,
        screen: Vec2,
        pointer: &Pointer,
    ) -> PointerUse {
        let mut result = PointerUse::default();
        if !pointer.down {
            // The click that ends a drag is not a new selection.
            result.click = self.drag.take().is_some_and(|drag| drag.has_moved);
        }
        let Some(element) = element_of(scene, active, screen) else {
            return result;
        };
        let corners = element.corners().map(|corner| info.project(corner));
        if let [Some(a), Some(b), Some(c), Some(d)] = corners {
            for [from, to] in [[a, b], [b, c], [c, d], [d, a]] {
                painter.line_segment([from, to], Stroke::new(1.5, theme::HIGHLIGHT));
            }
            for corner in [a, b, c, d] {
                painter.circle_filled(corner, 4.0, theme::TEXT_STRONG);
            }
        }
        if let Some(center) = info.project(element.matrix.w_axis.truncate()) {
            painter.circle_stroke(center, 5.0, Stroke::new(1.5, theme::HIGHLIGHT));
        }

        let Some(position) = pointer.position else {
            return result;
        };
        let hovered = sides_at(info, &element, position);
        let shown = self.drag.as_ref().map(|drag| drag.sides).or(hovered);
        if let Some(sides) = shown {
            ui.ctx().set_cursor_icon(cursor(sides));
        }
        if pointer.pressed
            && let Some(sides) = hovered
            && let Some(grabbed) = point_on(info, &element, position)
        {
            let start = |id: &ObjectId| {
                let rect = *scene.component::<RectTransform>(*id)?;
                Some((*id, rect, element_of(scene, *id, screen)?))
            };
            self.drag = Some(Drag {
                sides,
                start_pointer: position,
                grabbed,
                element,
                objects: objects.iter().filter_map(start).collect(),
                has_moved: false,
            });
        }
        if let Some(drag) = &mut self.drag {
            result.drag = true;
            drag.has_moved |= drag.start_pointer.distance(position) >= MIN_DRAG;
            if drag.has_moved
                && let Some(point) = point_on(info, &drag.element, position)
            {
                let offset = point - drag.grabbed;
                let step = if pointer.snap { SNAP } else { 1.0 };
                for (id, start, element) in &drag.objects {
                    let rect = changed(
                        start,
                        element,
                        scene_transform(scene, *id),
                        drag.sides,
                        offset,
                        step,
                    );
                    if scene.component::<RectTransform>(*id) != Some(&rect) {
                        scene.edit_component(*id, |value: &mut RectTransform| *value = rect);
                    }
                }
            }
        }
        // Edges are only for resizing. A click inside can mean an element in front.
        result.drag |= hovered.is_some();
        result.click |= hovered.is_some_and(|sides| sides.is_some());
        result
    }
}

/// Rotation and scale of an object relative to its parent.
fn scene_transform(scene: &Scene, id: ObjectId) -> Mat4 {
    use engine_editor::engine_scene::components::Transform;
    let transform = scene
        .component::<Transform>(id)
        .copied()
        .unwrap_or_default();
    Mat4::from_scale_rotation_translation(transform.scale, transform.quaternion(), Vec3::ZERO)
}

/// Where the pointer is in the plane of an element.
fn point_on(info: &ViewInfo, element: &Element, position: Pos2) -> Option<Vec3> {
    let ray = info.ray(position);
    let normal = element.matrix.transform_vector3(Vec3::Z).try_normalize()?;
    let origin = element.matrix.w_axis.truncate();
    Some(ray.at(ray.hit_plane(origin, normal)?))
}

/// What the pointer can grab. `Some(None)` is the inside.
fn sides_at(info: &ViewInfo, element: &Element, position: Pos2) -> Option<Option<Sides>> {
    let [a, b, _, d] = element.corners().map(|corner| info.project(corner));
    let (a, b, d) = (a?, b?, d?);
    let local = |start: Pos2, end: Pos2| {
        let (axis, offset) = (end - start, position - start);
        let length = axis.length().max(1e-3);
        (offset.dot(axis) / length, length)
    };
    let side = |(along, length): (f32, f32)| {
        if along < -GRAB_DISTANCE || along > length + GRAB_DISTANCE {
            return None;
        }
        // Small elements would otherwise have no inside.
        let distance = GRAB_DISTANCE.min(length / 4.0).max(2.0);
        Some(if along <= distance {
            Side::Low
        } else if along >= length - distance {
            Side::High
        } else {
            Side::None
        })
    };
    let sides = [side(local(a, b))?, side(local(a, d))?];
    Some((sides != [Side::None; 2]).then_some(sides))
}

/// Applies a movement in the world to an element.
fn changed(
    start: &RectTransform,
    element: &Element,
    own: Mat4,
    sides: Option<Sides>,
    offset: Vec3,
    step: f32,
) -> RectTransform {
    let round = |value: Vec2| (value / step).round() * step;
    let mut rect = *start;
    let Some(sides) = sides else {
        let parent = element.matrix * own.inverse();
        let moved = parent.inverse().transform_vector3(offset).truncate();
        if moved.is_finite() {
            rect.anchored_position = round(start.anchored_position + moved);
        }
        return rect;
    };
    let local = element.matrix.inverse().transform_vector3(offset);
    if !local.is_finite() {
        return rect;
    }
    let mut pivot_moved = Vec2::ZERO;
    for axis in [0, 1] {
        let old = element.size()[axis];
        let (growth, share) = match sides[axis] {
            Side::Low => (-local[axis], start.pivot[axis] - 1.0),
            Side::High => (local[axis], start.pivot[axis]),
            Side::None => continue,
        };
        let size = ((old + growth) / step).round() * step;
        let growth = size.max(0.0) - old;
        rect.size_delta[axis] += growth;
        // The other side stays where it is.
        pivot_moved[axis] = growth * share;
    }
    rect.anchored_position += own.transform_vector3(pivot_moved.extend(0.0)).truncate();
    rect
}

fn cursor(sides: Option<Sides>) -> CursorIcon {
    match sides {
        None => CursorIcon::Move,
        Some([_, Side::None]) => CursorIcon::ResizeHorizontal,
        Some([Side::None, _]) => CursorIcon::ResizeVertical,
        Some([x, y]) if x == y => CursorIcon::ResizeNeSw,
        Some(_) => CursorIcon::ResizeNwSe,
    }
}

#[cfg(test)]
mod tests {
    use engine_editor::engine_scene::glam::vec2;

    use super::*;

    #[test]
    fn elements_are_moved_and_resized() {
        let start = RectTransform::with_size(100.0, 50.0);
        let element = |matrix| Element {
            entity: engine_editor::engine_scene::bevy_ecs::entity::Entity::PLACEHOLDER,
            matrix,
            min: vec2(-50.0, -25.0),
            max: vec2(50.0, 25.0),
            clip: 0,
        };
        // A canvas in the world with a scale of 0.1.
        let small = element(Mat4::from_scale(Vec3::splat(0.1)));
        let offset = Vec3::new(1.04, -2.0, 0.0);
        let moved = changed(&start, &small, Mat4::IDENTITY, None, offset, 1.0);
        assert_eq!(moved.anchored_position, vec2(10.0, -20.0));

        let sides = Some([Side::High, Side::None]);
        let wide = changed(&start, &small, Mat4::IDENTITY, sides, offset, 1.0);
        assert_eq!(wide.size_delta, vec2(110.0, 50.0));
        assert_eq!(wide.anchored_position, vec2(5.0, 0.0));
        let sides = Some([Side::Low, Side::High]);
        let result = changed(&start, &small, Mat4::IDENTITY, sides, offset, 10.0);
        assert_eq!(result.size_delta, vec2(90.0, 30.0));
        assert_eq!(result.anchored_position, vec2(5.0, -10.0));

        // Turned by 90 degrees, its X axis points up.
        let turn = Mat4::from_rotation_z(90_f32.to_radians());
        let sides = Some([Side::High, Side::None]);
        let offset = Vec3::new(0.0, 20.0, 0.0);
        let result = changed(&start, &element(turn), turn, sides, offset, 1.0);
        assert_eq!(result.size_delta, vec2(120.0, 50.0));
        assert!(result.anchored_position.abs_diff_eq(vec2(0.0, 10.0), 1e-3));
    }
}
