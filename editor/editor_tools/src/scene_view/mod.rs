mod camera;
mod gizmo;

use camera::EditorCamera;
use egui::{
    Align2, FontId, Key, Painter, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Ui, vec2,
};
use engine_editor::{
    EditorContext, EditorWindow, SceneEditor,
    engine_scene::{
        ObjectId, Scene,
        components::{Camera, Color, DirectionalLight, MeshRenderer},
        glam::{Mat4, Vec3, vec3},
        picking::pick,
        render::{self, LineVertex, RenderView},
    },
    theme,
};
use gizmo::{Gizmo, Pointer, Tool, ViewInfo};

const BACKGROUND: Color = Color::new(0.18, 0.18, 0.19);
const ICON_RADIUS: f32 = 11.0;

/// Shows the scene from a camera that the user controls, and lets the user select
/// and change objects.
#[derive(Default)]
pub struct SceneView {
    camera: EditorCamera,
    gizmo: Gizmo,
}

impl EditorWindow for SceneView {
    fn toolbar(&mut self, ui: &mut Ui, _ctx: &mut EditorContext<'_>) {
        for (tool, name, key) in [
            (Tool::View, "View", "Q"),
            (Tool::Move, "Move", "W"),
            (Tool::Rotate, "Rotate", "E"),
            (Tool::Scale, "Scale", "R"),
        ] {
            let response = ui.selectable_label(self.gizmo.tool == tool, name);
            if response.on_hover_text(format!("Shortcut: {key}")).clicked() {
                self.gizmo.tool = tool;
            }
        }
        ui.add_space(8.0);
        let axes = if self.gizmo.use_local_axes {
            "Local"
        } else {
            "Global"
        };
        let tooltip = "Whether handles follow the axes of the object or of the world";
        if ui.button(axes).on_hover_text(tooltip).clicked() {
            self.gizmo.use_local_axes = !self.gizmo.use_local_axes;
        }
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let rect = ui.available_rect_before_wrap();
        if !rect.is_positive() {
            return;
        }
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let camera_uses_pointer = self.camera.control(ui, &response);
        if ctx.is_focused() && !ui.ctx().text_edit_focused() {
            self.read_keys(ui, ctx.scene_mut());
        }

        let info = ViewInfo {
            rect,
            view: self.camera.view(),
            projection: self.camera.projection(rect.aspect_ratio()),
            camera_position: self.camera.position(),
            units_per_point: self.camera.units_per_point(1.0, rect),
        };
        let editor = ctx.scene_mut();
        // Behind the picture until it is known, so that the handles use the pointer
        // before the scene is drawn with its new positions.
        let picture = ui.painter().add(Shape::Noop);
        let painter = ui.painter_at(rect);
        let icons = paint_icons(&painter, &info, editor);

        let mut gizmo_uses_pointer = false;
        if let Some(selection) = editor.selection() {
            let pointer = ui.input(|i| Pointer {
                position: i.pointer.interact_pos(),
                pressed: i.pointer.primary_pressed()
                    && response.contains_pointer()
                    && !camera_uses_pointer,
                down: i.pointer.primary_down(),
                snap: i.modifiers.command,
            });
            gizmo_uses_pointer =
                self.gizmo
                    .show(&painter, &info, editor.scene_mut(), selection, &pointer);
        }
        if response.clicked_by(PointerButton::Primary)
            && !camera_uses_pointer
            && !gizmo_uses_pointer
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let icon = icons
                .iter()
                .find(|(_, center)| center.distance(pointer) < ICON_RADIUS)
                .map(|(id, _)| *id);
            let object = icon.or_else(|| pick(editor.scene(), info.ray(pointer)));
            editor.select(object);
        }
        paint_axes(&painter, rect, &self.camera);

