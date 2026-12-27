//! Handles for moving, rotating and scaling the selected object.

use std::f32::consts::TAU;

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};
use engine_editor::{
    engine_scene::{
        ObjectId, Scene,
        components::Transform,
        glam::{Mat4, Quat, Vec3, vec2},
        picking::Ray,
    },
    theme,
};

/// Length of the handles in points.
const SIZE: f32 = 90.0;
const HIT_DISTANCE: f32 = 7.0;
const CIRCLE_POINTS: usize = 64;

/// Steps while Ctrl is held.
const SNAP_POSITION: f32 = 0.25;
const SNAP_ANGLE: f32 = 15.0;
const SNAP_SCALE: f32 = 0.1;

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const COLORS: [Color32; 3] = [theme::AXIS_X, theme::AXIS_Y, theme::AXIS_Z];
const HOVERED: Color32 = Color32::from_rgb(0xff, 0xe0, 0x4a);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// Only selects.
    View,
    #[default]
    Move,
    Rotate,
    Scale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handle {
    /// Index of the axis.
    Axis(usize),
    /// Index of the axis that stays the same.
    Plane(usize),
    Center,
}

struct Drag {
    handle: Handle,
    object: ObjectId,
    /// The transform relative to the parent, and the world matrix of the parent.
    start: Transform,
    parent: Mat4,
    origin: Vec3,
    axes: [Vec3; 3],
    /// Value under the pointer when the drag started. Its meaning depends on the
    /// tool.
    grabbed: Vec3,
    start_pointer: Pos2,
}

/// How the picture relates to the world.
pub struct ViewInfo {
    pub rect: Rect,
    pub view: Mat4,
    pub projection: Mat4,
    pub camera_position: Vec3,
    /// Length in the world that covers one point on the screen at a depth of one.
    pub units_per_point: f32,
}

impl ViewInfo {
    /// `None` for points behind the camera.
    pub fn project(&self, point: Vec3) -> Option<Pos2> {
        let clip = self.projection * self.view * point.extend(1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some(pos2(
            self.rect.left() + (ndc.x * 0.5 + 0.5) * self.rect.width(),
            self.rect.top() + (0.5 - ndc.y * 0.5) * self.rect.height(),
        ))
    }

    pub fn ray(&self, pointer: Pos2) -> Ray {
        let position = (pointer - self.rect.min) / self.rect.size();
        Ray::through_view(self.view, self.projection, vec2(position.x, position.y))
    }

    fn depth(&self, point: Vec3) -> f32 {
        (self.projection * self.view * point.extend(1.0)).w
    }
}

#[derive(Default)]
pub struct Gizmo {
    pub tool: Tool,
    pub use_local_axes: bool,
    drag: Option<Drag>,
}

/// What the pointer does this frame.
pub struct Pointer {
    pub position: Option<Pos2>,
    /// The main button was pressed in this frame, on the picture.
    pub pressed: bool,
    pub down: bool,
    pub snap: bool,
}

impl Gizmo {
    /// Draws the handles and changes the object. Returns whether the gizmo uses the
    /// pointer, so that a click should not select anything.
    pub fn show(
        &mut self,
        painter: &Painter,
        info: &ViewInfo,
        scene: &mut Scene,
        object: ObjectId,
        pointer: &Pointer,
    ) -> bool {
        let tool = self.tool;
        if !pointer.down || self.drag.as_ref().is_some_and(|drag| drag.object != object) {
            self.drag = None;
        }
        if tool == Tool::View {
            return false;
        }
        let matrix = scene.world_matrix(object);
        let origin = matrix.transform_point3(Vec3::ZERO);
        let depth = info.depth(origin);
        if depth <= 1e-3 {
            return false;
        }
        let length = SIZE * info.units_per_point * depth;
        let (_, rotation, _) = matrix.to_scale_rotation_translation();
        // Scale always follows the axes of the object, because anything else would
        // need shear.
        let axes = if self.use_local_axes || tool == Tool::Scale {
            AXES.map(|axis| rotation * axis)
        } else {
            AXES
        };

        let hovered = match &self.drag {
            Some(drag) => Some(drag.handle),
            None => pointer
                .position
                .and_then(|pointer| hit(info, tool, origin, axes, length, pointer)),
        };
        if pointer.pressed
            && self.drag.is_none()
            && let (Some(handle), Some(position)) = (hovered, pointer.position)
            && let Some(start) = scene.component::<Transform>(object).copied()
        {
            let parent = scene
                .parent(object)
                .map_or(Mat4::IDENTITY, |parent| scene.world_matrix(parent));
            let mut drag = Drag {
                handle,
                object,
                start,
                parent,
                origin,
                axes,
                grabbed: Vec3::ZERO,
                start_pointer: position,
            };
            if let Some(grabbed) = drag.value(tool, info, position) {
                drag.grabbed = grabbed;
                self.drag = Some(drag);
            }
        }
        if let (Some(drag), Some(position)) = (&self.drag, pointer.position)
            && let Some(transform) = drag.apply(tool, info, position, pointer.snap)
            && scene.component::<Transform>(object) != Some(&transform)
        {
            scene.edit_component(object, |value: &mut Transform| *value = transform);
        }

        paint(painter, info, tool, origin, axes, length, hovered);
        hovered.is_some()
    }
}

impl Drag {
    /// What the pointer points at: a position for the Move and Scale tools, a
    /// direction from the center for the Rotate tool.
    fn value(&self, tool: Tool, info: &ViewInfo, pointer: Pos2) -> Option<Vec3> {
        let ray = info.ray(pointer);
        match (tool, self.handle) {
            (Tool::Rotate, Handle::Axis(axis)) => {
                let distance = ray.hit_plane(self.origin, self.axes[axis])?;
                (ray.at(distance) - self.origin).try_normalize()
            }
            (_, Handle::Axis(axis)) => {
                // The plane through the axis that faces the camera the most.
                let axis = self.axes[axis];
                let to_camera = info.camera_position - self.origin;
                let normal = axis.cross(to_camera).cross(axis).try_normalize()?;
                let distance = ray.hit_plane(self.origin, normal)?;
                let along = (ray.at(distance) - self.origin).dot(axis);
                Some(axis * along)
            }
            (_, Handle::Plane(axis)) => {
                let distance = ray.hit_plane(self.origin, self.axes[axis])?;
                Some(ray.at(distance) - self.origin)
            }
            (_, Handle::Center) => Some(Vec3::ZERO),
        }
    }

