//! Pictures of materials and models in the Inspector.

use egui::{PointerButton, Pos2, Rect, Sense, Ui, vec2};
use engine_editor::{
    EditorContext,
    engine_assets::{ModelData, animation::Avatar, mesh::Sphere},
    engine_scene::{
        components::{Camera, Color, DirectionalLight},
        engine_assets::AssetLibrary,
        glam::{Mat4, Quat, Vec3, vec3},
        mesh::PrimitiveMesh,
        render::{
            LightKind, MeshInstance, RenderLight, RenderMaterial, RenderView, SceneContents, sky_of,
        },
        sky::SkyView,
    },
    theme,
};

const HEIGHT: f32 = 220.0;
const BACKGROUND: Color = Color::new(0.13, 0.13, 0.14);
/// Vertical angle of the view in degrees.
const VIEW_ANGLE: f32 = 30.0;

/// Shows something from a side that the user can choose by dragging.
pub struct Preview {
    /// Around Y and X in degrees.
    angles: [f32; 2],
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            angles: [150.0, 20.0],
        }
    }
}

/// Where a picture is, and how to find points of it.
pub struct Shown {
    pub rect: Rect,
    /// From the world to the picture, whose sides are at -1 and 1.
    matrix: Mat4,
}

impl Shown {
    pub fn project(&self, point: Vec3) -> Option<Pos2> {
        let point = self.matrix * point.extend(1.0);
        let place = point.truncate() / point.w;
        let half = self.rect.size() / 2.0;
        let place = self.rect.center() + vec2(place.x * half.x, -place.y * half.y);
        (point.w > 0.0).then_some(place)
    }
}

impl Preview {
    /// Adds a picture. `sphere` is around everything in `contents`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        contents: SceneContents,
        sphere: Sphere,
    ) {
        self.show_sized(ui, ctx, contents, sphere, HEIGHT);
    }

    pub fn show_sized(
        &mut self,
        ui: &mut Ui,
        ctx: &mut EditorContext<'_>,
        contents: SceneContents,
        sphere: Sphere,
        height: f32,
    ) -> Option<Shown> {
        let size = vec2(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::drag());
        if !rect.is_positive() {
            return None;
        }
        if response.dragged_by(PointerButton::Primary) {
            let moved = response.drag_delta();
            self.angles[0] += moved.x * 0.5;
            self.angles[1] = (self.angles[1] + moved.y * 0.5).clamp(-85.0, 85.0);
        }
        let [yaw, pitch] = self.angles.map(f32::to_radians);
        let rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
        let radius = sphere.radius.max(1e-3);
        let distance = radius / (VIEW_ANGLE * 0.5).to_radians().sin() * 1.05;
        let position = sphere.center - rotation * Vec3::Z * distance;
        let camera = Camera {
            field_of_view: VIEW_ANGLE,
            near_plane: (distance - radius * 1.5).max(radius * 0.01),
            far_plane: distance + radius * 1.5,
            ..Default::default()
        };
        let view = RenderView {
            view: Mat4::from_rotation_translation(rotation, position).inverse(),
            projection: camera.projection(rect.aspect_ratio()),
            background: BACKGROUND,
            show_sky: false,
            contents: SceneContents {
                lights: vec![light(rotation)],
                ..contents
            },
            lines: Vec::new(),
            background_lines: 0,
        };
        let matrix = view.projection * view.view;
        ctx.show_scene(ui, rect, view);
        round_corners(ui, rect);
        response.on_hover_cursor(egui::CursorIcon::Grab);
        Some(Shown { rect, matrix })
    }
}

/// Comes from the left above, wherever the camera is.
pub fn light(camera: Quat) -> RenderLight {
    RenderLight {
        kind: LightKind::Directional,
        position: Vec3::ZERO,
        direction: camera * vec3(0.5, -0.7, 0.6).normalize(),
        color: DirectionalLight::default().color.to_linear(),
    }
}

/// Pictures are rectangles, so the corners are covered.
fn round_corners(ui: &Ui, rect: Rect) {
    let stroke = egui::Stroke::new(2.0, theme::WINDOW);
    let kind = egui::StrokeKind::Outside;
    ui.painter()
        .rect_stroke(rect.shrink(1.0), theme::CORNER, stroke, kind);
}

fn surroundings(ctx: &EditorContext<'_>) -> SkyView {
    sky_of(ctx.scene().scene())
}

/// A ball with a material.
pub fn ball(ctx: &EditorContext<'_>, material: RenderMaterial) -> (SceneContents, Sphere) {
    let mesh = PrimitiveMesh::Sphere.asset().clone();
    let sphere = mesh.data.sphere();
    let instance = MeshInstance {
        mesh: 0,
        sub_mesh: 0,
        material: 0,
        transform: Mat4::IDENTITY,
        color: Color::WHITE,
        sphere,
        first_bone: None,
        cast_shadows: false,
        receive_shadows: false,
    };
    let contents = SceneContents {
        meshes: vec![mesh],
        materials: vec![material],
        instances: vec![instance],
        sky: surroundings(ctx),
        ..SceneContents::default()
    };
    (contents, sphere)
}

/// Everything in a model. `id` is that of its asset.
pub fn model(
    ctx: &EditorContext<'_>,
    data: &ModelData,
    id: u64,
    assets: &AssetLibrary,
) -> (SceneContents, Sphere) {
    model_in_pose(ctx, data, id, assets, None)
}

/// Like [`model`], in the T-pose of an avatar.
pub fn model_in_pose(
    ctx: &EditorContext<'_>,
    data: &ModelData,
    id: u64,
    assets: &AssetLibrary,
    avatar: Option<&Avatar>,
) -> (SceneContents, Sphere) {
    let mut contents = SceneContents {
        meshes: data.meshes.iter().map(|mesh| mesh.asset.clone()).collect(),
        sky: surroundings(ctx),
        ..SceneContents::default()
    };
    let materials = data.materials.iter().map(|material| {
        let used = assets.material(id, material.id).unwrap_or(&material.asset);
        RenderMaterial::new(used.clone(), assets)
    });
    contents.materials.extend(materials);
    let default = assets.default_material().clone();
    contents
        .materials
        .push(RenderMaterial::new(default, assets));

    let sphere = data.sphere();
    let matrix = |node| avatar.map_or_else(|| data.node_matrix(node), |a| a.matrix(node));
    for (node, mesh, matrix, bones) in data.meshes_in_pose(matrix) {
        let first_bone = mesh
            .skin
            .as_ref()
            .filter(|_| !bones.is_empty())
            .map(|skin| {
                let first = contents.bones.len() as u32;
                let poses = bones.iter().zip(&skin.bind_poses);
                contents
                    .bones
                    .extend(poses.map(|(bone, pose)| *bone * *pose));
                first
            });
        for sub_mesh in 0..mesh.sub_meshes.len() {
            let material = node.materials.get(sub_mesh).copied().flatten();
            contents.instances.push(MeshInstance {
                mesh: node.mesh.unwrap_or_default() as u32,
                sub_mesh: sub_mesh as u32,
                material: material.unwrap_or(data.materials.len()) as u32,
                transform: matrix,
                color: Color::WHITE,
                sphere,
                first_bone,
                cast_shadows: false,
                receive_shadows: false,
            });
        }
    }
    (contents, sphere)
}