        let (meshes, light) = render::collect(editor.scene());
        let mut lines = Vec::new();
        add_grid(&mut lines, &self.camera);
        if let Some(selection) = editor.selection() {
            add_selection(&mut lines, editor.scene(), selection);
        }
        let view = RenderView {
            view: info.view,
            projection: info.projection,
            background: BACKGROUND,
            light,
            meshes,
            lines,
        };
        let shape = ctx.scene_shape(ui, rect, view);
        ui.painter().set(picture, shape);
    }
}

impl SceneView {
    fn read_keys(&mut self, ui: &Ui, scene: &mut SceneEditor) {
        // The same keys move the camera while the right button is held.
        if ui.input(|i| i.pointer.secondary_down() || i.modifiers.any()) {
            return;
        }
        let pressed = |key| ui.input(|i| i.key_pressed(key));
        for (key, tool) in [
            (Key::Q, Tool::View),
            (Key::W, Tool::Move),
            (Key::E, Tool::Rotate),
            (Key::R, Tool::Scale),
        ] {
            if pressed(key) {
                self.gizmo.tool = tool;
            }
        }
        if pressed(Key::Delete) {
            scene.delete_selection();
        }
        if pressed(Key::F)
            && let Some(selection) = scene.selection()
        {
            let matrix = scene.scene().world_matrix(selection);
            let radius =
                scene
                    .scene()
                    .component::<MeshRenderer>(selection)
                    .map_or(1.0, |renderer| {
                        let (min, max) = renderer.mesh.data().bounds();
                        matrix.transform_vector3(max - min).length() / 2.0
                    });
            self.camera
                .frame(matrix.transform_point3(Vec3::ZERO), radius);
        }
    }
}

/// Draws icons for objects that have no mesh, and returns where they are.
fn paint_icons(painter: &Painter, info: &ViewInfo, editor: &SceneEditor) -> Vec<(ObjectId, Pos2)> {
    let scene = editor.scene();
    let world = scene.world();
    let selection = editor.selection();
    let mut icons = Vec::new();
    scene.visit_active(|entity, matrix| {
        let is_camera = world.get::<Camera>(entity).is_some();
        let is_light = world.get::<DirectionalLight>(entity).is_some();
        if !is_camera && !is_light {
            return;
        }
        let position = matrix.transform_point3(Vec3::ZERO);
        let (Some(id), Some(center)) = (scene.id_of(entity), info.project(position)) else {
            return;
        };
        let color = if selection == Some(id) {
            theme::SELECTION_OUTLINE
        } else {
            theme::TEXT_STRONG
        };
        if is_camera {
            let body = Rect::from_center_size(center - vec2(2.0, 0.0), vec2(13.0, 10.0));
            painter.rect_filled(body, 2.0, color);
            let lens = vec![
                center + vec2(5.0, 0.0),
                center + vec2(10.0, -5.0),
                center + vec2(10.0, 5.0),
            ];
            painter.add(Shape::convex_polygon(lens, color, Stroke::NONE));
        } else {
            painter.circle_filled(center, 4.5, color);
            for i in 0..8 {
                let direction = egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                painter.line_segment(
                    [center + direction * 7.0, center + direction * 10.0],
                    Stroke::new(1.5, color),
                );
            }
        }
        icons.push((id, center));
    });
    icons
}

/// Shows in the corner where the axes of the world point.
fn paint_axes(painter: &Painter, rect: Rect, camera: &EditorCamera) {
    let center = rect.right_top() + vec2(-44.0, 44.0);
    let to_camera = camera.rotation().inverse();
    let mut axes = [
        (Vec3::X, theme::AXIS_X, "x"),
        (Vec3::Y, theme::AXIS_Y, "y"),
        (Vec3::Z, theme::AXIS_Z, "z"),
    ]
    .map(|(axis, color, name)| (to_camera * axis, color, name));
    // Axes further away first.
    axes.sort_by(|a, b| b.0.z.total_cmp(&a.0.z));
    for (axis, color, name) in axes {
        let end = center + vec2(axis.x, -axis.y) * 26.0;
        painter.line_segment([center, end], Stroke::new(2.0, color));
        painter.circle_filled(end, 7.0, color);
        painter.text(
            end,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(10.0),
            theme::APP_BACKGROUND,
        );
    }
}