    fn apply(&self, tool: Tool, info: &ViewInfo, pointer: Pos2, snap: bool) -> Option<Transform> {
        let value = self.value(tool, info, pointer)?;
        let mut result = self.start;
        match (tool, self.handle) {
            (Tool::Move, _) => {
                let mut offset = value - self.grabbed;
                if snap {
                    offset = self
                        .axes
                        .map(|axis| axis * snapped(offset.dot(axis), SNAP_POSITION))
                        .into_iter()
                        .sum();
                }
                if self.parent.determinant().abs() < 1e-12 {
                    return None;
                }
                let position = self.parent.inverse().transform_point3(self.origin + offset);
                // Only change the axes that moved, so that typed values stay exact.
                for i in 0..3 {
                    if (position[i] - self.start.position[i]).abs() > 1e-5 {
                        result.position[i] = snapped(position[i], 0.001);
                    }
                }
            }
            (Tool::Rotate, Handle::Axis(axis)) => {
                let axis = self.axes[axis];
                let sin = self.grabbed.cross(value).dot(axis);
                let mut angle = sin.atan2(self.grabbed.dot(value));
                if snap {
                    angle = snapped(angle.to_degrees(), SNAP_ANGLE).to_radians();
                }
                let (_, parent, _) = self.parent.to_scale_rotation_translation();
                let rotation = parent * self.start.quaternion();
                let rotated = Quat::from_axis_angle(axis, angle) * rotation;
                result.set_quaternion(parent.inverse() * rotated);
            }
            (Tool::Scale, Handle::Axis(axis)) => {
                let direction = self.axes[axis];
                let grabbed = self.grabbed.dot(direction);
                if grabbed.abs() < 1e-6 {
                    return None;
                }
                let scale = self.start.scale[axis] * value.dot(direction) / grabbed;
                let step = if snap { SNAP_SCALE } else { 0.001 };
                result.scale[axis] = snapped(scale, step);
            }
            (Tool::Scale, Handle::Center) => {
                let moved = pointer - self.start_pointer;
                let factor = 1.0 + (moved.x - moved.y) / 100.0;
                let step = if snap { SNAP_SCALE } else { 0.001 };
                result.scale = self.start.scale.map(|scale| snapped(scale * factor, step));
            }
            _ => return None,
        }
        Some(result)
    }
}

fn snapped(value: f32, step: f32) -> f32 {
    // Dividing by a whole number is exact for steps such as 0.001.
    let steps_per_unit = (1.0 / step).round();
    if steps_per_unit >= 1.0 && (steps_per_unit * step - 1.0).abs() < 1e-3 {
        (value * steps_per_unit).round() / steps_per_unit
    } else {
        (value / step).round() * step
    }
}

/// Corners of the square for moving along two axes.
fn plane_corners(origin: Vec3, axes: [Vec3; 3], fixed: usize, length: f32) -> [Vec3; 4] {
    let (a, b) = (axes[(fixed + 1) % 3], axes[(fixed + 2) % 3]);
    let (near, far) = (length * 0.2, length * 0.38);
    [(near, near), (far, near), (far, far), (near, far)].map(|(x, y)| origin + a * x + b * y)
}

/// The visible half of the circle around an axis.
fn circle(info: &ViewInfo, origin: Vec3, axis: Vec3, radius: f32) -> Vec<Pos2> {
    let (a, b) = axis.any_orthonormal_pair();
    let to_camera = (info.camera_position - origin).normalize_or(Vec3::Y);
    let front = |angle: f32| (a * angle.cos() + b * angle.sin()).dot(to_camera);
    // Start on the back, so that the visible part is not split in two.
    let start = (0..CIRCLE_POINTS)
        .map(|i| i as f32 / CIRCLE_POINTS as f32 * TAU)
        .min_by(|x, y| front(*x).total_cmp(&front(*y)))
        .unwrap_or(0.0);
    (0..=CIRCLE_POINTS)
        .map(|i| start + i as f32 / CIRCLE_POINTS as f32 * TAU)
        .filter(|angle| front(*angle) >= -0.02)
        .filter_map(|angle| info.project(origin + (a * angle.cos() + b * angle.sin()) * radius))
        .collect()
}

fn hit(
    info: &ViewInfo,
    tool: Tool,
    origin: Vec3,
    axes: [Vec3; 3],
    length: f32,
    pointer: Pos2,
) -> Option<Handle> {
    let center = info.project(origin)?;
    if tool == Tool::Scale && center.distance(pointer) < HIT_DISTANCE + 3.0 {
        return Some(Handle::Center);
    }
    if tool == Tool::Move {
        for axis in 0..3 {
            let corners = plane_corners(origin, axes, axis, length).map(|p| info.project(p));
            if let [Some(a), Some(b), Some(c), Some(d)] = corners
                && is_inside([a, b, c, d], pointer)
            {
                return Some(Handle::Plane(axis));
            }
        }
    }
    (0..3)
        .filter_map(|axis| {
            let distance = if tool == Tool::Rotate {
                circle(info, origin, axes[axis], length)
                    .windows(2)
                    .map(|line| distance_to_line(pointer, line[0], line[1]))
                    .min_by(f32::total_cmp)?
            } else {
                let end = info.project(origin + axes[axis] * length)?;
                // An axis that points at the camera cannot be used.
                if center.distance(end) < 8.0 {
                    return None;
                }
                distance_to_line(pointer, center, end)
            };
            (distance < HIT_DISTANCE).then_some((distance, axis))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, axis)| Handle::Axis(axis))
}

fn distance_to_line(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let line = b - a;
    let length_squared = line.length_sq();
    if length_squared < 1e-6 {
        return point.distance(a);
    }
    let along = ((point - a).dot(line) / length_squared).clamp(0.0, 1.0);
    point.distance(a + line * along)
}

/// Whether a point is inside a convex shape.
fn is_inside(corners: [Pos2; 4], point: Pos2) -> bool {
    let side = |i: usize| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        (b - a).rot90().dot(point - a)
    };
    let sides = [0, 1, 2, 3].map(side);
    sides.iter().all(|s| *s > 0.0) || sides.iter().all(|s| *s < 0.0)
}

