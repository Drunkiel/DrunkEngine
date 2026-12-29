mod camera;
mod colliders;
mod gizmo;
mod rect_tool;

use crate::shortcuts::object_shortcuts;
use camera::EditorCamera;
use egui::{
    Align2, FontId, Key, Painter, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    vec2,
};
use engine_editor::{
    EditorContext, EditorWindow, SceneEditor,
    engine_scene::{
        ObjectId, Scene,
        assets::SpriteReference,
        components::{Camera, Color, DirectionalLight, MeshRenderer, Transform},
        engine_assets::BuiltinSprite,
        glam::{Mat4, Vec2, Vec3, vec2 as glam_vec2, vec3},
        picking::{pick, pick_rect},
        render::{self, LineVertex, RenderView, ViewPoint},
        sprites::{ScreenCanvases, SpriteRenderer, outlines},
        templates::ObjectTemplate,
        ui::{Canvas, RenderMode, is_element},
    },
    theme,
};
use gizmo::{Gizmo, Pointer, Tool, ViewInfo};
use rect_tool::{PointerUse, RectTool};

const BACKGROUND: Color = Color::new(0.18, 0.18, 0.19);
const ICON_RADIUS: f32 = 11.0;

/// Shorter movements of the pointer are clicks.
const MIN_RECTANGLE: f32 = 6.0;

/// Outlines of colliders have many lines, and are not readable for more objects.
const MAX_COLLIDER_OUTLINES: usize = 100;

/// Shows the scene from a camera that the user controls, and lets the user select
/// and change objects.
#[derive(Default)]
pub struct SceneView {
    camera: EditorCamera,
    gizmo: Gizmo,
    /// Instead of the gizmo for elements of user interfaces.
    rect_tool: RectTool,
    /// Where the user pressed the button to select with a rectangle.
    rectangle_start: Option<Pos2>,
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
        ui.add_space(8.0);
        let button = ui.selectable_label(self.camera.is_2d, "2D");
        if button
            .on_hover_text("Look along the Z axis without perspective")
            .clicked()
        {
            self.camera.is_2d = !self.camera.is_2d;
        }
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        let rect = ui.available_rect_before_wrap();
        if !rect.is_positive() {
            return;
        }
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let camera_uses_pointer = self.camera.control(ui, &response);
        if !ui.ctx().text_edit_focused() {
            if ctx.is_focused() {
                self.read_keys(ui, ctx.scene_mut());
            }
            // Also without a click first, which would change the selection.
            if ctx.is_focused() || response.contains_pointer() {
                self.frame_selection(ui, ctx.scene());
            }
        }

        let info = ViewInfo {
            rect,
            view: self.camera.view(),
            projection: self.camera.projection(rect.aspect_ratio()),
            camera_position: self.camera.position(),
            units_per_point: self.camera.units_per_point(1.0, rect),
        };
        self.drop_sprite(&response, &info, ctx.scene_mut());
        let editor = ctx.scene_mut();
        let screen = editor.screen_size();
        // Behind the picture until it is known, so that the handles use the pointer
        // before the scene is drawn with its new positions.
        let picture = ui.painter().add(Shape::Noop);
        let painter = ui.painter_at(rect);
        let icons = paint_icons(&painter, &info, editor);

