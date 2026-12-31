mod camera;
mod colliders;
mod gizmo;
mod lights;
mod rect_tool;

use std::iter;

use crate::{
    asset_fields::{DraggedClip, DraggedGroup, DraggedModel, DraggedPrefab, released},
    model_ui::apply_material,
    preview,
    shortcuts::object_shortcuts,
};
use camera::EditorCamera;
use egui::{
    Align2, Color32, FontId, Key, Painter, PointerButton, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui, vec2,
};
use engine_editor::{
    EditorCommand, EditorContext, EditorWindow, SceneEditor,
    engine_scene::{
        ObjectId, Scene,
        assets::{MaterialReference, SpriteReference},
        components::{Camera, Color, DirectionalLight, PointLight, Sky, SpotLight, Transform},
        engine_assets::BuiltinSprite,
        glam::{Mat4, Vec2, Vec3, vec2 as glam_vec2, vec3},
        ik::{ChainIK, LookAtIK, TwoBoneIK},
        meshes::mesh_of,
        models::bone_lines,
        picking::{pick, pick_rect},
        render::{self, LineVertex, RenderView, ViewPoint},
        sprites::{ScreenCanvases, SpriteRenderer, outlines},
        templates::ObjectTemplate,
        ui::events,
        ui::{Canvas, RenderMode, is_element},
    },
    theme::{self, icons, kind},
};
use gizmo::{Gizmo, Pointer, Tool, ViewInfo};
use rect_tool::{PointerUse, RectTool};

const BACKGROUND: Color = Color::new(0.18, 0.18, 0.19);
const ICON_RADIUS: f32 = 11.0;
const BONE_COLOR: Color32 = Color32::from_rgb(120, 235, 255);
const IK_COLOR: Color32 = Color32::from_rgb(255, 190, 70);

/// Shorter movements of the pointer are clicks.
const MIN_RECTANGLE: f32 = 6.0;

/// Outlines of colliders have many lines, and are not readable for more objects.
const MAX_COLLIDER_OUTLINES: usize = 100;

/// Shows the scene from a camera that the user controls, and lets the user select
/// and change objects.
pub struct SceneView {
    camera: EditorCamera,
    gizmo: Gizmo,
    /// Instead of the gizmo for elements of user interfaces.
    rect_tool: RectTool,
    /// Where the user pressed the button to select with a rectangle.
    rectangle_start: Option<Pos2>,
    /// Whether the sky is the background.
    shows_sky: bool,
}

impl Default for SceneView {
    fn default() -> Self {
        Self {
            camera: EditorCamera::default(),
            gizmo: Gizmo::default(),
            rect_tool: RectTool::default(),
            rectangle_start: None,
            shows_sky: true,
        }
    }
}