fn paint(
    painter: &Painter,
    info: &ViewInfo,
    tool: Tool,
    origin: Vec3,
    axes: [Vec3; 3],
    length: f32,
    hovered: Option<Handle>,
) {
    let Some(center) = info.project(origin) else {
        return;
    };
    let color = |handle: Handle, color: Color32| {
        if hovered == Some(handle) {
            HOVERED
        } else {
            color
        }
    };
    // Handles further away first.
    let mut order = [0, 1, 2];
    order.sort_by(|a, b| {
        let depth = |axis: usize| info.depth(origin + axes[axis] * length);
        depth(*b).total_cmp(&depth(*a))
    });
    for axis in order {
        let color_of_axis = color(Handle::Axis(axis), COLORS[axis]);
        if tool == Tool::Rotate {
            let points = circle(info, origin, axes[axis], length);
            painter.add(Shape::line(points, Stroke::new(2.5, color_of_axis)));
            continue;
        }
        let Some(end) = info.project(origin + axes[axis] * length) else {
            continue;
        };
        painter.line_segment([center, end], Stroke::new(2.5, color_of_axis));
        if tool == Tool::Scale {
            let head = Rect::from_center_size(end, egui::vec2(9.0, 9.0));
            painter.rect_filled(head, 1.0, color_of_axis);
        } else if center.distance(end) > 4.0 {
            let direction = (end - center).normalized();
            let side = direction.rot90() * 5.0;
            let points = vec![end + direction * 13.0, end + side, end - side];
            painter.add(Shape::convex_polygon(points, color_of_axis, Stroke::NONE));
        }
    }
    if tool == Tool::Move {
        for (axis, axis_color) in COLORS.into_iter().enumerate() {
            let corners = plane_corners(origin, axes, axis, length).map(|p| info.project(p));
            if let [Some(a), Some(b), Some(c), Some(d)] = corners {
                let color = color(Handle::Plane(axis), axis_color);
                painter.add(Shape::convex_polygon(
                    vec![a, b, c, d],
                    color.gamma_multiply(0.45),
                    Stroke::new(1.0, color),
                ));
            }
        }
    }
    if tool == Tool::Scale {
        let box_rect = Rect::from_center_size(center, egui::vec2(11.0, 11.0));
        painter.rect_filled(box_rect, 1.0, color(Handle::Center, theme::TEXT));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::{Context, LayerId, vec2 as ui_vec2};
    use engine_editor::engine_scene::{
        ComponentRegistry,
        glam::{camera::lh::proj::directx::perspective, vec3},
    };

    use super::*;

    fn info() -> ViewInfo {
        let camera_position = vec3(0.0, 0.0, -10.0);
        ViewInfo {
            rect: Rect::from_min_size(Pos2::ZERO, ui_vec2(800.0, 800.0)),
            view: Mat4::from_translation(camera_position).inverse(),
            projection: perspective(60_f32.to_radians(), 1.0, 0.1, 100.0),
            camera_position,
            units_per_point: 2.0 * 30_f32.to_radians().tan() / 800.0,
        }
    }

    /// Presses at the first position and moves to the second one.
    fn drag(scene: &mut Scene, object: ObjectId, tool: Tool, from: Pos2, to: Pos2, snap: bool) {
        let painter = Painter::new(Context::default(), LayerId::background(), info().rect);
        let mut gizmo = Gizmo {
            tool,
            ..Gizmo::default()
        };
        for (position, pressed) in [(from, true), (to, false)] {
            let pointer = Pointer {
                position: Some(position),
                pressed,
                down: true,
                snap,
            };
            assert!(gizmo.show(&painter, &info(), scene, object, &pointer));
        }
    }

    fn scene() -> (Scene, ObjectId) {
        let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
        let object = scene.create("object", None);
        (scene, object)
    }

    #[test]
    fn dragging_the_x_axis_moves_along_x() {
        let (mut scene, object) = scene();
        let from = info().project(vec3(0.6, 0.0, 0.0)).unwrap();
        let to = info().project(vec3(2.6, 0.7, 0.0)).unwrap();
        drag(&mut scene, object, Tool::Move, from, to, false);
        let position = scene.component::<Transform>(object).unwrap().position;
        assert!(
            position.abs_diff_eq(vec3(2.0, 0.0, 0.0), 0.002),
            "{position}"
        );
        // Axes that did not move are exactly zero.
        assert_eq!((position.y, position.z), (0.0, 0.0));
    }

    #[test]
    fn moving_a_child_considers_its_parent() {
        let (mut scene, parent) = scene();
        scene.edit_component(parent, |t: &mut Transform| {
            t.rotation.z = 90.0;
            t.scale = Vec3::splat(2.0);
        });
        let child = scene.create("child", Some(parent));
        let from = info().project(vec3(0.6, 0.0, 0.0)).unwrap();
        let to = info().project(vec3(1.6, 0.0, 0.0)).unwrap();
        drag(&mut scene, child, Tool::Move, from, to, false);
        let world = scene.world_matrix(child).transform_point3(Vec3::ZERO);
        assert!(world.abs_diff_eq(vec3(1.0, 0.0, 0.0), 0.005), "{world}");
    }

    #[test]
    fn rotation_and_scale_follow_the_pointer() {
        let (mut scene, object) = scene();
        let length = SIZE * info().units_per_point * 10.0;
        // A quarter of the circle around Z. It starts between the other circles.
        let side = length * std::f32::consts::FRAC_1_SQRT_2;
        let from = info().project(vec3(side, side, 0.0)).unwrap();
        let to = info().project(vec3(-side, side, 0.0)).unwrap();
        drag(&mut scene, object, Tool::Rotate, from, to, true);
        let rotation = scene.component::<Transform>(object).unwrap().rotation;
        assert!(
            rotation.abs_diff_eq(vec3(0.0, 0.0, 90.0), 0.01),
            "{rotation}"
        );

        let (mut scene, object) = self::scene();
        let from = info().project(vec3(0.0, 0.5, 0.0)).unwrap();
        let to = info().project(vec3(0.0, 1.0, 0.0)).unwrap();
        drag(&mut scene, object, Tool::Scale, from, to, true);
        let scale = scene.component::<Transform>(object).unwrap().scale;
        assert_eq!(scale, vec3(1.0, 2.0, 1.0));
    }
}