        let mut pointer_use = PointerUse::default();
        if let Some(active) = editor.selection() {
            let objects = editor.selected_roots();
            let pointer = ui.input(|i| Pointer {
                position: i.pointer.interact_pos(),
                pressed: i.pointer.primary_pressed()
                    && response.contains_pointer()
                    && !camera_uses_pointer,
                down: i.pointer.primary_down(),
                snap: i.modifiers.command,
            });
            if is_element(editor.scene(), active) {
                if self.gizmo.tool != Tool::View {
                    pointer_use = self.rect_tool.show(
                        ui,
                        &painter,
                        &info,
                        editor.scene_mut(),
                        &objects,
                        active,
                        screen,
                        &pointer,
                    );
                }
            } else if !is_screen_canvas(editor.scene(), active) {
                let is_used = self.gizmo.show(
                    &painter,
                    &info,
                    editor.scene_mut(),
                    &objects,
                    active,
                    &pointer,
                );
                pointer_use = PointerUse {
                    drag: is_used,
                    click: is_used,
                };
            }
        }
        if response.clicked_by(PointerButton::Primary)
            && !camera_uses_pointer
            && !pointer_use.click
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let icon = icons
                .iter()
                .find(|(_, center)| center.distance(pointer) < ICON_RADIUS)
                .map(|(id, _)| *id);
            let object = icon.or_else(|| pick(editor.scene(), info.ray(pointer), screen));
            match object {
                Some(object) if adds_to_selection(ui) => editor.toggle_selection(object),
                None if adds_to_selection(ui) => {}
                _ => editor.select(object),
            }
        }
        let can_start = response.contains_pointer() && !camera_uses_pointer && !pointer_use.drag;
        self.select_with_rectangle(ui, &info, editor, &icons, can_start);
        if !self.camera.is_2d {
            paint_axes(&painter, rect, &self.camera);
        }

        let contents = render::collect(
            editor.scene(),
            ViewPoint {
                view: info.view,
                projection: info.projection,
                size: {
                    let size = rect.size() * ui.ctx().pixels_per_point();
                    glam_vec2(size.x, size.y)
                },
            },
            ScreenCanvases::InWorld(screen),
        );
        let mut lines = Vec::new();
        add_grid(&mut lines, &self.camera);
        let background_lines = lines.len();
        let selected = editor.selected();
        let canvases = canvases(editor.scene());
        for (_, corners) in outlines(editor.scene(), &canvases, screen) {
            add_loop(&mut lines, corners, [0.6, 0.6, 0.6, 0.6]);
        }
        for (_, corners) in outlines(editor.scene(), &selected, screen) {
            add_loop(&mut lines, corners, outline_color());
        }
        for id in &selected {
            add_selection(&mut lines, editor.scene(), *id);
        }
        for id in selected.iter().rev().take(MAX_COLLIDER_OUTLINES) {
            colliders::add_physics(&mut lines, editor.scene(), *id);
        }
        let view = RenderView {
            view: info.view,
            projection: info.projection,
            background: BACKGROUND,
            light: contents.light,
            meshes: contents.meshes,
            sprites: contents.sprites,
            lines,
            background_lines,
        };
        let shape = ctx.scene_shape(ui, rect, view);
        ui.painter().set(picture, shape);
    }
}

impl SceneView {
    fn read_keys(&mut self, ui: &Ui, scene: &mut SceneEditor) {
        object_shortcuts(ui, scene);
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
    }

    fn frame_selection(&mut self, ui: &Ui, scene: &SceneEditor) {
        let is_pressed = ui
            .input(|i| i.key_pressed(Key::F) && !i.modifiers.any() && !i.pointer.secondary_down());
        if is_pressed
            && let Some((center, radius)) =
                bounds(scene.scene(), &scene.selected(), scene.screen_size())
        {
            self.camera.frame(center, radius);
        }
    }

    /// Creates an object for a sprite that is dragged here from the Project window.
    fn drop_sprite(&self, response: &Response, info: &ViewInfo, editor: &mut SceneEditor) {
        let Some(sprite) = response.dnd_release_payload::<SpriteReference>() else {
            return;
        };
        let Some(pointer) = response.ctx.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let ray = info.ray(pointer);
        // At the distance of the pivot, facing the camera.
        let pivot = self.camera.pivot();
        let plane = if self.camera.is_2d { Vec3::ZERO } else { pivot };
        let normal = self.camera.rotation() * Vec3::Z;
        let position = ray.hit_plane(plane, normal).map_or(pivot, |d| ray.at(d));
        let name = sprite
            .get(editor.assets())
            .map_or_else(|| "Sprite".to_owned(), |sprite| sprite.name.to_owned());
        let id = editor.create(ObjectTemplate::Sprite(BuiltinSprite::Square), None);
        let scene = editor.scene_mut();
        scene.set_name(id, &name);
        scene.edit_component(id, |renderer: &mut SpriteRenderer| {
            renderer.sprite = *sprite
        });
        scene.edit_component(id, |transform: &mut Transform| {
            // Without the noise of the calculation.
            transform.position = (position * 100.0).round() / 100.0;
        });
    }

    /// Selects what is in a rectangle that the user draws.
    fn select_with_rectangle(
        &mut self,
        ui: &Ui,
        info: &ViewInfo,
        editor: &mut SceneEditor,
        icons: &[(ObjectId, Pos2)],
        can_start: bool,
    ) {
        let (position, pressed, down) = ui.input(|i| {
            let pointer = &i.pointer;
            (
                pointer.interact_pos(),
                pointer.primary_pressed(),
                pointer.primary_down(),
            )
        });
        if pressed && can_start {
            self.rectangle_start = position;
        }
        let (Some(start), Some(position)) = (self.rectangle_start, position) else {
            return;
        };
        let selection = Rect::from_two_pos(start, position).intersect(info.rect);
        let is_click = start.distance(position) < MIN_RECTANGLE;
        if down {
            if !is_click {
                let painter = ui.painter_at(info.rect);
                painter.rect_filled(selection, 0.0, theme::HIGHLIGHT.gamma_multiply(0.25));
                let stroke = Stroke::new(1.0, theme::HIGHLIGHT);
                painter.rect_stroke(selection, 0.0, stroke, egui::StrokeKind::Inside);
            }
            return;
        }
        self.rectangle_start = None;
        if is_click || !selection.is_positive() {
            return;
        }
        let corner = |corner: Pos2| {
            let position = (corner - info.rect.min) / info.rect.size();
            glam_vec2(position.x, position.y)
        };
        let view_projection = info.projection * info.view;
        let mut objects = pick_rect(
            editor.scene(),
            view_projection,
            corner(selection.min),
            corner(selection.max),
            editor.screen_size(),
        );
        let in_rectangle = icons
            .iter()
            .filter(|(_, center)| selection.contains(*center));
        objects.extend(in_rectangle.map(|(id, _)| *id));
        if !adds_to_selection(ui) {
            editor.select(None);
        }
        editor.select_more(objects);
    }
}