impl EditorWindow for SceneView {
    fn toolbar(&mut self, ui: &mut Ui, ctx: &mut EditorContext<'_>) {
        for (tool, icon, tooltip) in [
            (Tool::View, icons::HAND, "View (Q)"),
            (Tool::Move, icons::MOVE, "Move (W)"),
            (Tool::Rotate, icons::ROTATE, "Rotate (E)"),
            (Tool::Scale, icons::SCALE, "Scale (R)"),
        ] {
            if theme::tool_button(ui, icon, self.gizmo.tool == tool, tooltip).clicked() {
                self.gizmo.tool = tool;
            }
        }
        theme::tool_separator(ui);
        let (icon, axes) = if self.gizmo.use_local_axes {
            (icons::OBJECT, "Local")
        } else {
            (icons::GLOBE, "Global")
        };
        let tooltip = "Whether handles follow the axes of the object or of the world";
        let button = ui.button(theme::text_after_icon(axes, theme::TEXT));
        theme::reference_icon(ui, &button, icon, theme::TEXT);
        if button.on_hover_text(tooltip).clicked() {
            self.gizmo.use_local_axes = !self.gizmo.use_local_axes;
        }
        theme::tool_separator(ui);
        let button = ui.selectable_label(self.camera.is_2d, "2D");
        if button
            .on_hover_text("Look along the Z axis without perspective")
            .clicked()
        {
            self.camera.is_2d = !self.camera.is_2d;
        }
        let tooltip = "Show the sky";
        if theme::tool_button(ui, icons::SKY, self.shows_sky, tooltip).clicked() {
            self.shows_sky = !self.shows_sky;
        }
        prefab_bar(ui, ctx);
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
        self.drop_sprite(ui, &response, &info, ctx.scene_mut());
        self.drop_model(ui, &response, &info, ctx.scene_mut());
        self.drop_prefab(ui, &response, &info, ctx.scene_mut());
        drop_material(&response, &info, ctx.scene_mut());
        drop_clip(&response, &info, ctx.scene_mut());
        let editor = ctx.scene_mut();
        let screen = editor.screen_size();
        // Behind the picture until it is known, so that the handles use the pointer
        // before the scene is drawn with its new positions.
        let picture = ui.painter().add(Shape::Noop);
        let painter = ui.painter_at(rect);
        let icons = paint_icons(&painter, &info, editor);
        paint_bones(&painter, &info, editor);
        paint_ik(&painter, &info, editor);

        paint_navigation(&painter, &info, editor, screen);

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

        let mut contents = render::collect(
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
        if editor.is_prefab_open() && contents.lights.is_empty() {
            // The light of the scene is not there.
            contents.lights.push(preview::light(self.camera.rotation()));
            contents.sky = render::sky_of(editor.scene());
        }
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
            show_sky: self.shows_sky && !self.camera.is_2d,
            contents,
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

    /// Creates an object for a sprite that is dragged here from the Project window. Several
    /// sprites become an animation.
    fn drop_sprite(&self, ui: &Ui, response: &Response, info: &ViewInfo, editor: &mut SceneEditor) {
        let Some(sprite) = released::<SpriteReference>(response) else {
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
        let sprites = DraggedGroup::with(ui, sprite, |group| &group.sprites);
        let name = sprites
            .first()
            .and_then(|first| first.get(editor.assets()))
            .map_or_else(|| "Sprite".to_owned(), |sprite| sprite.name.to_owned());
        let id = if sprites.len() > 1 {
            match editor.create_sprite_animation(&name, &sprites) {
                Ok(Some(id)) => id,
                Ok(None) => return,
                Err(error) => {
                    log::error!("could not create the animation: {error}");
                    return;
                }
            }
        } else {
            let id = editor.create(ObjectTemplate::Sprite(BuiltinSprite::Square), None);
            let scene = editor.scene_mut();
            scene.set_name(id, &name);
            scene.edit_component(id, |renderer: &mut SpriteRenderer| renderer.sprite = sprite);
            id
        };
        let scene = editor.scene_mut();
        scene.edit_component(id, |transform: &mut Transform| {
            // Without the noise of the calculation.
            transform.position = (position * 100.0).round() / 100.0;
        });
    }

    /// Creates the objects of a model that is dragged here from the Project window.
    fn drop_model(&self, ui: &Ui, response: &Response, info: &ViewInfo, editor: &mut SceneEditor) {
        let Some(model) = released::<DraggedModel>(response) else {
            return;
        };
        let Some(pointer) = response.ctx.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let position = self.ground_below(info, pointer);
        let mut created = Vec::new();
        for model in DraggedGroup::with(ui, model.0, |group| &group.models) {
            if let Some(id) = editor.create_model(model, None) {
                editor
                    .scene_mut()
                    .edit_component(id, |transform: &mut Transform| {
                        transform.position += position;
                    });
                created.push(id);
            }
        }
        if !created.is_empty() {
            editor.select_all(created);
        }
    }

    /// Adds an instance of a prefab that is dragged here from the Project window.
    fn drop_prefab(&self, ui: &Ui, response: &Response, info: &ViewInfo, editor: &mut SceneEditor) {
        let Some(prefab) = released::<DraggedPrefab>(response) else {
            return;
        };
        let Some(pointer) = response.ctx.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let position = self.ground_below(info, pointer);
        let mut created = Vec::new();
        for prefab in DraggedGroup::with(ui, prefab.0, |group| &group.prefabs) {
            let Some(id) = editor.create_instance(prefab, None) else {
                continue;
            };
            if !is_element(editor.scene(), id) {
                editor
                    .scene_mut()
                    .edit_component(id, |transform: &mut Transform| {
                        transform.position = position;
                    });
            }
            created.push(id);
        }
        if !created.is_empty() {
            editor.select_all(created);
        }
    }

    /// Where the pointer is on the ground, or in front of the camera if that is too far away.
    fn ground_below(&self, info: &ViewInfo, pointer: Pos2) -> Vec3 {
        let ray = info.ray(pointer);
        let position = if self.camera.is_2d {
            let distance = ray.hit_plane(Vec3::ZERO, Vec3::Z);
            distance.map(|distance| ray.at(distance))
        } else {
            let distance = ray.hit_plane(Vec3::ZERO, Vec3::Y);
            let distance = distance.filter(|d| *d < self.camera.distance() * 10.0);
            distance.map(|distance| ray.at(distance))
        };
        // Without the noise of the calculation.
        (position.unwrap_or(self.camera.pivot()) * 100.0).round() / 100.0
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

/// Shows on the right which prefab is open, and lets the user go back to the scene.
fn prefab_bar(ui: &mut Ui, ctx: &mut EditorContext<'_>) {
    let Some(waiting) = ctx.scene().waiting_scene() else {
        return;
    };
    let name = ctx.scene().name();
    let is_dirty = ctx.scene().is_dirty();
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let close = egui::Button::new(format!("Back to {waiting}")).fill(theme::SECTION);
        if ui.add(close).clicked() {
            ctx.send(EditorCommand::ClosePrefab);
        }
        let save = egui::Button::new("Save").fill(theme::SECTION);
        if ui.add_enabled(is_dirty, save).clicked() {
            ctx.send(EditorCommand::SaveScene);
        }
        ui.label(theme::title(name).color(theme::kind::PREFAB));
        theme::icon(ui, icons::PREFAB, theme::kind::PREFAB);
    });
}

/// Lets an object play the clip that is dragged on it from the Project window.
fn drop_clip(response: &Response, info: &ViewInfo, editor: &mut SceneEditor) {
    let Some(clip) = released::<DraggedClip>(response) else {
        return;
    };
    let Some(pointer) = response.ctx.input(|input| input.pointer.latest_pos()) else {
        return;
    };
    let screen = editor.screen_size();
    if let Some(id) = pick(editor.scene(), info.ray(pointer), screen) {
        // For a part of a model, the object that contains the whole model.
        let id = editor.animator_of(id).unwrap_or(id);
        if let Err(error) = editor.add_clip(id, clip.0) {
            log::error!("could not use the clip: {error}");
        }
        editor.select(Some(id));
    }
}

/// Gives an object the material that is dragged on it from the Project window.
fn drop_material(response: &Response, info: &ViewInfo, editor: &mut SceneEditor) {
    let Some(material) = released::<MaterialReference>(response) else {
        return;
    };
    let Some(pointer) = response.ctx.input(|input| input.pointer.latest_pos()) else {
        return;
    };
    let screen = editor.screen_size();
    if let Some(id) = pick(editor.scene(), info.ray(pointer), screen) {
        apply_material(editor, id, material);
        editor.select(Some(id));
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
fn bounds(scene: &Scene, selected: &[ObjectId], screen: Vec2) -> Option<(Vec3, f32)> {
    // What can be seen of the objects and those below them. The root of a model is empty.
    let below = selected.iter().flat_map(|id| scene.descendants(Some(*id)));
    let mut objects: Vec<_> = below.collect();
    let flat = outlines(scene, &objects, screen);
    objects.retain(|id| mesh_of(scene, *id).is_some() || flat.iter().any(|(flat, _)| flat == id));
    if objects.is_empty() {
        objects = selected.to_vec();
    }
    let sphere = |id: &ObjectId| {
        if let Some((_, [a, _, b, _])) = flat.iter().find(|(flat, _)| flat == id) {
            return ((*a + *b) / 2.0, a.distance(*b) / 2.0);
        }
        let matrix = scene.world_matrix(*id);
        match mesh_of(scene, *id) {
            Some(mesh) => {
                let sphere = mesh.sphere();
                (sphere.center, sphere.radius)
            }
            None => (matrix.w_axis.truncate(), 1.0),
        }
    };
    if let [object] = objects[..] {
        return Some(sphere(&object));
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
    let mut found = Vec::new();
    scene.visit_active(|entity, matrix| {
        let is_camera = world.get::<Camera>(entity).is_some();
        let icon = if is_camera {
            icons::CAMERA
        } else if world.get::<DirectionalLight>(entity).is_some() {
            icons::LIGHT
        } else if world.get::<PointLight>(entity).is_some() {
            icons::BULB
        } else if world.get::<SpotLight>(entity).is_some() {
            icons::SPOT
        } else if world.get::<Sky>(entity).is_some() {
            icons::SKY
        } else {
            return;
        };
        let position = matrix.transform_point3(Vec3::ZERO);
        let (Some(id), Some(center)) = (scene.id_of(entity), info.project(position)) else {
            return;
        };
        let color = if editor.is_selected(id) {
            theme::SELECTION_OUTLINE
        } else {
            kind::VIEW
        };
        icon.paint(
            painter,
            Rect::from_center_size(center, vec2(22.0, 22.0)),
            color,
        );
        found.push((id, center));
    });
    found
}

/// Draws the bones of the selected objects and of their children over the scene, because
/// they are inside of the mesh that they move.
fn paint_bones(painter: &Painter, info: &ViewInfo, editor: &SceneEditor) {
    let scene = editor.scene();
    let stroke = Stroke::new(2.0, BONE_COLOR);
    for id in editor.selected() {
        let objects = iter::once(id).chain(scene.siblings(Some(id)));
        for [parent, bone] in objects.flat_map(|id| bone_lines(scene, id)) {
            if let (Some(parent), Some(bone)) = (info.project(parent), info.project(bone)) {
                painter.line_segment([parent, bone], stroke);
                painter.circle_filled(parent, 3.0, BONE_COLOR);
                painter.circle_filled(bone, 3.0, BONE_COLOR);
            }
        }
    }
}

/// Shows the bones that inverse kinematics of the selected objects bends, and their targets.
fn paint_ik(painter: &Painter, info: &ViewInfo, editor: &SceneEditor) {
    let scene = editor.scene();
    let place = |id: ObjectId| info.project(scene.world_matrix(id).w_axis.truncate());
    // The bones from the tip upwards, the target, and the hint.
    let mut chains: Vec<(Vec<ObjectId>, Option<ObjectId>, Option<ObjectId>)> = Vec::new();
    let above = |id: ObjectId, count: i32| {
        let count = usize::try_from(count).unwrap_or(0) + 1;
        let bones = iter::successors(Some(id), |id| scene.parent(*id));
        bones.take(count).collect::<Vec<_>>()
    };
    for id in editor.selected() {
        if let Some(ik) = scene.component::<TwoBoneIK>(id)
            && let Some(tip) = ik.tip.get()
        {
            let middle = ik.middle.get().or_else(|| scene.parent(tip));
            let root = ik
                .root
                .get()
                .or_else(|| middle.and_then(|middle| scene.parent(middle)));
            let bones = iter::once(tip).chain(middle).chain(root).collect();
            chains.push((bones, ik.target.get(), ik.hint.get()));
        }
        if let Some(ik) = scene.component::<ChainIK>(id)
            && let Some(tip) = ik.tip.get()
        {
            chains.push((above(tip, ik.chain_length), ik.target.get(), None));
        }
        if let Some(ik) = scene.component::<LookAtIK>(id)
            && let Some(bone) = ik.bone.get()
        {
            chains.push((above(bone, ik.chain_length - 1), ik.target.get(), None));
        }
    }
    for (bones, target, hint) in chains {
        let points: Vec<_> = bones.into_iter().filter_map(place).collect();
        for pair in points.windows(2) {
            painter.line_segment([pair[0], pair[1]], Stroke::new(3.0, IK_COLOR));
        }
        for point in &points {
            painter.circle_filled(*point, 3.5, IK_COLOR);
        }
        let ends = [
            (points.first(), target, 6.0),
            // The hint belongs to the elbow.
            (points.get(1), hint, 3.5),
        ];
        for (from, to, radius) in ends {
            if let (Some(from), Some(to)) = (from, to.and_then(place)) {
                let shapes = Shape::dashed_line(&[*from, to], Stroke::new(1.0, IK_COLOR), 4.0, 4.0);
                painter.extend(shapes);
                painter.circle_stroke(to, radius, Stroke::new(2.0, IK_COLOR));
            }
        }
    }
}

/// Shows where the selection goes from the selected control with the keyboard or a gamepad.
fn paint_navigation(painter: &Painter, info: &ViewInfo, editor: &mut SceneEditor, screen: Vec2) {
    let Some(id) = editor.selection() else {
        return;
    };
    if events::selectable_of(editor.scene(), id).is_none() {
        return;
    }
    let neighbors = events::neighbors(editor.scene_mut(), id, screen);
    // The corners of the edges at the top, bottom, left and right, see `rect_corners`.
    const EDGES: [[usize; 2]; 4] = [[2, 3], [0, 1], [0, 3], [1, 2]];
    const OPPOSITE: [usize; 4] = [1, 0, 3, 2];
    let corners = |id| {
        let found = outlines(editor.scene(), &[id], screen);
        found.last().map(|(_, corners)| *corners)
    };
    let Some(own) = corners(id) else {
        return;
    };
    const TIP: f32 = 7.0;
    let stroke = Stroke::new(1.5, kind::VIEW);
    for (way, neighbor) in neighbors.into_iter().enumerate() {
        let Some(other) = neighbor.and_then(corners) else {
            continue;
        };
        let middle = |corners: [Vec3; 4], way: usize| {
            let [a, b] = EDGES[way].map(|index| corners[index]);
            info.project((a + b) / 2.0)
        };
        let ends = middle(own, way).zip(middle(other, OPPOSITE[way]));
        if let Some((from, to)) = ends {
            let back = (from - to).normalized() * TIP;
            painter.line_segment([from, to], stroke);
            for side in [0.5, -0.5] {
                painter.line_segment([to, to + back + back.rot90() * side], stroke);
            }
        }
    }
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
    if let Some(mesh) = mesh_of(scene, id) {
        add_box(lines, mesh.bounding_box());
    }
    lights::add_light(lines, scene, id);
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