/// A grid on the ground around the point the camera looks at. Its cells become
/// larger as the camera moves away.
fn add_grid(lines: &mut Vec<LineVertex>, camera: &EditorCamera) {
    const HALF_COUNT: i32 = 60;
    let step = 10_f32
        .powf((camera.distance() / 8.0).log10().floor())
        .max(0.01);
    let extent = step * HALF_COUNT as f32;
    let pivot = camera.pivot();
    let snap = |value: f32| (value / step).round();
    let (center_x, center_z) = (snap(pivot.x), snap(pivot.z));
    for i in -HALF_COUNT..=HALF_COUNT {
        let offset = i as f32;
        let fade = 1.0 - (offset / HALF_COUNT as f32).abs();
        for along_z in [true, false] {
            let cell = offset + if along_z { center_x } else { center_z };
            let color = if cell == 0.0 {
                // The axes of the world.
                let color = if along_z {
                    theme::AXIS_Z
                } else {
                    theme::AXIS_X
                };
                [color.r(), color.g(), color.b()].map(|c| f32::from(c) / 255.0)
            } else {
                [0.6; 3]
            };
            let strength = if cell == 0.0 {
                0.9
            } else if cell % 10.0 == 0.0 {
                0.4
            } else {
                0.18
            };
            let vertex = |distance: f32, alpha: f32| LineVertex {
                position: if along_z {
                    vec3(cell * step, 0.0, center_z * step + distance)
                } else {
                    vec3(center_x * step + distance, 0.0, cell * step)
                },
                color: [color[0], color[1], color[2], alpha],
            };
            // Two halves, each fading out towards its end.
            for end in [-extent, extent] {
                lines.push(vertex(0.0, strength * fade));
                lines.push(vertex(end, 0.0));
            }
        }
    }
}

/// Outlines the selected object, and shows what a camera sees.
fn add_selection(lines: &mut Vec<LineVertex>, scene: &Scene, id: ObjectId) {
    let matrix = scene.world_matrix(id);
    if let Some(renderer) = scene.component::<MeshRenderer>(id) {
        let (min, max) = renderer.mesh.data().bounds();
        let corners = box_corners().map(|corner| {
            matrix.transform_point3(min + (max - min) * (corner * 0.5 + Vec3::splat(0.5)))
        });
        add_box(lines, corners);
    }
    if let Some(camera) = scene.component::<Camera>(id) {
        // The shape of the window is not known here.
        let projection = camera.projection(16.0 / 9.0);
        let (_, rotation, position) = matrix.to_scale_rotation_translation();
        let to_world = Mat4::from_rotation_translation(rotation, position) * projection.inverse();
        // Depth in clip space goes from 0 to 1.
        let corners = box_corners()
            .map(|corner| to_world.project_point3(corner.with_z(corner.z * 0.5 + 0.5)));
        add_box(lines, corners);
    }
}

/// Corners from -1 to 1. Bits of the index select the high end of X, Y and Z.
fn box_corners() -> [Vec3; 8] {
    std::array::from_fn(|i| {
        let side = |bit: usize| if i & bit == 0 { -1.0 } else { 1.0 };
        vec3(side(1), side(2), side(4))
    })
}

fn add_box(lines: &mut Vec<LineVertex>, corners: [Vec3; 8]) {
    let color = theme::SELECTION_OUTLINE;
    let [r, g, b] = [color.r(), color.g(), color.b()].map(|c| f32::from(c) / 255.0);
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                lines.extend([corners[i], corners[i | bit]].map(|position| LineVertex {
                    position,
                    color: [r, g, b, 1.0],
                }));
            }
        }
    }
}