fn adds_to_selection(ui: &Ui) -> bool {
    ui.input(|i| i.modifiers.command || i.modifiers.shift)
}

fn canvases(scene: &Scene) -> Vec<ObjectId> {
    let mut result = Vec::new();
    scene.visit_active(|entity, _| {
        if scene.world().get::<Canvas>(entity).is_some() {
            result.extend(scene.id_of(entity));
        }
    });
    result
}

/// Canvases on the screen cannot be moved.
fn is_screen_canvas(scene: &Scene, id: ObjectId) -> bool {
    scene
        .component::<Canvas>(id)
        .is_some_and(|canvas| canvas.render_mode == RenderMode::ScreenSpace)
}

/// The center and radius of a sphere around objects.
fn bounds(scene: &Scene, objects: &[ObjectId], screen: Vec2) -> Option<(Vec3, f32)> {
    let flat = outlines(scene, objects, screen);
    let sphere = |id: &ObjectId| {
        if let Some((_, [a, _, b, _])) = flat.iter().find(|(flat, _)| flat == id) {
            return ((*a + *b) / 2.0, a.distance(*b) / 2.0);
        }
        let matrix = scene.world_matrix(*id);
        match scene.component::<MeshRenderer>(*id) {
            Some(renderer) => renderer.mesh.bounding_sphere(matrix),
            None => (matrix.w_axis.truncate(), 1.0),
        }
    };
    if let [object] = objects {
        return Some(sphere(object));
    }
    let (min, max) = objects
        .iter()
        .map(sphere)
        .map(|(center, radius)| (center - radius, center + radius))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
    Some(((min + max) / 2.0, (max - min).length() / 2.0))
}

/// Draws icons for objects that have no mesh, and returns where they are.
fn paint_icons(painter: &Painter, info: &ViewInfo, editor: &SceneEditor) -> Vec<(ObjectId, Pos2)> {
    let scene = editor.scene();
    let world = scene.world();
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
        let color = if editor.is_selected(id) {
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

/// A grid around the point the camera looks at. Its cells become
/// larger as the camera moves away.
fn add_grid(lines: &mut Vec<LineVertex>, camera: &EditorCamera) {
    const HALF_COUNT: i32 = 60;
    let step = 10_f32
        .powf((camera.distance() / 8.0).log10().floor())
        .max(0.01);
    let extent = step * HALF_COUNT as f32;
    // On the ground, or upright in 2D.
    let is_2d = camera.is_2d;
    let pivot = camera.pivot();
    let snap = |value: f32| (value / step).round();
    let (center_x, center_z) = (snap(pivot.x), snap(if is_2d { pivot.y } else { pivot.z }));
    let place = |x: f32, z: f32| {
        if is_2d {
            vec3(x, z, 0.0)
        } else {
            vec3(x, 0.0, z)
        }
    };
    for i in -HALF_COUNT..=HALF_COUNT {
        let offset = i as f32;
        let fade = 1.0 - (offset / HALF_COUNT as f32).abs();
        for along_z in [true, false] {
            let cell = offset + if along_z { center_x } else { center_z };
            let color = if cell == 0.0 {
                // The axes of the world.
                let color = if along_z {
                    if is_2d { theme::AXIS_Y } else { theme::AXIS_Z }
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
                    place(cell * step, center_z * step + distance)
                } else {
                    place(center_x * step + distance, cell * step)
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
        add_box(lines, renderer.mesh.bounding_box(matrix));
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

fn outline_color() -> [f32; 4] {
    let color = theme::SELECTION_OUTLINE;
    let [r, g, b] = [color.r(), color.g(), color.b()].map(|c| f32::from(c) / 255.0);
    [r, g, b, 1.0]
}

fn add_loop(lines: &mut Vec<LineVertex>, corners: [Vec3; 4], color: [f32; 4]) {
    for (index, corner) in corners.iter().enumerate() {
        let ends = [*corner, corners[(index + 1) % 4]];
        lines.extend(ends.map(|position| LineVertex { position, color }));
    }
}

fn add_box(lines: &mut Vec<LineVertex>, corners: [Vec3; 8]) {
    let color = outline_color();
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                lines.extend(
                    [corners[i], corners[i | bit]].map(|position| LineVertex { position, color }),
                );
            }
        }
    }
}
